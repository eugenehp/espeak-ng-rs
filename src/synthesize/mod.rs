//! Phoneme-list → audio PCM synthesis.
//!
//! Rust port of the eSpeak NG synthesis engine:
//!
//! | C source file | Lines | What it does |
//! |---|---|---|
//! | `synthesize.c` | 1607 | Phoneme interpreter, `InterpretPhoneme` |
//! | `synthdata.c` | 998 | `LoadPhData`, formant data access |
//! | `wavegen.c` | 1486 | Harmonic additive synthesizer, AGC |
//! | `klatt.c` | 1124 | Klatt cascade/parallel filter |
//! | `setlengths.c` | 806 | Phoneme duration: `CalcLengths` |
//! | `phonemelist.c` | 593 | `MakePhonemeList`, stress promotion |
//!
//! # Synthesis pipeline
//!
//! ```text
//! PhonemeCode[]
//!     │  synthesize_codes()          (mod.rs)
//!     ▼
//! SpectSeq[]  (formant frame sequences from phondata)
//!     │  synthesize_frames()         (wavegen.rs)
//!     ▼
//! Vec<i32>  (unnormalised samples)
//!     │  agc_clip()                  (mod.rs)
//!     ▼
//! PcmBuffer  (Vec<i16>, 22 050 Hz, mono)
//! ```
//
// Status: IMPLEMENTED (cascade formant synthesizer)
//
// ## Pipeline
//
// ```text
//   IPA string
//       │  parse_ipa()          (engine.rs)
//       ▼
//   Vec<Segment>  (phoneme + timing + stress)
//       │  synthesize_segments()  (engine.rs)
//       ▼
//   Vec<f64>  (raw samples, un-normalised)
//       │  f64_to_i16()          (engine.rs)
//       ▼
//   PcmBuffer (i16, 22 050 Hz, mono)
// ```
//
// ## Formant Synthesis
//
use crate::bytes::Bounded;
pub mod bytecode;
mod calc_lengths;
pub mod engine;
pub mod envelopes;
pub mod intonation;
pub mod klatt;
pub mod lang_prosody;
pub mod phondata;
pub mod presets;
pub mod sample;
pub mod setlengths;
pub mod speech_player;
pub mod targets;
pub mod tempo;
pub mod wavegen;

use crate::error::{Error, Result};
use crate::phoneme::{PH_PAUSE, PH_VOWEL};

/// Extra duration a `:` length modifier adds to a vowel, in ms — C looks up
/// `phoneme_tab[phonLENGTHEN]->std_length`, which is 50 in every shipped table.
const LENGTHEN_MS: u16 = 50;

/// eSpeak NG appends a fixed ~0.30 s of silence at the end of every clause.
/// Tuned against the C reference via the wav-analysis harness; suppressed by
/// `-z` (`no_final_pause`).
const END_SILENCE_MS: f64 = 400.0;

// ---------------------------------------------------------------------------
// Frame – formant parameters for one time slice
// Mirrors `frame_t` from synthesize.h (64 bytes in C)
// ---------------------------------------------------------------------------

/// One frame of formant parameters.
///
/// The C struct is 64 bytes with hand-packed `unsigned char` arrays.
/// We use named fields and let Rust handle packing.  When reading binary
/// data files with `#[repr(C)]` we will need a separate raw type.
#[derive(Debug, Clone, Default)]
pub struct Frame {
    /// Frame flags (FRFLAG_XXX bitmask)
    pub flags: u16,
    /// Formant frequencies F0–F6 (Hz × 2 in the C code)
    pub ffreq: [i16; 7],
    /// Frame length (units of STEPSIZE = 2.9ms @ 22050 Hz)
    pub length: u8,
    /// RMS amplitude
    pub rms: u8,
    /// Formant heights (amplitude of each formant)
    pub fheight: [u8; 8],
    /// Formant widths / 4, F0–F5
    pub fwidth: [u8; 6],
    /// Right-side formant widths / 4, F0–F2
    pub fright: [u8; 3],
    /// Klatt bandwidth / 2: BNZ, F1, F2, F3
    pub bw: [u8; 4],
    /// Klatt parameters: AV, FNZ, Tilt, Aspr, Skew
    pub klattp: [u8; 5],
    /// Extended Klatt parameters, continuing `klattp` from index 5:
    /// Kopen, AVp, Fric, FricBP, Turb
    pub klattp2: [u8; 5],
    /// Klatt parallel amplitudes, F0–F6
    pub klatt_ap: [u8; 7],
    /// Klatt parallel bandwidths / 2, F0–F6
    pub klatt_bp: [u8; 7],
    /// Pad byte
    pub spare: u8,
}

impl Frame {
    /// The size of the equivalent C struct in bytes.
    pub const C_SIZE: usize = 64;
}

// ---------------------------------------------------------------------------
// Resonator – digital filter for one formant
// Mirrors `RESONATOR` struct from synthesize.h
// ---------------------------------------------------------------------------

/// A second-order IIR resonator (one formant).
///
/// Direct port of the `RESONATOR` C struct + the `Resonator()` macro.
///
/// Coefficients follow the Klatt (1980) convention:
/// ```text
///   y[n] = a·x[n] + b·y[n-1] + c·y[n-2]
/// ```
/// where:
/// ```text
///   r = exp(−π·BW/fs)
///   c = −r²
///   b = 2·r·cos(2π·F/fs)
///   a = 1 − b − c
/// ```
#[derive(Debug, Clone, Default)]
pub struct Resonator {
    /// Feed-forward coefficient `a` (see Klatt 1980).
    pub a: f64,
    /// First feedback coefficient `b`.
    pub b: f64,
    /// Second feedback coefficient `c`.
    pub c: f64,
    /// Delay element `y[n-1]`.
    pub x1: f64,
    /// Delay element `y[n-2]`.
    pub x2: f64,
}

impl Resonator {
    /// Run one sample through the resonator.
    ///
    /// Mirrors the `Resonator(rp, in)` macro from wavegen.c:
    /// ```text
    ///   y = a·in + b·x1 + c·x2;  x2 = x1;  x1 = y;  y
    /// ```
    #[inline]
    pub fn tick(&mut self, input: f64) -> f64 {
        let y = self.a * input + self.b * self.x1 + self.c * self.x2;
        self.x2 = self.x1;
        self.x1 = y;
        y
    }

    /// Reset the filter state (clear delay elements).
    pub fn reset(&mut self) {
        self.x1 = 0.0;
        self.x2 = 0.0;
    }
}

// ---------------------------------------------------------------------------
// Voice parameters
// ---------------------------------------------------------------------------

/// Voice configuration.
///
/// A subset of `voice_t` from voice.h; synthesis-relevant fields only.
#[derive(Debug, Clone)]
pub struct VoiceParams {
    /// Speaking rate multiplier (100 = normal, 200 = double speed)
    pub speed_percent: u32,
    /// Pitch in Hz (the base F0)
    pub pitch_hz: u32,
    /// Pitch range: 0 = monotone, 100 = normal
    pub pitch_range: u32,
    /// The voice's pitch range in espeak's internal units — `(pitch2 - pitch1) *
    /// 108` from the voice file's `pitch <base> <range>` line (default
    /// `pitch 82 118` → 3888).  Scales the intonation module's 0–254 syllable
    /// pitch values into Hz.
    pub pitch_range_units: f64,
    /// `stressLength <l0…l7>` from the language's voice file, in 1/128ths —
    /// twenty shipped languages replace the built-in table this way
    /// (upstream #1466: read the language configuration from data).
    pub stress_lengths: Option<[u32; 8]>,
    /// The language's timing, loudness and tone options.
    pub prosody: lang_prosody::LangProsody,
    /// Hakka's tone sandhi applies.
    pub hakka_sandhi: bool,
    /// `langopts.intonation_group` — selects a row of `punct_to_tone`.
    pub intonation_group: usize,
    /// Formant frequency scale factor (100 = normal)
    pub formant_scale: u32,
    /// Sample rate in Hz (always 22050 for espeak-ng)
    pub sample_rate: u32,
    /// Amplitude 0–100
    pub amplitude: u32,
    /// Suppress the end-of-utterance trailing silence (`-z`).
    pub no_final_pause: bool,
    /// Seed for the unvoiced-noise generator (`espeak_ng_SetRandSeed`, the CLI's
    /// `-D`).  `0` keeps the built-in default.
    ///
    /// The port is deterministic either way — unlike C, it never seeds from the
    /// clock — so this exists to *choose* a noise sequence, not to make one
    /// reproducible.
    pub rand_seed: u32,
    /// The utterance's own rate in words per minute (175 = normal), pitch
    /// (0-100, 50 = normal) and volume (0-200, 100 = normal).
    ///
    /// Inline embedded commands (`\x01<n>S`) set these *absolutely*, so the
    /// render loop needs the baseline to turn one into a relative change.
    pub user_rate_wpm: u32,
    pub user_pitch: u32,
    pub user_volume: u32,
    /// `voice->formant_factor` × 256: the nominal formant shift for a voice
    /// pitched away from the default (`AdjustFormants` scales its F2 target by
    /// it).  `256` = no shift.
    pub formant_factor: i32,
    /// The voice's `tone` curve: per-harmonic amplitude adjustment in 8 Hz
    /// steps (`wvoice->tone_adjust`, built by `SetToneAdjust`).
    ///
    /// Every voice starts from `tone_points = 600 170 1200 135 2000 110
    /// 3000 110` — flat to 600 Hz, then tilting down — and a `tone` line in a
    /// voice or `+variant` file replaces it.
    pub tone_adjust: [u8; wavegen::N_TONE_ADJUST],
    /// Render formant runs through the Klatt cascade (`klatt.rs`) instead of the
    /// harmonic path.  Opt-in; the default (harmonic) path is unchanged.
    pub klatt: bool,
    /// The Klatt glottal source, 1–5 (`klatt <n>` in a voice or variant), or 6
    /// for the SpeechPlayer engine.
    pub klatt_source: u8,
    /// `voicing` of the voice, 64 = 100 %.
    pub voicing: i32,
    /// The voice's formant scaling (`formant <i> …` in a voice or variant).
    pub formants: wavegen::FormantScale,
    /// `roughness`, 0–7: how strongly some cycles of a rough vowel are reduced.
    pub roughness: usize,
    /// `flutter` × 32: pitch jitter.
    pub flutter_amp: i32,
    /// `breath` and `breathw` for formants 1–8: noise added at a formant (0 =
    /// none, negative for odd ones) and its bandwidth.
    pub breath: [i32; 9],
    pub breathw: [i32; 9],
    /// `consonants`: the level of unvoiced sounds, percent.
    pub consonant_amp: i32,
    /// Echo delay in samples (`+variant` `echo <delay_ms> <amp>` → samples).
    /// `0` disables the echo post-pass (the default).
    pub echo_delay_samples: usize,
    /// Echo feedback amplitude; the delayed sample is scaled by `echo_amp >> 8`
    /// (matching `wavegen.c`'s `(echo_buf[t]*echo_amp)>>8`).  `0` = no echo.
    pub echo_amp: i32,
    /// Pitch flutter strength (`+variant` `flutter <n>`) — a slow pseudo-random
    /// F0 wobble that de-robotises the voice.  `0` (the default) = steady pitch.
    pub flutter: i32,
    /// Per-stress-level amplitude override (`+variant` `stressAmp <a0>…<a7>`, i.e.
    /// `voice.stress_amps[]`), indexed by stress level 0–7.  A `0` entry means
    /// "unset" for that level (fall back to the built-in `STRESS_AMPS_EN`); the
    /// all-zero default therefore leaves every phoneme's amplitude unchanged.
    pub stress_amps: [i32; 8],
}

impl VoiceParams {
    /// Amplitude ratio for a `+variant`'s `stressAmp` override at stress `level`,
    /// relative to the built-in `STRESS_AMPS_EN` baseline that `amp_factor`
    /// already bakes in.  Returns exactly `1.0` when unset (`0`) — so the default
    /// path is unchanged — else `stress_amps[level] / STRESS_AMPS_EN[level]`.
    pub fn stress_amp_ratio(&self, level: u8) -> f64 {
        let i = (level as usize).min(7);
        let base = setlengths::STRESS_AMPS_EN.at(i) as f64;
        if self.stress_amps.at(i) <= 0 || base <= 0.0 {
            return 1.0;
        }
        self.stress_amps.at(i) as f64 / base
    }
}

impl Default for VoiceParams {
    fn default() -> Self {
        VoiceParams {
            speed_percent: 100,
            pitch_hz: 118,             // male default
            pitch_range_units: 3888.0, // espeak's default `pitch 82 118`
            stress_lengths: None,
            prosody: lang_prosody::LangProsody::default(),
            hakka_sandhi: false,
            intonation_group: 1,
            pitch_range: 100,
            formant_scale: 100,
            sample_rate: 22050,
            amplitude: 80,
            no_final_pause: false,
            rand_seed: 0,
            user_rate_wpm: 175,
            user_pitch: 50,
            user_volume: 100,
            formant_factor: 256,
            tone_adjust: wavegen::set_tone_adjust(&wavegen::DEFAULT_TONE_POINTS),
            klatt: false,
            klatt_source: 1,
            voicing: 64,
            formants: wavegen::FormantScale::default(),
            roughness: 2,
            flutter_amp: 64,
            breath: [0; 9],
            breathw: wavegen::BREATH_WIDTHS,
            consonant_amp: 90,
            echo_delay_samples: 0,
            echo_amp: 0,
            flutter: 0,
            stress_amps: [0; 8],
        }
    }
}

/// Per-phoneme pitch flutter multiplier (`+variant` `flutter <n>`) — a slow
/// pseudo-random F0 wobble approximating `wavegen.c`'s `Flutter()`.  Two
/// incommensurate sinusoids give a smooth, non-repeating deviation in [-1, 1],
/// scaled by `flutter/1000` (so `flutter=20` ⇒ up to ±2 %).  `flutter <= 0`
/// returns exactly `1.0`, keeping the default path unchanged.
pub fn flutter_factor(idx: usize, flutter: i32) -> f64 {
    if flutter <= 0 {
        return 1.0;
    }
    let i = idx as f64;
    let lfo = (0.9 * i).sin().mul_add(0.5, 0.5 * (2.3 * i).sin()); // ∈ [-1, 1]
    1.0 + (flutter as f64 / 1000.0) * lfo
}

/// Apply a feedback echo (`+variant` `echo <delay_ms> <amp>`), mirroring the
/// per-sample echo of `wavegen.c`: each sample gets a delayed, attenuated copy of
/// the *already-echoed* output added back (`echo = (delayed * amp) >> 8`),
/// producing exponentially-decaying repeats.  The delayed value read is the
/// stored (i16-saturated) sample, so the feedback is bounded by clipping exactly
/// as in the C. A `delay` of 0 or `amp` of 0 is a no-op.
pub fn apply_echo(pcm: &mut [i16], delay: usize, amp: i32) {
    if delay == 0 || amp == 0 || delay >= pcm.len() {
        return;
    }
    for i in delay..pcm.len() {
        let echo = (pcm.at(i - delay) as i32 * amp) >> 8;
        pcm.put(
            i,
            (pcm.at(i) as i32 + echo).clamp(i16::MIN as i32, i16::MAX as i32) as i16,
        );
    }
}

/// [`apply_echo`] over a stream: carries the last `delay` output samples from
/// one chunk to the next, so echoing the chunks one after another gives the
/// same samples as echoing them joined — what lets a voice with an echo be
/// streamed clause by clause.
#[derive(Debug, Clone, Default)]
pub(crate) struct EchoStream {
    delay: usize,
    amp: i32,
    /// The last `delay` output samples, oldest first once full.
    history: std::collections::VecDeque<i16>,
}

impl EchoStream {
    pub(crate) fn new(delay: usize, amp: i32) -> Self {
        Self {
            delay,
            amp,
            history: std::collections::VecDeque::with_capacity(delay),
        }
    }

