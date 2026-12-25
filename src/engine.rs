//! Top-level drop-in replacement for the eSpeak NG C library.
//!
//! This module provides [`EspeakNg`], a stateful TTS engine that mirrors the
//! C library's session API:
//!
//! | C function | Rust equivalent |
//! |---|---|
//! | `espeak_ng_Initialize()` | [`EspeakNg::new()`] / [`Builder::build()`] |
//! | `espeak_ng_SetVoiceByName()` | [`EspeakNg::set_voice()`] |
//! | `espeak_ng_SetParameter()` | [`EspeakNg::set_parameter()`] |
//! | `espeak_ng_GetParameter()` | [`EspeakNg::get_parameter()`] |
//! | `espeak_ng_Synthesize()` | [`EspeakNg::synth()`] |
//! | `espeak_TextToPhonemes()` | [`EspeakNg::text_to_phonemes()`] |
//! | `espeak_ng_GetSampleRate()` | [`EspeakNg::sample_rate()`] |
//! | `espeak_ng_Terminate()` | drop |
//!
//! # Quick start
//!
//! ```rust,no_run
//! use espeak_ng::EspeakNg;
//!
//! // Equivalent to espeak_ng_Initialize() + espeak_ng_SetVoiceByName("en")
//! let mut engine = EspeakNg::builder().voice("en").build()?;
//!
//! // Text → IPA  (espeak_TextToPhonemes with IPA flag)
//! let ipa = engine.text_to_phonemes("hello world")?;
//! assert_eq!(ipa, "hɛlˈəʊ wˈɜːld");
//!
//! // Text → PCM  (espeak_ng_Synthesize in RETRIEVAL mode)
//! let (samples, rate) = engine.synth("hello world")?;
//! assert_eq!(rate, 22050);
//!
//! // Adjust voice  (espeak_ng_SetParameter)
//! engine.set_parameter(espeak_ng::Parameter::Rate, 150);
//! engine.set_parameter(espeak_ng::Parameter::Pitch, 60);
//! # Ok::<(), espeak_ng::Error>(())
//! ```
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::indexing_slicing))]

use std::path::{Path, PathBuf};

use crate::error::{Error, Result};
use crate::phoneme::PhonemeData;
use crate::synthesize::{PcmBuffer, Synthesizer, VoiceParams};
use crate::translate::{default_data_dir, normalize_voice_tag, Translator};

/// How much text, after the first sentence, `synth_streaming` translates
/// before rendering it: enough that the per-run setup doesn't count, small
/// enough that rendering keeps close behind.
const STREAM_RUN_BYTES: usize = 1500;

/// Controls formatting of IPA returned by [`EspeakNg::text_to_phonemes_with_options`].
///
/// The default preserves the output format of [`EspeakNg::text_to_phonemes`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TextToPhonemesOptions {
    /// Reinsert input punctuation into the generated IPA.
    pub preserve_punctuation: bool,
    /// Replace clause-separating newlines with spaces.
    pub flatten_clauses: bool,
    /// Interpret SSML markup in the input (equivalent to the `-m` CLI flag).
    pub markup: bool,
}

/// How [`EspeakNg::text_to_phonemes_formatted`] writes phonemes: the
/// `phonememode` of C's `espeak_TextToPhonemes` and the `-x`/`--ipa`/`--sep`/
/// `--tie` options of the command line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PhonemeFormat {
    /// IPA (`həlˈəʊ`) rather than eSpeak's ASCII mnemonics (`h@l'oU`).
    pub ipa: bool,
    /// A character between phoneme names (C's bits 8-23).
    pub separator: Option<char>,
    /// A character inside multi-letter phoneme names, e.g. U+0361 for `t͡ʃ`
    /// (C's `espeakPHONEMES_TIE` with the character in bits 8-23).
    pub tie: Option<char>,
}

// ---------------------------------------------------------------------------
// Parameter – mirrors espeak_PARAMETER
// ---------------------------------------------------------------------------

/// Speech parameters, mirroring `espeak_PARAMETER` from `speak_lib.h`.
///
/// Pass to [`EspeakNg::set_parameter`] / [`EspeakNg::get_parameter`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Parameter {
    /// Speaking rate in words-per-minute (80–450, default 175).
    ///
    /// C: `espeakRATE`
    Rate,
    /// Output volume (0–200, default 100).  0 = silence.
    ///
    /// C: `espeakVOLUME`
    Volume,
    /// Base pitch (0–100, default 50).
    ///
    /// C: `espeakPITCH`
    Pitch,
    /// Pitch range / intonation depth (0–100, default 50).  0 = monotone.
    ///
    /// C: `espeakRANGE`
    Range,
    /// Punctuation announcement mode.
    ///
    /// C: `espeakPUNCTUATION`
    Punctuation,
    /// Capital-letter announcement (0 = none, 1 = sound, 2 = spell, ≥3 = pitch raise in Hz).
    ///
    /// C: `espeakCAPITALS`
    Capitals,
    /// Pause between words, in units of 10 ms.
    ///
    /// C: `espeakWORDGAP`
    WordGap,
    /// Percentage applied to every SSML `<break time=…>` (100 = as written).
    ///
    /// C: `espeakSSML_BREAK_MUL`
    SsmlBreak,
}

// ---------------------------------------------------------------------------
// VoiceSpec – mirrors espeak_VOICE
// ---------------------------------------------------------------------------

/// Voice selection criteria, mirroring `espeak_VOICE` from `speak_lib.h`.
///
/// Build one with [`VoiceSpec::builder()`] or use [`VoiceSpec::by_name`]
/// for the common case of selecting a voice by language code.
///
/// # Examples
/// ```rust
/// use espeak_ng::VoiceSpec;
///
/// let v = VoiceSpec::by_name("en");
/// let v = VoiceSpec::builder().language("fr").gender(espeak_ng::Gender::Female).build();
/// ```
#[derive(Debug, Clone, Default)]
pub struct VoiceSpec {
    /// BCP-47 language tag, e.g. `"en"`, `"en-gb"`, `"de"`.
    pub language: Option<String>,
    /// Voice name as it appears in the espeak-ng voices directory.
    pub name: Option<String>,
    /// Preferred gender.
    pub gender: Gender,
    /// Preferred speaker age (0 = unspecified).
    pub age: u8,
    /// `+variant` acoustic modifier parsed from the voice name (`en+f3` →
    /// `Some("f3")`), corresponding to a file in `espeak-ng-data/voices/!v/`.
    /// The variant's acoustic parameters are not yet applied to synthesis.
    pub variant: Option<String>,
}

impl VoiceSpec {
    /// Create a voice spec that selects by language code only.
    ///
    /// Equivalent to calling `espeak_ng_SetVoiceByName("en")`.
    pub fn by_name(lang: &str) -> Self {
        let (base, variant) = crate::translate::split_voice_variant(lang);
        VoiceSpec {
            language: Some(normalize_voice_tag(base)),
            variant: variant.map(|v| v.to_string()),
            ..Default::default()
        }
    }

    /// Start building a voice specification.
    pub fn builder() -> VoiceSpecBuilder {
        VoiceSpecBuilder::default()
    }

    /// Return the effective language tag (language or name field).
    pub(crate) fn effective_lang(&self) -> &str {
        self.language
            .as_deref()
            .or(self.name.as_deref())
            .unwrap_or("en")
    }
}

/// Builder for [`VoiceSpec`].
#[derive(Debug, Default)]
pub struct VoiceSpecBuilder {
    spec: VoiceSpec,
}

impl VoiceSpecBuilder {
    /// Set the language tag (e.g. `"en"`, `"de"`, `"fr"`).  A `+variant`
    /// suffix (`en+f3`) is split off into [`VoiceSpec::variant`].
    pub fn language(mut self, lang: &str) -> Self {
        let (base, variant) = crate::translate::split_voice_variant(lang);
        self.spec.language = Some(normalize_voice_tag(base));
        if variant.is_some() {
            self.spec.variant = variant.map(|v| v.to_string());
        }
        self
    }

    /// Set the voice name.
    pub fn name(mut self, name: &str) -> Self {
        self.spec.name = Some(name.to_string());
        self
    }

    /// Set the preferred gender.
    pub fn gender(mut self, gender: Gender) -> Self {
        self.spec.gender = gender;
        self
    }

    /// Set the preferred speaker age (0 = unspecified).
    pub fn age(mut self, age: u8) -> Self {
        self.spec.age = age;
        self
    }

    /// Finalise the builder.
    pub fn build(self) -> VoiceSpec {
        self.spec
    }
}

// ---------------------------------------------------------------------------
// Gender
// ---------------------------------------------------------------------------

/// Speaker gender, mirroring `espeak_ng_VOICE_GENDER`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Gender {
    /// Gender not specified (default).
    #[default]
    Unknown = 0,
    /// Male voice.
    Male = 1,
    /// Female voice.
    Female = 2,
    /// Gender-neutral voice.
    Neutral = 3,
}

// ---------------------------------------------------------------------------
// SynthEvent – mirrors espeak_EVENT
// ---------------------------------------------------------------------------

/// An event fired during synthesis, mirroring `espeak_EVENT` from `speak_lib.h`.
///
/// In the C library these are delivered via the callback registered with
/// `espeak_SetSynthCallback` (`speech.c`), as blocks of audio followed by an
/// event list terminated by `espeakEVENT_LIST_TERMINATED`.  In Rust they are
/// returned as a `Vec<SynthEvent>` alongside the PCM samples from
/// [`EspeakNg::synth_with_events`], delivered per chunk from
/// [`EspeakNg::synth_streaming_with_events`], or on the final chunk by
/// [`AsyncSynth`](crate::async_synth::AsyncSynth) / `tokio_synth` — the
/// same stream everywhere.
///
/// Field-for-field this mirrors C's `espeak_EVENT`:
///
/// | C field | Here |
/// |---|---|
/// | `type` | [`kind`](SynthEvent::kind) |
/// | `text_position` | [`text_position`](SynthEvent::text_position) — source **byte** offset |
/// | `length` | [`length`](SynthEvent::length) — source word length in **bytes** (`Word` only, else 0) |
/// | `audio_position` | [`audio_position_ms`](SynthEvent::audio_position_ms) |
/// | `sample` | [`sample`](SynthEvent::sample) — sample offset in the returned PCM |
/// | `id.number` / `id.name` | the [`EventKind::Word`] index / [`EventKind::Mark`] payload |
///
/// C counts `text_position`/`length` in characters; this port counts bytes,
/// which is what a Rust caller needs to slice the `&str` it passed in
/// (`text[event.text_position..event.text_position + event.length]`).  For
/// ASCII the two coincide.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SynthEvent {
    /// The type of event.
    pub kind: EventKind,
    /// Byte offset in the input text where this event originates (`0` for the
    /// first `Sentence`, `text.len()` for `End`/`MsgTerminated`).
    pub text_position: usize,
    /// Length in **bytes** of the source word this event speaks (`Word`
    /// events only; `0` for every other kind — as in C, where a zero
    /// `length` marks a non-word event).
    pub length: usize,
    /// Sample offset within the generated (post-processed) audio.
    pub sample: usize,
    /// Time offset within the generated audio in milliseconds, derived from
    /// [`sample`](SynthEvent::sample) at the output sample rate.
    pub audio_position_ms: u32,
}