    /// Echo the next chunk in place.
    pub(crate) fn process(&mut self, pcm: &mut [i16]) {
        if self.delay == 0 || self.amp == 0 {
            return;
        }
        for s in pcm.iter_mut() {
            if self.history.len() == self.delay {
                let delayed = self.history.pop_front().unwrap_or(0);
                let echo = (i32::from(delayed) * self.amp) >> 8;
                *s = (i32::from(*s) + echo).clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
            }
            self.history.push_back(*s);
        }
    }
}

// ---------------------------------------------------------------------------
// Synthesizer
// ---------------------------------------------------------------------------

/// PCM output buffer (16-bit signed mono at 22050 Hz).
pub type PcmBuffer = Vec<i16>;

/// Top-level synthesizer: takes an IPA phoneme string and produces PCM.
///
/// ## Usage
/// ```rust,no_run
/// use espeak_ng::synthesize::{Synthesizer, VoiceParams};
///
/// let synth = Synthesizer::new(VoiceParams::default());
/// let pcm = synth.synthesize("hɛloʊ").expect("synthesis failed");
/// // pcm is a Vec<i16> at 22 050 Hz, mono
/// ```
pub struct Synthesizer {
    /// Voice / acoustic parameters in use.
    pub voice: VoiceParams,
}

impl Synthesizer {
    /// Create a new synthesizer with the given voice parameters.
    pub fn new(voice: VoiceParams) -> Self {
        Synthesizer { voice }
    }

    /// Synthesize an IPA phoneme string to 16-bit PCM samples at 22 050 Hz.
    ///
    /// The string is expected in the format produced by
    /// [`Translator::text_to_ipa`](crate::translate::Translator::text_to_ipa):
    /// IPA characters, with optional stress marks (`ˈ`/`ˌ`), length marks
    /// (`ː`), and ASCII spaces as word separators.
    ///
    /// # Returns
    /// A `Vec<i16>` of mono samples at 22 050 Hz.  The output is normalised
    /// to 90 % of full scale so it should not clip, but can be further scaled
    /// by the caller.
    ///
    /// # Example
    /// ```rust,no_run
    /// use espeak_ng::synthesize::{Synthesizer, VoiceParams};
    ///
    /// let synth = Synthesizer::new(VoiceParams::default());
    /// let pcm = synth.synthesize("ðə").unwrap(); // "the"
    /// assert!(!pcm.is_empty());
    /// ```
    pub fn synthesize(&self, phonemes: &str) -> Result<PcmBuffer> {
        if phonemes.is_empty() {
            return Ok(Vec::new());
        }
        let segments = engine::parse_ipa(phonemes, &self.voice);
        if segments.is_empty() {
            return Err(Error::InvalidData(format!(
                "no recognisable phonemes in {:?}",
                phonemes
            )));
        }
        let pcm = engine::synthesize_segments(&segments, &self.voice);
        Ok(pcm)
    }

    /// Synthesize phoneme codes directly using espeak-ng's binary acoustic data.
    ///
    /// This is the high-quality path that reads actual formant frame sequences
    /// from the `phondata` file and drives the harmonic synthesizer — the same
    /// acoustic model as the C `espeak-ng` library.
    ///
    /// # Arguments
    /// * `codes`   — slice of `PhonemeCode` items from `Translator::translate_to_codes`.
    /// * `phdata`  — the loaded phoneme data (`PhonemeData::load(data_dir)`).
    ///
    /// # Returns
    /// A `Vec<i16>` at 22 050 Hz.  Returns `Ok(vec![])` if `codes` is empty.
    pub fn synthesize_codes(
        &self,
        codes: &[crate::translate::PhonemeCode],
        phdata: &crate::phoneme::PhonemeData,
    ) -> Result<PcmBuffer> {
        self.synthesize_codes_marked(codes, phdata, &mut Vec::new(), &mut Vec::new())
    }

    /// Build the MBROLA phoneme list for a clause (`MbrolaTranslate`'s input).
    ///
    /// The same annotate + intonation passes as
    /// [`synthesize_codes`](Self::synthesize_codes), but instead of rendering
    /// audio each phoneme is described for the MBROLA handoff: its mnemonic,
    /// type, stress, duration and the syllable's pitch envelope.  Durations come
    /// from rendering the phoneme's own program and measuring it — C reaches
    /// into `DoSample3`/`DoSpect2` for the same number.
    ///
    /// Feed the result to [`MbrolaTable::translate`](crate::mbrola::MbrolaTable::translate).
    #[expect(
        clippy::indexing_slicing,
        reason = "indices are bounded by the loops over these lists"
    )]
    pub fn mbrola_phonemes(
        &self,
        codes: &[crate::translate::PhonemeCode],
        phdata: &crate::phoneme::PhonemeData,
    ) -> Vec<crate::mbrola::MbrPhoneme> {
        use crate::mbrola::MbrPhoneme;

        let speed_factor = 100.0 / self.voice.speed_percent.max(1) as f64;
        let sr = self.voice.sample_rate as f64;
        let ms = |samples: usize| -> u32 { (samples as f64 * 1000.0 / sr).round() as u32 };

        let wpm = setlengths::wpm_for_duration_factor(speed_factor);
        let annotated = annotate_codes(codes, phdata, setlengths::clause_pause_factor(wpm));
        let prosody = self.prosody();
        let timings =
            calc_lengths::calc_lengths(&annotated, phdata, &prosody, setlengths::len_speeds(wpm));
        let wav_factor = setlengths::wav_factor(wpm);
        let pause_factor = setlengths::pause_factor(wpm);

        // Clause intonation, exactly as the audio path computes it.
        let syllables = clause_syllables(&annotated, self.voice.intonation_group);

        // The voice's pitch base/range in the units `SetPitch2` works in (Hz << 12).
        let voice_pitch_base = (self.voice.pitch_hz as i32) << 12;
        let voice_pitch_range = self.voice.pitch_range_units as i32;

        let mut out: Vec<MbrPhoneme> = Vec::new();
        let mut syllable_idx = 0usize;
        // The next real phoneme starts a word (the first one always does).
        let mut newword = true;
        // Highest stress seen in the current word, for the "stressed syllable
        // only" table rows.
        let mut word_start = 0usize;

        let push_pause = |out: &mut Vec<MbrPhoneme>, ms: u32| {
            out.push(MbrPhoneme {
                mnemonic: "_".into(),
                ph_type: PH_PAUSE,
                duration_ms: ms,
                newword: true,
                ..Default::default()
            });
        };

        for (ann_ix, ann) in annotated.iter().enumerate() {
            let timing = timings.get(ann_ix).copied().unwrap_or_default();
            match ann {
                AnnCode::Pause(d) | AnnCode::ClauseBoundary(d, ..) => {
                    let factor = if *d >= 200.0 {
                        setlengths::clause_pause_factor(wpm)
                    } else {
                        pause_factor
                    };
                    push_pause(&mut out, (d * factor).round() as u32);
                    newword = true;
                }
                AnnCode::PausePhoneme(d) => {
                    push_pause(&mut out, (f64::from(*d) * pause_factor).round() as u32);
                    newword = true;
                }
                // An embedded rate/pitch change doesn't affect the `.pho`
                // phoneme list (MBROLA gets explicit durations and pitch).
                AnnCode::Embedded(_) => {}
                AnnCode::WordBoundary => {
                    // Close the word: every phoneme in it shares its top stress.
                    let top = out
                        .get(word_start..)
                        .unwrap_or_default()
                        .iter()
                        .map(|p| p.stress_level)
                        .max()
                        .unwrap_or(0);
                    for p in &mut out[word_start..] {
                        p.word_stress = top;
                    }
                    word_start = out.len();
                    newword = true;
                }
                AnnCode::Phoneme(info) => {
                    let syllable = if info.ph_type == PH_VOWEL {
                        let syl = syllables.get(syllable_idx).copied();
                        syllable_idx += 1;
                        syl
                    } else {
                        None
                    };
                    let syl = syllable.unwrap_or_default();
                    if timing.prepause > 0 {
                        push_pause(
                            &mut out,
                            (f64::from(timing.prepause) * wav_factor).round() as u32,
                        );
                    }
                    let ph = phdata.get(info.code);
                    let (samples, prepause) = match synthesize_phoneme_info(
                        info,
                        phdata,
                        speed_factor,
                        self.voice.formant_factor,
                        &timing,
                        &self.voice.prosody,
                    ) {
                        PhonemeRender::Frames {
                            frames,
                            lead_silence,
                            trail_silence,
                            ..
                        } => (
                            frames.iter().map(|f| f.duration()).sum::<usize>() + trail_silence,
                            lead_silence,
                        ),
                        PhonemeRender::Pcm(pcm) => (pcm.len(), 0),
                    };
                    out.push(MbrPhoneme {
                        mnemonic: ph.map(|p| p.mnemonic_display()).unwrap_or_default(),
                        ph_type: info.ph_type,
                        stress_level: info.stress_level,
                        word_stress: info.stress_level,
                        newword,
                        lengthen: info.lengthen,
                        // `std_length` is in mS/2 units.
                        std_length: u16::from(info.std_length) * 2,
                        lengthen_ms: LENGTHEN_MS,
                        length: 256,
                        // A phoneme whose program renders nothing still needs a
                        // duration in the `.pho` — fall back to C's pre-switch
                        // default, `(80 * speed.wav_factor) / 256`.
                        duration_ms: match ms(samples) {
                            0 => (80.0 * speed_factor).round() as u32,
                            d => d,
                        },
                        prepause_ms: ms(prepause) as u16,
                        env: syl.env,
                        pitch1: syl.pitch1,
                        pitch2: syl.pitch2,
                        voice_pitch_base,
                        voice_pitch_range,
                    });
                    newword = false;
                }
            }
        }
        let top = out
            .get(word_start..)
            .unwrap_or_default()
            .iter()
            .map(|p| p.stress_level)
            .max()
            .unwrap_or(0);
        for p in &mut out[word_start..] {
            p.word_stress = top;
        }

        // End-of-utterance silence.  C's phoneme list carries it as a trailing
        // pause phoneme; ours adds it at render time, so put it back here or
        // MBROLA would cut the last phoneme off abruptly.
        if !out.is_empty() && !self.voice.no_final_pause {
            push_pause(
                &mut out,
                (END_SILENCE_MS * setlengths::clause_pause_factor(wpm)).round() as u32,
            );
        }
        out
    }

    /// Like [`synthesize_codes`](Self::synthesize_codes), but also returns the
    /// sample offset at which each spoken **word** begins and at which each
    /// **sentence** (clause) begins — the timing needed for `EventKind::Word` and
    /// `EventKind::Sentence` events.  Element `[i]` is the first sample of the
    /// `i`-th word / sentence (word/sentence 0 starts at 0, so `sentence_marks`
    /// holds only the *subsequent* sentence starts).
    pub fn synthesize_codes_with_marks(
        &self,
        codes: &[crate::translate::PhonemeCode],
        phdata: &crate::phoneme::PhonemeData,
    ) -> Result<(PcmBuffer, Vec<usize>, Vec<usize>)> {
        let mut word_marks = Vec::new();
        let mut sentence_marks = Vec::new();
        let pcm =
            self.synthesize_codes_marked(codes, phdata, &mut word_marks, &mut sentence_marks)?;
        Ok((pcm, word_marks, sentence_marks))
    }

    fn synthesize_codes_marked(
        &self,
        codes: &[crate::translate::PhonemeCode],
        phdata: &crate::phoneme::PhonemeData,
        word_marks: &mut Vec<usize>,
        sentence_marks: &mut Vec<usize>,
    ) -> Result<PcmBuffer> {
        self.render(codes, phdata, word_marks, sentence_marks, &mut None)
    }

    /// Render `codes` incrementally, handing each **clause**'s audio to `sink`
    /// as soon as it is finished instead of accumulating the whole utterance.
    ///
    /// The rendering order and the samples produced are identical to
    /// [`synthesize_codes`](Self::synthesize_codes) — only the delivery differs
    /// — so a caller that concatenates every chunk gets the same buffer, but the
    /// first clause is available after rendering just that clause.  `sink`
    /// returns `true` to stop early.
    pub fn synthesize_codes_streaming(
        &self,
        codes: &[crate::translate::PhonemeCode],
        phdata: &crate::phoneme::PhonemeData,
        sink: &mut dyn FnMut(&[i16], bool) -> bool,
    ) -> Result<()> {
        // `render` hands the trailing clause back rather than emitting it, so
        // the sink sees exactly one `is_final` chunk — even for empty input,
        // where there is no clause boundary at all.  A sink that asked to stop
        // gets no further calls, final chunk included.
        let mut stopped = false;
        let (tail, _, _) = {
            let mut watch = |chunk: &[i16], is_final: bool| -> bool {
                let stop = sink(chunk, is_final);
                stopped |= stop;
                stop
            };
            self.synthesize_codes_streaming_with_marks(codes, phdata, &mut watch)?
        };
        if !stopped {
            sink(&tail, true);
        }
        Ok(())
    }

    /// Like [`synthesize_codes_streaming`](Self::synthesize_codes_streaming),
    /// but the **final** clause is returned instead of emitted, together with
    /// the word and sentence sample offsets.
    ///
    /// This lets a caller that needs events (which are only known once the whole
    /// utterance is rendered) still stream the earlier clauses: emit them as
    /// they arrive, then deliver the returned tail as the final chunk with the
    /// events attached.  `sink` is called with `is_final == false` throughout.
    pub fn synthesize_codes_streaming_with_marks(
        &self,
        codes: &[crate::translate::PhonemeCode],
        phdata: &crate::phoneme::PhonemeData,
        sink: &mut dyn FnMut(&[i16], bool) -> bool,
    ) -> Result<(PcmBuffer, Vec<usize>, Vec<usize>)> {
        let mut word_marks = Vec::new();
        let mut sentence_marks = Vec::new();
        let mut sink = Some(sink);
        let tail = self.render(
            codes,
            phdata,
            &mut word_marks,
            &mut sentence_marks,
            &mut sink,
        )?;
        Ok((tail, word_marks, sentence_marks))
    }

    /// The render loop shared by the buffered and streaming entry points.
    ///
    /// With `sink` present, every clause boundary flushes the audio produced so
    /// far; the final clause is *returned* rather than emitted so the caller can
    /// mark it as the last chunk.  Without a sink the whole utterance is
    /// returned and nothing is emitted.
    fn render(
        &self,
        codes: &[crate::translate::PhonemeCode],
        phdata: &crate::phoneme::PhonemeData,
        word_marks: &mut Vec<usize>,
        sentence_marks: &mut Vec<usize>,
        sink: &mut ClauseSink<'_>,
    ) -> Result<PcmBuffer> {
        let mut state = RenderState::new(&self.voice);
        let mut out =
            self.render_part(codes, phdata, word_marks, sentence_marks, sink, &mut state)?;
        self.finish_render(&mut state, &mut out);
        Ok(out)
    }

    /// Render one part of an utterance, carrying on from `state` and leaving
    /// it as the next part needs it — what lets a long text be translated and
    /// rendered a few sentences at a time.  A part ends where a clause does;
    /// nothing in a clause depends on the text after it, so the parts give the
    /// same samples as rendering the whole at once.  (Marks are only kept for
    /// the whole: a clause that ends a part opens no sentence.)  Returns the
    /// audio after the part's last flushed clause; [`finish_render`] then
    /// closes the utterance.
    ///
    /// [`finish_render`]: Self::finish_render
    fn render_part(
        &self,
        codes: &[crate::translate::PhonemeCode],
        phdata: &crate::phoneme::PhonemeData,
        word_marks: &mut Vec<usize>,
        sentence_marks: &mut Vec<usize>,
        sink: &mut ClauseSink<'_>,
        state: &mut RenderState,
    ) -> Result<PcmBuffer> {
        if codes.is_empty() || state.stopped {
            return Ok(Vec::new());
        }

        // `VoiceParams::speed_percent` is derived from upstream's `speed_lookup`
        // curve (`setlengths::speed_duration_factor`) and already carries the
        // calibration against the C reference, so this is the whole factor.
        let speed_factor = 100.0 / self.voice.speed_percent.max(1) as f64;

        // ── Pass 1: annotate each code with synthesis context ─────────────
        let wpm = setlengths::wpm_for_duration_factor(speed_factor);
        let annotated = annotate_codes(codes, phdata, setlengths::clause_pause_factor(wpm));
        let prosody = self.prosody();
        // Lengths at the rate in force: an inline `\x01<n>S` in an earlier
        // part still applies.
        let mut timings = calc_lengths::calc_lengths(
            &annotated,
            phdata,
            &prosody,
            setlengths::len_speeds(state.wpm),
        );
        let mut wav_factor = setlengths::wav_factor(state.wpm);
        let mut pause_factor = setlengths::pause_factor(state.wpm);
        let mut clause_factor = setlengths::clause_pause_factor(state.wpm);

        // ── Pass 2: synthesize ─────────────────────────────────────────────
        let mut output_i16: Vec<i16> = Vec::new();
        let mut wavephase: i32 = state.wavephase;
        // Consecutive formant phonemes are accumulated into a "run" and rendered
        // together (`synthesize_frames_seq`) so their frames interpolate
        // continuously across phoneme boundaries; a WAV consonant or any silence
        // flushes the run.  `run_amps`/`run_pitch` are parallel to `run_frames`.
        // (A part ends in a clause's pause, which flushes the run.)
        let mut run_frames: Vec<phondata::SpectFrame> = Vec::new();
        let mut run_amps: Vec<f64> = Vec::new();
        let mut run_pitch: Vec<f64> = Vec::new();
        // Per-frame duration multiplier from inline `\x01<n>S` commands.
        let mut run_speed: Vec<f64> = Vec::new();
        // Absolute frame indices of each vowel's centre within the current run
        // (syllable anchors for SmoothSpect).
        let mut run_centres: Vec<usize> = Vec::new();

        // Clause intonation (`intonation.rs`, a port of `CalcPitches`): build the
        // syllable table — one entry per vowel, carrying its stress — and let the
        // tune assign each syllable a pitch span and contour.  This replaces the
        // old approximation (one falling declination over the whole utterance).
        let total_phonemes = annotated
            .iter()
            .filter(|a| matches!(a, AnnCode::Phoneme(_)))
            .count();
        let mut syllables = clause_syllables(&annotated, self.voice.intonation_group);
        if prosody.tone_language {
            let mut tones: Vec<u8> = Vec::new();
            // Hakka: a first tone before a first, fourth or sixth tone in the
            // same word becomes the second (`CalcPitches_Tone`).
            // (Now given in translation, where C's `-x` shows it too.)
            let hakka = false && self.voice.hakka_sandhi;
            let mnemonic = |code: u8| {
                phdata
                    .get(if code == 0 { 17 } else { code })
                    .map(|ph| ph.mnemonic)
            };
            let second = phdata.lookup_phoneme("2");
            let mut prev_in_word: Option<usize> = None;
            for a in &annotated {
                let AnnCode::Phoneme(info) = a else {
                    if matches!(
                        a,
                        AnnCode::WordBoundary | AnnCode::Pause(_) | AnnCode::ClauseBoundary(..)
                    ) {
                        prev_in_word = None;
                    }
                    continue;
                };
                if info.this_wordstart {
                    prev_in_word = None;
                }
                if info.ph_type != PH_VOWEL {
                    continue;
                }
                if hakka && second != 0 {
                    let this = mnemonic(info.tone);
                    if let Some(p) = prev_in_word {
                        let first = u32::from(b'1');
                        let follows = [first, u32::from(b'4'), u32::from(b'6')];
                        if mnemonic(tones.at(p)) == Some(first)
                            && this.is_some_and(|m| follows.contains(&m))
                        {
                            tones.put(p, second);
                        }
                    }
                }
                prev_in_word = Some(tones.len());
                tones.push(info.tone);
            }
            for (syllable, &tone) in syllables.iter_mut().zip(&tones) {
                set_lexical_tone(syllable, tone, phdata);
            }
        }
        let mut syllable_idx = 0usize;
        let mut phoneme_idx = state.phoneme_idx;
        // Where in the run a liquid or nasal before a vowel starts.
        let mut sonorant_from: Option<usize> = state.sonorant_from;
        let base_pitch = self.voice.pitch_hz as f64;
        // Pitch carried across consonants from the syllable around them.
        let mut carried_pitch = state.carried_pitch.unwrap_or(base_pitch);

        // Inter-word gap and end-of-utterance trailing silence.  eSpeak NG
        // appends a fixed ~0.30 s of silence at the end of every clause; the
        // Rust engine previously emitted none, making short utterances end
        // abruptly.  Tuned against the C reference via the wav-analysis harness.

        // Word 0 begins at the start of the audio; each later `WordBoundary`
        // records the first sample of the next word (for `EventKind::Word`).
        if !state.started {
            word_marks.push(0);
        }
        state.started = true;
        // Samples already handed to `sink`; marks are absolute, so they are
        // offset by everything flushed so far.
        let mut flushed = state.flushed;
        // The echo runs over each clause as it is handed on, carrying its
        // history across them.
        let mut echo = std::mem::take(&mut state.echo);
        // Set when the sink asks to stop; the loop then unwinds cleanly.
        let mut stopped = false;

        // Inline embedded commands take effect from where they appear, so these
        // run alongside the loop rather than being folded into `VoiceParams`.
        // 1.0 = the utterance's own rate / pitch / amplitude.
        let Embed {
            speed: mut embed_speed,
            pitch: mut embed_pitch,
            amp: mut embed_amp,
            rate: mut embed_rate,
            pitch_v: mut embed_pitch_v,
            volume: mut embed_volume,
        } = state.embed;

        for (ann_ix, ann) in annotated.iter().enumerate() {
            let timing = timings.get(ann_ix).copied().unwrap_or_default();
            match ann {
                AnnCode::Embedded(cmd) => {
                    // The command carries an absolute (or `±` relative) value in
                    // the same units as the `-s`/`-p`/`-a` parameters, so track
                    // the running value and express it against the utterance's
                    // own — and clamp to the parameter ranges, or `\x01 20S`
                    // would stretch the audio 8× where C stops at 2.2×.
                    let next = |cur: i32| -> i32 {
                        let v = cmd.value.max(0);
                        match cmd.relative {
                            1 => cur + v,
                            -1 => cur - v,
                            _ => v,
                        }
                    };
                    match cmd.letter {
                        'S' => {
                            embed_rate = next(embed_rate).clamp(80, 450);
                            // Through the same `speed_lookup` curve the voice's
                            // own rate uses, or a scoped `<prosody rate>` would
                            // stretch further than the whole-utterance form.
                            let f = setlengths::speed_duration_factor(embed_rate as u32);
                            let base = setlengths::speed_duration_factor(self.voice.user_rate_wpm);
                            embed_speed = if base > 0.0 { f / base } else { 1.0 };
                            let factor = speed_factor * embed_speed;
                            let wpm = setlengths::wpm_for_duration_factor(factor);
                            state.wpm = wpm;
                            timings = calc_lengths::calc_lengths(
                                &annotated,
                                phdata,
                                &prosody,
                                setlengths::len_speeds(wpm),
                            );
                            wav_factor = setlengths::wav_factor(wpm);
                            pause_factor = setlengths::pause_factor(wpm);
                            clause_factor = setlengths::clause_pause_factor(wpm);
                        }
                        'P' => {
                            embed_pitch_v = next(embed_pitch_v).clamp(0, 100);
                            let base = intonation::base_pitch_hz(82.0, self.voice.user_pitch);
                            let now = intonation::base_pitch_hz(82.0, embed_pitch_v as u32);
                            embed_pitch = if base > 0.0 { now / base } else { 1.0 };
                        }
                        'A' => {
                            embed_volume = next(embed_volume).clamp(0, 200);
                            embed_amp = if self.voice.user_volume > 0 {
                                embed_volume as f64 / self.voice.user_volume as f64
                            } else {
                                1.0
                            };
                        }
                        _ => {}
                    }
                }
                AnnCode::Pause(ms) => {
                    flush_run(
                        &mut run_frames,
                        &mut run_amps,
                        &mut run_pitch,
                        &mut run_speed,
                        &mut run_centres,
                        &mut output_i16,
                        &self.voice,
                        &mut wavephase,
                    );
                    let n = sil_samples(
                        *ms,
                        if *ms >= 200.0 {
                            clause_factor
                        } else {
                            pause_factor
                        },
                    );
                    output_i16.extend(std::iter::repeat(0i16).take(n));
                }
                AnnCode::ClauseBoundary(ms, ..) => {
                    // Acoustically identical to the old `Pause(200)` clause gap
                    // (so the audio is byte-for-byte unchanged, incl. `word_idx`
                    // which drives non-final lengthening).  Only the *marks* are
                    // new: the following clause starts a new sentence and a new
                    // word.
                    flush_run(
                        &mut run_frames,
                        &mut run_amps,
                        &mut run_pitch,
                        &mut run_speed,
                        &mut run_centres,
                        &mut output_i16,
                        &self.voice,
                        &mut wavephase,
                    );
                    let n = sil_samples(
                        *ms,
                        if *ms >= 200.0 {
                            clause_factor
                        } else {
                            pause_factor
                        },
                    );
                    output_i16.extend(std::iter::repeat(0i16).take(n));
                    let start = flushed + output_i16.len();
                    // Only a clause that is actually followed by speech opens
                    // a new sentence/word.  A trailing clause boundary (the
                    // final `.`/`?` of the utterance) must not invent a word
                    // starting in the end-of-utterance silence — C emits no
                    // `espeakEVENT_WORD` there, and consumers pairing events
                    // with source words would read it as a phantom last word.
                    let followed_by_speech = annotated.get(ann_ix + 1..).map_or(false, |rest| {
                        rest.iter().any(|a| matches!(a, AnnCode::Phoneme(_)))
                    });
                    if followed_by_speech {
                        sentence_marks.push(start);
                        word_marks.push(start);
                    }
                    // A clause is complete: stream it now rather than holding
                    // the whole utterance in memory.  The echo, which rings
                    // across clause boundaries, carries its history over.
                    if let Some(sink) = sink.as_mut() {
                        echo.process(&mut output_i16);
                        if sink(&output_i16, false) {
                            stopped = true;
                            break;
                        }
                        flushed += output_i16.len();
                        output_i16.clear();
                    }
                }
                AnnCode::WordBoundary => {
                    // Words run together; what gap there is comes from the
                    // pauses before consonants.  The next word starts after
                    // the frames not rendered yet.
                    let pending: usize = run_frames.iter().map(|fr| fr.duration()).sum();
                    word_marks.push(flushed + output_i16.len() + pending);
                }
                AnnCode::PausePhoneme(ms) => {
                    flush_run(
                        &mut run_frames,
                        &mut run_amps,
                        &mut run_pitch,
                        &mut run_speed,
                        &mut run_centres,
                        &mut output_i16,
                        &self.voice,
                        &mut wavephase,
                    );
                    let n = pause_samples(*ms, pause_factor);
                    output_i16.extend(std::iter::repeat(0i16).take(n));
                }
                AnnCode::Phoneme(info) => {
                    let _ = total_phonemes;
                    phoneme_idx += 1;
                    let flags = phdata.get(info.code).map_or(0, |ph| ph.phflags);
                    if timing.prepause > 0 && flags & calc_lengths::PH_PREVOICE == 0 {
                        flush_run(
                            &mut run_frames,
                            &mut run_amps,
                            &mut run_pitch,
                            &mut run_speed,
                            &mut run_centres,
                            &mut output_i16,
                            &self.voice,
                            &mut wavephase,
                        );
                        let n = pause_samples(timing.prepause, wav_factor);
                        output_i16.extend(std::iter::repeat(0i16).take(n));
                    }
                    // A vowel takes its syllable's pitch contour; a consonant
                    // carries the neighbouring syllable's pitch, as C does by
                    // holding `wdata.pitch` between vowels.
                    let syllable = if info.ph_type == 2 {
                        let syl = syllables.get(syllable_idx).copied();
                        syllable_idx += 1;
                        syl
                    } else {
                        None
                    };
                    if let Some(syl) = syllable {
                        carried_pitch = intonation::pitch_to_hz(
                            syl.pitch_at(0.5),
                            base_pitch,
                            self.voice.pitch_range_units,
                        );
                    }
                    // A vowel *glides* through its syllable's pitch envelope —
                    // C advances `wdata.pitch` every STEPSIZE samples.  Holding
                    // one value per syllable gave a stepped contour where the
                    // oracle's falls smoothly (97→117→105→95→85 Hz over a
                    // sentence, against flat plateaus here).
                    let glide = syllable;
                    // `+variant` pitch flutter (no-op unless a variant set it).
                    let ph_pitch = carried_pitch.max(25.0)
                        * flutter_factor(phoneme_idx, self.voice.flutter)
                        * embed_pitch;
                    let ph_speed = speed_factor * embed_speed;
                    let is_vowel = info.ph_type == 2;
                    match synthesize_phoneme_info(
                        info,
                        phdata,
                        ph_speed,
                        self.voice.formant_factor,
                        &timing,
                        &prosody,
                    ) {
                        PhonemeRender::Frames {
                            frames,
                            amp_factor,
                            lead_silence,
                            trail_silence,
                            onset,
                        } => {
                            let first_frame = run_pitch.len();
                            // The glide into a vowel from a liquid or nasal
                            // ends where the vowel's own envelope begins.
                            let env_from = if sonorant_from.is_some() { onset } else { 0 };
                            // `PauseBefore <ms>`: a real gap, so the formant run
                            // ends here (German puts 15-30 ms before /r/ after a
                            // stop).
                            if lead_silence > 0 {
                                flush_run(
                                    &mut run_frames,
                                    &mut run_amps,
                                    &mut run_pitch,
                                    &mut run_speed,
                                    &mut run_centres,
                                    &mut output_i16,
                                    &self.voice,
                                    &mut wavephase,
                                );
                                output_i16.extend(std::iter::repeat(0i16).take(lead_silence));
                            }
                            // `+variant` per-stress amplitude override (no-op by default).
                            let amp_factor = amp_factor * embed_amp;
                            // A vowel is a syllable centre for SmoothSpect: anchor
                            // on its most stable (highest-RMS) frame.
                            if is_vowel && !frames.is_empty() {
                                let rel = frames
                                    .iter()
                                    .enumerate()
                                    .max_by_key(|(_, f)| f.rms)
                                    .map_or(0, |(rel, _)| rel);
                                run_centres.push(run_frames.len() + rel);
                            }
                            run_amps.extend(std::iter::repeat(amp_factor).take(frames.len()));
                            match glide {
                                Some(syl) if frames.len() > 1 => {
                                    let last = (frames.len() - 1) as f64;
                                    let scale = flutter_factor(phoneme_idx, self.voice.flutter)
                                        * embed_pitch;
                                    let total: f64 = frames
                                        .iter()
                                        .skip(env_from)
                                        .map(|f| f.duration() as f64)
                                        .sum();
                                    let mut done = 0.0;
                                    for (i, frame) in frames.iter().enumerate() {
                                        // The envelope runs over the syllable's time.
                                        let t = if total > 0.0 {
                                            done / total
                                        } else {
                                            i as f64 / last
                                        };
                                        if i >= env_from {
                                            done += frame.duration() as f64;
                                        }
                                        let hz = intonation::pitch_to_hz(
                                            syl.pitch_at(t),
                                            base_pitch,
                                            self.voice.pitch_range_units,
                                        );
                                        run_pitch.push(hz.max(25.0) * scale);
                                    }
                                    if let Some(from) = sonorant_from.take() {
                                        let end = first_frame + env_from;
                                        prevocalic_rise(&mut run_pitch, from, end);
                                    }
                                    // Carry the syllable's *end* pitch into the
                                    // following consonants, as C does by holding
                                    // `wdata.pitch` between vowels.
                                    carried_pitch = intonation::pitch_to_hz(
                                        syl.pitch_at(1.0),
                                        base_pitch,
                                        self.voice.pitch_range_units,
                                    );
                                }
                                _ => {
                                    run_pitch
                                        .extend(std::iter::repeat(ph_pitch).take(frames.len()));
                                    sonorant_from = info.sonorant_vowel.map(|_| first_frame);
                                }
                            }
                            run_speed.extend(std::iter::repeat(embed_speed).take(frames.len()));
                            run_frames.extend(frames);
                            if trail_silence > 0 {
                                flush_run(
                                    &mut run_frames,
                                    &mut run_amps,
                                    &mut run_pitch,
                                    &mut run_speed,
                                    &mut run_centres,
                                    &mut output_i16,
                                    &self.voice,
                                    &mut wavephase,
                                );
                                output_i16.extend(std::iter::repeat(0i16).take(trail_silence));
                            }
                        }
                        PhonemeRender::Pcm(pcm) => {
                            flush_run(
                                &mut run_frames,
                                &mut run_amps,
                                &mut run_pitch,
                                &mut run_speed,
                                &mut run_centres,
                                &mut output_i16,
                                &self.voice,
                                &mut wavephase,
                            );
                            // `consonant_amp`: the samples were rendered at 26.
                            let level = self.voice.consonant_amp.max(0) * 26 / 100;
                            output_i16.extend(pcm.iter().map(|&x| {
                                let x = i32::from(x) * level / sample::CONSONANT_AMP;
                                x.clamp(i16::MIN.into(), i16::MAX.into()) as i16
                            }));
                        }
                    }
                }
            }
        }
        // Flush any trailing formant run.
        flush_run(
            &mut run_frames,
            &mut run_amps,
            &mut run_pitch,
            &mut run_speed,
            &mut run_centres,
            &mut output_i16,
            &self.voice,
            &mut wavephase,
        );

        *state = RenderState {
            wavephase,
            phoneme_idx,
            sonorant_from,
            carried_pitch: Some(carried_pitch),
            flushed,
            stopped,
            spoke: state.spoke || !output_i16.is_empty() || flushed > state.flushed,
            ends_clause: matches!(annotated.last(), Some(AnnCode::ClauseBoundary(..))),
            embed: Embed {
                speed: embed_speed,
                pitch: embed_pitch,
                amp: embed_amp,
                rate: embed_rate,
                pitch_v: embed_pitch_v,
                volume: embed_volume,
            },
            wpm: state.wpm,
            clause_factor,
            started: true,
            echo,
        };
        Ok(output_i16)
    }

    /// Close an utterance [`render_part`](Self::render_part) rendered: its
    /// trailing silence onto `out`, the audio not yet flushed.
    fn finish_render(&self, state: &mut RenderState, out: &mut PcmBuffer) {
        // End-of-utterance trailing silence (only when there was speech, and
        // not when a streaming sink asked to stop early).
        // Suppressed by `-z` (`no_final_pause`).
        // The end of the text is a full stop's pause unless the last clause
        // had its own; `-z` makes it 10 ms.
        if state.spoke && !state.stopped && !state.ends_clause {
            let ms = if self.voice.no_final_pause {
                10.0
            } else {
                END_SILENCE_MS
            };
            out.extend(std::iter::repeat(0i16).take(sil_samples(ms, state.clause_factor)));
        }

        // `+variant` echo (no-op unless a variant set it) over what has not been
        // handed on yet — all of it when nothing streamed — applied last so the
        // echo tail can ring into the trailing silence.
        state.echo.process(out);
    }

    /// The language's prosody with the voice's own stress settings.
    fn prosody(&self) -> lang_prosody::LangProsody {
        let mut prosody = self.voice.prosody;
        if let Some(lengths) = self.voice.stress_lengths {
            prosody.stress_lengths = lengths;
        }
        for (amp, &a) in prosody.stress_amps.iter_mut().zip(&self.voice.stress_amps) {
            if let Some(a) = u8::try_from(a).ok().filter(|&a| a > 0) {
                *amp = a;
            }
        }
        prosody
    }

    /// Return the sample rate used by this synthesizer.
    ///
    /// Always 22 050 Hz in the current implementation.
    pub fn sample_rate(&self) -> u32 {
        self.voice.sample_rate
    }
}