impl SynthEvent {
    /// The source word this event speaks, sliced out of `text` — `Some` only
    /// for a [`EventKind::Word`] event whose claimed span lies inside `text`.
    pub fn word_text<'a>(&self, text: &'a str) -> Option<&'a str> {
        if matches!(self.kind, EventKind::Word(_)) && self.length > 0 {
            text.get(self.text_position..self.text_position + self.length)
        } else {
            None
        }
    }

    /// Milliseconds per sample at `rate` — the conversion behind
    /// [`audio_position_ms`](SynthEvent::audio_position_ms).
    fn ms_at(sample: usize, rate: u32) -> u32 {
        (sample as u64 * 1000 / u64::from(rate.max(1))) as u32
    }
}

/// One spoken word with its source span and audio timing — the word-boundary
/// view of the [`SynthEvent`] stream (compare the boundary callbacks in
/// `rust-tts-wrapper` / C's `espeakEVENT_WORD` consumers).
///
/// Returned by [`EspeakNg::synth_with_word_events`].  Produced from the same
/// events as [`EspeakNg::synth_with_events`], so the two never disagree: the
/// end of word *n* is the start of word *n+1* (or, for the last word, the
/// `End` event — which includes the trailing pause, so treat the last word's
/// end as "utterance end", not "word end").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordEvent {
    /// The spoken word, sliced from the input text.
    pub text: String,
    /// Index of the word within the utterance (the [`EventKind::Word`] payload).
    pub index: u32,
    /// Byte offset of the word in the input text.
    pub byte_offset: usize,
    /// Length of the word in bytes.
    pub byte_len: usize,
    /// First sample of the word in the returned PCM.
    pub start_sample: usize,
    /// First sample after the word (the next word's start, or the end of the
    /// audio for the last word).
    pub end_sample: usize,
    /// [`start_sample`](WordEvent::start_sample) in milliseconds.
    pub start_ms: u32,
    /// [`end_sample`](WordEvent::end_sample) in milliseconds.
    pub end_ms: u32,
}

/// Voice presets.
impl EspeakNg {
    /// Apply a [`Preset`](crate::synthesize::presets::Preset): a voice
    /// variant, rate, pitch, pitch range and word gap chosen together. The
    /// language stays, and so does a variant you chose unless the preset
    /// brings its own; [`Preset::Default`](crate::synthesize::presets::Preset::Default)
    /// puts everything, variant included, back to eSpeak NG's defaults.
    pub fn apply_preset(&mut self, preset: crate::synthesize::presets::Preset) {
        let s = preset.settings();
        let base = self.voice_spec.effective_lang().to_string();
        match (s.variant, preset) {
            (Some(v), _) => self.set_voice(&format!("{base}+{v}")),
            (None, crate::synthesize::presets::Preset::Default) => self.set_voice(&base),
            (None, _) => {}
        }
        self.set_parameter(Parameter::Rate, s.rate);
        self.set_parameter(Parameter::Pitch, s.pitch);
        self.set_parameter(Parameter::Range, s.range);
        self.set_parameter(Parameter::WordGap, s.word_gap);
    }

    /// Builder-style [`apply_preset`](Self::apply_preset).
    pub fn with_preset(mut self, preset: crate::synthesize::presets::Preset) -> Self {
        self.apply_preset(preset);
        self
    }
}

/// A source span: `(byte offset, byte length)` in the input text.
type TextSpan = (usize, usize);

/// A plain render plus its marks: `(pcm, word marks, sentence marks, word
/// spans, sentence spans)` — see `synth_text_with_marks`.
type MarkedRender = (
    PcmBuffer,
    Vec<usize>,
    Vec<usize>,
    Vec<TextSpan>,
    Option<Vec<TextSpan>>,
);

/// Word spans parallel to the word marks, and sentence spans parallel to
/// the sentence marks (`None` when they could not be aligned).
type SpanAlignment = (Vec<TextSpan>, Option<Vec<TextSpan>>);

/// The kind of a [`SynthEvent`], mirroring `espeak_EVENT_TYPE`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventKind {
    /// Start of a word.  Payload is the word index within the sentence.
    Word(u32),
    /// Start of a sentence.
    Sentence,
    /// End of the current sentence or clause.
    End,
    /// End of the entire synthesis request.
    MsgTerminated,
    /// A phoneme boundary (only produced when phoneme events are enabled).
    Phoneme(String),
    /// An SSML `<mark name="…"/>` reference point was reached.  Payload is the
    /// mark name.  Mirrors `espeak_EVENT_MARK`.
    Mark(String),
}

// ---------------------------------------------------------------------------
// OutputMode
// ---------------------------------------------------------------------------

/// Output mode for [`EspeakNg::synth`], mirroring `espeak_AUDIO_OUTPUT`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OutputMode {
    /// Return PCM samples directly (synchronous retrieval).  Default.
    ///
    /// C: `AUDIO_OUTPUT_SYNCHRONOUS`
    #[default]
    Retrieval,
}

// ---------------------------------------------------------------------------
// EspeakNg — the main engine
// ---------------------------------------------------------------------------

/// Stateful eSpeak NG text-to-speech engine.
///
/// Drop-in replacement for the C library session.
/// All state that the C library keeps in process-global variables is stored
/// here instead, making it safe to use multiple engines concurrently.
///
/// # Lifecycle
///
/// ```rust,no_run
/// use espeak_ng::EspeakNg;
///
/// // Initialise (equivalent to espeak_ng_Initialize + espeak_ng_SetVoiceByName)
/// let mut engine = EspeakNg::new("en")?;
///
/// // Use
/// let ipa = engine.text_to_phonemes("hello")?;
///
/// // Drop releases all resources (equivalent to espeak_ng_Terminate)
/// drop(engine);
/// # Ok::<(), espeak_ng::Error>(())
/// ```
pub struct EspeakNg {
    /// Active voice specification.
    voice_spec: VoiceSpec,
    /// Speech rate in words-per-minute.
    rate: u32,
    /// Output volume (0–200).
    volume: u32,
    /// Base pitch (0–100).
    pitch: u32,
    /// Pitch range (0–100).
    range: u32,
    /// Word gap in 10ms units.
    word_gap: i32,
    /// Capital-letter indication (`-k`): 0 = none, 2 = announce "capital".
    capitals: u8,
    /// Announce punctuation by name (`--punct`): `None` = off, `Some(empty)` =
    /// all, `Some(chars)` = only those.
    punct: Option<Vec<char>>,
    /// Suppress the end-of-utterance trailing silence (`-z`).
    no_final_pause: bool,
    /// Seed for the unvoiced-noise generator (`espeak_ng_SetRandSeed`, `-D`).
    rand_seed: u32,
    /// Path to the espeak-ng data directory.
    data_dir: PathBuf,
    /// Registered sound icons (external WAV clips spliced into the output).
    soundicons: crate::soundicon::SoundIconTable,
    /// When set, `synth` interprets SSML `<audio src="…">` markup.
    markup: bool,
    /// `espeakSSML_BREAK_MUL` (`--ssml-break`) as a percentage: scales every
    /// SSML `<break time=…>`.  100 = the duration as written.
    ssml_break: u32,
    /// A `pitch <base> <range>` taken from a voice *file* rather than from the
    /// data directory (`--load`).  `None` = look the language's up as usual.
    voice_pitch: Option<(i32, i32)>,
    /// Post-synthesis tempo scale (libsonic, `1.0` = off): `>1` faster/shorter,
    /// pitch preserved.  Applied to the final PCM in [`synth`](Self::synth).
    post_tempo: f64,
    /// Post-synthesis pitch scale (libsonic, `1.0` = off): `>1` higher.  Unlike
    /// the base-F0 `pitch`, this resamples, so formants shift too (an effect
    /// voice — chipmunk/robot).  Applied to the final PCM.
    post_pitch: f64,
}

/// Drop trailing near-silence from a PCM run.  Used when splicing sound icons so
/// each spliced text run's own end-of-utterance silence doesn't accumulate into
/// long internal gaps.
fn trim_trailing_silence(pcm: &mut Vec<i16>) {
    const THRESHOLD: u16 = 64; // ≈ -54 dBFS
    while matches!(pcm.last(), Some(&s) if s.unsigned_abs() <= THRESHOLD) {
        pcm.pop();
    }
}

impl EspeakNg {
    // ── Construction ────────────────────────────────────────────────────

    /// Initialise the engine for the given language code.
    ///
    /// Uses the default espeak-ng data directory (`/usr/share/espeak-ng-data`
    /// or the `ESPEAK_DATA_PATH` environment variable).
    ///
    /// Equivalent to:
    /// ```c
    /// espeak_ng_Initialize(NULL);
    /// espeak_ng_SetVoiceByName("en");
    /// ```
    pub fn new(lang: &str) -> Result<Self> {
        Self::with_data_dir(lang, Path::new(&default_data_dir()))
    }

    /// Initialise the engine pointing at an explicit data directory.
    pub fn with_data_dir(lang: &str, data_dir: &Path) -> Result<Self> {
        if !crate::vfs::exists(data_dir) {
            return Err(Error::DataPath(format!(
                "espeak-ng data directory not found: {}",
                data_dir.display()
            )));
        }
        Ok(EspeakNg {
            voice_spec: VoiceSpec::by_name(lang),
            rate: 175,
            volume: 100,
            pitch: 50,
            range: 50,
            word_gap: 0,
            capitals: 0,
            punct: None,
            no_final_pause: false,
            rand_seed: 0,
            data_dir: data_dir.to_path_buf(),
            soundicons: crate::soundicon::SoundIconTable::new(22_050),
            markup: false,
            ssml_break: 100,
            voice_pitch: None,
            post_tempo: 1.0,
            post_pitch: 1.0,
        })
    }

    /// Set a post-synthesis libsonic **tempo** scale (`1.0` = off): the final PCM
    /// is time-scaled by `factor` (`>1` faster/shorter) with pitch preserved.
    /// Builder-style; returns `self`.
    pub fn with_post_tempo(mut self, factor: f64) -> Self {
        self.post_tempo = factor;
        self
    }

    /// Set a post-synthesis libsonic **pitch** scale (`1.0` = off): the final PCM
    /// is pitch-shifted by `factor` (`>1` higher) at unchanged duration.  Note
    /// this resamples, so formants shift too (an effect voice).  Returns `self`.
    pub fn with_post_pitch(mut self, factor: f64) -> Self {
        self.post_pitch = factor;
        self
    }

    /// Start building an engine with a fluent builder.
    ///
    /// # Example
    /// ```rust,no_run
    /// let engine = espeak_ng::EspeakNg::builder()
    ///     .voice("en")
    ///     .rate(200)
    ///     .pitch(55)
    ///     .build()?;
    /// # Ok::<(), espeak_ng::Error>(())
    /// ```
    pub fn builder() -> Builder {
        Builder::default()
    }

    // ── Configuration ────────────────────────────────────────────────────

    /// Register a punctuation character to play an external WAV clip (a "sound
    /// icon") instead of being spoken.
    ///
    /// Mirrors eSpeak NG's per-voice `soundicon <char> <file>` directive.  The
    /// file is loaded immediately (and resampled / down-mixed to the engine
    /// rate); relative paths resolve against `<data>/soundicons`.  Sound icons
    /// are then spliced into [`synth`](Self::synth) output wherever the character
    /// appears.
    pub fn add_soundicon(&mut self, ch: char, path: impl AsRef<Path>) -> Result<()> {
        let base = self.soundicon_base_dir();
        self.soundicons
            .register_punct(ch, path.as_ref().to_path_buf(), &base)?;
        Ok(())
    }