// ---------------------------------------------------------------------------
// Phoneme synthesis context (annotated code stream)
// ---------------------------------------------------------------------------

/// Per-phoneme synthesis information extracted in pass 1.
struct PhonemeInfo {
    code: u8,
    /// Phoneme type from PhonemeTab (phVOWEL=2, phSTOP=4, phFRICATIVE=6, …)
    ph_type: u8,
    /// Espeak stress level (0–7), already after the 0↔1 swap.
    stress_level: u8,
    /// The stress level that sets its length: as `stress_level`, but 7 for the
    /// clause's tonic syllable (C's `PRIMARY_LAST`).
    length_stress: u8,
    /// For a liquid or nasal: the vowel it precedes (C's `pre_sonorant`), whose
    /// length modifier it takes.
    sonorant_vowel: Option<VowelLength>,
    /// The tone phoneme of a vowel, or 0, and its effect on the length in percent.
    tone: u8,
    tone_percent: u32,
    /// LENGTHEN (:) modifier — extend duration.
    lengthen: bool,
    // ── CalcLengths inputs for vowels ─────────────────────────────────────
    /// `ph->length_mod` of the NEXT phoneme (0–9).
    next_lm: u8,
    /// `ph->length_mod` of the phoneme after that (0–9).
    next2_lm: u8,
    /// `false` = this is the last syllable in its word.
    more_syllables: u8,
    /// `true` = this is the last vowel before the clause boundary.
    end_of_clause: bool,
    /// `ph->std_length` (mS/2 units).
    std_length: u8,
    // ── Neighbour context for coarticulation (GAPS §36, Stage 1) ──────────
    // Consumed from Stage 2 onward (InterpretPhoneme on neighbours for
    // vowel_transition + VWLSTART/VWLEND selection).
    /// Phoneme type of the previous real phoneme (0 if none / pause).
    #[allow(dead_code)]
    prev_type: u8,
    /// Phoneme code of the previous real phoneme (0 if none / pause).
    #[allow(dead_code)]
    prev_code: u8,
    /// Phoneme type of the next real phoneme.
    #[allow(dead_code)]
    next_type: u8,
    /// Phoneme code of the next real phoneme.
    #[allow(dead_code)]
    next_code: u8,
    /// Phoneme code of the phoneme after the next (for `next2Ph` conditions).
    next2_code: u8,
    /// Word-boundary flags (`sourceix != 0`) at each window position, used by
    /// the context-aware bytecode interpreter for the `*PhW` condition variants.
    this_wordstart: bool,
    prev_wordstart: bool,
    next_wordstart: bool,
    next2_wordstart: bool,
}

/// The inputs to a vowel's length modifier.
#[derive(Debug, Clone, Copy)]
struct VowelLength {
    stress: u8,
    next_lm: u8,
    next2_lm: u8,
    more_syllables: u8,
    end_of_clause: bool,
    std_length: u8,
    tone_percent: u32,
}

impl PhonemeInfo {
    fn vowel_length(&self) -> VowelLength {
        VowelLength {
            stress: self.length_stress,
            next_lm: self.next_lm,
            next2_lm: self.next2_lm,
            more_syllables: self.more_syllables,
            end_of_clause: self.end_of_clause,
            std_length: self.std_length,
            tone_percent: self.tone_percent,
        }
    }
}

/// Silences follow the rate too, including an inline `\x01<n>S` change.
/// `PauseLength`: a clause pause (200 ms or more) is scaled less.
fn sil_samples(ms: f64, factor: f64) -> usize {
    const MIN_PAUSE_MS: f64 = 5.0;
    if ms <= 0.0 {
        return 0;
    }
    ((ms * factor).max(MIN_PAUSE_MS) / 1000.0 * 22050.0) as usize
}

/// The levels inline embedded commands set: they take effect from where they
/// appear, so they run alongside the render loop rather than being folded
/// into `VoiceParams`.  1.0 = the utterance's own rate / pitch / amplitude;
/// the integers are the running values in the `-s`/`-p`/`-a` units.
#[derive(Debug, Clone, Copy)]
struct Embed {
    speed: f64,
    pitch: f64,
    amp: f64,
    rate: i32,
    pitch_v: i32,
    volume: i32,
}

/// Where [`Synthesizer::render`] hands each finished clause, if anywhere:
/// called with `(samples, is_final)`, it returns `true` to stop.
type ClauseSink<'s> = Option<&'s mut dyn FnMut(&[i16], bool) -> bool>;

/// Renders an utterance a part at a time — the codes of a run of whole
/// clauses each — so a long text's first clause plays while the rest is still
/// being translated.  Every chunk comes out as rendering the whole at once
/// would give it (see [`Synthesizer::render_part`]).
pub(crate) struct PartRenderer<'a> {
    synth: &'a Synthesizer,
    state: RenderState,
    /// Audio not handed on yet: what came after a part's last clause.
    held: PcmBuffer,
}

impl<'a> PartRenderer<'a> {
    pub(crate) fn new(synth: &'a Synthesizer) -> Self {
        Self {
            synth,
            state: RenderState::new(&synth.voice),
            held: Vec::new(),
        }
    }

    /// Render the next part, handing each clause to `sink` as it is finished
    /// (never as the final chunk).  Returns `true` once `sink` has asked to
    /// stop; nothing more is rendered then.
    pub(crate) fn feed(
        &mut self,
        codes: &[crate::translate::PhonemeCode],
        phdata: &crate::phoneme::PhonemeData,
        sink: &mut dyn FnMut(&[i16], bool) -> bool,
    ) -> Result<bool> {
        if self.state.stopped {
            return Ok(true);
        }
        // A part that didn't end on a clause boundary: its tail goes ahead of
        // the next part.
        if !self.held.is_empty() {
            self.state.echo.process(&mut self.held);
            if sink(&self.held, false) {
                self.state.stopped = true;
                return Ok(true);
            }
            self.state.flushed += self.held.len();
            self.held.clear();
        }
        let mut sink = Some(sink);
        let tail = self.synth.render_part(
            codes,
            phdata,
            &mut Vec::new(),
            &mut Vec::new(),
            &mut sink,
            &mut self.state,
        )?;
        self.held.extend(tail);
        Ok(self.state.stopped)
    }

    /// End the utterance: what is held and its closing silence go to `sink`
    /// as the final chunk — unless it asked to stop, when it hears no more.
    pub(crate) fn finish(mut self, sink: &mut dyn FnMut(&[i16], bool) -> bool) {
        if self.state.stopped {
            return;
        }
        self.synth.finish_render(&mut self.state, &mut self.held);
        sink(&self.held, true);
    }
}

/// What rendering carries from one part of an utterance to the next (see
/// [`Synthesizer::render_part`]).
#[derive(Debug, Clone)]
struct RenderState {
    /// The voice source's phase.
    wavephase: i32,
    /// Phonemes rendered so far (the flutter's clock).
    phoneme_idx: usize,
    sonorant_from: Option<usize>,
    /// The pitch consonants take from the syllable before them; `None` before
    /// any, when it is the voice's base pitch.
    carried_pitch: Option<f64>,
    /// Samples handed to the sink so far.
    flushed: usize,
    /// The sink asked to stop.
    stopped: bool,
    /// Any audio was made.
    spoke: bool,
    /// The last part ended on a clause boundary, which has its own pause.
    ends_clause: bool,
    embed: Embed,
    /// The rate the lengths are taken at (after any inline rate change).
    wpm: u32,
    clause_factor: f64,
    /// A part has been rendered (word 0's mark is down).
    started: bool,
    /// The echo's history, across parts.
    echo: EchoStream,
}

impl RenderState {
    fn new(voice: &VoiceParams) -> Self {
        let speed_factor = 100.0 / voice.speed_percent.max(1) as f64;
        let wpm = setlengths::wpm_for_duration_factor(speed_factor);
        Self {
            wavephase: i32::MAX,
            phoneme_idx: 0,
            sonorant_from: None,
            carried_pitch: None,
            flushed: 0,
            stopped: false,
            spoke: false,
            ends_clause: false,
            embed: Embed {
                speed: 1.0,
                pitch: 1.0,
                amp: 1.0,
                rate: voice.user_rate_wpm as i32,
                pitch_v: voice.user_pitch as i32,
                volume: voice.user_volume as i32,
            },
            wpm,
            clause_factor: setlengths::clause_pause_factor(wpm),
            started: false,
            echo: EchoStream::new(voice.echo_delay_samples, voice.echo_amp),
        }
    }
}

/// Whether a clause has a tonic syllable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tonic {
    With,
    Without,
}

/// Annotated synthesis command.
enum AnnCode {
    /// Silence of `ms` milliseconds.
    Pause(f64),
    /// End-of-clause silence of `ms` milliseconds (a sentence boundary — like
    /// [`Pause`](AnnCode::Pause) acoustically, but marks where a `Sentence` event
    /// should fire for the clause that follows), with the punctuation that
    /// ended the clause, which picks its tune.
    ClauseBoundary(f64, Tonic, Option<char>),
    /// Word-boundary gap.
    WordBoundary,
    /// A pause phoneme, of nominal `ms`.
    PausePhoneme(u32),
    /// A real phoneme with full context.
    Phoneme(PhonemeInfo),
    /// An inline embedded command (`\x01[±]<value><letter>`): rate, pitch or
    /// amplitude applies from here to the end of the utterance (or the next
    /// command), rather than to the whole of it.
    Embedded(crate::translate::EmbeddedCmd),
}

/// The pause length an SSML break command asks for, in the units the renderer's
/// `sil_samples` expects.  A `+`-marked value is wall-clock exact (a
/// `<break time=…>`), so it is pre-divided by the rate the silence will be
/// scaled by; a plain one is a clause-unit pause that follows the voice's rate.
fn break_ms(cmd: crate::translate::EmbeddedCmd, speed_factor: f64) -> f64 {
    let ms = cmd.value.max(0) as f64;
    if cmd.relative == 1 && speed_factor > 0.0 {
        ms / speed_factor
    } else {
        ms
    }
}

// ---------------------------------------------------------------------------
// annotate_codes — pass 1
// ---------------------------------------------------------------------------

/// Clause intonation (`intonation.rs`, a port of `CalcPitches`): one syllable
/// per vowel, each clause's laid out by its own tune — the one its
/// punctuation picks — as C runs `CalcPitches` once per clause.  So a clause
/// sounds the same whatever text follows it, which is also what lets a long
/// text be rendered a clause at a time.
fn clause_syllables(annotated: &[AnnCode], intonation_group: usize) -> Vec<intonation::Syllable> {
    let mut syllables: Vec<intonation::Syllable> = Vec::new();
    let mut start = 0usize;
    let close = |syllables: &mut Vec<intonation::Syllable>, start: usize, punct: Option<char>| {
        let clause_type = match punct {
            Some(',' | ';' | ':') => 1usize,
            Some('?') => 2,
            Some('!') => 3,
            _ => 0,
        };
        if let Some(clause) = syllables.get_mut(start..) {
            intonation::calc_pitches(
                clause,
                intonation::tone_for_clause(intonation_group, clause_type),
                None,
            );
        }
        syllables.len()
    };
    for a in annotated {
        match a {
            AnnCode::Phoneme(info) if info.ph_type == PH_VOWEL => {
                syllables.push(intonation::Syllable::new(info.stress_level));
            }
            AnnCode::ClauseBoundary(_, _, punct) => start = close(&mut syllables, start, *punct),
            _ => {}
        }
    }
    // Text that ends without punctuation ends like a full stop.
    close(&mut syllables, start, None);
    syllables
}