    /// Enable or disable SSML markup interpretation in [`synth`](Self::synth).
    ///
    /// When on, `<audio src="…">fallback</audio>` plays the referenced WAV as a
    /// sound icon (speaking the fallback text if it can't be loaded).  Off by
    /// default.
    pub fn set_markup(&mut self, on: bool) {
        self.markup = on;
    }

    /// Base directory for resolving relative sound-icon paths
    /// (`<data>/soundicons`, mirroring C's `path_home/soundicons`).
    fn soundicon_base_dir(&self) -> PathBuf {
        self.data_dir.join("soundicons")
    }

    /// Select a voice by language code or voice name.
    ///
    /// Equivalent to `espeak_ng_SetVoiceByName(name)`.
    pub fn set_voice(&mut self, lang: &str) {
        self.voice_spec = VoiceSpec::by_name(lang);
    }

    /// Select a voice by detailed criteria.
    ///
    /// Equivalent to `espeak_ng_SetVoiceByProperties(voice_selector)`.
    pub fn set_voice_by_spec(&mut self, spec: VoiceSpec) {
        self.voice_spec = spec;
    }

    /// Select the best-matching installed voice for a property query (language /
    /// name / gender), scored by [`crate::voices::find_voice`].  Returns `true`
    /// if a voice matched (and was selected).  This resolves voice *names* and
    /// locale fall-backs that [`set_voice`](Self::set_voice) does not — e.g.
    /// `name = "English (Great Britain)"` → the `en-gb` voice.
    ///
    /// Equivalent to `espeak_ng_SetVoiceByProperties(voice_selector)`.
    pub fn set_voice_by_query(&mut self, query: &crate::voices::VoiceQuery) -> bool {
        let voices = crate::voices::list_voices(&self.data_dir);
        match crate::voices::find_voice(&voices, query) {
            Some(v) => {
                self.voice_spec = VoiceSpec::by_name(&v.language);
                true
            }
            None => false,
        }
    }

    /// Set a synthesis parameter (absolute value).
    ///
    /// Equivalent to `espeak_ng_SetParameter(parameter, value, /*relative=*/0)`.
    ///
    /// # Panics
    /// Does not panic; silently clamps out-of-range values.
    pub fn set_parameter(&mut self, param: Parameter, value: i32) {
        match param {
            Parameter::Rate => self.rate = value.clamp(80, 450) as u32,
            Parameter::Volume => self.volume = value.clamp(0, 200) as u32,
            Parameter::Pitch => self.pitch = value.clamp(0, 100) as u32,
            Parameter::Range => self.range = value.clamp(0, 100) as u32,
            Parameter::WordGap => self.word_gap = value,
            // `Punctuation`: 0 = off, non-zero = announce all punctuation.  Use
            // [`set_punctuation_list`] to restrict to specific characters.
            Parameter::Punctuation => {
                self.punct = (value != 0).then(Vec::new);
            }
            Parameter::Capitals => self.capitals = value.clamp(0, 255) as u8,
            Parameter::SsmlBreak => self.ssml_break = value.clamp(0, 10_000) as u32,
        }
    }

    /// Set a parameter relative to its current value.
    ///
    /// Equivalent to `espeak_ng_SetParameter(parameter, value, /*relative=*/1)`.
    pub fn set_parameter_relative(&mut self, param: Parameter, delta: i32) {
        let current = self.get_parameter(param);
        self.set_parameter(param, current + delta);
    }

    /// Get the current value of a parameter.
    ///
    /// Equivalent to `espeak_GetParameter(parameter, /*current=*/1)`.
    pub fn get_parameter(&self, param: Parameter) -> i32 {
        match param {
            Parameter::Rate => self.rate as i32,
            Parameter::Volume => self.volume as i32,
            Parameter::Pitch => self.pitch as i32,
            Parameter::Range => self.range as i32,
            Parameter::WordGap => self.word_gap,
            Parameter::Punctuation => self.punct.is_some() as i32,
            Parameter::Capitals => self.capitals as i32,
            Parameter::SsmlBreak => self.ssml_break as i32,
        }
    }

    /// Restrict `--punct` to specific characters, or clear the restriction.
    ///
    /// `Some(chars)` announces only those punctuation characters by name;
    /// `Some(empty)` announces all; `None` disables announcement.  Mirrors
    /// `espeak_ng_SetPunctuationList`.
    pub fn set_punctuation_list(&mut self, chars: Option<Vec<char>>) {
        self.punct = chars;
    }

    /// Use an explicit `pitch <base> <range>` instead of the one the data
    /// directory holds for this language — the acoustic half of reading a voice
    /// definition from a file (`--load`).  `None` restores the lookup.
    pub fn set_voice_pitch(&mut self, pitch: Option<(i32, i32)>) {
        self.voice_pitch = pitch;
    }

    /// Suppress (or restore) the end-of-utterance trailing silence (`-z`).
    pub fn set_no_final_pause(&mut self, value: bool) {
        self.no_final_pause = value;
    }

    /// Return the sample rate of the synthesizer in Hz.
    ///
    /// Always returns 22 050 for the current implementation.
    ///
    /// Equivalent to `espeak_ng_GetSampleRate()`.
    pub const fn sample_rate(&self) -> u32 {
        22050
    }

    // ── Text → phonemes ──────────────────────────────────────────────────

    /// Translate text to an IPA phoneme string.
    ///
    /// Equivalent to `espeak_TextToPhonemes()` with `espeakPHONEMES_IPA` flag,
    /// or running:
    /// ```shell
    /// espeak-ng -v en -q --ipa "hello"
    /// ```
    ///
    /// # Errors
    /// Returns [`Error::VoiceNotFound`] if the voice data files cannot be
    /// found in the configured data directory.
    ///
    /// # Example
    /// ```rust,no_run
    /// let mut engine = espeak_ng::EspeakNg::new("en")?;
    /// assert_eq!(engine.text_to_phonemes("hello world")?, "hɛlˈəʊ wˈɜːld");
    /// # Ok::<(), espeak_ng::Error>(())
    /// ```
    pub fn text_to_phonemes(&self, text: &str) -> Result<String> {
        let translator = self.make_translator()?;
        translator.text_to_ipa(text)
    }

    /// Translate text to IPA, one entry per source word.
    ///
    /// Rust form of upstream's proposed `espeak_TextToWordPhonemePairs`
    /// (PR #2533).  See [`crate::translate::Translator::text_to_ipa_words`].
    pub fn text_to_phoneme_words(&self, text: &str) -> Result<Vec<crate::translate::WordPhonemes>> {
        self.make_translator()?.text_to_ipa_words(text)
    }

    /// Translate text to IPA and report how the last clause ended.
    ///
    /// Rust form of upstream's `espeak_TextToPhonemesWithTerminator` (1.53.0).
    /// See [`crate::translate::Translator::text_to_ipa_with_terminator`].
    pub fn text_to_phonemes_with_terminator(
        &self,
        text: &str,
    ) -> Result<(String, crate::translate::ClauseTerminator)> {
        let translator = self.make_translator()?;
        translator.text_to_ipa_with_terminator(text)
    }

    /// Translate text to IPA clause by clause, with how each clause ended.
    ///
    /// Rust form of calling upstream's `espeak_TextToPhonemesWithTerminator`
    /// until the text runs out.
    /// See [`crate::translate::Translator::text_to_ipa_clauses`].
    pub fn text_to_phoneme_clauses(
        &self,
        text: &str,
    ) -> Result<Vec<crate::translate::PhonemeClause>> {
        self.make_translator()?.text_to_ipa_clauses(text)
    }

    /// Translate text to phonemes as IPA or as eSpeak's ASCII mnemonics, with
    /// an optional separator between phonemes and tie inside them — C's
    /// `espeak_TextToPhonemes` with its `phonememode`, and `espeak-ng -x`.
    /// Clauses are separated by newlines.
    pub fn text_to_phonemes_formatted(&self, text: &str, format: PhonemeFormat) -> Result<String> {
        let mut translator = self.make_translator()?;
        translator.options.ipa_separator = format.separator;
        translator.options.ipa_tie = format.tie;
        if format.ipa {
            return translator.text_to_ipa(text);
        }
        let codes = translator.translate_to_codes_tonic(text, true)?;
        let mut phdata = self.load_phdata()?;
        let lang = translator.options.lang.clone();
        crate::translate::select_phoneme_table(&mut phdata, &self.data_dir, &lang)?;
        Ok(crate::translate::mnemonics::phoneme_mnemonics(
            &codes,
            &phdata,
            format.separator,
            format.tie,
            &self.data_dir,
            &lang,
        ))
    }

    /// Translate text to IPA with configurable output formatting.
    ///
    /// Stress marks are retained in all modes. Use [`TextToPhonemesOptions::default`]
    /// for output equivalent to [`EspeakNg::text_to_phonemes`].
    pub fn text_to_phonemes_with_options(
        &self,
        text: &str,
        options: TextToPhonemesOptions,
    ) -> Result<String> {
        let translator = self.make_translator()?;
        translator.text_to_ipa_with_options(
            text,
            options.preserve_punctuation,
            options.flatten_clauses,
            options.markup,
            true,
        )
    }

    /// Translate text to IPA formatted for phonemizer-based TTS pipelines.
    ///
    /// Input punctuation is retained and clause separators are flattened to
    /// spaces.
    pub fn text_to_phonemes_phonemizer(&self, text: &str) -> Result<String> {
        self.text_to_phonemes_with_options(
            text,
            TextToPhonemesOptions {
                preserve_punctuation: true,
                flatten_clauses: true,
                markup: false,
            },
        )
    }

    // ── Synthesis ────────────────────────────────────────────────────────

    /// Synthesize text to 16-bit PCM audio.
    ///
    /// Returns `(samples, sample_rate_hz)`.  The sample rate is always
    /// 22 050 Hz.  Samples are signed 16-bit mono.
    ///
    /// Equivalent to `espeak_ng_Synthesize()` in `AUDIO_OUTPUT_SYNCHRONOUS`
    /// mode (all audio returned at once, no callback).
    ///
    /// # Errors
    /// Returns [`Error::VoiceNotFound`] if the phoneme data files are absent.
    ///
    /// # Example
    /// ```rust,no_run
    /// let engine = espeak_ng::EspeakNg::new("en")?;
    /// let (samples, rate) = engine.synth("hello world")?;
    /// assert_eq!(rate, 22050);
    /// assert!(!samples.is_empty());
    /// # Ok::<(), espeak_ng::Error>(())
    /// ```
    pub fn synth(&self, text: &str) -> Result<(PcmBuffer, u32)> {
        let rate = self.sample_rate();

        // Fast path: no sound icons and no markup → single utterance, unchanged.
        if self.soundicons.is_empty() && !self.markup {
            return Ok((self.apply_post_fx(self.synth_text(text)?), rate));
        }

        // Split into speakable runs and sound-icon events, then render each:
        // text runs go through the normal pipeline; icons are spliced in with a
        // 10 ms lead-in pause (mirroring C's `DoPause(10)` before `EMBED_I`).
        let mut table = self.soundicons.clone();
        let base = self.soundicon_base_dir();
        let pieces = crate::soundicon::split_pieces(text, &mut table, &base, self.markup);
        let pause = rate as usize / 100;

        let mut out: PcmBuffer = Vec::new();
        let n_pieces = pieces.len();
        for (pi, piece) in pieces.into_iter().enumerate() {
            let is_last = pi + 1 == n_pieces;
            match piece {
                crate::soundicon::Piece::Text(t) => {
                    // In markup mode the run still holds SSML tags (all but
                    // `<audio>`, which was already extracted); process them to
                    // plain speech text so they are not spoken literally — strips
                    // tags, decodes entities, applies `<say-as>` spelling/`<sub>`
                    // and the interpret modes (ordinal/date/time).
                    let t = if self.markup {
                        crate::translate::ssml_to_speech_text_opts(
                            &t,
                            self.voice_spec.effective_lang(),
                            self.ssml_break,
                        )
                    } else {
                        t
                    };
                    if !t.trim().is_empty() {
                        let mut s = self.synth_text(&t)?;
                        // Each text run carries its own end-of-utterance trailing
                        // silence; drop it for non-final runs so splicing icons in
                        // doesn't accumulate long internal gaps.
                        if !is_last {
                            trim_trailing_silence(&mut s);
                        }
                        out.extend_from_slice(&s);
                    }
                }
                crate::soundicon::Piece::Icon(idx) => {
                    out.extend(std::iter::repeat(0i16).take(pause));
                    out.extend(crate::soundicon::scale_icon_samples(table.samples(idx)));
                }
            }
        }
        Ok((self.apply_post_fx(out), rate))
    }