/// Pre-scan the code stream, resolving stress markers, word boundaries,
/// and CalcLengths context for each phoneme.
#[expect(
    clippy::indexing_slicing,
    reason = "indices are bounded by the loops over these lists"
)]
fn annotate_codes(
    codes: &[crate::translate::PhonemeCode],
    phdata: &crate::phoneme::PhonemeData,
    speed_factor: f64,
) -> Vec<AnnCode> {
    let mut result = Vec::new();

    // Helper: get ph_type and length_mod of a real phoneme code
    let ph_info = |c: u8| -> (u8, u8, u8) {
        if let Some(ph) = phdata.get(c) {
            (ph.typ, ph.length_mod, ph.std_length)
        } else {
            (0, 0, 0)
        }
    };

    // Markers are not phonemes.  Drop them all before the look-ahead window is
    // built — a marker left in place is a spurious `code == 0` between two real
    // phonemes, which breaks their coarticulation.  Embedded commands are kept
    // aside, keyed by the index of the code they precede, so they can be
    // re-inserted in order.
    let mut pending_embedded: Vec<(usize, crate::translate::EmbeddedCmd)> = Vec::new();
    let mut tones: Vec<u8> = Vec::new();
    let codes: Vec<crate::translate::PhonemeCode> = {
        let mut kept = Vec::with_capacity(codes.len());
        for c in codes {
            match &c.marker {
                Some(crate::translate::CodeMarker::Embedded(cmd)) => {
                    pending_embedded.push((kept.len(), *cmd));
                }
                Some(crate::translate::CodeMarker::ClauseTone) => {
                    if let Some(tone) = tones.last_mut() {
                        *tone = c.code;
                    }
                }
                Some(_) => {}
                // A tone belongs to the vowel before it; it isn't in C's list.
                None if (c.code > 8 && c.code != crate::phoneme::PHON_STRESS_TONIC)
                    && !c.is_boundary
                    && phdata
                        .get(c.code)
                        .is_some_and(|ph| ph.typ == crate::phoneme::PH_STRESS) =>
                {
                    if let Some(tone) = tones.last_mut() {
                        *tone = c.code;
                    }
                }
                None => {
                    kept.push(c.clone());
                    tones.push(0);
                }
            }
        }
        kept
    };
    let codes = &codes[..];

    // Build a flat list of (code, is_boundary) for look-ahead
    let flat: Vec<(u8, bool)> = codes.iter().map(|c| (c.code, c.is_boundary)).collect();
    let n = flat.len();

    let is_pause = |c: u8| phdata.get(c).is_some_and(|ph| ph.typ == PH_PAUSE);
    let mut i = 0;
    // Re-insert the embedded-command markers in order as the loop reaches the
    // codes they preceded.
    let mut next_embedded = 0usize;
    // An SSML `<break>`/`<p>`/`<s>` pause length (ms) waiting for the boundary
    // it belongs to — see `ssml::BREAK_LETTER`.
    let mut pending_break_ms: Option<f64> = None;
    let mut pending_stress: u8 = 0;
    // Previous real phoneme (for coarticulation); reset to pause at silences.
    let mut prev_code: u8 = 0;
    let mut prev_type: u8 = 0;
    // Word-boundary tracking for the *PhW condition variants (InterpretCondition):
    // a phoneme is a "word start" (C `sourceix != 0`) if it is the first real
    // phoneme after a word boundary, pause, or clause start.
    let mut word_start_pending = true; // clause start counts as a word start
    let mut prev_wordstart = false;

    while i < n {
        while pending_embedded
            .get(next_embedded)
            .is_some_and(|(ix, _)| *ix <= i)
        {
            let cmd = pending_embedded[next_embedded].1;
            next_embedded += 1;
            if cmd.letter == crate::translate::ssml::BREAK_LETTER {
                pending_break_ms = Some(break_ms(cmd, speed_factor));
                continue;
            }
            result.push(AnnCode::Embedded(cmd));
        }
        let (code, is_boundary) = flat.at(i);
        i += 1;

        // A `<break strength>` below `medium` is silence *without* a clause
        // boundary (C makes it a prepause on the next word), so it lands here
        // rather than in the boundary arm below.
        if pending_break_ms.is_some() && !(code == 0 && is_boundary) {
            if let Some(ms) = pending_break_ms.take().filter(|&ms| ms > 0.0) {
                // `x-weak` and `weak` are a pause phoneme before the next word.
                const PHON_PAUSE_NOLINK: u8 = 11;
                let weak = (ms == 70.0 || ms == 140.0).then_some(PHON_PAUSE_NOLINK);
                result.push(match weak.and_then(|c| phdata.get(c)) {
                    Some(ph) => AnnCode::PausePhoneme(u32::from(ph.std_length) * 2),
                    None => AnnCode::Pause(ms),
                });
                prev_code = 0;
                prev_type = 0; // silence breaks coarticulation
                word_start_pending = true;
            }
        }

        match code {
            // Clause pause (sentence boundary)
            0 if is_boundary => {
                let punct = codes.get(i - 1).and_then(|c| c.clause_char);
                let ms = clause_pause_ms(punct);
                let tonic = if pending_break_ms.is_some() {
                    Tonic::Without
                } else {
                    Tonic::With
                };
                result.push(AnnCode::ClauseBoundary(
                    pending_break_ms.take().unwrap_or(f64::from(ms)),
                    tonic,
                    punct,
                ));
                pending_stress = 0;
                prev_code = 0;
                prev_type = 0; // phPAUSE breaks coarticulation
                prev_wordstart = false;
                word_start_pending = true;
            }
            0 => {
                // code=0 with is_boundary=false: ignore
            }
            // Stress markers (1–7 without is_boundary)
            1..=7 if !is_boundary => {
                pending_stress = code;
            }
            // Explicit pause phoneme
            c if c == 9 || !is_boundary && c > 8 && c != 12 && c != 15 && is_pause(c) => {
                let ms = phdata.get(c).map_or(80, |ph| u32::from(ph.std_length) * 2);
                result.push(AnnCode::PausePhoneme(ms));
                prev_code = 0;
                prev_type = 0;
                word_start_pending = true;
            }
            // Lengthen (:)
            12 => {}
            // END_WORD (||)
            15 if is_boundary => {
                result.push(AnnCode::WordBoundary);
                pending_stress = 0;
                word_start_pending = true;
            }
            _ => {
                // Real phoneme (including code 13 = schwa)
                let (ph_type, _, std_length) = ph_info(code);

                // ── CalcLengths context ─────────────────────────────────

                // Find the NEXT real phoneme (skip stress/control codes), noting
                // whether a word boundary / pause was crossed to reach it
                // (→ `sourceix != 0` for that neighbour in C terms).
                let mut next_code = 0u8;
                let mut next_wordstart = false;
                let mut j = i;
                while j < n {
                    let (nc, nb) = flat.at(j);
                    // A clause ends in a pause, as each of C's phoneme lists
                    // does: nothing after it is a neighbour.
                    if nb && nc == 0 {
                        break;
                    }
                    j += 1;
                    if nb || nc == 9 {
                        next_wordstart = true;
                        continue;
                    }
                    if nc == 12 {
                        continue;
                    }
                    if nc >= 1 && nc <= 7 {
                        continue;
                    }
                    next_code = nc;
                    break;
                }

                let next_at = j;
                // Find NEXT2 real phoneme
                let mut next2_code = 0u8;
                let mut next2_wordstart = false;
                while j < n {
                    let (nc, nb) = flat.at(j);
                    if nb && nc == 0 {
                        break;
                    }
                    j += 1;
                    if nb || nc == 9 {
                        next2_wordstart = true;
                        continue;
                    }
                    if nc == 12 {
                        continue;
                    }
                    if nc >= 1 && nc <= 7 {
                        continue;
                    }
                    next2_code = nc;
                    break;
                }
                let this_wordstart = word_start_pending;

                let (next_type, mut next_lm, _) = ph_info(next_code);
                let (_, mut next2_lm, _) = ph_info(next2_code);
                // A clause end is a pause phoneme in C (length group 1), and the
                // second phoneme doesn't count across a word boundary unless it
                // is a pause.
                const PAUSE_GROUP: u8 = 1;
                let clause_end = |from: usize, to: usize| {
                    flat.get(from..to)
                        .unwrap_or_default()
                        .iter()
                        .any(|&(c, b)| b && c == 0)
                };
                if next_code == 0 || clause_end(i, next_at) {
                    (next_lm, next2_lm) = (PAUSE_GROUP, PAUSE_GROUP);
                } else if next2_code == 0 || clause_end(next_at, j) {
                    next2_lm = PAUSE_GROUP;
                } else if next_wordstart || next2_wordstart {
                    next2_lm = 0;
                }

                // For EOC and more_syllables, scan forward in same word
                // C: the last syllable of the last word, whatever follows its vowel.
                let end_of_clause = flat
                    .get(i..)
                    .unwrap_or_default()
                    .iter()
                    .take_while(|&&(c, b)| !(b && c == 0))
                    .all(|&(c, b)| {
                        b || c <= 8 || c == 15 || phdata.get(c).is_none_or(|ph| ph.typ != 2)
                    });
                // The vowels after this one before the end of the word.
                let more_syllables = flat
                    .get(i..)
                    .unwrap_or_default()
                    .iter()
                    .take_while(|&&(c, b)| !b && c != 0 && c != 15)
                    .filter(|&&(c, _)| c > 8 && phdata.get(c).is_some_and(|ph| ph.typ == 2))
                    .count()
                    .min(2) as u8;

                let stress_level = setlengths::stress_code_to_level(pending_stress);
                let length_stress = setlengths::stress_code_to_length_level(pending_stress);
                let tone = match tones.at(i - 1) {
                    0 => 0,
                    tone if ph_type == PH_VOWEL => tone,
                    _ => 0,
                };
                pending_stress = 0;

                result.push(AnnCode::Phoneme(PhonemeInfo {
                    code,
                    ph_type,
                    stress_level,
                    length_stress,
                    sonorant_vowel: None,
                    tone,
                    tone_percent: phdata.get(tone).map_or(0, |ph| u32::from(ph.std_length)),
                    // The lengthener follows its phoneme.
                    lengthen: flat.get(i).is_some_and(|&(c, b)| c == 12 && !b),
                    next_lm,
                    next2_lm,
                    more_syllables,
                    end_of_clause,
                    std_length,
                    prev_type,
                    prev_code,
                    next_type,
                    next_code,
                    next2_code,
                    this_wordstart,
                    prev_wordstart,
                    next_wordstart,
                    next2_wordstart,
                }));
                // This phoneme becomes the "previous" for the next one.
                prev_type = ph_type;
                prev_code = code;
                prev_wordstart = this_wordstart;
                word_start_pending = false;
            }
        }
    }

    for &(_, cmd) in pending_embedded.get(next_embedded..).unwrap_or_default() {
        if cmd.letter == crate::translate::ssml::BREAK_LETTER {
            pending_break_ms = Some(break_ms(cmd, speed_factor));
            continue;
        }
        result.push(AnnCode::Embedded(cmd));
    }
    // A trailing `<break>` (one with no word after it) still pauses.
    if let Some(ms) = pending_break_ms.filter(|&ms| ms > 0.0) {
        result.push(AnnCode::Pause(ms));
    }
    set_clause_lengths(&mut result);
    result
}

/// The pause after a clause, in nominal ms (C's `CLAUSE_PAUSE` × 10).
fn clause_pause_ms(punctuation: Option<char>) -> u32 {
    use crate::translate::ClauseTerminator;
    match punctuation {
        None => 400,
        Some(':' | ';' | '\u{2013}' | '\u{2014}' | '\u{2026}') => 300,
        Some(c) => match ClauseTerminator::from_char(c) {
            ClauseTerminator::Exclamation => 450,
            ClauseTerminator::Period | ClauseTerminator::Question => 400,
            _ => 200,
        },
    }
}

/// The least samples a sequence lasts (`length_min`): a cycle at low pitch.
const MIN_SEQUENCE: u32 = 22050 / 70;

/// Stretch a sequence that is shorter than `min` samples.
fn lengthen_short_sequence(frames: &mut [phondata::SpectFrame], min: u32) {
    // The last frame is only a target.
    let Some((_, moving)) = frames.split_last_mut() else {
        return;
    };
    let total: u32 = moving.iter().filter_map(|fr| fr.samples).sum();
    if total > 0 && total < min {
        for fr in moving {
            fr.samples = fr.samples.map(|n| n * min / total);
        }
    }
}

/// A pause of nominal `ms`, in samples (`DoPause`).
fn pause_samples(ms: u32, factor: f64) -> usize {
    const MIN_PAUSE_MS: u32 = 5;
    if ms == 0 {
        return 0;
    }
    let ms = ((f64::from(ms) * factor) as u32).max(MIN_PAUSE_MS);
    ms as usize * 22050 / 1000
}

/// Give a syllable the pitch of its lexical tone (`CalcPitches_Tone`).
fn set_lexical_tone(
    syllable: &mut intonation::Syllable,
    tone: u8,
    phdata: &crate::phoneme::PhonemeData,
) {
    const PHON_DEFAULT_TONE: u8 = 17;
    let tone = if tone == 0 { PHON_DEFAULT_TONE } else { tone };
    let Some(ph) = phdata.get(tone) else { return };
    syllable.pitch1 = ph.start_type.into();
    syllable.pitch2 = ph.end_type.into();
    let nb = bytecode::Neighbours::default();
    let program = bytecode::interpret_phoneme(ph.program, &phdata.phonindex, &nb, |c| {
        phdata.get(c).cloned()
    });
    // A tone's first address is its pitch envelope.
    syllable.tone_env = program.fmt_addr.and_then(|addr| {
        let from = (addr & 0x7f_ffff) as usize;
        phdata.phondata.get(from..)?.first_chunk::<128>().copied()
    });
}

/// The length modifier (256 = 100%) for one frame: some are flagged to take only
/// part of the phoneme's (`DoSpect2`).
fn frame_length_mod(fr: &phondata::SpectFrame, length_mod: u32) -> u32 {
    const FRFLAG_LEN_MOD: u16 = 0x0004;
    const FRFLAG_LEN_MOD2: u16 = 0x4000;
    // `speed.lenmod_factor` and `lenmod2_factor`.
    let damping = if fr.frflags & FRFLAG_LEN_MOD != 0 {
        110
    } else if fr.frflags & FRFLAG_LEN_MOD2 != 0 {
        100
    } else {
        0
    };
    (length_mod * (256 - damping) + 256 * damping) / 256
}

/// `ms` at 22050 Hz, scaled by `length_mod` / 256, in C's integer arithmetic.
fn frame_samples(ms: u32, length_mod: u32) -> u32 {
    ms * 22050 / 1000 * length_mod / 256
}