    /// Apply the post-synthesis libsonic tempo/pitch scaling to a rendered PCM
    /// buffer.  A no-op (returns the buffer unchanged) when both factors are
    /// `1.0`, so the default path is byte-identical.
    fn apply_post_fx(&self, pcm: PcmBuffer) -> PcmBuffer {
        let rate = self.sample_rate();
        let pcm = if (self.post_tempo - 1.0).abs() > 1e-3 {
            crate::synthesize::tempo::change_tempo(&pcm, self.post_tempo, rate)
        } else {
            pcm
        };
        let pcm = if (self.post_pitch - 1.0).abs() > 1e-3 {
            crate::synthesize::tempo::change_pitch(&pcm, self.post_pitch, rate)
        } else {
            pcm
        };
        pcm
    }

    /// Synthesize a plain (icon-free) text run through the normal pipeline.
    fn synth_text(&self, text: &str) -> Result<PcmBuffer> {
        let translator = self.make_translator()?;
        let mut phdata = self.load_phdata()?;
        // A regional locale may have no phoneme table of its own
        // (`en-gb-scotland`, `pt-br`); `select_phoneme_table` honours the
        // voice's `phonemes` directive and then falls back to the base
        // subtag, where `select_table_by_name` simply fails.
        crate::translate::select_phoneme_table(
            &mut phdata,
            &self.data_dir,
            self.voice_spec.effective_lang(),
        )
        .map_err(|_| Error::VoiceNotFound(self.voice_spec.effective_lang().to_string()))?;

        // A run of sentences at a time, as [`synth_streaming`] reads it, so
        // the two agree sample for sample.
        //
        // [`synth_streaming`]: Self::synth_streaming
        let (grammar, runs) = translator.sentence_runs(text, STREAM_RUN_BYTES)?;
        let mut codes = Vec::new();
        for run in runs {
            let mut run_codes = translator.translate_run(text, run, &grammar)?;
            crate::translate::lend_switched_phonemes(
                &mut run_codes,
                &mut phdata,
                &self.data_dir,
                &translator.options.lang,
            );
            codes.append(&mut run_codes);
        }
        // Inline embedded commands (`\x01…P/S/A`) adjust the utterance levels.
        let voice = self.make_voice_params_levels(self.rate, self.pitch, self.volume);
        let synth = Synthesizer::new(voice);
        synth.synthesize_codes(&codes, &phdata)
    }

    /// Synthesize text and also return the associated [`SynthEvent`] stream —
    /// the equivalent of `espeak_ng_Synthesize()` with an `espeak_SetSynthCallback`
    /// registered, providing word/sentence timing alongside the PCM.
    ///
    /// For the plain-text path this yields a `Sentence` event per clause, one
    /// [`EventKind::Word`] per spoken word (with its start time in the audio,
    /// its source span, and its sample offset), and `End`/`MsgTerminated`.
    /// A trailing clause boundary (the final `.`) opens no sentence and no
    /// phantom word in the end-of-utterance silence.  When sound icons or
    /// SSML markup are present the audio is spliced piece by piece, but each
    /// run's timings are still measured and offset through the splice, and
    /// SSML `<mark>`s are anchored to the measured word boundaries of their
    /// run (see `synth_spliced_with_events`).
    ///
    /// # Note on `text_position`
    /// The audio timing is exact.  Source spans come from the translator's
    /// per-token tracking: each spoken word carries the span of the source
    /// token that produced it, so a token expanding to several spoken
    /// code-words (numbers, abbreviations, multi-word dictionary entries)
    /// shares its span across its words — as C's `sourceix` events do —
    /// instead of shifting the following words.  When a token cannot be
    /// located in the input (the rewriting passes created or renamed it),
    /// its span falls back to pairing scanned word starts by index, so
    /// consumers that need certainty should still validate the span
    /// against the text — [`SynthEvent::word_text`] returns `None` outside
    /// one.  Through SSML, spans are mapped back to byte offsets in the
    /// original markup source (segments an interpret mode rewrites map to
    /// their segment's start).
    ///
    /// For boundary-shaped timings (word text + start/end) see
    /// [`synth_with_word_events`](Self::synth_with_word_events).
    pub fn synth_with_events(&self, text: &str) -> Result<(PcmBuffer, u32, Vec<SynthEvent>)> {
        let rate = self.sample_rate();

        // Icon/markup splicing: render piece by piece like [`synth`](Self::synth)
        // but keep each run's measured word/sentence timings, offset by the
        // audio already spliced in, and SSML `<mark>` times anchored to those
        // measured word boundaries (see `synth_spliced_with_events`).
        if !self.soundicons.is_empty() || self.markup {
            return self.synth_spliced_with_events(text);
        }

        let (samples, word_marks, sentence_marks, word_spans, sentence_spans) =
            self.synth_text_with_marks(text)?;
        // The tempo/pitch post-pass changes the buffer length, so the sample
        // offsets recorded during synthesis no longer address the audio the
        // caller receives — rescale them (upstream #2470: "rescale event sample
        // positions after libsonic compresses the buffer").  `synth()` already
        // applies this pass, so without it the event path also returned audio
        // that differed from `synth()` for the same text.
        let raw_len = samples.len();
        let samples = self.apply_post_fx(samples);
        let time_scale = if raw_len == 0 {
            1.0
        } else {
            samples.len() as f64 / raw_len as f64
        };
        // Marks were recorded against the pre-scaling buffer; the final length
        // is already in post-fx samples.
        let mark_sample = |s: usize| (s as f64 * time_scale) as usize;
        let end_sample = samples.len();

        let events = build_events(
            text,
            &word_marks,
            &sentence_marks,
            &word_spans,
            sentence_spans.as_deref(),
            mark_sample,
            end_sample,
            rate,
        );
        Ok((samples, rate, events))
    }

    /// The spliced-audio sibling of [`synth_with_events`](Self::synth_with_events)
    /// for sound icons / SSML markup: renders exactly like [`synth`](Self::synth)
    /// (same pieces, same order, same audio), but each text run goes through
    /// the tracked event path, so its word/sentence timings are *measured*
    /// and offset by everything spliced before them (icon pauses and samples
    /// included, trailing-silence trims included).
    ///
    /// Source spans are reported against the original input: a run's plain
    /// text is mapped back through the SSML walker (`char → byte offset`), so
    /// a word after `<voice>`/`<mark>` tags carries its offset in the SSML
    /// source, and [`SynthEvent::word_text`] slices that source.  SSML
    /// `<mark>`s are timed from the measured word boundaries of their run —
    /// at the following word's onset, prorated only when a mark falls inside
    /// a word — instead of being interpolated over the whole utterance.
    /// Segments an interpret mode rewrites (English ordinal/date/time) map
    /// to their segment's start span (see
    /// `ssml_to_speech_text_with_map`).
    fn synth_spliced_with_events(&self, text: &str) -> Result<(PcmBuffer, u32, Vec<SynthEvent>)> {
        let rate = self.sample_rate();
        let mut table = self.soundicons.clone();
        let base_dir = self.soundicon_base_dir();
        let pieces = crate::soundicon::split_pieces(text, &mut table, &base_dir, self.markup);
        let pause = rate as usize / 100;

        let mut out: PcmBuffer = Vec::new();
        let mut events: Vec<SynthEvent> = Vec::new();
        let mut word_index: u32 = 0;
        let mut opened_sentence = false;
        let mut cursor = 0usize;
        let n_pieces = pieces.len();

        let ev = |kind, text_position, length, sample| SynthEvent {
            kind,
            text_position,
            length,
            sample,
            audio_position_ms: SynthEvent::ms_at(sample, rate),
        };

        for (pi, piece) in pieces.into_iter().enumerate() {
            let is_last = pi + 1 == n_pieces;
            match piece {
                crate::soundicon::Piece::Text(t) => {
                    // Locate this run in the original input (runs are in
                    // order); its map entries are relative to the run.
                    let piece_start = text
                        .get(cursor..)
                        .and_then(|rest| rest.find(&t))
                        .map_or(cursor, |i| cursor + i);
                    cursor = (piece_start + t.len()).min(text.len());

                    let (conv, rel_map) = if self.markup {
                        crate::translate::ssml_to_speech_text_with_map(
                            &t,
                            self.voice_spec.effective_lang(),
                            self.ssml_break,
                        )
                    } else {
                        let m: Vec<usize> = t.char_indices().map(|(i, _)| i).collect();
                        (t.clone(), m)
                    };
                    // Absolute (original-input) offset of each conv char.
                    let abs_map: Vec<usize> = rel_map
                        .iter()
                        .map(|&r| (piece_start + r).min(text.len()))
                        .collect();
                    let piece_end = (piece_start + t.len()).min(text.len());
                    let map_span = |span: (usize, usize)| -> (usize, usize) {
                        let ci0 = char_idx_at(&conv, span.0);
                        let ci1 = char_idx_at(&conv, span.0.saturating_add(span.1));
                        match abs_map.get(ci0) {
                            None => (text.len(), 0),
                            Some(&start) => {
                                if span.1 == 0 || ci1 <= ci0 {
                                    return (start, 0);
                                }
                                // Text substituted for a source span (a
                                // `<sub alias>` word, an entity decoding):
                                // every char maps to the span's start, so
                                // the span runs to the next mapped char (or
                                // the piece end) — covering the element or
                                // entity that produced the word.
                                if ci1 - ci0 > 1
                                    && abs_map
                                        .get(ci0..ci1)
                                        .is_some_and(|run| run.iter().all(|&m| m == start))
                                {
                                    // To the next distinctly-mapped char (the
                                    // chars the walker inserted around the
                                    // substitution share its offset), else
                                    // the piece end.
                                    let end = abs_map
                                        .iter()
                                        .skip(ci1)
                                        .copied()
                                        .find(|&m| m > start)
                                        .unwrap_or(piece_end);
                                    return (start, end.saturating_sub(start));
                                }
                                let last = abs_map.get(ci1 - 1).copied().unwrap_or(text.len());
                                let end = last
                                    .saturating_add(byte_len_of_char_at(text, last))
                                    .min(text.len());
                                (start, end.saturating_sub(start))
                            }
                        }
                    };

                    if conv.trim().is_empty() {
                        continue;
                    }
                    let (run_pcm, word_marks, sentence_marks, word_spans, sentence_spans) =
                        self.synth_text_with_marks(&conv)?;
                    let mut run = run_pcm;
                    if !is_last {
                        trim_trailing_silence(&mut run);
                    }
                    let run_base = out.len();

                    // Sentence events for this run's later clauses.
                    for (si, &start) in sentence_marks.iter().enumerate() {
                        let mapped = match sentence_spans.as_deref().and_then(|ss| ss.get(si)) {
                            Some(&span) => Some(map_span(span).0),
                            None => word_marks
                                .iter()
                                .position(|&w| w >= start)
                                .and_then(|wi| word_spans.get(wi).copied())
                                .map(map_span)
                                .map(|s| s.0),
                        };
                        if let Some(pos) = mapped {
                            events.push(ev(EventKind::Sentence, pos, 0, run_base + start));
                        }
                    }
                    // Word events, opening the utterance's first sentence.
                    for (wi, &start) in word_marks.iter().enumerate() {
                        let span = word_spans.get(wi).copied().unwrap_or((0, 0));
                        let (pos, len) = map_span(span);
                        if !opened_sentence {
                            events.push(ev(EventKind::Sentence, pos, 0, run_base + start));
                            opened_sentence = true;
                        }
                        events.push(ev(EventKind::Word(word_index), pos, len, run_base + start));
                        word_index += 1;
                    }
                    // SSML marks, timed from this run's measured words.
                    if self.markup {
                        let (_segs, marks, _m) =
                            crate::translate::ssml::process_markup_with_map(&t, self.ssml_break);
                        for m in marks {
                            let sample = mark_sample_in_run(
                                m.position,
                                &conv,
                                &word_spans,
                                &word_marks,
                                run_base,
                                run.len(),
                            );
                            let pos = abs_map.get(m.position).copied().unwrap_or(text.len());
                            events.push(ev(EventKind::Mark(m.name), pos, 0, sample));
                        }
                    }
                    out.extend_from_slice(&run);
                }
                crate::soundicon::Piece::Icon(idx) => {
                    out.extend(std::iter::repeat(0i16).take(pause));
                    out.extend(crate::soundicon::scale_icon_samples(table.samples(idx)));
                }
            }
        }

        // Rescale marks into the post-fx buffer, like the plain path.
        let raw_len = out.len();
        let samples = self.apply_post_fx(out);
        let scale = if raw_len == 0 {
            1.0
        } else {
            samples.len() as f64 / raw_len as f64
        };
        for e in &mut events {
            e.sample = (e.sample as f64 * scale) as usize;
            e.audio_position_ms = SynthEvent::ms_at(e.sample, rate);
        }
        events.sort_by_key(|e| e.sample);
        if !opened_sentence {
            events.insert(0, ev(EventKind::Sentence, 0, 0, 0));
        }
        events.push(ev(EventKind::End, text.len(), 0, samples.len()));
        events.push(ev(EventKind::MsgTerminated, text.len(), 0, samples.len()));
        Ok((samples, rate, events))
    }