/// The parts of `CalcLengths` that look ahead in the clause: which syllable is
/// the tonic, and the vowel each pre-vocalic sonorant belongs to.
fn set_clause_lengths(codes: &mut [AnnCode]) {
    const PRIMARY_STRESSED: u8 = 6;
    const PRIMARY_LAST: u8 = 7;
    let mut tonic_found = false;
    let mut next_vowel: Option<VowelLength> = None;
    for code in codes.iter_mut().rev() {
        match code {
            AnnCode::ClauseBoundary(_, tonic, _) => {
                // A clause a `<break>` ends has none (C's `no_tonic`).
                tonic_found = *tonic == Tonic::Without;
                next_vowel = None;
            }
            AnnCode::Phoneme(info) if info.ph_type == crate::phoneme::PH_VOWEL => {
                if !tonic_found && info.length_stress >= PRIMARY_STRESSED {
                    info.length_stress = PRIMARY_LAST;
                    tonic_found = true;
                }
                next_vowel = Some(info.vowel_length());
            }
            AnnCode::Phoneme(info) => {
                // Voiced stops and fricatives too (C's `pre_voiced`).
                let sonorant = matches!(
                    info.ph_type,
                    crate::phoneme::PH_LIQUID
                        | crate::phoneme::PH_NASAL
                        | crate::phoneme::PH_VSTOP
                        | crate::phoneme::PH_VFRICATIVE
                );
                info.sonorant_vowel = next_vowel.take().filter(|_| sonorant);
            }
            AnnCode::Pause(_) | AnnCode::PausePhoneme(_) => next_vowel = None,
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------
// synthesize_phoneme_info — pass 2 workhorse
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Coarticulation — vowel/consonant formant transitions (GAPS §36, Stages 3–5)
// Ports FormantTransition2 / AdjustFormants / set_frame_rms from synthesize.c.
// ---------------------------------------------------------------------------

/// Unpacked `vowel_transition` (C `FormantTransition2` `data1`/`data2`).
struct Transition {
    rms: i32,
    flags: i32,
    f2: i32,
    f2_min: i32,
    f2_max: i32,
    f3_adj: i32,
    f3_amp: i32,
    f1: i32,
}

fn unpack_transition(data1: u32, data2: u32) -> Transition {
    Transition {
        rms: ((data1 >> 6) & 0x3f) as i32,
        flags: (data1 >> 12) as i32,
        f2: (data2 & 0x3f) as i32 * 50,
        f2_min: (((data2 >> 6) & 0x1f) as i32 - 15) * 50,
        f2_max: (((data2 >> 11) & 0x1f) as i32 - 15) * 50,
        f3_adj: (((data2 >> 16) & 0x1f) as i32 - 15) * 50,
        f3_amp: ((data2 >> 21) & 0x1f) as i32 * 8,
        f1: ((data2 >> 26) & 0x7) as i32,
    }
}

/// Scale a frame's formant heights so its RMS becomes `new_rms` (heights ∝ √rms).
fn set_frame_rms(fr: &mut phondata::SpectFrame, new_rms: i32) {
    if new_rms <= 0 {
        return;
    }
    let old = fr.rms.max(1) as f64;
    let scale = ((new_rms as f64) / old).sqrt();
    for h in fr.fheight.iter_mut() {
        *h = ((*h as f64 * scale).round() as i32).clamp(0, 255) as u8;
    }
    fr.rms = new_rms.clamp(0, 255) as u8;
}

/// Bend a frame's formants toward a target locus (C `AdjustFormants`).
///
/// `formant_factor` (×256) scales the F2 target for a voice pitched away from
/// the default — a higher-pitched voice has a shorter vocal tract, so its
/// formants sit higher.
#[expect(
    clippy::indexing_slicing,
    reason = "indices are bounded by the loops over these lists"
)]
fn adjust_formants(
    fr: &mut phondata::SpectFrame,
    target: i32,
    min: i32,
    max: i32,
    f1_adj: i32,
    mut f3_adj: i32,
    hf_reduce: i32,
    flags: i32,
    formant_factor: i32,
) {
    let target = target * formant_factor / 256;
    let mut x = (target - fr.ffreq[2] as i32) / 2;
    x = x.clamp(min, max);
    fr.ffreq[2] = (fr.ffreq[2] as i32 + x).clamp(0, i16::MAX as i32) as i16;
    fr.ffreq[3] = (fr.ffreq[3] as i32 + f3_adj).clamp(0, i16::MAX as i32) as i16;
    if flags & 0x20 != 0 {
        f3_adj = -f3_adj;
    }
    fr.ffreq[4] = (fr.ffreq[4] as i32 + f3_adj).clamp(0, i16::MAX as i32) as i16;
    fr.ffreq[5] = (fr.ffreq[5] as i32 + f3_adj).clamp(0, i16::MAX as i32) as i16;
    if f1_adj == 1 {
        let x = (235 - fr.ffreq[1] as i32).clamp(-100, -60);
        fr.ffreq[1] = (fr.ffreq[1] as i32 + x).max(0) as i16;
    } else if f1_adj == 2 {
        let x = (235 - fr.ffreq[1] as i32).clamp(-300, -150);
        fr.ffreq[1] = (fr.ffreq[1] as i32 + x).max(0) as i16;
        fr.ffreq[0] = (fr.ffreq[0] as i32 + x).max(0) as i16;
    } else if f1_adj == 3 {
        let x = (100 - fr.ffreq[1] as i32).max(-400); // C clamps to -400
        fr.ffreq[1] = (fr.ffreq[1] as i32 + x).max(0) as i16;
        fr.ffreq[0] = (fr.ffreq[0] as i32 + x).max(0) as i16;
    }
    // formants_reduce_hf — only when a reduction is specified (guard against
    // f3_amp==0 zeroing the high formants).
    if hf_reduce > 0 {
        for ix in 2..8 {
            fr.fheight[ix] = (fr.fheight.at(ix) as i32 * hf_reduce / 100).clamp(0, 255) as u8;
        }
    }
}

/// Limit the rate of formant-frequency change between consecutive frames to
/// reduce "chirping" (C `SmoothSpect`, synthesize.c).  Applied within a
/// phoneme's finalised frame sequence — a per-phoneme approximation of C's
/// per-syllable, bidirectional smoothing (which also spans phoneme boundaries
/// via the wcmdq; that cross-phoneme part is not modelled here).
///
/// `formant_rate = {240,170,170,…}` at 22050 Hz; `length` is in STEPSIZE units
/// so the per-frame sample count is `length*64`.
///
/// Limit the frame-to-frame formant-change rate to reduce chirping (C
/// `SmoothSpect`), working outward from `centre` (the most stable frame of the
/// run) in both directions, so each frame's deviation from its neighbour
/// *closer to the centre* is capped.  Anchoring on the stable centre (rather
/// than the onset) preserves intended glides while smoothing chirpy jumps.
///
/// `formant_rate = {240,170,…}` at 22050 Hz; `length` is in STEPSIZE units so a
/// segment's sample count is `length*64`.  Called per-syllable from `flush_run`.
#[expect(
    clippy::indexing_slicing,
    reason = "indices are bounded by the loops over these lists"
)]
fn smooth_spect(frames: &mut [phondata::SpectFrame], centre: usize) {
    const FORMANT_RATE: [i32; 6] = [240, 170, 170, 170, 170, 170];
    let n = frames.len();
    if n < 2 {
        return;
    }
    let centre = centre.min(n - 1);

    // Cap frame[cur]'s formants toward frame[anchor] (the neighbour nearer the
    // centre), over a transition of `len` samples.  `break_lf` (FRFLAG_BREAK_LF)
    // keeps F1–F3 discontinuous (only smooth F4+).
    let limit = |frames: &mut [phondata::SpectFrame],
                 cur: usize,
                 anchor: usize,
                 len: i32,
                 break_lf: bool| {
        for pk in 0..6 {
            if break_lf && pk < 3 {
                continue;
            }
            let f1 = frames[anchor].ffreq.at(pk) as i32; // reference (nearer centre)
            let f2 = frames[cur].ffreq.at(pk) as i32;
            let diff = f2 - f1;
            let mut allowed = if diff > 0 { f1 * 2 + f2 } else { f1 + f2 * 2 };
            allowed = allowed * FORMANT_RATE.at(pk) / 3000;
            allowed = allowed * len / 256;
            if diff > allowed {
                frames[cur]
                    .ffreq
                    .put(pk, (f1 + allowed).clamp(0, i16::MAX as i32) as i16);
            } else if diff < -allowed {
                frames[cur]
                    .ffreq
                    .put(pk, (f1 - allowed).clamp(0, i16::MAX as i32) as i16);
            }
        }
    };

    // Backward from the centre toward the start; stop at a BREAK frame so
    // intended discontinuities (segment boundaries) are preserved.
    for i in (0..centre).rev() {
        let fl = frames[i].frflags;
        if fl & phondata::FRFLAG_BREAK != 0 {
            break;
        }
        let mut len = frames[i].duration() as i32;
        if fl & phondata::FRFLAG_FORMANT_RATE != 0 {
            len = len * 12 / 10;
        }
        limit(frames, i, i + 1, len, fl & phondata::FRFLAG_BREAK_LF != 0);
    }
    // Forward from the centre toward the end; stop at a BREAK frame.
    for i in (centre + 1)..n {
        let fl = frames[i - 1].frflags;
        if fl & phondata::FRFLAG_BREAK != 0 {
            break;
        }
        let mut len = frames[i - 1].duration() as i32;
        if fl & phondata::FRFLAG_FORMANT_RATE != 0 {
            len = len * 6 / 5;
        }
        limit(frames, i, i - 1, len, false);
    }
}

/// Apply a vowel entry (`which=1`) or exit (`which=2`) formant transition using
/// the adjacent consonant's `vowel_transition` data.  Core of `FormantTransition2`
/// (the glottal-stop and vowel-colour edge cases are not yet ported).
#[expect(
    clippy::indexing_slicing,
    reason = "indices are bounded by the loops over these lists"
)]
fn apply_vowel_transition(
    frames: &mut Vec<phondata::SpectFrame>,
    data1: u32,
    data2: u32,
    which: u8,
    formant_factor: i32,
) {
    const RMS_START: i32 = 28;
    if frames.len() < 2 {
        return;
    }
    let t = unpack_transition(data1, data2);
    if which == 1 {
        // entry to vowel — modify the first frame
        let next_rms = frames[1].rms as i32;
        let fr = &mut frames[0];
        if t.f2 != 0 {
            if t.rms & 0x20 != 0 {
                set_frame_rms(fr, next_rms * (t.rms & 0x1f) / 30);
            }
            adjust_formants(
                fr,
                t.f2,
                t.f2_min,
                t.f2_max,
                t.f1,
                t.f3_adj,
                t.f3_amp,
                t.flags,
                formant_factor,
            );
            if t.rms & 0x20 == 0 {
                set_frame_rms(fr, t.rms * 2);
            }
        } else {
            set_frame_rms(fr, RMS_START);
        }
    } else {
        // exit from vowel — append a bent duplicate of the last frame
        if t.f2 != 0 || t.flags != 0 {
            let mut fr = frames[frames.len() - 1].clone();
            if t.f2 != 0 {
                adjust_formants(
                    &mut fr,
                    t.f2,
                    t.f2_min,
                    t.f2_max,
                    t.f1,
                    t.f3_adj,
                    t.f3_amp,
                    t.flags,
                    formant_factor,
                );
            }
            set_frame_rms(&mut fr, t.rms * 2);
            frames.push(fr);
        }
    }
}

/// Result of preparing one phoneme for synthesis.  Formant-path phonemes yield
/// a finalised frame sequence (rendered later as part of a cross-phoneme *run*
/// so boundaries interpolate continuously); WAV stops/fricatives and silence
/// yield PCM directly.
enum PhonemeRender {
    /// Formant frames plus this phoneme's amplitude factor (applied per frame
    /// when the run is rendered), and any silence its program asked for on
    /// either side (`PauseBefore` / `PauseAfter`, in samples).
    Frames {
        frames: Vec<phondata::SpectFrame>,
        amp_factor: f64,
        lead_silence: usize,
        trail_silence: usize,
        /// Frames before a vowel's body.
        onset: usize,
    },
    /// Already-rendered PCM (WAV noise burst) or empty.
    Pcm(Vec<i16>),
}

/// Render an accumulated formant *run* (consecutive formant phonemes) as one
/// continuous frame sequence and append the PCM to `output`, then clear the run.
/// Because the whole run is rendered together, adjacent phonemes' frames
/// interpolate smoothly across their boundary (cross-phoneme continuity).
/// Ramp the pitch of the frames `from..end` up (or down) to that of frame `end`:
/// a liquid or nasal and the front of the vowel after it rise together.
fn prevocalic_rise(pitch: &mut [f64], from: usize, end: usize) {
    let (Some(&start), Some(&target)) = (pitch.get(from), pitch.get(end)) else {
        return;
    };
    let n = (end - from) as f64;
    for (i, p) in pitch.iter_mut().take(end).skip(from).enumerate() {
        *p = start + (target - start) * i as f64 / n;
    }
}

#[expect(
    clippy::indexing_slicing,
    reason = "indices are bounded by the loops over these lists"
)]
fn flush_run(
    run_frames: &mut Vec<phondata::SpectFrame>,
    run_amps: &mut Vec<f64>,
    run_pitch: &mut Vec<f64>,
    run_speed: &mut Vec<f64>,
    run_centres: &mut Vec<usize>,
    output: &mut Vec<i16>,
    voice: &VoiceParams,
    wavephase: &mut i32,
) {
    if run_frames.is_empty() {
        run_centres.clear();
        return;
    }
    // C `SmoothSpect` (formant-rate limiting) anchored **per syllable**: a run
    // can span several syllables, so split it at the midpoints between adjacent
    // vowel centres and smooth each syllable outward from its own centre.  This
    // caps chirpy within-syllable jumps without flattening the inter-syllable
    // transitions (which a single-centre run-wide pass did, regressing ASR).
    if !run_centres.is_empty() {
        let n = run_frames.len();
        let k = run_centres.len();
        let mid = |a: usize, b: usize| (a + b) / 2;
        for i in 0..k {
            let seg_start = if i == 0 {
                0
            } else {
                mid(run_centres.at(i - 1), run_centres.at(i))
            };
            let seg_end = if i == k - 1 {
                n
            } else {
                mid(run_centres.at(i), run_centres.at(i + 1))
            };
            let c = run_centres.at(i);
            if seg_end > seg_start + 1 && c >= seg_start && c < seg_end {
                smooth_spect(&mut run_frames[seg_start..seg_end], c - seg_start);
            }
        }
    }
    // Route through the Klatt cascade only when the *voice* asks for it, as C
    // does (`wcmd_spect = WCMD_KLATT` iff `voice->klattv[0]`).
    //
    // `FRFLAG_KLATT` on a frame is **not** that signal: it only means the frame
    // carries the extra parallel-resonator parameters, and every shipped `en`
    // frame has it.  Routing on the flag sent the standard voices through the
    // Klatt engine; against the C oracle that cost 1.4 dB of spectral-envelope
    // accuracy on average across an eight-sentence sweep (4.19 → 2.79 dB RMS,
    // correlation 0.938 → 0.945), and 9.6 dB on "hello world" alone.
    let raw = if voice.klatt && voice.klatt_source == 6 {
        speech_player::synthesize_frames_sp(run_frames, run_amps, run_pitch, voice)
    } else if voice.klatt {
        let echo = f64::from(500 - voice.echo_amp.clamp(0, 100)) / 500.0;
        let level = echo * f64::from(voice.amplitude.min(100)) / 50.0;
        let amps: Vec<f64> = run_amps.iter().map(|a| a * level).collect();
        klatt::synthesize_frames_klatt(
            run_frames,
            &amps,
            run_pitch,
            voice.sample_rate,
            voice.klatt_source,
            &voice.formants,
        )
    } else {
        wavegen::synthesize_frames_seq(run_frames, run_amps, run_pitch, run_speed, voice, wavephase)
    };
    output.extend_from_slice(&agc_clip(&raw));
    run_frames.clear();
    run_amps.clear();
    run_pitch.clear();
    run_speed.clear();
    run_centres.clear();
}