    /// Synthesize text and return one [`WordEvent`] per spoken word — word
    /// text, source span, and start/end timing in both samples and
    /// milliseconds — alongside the PCM.
    ///
    /// This is the boundary-shaped view of [`synth_with_events`](Self::synth_with_events)
    /// (the same events, grouped): what a consumer highlighting words as they
    /// are spoken needs, without re-deriving spans and ends itself.  Word
    /// events are present on every path — plain text, sound-icon splicing,
    /// and SSML markup (with spans mapped back to the markup source) — in
    /// audio order.  A word a token expands into several spoken pieces
    /// repeats the token's span, so `text` may repeat for expansions.
    ///
    /// The last word's `end_*` is the end of the audio (trailing pause
    /// included), matching the `End` event.
    ///
    /// # Errors
    /// Same as [`synth`](Self::synth).
    pub fn synth_with_word_events(&self, text: &str) -> Result<(PcmBuffer, u32, Vec<WordEvent>)> {
        let (samples, rate, events) = self.synth_with_events(text)?;
        let total = samples.len();
        let words: Vec<&SynthEvent> = events
            .iter()
            .filter(|e| matches!(e.kind, EventKind::Word(_)))
            .collect();
        let mut out = Vec::with_capacity(words.len());
        for (i, ev) in words.iter().enumerate() {
            let EventKind::Word(index) = ev.kind else {
                continue;
            };
            let end_sample = words.get(i + 1).map_or(total, |next| next.sample);
            out.push(WordEvent {
                text: ev.word_text(text).unwrap_or("").to_string(),
                index,
                byte_offset: ev.text_position,
                byte_len: ev.length,
                start_sample: ev.sample,
                end_sample,
                start_ms: ev.audio_position_ms,
                end_ms: SynthEvent::ms_at(end_sample, rate),
            });
        }
        Ok((samples, rate, out))
    }

    /// Choose the seed for the unvoiced-noise generator
    /// (`espeak_ng_SetRandSeed`; the CLI's `-D`).
    ///
    /// Unlike C — which seeds from `time(NULL)` at startup and uses `-D` to pin
    /// the seed to 1 — this port never seeds from the clock, so its output is
    /// already reproducible run to run.  Setting a seed therefore *selects* a
    /// noise sequence rather than making one repeatable; `1` reproduces what
    /// upstream's `-D` uses.
    pub fn set_rand_seed(&mut self, seed: u32) {
        self.rand_seed = seed;
    }

    /// Synthesize several utterances in parallel across the rayon thread pool.
    ///
    /// Each utterance is rendered independently, so the results are exactly what
    /// calling [`synth`](Self::synth) on each in turn would produce — this only
    /// changes how long it takes.  Results are returned in input order, with a
    /// per-item `Result` so one bad input doesn't sink the batch.
    ///
    /// Requires the `parallel` feature.
    ///
    /// ```no_run
    /// # use espeak_ng::EspeakNg;
    /// # #[cfg(feature = "parallel")] {
    /// let engine = EspeakNg::new("en")?;
    /// let results = engine.synth_many(&["one", "two", "three"]);
    /// assert_eq!(results.len(), 3);
    /// # }
    /// # Ok::<(), espeak_ng::Error>(())
    /// ```
    #[cfg(feature = "parallel")]
    pub fn synth_many<S>(&self, texts: &[S]) -> Vec<Result<(PcmBuffer, u32)>>
    where
        S: AsRef<str> + Sync,
    {
        use rayon::prelude::*;
        texts.par_iter().map(|t| self.synth(t.as_ref())).collect()
    }

    /// Synthesize `text` incrementally *and* deliver its events.
    ///
    /// Like [`synth_streaming`](Self::synth_streaming), but the callback also
    /// receives the utterance's [`SynthEvent`]s — non-empty only on the final
    /// chunk, since word and sentence timings are not known until the whole
    /// utterance is rendered.  This is what [`AsyncSynth`] uses, so a queued
    /// utterance starts producing audio after its first clause rather than after
    /// its last.
    ///
    /// [`AsyncSynth`]: crate::async_synth::AsyncSynth
    pub fn synth_streaming_with_events<F>(&self, text: &str, mut callback: F) -> Result<u32>
    where
        F: FnMut(&[i16], bool, &[SynthEvent]) -> bool,
    {
        let rate = self.sample_rate();
        let post_fx = (self.post_tempo - 1.0).abs() > 1e-3 || (self.post_pitch - 1.0).abs() > 1e-3;

        // The same cases `synth_streaming` can't split, plus anything needing
        // the post-fx pass over the whole buffer.
        if !self.soundicons.is_empty() || self.markup || post_fx {
            let (samples, _, events) = self.synth_with_events(text)?;
            callback(&samples, true, &events);
            return Ok(rate);
        }

        let translator = self.make_translator()?;
        let mut phdata = self.load_phdata()?;
        crate::translate::select_phoneme_table(
            &mut phdata,
            &self.data_dir,
            self.voice_spec.effective_lang(),
        )
        .map_err(|_| Error::VoiceNotFound(self.voice_spec.effective_lang().to_string()))?;
        let (mut codes, tokens) = translator.translate_to_codes_with_token_spans(text)?;
        crate::translate::lend_switched_phonemes(
            &mut codes,
            &mut phdata,
            &self.data_dir,
            &translator.options.lang,
        );
        let synth =
            Synthesizer::new(self.make_voice_params_levels(self.rate, self.pitch, self.volume));

        let mut emitted = 0usize;
        let mut stopped = false;
        let (tail, word_marks, sentence_marks) = {
            let mut sink = |chunk: &[i16], _final: bool| -> bool {
                emitted += chunk.len();
                let stop = callback(chunk, false, &[]);
                stopped |= stop;
                stop
            };
            synth.synthesize_codes_streaming_with_marks(&codes, &phdata, &mut sink)?
        };
        if stopped {
            return Ok(rate);
        }

        let end_sample = emitted + tail.len();
        let (word_spans, sentence_spans) = event_token_spans(
            text,
            &tokens,
            &codes,
            word_marks.len(),
            sentence_marks.len(),
        );
        let events = build_events(
            text,
            &word_marks,
            &sentence_marks,
            &word_spans,
            sentence_spans.as_deref(),
            |s: usize| s,
            end_sample,
            rate,
        );
        callback(&tail, true, &events);
        Ok(rate)
    }

    /// Synthesize `text`, delivering the audio **incrementally** — one callback
    /// per clause, as soon as that clause is rendered — instead of returning the
    /// whole utterance at once.
    ///
    /// The callback receives `(samples, is_final)` and returns `true` to stop.
    /// Concatenating every chunk gives exactly what [`synth`](Self::synth)
    /// returns, so this is a pure latency win: the first audio is ready after
    /// the first clause rather than after the last.  The text is translated a
    /// run of sentences at a time as well, so how soon the first chunk comes
    /// doesn't depend on how long the text is.  Returns the sample rate.
    ///
    /// Falls back to a single final chunk when the text needs the non-streaming
    /// path (sound icons or SSML markup, which splice audio out of order).
    ///
    /// ```no_run
    /// # use espeak_ng::EspeakNg;
    /// let engine = EspeakNg::new("en")?;
    /// let mut first_chunk_samples = 0;
    /// engine.synth_streaming("One. Two. Three.", |samples, _is_final| {
    ///     if first_chunk_samples == 0 { first_chunk_samples = samples.len(); }
    ///     false // keep going
    /// })?;
    /// # Ok::<(), espeak_ng::Error>(())
    /// ```
    pub fn synth_streaming<F>(&self, text: &str, mut callback: F) -> Result<u32>
    where
        F: FnMut(&[i16], bool) -> bool,
    {
        let rate = self.sample_rate();
        let post_fx = (self.post_tempo - 1.0).abs() > 1e-3 || (self.post_pitch - 1.0).abs() > 1e-3;

        // Icon/markup splicing reorders audio, and the tempo/pitch post-pass
        // works on the whole buffer — neither can be delivered clause by clause,
        // so those cases fall back to one final chunk.
        if !self.soundicons.is_empty() || self.markup || post_fx {
            let (samples, _) = self.synth(text)?;
            callback(&samples, true);
            return Ok(rate);
        }

        let translator = self.make_translator()?;
        let mut phdata = self.load_phdata()?;
        crate::translate::select_phoneme_table(
            &mut phdata,
            &self.data_dir,
            self.voice_spec.effective_lang(),
        )
        .map_err(|_| Error::VoiceNotFound(self.voice_spec.effective_lang().to_string()))?;

        // Translate and render a run of sentences at a time: the first clause
        // plays after translating only the first sentence, however long the
        // text.  Each clause sounds the same whatever follows it, so this is
        // still exactly what `synth` gives.
        let synth =
            Synthesizer::new(self.make_voice_params_levels(self.rate, self.pitch, self.volume));
        let (grammar, runs) = translator.sentence_runs(text, STREAM_RUN_BYTES)?;
        let mut parts = crate::synthesize::PartRenderer::new(&synth);
        for run in runs {
            let mut codes = translator.translate_run(text, run, &grammar)?;
            crate::translate::lend_switched_phonemes(
                &mut codes,
                &mut phdata,
                &self.data_dir,
                &translator.options.lang,
            );
            if parts.feed(&codes, &phdata, &mut callback)? {
                return Ok(rate);
            }
        }
        parts.finish(&mut callback);
        Ok(rate)
    }

    /// Plain-text render (like [`synth_text`](Self::synth_text)) that also
    /// returns each spoken word's and sentence's start sample offset, and
    /// each mark's source span (`(offset, length)` in `text`, parallel to the
    /// marks; sentence spans are `None` when they could not be aligned and
    /// are derived from the words by the caller).
    fn synth_text_with_marks(&self, text: &str) -> Result<MarkedRender> {
        let translator = self.make_translator()?;
        let mut phdata = self.load_phdata()?;
        crate::translate::select_phoneme_table(
            &mut phdata,
            &self.data_dir,
            self.voice_spec.effective_lang(),
        )
        .map_err(|_| Error::VoiceNotFound(self.voice_spec.effective_lang().to_string()))?;

        let (mut codes, tokens) = translator.translate_to_codes_with_token_spans(text)?;
        crate::translate::lend_switched_phonemes(
            &mut codes,
            &mut phdata,
            &self.data_dir,
            &translator.options.lang,
        );
        let voice = self.make_voice_params_levels(self.rate, self.pitch, self.volume);
        let synth = Synthesizer::new(voice);
        let (pcm, word_marks, sentence_marks) =
            synth.synthesize_codes_with_marks(&codes, &phdata)?;
        let (word_spans, sentence_spans) = event_token_spans(
            text,
            &tokens,
            &codes,
            word_marks.len(),
            sentence_marks.len(),
        );
        Ok((pcm, word_marks, sentence_marks, word_spans, sentence_spans))
    }

    // ── Info ─────────────────────────────────────────────────────────────

    /// Return the version string of this port.
    ///
    /// Equivalent to `espeak_Info(NULL)`.
    pub fn version() -> &'static str {
        env!("CARGO_PKG_VERSION")
    }

    /// Return the path to the espeak-ng data directory in use.
    pub fn data_path(&self) -> &Path {
        &self.data_dir
    }

    /// Return the currently active voice specification.
    pub fn current_voice(&self) -> &VoiceSpec {
        &self.voice_spec
    }

    // ── Helpers ──────────────────────────────────────────────────────────

    fn make_translator(&self) -> Result<Translator> {
        let mut t = Translator::new(self.voice_spec.effective_lang(), Some(&self.data_dir))?;
        // Carry the runtime text options through to the audio path so `-g`,
        // `-k` and `--punct` affect synthesis, not just `-x`/`--ipa`.
        t.options.word_gap = self.word_gap;
        t.options.capitals = self.capitals;
        t.options.punct = self.punct.clone();
        Ok(t)
    }

    fn load_phdata(&self) -> Result<PhonemeData> {
        PhonemeData::load(&self.data_dir).map_err(|_| {
            Error::VoiceNotFound(format!(
                "phoneme data not found in {}",
                self.data_dir.display()
            ))
        })
    }

    fn make_voice_params_levels(&self, rate: u32, pitch: u32, volume: u32) -> VoiceParams {
        let variant = self
            .voice_spec
            .variant
            .as_ref()
            .and_then(|name| crate::voices::load_variant(&self.data_dir, name));
        let language =
            crate::voices::voice_acoustics(&self.data_dir, self.voice_spec.effective_lang());
        // Map rate (wpm) to `speed_percent` through upstream's `speed_lookup`
        // curve rather than linearly: `175 / wpm` over-stretched below ~100 wpm,
        // where upstream's curve flattens towards its 80 wpm floor.  A larger
        // duration factor means a *smaller* `speed_percent`.
        // The voice's own `speed <percent>` scales the rate.
        let speed = variant
            .as_ref()
            .or(language.as_ref())
            .and_then(|vp| vp.speed);
        let rate_spoken = rate.saturating_mul(speed.filter(|&s| s > 0).unwrap_or(100)) / 100;
        let speed_percent = {
            let f = crate::synthesize::setlengths::speed_duration_factor(rate_spoken);
            ((100.0 / f).round() as u32).clamp(20, 800)
        };
        // `speed_duration_factor` already carries the calibration, so the
        // synthesizer's `100 / speed_percent` is the whole factor.
        // Base pitch, the way C derives it: the voice's `pitch <pitch1> <pitch2>`
        // line gives `pitch_base = (pitch1 - 9)` Hz (default `82 118` → 73 Hz),
        // scaled by `pitch_adjust_tab[user pitch]` (50 → unity).  The port used
        // to map the parameter straight onto an F0, which put every voice ~35 Hz
        // above upstream once real intonation drove the contour.
        // The default voice's `pitch` line, which C's `VoiceReset` encodes as
        // `pitch_base = 0x47000` = `(80 - 9) << 12` and `pitch_range = 4104` =
        // `(118 - 80) * 108`.  Deriving the reference from these instead of
        // repeating a literal is upstream #2524: the `82` in C's
        // `formant_factor` formula no longer matches its own default.
        const DEFAULT_PITCH_BASE: i32 = 0x47000;
        const DEFAULT_PITCH_RANGE: i32 = 4104;
        const DEFAULT_PITCH1: f64 = ((DEFAULT_PITCH_BASE >> 12) + 9) as f64;
        const DEFAULT_PITCH2: f64 = DEFAULT_PITCH1 + (DEFAULT_PITCH_RANGE as f64) / 108.0;

        // A voice file may declare its own `pitch <base> <range>`.
        let (voice_pitch1, voice_pitch2) = match self.voice_pitch.or_else(|| {
            crate::voices::voice_pitch(&self.data_dir, self.voice_spec.effective_lang())
        }) {
            Some((p1, p2)) => (p1 as f64, p2 as f64),
            None => (DEFAULT_PITCH1, DEFAULT_PITCH2),
        };
        let mut pitch_hz =
            crate::synthesize::intonation::base_pitch_hz(voice_pitch1, pitch).round() as u32;
        let pitch_range_units = (voice_pitch2 - voice_pitch1) * 108.0;
        // `formant_factor`: a voice pitched away from the default has a
        // correspondingly different vocal-tract length, so its formants shift.
        let mut formant_factor = {
            let factor = (voice_pitch1 - DEFAULT_PITCH1) / DEFAULT_PITCH1;
            ((1.0 + factor / 4.0) * 256.0).round() as i32
        };

        // Apply a `+variant` voice's acoustic modifiers (pitch + per-formant
        // frequency/height/width scaling), if one is selected and its file
        // parses.  The no-variant path is unchanged.
        let mut formants = crate::synthesize::wavegen::FormantScale::default();
        let defaults = VoiceParams::default();
        let (mut roughness, mut flutter_amp) = (defaults.roughness, defaults.flutter_amp);
        let (mut breath, mut breathw) = (defaults.breath, defaults.breathw);
        let mut consonant_amp = defaults.consonant_amp;
        let (mut echo_delay_samples, mut echo_amp) = (0usize, 0i32);
        let mut klatt = None;
        let mut voicing = 64;
        let mut stress_length = Vec::new();
        let mut stress_add = [0i32; 8];
        let mut stress_amps = [0i32; 8];
        let mut tone_adjust = crate::synthesize::wavegen::set_tone_adjust(
            &crate::synthesize::wavegen::DEFAULT_TONE_POINTS,
        );
        if let Some(vp) = &variant {
            pitch_hz = variant_scaled_pitch(pitch_hz, vp);
            if let Some((p1, _)) = vp.pitch {
                let factor = (p1 as f64 - DEFAULT_PITCH1) / DEFAULT_PITCH1;
                formant_factor = ((1.0 + factor / 4.0) * 256.0).round() as i32;
            }
        }
        // The stress settings add up; a variant resets the rest (`VoiceReset`).
        for vp in language.iter().chain(&variant) {
            for (amp, &a) in stress_amps.iter_mut().zip(&vp.stress_amp) {
                *amp = a.max(0);
            }
            for (to, &x) in stress_add.iter_mut().zip(&vp.stress_add) {
                *to += x.clamp(-1000, 1000);
            }
        }
        if let Some(vp) = &variant {
            stress_length.clone_from(&vp.stress_length);
        }
        if let Some(vp) = variant.or(language) {
            for f in &vp.formants {
                formants.set(f.index.into(), f.freq, f.height, f.width, f.freq_add);
            }
            if let Some((delay_ms, amp)) = vp.echo {
                if delay_ms > 0 && amp > 0 {
                    echo_delay_samples =
                        (self.sample_rate() as i64 * delay_ms as i64 / 1000).max(0) as usize;
                    // `WavegenSetEcho`: at most 100/256 of the sound.
                    echo_amp = amp.min(100);
                }
            }
            klatt = vp.klatt.filter(|source| (1..=6).contains(source));
            voicing = vp
                .voicing
                .map_or(64, |percent| percent.clamp(0, 1000) * 64 / 100);
            if let Some(flutter) = vp.flutter {
                flutter_amp = flutter.clamp(0, 1000) * 32;
            }
            if let Some(value) = vp.roughness {
                roughness = usize::try_from(value).unwrap_or(0).min(7);
            }
            consonant_amp = vp.consonants.unwrap_or(consonant_amp).clamp(0, 400);
            for (i, (to, &value)) in breath.iter_mut().skip(1).zip(&vp.breath).enumerate() {
                // Alternate formants have opposite signs.
                let value = value.clamp(-1000, 1000);
                *to = if i % 2 == 0 { -value } else { value };
            }
            for (to, &value) in breathw.iter_mut().skip(1).zip(&vp.breathw) {
                *to = value.clamp(0, 10_000);
            }
            if let Some(points) = vp.tone {
                tone_adjust = crate::synthesize::wavegen::set_tone_adjust(&points);
            }
        }
        // Map volume (0–200) to amplitude (0–100)
        let amplitude = (volume / 2).clamp(0, 100);

        let stress_lengths =
            crate::voices::voice_stress_length(&self.data_dir, self.voice_spec.effective_lang())
                .and_then(|v| {
                    let mut out = [0u32; 8];
                    // C reads eight values; a short list leaves the rest at the
                    // English default rather than at zero.
                    out.copy_from_slice(&crate::synthesize::setlengths::STRESS_LENGTHS_EN);
                    for (to, &x) in out.iter_mut().zip(&v) {
                        *to = x.max(0) as u32;
                    }
                    (v.len() >= 8).then_some(out)
                })
                .or_else(|| {
                    crate::synthesize::setlengths::stress_lengths_for(
                        self.voice_spec.effective_lang(),
                    )
                });
        // A variant's `stressLength` replaces entries, `stressAdd` adds to them.
        let stress_lengths = if stress_length.is_empty() && stress_add == [0; 8] {
            stress_lengths
        } else {
            let mut table =
                stress_lengths.unwrap_or(crate::synthesize::setlengths::STRESS_LENGTHS_EN);
            for (to, &x) in table.iter_mut().zip(&stress_length) {
                *to = u32::try_from(x).unwrap_or(0);
            }
            for (to, &x) in table.iter_mut().zip(&stress_add) {
                *to = to.saturating_add_signed(x);
            }
            Some(table)
        };

        VoiceParams {
            speed_percent,
            pitch_hz,
            pitch_range_units,
            amplitude,
            no_final_pause: self.no_final_pause,
            rand_seed: self.rand_seed,
            user_rate_wpm: rate,
            user_pitch: pitch,
            user_volume: volume,
            formant_factor,
            // `stressLength <l0…l7>` from the language's voice file, when it
            // declares one (the built-in table is English's).
            stress_lengths,
            prosody: crate::synthesize::lang_prosody::LangProsody::for_lang(
                self.voice_spec.effective_lang(),
            ),
            hakka_sandhi: self.voice_spec.effective_lang().split('-').next() == Some("hak"),
            // `intonation <n>` from the language's voice file, when it sets one
            // (upstream #1466: read the language configuration from data).
            // `intonation <n>` from the language's voice file, when it sets one
            // (upstream #1466: read the language configuration from data).
            intonation_group: crate::voices::voice_intonation(
                &self.data_dir,
                self.voice_spec.effective_lang(),
            )
            .map(usize::from)
            .unwrap_or(1),
            tone_adjust,
            formants,
            echo_delay_samples,
            echo_amp,
            klatt: klatt.is_some(),
            klatt_source: klatt.unwrap_or(1),
            voicing,
            roughness,
            flutter_amp,
            breath,
            breathw,
            consonant_amp,
            stress_amps,
            ..VoiceParams::default()
        }
    }
}