#[expect(
    clippy::indexing_slicing,
    reason = "indices are bounded by the loops over these lists"
)]
fn synthesize_phoneme_info(
    info: &PhonemeInfo,
    phdata: &crate::phoneme::PhonemeData,
    speed_factor: f64,
    // `voice->formant_factor` × 256 — the vowel-transition targets are scaled
    // by it, so a voice pitched away from the default shifts its formants too.
    formant_factor: i32,
    timing: &calc_lengths::Timing,
    prosody: &lang_prosody::LangProsody,
) -> PhonemeRender {
    use setlengths::vowel_body_ms;

    let wav_factor = setlengths::wav_factor(setlengths::wpm_for_duration_factor(speed_factor));

    // Constants matching espeak-ng defaults
    const SAMPLERATE: u32 = 22050;

    // ── Look up bytecode ──────────────────────────────────────────────────
    let ph_tab = match phdata.get(info.code) {
        Some(p) => p,
        None => return PhonemeRender::Pcm(Vec::new()),
    };
    // Context-aware interpretation (ports InterpretPhoneme): evaluate the
    // phoneme's conditional program against its neighbours so consonants whose
    // FMT is chosen by `IF prevPh(..)/nextPh(..)` branches (e.g. `l`) get the
    // correct formant sequence instead of the first one the bytecode lists.
    let nb = bytecode::Neighbours {
        prev: info.prev_code,
        this: info.code,
        next: info.next_code,
        next2: info.next2_code,
        stress: info.stress_level,
        this_wordstart: info.this_wordstart,
        prev_wordstart: info.prev_wordstart,
        next_wordstart: info.next_wordstart,
        next2_wordstart: info.next2_wordstart,
        // Synthesis stage: the phoneme list is already built, so the
        // dictionary-vs-rules distinction no longer applies.
        translation_given: false,
        ..Default::default()
    };
    let mut extract = bytecode::interpret_phoneme(ph_tab.program, &phdata.phonindex, &nb, |c| {
        phdata.get(c).cloned()
    });

    // If no fmt_addr found, follow ChangePhoneme chain (for phonemes like @2→@, 02→0, etc.)
    // i_CHANGE_PHONEME(target_code) redirects synthesis to another phoneme's data.
    if extract.fmt_addr.is_none() && extract.wav_addr.is_none() {
        if let Some(target_code) = extract.change_phoneme_code {
            if let Some(target_ph) = phdata.get(target_code) {
                if target_ph.program > 0 {
                    let sub = bytecode::scan_phoneme(target_ph.program, &phdata.phonindex);
                    if extract.fmt_addr.is_none() {
                        extract.fmt_addr = sub.fmt_addr;
                        extract.fmt_param = sub.fmt_param;
                    }
                    if extract.wav_addr.is_none() {
                        extract.wav_addr = sub.wav_addr;
                        extract.wav_param = sub.wav_param;
                    }
                }
            }
        }
    }

    // `PauseBefore`/`PauseAfter <ms>` from the phoneme's own program (C keeps
    // them in `phdata.pd_param[]` and `synthesize.c` adds them to the phoneme's
    // prepause): German inserts 15-30 ms of silence before /r/ after a stop.
    let lead_silence =
        (extract.pause_before_ms as f64 / 1000.0 * SAMPLERATE as f64 * speed_factor) as usize;
    let mut trail_silence =
        (extract.pause_after_ms as f64 / 1000.0 * SAMPLERATE as f64 * speed_factor) as usize;
    if info.ph_type == crate::phoneme::PH_VSTOP && !info.next_wordstart && !info.next2_wordstart {
        let wpm = setlengths::wpm_for_duration_factor(speed_factor);
        let ms = match info.next_type {
            crate::phoneme::PH_VFRICATIVE => 20,
            crate::phoneme::PH_FRICATIVE => 12,
            _ => 0,
        };
        trail_silence += pause_samples(ms, setlengths::pause_factor(wpm));
    }

    // phSTOP(4) and phFRICATIVE(6): use WAV noise sample
    // phVSTOP(5) and phVFRICATIVE(7): fall through to formant synthesis
    if info.ph_type == 4 || info.ph_type == 6 {
        // A noise burst breaks formant continuity with the next phoneme (it ends
        // the current render run in the caller).
        if let Some(wav_addr) = extract.wav_addr {
            // A stop's burst is never lengthened; a fricative's noise takes its
            // length modifier.
            let factor = if info.ph_type == 4 {
                wav_factor.min(1.0)
            } else {
                wav_factor * f64::from(timing.length) / 256.0
            };
            if let Some(pcm) = sample::parse_wav_sample(
                wav_addr,
                &phdata.phondata,
                factor,
                extract.wav_param as i32,
            ) {
                if lead_silence == 0 && trail_silence == 0 {
                    return PhonemeRender::Pcm(pcm);
                }
                let mut out = vec![0i16; lead_silence];
                out.extend_from_slice(&pcm);
                out.extend(std::iter::repeat(0i16).take(trail_silence));
                return PhonemeRender::Pcm(out);
            }
        }
        // Fallback: short silence if no WAV data
        let n = (50.0 / 1000.0 * SAMPLERATE as f64 * speed_factor) as usize;
        return PhonemeRender::Pcm(vec![0i16; n]);
    }

    // ── Formant synthesis path (VOWEL, LIQUID, NASAL, VSTOP, VFRICATIVE) ─
    let fmt_addr = match extract.fmt_addr {
        Some(a) => a as usize,
        None => return PhonemeRender::Pcm(Vec::new()),
    };
    let mut seq = match phondata::SpectSeq::parse(&phdata.phondata, fmt_addr) {
        Some(s) => s,
        None => return PhonemeRender::Pcm(Vec::new()),
    };

    if seq.frames.is_empty() {
        return PhonemeRender::Pcm(Vec::new());
    }

    // ── Coarticulation (GAPS §36) ─────────────────────────────────────────
    // A vowel's onset glide is a *separate* SPECT_SEQ (`pd_VWLSTART`, the C
    // `which=1` pass) that must be rendered ahead of the body (`pd_FMT`,
    // `which=2`).  We extract `vwlstart_addr` but previously ignored it, so
    // vowels had flat formants (no onset transition — the main reason speech
    // was unintelligible; verified with scripts/dump_c_frames.sh).  The exit is
    // bent toward the next phoneme's VOWELOUT locus.
    // Number of onset (which=1) frames prepended below; they keep their own
    // (ms-based) duration and are excluded from the body length normalisation.
    let mut onset_count = 0usize;
    // C's `fmt2_lenadj`: what the vowel ending takes off (or adds to) the body.
    let mut body_adjust_ms = 0i32;
    // Trailing exit (VWLEND / `fmt2_addr`) frames: appended after the body and,
    // like C `LookupSpect`, kept OUT of the body length normalisation (they keep
    // their own durations).  0 for the `use_vowelin` exit (that path leaves the
    // single appended frame as the sequence's final target frame).
    let mut tail_count = 0usize;
    if info.ph_type == 2 {
        // FRFLAG_VOWEL_CENTRE split (C `LookupSpect`): a vowel's own FMT sequence
        // often embeds onset frames *before* a centre-marked frame.  The body
        // (`which=2`) begins at that centre; the pre-centre frames are the
        // vowel's intrinsic onset (`which=1`), used only when no external
        // VowelStart applies.  Without this split the vowel body kept its
        // pre-centre frames and started on the wrong formants.
        let seq_break = seq
            .frames
            .iter()
            .enumerate()
            .filter(|(_, f)| f.frflags & phondata::FRFLAG_VOWEL_CENTRE != 0)
            .map(|(i, _)| i)
            .next_back()
            .unwrap_or(0);
        let pre_centre: Vec<_> = if seq_break > 0 {
            seq.frames.get(..seq_break).unwrap_or_default().to_vec()
        } else {
            Vec::new()
        };
        if seq_break > 0 {
            seq.frames.drain(..seq_break); // body = frames[seq_break..]
        }

        // Interpret the previous phoneme with THIS vowel as its `next`, so a
        // consonant's `NextVowelStarts` switch — often hidden inside a CALLed
        // procedure (e.g. `l`'s `CALL vowelstart_l`) that the linear scanner
        // cannot follow — resolves to the onset glide it specifies for this
        // vowel's category.  Mirrors the vowel branch of Synthesize().
        let prev_extract = if info.prev_code != 0 {
            phdata.get(info.prev_code).map(|prev| {
                let prev_nb = bytecode::Neighbours {
                    this: info.prev_code,
                    next: info.code,
                    next2: info.next_code,
                    // prev-of-prev unknown here; not needed for NextVowelStarts.
                    ..Default::default()
                };
                bytecode::interpret_phoneme(prev.program, &phdata.phonindex, &prev_nb, |c| {
                    phdata.get(c).cloned()
                })
            })
        } else {
            None
        };

        // (a) Onset SPECT_SEQ (C DoSpect2 which=1): use the vowel's *own*
        // VowelStart unless it is a "for-next-phoneme" glide (pd_FORNEXTPH);
        // otherwise use the previous consonant's VowelStart, but only when that
        // consonant marked it pd_FORNEXTPH (i.e. it is meant for this vowel).
        let onset_addr = if extract.vwlstart_addr.is_some() && !extract.pd_fornextph {
            extract.vwlstart_addr
        } else {
            prev_extract.as_ref().and_then(|pe| {
                if pe.pd_fornextph {
                    pe.vwlstart_addr
                } else {
                    None
                }
            })
        };
        let mut used_external_onset = false;
        if let Some(vs_addr) = onset_addr {
            if let Some(vs) = phondata::SpectSeq::parse(&phdata.phondata, vs_addr as usize) {
                if !vs.frames.is_empty() {
                    onset_count = vs.frames.len();
                    used_external_onset = true;
                    let mut combined = vs.frames;
                    combined.append(&mut seq.frames);
                    seq.frames = combined;
                }
            }
        }

        // (b) No external VowelStart (C `use_vowelin` case): use the vowel's own
        // pre-centre frames as the onset and bend the first frame toward the
        // previous consonant's VOWELIN locus (FormantTransition2 which=1).
        if !used_external_onset {
            if !pre_centre.is_empty() {
                onset_count = pre_centre.len();
                let mut combined = pre_centre;
                combined.append(&mut seq.frames);
                seq.frames = combined;
            }
            let prev_vt = prev_extract
                .as_ref()
                .map(|pe| pe.vowel_transition)
                .unwrap_or([0; 4]);
            if (prev_vt[0] != 0 || prev_vt[1] != 0) && seq.frames.len() >= 2 {
                apply_vowel_transition(&mut seq.frames, prev_vt[0], prev_vt[1], 1, formant_factor);
            }
            // `FormantTransition2`: the default front is 50 ms unless the
            // transition gives a length, and mostly keeps it; a very short vowel
            // has a shorter one (`LookupSpect`).
            let transition_len = (prev_vt[0] & 0x3f) * 2;
            let std_ms = u32::from(extract.set_length.unwrap_or(info.std_length)) * 2;
            if onset_count > 0 {
                if let Some(first) = seq.frames.first_mut() {
                    const VOWEL_FRONT_LENGTH: u32 = 50;
                    let front = if transition_len > 0 {
                        transition_len as u32
                    } else {
                        VOWEL_FRONT_LENGTH
                    };
                    let front = if std_ms < 130 {
                        front * std_ms / 130
                    } else {
                        front
                    };
                    first.length = front.clamp(1, 255) as u8;
                    first.frflags |= 0x4000; // FRFLAG_LEN_MOD2
                                             // …and with no transition it starts quietly (`RMS_START`).
                    if (prev_vt[1] & 0x3f) == 0 {
                        set_frame_rms(first, 28);
                    }
                }
            }
        }

        // (c) Exit (C DoSpect2 which=2): prefer a VWLEND SPECT_SEQ — the vowel's
        // own, or the next consonant's `PrevVowelEndings` glide (selected by this
        // vowel's end_type, resolved by interpreting the next phoneme with this
        // vowel as its `prev`).  Per C `LookupSpect`, the VWLEND's first frame
        // only sets the length of the vowel's last body frame; the remaining
        // frames are appended as a `tail` kept OUT of the body length
        // normalisation.  With no VWLEND, fall back to bending the tail toward
        // the next phoneme's VOWELOUT locus (`use_vowelin`).
        if !seq.frames.is_empty() && info.next_code != 0 {
            let next_extract = phdata.get(info.next_code).map(|next| {
                let next_nb = bytecode::Neighbours {
                    this: info.next_code,
                    prev: info.code,
                    next: info.next2_code,
                    ..Default::default()
                };
                bytecode::interpret_phoneme(next.program, &phdata.phonindex, &next_nb, |c| {
                    phdata.get(c).cloned()
                })
            });
            let vwlend_param = if extract.vwlending_addr.is_some() {
                extract.vwlending_param
            } else {
                next_extract.as_ref().map_or(0, |ne| ne.vwlending_param)
            };
            let vwlend_addr = extract
                .vwlending_addr
                .or_else(|| next_extract.as_ref().and_then(|ne| ne.vwlending_addr));
            if let Some(ve_addr) = vwlend_addr {
                if let Some(ve) = phondata::SpectSeq::parse(&phdata.phondata, ve_addr as usize) {
                    if !ve.frames.is_empty() {
                        body_adjust_ms = i32::from(vwlend_param);
                        if let Some(last) = seq.frames.last_mut() {
                            last.length = ve.frames[0].length; // fmt2[0] sets last-body length
                        }
                        let appended: Vec<_> = ve.frames.into_iter().skip(1).collect();
                        tail_count = appended.len();
                        seq.frames.extend(appended);
                    }
                }
            } else if seq.frames.len() >= 2 {
                let next_vt = next_extract
                    .as_ref()
                    .map(|ne| ne.vowel_transition)
                    .unwrap_or([0; 4]);
                if next_vt[2] != 0 || next_vt[3] != 0 {
                    apply_vowel_transition(
                        &mut seq.frames,
                        next_vt[2],
                        next_vt[3],
                        2,
                        formant_factor,
                    );
                }
            }
        }
    }

    // ── Duration calculation ──────────────────────────────────────────────
    // For vowels (typ=2): use CalcLengths formula.
    // For others: use raw frame lengths from the SPECT_SEQ.
    if info.ph_type == 2
    /* phVOWEL */
    {
        // A `length <n>` (or `LengthAdd <n>`) instruction inside the phoneme's
        // program overrides its declared `std_length` for this context — C seeds
        // `pd_param[i_SET_LENGTH]` with `std_length` and lets the program change
        // it.  German uses this on most of its vowels.
        let std_length = extract
            .set_length
            .unwrap_or(info.std_length)
            .saturating_add_signed(extract.add_length);
        let length_mod = timing.length;
        // An onset after a sonorant isn't shortened as much.
        let onset_length_mod = if matches!(info.prev_type, 3 | 8) {
            length_mod.max(prosody.sonorant_min)
        } else {
            length_mod
        };

        // A following `:` adds its own standard length.
        let extra_ms = if info.lengthen {
            phdata
                .get(crate::phoneme::PHON_LENGTHEN)
                .map_or(0, |ph| u32::from(ph.std_length) * 2)
        } else {
            0
        };
        let std_ms = (i32::from(std_length) * 2 + body_adjust_ms).max(0) as u32;
        // The frames in front of the body keep their own lengths, the body's are
        // scaled to what is left of the standard length, and a vowel ending's
        // are its own again; `DoSpect2` then applies the length modifier to all.
        let n = seq.frames.len();
        let body_end = n.saturating_sub(tail_count);
        let body_start = onset_count.min(body_end.saturating_sub(1));
        let body_last = body_end.saturating_sub(1);
        let body_ms = vowel_body_ms(std_ms, extra_ms);
        let raw_sum: u32 = seq
            .frames
            .iter()
            .take(body_last)
            .skip(body_start)
            .map(|fr| u32::from(fr.length))
            .sum();
        for (i, fr) in seq.frames.iter_mut().enumerate() {
            let mut ms = u32::from(fr.length);
            if (body_start..body_last).contains(&i) && raw_sum > 0 {
                ms = ms * (body_ms * 256 / raw_sum) / 256;
            }
            let length_mod = if i < body_start {
                onset_length_mod
            } else {
                length_mod
            };
            fr.samples = Some(frame_samples(ms, frame_length_mod(fr, length_mod)));
        }
    } else {
        for fr in &mut seq.frames {
            let ms = u32::from(fr.length);
            fr.samples = Some(frame_samples(ms, frame_length_mod(fr, timing.length)));
        }
    }

    // A voiced stop after a vowel has a murmur before its release.
    let ph_flags = ph_tab.phflags;
    if info.ph_type == crate::phoneme::PH_VSTOP
        && (info.prev_type == crate::phoneme::PH_VOWEL || ph_flags & calc_lengths::PH_PREVOICE != 0)
    {
        let nb = bytecode::Neighbours {
            prevoicing: true,
            ..nb
        };
        let murmur = bytecode::interpret_phoneme(ph_tab.program, &phdata.phonindex, &nb, |c| {
            phdata.get(c).cloned()
        })
        .fmt_addr
        .and_then(|addr| phondata::SpectSeq::parse(&phdata.phondata, addr as usize));
        if let Some(mut murmur) = murmur {
            for fr in &mut murmur.frames {
                let ms = u32::from(fr.length);
                fr.samples = Some(frame_samples(ms, frame_length_mod(fr, timing.length)));
            }
            lengthen_short_sequence(&mut murmur.frames, MIN_SEQUENCE);
            if let [_, .., last] = murmur.frames.as_mut_slice() {
                last.length = 0;
                last.samples = Some(0);
            }
            lengthen_short_sequence(&mut seq.frames, MIN_SEQUENCE);
            murmur.frames.append(&mut seq.frames);
            seq.frames = murmur.frames;
        }
    } else {
        // Long vowels are kept longer.
        const LONG_VOWEL_THRESHOLD: u8 = 190 / 2;
        const PH_LONG: u32 = 1 << 21;
        let long = info.ph_type == crate::phoneme::PH_VOWEL
            && (info.lengthen
                || ph_tab.std_length >= LONG_VOWEL_THRESHOLD
                || ph_flags & PH_LONG != 0);
        lengthen_short_sequence(
            &mut seq.frames,
            if long { MIN_SEQUENCE * 2 } else { MIN_SEQUENCE },
        );
    }

    // Lengthen for consonants too (double middle frame)
    if info.lengthen && info.ph_type != 2 && seq.frames.len() > 1 {
        let mid = seq.frames.len() / 2;
        let extra = seq.frames[mid].clone();
        seq.frames.insert(mid, extra);
    }

    // The last frame is only the target the one before it moves to: C emits
    // `n_frames - 1` segments.
    if let [_, .., last] = seq.frames.as_mut_slice() {
        last.length = 0;
        last.samples = Some(0);
    }

    // ── Harmonic synthesis ────────────────────────────────────────────────
    // Amplitude mirrors C wavegen.c:
    //   wdata.amplitude = stress_amp * general_amplitude / 16
    //   For primary stress: wdata.amplitude = 22 * 55 / 16 = 75
    //   Reference: wdata.amplitude_ref = 75 (primary), amplitude_fmt = 100
    //   => wdata.amplitude * amplitude_fmt = 75 * 100 = 7500 (primary)
    // amp_factor is normalized: 1.0 = primary stress = 7500 units.
    // wavegen_segment uses: amp_scale = global_amp * 7500 * amp_factor
    let vowel = info.ph_type == crate::phoneme::PH_VOWEL;
    let stress_amp = timing.amp;
    let stress_amp = f64::from(stress_amp);
    for fr in &mut seq.frames {
        fr.modulation = match info.length_stress {
            _ if fr.frflags & 0x40 != 0 => 6, // FRFLAG_MODULATE
            _ if !vowel => 0,
            0 | 1 => 1,
            7.. => 3,
            _ => 2,
        };
    }
    let general_amp = 55.0f64; // GetAmplitude() default
    let wdata_amplitude = stress_amp * general_amp / 16.0;
    // Normalize to primary-stress reference (wdata_amplitude_primary = 22*55/16 = 75.625)
    let amp_primary = 22.0 * 55.0 / 16.0;
    let amp_factor = wdata_amplitude / amp_primary; // 1.0 for primary stress

    // Frame-dump for sample-exact verification against the C reference
    // (GAPS §36). Set ESPEAK_RS_DUMP_FRAMES=<file>; compare with the C dump
    // from scripts/dump_c_frames.sh via scripts/compare_frames.py.
    if let Ok(path) = std::env::var("ESPEAK_RS_DUMP_FRAMES") {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
        {
            let mnem = phdata
                .get(info.code)
                .map(|p| p.mnemonic_str())
                .unwrap_or_default();
            let _ = writeln!(f, "PH {} nf={}", mnem, seq.frames.len());
            for fr in &seq.frames {
                let _ = writeln!(
                    f,
                    "  len={} rms={} ffreq={},{},{},{},{},{},{}",
                    fr.length,
                    fr.rms,
                    fr.ffreq[0],
                    fr.ffreq[1],
                    fr.ffreq[2],
                    fr.ffreq[3],
                    fr.ffreq[4],
                    fr.ffreq[5],
                    fr.ffreq[6],
                );
            }
        }
    }

    // Return the finalised frames; the caller batches consecutive formant
    // phonemes into a run and renders them together (cross-phoneme continuity).
    PhonemeRender::Frames {
        frames: seq.frames,
        amp_factor,
        lead_silence,
        trail_silence,
        onset: onset_count,
    }
}