/// Scale a base pitch (Hz) by a variant voice's `pitch <base> <range>`
/// directive, relative to eSpeak's default-voice pitch base (82).
///
/// This is a **directional** mapping — a female variant (`f3`, base 140) raises
/// the pitch, a male one (`m3`, base 80) leaves it about the same — not a
/// byte-exact port of `voices.c`'s pitch math (that is oracle-gated, GAPS §11).
/// A variant with no `pitch` line returns the base unchanged.
fn variant_scaled_pitch(base_hz: u32, variant: &crate::voices::VariantParams) -> u32 {
    /// eSpeak's built-in default voice pitch base.
    const DEFAULT_PITCH_BASE: f64 = 82.0;
    match variant.pitch {
        Some((p1, _)) if p1 > 0 => {
            let scaled = base_hz as f64 * (p1 as f64 / DEFAULT_PITCH_BASE);
            scaled.round().clamp(25.0, 600.0) as u32
        }
        _ => base_hz,
    }
}

/// Char index of the char starting at or before byte offset `byte_off`
/// (a mid-char offset floors to that char's index).
fn char_idx_at(s: &str, byte_off: usize) -> usize {
    s.char_indices().take_while(|(i, _)| *i < byte_off).count()
}

/// Byte length of the char at `byte_off`, or `0` past the end.
fn byte_len_of_char_at(s: &str, byte_off: usize) -> usize {
    s.get(byte_off..)
        .and_then(|r| r.chars().next())
        .map_or(0, |c| c.len_utf8())
}

/// The sample an SSML `<mark>` at stripped-char position `mark_char` falls
/// on, from a run's measured word boundaries: the following word's onset,
/// prorated by char position only when the mark sits inside a word, and the
/// run's end when it sits past the last word.
fn mark_sample_in_run(
    mark_char: usize,
    conv: &str,
    word_spans: &[(usize, usize)],
    word_marks: &[usize],
    base: usize,
    run_len: usize,
) -> usize {
    for i in 0..word_marks.len() {
        let Some(&mark) = word_marks.get(i) else {
            break;
        };
        let (off, len) = word_spans.get(i).copied().unwrap_or((0, 0));
        let cs = char_idx_at(conv, off);
        let ce = char_idx_at(conv, off.saturating_add(len));
        if mark_char < cs {
            return base + mark;
        }
        if mark_char < ce {
            let end = word_marks.get(i + 1).copied().unwrap_or(run_len);
            if ce > cs {
                return base + mark + (mark_char - cs) * (end - mark) / (ce - cs);
            }
            return base + mark;
        }
    }
    base + run_len
}

/// Length in bytes of the word starting at `offset` (the same
/// alphanumeric/apostrophe run [`word_char_offsets`] detected), or `0` when
/// `offset` is at/past the end — C's `length` for a word whose source span
/// ran out (`text_position == text.len()`, e.g. the trailing pause).
fn word_byte_len(text: &str, offset: usize) -> usize {
    text.get(offset..).map_or(0, |rest| {
        rest.char_indices()
            .take_while(|(_, c)| c.is_alphanumeric() || *c == '\'')
            .map(|(i, c)| i + c.len_utf8())
            .last()
            .unwrap_or(0)
    })
}

/// Align the synthesizer's word/sentence marks with source token spans.
///
/// The synthesizer records a mark at the start of the audio, at each
/// word-boundary code (`15`), and at each clause-boundary code followed by
/// speech — replaying that generation over the codes gives, for every mark,
/// the code index of the next spoken phoneme, hence the token that speaks
/// it.  A token that expands to several spoken code-words (numbers,
/// abbreviations, multi-word dictionary entries) therefore *shares* its
/// span across its words — C's behaviour when several `espeakEVENT_WORD`s
/// carry the same `sourceix` — instead of shifting every following word by
/// one token, which index-pairing against a text scan does.
///
/// Returns spans parallel to the marks.  The tracked alignment is used
/// only when it is complete — every mark located, in order, no located
/// token skipped (token ranges are boundary-derived, and a token with no
/// boundary of its own can lose its codes to its neighbour's range; that
/// repeat-plus-skip is the signature).  Otherwise, and when the replayed
/// count disagrees with the synthesizer's (the annotator also creates
/// marks from embedded `<break>` commands, which this replay does not
/// model), word spans fall back to the legacy scan pairing and sentence
/// spans are `None` (derived from the words by [`build_events`]).
fn event_token_spans(
    text: &str,
    tokens: &[crate::translate::TokenSpan],
    codes: &[crate::translate::PhonemeCode],
    n_words: usize,
    n_sentences: usize,
) -> SpanAlignment {
    fn is_phoneme(c: &crate::translate::PhonemeCode) -> bool {
        // Mirrors `annotate_codes`: stress/length/control codes and the
        // pause phoneme are not spoken phonemes.
        !c.is_boundary && c.marker.is_none() && c.code > 12
    }
    let next_phoneme = |from: usize| {
        codes
            .iter()
            .enumerate()
            .skip(from)
            .find(|(_, c)| is_phoneme(c))
            .map(|(i, _)| i)
    };
    // The token speaking at code `code_ix`: the token whose range contains
    // it, when located; else the token of the next spoken phoneme (the
    // boundary code itself closes the *previous* token's range, so the word
    // a boundary opens is the token containing the following code).
    let token_at = |code_ix: usize| -> Option<usize> {
        let located = tokens
            .iter()
            .position(|t| t.codes.start <= code_ix && code_ix < t.codes.end)
            .filter(|&ti| tokens.get(ti).is_some_and(|t| t.length > 0));
        located.or_else(|| {
            next_phoneme(code_ix).and_then(|n| {
                tokens
                    .iter()
                    .position(|t| t.codes.start <= n && n < t.codes.end)
                    .filter(|&ti| tokens.get(ti).is_some_and(|t| t.length > 0))
            })
        })
    };

    let mut word_tokens: Vec<Option<usize>> = Vec::new();
    let mut sentence_tokens: Vec<Option<usize>> = Vec::new();
    if let Some(first) = next_phoneme(0) {
        word_tokens.push(token_at(first));
    }
    for (i, c) in codes.iter().enumerate() {
        if !c.is_boundary {
            continue;
        }
        match c.code {
            15 => {
                // END_WORD: the following code opens the next word (its
                // token may speak no phoneme of its own — e.g. the schwa of
                // "a" rides on the previous token's codes — so the token,
                // not the next phoneme, is what counts).
                if next_phoneme(i + 1).is_some() {
                    word_tokens.push(token_at(i + 1));
                }
            }
            // Clause boundary: only a following phoneme opens a clause.
            0 if next_phoneme(i + 1).is_some() => {
                word_tokens.push(token_at(i + 1));
                sentence_tokens.push(token_at(i + 1));
            }
            _ => {}
        }
    }

    let legacy_word_spans = || {
        let offsets = word_char_offsets(text);
        (0..n_words)
            .map(|i| {
                let off = offsets.get(i).copied().unwrap_or(text.len());
                (off, word_byte_len(text, off))
            })
            .collect::<Vec<_>>()
    };

    // Accept the tracked alignment only when it is *complete*: every mark
    // located, in order, with no located token skipped between the first
    // and last assigned.  Token ranges are boundary-derived, and a token
    // whose codes carry no boundary of its own (a number-phrase component
    // like "hundred" in "one hundred and …") can lose its codes to the next
    // token's range; the repeat-plus-skip that produces is exactly the
    // signature of a misattribution, where the legacy scan pairing is the
    // better estimate.  A genuine expansion repeats its token consecutively
    // without skipping any located token, and is accepted.
    let accepted = word_tokens.len() == n_words && word_tokens.iter().all(|t| t.is_some()) && {
        let idx: Vec<usize> = word_tokens.iter().filter_map(|t| *t).collect();
        let monotonic = idx.iter().zip(idx.iter().skip(1)).all(|(a, b)| a <= b);
        let (first, last) = (idx.first().copied(), idx.last().copied());
        let no_skip = match (first, last) {
            (Some(f), Some(l)) => {
                (f..=l).all(|ti| tokens.get(ti).is_none_or(|t| t.length == 0) || idx.contains(&ti))
            }
            _ => false,
        };
        monotonic && no_skip
    };
    if !accepted {
        return (legacy_word_spans(), None);
    }
    let span_of = |ti: Option<usize>| -> (usize, usize) {
        ti.and_then(|i| tokens.get(i))
            .map_or((text.len(), 0), |t| (t.offset, t.length))
    };
    let word_spans: Vec<(usize, usize)> = word_tokens.iter().map(|t| span_of(*t)).collect();
    // Sentence spans are all-or-nothing: an unlocated one is better derived
    // from the word timings (by sample) than guessed by position.
    let sentence_spans = (sentence_tokens.len() == n_sentences
        && sentence_tokens.iter().all(|s| s.is_some()))
    .then(|| sentence_tokens.iter().map(|t| span_of(*t)).collect());
    (word_spans, sentence_spans)
}

/// Assemble the `Sentence` / `Word` / `End` / `MsgTerminated` event list from
/// the sample offsets recorded during synthesis.  `word_spans` are parallel
/// to `word_marks`; `sentence_spans`, when given, are parallel to
/// `sentence_marks`.  `mark_sample` maps a recorded (pre-post-fx) sample
/// offset to one in the returned audio.
#[allow(
    clippy::too_many_arguments,
    reason = "marks, spans and the sample mapping are parallel inputs"
)]
fn build_events(
    text: &str,
    word_marks: &[usize],
    sentence_marks: &[usize],
    word_spans: &[(usize, usize)],
    sentence_spans: Option<&[(usize, usize)]>,
    mark_sample: impl Fn(usize) -> usize,
    end_sample: usize,
    rate: u32,
) -> Vec<SynthEvent> {
    let ev = |kind, text_position, length, sample| SynthEvent {
        kind,
        text_position,
        length,
        sample,
        audio_position_ms: SynthEvent::ms_at(sample, rate),
    };
    let mut events = Vec::with_capacity(word_marks.len() + sentence_marks.len() + 3);
    // Sentence 0 begins at the start; each later clause boundary opens another.
    events.push(ev(EventKind::Sentence, 0, 0, 0));
    for (si, &start) in sentence_marks.iter().enumerate() {
        let sample = mark_sample(start);
        // A sentence's source position is its clause's first word (C:
        // `DoMarker(espeakEVENT_SENTENCE, sourceix, …)` at the clause start).
        let text_position = match sentence_spans.and_then(|ss| ss.get(si)) {
            Some(&(off, _)) => Some(off),
            None => word_marks
                .iter()
                .position(|&w| mark_sample(w) >= sample)
                .and_then(|wi| word_spans.get(wi).map(|s| s.0)),
        };
        let Some(text_position) = text_position else {
            // A clause mark with no following word (only the trailing pause
            // can produce one now) opens no sentence.
            continue;
        };
        events.push(ev(EventKind::Sentence, text_position, 0, sample));
    }
    for (i, &start) in word_marks.iter().enumerate() {
        let (text_position, length) = word_spans.get(i).copied().unwrap_or((text.len(), 0));
        events.push(ev(
            EventKind::Word(i as u32),
            text_position,
            length,
            mark_sample(start),
        ));
    }
    // Keep events in audio order (Sentence markers interleaved with words).
    events.sort_by_key(|e| e.sample);
    events.push(ev(EventKind::End, text.len(), 0, end_sample));
    events.push(ev(EventKind::MsgTerminated, text.len(), 0, end_sample));
    events
}

/// Byte offsets of each word start in `text` — a word being a maximal run of
/// alphanumeric/apostrophe characters.  Used to give `EventKind::Word` events a
/// best-effort source `text_position` (paired with spoken words by index).
/// Embedded commands (`\x01<value><letter>`, as SSML conversion leaves in the
/// text) and say-as markers are skipped whole, so their digits/letters are
/// never mistaken for words.
fn word_char_offsets(text: &str) -> Vec<usize> {
    let mut offsets = Vec::new();
    let mut in_word = false;
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if c == '\u{1}' {
            // `\x01[±]<digits><letter>`: skip to just past the letter.
            in_word = false;
            for (_, d) in chars.by_ref() {
                if d.is_ascii_alphabetic() {
                    break;
                }
            }
            continue;
        }
        if c == '\u{E002}' {
            // Say-as start sentinel + its mode char.
            in_word = false;
            let _ = chars.next();
            continue;
        }
        let is_word = c.is_alphanumeric() || c == '\'';
        if is_word && !in_word {
            offsets.push(i);
        }
        in_word = is_word;
    }
    offsets
}

// ---------------------------------------------------------------------------
// Builder
// ---------------------------------------------------------------------------

/// Fluent builder for [`EspeakNg`].
///
/// Obtain one from [`EspeakNg::builder()`].
#[derive(Debug)]
pub struct Builder {
    lang: String,
    rate: u32,
    volume: u32,
    pitch: u32,
    range: u32,
    data_dir: Option<PathBuf>,
}

impl Default for Builder {
    fn default() -> Self {
        Builder {
            lang: "en".to_string(),
            rate: 175,
            volume: 100,
            pitch: 50,
            range: 50,
            data_dir: None,
        }
    }
}

impl Builder {
    /// Select a language / voice by BCP-47 tag (e.g. `"en"`, `"de"`, `"fr"`).
    pub fn voice(mut self, lang: &str) -> Self {
        self.lang = normalize_voice_tag(lang);
        self
    }

    /// Speaking rate in words-per-minute (80–450, default 175).
    pub fn rate(mut self, wpm: u32) -> Self {
        self.rate = wpm.clamp(80, 450);
        self
    }

    /// Output volume (0–200, default 100).
    pub fn volume(mut self, vol: u32) -> Self {
        self.volume = vol.clamp(0, 200);
        self
    }

    /// Base pitch (0–100, default 50).
    pub fn pitch(mut self, pitch: u32) -> Self {
        self.pitch = pitch.clamp(0, 100);
        self
    }

    /// Pitch range / intonation depth (0–100, default 50).
    pub fn range(mut self, range: u32) -> Self {
        self.range = range.clamp(0, 100);
        self
    }

    /// Override the espeak-ng data directory.
    ///
    /// Defaults to `ESPEAK_DATA_PATH` environment variable, then
    /// `/usr/share/espeak-ng-data`.
    pub fn data_dir(mut self, path: &Path) -> Self {
        self.data_dir = Some(path.to_path_buf());
        self
    }

    /// Build the engine.
    ///
    /// # Errors
    /// Returns [`Error::DataPath`] if the data directory does not exist.
    pub fn build(self) -> Result<EspeakNg> {
        let dir = self
            .data_dir
            .unwrap_or_else(|| PathBuf::from(default_data_dir()));

        let mut engine = EspeakNg::with_data_dir(&self.lang, &dir)?;
        engine.rate = self.rate;
        engine.volume = self.volume;
        engine.pitch = self.pitch;
        engine.range = self.range;
        Ok(engine)
    }
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builder_default_values() {
        let b = Builder::default();
        assert_eq!(b.lang, "en");
        assert_eq!(b.rate, 175);
        assert_eq!(b.pitch, 50);
        assert_eq!(b.volume, 100);
    }

    #[test]
    fn voice_spec_by_name() {
        let v = VoiceSpec::by_name("de");
        assert_eq!(v.effective_lang(), "de");
    }

    #[test]
    fn voice_spec_by_name_normalizes_region_tag() {
        let v = VoiceSpec::by_name("en_US");
        assert_eq!(v.effective_lang(), "en-us");
    }

    #[test]
    fn variant_pitch_scales_directionally() {
        use crate::voices::VariantParams;
        let f3 = VariantParams {
            pitch: Some((140, 240)),
            ..Default::default()
        };
        let m3 = VariantParams {
            pitch: Some((80, 122)),
            ..Default::default()
        };
        let none = VariantParams {
            pitch: None,
            ..Default::default()
        };

        // Female variant raises the base pitch; male stays about the same.
        assert!(
            variant_scaled_pitch(118, &f3) > 118,
            "f3 should raise pitch"
        );
        assert!(
            variant_scaled_pitch(118, &f3) > variant_scaled_pitch(118, &m3),
            "f3 must be higher than m3"
        );
        // No `pitch` line → unchanged.
        assert_eq!(variant_scaled_pitch(118, &none), 118);
        // Clamped into a sane vocal range.
        let extreme = VariantParams {
            pitch: Some((10000, 0)),
            ..Default::default()
        };
        assert!(variant_scaled_pitch(118, &extreme) <= 600);
    }

    #[test]
    fn voice_spec_parses_variant_suffix() {
        // `en+f3`: base language selects the data, `+f3` is stored as the
        // acoustic variant (not yet applied).
        let v = VoiceSpec::by_name("en+f3");
        assert_eq!(v.effective_lang(), "en");
        assert_eq!(v.variant.as_deref(), Some("f3"));

        let v = VoiceSpec::by_name("en_US+m3");
        assert_eq!(v.effective_lang(), "en-us");
        assert_eq!(v.variant.as_deref(), Some("m3"));

        let v = VoiceSpec::by_name("de");
        assert_eq!(v.variant, None);

        let v = VoiceSpec::builder().language("fr+whisper").build();
        assert_eq!(v.effective_lang(), "fr");
        assert_eq!(v.variant.as_deref(), Some("whisper"));
    }

    #[test]
    fn voice_spec_builder() {
        let v = VoiceSpec::builder()
            .language("fr")
            .gender(Gender::Female)
            .age(25)
            .build();
        assert_eq!(v.language.as_deref(), Some("fr"));
        assert_eq!(v.gender, Gender::Female);
        assert_eq!(v.age, 25);
    }

    #[test]
    fn engine_new_missing_dir() {
        let res = EspeakNg::with_data_dir("en", Path::new("/nonexistent/path"));
        assert!(res.is_err());
    }

    #[test]
    fn engine_sample_rate() {
        let data_dir = PathBuf::from(default_data_dir());
        if !data_dir.exists() {
            return;
        }
        let engine = EspeakNg::new("en").unwrap();
        assert_eq!(engine.sample_rate(), 22050);
    }

    #[test]
    fn engine_set_get_parameter() {
        let data_dir = PathBuf::from(default_data_dir());
        if !data_dir.exists() {
            return;
        }
        let mut engine = EspeakNg::new("en").unwrap();

        engine.set_parameter(Parameter::Rate, 200);
        assert_eq!(engine.get_parameter(Parameter::Rate), 200);

        engine.set_parameter(Parameter::Pitch, 70);
        assert_eq!(engine.get_parameter(Parameter::Pitch), 70);

        // Clamp behaviour
        engine.set_parameter(Parameter::Rate, 9999);
        assert_eq!(engine.get_parameter(Parameter::Rate), 450);

        engine.set_parameter(Parameter::Rate, -9999);
        assert_eq!(engine.get_parameter(Parameter::Rate), 80);
    }

    #[test]
    fn engine_set_parameter_relative() {
        let data_dir = PathBuf::from(default_data_dir());
        if !data_dir.exists() {
            return;
        }
        let mut engine = EspeakNg::new("en").unwrap();
        engine.set_parameter(Parameter::Pitch, 50);
        engine.set_parameter_relative(Parameter::Pitch, 10);
        assert_eq!(engine.get_parameter(Parameter::Pitch), 60);
    }

    #[test]
    fn engine_text_to_phonemes_en() {
        let data_dir = PathBuf::from(default_data_dir());
        if !data_dir.join("en_dict").exists() {
            return;
        }
        let engine = EspeakNg::new("en").unwrap();
        let ipa = engine.text_to_phonemes("hello").unwrap();
        assert!(ipa.contains('h'), "expected IPA with 'h', got: {ipa}");
    }

    #[test]
    fn engine_synth_returns_samples() {
        let data_dir = PathBuf::from(default_data_dir());
        if !data_dir.join("en_dict").exists() {
            return;
        }
        let engine = EspeakNg::new("en").unwrap();
        let (samples, rate) = engine.synth("hello").unwrap();
        assert_eq!(rate, 22050);
        assert!(!samples.is_empty());
    }

    #[test]
    fn engine_version_nonempty() {
        assert!(!EspeakNg::version().is_empty());
    }

    #[test]
    fn engine_builder_chain() {
        let data_dir = PathBuf::from(default_data_dir());
        if !data_dir.exists() {
            return;
        }
        let engine = EspeakNg::builder()
            .voice("en")
            .rate(200)
            .pitch(60)
            .volume(80)
            .build()
            .unwrap();
        assert_eq!(engine.get_parameter(Parameter::Rate), 200);
        assert_eq!(engine.get_parameter(Parameter::Pitch), 60);
        assert_eq!(engine.get_parameter(Parameter::Volume), 80);
    }
}