// ---------------------------------------------------------------------------
// agc_clip — automatic gain control (mirrors wavegen.c AGC)
// ---------------------------------------------------------------------------

fn agc_clip(samples: &[i32]) -> Vec<i16> {
    if samples.is_empty() {
        return Vec::new();
    }
    let mut agc: i64 = 256;
    let mut out = Vec::with_capacity(samples.len());

    for &z1 in samples {
        let z = (z1 as i64 * agc) >> 8;

        if z >= 32768 {
            let ov = if z1 != 0 {
                8_388_608i64 / (z1 as i64).abs() - 1
            } else {
                0
            };
            if ov < agc {
                agc = ov.max(1);
            }
            let z2 = (z1 as i64 * agc) >> 8;
            out.push(z2.clamp(-32767, 32767) as i16);
        } else if z <= -32768 {
            let ov = if z1 != 0 {
                8_388_608i64 / (z1 as i64).abs() - 1
            } else {
                0
            };
            if ov < agc {
                agc = ov.max(1);
            }
            let z2 = (z1 as i64 * agc) >> 8;
            out.push(z2.clamp(-32767, 32767) as i16);
        } else {
            out.push(z.clamp(-32767, 32767) as i16);
        }

        // Gradually restore AGC (mirrors `if (agc < 256) agc++`)
        if agc < 256 {
            agc += 1;
        }
    }

    out
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stress_amp_ratio_unset_is_identity() {
        let v = VoiceParams::default(); // stress_amps all 0
        for level in 0..8u8 {
            assert_eq!(v.stress_amp_ratio(level), 1.0);
        }
    }

    #[test]
    fn stress_amp_ratio_scales_against_baseline() {
        // Override stress level 5 (primary) to double its baseline amplitude.
        let base5 = setlengths::STRESS_AMPS_EN[5] as i32; // 22
        let mut v = VoiceParams::default();
        v.stress_amps[5] = base5 * 2;
        assert!(
            (v.stress_amp_ratio(5) - 2.0).abs() < 1e-9,
            "primary stress should double"
        );
        // Unset levels stay at unity even when others are set.
        assert_eq!(v.stress_amp_ratio(0), 1.0);
        // Out-of-range level clamps to 7 (no panic).
        let _ = v.stress_amp_ratio(200);
    }

    #[test]
    fn flutter_factor_is_identity_when_off() {
        for idx in 0..20 {
            assert_eq!(flutter_factor(idx, 0), 1.0);
            assert_eq!(flutter_factor(idx, -5), 1.0);
        }
    }

    #[test]
    fn flutter_factor_wobbles_within_bounds() {
        let flutter = 20; // ±2 %
        let vals: Vec<f64> = (0..40).map(|i| flutter_factor(i, flutter)).collect();
        // Deviation is bounded by flutter/1000.
        assert!(
            vals.iter().all(|&v| (v - 1.0).abs() <= 0.020 + 1e-9),
            "flutter exceeds bound"
        );
        // It actually varies (not a constant) and both raises and lowers pitch.
        assert!(
            vals.iter().any(|&v| v > 1.001),
            "flutter never raises pitch"
        );
        assert!(
            vals.iter().any(|&v| v < 0.999),
            "flutter never lowers pitch"
        );
        // Deterministic.
        assert_eq!(flutter_factor(7, flutter), flutter_factor(7, flutter));
    }

    #[test]
    fn apply_echo_adds_decaying_repeats() {
        // A burst followed by silence; echo should place a delayed, attenuated
        // copy of the burst into the previously-silent region, decaying each hop.
        let mut pcm = vec![0i16; 1000];
        for s in pcm.iter_mut().take(100) {
            *s = 10_000;
        }
        apply_echo(&mut pcm, 200, 128); // amp 128 → gain 128/256 = 0.5

        // First echo of the burst at [200,300): 10000 × 0.5 = 5000.
        assert_eq!(pcm[250], 5000, "first echo hop");
        // Second (feedback) echo at [400,500): 5000 × 0.5 = 2500 — decaying.
        assert_eq!(pcm[450], 2500, "second echo hop should decay");
        // Region before the delay is untouched.
        assert_eq!(pcm[50], 10_000);
    }

    #[test]
    fn apply_echo_zero_params_are_noop() {
        let orig = vec![100i16, -200, 300, -400, 500];
        let mut a = orig.clone();
        apply_echo(&mut a, 0, 128); // delay 0
        assert_eq!(a, orig);
        let mut b = orig.clone();
        apply_echo(&mut b, 2, 0); // amp 0
        assert_eq!(b, orig);
    }

    #[test]
    fn apply_echo_saturates_instead_of_diverging() {
        // A large amp feeds back but must stay bounded by i16 saturation (as the
        // C stores the echoed sample into a `short` buffer).
        let mut pcm = vec![0i16; 500];
        pcm[0] = 30_000;
        apply_echo(&mut pcm, 50, 10_000); // huge gain
        assert!(pcm.iter().all(|&s| s >= i16::MIN && s <= i16::MAX));
        assert_eq!(
            pcm[50],
            i16::MAX,
            "over-unity echo saturates, not overflows"
        );
    }

    #[test]
    fn klatt_frame_run_auto_selects_cascade() {
        // A run of FRFLAG_KLATT frames must render through the Klatt cascade even
        // without the global `VoiceParams.klatt` flag, and still produce audio.
        let mut fr = phondata::SpectFrame::default();
        fr.frflags = phondata::FRFLAG_KLATT;
        fr.ffreq = [120, 730, 1090, 2440, 3400, 4000, 4500];
        fr.length = 20;
        fr.rms = 40;
        let mut frames = vec![fr; 4];
        let mut amps = vec![1.0; 4];
        let mut pitch = vec![120.0; 4];
        let mut centres = Vec::new();
        let mut out = Vec::new();
        let mut phase = i32::MAX;
        let voice = VoiceParams::default(); // klatt = false → relies on auto-select
        flush_run(
            &mut frames,
            &mut amps,
            &mut pitch,
            &mut Vec::new(),
            &mut centres,
            &mut out,
            &voice,
            &mut phase,
        );
        assert!(!out.is_empty(), "Klatt-flagged run produced no audio");
    }

    #[test]
    fn resonator_tick_accumulates() {
        // With a=1, b=0, c=0 the resonator is just a pass-through
        let mut r = Resonator {
            a: 1.0,
            b: 0.0,
            c: 0.0,
            x1: 0.0,
            x2: 0.0,
        };
        assert!((r.tick(1.0) - 1.0).abs() < 1e-12);
        assert!((r.tick(2.0) - 2.0).abs() < 1e-12);
    }

    #[test]
    fn resonator_tick_with_feedback() {
        // a=0, b=0.5, c=0 → exponential decay of x1
        let mut r = Resonator {
            a: 0.0,
            b: 0.5,
            c: 0.0,
            x1: 1.0,
            x2: 0.0,
        };
        let y0 = r.tick(0.0);
        assert!((y0 - 0.5).abs() < 1e-12);
        let y1 = r.tick(0.0);
        assert!((y1 - 0.25).abs() < 1e-12);
    }

    #[test]
    fn resonator_reset_clears_state() {
        let mut r = Resonator {
            a: 1.0,
            b: 0.5,
            c: 0.0,
            x1: 99.0,
            x2: 99.0,
        };
        r.reset();
        assert_eq!(r.x1, 0.0);
        assert_eq!(r.x2, 0.0);
    }

    #[test]
    fn frame_c_size() {
        // Structural assertion: if we ever add/remove fields the test fails.
        assert_eq!(
            Frame::C_SIZE,
            64,
            "Frame::C_SIZE must match the C struct frame_t"
        );
    }

    #[test]
    fn voice_params_default_sample_rate() {
        let v = VoiceParams::default();
        assert_eq!(v.sample_rate, 22050);
    }

    // ── Synthesizer ─────────────────────────────────────────────────────────

    #[test]
    fn synthesize_empty_string_returns_empty() {
        let s = Synthesizer::new(VoiceParams::default());
        let pcm = s.synthesize("").unwrap();
        assert!(pcm.is_empty());
    }

    #[test]
    fn synthesize_ipa_the() {
        let s = Synthesizer::new(VoiceParams::default());
        let pcm = s.synthesize("ðə").expect("should synthesise 'the'");
        // Must be non-empty; synthesizer clamps to ±32767 so no sample is i16::MIN.
        assert!(!pcm.is_empty());
        assert!(pcm.iter().all(|&x| x >= i16::MIN + 1));
    }

    #[test]
    fn synthesize_hello() {
        let s = Synthesizer::new(VoiceParams::default());
        let pcm = s.synthesize("hɛloʊ").expect("should synthesise 'hello'");
        assert!(!pcm.is_empty());
        // Roughly right duration: ~420 ms at 22050 Hz → at least 5000 samples.
        assert!(pcm.len() > 5_000, "too short: {} samples", pcm.len());
    }

    #[test]
    fn synthesize_produces_nonzero_audio() {
        let s = Synthesizer::new(VoiceParams::default());
        let pcm = s.synthesize("iː").unwrap();
        let peak = pcm.iter().map(|&x| x.unsigned_abs()).max().unwrap_or(0);
        assert!(peak > 1000, "expected non-trivial audio, got peak = {peak}");
    }

    #[test]
    fn synthesize_stress_words() {
        let s = Synthesizer::new(VoiceParams::default());
        // Stress marks must not cause a panic or empty output.
        let pcm = s.synthesize("ˈhɛloʊ ˌwɜːld").unwrap();
        assert!(!pcm.is_empty());
    }

    #[test]
    fn synthesize_unknown_phonemes_error() {
        // A string of only unrecognised chars should return an error.
        let s = Synthesizer::new(VoiceParams::default());
        let result = s.synthesize("☺☻♥");
        assert!(result.is_err(), "expected error for all-unrecognised input");
    }

    #[test]
    fn sample_rate_is_22050() {
        let s = Synthesizer::new(VoiceParams::default());
        assert_eq!(s.sample_rate(), 22050);
    }

    #[test]
    fn synthesize_speed_affects_duration() {
        let mut fast_voice = VoiceParams::default();
        fast_voice.speed_percent = 200; // double speed → half duration

        let s_normal = Synthesizer::new(VoiceParams::default());
        let s_fast = Synthesizer::new(fast_voice);

        let pcm_normal = s_normal.synthesize("hɛloʊ").unwrap();
        let pcm_fast = s_fast.synthesize("hɛloʊ").unwrap();

        assert!(
            pcm_fast.len() < pcm_normal.len(),
            "fast speech must be shorter: fast={}, normal={}",
            pcm_fast.len(),
            pcm_normal.len()
        );
    }
}
