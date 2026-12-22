// Shared CLI implementation for `espeak-ng` and `espeak-ng-rs` binaries.

use std::ffi::OsString;
use std::io::{IsTerminal, Read, Write as _};
use std::path::{Path, PathBuf};

use espeak_ng::engine::{EspeakNg, Parameter};
use espeak_ng::phoneme::PhonemeData;
use espeak_ng::translate::ipa_table::{
    PHON_LENGTHEN, PHON_STRESS_2, PHON_STRESS_3, PHON_STRESS_P, PHON_STRESS_P2, PHON_STRESS_PREV,
    PHON_STRESS_TONIC, PHON_STRESS_U,
};
use espeak_ng::translate::{default_data_dir, normalize_voice_tag, PhonemeCode, Translator};

#[derive(Debug, Default)]
struct Cli {
    voice: String,
    quiet: bool,
    ipa: bool,
    x_mnem: bool,
    markup: bool,
    path_override: Option<PathBuf>,
    phonout: Option<PathBuf>,
    sep: Option<char>,
    tie: Option<char>,
    stdout_wav: bool,
    /// `--word-events`: plain-text word starts on stderr (see `emit_word_events`).
    word_events: bool,
    wave_out: Option<PathBuf>,
    print_help: bool,
    print_version: bool,
    rate: Option<u32>,
    pitch: Option<u32>,
    range: Option<u32>,
    amplitude: Option<u32>,
    capitals: Option<u32>,
    word_gap: Option<u32>,
    file_input: Option<PathBuf>,
    stdin_all: bool,
    list_voices: bool,
    voices_filter: Option<String>,
    /// `--punct` (announce all punctuation) / `--punct="chars"` (only those).
    punct: Option<Vec<char>>,
    /// `-z`: no final sentence pause (suppress end-of-utterance silence).
    no_final_pause: bool,
    /// `-D`: deterministic random mode — pin the noise seed to upstream's value.
    deterministic: bool,
    /// `-X`: trace the translation rules that match each letter.
    trace_rules: bool,
    /// `-b <n>`: input text encoding for `-f`/`--stdin` (1=UTF-8, 2=8-bit, 4=16-bit).
    input_encoding: Option<u32>,
    /// `--compile[=<lang>]` / `--compile-debug[=<lang>]`: compile `<lang>`'s
    /// dictsource (`<data>/<lang>_list`+`_rules`) into the binary `<lang>_dict`.
    /// `Some("")` = compile the `-v` voice's language.
    compile: Option<String>,
    /// `--compile-phonemes[=<source>]`: compile a phoneme-table source file into
    /// the binary `phontab`.  `Some("")` = the data dir's `phonemes` file.
    compile_phonemes: Option<String>,
    /// `--compile-mbrola=<source>`: compile an MBROLA phoneme-translation source
    /// into `<data>/mbrola_ph/<name>_phtrans`.
    compile_mbrola: Option<String>,
    /// `--pho`: write the MBROLA `.pho` phoneme/duration/pitch script instead of
    /// speaking.
    pho: bool,
    /// `--split[=<minutes>]`: start a new WAV file at the first sentence
    /// boundary after this many minutes of audio.  `Some(0)` never splits
    /// (upstream's `atoi` of a non-number); the bare option means 30 minutes.
    split_minutes: Option<u32>,
    /// `--load`: `-v` names a voice *file* to read, not an installed voice.
    load_voice: bool,
    /// The `-v` value exactly as given.  `voice` is normalized as a language
    /// tag (lower-cased, `_` → `-`), which would corrupt the file path
    /// `--load` expects.
    voice_raw: Option<String>,
    /// `--ssml-break=<percentage>`: scale every SSML `<break time=…>`.
    ssml_break: Option<u32>,
    /// `-d <device>`: audio output device.  Accepted for parity; this port has
    /// no playback, so it is never used.
    device: Option<String>,
    positionals: Vec<OsString>,
    had_unknown: Option<String>,
}

fn argv0_display() -> String {
    std::env::args_os()
        .next()
        .as_ref()
        .and_then(|p| Path::new(p).file_name())
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "espeak-ng-rs".to_string())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

fn run() -> std::io::Result<()> {
    let mut cli = parse_args(std::env::args_os().skip(1).collect());
    if let Some(flag) = cli.had_unknown.clone() {
        eprintln!("{}: unrecognized option '{flag}'", argv0_display());
        return Ok(());
    }
    if cli.print_help {
        print_help();
        return Ok(());
    }
    if cli.print_version {
        let data = resolved_data_dir(cli.path_override.as_deref());
        println!(
            "{}  (Rust port {})\nData at: {}",
            argv0_display(),
            EspeakNg::version(),
            data.display()
        );
        return Ok(());
    }
    if cli.list_voices {
        print_voices(&cli);
        return Ok(());
    }
    if let Some(lang_arg) = cli.compile.clone() {
        return run_compile(&lang_arg, &cli);
    }
    if let Some(src_arg) = cli.compile_phonemes.clone() {
        return run_compile_phonemes(&src_arg, &cli);
    }
    if let Some(src_arg) = cli.compile_mbrola.clone() {
        return run_compile_mbrola(&src_arg, &cli);
    }
    // `--load`: `-v` is the path to a voice definition, not an installed voice.
    // Its `language` (or `dictionary`) picks the translation, and its `pitch`
    // line reaches the synthesizer below; the rest of a language's settings
    // still come from the data directory.
    let mut loaded_pitch = None;
    if cli.load_voice {
        let path = PathBuf::from(cli.voice_raw.as_deref().unwrap_or(&cli.voice));
        match espeak_ng::voices::load_voice_file(&path) {
            Some(v) => {
                loaded_pitch = v.pitch;
                let data = resolved_data_dir(cli.path_override.as_deref());
                let want = v.dictionary.clone().unwrap_or_else(|| v.language.clone());
                cli.voice = espeak_ng::translate::resolve_dict_stem(&data, &want).unwrap_or(want);
            }
            None => {
                eprintln!(
                    "{}: can't read a voice definition from '{}'",
                    argv0_display(),
                    path.display()
                );
                return Ok(());
            }
        }
    } else {
        // Resolve a voice *name* (e.g. "French (France)") to a language tag; a
        // plain language tag is left unchanged.
        let data = resolved_data_dir(cli.path_override.as_deref());
        cli.voice = resolve_voice(&cli.voice, &data);
    }
    // Warn (but continue on the base voice) if a `+variant` was requested whose
    // file is missing — the variant is acoustic-only, so the base still speaks.
    if let (_, Some(var)) = espeak_ng::translate::split_voice_variant(&cli.voice) {
        let data = resolved_data_dir(cli.path_override.as_deref());
        if espeak_ng::voices::load_variant(&data, var).is_none() {
            eprintln!(
                "{}: voice variant '{var}' not found in voices/!v/",
                argv0_display()
            );
        }
    }

    let text = gather_text(&cli)?;

    if cli.trace_rules {
        trace_output(&cli, &text)?;
        return Ok(());
    }

    if cli.pho {
        pho_output(&cli, &text)?;
        return Ok(());
    }

    if cli.ipa || cli.x_mnem {
        phoneme_output(&cli, &text)?;
        return Ok(());
    }

    if cli.quiet && cli.wave_out.is_none() && !cli.stdout_wav {
        return Ok(());
    }

    let data_dir = resolved_data_dir(cli.path_override.as_deref());

    // An `mb-*` voice synthesizes through the external MBROLA binary.  Neither
    // the binary nor the diphone databases ship here, so fall back to the
    // built-in formant synthesizer on the voice's own language when either is
    // missing — with a warning, rather than refusing to speak.
    if let Some(mb) = espeak_ng::voices::load_mbrola_voice(&data_dir, &cli.voice) {
        match speak_mbrola(&cli, &data_dir, &mb, &text) {
            Ok(()) => return Ok(()),
            Err(e) => {
                eprintln!(
                    "{}: MBROLA voice '{}' unavailable ({e}); using the built-in \
                     synthesizer for '{}'",
                    argv0_display(),
                    mb.database,
                    mb.language
                );
                // The voice file may name a locale the port has no dict for
                // (`en-uk`); fall back to whatever stem actually has data.
                cli.voice = espeak_ng::translate::resolve_dict_stem(&data_dir, &mb.language)
                    .unwrap_or_else(|| mb.language.clone());
            }
        }
    }

    let mut b = EspeakNg::builder().voice(&cli.voice).data_dir(&data_dir);
    if let Some(r) = cli.rate {
        b = b.rate(r);
    }
    if let Some(p) = cli.pitch {
        b = b.pitch(p);
    }
    if let Some(v) = cli.amplitude {
        b = b.volume(v);
    }
    if let Some(pr) = cli.range {
        b = b.range(pr);
    }
    let mut engine = b
        .build()
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, format!("{e}")))?;
    apply_runtime_params(&mut engine, &cli);
    if let Some(p) = loaded_pitch {
        engine.set_voice_pitch(Some(p));
    }
    // A document-level `<prosody>` (wrapping the whole utterance) sets the
    // global rate/pitch/volume for the audio.  Scoped prosody is left to the
    // (unaffected) phoneme output.
    if cli.markup {
        if let Some(p) = espeak_ng::translate::ssml::document_prosody(&text) {
            apply_prosody(&mut engine, p);
        }
    }

    // `--split=<minutes>`: a new WAV file at the first sentence boundary past
    // the limit.  Only for `-w` — a split stream makes no sense on stdout.
    if let (Some(minutes), Some(path)) =
        (cli.split_minutes.filter(|&m| m > 0), cli.wave_out.clone())
    {
        if !cli.stdout_wav {
            let (pcm, rate, events) = engine
                .synth_with_events(&text)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, format!("{e}")))?;
            if cli.word_events {
                emit_word_events(&events);
            }
            return write_split_wavs(&path, &pcm, rate, &events, minutes);
        }
    }

    // `--word-events`: synthesize through the event path and report each
    // word start on stderr before the WAV goes out, so stdout stays pure
    // WAV.  With `-m` the timings are measured through the splice and the
    // offsets are byte offsets in the SSML source.
    let (pcm, rate) = if cli.word_events {
        let (pcm, rate, events) = engine
            .synth_with_events(&text)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, format!("{e}")))?;
        emit_word_events(&events);
        (pcm, rate)
    } else {
        engine
            .synth(&text)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, format!("{e}")))?
    };

    if cli.stdout_wav || cli.wave_out.is_some() {
        let mut buf = Vec::new();
        write_wav_16_mono(&mut buf, &pcm, rate)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, format!("{e}")))?;
        if cli.stdout_wav {
            std::io::stdout().write_all(&buf)?;
        } else if let Some(ref p) = cli.wave_out {
            std::fs::write(p, &buf)?;
        }
        return Ok(());
    }

    eprintln!(
        "espeak-ng (Rust): speech playback is not implemented; use --stdout or -w <file.wav>"
    );
    Ok(())
}

/// Speak through the external MBROLA binary: translate, build the `.pho`, hand
/// it to `mbrola <database>`, and write the PCM it returns.
///
/// Errors (a missing binary or database) are the caller's cue to fall back.
fn speak_mbrola(
    cli: &Cli,
    data_dir: &Path,
    mb: &espeak_ng::voices::MbrolaVoice,
    text: &str,
) -> std::io::Result<()> {
    use espeak_ng::mbrola::{self, write_pho, MbrolaTable};
    use espeak_ng::synthesize::{Synthesizer, VoiceParams};

    let ioerr = |e: espeak_ng::Error| std::io::Error::other(format!("{e}"));
    let database = mbrola::find_database(data_dir, &mb.database).map_err(ioerr)?;
    let bytes = std::fs::read(data_dir.join("mbrola_ph").join(&mb.phtrans))?;
    let table = MbrolaTable::parse(&bytes).map_err(ioerr)?;

    let mut translator = Translator::new(&mb.language, Some(data_dir)).map_err(ioerr)?;
    if let Some(g) = cli.word_gap {
        translator.options.word_gap = g as i32;
    }
    let codes = translator.translate_to_codes(text).map_err(ioerr)?;
    let mut phdata = PhonemeData::load(data_dir).map_err(ioerr)?;
    espeak_ng::translate::select_phoneme_table(
        &mut phdata,
        data_dir,
        translator.options.lang.as_str(),
    )
    .map_err(ioerr)?;

    let mut voice = VoiceParams::default();
    if let Some(r) = cli.rate {
        // Same mapping the engine uses (upstream's `speed_lookup` curve).
        let f = espeak_ng::synthesize::setlengths::speed_duration_factor(r);
        voice.speed_percent = ((100.0 / f).round() as u32).clamp(20, 800);
    }
    // Follow the MBROLA voice's own `pitch <base> <range>` (or the language's).
    if let Some((p1, p2)) = mb
        .pitch
        .or_else(|| espeak_ng::voices::voice_pitch(data_dir, &mb.language))
    {
        voice.pitch_hz =
            espeak_ng::synthesize::intonation::base_pitch_hz(p1 as f64, cli.pitch.unwrap_or(50))
                .round() as u32;
        voice.pitch_range_units = (p2 - p1) as f64 * 108.0;
    }
    let rate = voice.sample_rate;
    let synth = Synthesizer::new(voice);
    let pho = write_pho(&table.translate(&synth.mbrola_phonemes(&codes, &phdata)));
    let pcm = mbrola::synthesize(&pho, &database).map_err(ioerr)?;
    if pcm.is_empty() {
        return Err(std::io::Error::other("mbrola produced no audio"));
    }

    if cli.stdout_wav || cli.wave_out.is_some() {
        let mut buf = Vec::new();
        write_wav_16_mono(&mut buf, &pcm, rate).map_err(std::io::Error::other)?;
        if cli.stdout_wav {
            std::io::stdout().write_all(&buf)?;
        } else if let Some(ref p) = cli.wave_out {
            std::fs::write(p, &buf)?;
        }
        return Ok(());
    }
    eprintln!(
        "espeak-ng (Rust): speech playback is not implemented; use --stdout or -w <file.wav>"
    );
    Ok(())
}

/// Resolve a `-v` value to a language tag.  A value that already resolves as a
/// language (its `<stem>_dict` exists) is kept as-is; otherwise it is matched
/// against the installed voices by name (`-v "French (France)"` → `fr-fr`),
/// falling back to the original string if nothing matches.
fn resolve_voice(value: &str, data_dir: &Path) -> String {
    if espeak_ng::translate::resolve_dict_stem(data_dir, value).is_some() {
        return value.to_string();
    }
    let voices = espeak_ng::voices::list_voices(data_dir);
    let query = espeak_ng::voices::VoiceQuery {
        name: Some(value.to_string()),
        ..Default::default()
    };
    match espeak_ng::voices::find_voice(&voices, &query) {
        // Resolve to the language that actually has data — the voice's primary
        // code may be a locale (`fr-fr`) whose phoneme table is the base (`fr`).
        Some(v) => espeak_ng::translate::resolve_dict_stem(data_dir, &v.language)
            .unwrap_or_else(|| v.language.clone()),
        None => value.to_string(),
    }
}

/// `--compile[=<lang>]`: compile `<lang>`'s dictsource (`<data>/<lang>_list` +
/// `<lang>_rules`) into the binary `<data>/<lang>_dict` — the `espeak-ng.c`
/// `--compile` path via `espeak_ng_CompileDictionary`.  `lang_arg` empty → the
/// `-v` voice's base language.  Phoneme mnemonics are resolved against that
/// language's phoneme table (falling back to `en`).
fn run_compile(lang_arg: &str, cli: &Cli) -> std::io::Result<()> {
    use espeak_ng::dictionary::compile::compile_dictionary;
    use espeak_ng::dictionary::transpose::TransposeConfig;

    let data_dir = resolved_data_dir(cli.path_override.as_deref());
    // Default to the -v voice's *base* language (strip any `+variant`).
    let lang = if !lang_arg.is_empty() {
        lang_arg.to_string()
    } else {
        cli.voice.split('+').next().unwrap_or("en").to_string()
    };

    // Refuse to silently write an empty dict when no dictsource exists (the
    // library layer is lenient about missing files; the CLI should not be).
    let list = data_dir.join(format!("{lang}_list"));
    let rules = data_dir.join(format!("{lang}_rules"));
    if !list.exists() && !rules.exists() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!(
                "no dictsource for '{lang}' in {} (expected {lang}_list / {lang}_rules)",
                data_dir.display()
            ),
        ));
    }

    let mut phdata = PhonemeData::load(&data_dir).map_err(|e| {
        std::io::Error::new(
            std::io::ErrorKind::Other,
            format!("cannot load phoneme data: {e}"),
        )
    })?;
    // Resolve mnemonics against the voice's phoneme table — honour a `phonemes
    // <name>` voice directive (e.g. bs→hr, nb→no) so a shared-table language
    // doesn't silently fall back to en and mis-resolve every mnemonic (`U:`→ts).
    let table = espeak_ng::translate::resolve_phoneme_table(&data_dir, &lang);
    if phdata.select_table_by_name(&table).is_err() && phdata.select_table_by_name(&lang).is_err() {
        phdata.select_table_by_name("en").map_err(|e| {
            std::io::Error::new(
                std::io::ErrorKind::Other,
                format!("no phoneme table for '{lang}' (voice table '{table}') or en: {e}"),
            )
        })?;
    }

    let transpose = TransposeConfig::for_lang(&lang);
    let bytes = compile_dictionary(&data_dir, &lang, &phdata, &transpose).map_err(|e| {
        std::io::Error::new(
            std::io::ErrorKind::Other,
            format!("compiling {lang}_dict: {e}"),
        )
    })?;

    let out = data_dir.join(format!("{lang}_dict"));
    std::fs::write(&out, &bytes)?;
    eprintln!(
        "Compiled {} → {} ({} bytes)",
        lang,
        out.display(),
        bytes.len()
    );
    Ok(())
}

/// `--compile-phonemes[=<source>]`: parse a phoneme-table source file
/// (`phonemetable`/`phoneme … endphoneme` blocks) and write the binary `phontab`
/// — the table half of `espeak-ng.c`'s `--compile-phonemes` via
/// `parse_phoneme_dsl` + `compile_phontab`.  `src_arg` empty → the data dir's
/// `phonemes` file.  Only the phoneme *table* is produced (the `phonindex` /
/// `phondata` program+acoustic data are compiled separately and not regenerated).
fn run_compile_phonemes(src_arg: &str, cli: &Cli) -> std::io::Result<()> {
    use espeak_ng::phoneme::parse_phoneme_dsl;
    use espeak_ng::phoneme::table::compile_phontab;

    let data_dir = resolved_data_dir(cli.path_override.as_deref());
    let src_path = if src_arg.is_empty() {
        data_dir.join("phonemes")
    } else {
        PathBuf::from(src_arg)
    };
    if !src_path.exists() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("phoneme source not found: {}", src_path.display()),
        ));
    }

    let source = std::fs::read_to_string(&src_path)?;
    let tables = parse_phoneme_dsl(&source);
    if tables.is_empty() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("no phoneme tables parsed from {}", src_path.display()),
        ));
    }

    let bytes = compile_phontab(&tables);
    let out = data_dir.join("phontab");
    std::fs::write(&out, &bytes)?;
    let n_ph: usize = tables.iter().map(|t| t.phonemes.len()).sum();
    eprintln!(
        "Compiled {} phoneme table(s), {} phonemes → {} ({} bytes)",
        tables.len(),
        n_ph,
        out.display(),
        bytes.len()
    );
    eprintln!("Note: phoneme table only — phonindex/phondata are not regenerated.");
    Ok(())
}

/// `--compile-mbrola=<source>`: compile an MBROLA phoneme-translation source
/// (`phsource/mbrola/<db>`) into the binary `<data>/mbrola_ph/<db>_phtrans` —
/// `espeak-ng.c`'s `--compile-mbrola` via `espeak_ng_CompileMbrolaVoice`.
///
/// The output file is named after the source file, as in C.
fn run_compile_mbrola(src_arg: &str, cli: &Cli) -> std::io::Result<()> {
    use espeak_ng::mbrola::MbrolaTable;

    let src_path = PathBuf::from(src_arg);
    if !src_path.exists() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("mbrola source not found: {}", src_path.display()),
        ));
    }
    let name = src_path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();

    let source = std::fs::read_to_string(&src_path)?;
    let table = MbrolaTable::compile(&source);

    let data_dir = resolved_data_dir(cli.path_override.as_deref());
    let out_dir = data_dir.join("mbrola_ph");
    std::fs::create_dir_all(&out_dir)?;
    let out = out_dir.join(format!("{name}_phtrans"));
    let bytes = table.to_bytes();
    std::fs::write(&out, &bytes)?;
    eprintln!(
        "Mbrola translation file: {} -- {} phonemes",
        out.display(),
        table.entries.len()
    );
    Ok(())
}

/// `--voices` / `--voices=<lang>`: print the available voices as a table,
/// optionally filtered to those whose language code starts with the argument.
fn print_voices(cli: &Cli) {
    let data = resolved_data_dir(cli.path_override.as_deref());
    let voices = espeak_ng::voices::list_voices(&data);
    let filter = cli.voices_filter.as_deref().map(str::to_ascii_lowercase);

    println!("Pty Language       Age/Gender VoiceName            File");
    for v in &voices {
        if let Some(ref f) = filter {
            let hit = std::iter::once(&v.language)
                .chain(v.other_languages.iter())
                .any(|l| l.to_ascii_lowercase().starts_with(f.as_str()));
            if !hit {
                continue;
            }
        }
        let age = if v.age == 0 {
            "--".to_string()
        } else {
            format!("{:>2}", v.age)
        };
        println!(
            "{:>2}  {:<15}{}/{}       {:<20} {}",
            v.priority, v.language, age, v.gender, v.name, v.file
        );
    }
}

/// Apply document-level `<prosody>` multipliers to the engine's rate/pitch/
/// volume (each scaled from its current value; `set_parameter` clamps).
fn apply_prosody(engine: &mut EspeakNg, p: espeak_ng::translate::ssml::Prosody) {
    let scale = |cur: i32, m: Option<f32>| m.map(|m| (cur as f32 * m).round() as i32);
    if let Some(r) = scale(engine.get_parameter(Parameter::Rate), p.rate) {
        engine.set_parameter(Parameter::Rate, r);
    }
    if let Some(v) = scale(engine.get_parameter(Parameter::Pitch), p.pitch) {
        engine.set_parameter(Parameter::Pitch, v);
    }
    if let Some(v) = scale(engine.get_parameter(Parameter::Volume), p.volume) {
        engine.set_parameter(Parameter::Volume, v);
    }
}

fn apply_runtime_params(engine: &mut EspeakNg, cli: &Cli) {
    if let Some(r) = cli.rate {
        engine.set_parameter(Parameter::Rate, r as i32);
    }
    if let Some(p) = cli.pitch {
        engine.set_parameter(Parameter::Pitch, p as i32);
    }
    if let Some(v) = cli.amplitude {
        engine.set_parameter(Parameter::Volume, v as i32);
    }
    if let Some(g) = cli.range {
        engine.set_parameter(Parameter::Range, g as i32);
    }
    // Runtime text options that must also reach the audio path (previously only
    // wired into `-x`/`--ipa`).
    if let Some(g) = cli.word_gap {
        engine.set_parameter(Parameter::WordGap, g as i32);
    }
    if let Some(k) = cli.capitals {
        engine.set_parameter(Parameter::Capitals, k as i32);
    }
    if let Some(b) = cli.ssml_break {
        engine.set_parameter(Parameter::SsmlBreak, b as i32);
    }
    if let Some(ref p) = cli.punct {
        engine.set_punctuation_list(Some(p.clone()));
    }
    if cli.no_final_pause {
        engine.set_no_final_pause(true);
    }
    if cli.deterministic {
        // Upstream's `-D` pins `espeak_srand` to 1 (it otherwise seeds from the
        // clock).  This port never seeds from the clock, so `-D` only selects
        // the same noise sequence upstream's deterministic mode uses.
        engine.set_rand_seed(1);
    }
    // `-m` / `--markup`: interpret SSML in synthesis (currently the `<audio>`
    // sound-icon tag).
    engine.set_markup(cli.markup);
}

/// `DecodePhonemes` — phoneme codes to mnemonics, for the `-X` trace.
///
/// A stress phoneme prints as one of `= , '` rather than its mnemonic (C's
/// `stress_chars`), and the level-1 "unstressed" marker prints as nothing.
fn decode_phonemes(codes: &[u8], phdata: &PhonemeData) -> String {
    const STRESS_CHARS: [char; 8] = ['=', '=', ',', ',', '\'', '*', ' ', ' '];
    let mut out = String::new();
    for &c in codes {
        if c == 0 || c == 255 {
            continue;
        }
        let Some(ph) = phdata.get(c) else { continue };
        // `phSTRESS` == 1
        if ph.typ == 1 && ph.std_length <= 4 && ph.program == 0 {
            if ph.std_length > 1 {
                out.extend(STRESS_CHARS.get(usize::from(ph.std_length)));
            }
        } else {
            out.push_str(&ph.mnemonic_str());
        }
    }
    out
}

/// `-X`: print the letter-to-sound rules that match each letter, with their
/// scores — `espeak-ng.c`'s `-X` (`option_phonemes |= espeakPHONEMES_TRACE`).
///
/// Each word gets a `Translate '<word>'` header, then one line per matching
/// rule: `<score>\t<rule> [<phonemes>]`, with a blank line between letter
/// positions.  The rule is rendered back to source form by `DecodeRule`.
fn trace_output(cli: &Cli, text: &str) -> std::io::Result<()> {
    use espeak_ng::dictionary::rules::{trace_begin, trace_take, TraceEvent};

    let ioerr = |e: espeak_ng::Error| std::io::Error::other(format!("{e}"));
    let data_dir = resolved_data_dir(cli.path_override.as_deref());
    let translator = Translator::new(&cli.voice, Some(&data_dir)).map_err(ioerr)?;
    let mut phdata = PhonemeData::load(&data_dir).map_err(ioerr)?;
    espeak_ng::translate::select_phoneme_table(
        &mut phdata,
        &data_dir,
        translator.options.lang.as_str(),
    )
    .map_err(ioerr)?;

    trace_begin();
    let _ = translator.text_to_ipa(text);
    let events = trace_take();

    let mut out = String::new();
    let mut last_pos: Option<usize> = None;
    // C emits the blank line before the phoneme output only when rules ran; a
    // dictionary hit prints `Found:` and goes straight to the phonemes.
    let mut rules_ran = false;
    for ev in events {
        match ev {
            TraceEvent::Word(w) => {
                out.push_str(&format!("Translate '{w}'\n"));
                last_pos = None;
            }
            TraceEvent::Found(w, ph, flags) => {
                // A dictionary hit short-circuits the rules, so C prints this
                // *instead* of a `Translate` header and any rule lines.
                let flags = espeak_ng::dictionary::rules::decode_dict_flags(flags);
                out.push_str(&format!(
                    "Found: '{w}' [{}]  {flags}\n",
                    decode_phonemes(&ph, &phdata)
                ));
                last_pos = None;
            }
            TraceEvent::Rule(r) => {
                // C prints a blank line when it moves on to the next letter.
                if last_pos.is_some_and(|p| p != r.word_pos) {
                    out.push('\n');
                }
                last_pos = Some(r.word_pos);
                rules_ran = true;
                let mnemonics = decode_phonemes(&r.phonemes, &phdata);
                out.push_str(&format!("{:3}\t{} [{}]\n", r.points, r.rule, mnemonics));
            }
        }
    }

    // C follows the trace with a blank line and the resulting phonemes.
    let codes = translator.translate_to_codes(text).map_err(ioerr)?;
    if rules_ran {
        out.push('\n');
    }
    out.push_str(&format_x(
        &codes,
        &phdata,
        cli.sep,
        cli.tie,
        &data_dir,
        translator.options.lang.as_str(),
    ));
    out.push('\n');

    print_invalid_phoneme_codes();
    if let Some(ref path) = cli.phonout {
        std::fs::write(path, &out)?;
    } else {
        std::io::stdout().write_all(out.as_bytes())?;
    }
    Ok(())
}

/// `--pho`: write the MBROLA `.pho` script (phoneme, duration, pitch targets)
/// instead of speaking — `espeak-ng.c`'s `--pho`, via `MbrolaTranslate`.
///
/// With an `mb-*` voice the eSpeak phoneme names are translated through that
/// diphone database's `_phtrans` table.  C only produces `.pho` for an MBROLA
/// voice; here any voice works, and a non-MBROLA one simply keeps eSpeak's own
/// phoneme names (an empty translation table is the identity mapping).
fn pho_output(cli: &Cli, text: &str) -> std::io::Result<()> {
    use espeak_ng::mbrola::{write_pho, MbrolaTable};
    use espeak_ng::synthesize::Synthesizer;

    let ioerr = |e: espeak_ng::Error| std::io::Error::other(format!("{e}"));
    let data_dir = resolved_data_dir(cli.path_override.as_deref());

    // An `mb-<db>` voice speaks the language its voice file names and maps
    // phoneme names through that database's translation table.
    let mb = espeak_ng::voices::load_mbrola_voice(&data_dir, &cli.voice);
    let (lang, table) = match &mb {
        Some(v) => {
            let bytes = std::fs::read(data_dir.join("mbrola_ph").join(&v.phtrans))?;
            (
                v.language.clone(),
                MbrolaTable::parse(&bytes).map_err(ioerr)?,
            )
        }
        None => (cli.voice.clone(), MbrolaTable::default()),
    };

    let mut translator = Translator::new(&lang, Some(&data_dir)).map_err(ioerr)?;
    if let Some(g) = cli.word_gap {
        translator.options.word_gap = g as i32;
    }
    let codes = translator.translate_to_codes(text).map_err(ioerr)?;
    let mut phdata = PhonemeData::load(&data_dir).map_err(ioerr)?;
    espeak_ng::translate::select_phoneme_table(
        &mut phdata,
        &data_dir,
        translator.options.lang.as_str(),
    )
    .map_err(ioerr)?;

    let mut voice = espeak_ng::synthesize::VoiceParams::default();
    if let Some(r) = cli.rate {
        // Same mapping the engine uses (upstream's `speed_lookup` curve).
        let f = espeak_ng::synthesize::setlengths::speed_duration_factor(r);
        voice.speed_percent = ((100.0 / f).round() as u32).clamp(20, 800);
    }
    // The `.pho` pitch targets follow the voice's own `pitch <base> <range>` —
    // the MBROLA voice file's if it has one, else the language's.
    let pitch_line = mb
        .as_ref()
        .and_then(|v| v.pitch)
        .or_else(|| espeak_ng::voices::voice_pitch(&data_dir, &lang));
    if let Some((p1, p2)) = pitch_line {
        voice.pitch_hz =
            espeak_ng::synthesize::intonation::base_pitch_hz(p1 as f64, cli.pitch.unwrap_or(50))
                .round() as u32;
        voice.pitch_range_units = (p2 - p1) as f64 * 108.0;
    }
    let synth = Synthesizer::new(voice);
    let out = write_pho(&table.translate(&synth.mbrola_phonemes(&codes, &phdata)));

    if let Some(ref path) = cli.phonout {
        std::fs::write(path, &out)?;
    } else {
        std::io::stdout().write_all(out.as_bytes())?;
    }
    Ok(())
}

fn phoneme_output(cli: &Cli, text: &str) -> std::io::Result<()> {
    let data_dir = resolved_data_dir(cli.path_override.as_deref());
    let mut translator = Translator::new(&cli.voice, Some(&data_dir))
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, format!("{e}")))?;
    if let Some(k) = cli.capitals {
        translator.options.capitals = k as u8;
    }
    if let Some(g) = cli.word_gap {
        translator.options.word_gap = g as i32;
    }
    if let Some(ref p) = cli.punct {
        translator.options.punct = Some(p.clone());
    }
    // `--tie` and `--sep` have to reach the IPA writer: it is the only place
    // that knows where one phoneme's name ends.
    translator.options.ipa_tie = cli.tie;
    translator.options.ipa_separator = cli.sep;

    let line = if cli.ipa {
        let ipa = if cli.markup {
            translator.text_to_ipa_ssml(text)
        } else {
            translator.text_to_ipa(text)
        }
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, format!("{e}")))?;
        ipa
    } else {
        // `-x` with `-m`: a line per SSML clause, as C prints them, each in its
        // voice's language and with that language's phoneme table.
        let pieces: Vec<(Option<String>, String, bool)> = if cli.markup {
            translator
                .ssml_clauses(text, cli.ssml_break.unwrap_or(100))
                .into_iter()
                .map(|c| (c.lang, c.text, c.tonic))
                .collect()
        } else {
            vec![(None, text.to_string(), true)]
        };
        let mut lines: Vec<String> = Vec::new();
        for (lang, src, tonic) in pieces {
            let voice;
            let tr = match &lang {
                Some(l) => match espeak_ng::translate::Translator::new(l, Some(&data_dir)) {
                    Ok(t) => {
                        voice = t;
                        &voice
                    }
                    Err(_) => &translator,
                },
                None => &translator,
            };
            let codes = tr
                .translate_to_codes_tonic(&src, tonic)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, format!("{e}")))?;
            let mut phdata = PhonemeData::load(&data_dir)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, format!("{e}")))?;
            // Same resolution as the library path (voice `phonemes` directive,
            // then the primary subtag) so a regional locale without its own
            // table — pt-br, fr-ca, en-gb — doesn't fail here after working in
            // `--ipa`.
            espeak_ng::translate::select_phoneme_table(
                &mut phdata,
                &data_dir,
                tr.options.lang.as_str(),
            )
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, format!("{e}")))?;
            lines.push(format_x(
                &codes,
                &phdata,
                cli.sep,
                cli.tie,
                &data_dir,
                tr.options.lang.as_str(),
            ));
        }
        lines.join("\n")
    };

    print_invalid_phoneme_codes();
    let line_with_nl = format!("{line}\n");
    if let Some(ref path) = cli.phonout {
        std::fs::write(path, &line_with_nl)?;
    } else {
        std::io::stdout().write_all(line_with_nl.as_bytes())?;
    }
    Ok(())
}

/// Render phoneme codes as eSpeak mnemonics (`-x`).
///
/// A `phonSWITCH` marker in the stream opens `(lang)` and swaps the phoneme
/// table used to resolve the mnemonics that follow, so a mid-clause language
/// switch prints `(en)h@l'oU(ru)` as upstream does instead of leaking the raw
/// marker phoneme.
fn format_x(
    codes: &[PhonemeCode],
    phdata: &PhonemeData,
    sep: Option<char>,
    tie: Option<char>,
    data_dir: &Path,
    lang: &str,
) -> String {
    let mut out = String::new();
    let mut word_units: Vec<String> = Vec::new();
    // The table the codes that follow belong to; `None` = the clause's own.
    let mut switched: Option<PhonemeData> = None;

    // A stress marker is written as part of the phoneme it precedes, as in C,
    // where the separator goes *before* the stress: `tS.'i:.z`, not `tS.'.i:.z`.
    let mut pending_stress = String::new();
    let push_unit = |u: String, word_units: &mut Vec<String>, pending: &mut String| {
        if u.is_empty() {
            return;
        }
        // `--tie` goes inside the phoneme's own name, so apply it here rather
        // than between units.
        let tied = match tie {
            Some(t) => tie_unit(&u, t),
            None => u,
        };
        word_units.push(format!("{}{}", std::mem::take(pending), tied));
    };

    let flush_word = |out: &mut String, word_units: &mut Vec<String>, sep: Option<char>| {
        if word_units.is_empty() {
            return;
        }
        let piece = match sep {
            None => word_units.concat(),
            Some(s) => word_units.join(&s.to_string()),
        };
        out.push_str(&piece);
        word_units.clear();
    };

    for pc in codes {
        if let Some(espeak_ng::translate::CodeMarker::LangSwitch(target)) = &pc.marker {
            flush_word(&mut out, &mut word_units, sep);
            // A *closing* marker binds to the word it follows — upstream writes
            // `(en)h@l'oU(ru) p@-r…`, so the word-boundary space moves after it.
            // (A switched word emits its own word boundary and the separator
            // token emits another, so there can be more than one space here.)
            let trailing_space = target == lang && out.ends_with(' ');
            while target == lang && out.ends_with(' ') {
                out.pop();
            }
            out.push_str(&format!(
                "({})",
                espeak_ng::translate::switch_marker_name(data_dir, target)
            ));
            if trailing_space {
                out.push(' ');
            }
            switched = if target == lang {
                None
            } else {
                // Load the target's table; if it has none, keep resolving with
                // the clause's table rather than dropping the word.
                PhonemeData::load(data_dir).ok().and_then(|mut d| {
                    espeak_ng::translate::select_phoneme_table(&mut d, data_dir, target)
                        .ok()
                        .map(|_| d)
                })
            };
            continue;
        }
        // A tone of the clause's own table on a switched word's vowel.
        if matches!(
            pc.marker,
            Some(espeak_ng::translate::CodeMarker::ClauseTone)
        ) {
            if let Some(ph) = phdata.get(pc.code) {
                push_unit(ph.mnemonic_display(), &mut word_units, &mut pending_stress);
            }
            continue;
        }
        let phdata: &PhonemeData = switched.as_ref().unwrap_or(phdata);

        if pc.is_boundary && pc.code == 15 {
            // A word boundary flushes whatever stress is pending with it.
            if !pending_stress.is_empty() {
                word_units.push(std::mem::take(&mut pending_stress));
            }
            flush_word(&mut out, &mut word_units, sep);
            out.push(' ');
            // A *space* separator is emitted at a word start too, which is why
            // C's `--sep` output has two spaces between words — but only once,
            // even where two boundaries meet (a switched word brings its own).
            if sep == Some(' ') && !out.ends_with("  ") {
                out.push(' ');
            }
            continue;
        }
        if pc.is_boundary && pc.code == 0 {
            flush_word(&mut out, &mut word_units, sep);
            if pc.clause_char.is_some() {
                out.push('\n');
            } else {
                out.push(' ');
            }
            continue;
        }

        if pc.code == 15 && !pc.is_boundary {
            flush_word(&mut out, &mut word_units, sep);
            out.push(' ');
            // A *space* separator is emitted at a word start too, which is why
            // C's `--sep` output has two spaces between words — but only once,
            // even where two boundaries meet (a switched word brings its own).
            if sep == Some(' ') && !out.ends_with("  ") {
                out.push(' ');
            }
            continue;
        }

        match pc.code {
            PHON_STRESS_P | PHON_STRESS_P2 | PHON_STRESS_TONIC => pending_stress.push('\''),
            PHON_STRESS_2 | PHON_STRESS_3 => pending_stress.push(','),
            PHON_STRESS_U | PHON_STRESS_PREV => {}
            PHON_LENGTHEN => {
                push_unit(":".to_string(), &mut word_units, &mut pending_stress);
            }
            0 if !pc.is_boundary => {}
            c => {
                if let Some(ph) = phdata.get(c) {
                    if ph.typ == 1 && ph.program == 0 {
                        match ph.std_length {
                            4 => pending_stress.push('\''),
                            2 | 3 => pending_stress.push(','),
                            _ => {}
                        }
                    } else {
                        // Type-1 phonemes that carry a program are *tone*
                        // phonemes (Mandarin `55`/`214`/…), which C writes out
                        // with `WritePhMnemonic` like any other phoneme.
                        push_unit(ph.mnemonic_display(), &mut word_units, &mut pending_stress);
                    }
                }
            }
        }
    }

    flush_word(&mut out, &mut word_units, sep);
    // A suppressed clause boundary (a period before a lowercase word, a comma
    // between digits) leaves the surrounding separators behind; upstream prints
    // a single space there.  With a space separator the doubling is intentional.
    if sep != Some(' ') {
        while out.contains("  ") {
            out = out.replace("  ", " ");
        }
    }
    // Word boundaries either side of a clause break leave stray spaces at the
    // ends of lines (`'eI \n b'i:` where upstream writes `'eI\nb'i:`).
    let out: String = out
        .split('\n')
        .map(str::trim)
        .collect::<Vec<_>>()
        .join("\n");
    out.trim_end().to_string()
}

/// Map the `-b` value to an [`Encoding`].  1/unset = UTF-8, 2 = ISO-8859-1
/// (Latin-1, the common 8-bit default), 4 = UCS-2 (16-bit little-endian).
fn input_encoding(b: Option<u32>) -> espeak_ng::Encoding {
    use espeak_ng::Encoding;
    match b {
        Some(2) => Encoding::Iso8859_1,
        Some(4) => Encoding::Ucs2,
        _ => Encoding::Utf8,
    }
}

fn gather_text(cli: &Cli) -> std::io::Result<String> {
    let enc = input_encoding(cli.input_encoding);
    let is_utf8 = matches!(enc, espeak_ng::Encoding::Utf8);
    // Decode raw input bytes with the `-b` encoding.  Invalid UTF-8 is replaced
    // rather than rejected, so the valid text around it is still spoken.
    let decode = |bytes: Vec<u8>| -> String {
        if is_utf8 {
            return match String::from_utf8(bytes) {
                Ok(text) => text,
                Err(e) => String::from_utf8_lossy(e.as_bytes()).into_owned(),
            };
        }
        espeak_ng::encoding::decode_to_string(&bytes, enc)
            .unwrap_or_else(|_| String::from_utf8_lossy(&bytes).into_owned())
    };
    if let Some(ref path) = cli.file_input {
        return Ok(decode(std::fs::read(path)?));
    }
    if cli.stdin_all || (cli.positionals.is_empty() && !std::io::stdin().is_terminal()) {
        let mut buf = Vec::new();
        std::io::stdin().read_to_end(&mut buf)?;
        return Ok(decode(buf));
    }
    if !cli.positionals.is_empty() {
        let mut s = String::new();
        for (i, os) in cli.positionals.iter().enumerate() {
            if i > 0 {
                s.push(' ');
            }
            s.push_str(&os.to_string_lossy());
        }
        return Ok(s);
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::InvalidInput,
        "espeak-ng: no text provided (pass text as arguments, use -f, or pipe stdin)",
    ))
}

fn resolved_data_dir(path_arg: Option<&Path>) -> PathBuf {
    if let Some(p) = path_arg {
        if p.join("espeak-ng-data").join("en_dict").exists() {
            return p.join("espeak-ng-data");
        }
        if p.join("en_dict").exists() {
            return p.to_path_buf();
        }
        return p.to_path_buf();
    }
    PathBuf::from(default_data_dir())
}

/// `--word-events`: one `espeak-word-v1<TAB>audio-ms<TAB>source-byte-offset`
/// record per spoken word on **stderr** (stdout stays pure WAV).
///
/// This is the CLI surface of the library's word events
/// ([`EspeakNg::synth_with_events`]) — the same records the
/// `rust-tts-wrapper` eSpeak engine consumes, formerly shipped there as a
/// local patch.  The next record's time is the previous word's end; library
/// users should prefer `synth_with_word_events`, which also carries the
/// word text, its length, and sample-accurate timings.  With `--markup`
/// the records still carry measured timings, and the offsets are byte
/// offsets in the original SSML source.
fn emit_word_events(events: &[espeak_ng::engine::SynthEvent]) {
    use espeak_ng::engine::EventKind;

    for event in events {
        if matches!(event.kind, EventKind::Word(_)) {
            eprintln!(
                "espeak-word-v1\t{}\t{}",
                event.audio_position_ms, event.text_position
            );
        }
    }
}

/// `--split=<minutes>`: write the audio as `<name>_01<ext>`, `<name>_02<ext>`, …
/// cutting at the first sentence boundary after each `minutes` of audio — the
/// `samples_total > samples_split` test in upstream's `SynthCallback`, which
/// numbers the parts with `%s_%.2d%s` and keeps an extension of up to four
/// characters (`out.wav` → `out_01.wav`, `out` → `out_01`).
fn write_split_wavs(
    path: &Path,
    pcm: &[i16],
    rate: u32,
    events: &[espeak_ng::engine::SynthEvent],
    minutes: u32,
) -> std::io::Result<()> {
    use espeak_ng::engine::EventKind;

    let name = path.to_string_lossy().into_owned();
    let (stem, ext) = match name.rfind('.') {
        Some(ix) if name.len() - ix <= 4 => (&name[..ix], &name[ix..]),
        _ => (name.as_str(), ""),
    };

    let limit = minutes as usize * 60 * rate as usize;
    let at_sample = |ms: u32| (ms as u64 * rate as u64 / 1000) as usize;
    let mut cuts = vec![0usize];
    for e in events {
        if e.kind != EventKind::Sentence {
            continue;
        }
        let at = at_sample(e.audio_position_ms).min(pcm.len());
        if cuts
            .last()
            .is_some_and(|&last| at > last && at - last > limit)
        {
            cuts.push(at);
        }
    }
    cuts.push(pcm.len());

    for (n, (&from, &to)) in cuts.iter().zip(cuts.iter().skip(1)).enumerate() {
        let mut buf = Vec::new();
        write_wav_16_mono(&mut buf, pcm.get(from..to).unwrap_or_default(), rate)
            .map_err(|e| std::io::Error::other(format!("{e}")))?;
        std::fs::write(format!("{stem}_{:02}{ext}", n + 1), &buf)?;
    }
    Ok(())
}

fn write_wav_16_mono(w: &mut Vec<u8>, samples: &[i16], sample_rate: u32) -> std::io::Result<()> {
    // (A WAV file's sizes are 32-bit.)
    let data_bytes = u32::try_from(samples.len().saturating_mul(2)).unwrap_or(u32::MAX);
    let riff_len = data_bytes.saturating_add(36);

    w.clear();
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&riff_len.to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&sample_rate.to_le_bytes());
    let byte_rate = sample_rate * 2;
    w.extend_from_slice(&byte_rate.to_le_bytes());
    w.extend_from_slice(&2u16.to_le_bytes());
    w.extend_from_slice(&16u16.to_le_bytes());
    w.extend_from_slice(b"data");
    w.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        w.extend_from_slice(&s.to_le_bytes());
    }
    Ok(())
}

fn parse_args(args: Vec<OsString>) -> Cli {
    let mut cli = Cli {
        voice: "en".to_string(),
        ..Default::default()
    };
    let mut i = 0;
    let mut posix_end = false;
    // Upstream keeps one separator *character* (`phonemes_separator`) and a
    // sticky tie *flag* (`espeakPHONEMES_TIE`): `--sep` and `--tie` both set the
    // character, but only `--tie` sets the flag — and nothing clears it.  So
    // `--tie --sep=.` ties with a dot, while `--sep=. --tie` ties with U+0361.
    // `cli.sep` holds the character until the end of parsing.
    let mut tie_mode = false;
    while let Some(arg) = args.get(i) {
        if posix_end {
            cli.positionals.push(arg.clone());
            i += 1;
            continue;
        }
        let s = arg.to_string_lossy();
        if s == "--" {
            posix_end = true;
            i += 1;
            continue;
        }
        if s == "-" {
            cli.positionals.push(arg.clone());
            i += 1;
            continue;
        }
        if s.starts_with("--") {
            if let Some(rest) = s.strip_prefix("--path=") {
                cli.path_override = Some(PathBuf::from(rest));
            } else if s == "--path" {
                if let Some(p) = args.get(i + 1) {
                    cli.path_override = Some(PathBuf::from(p));
                    i += 1;
                }
            } else if let Some(rest) = s.strip_prefix("--phonout=") {
                cli.phonout = Some(PathBuf::from(rest));
            } else if s == "--phonout" {
                if let Some(p) = args.get(i + 1) {
                    cli.phonout = Some(PathBuf::from(p));
                    i += 1;
                }
            } else if let Some(rest) = s.strip_prefix("--sep=") {
                cli.sep = parse_sep_value(rest);
                cli.x_mnem = true; // `--sep`/`--tie` imply `-x`, as in C
            } else if s == "--sep" {
                // An *optional* argument only attaches with `=`, as getopt does:
                // `--sep` on its own means a space, and the word that follows is
                // text, not the separator.
                cli.sep = Some(' ');
                cli.x_mnem = true;
            } else if let Some(rest) = s.strip_prefix("--ipa=") {
                // The deprecated numeric forms: 1 = `_` between phonemes,
                // 2 = a U+0361 tie, 3 = a ZWJ tie.  Anything else is plain IPA.
                cli.ipa = true;
                match rest.parse::<u32>().unwrap_or(0) {
                    1 => cli.sep = Some('_'),
                    2 => {
                        cli.sep = Some('\u{361}');
                        tie_mode = true;
                    }
                    3 => {
                        cli.sep = Some('\u{200d}');
                        tie_mode = true;
                    }
                    _ => {}
                }
            } else if s == "--split" {
                // An *optional* argument, so a bare `--split` takes upstream's
                // 30-minute default and the next word stays text.
                cli.split_minutes = Some(30);
            } else if let Some(rest) = s.strip_prefix("--split=") {
                cli.split_minutes = Some(rest.parse().unwrap_or(0));
            } else if s == "--load" {
                cli.load_voice = true;
            } else if let Some(rest) = s.strip_prefix("--ssml-break=") {
                cli.ssml_break = rest.parse().ok();
            } else if s == "--ssml-break" {
                // A *required* argument, so the next word is the percentage.
                if let Some(a) = args.get(i + 1) {
                    cli.ssml_break = a.to_string_lossy().parse().ok();
                    i += 1;
                }
            } else {
                match s.as_ref() {
                    "--help" => cli.print_help = true,
                    "--version" => cli.print_version = true,
                    "--ipa" => cli.ipa = true,
                    "--markup" => cli.markup = true,
                    "--word-events" => cli.word_events = true,
                    "--stdout" => cli.stdout_wav = true,
                    "--stdin" => cli.stdin_all = true,
                    // --compile[=lang] / --compile-debug[=lang]: dictionary
                    // compilation.  --compile-phonemes[=src]: phoneme-table
                    // compilation.  Other --compile-* variants (mbrola/
                    // intonation) are accepted as no-ops (no source ships).
                    "--pho" => cli.pho = true,
                    _ if s.starts_with("--compile-mbrola=") => {
                        cli.compile_mbrola = Some(s["--compile-mbrola=".len()..].to_string());
                    }
                    "--compile-phonemes" => cli.compile_phonemes = Some(String::new()),
                    _ if s.starts_with("--compile-phonemes=") => {
                        cli.compile_phonemes = Some(s["--compile-phonemes=".len()..].to_string());
                    }
                    "--compile" | "--compile-debug" => cli.compile = Some(String::new()),
                    _ if s.starts_with("--compile=") => {
                        cli.compile = Some(s["--compile=".len()..].to_string());
                    }
                    _ if s.starts_with("--compile-debug=") => {
                        cli.compile = Some(s["--compile-debug=".len()..].to_string());
                    }
                    _ if s.starts_with("--compile") => {}
                    "--voices" => cli.list_voices = true,
                    _ if s.starts_with("--voices=") => {
                        cli.list_voices = true;
                        cli.voices_filter = Some(s["--voices=".len()..].to_string());
                    }
                    // A tie goes *inside* a phoneme name, a separator between
                    // phonemes; both write the same character slot.
                    _ if s == "--tie" => {
                        cli.sep = Some('\u{361}'); // combining double inverted breve
                        tie_mode = true;
                        cli.x_mnem = true;
                    }
                    _ if s.starts_with("--tie=") => {
                        cli.sep = parse_tie_value(&s["--tie=".len()..]);
                        tie_mode = true;
                        cli.x_mnem = true;
                    }
                    "--punct" => cli.punct = Some(Vec::new()),
                    _ if s.starts_with("--punct=") => {
                        let chars = s["--punct=".len()..].trim_matches('"').chars().collect();
                        cli.punct = Some(chars);
                    }
                    _ => {
                        cli.had_unknown.get_or_insert(s.to_string());
                    }
                }
            }
            i += 1;
            continue;
        }
        if s.starts_with('-') && s != "-" {
            let mut idx = 1usize;
            let bytes = s.as_bytes();
            while let Some(&b) = bytes.get(idx) {
                let c = b as char;
                match c {
                    'h' => cli.print_help = true,
                    'q' => cli.quiet = true,
                    'x' => cli.x_mnem = true,
                    'm' => cli.markup = true,
                    'v' => {
                        if idx + 1 < bytes.len() {
                            let voice = &s[idx + 1..];
                            cli.voice = normalize_voice_tag(voice);
                            cli.voice_raw = Some(voice.to_string());
                            idx = bytes.len();
                        } else if let Some(n) = args.get(i + 1) {
                            let voice = n.to_string_lossy();
                            cli.voice = normalize_voice_tag(&voice);
                            cli.voice_raw = Some(voice.into_owned());
                            i += 1;
                        }
                    }
                    's' => {
                        let (n, skip) = parse_trailing_u32(&s[idx + 1..]);
                        if let Some(v) = n {
                            cli.rate = Some(v);
                            idx = bytes.len();
                        } else if let Some(a) = args.get(i + 1) {
                            if let Ok(v) = a.to_string_lossy().parse::<u32>() {
                                cli.rate = Some(v);
                                i += 1;
                            }
                        }
                        let _ = skip;
                    }
                    'p' => {
                        let (n, _) = parse_trailing_u32(&s[idx + 1..]);
                        if let Some(v) = n {
                            cli.pitch = Some(v);
                            idx = bytes.len();
                        } else if let Some(a) = args.get(i + 1) {
                            if let Ok(v) = a.to_string_lossy().parse::<u32>() {
                                cli.pitch = Some(v);
                                i += 1;
                            }
                        }
                    }
                    'P' => {
                        let (n, _) = parse_trailing_u32(&s[idx + 1..]);
                        if let Some(v) = n {
                            cli.range = Some(v);
                            idx = bytes.len();
                        } else if let Some(a) = args.get(i + 1) {
                            if let Ok(v) = a.to_string_lossy().parse::<u32>() {
                                cli.range = Some(v);
                                i += 1;
                            }
                        }
                    }
                    'a' => {
                        let (n, _) = parse_trailing_u32(&s[idx + 1..]);
                        if let Some(v) = n {
                            cli.amplitude = Some(v);
                            idx = bytes.len();
                        } else if let Some(a) = args.get(i + 1) {
                            if let Ok(v) = a.to_string_lossy().parse::<u32>() {
                                cli.amplitude = Some(v);
                                i += 1;
                            }
                        }
                    }
                    'k' | 'g' | 'b' | 'l' => {
                        // Numeric-argument options. `-k` (capitals) and `-g`
                        // (word gap) are applied; `-b` (input encoding) and
                        // `-l` (line length) are accepted for parity.
                        let (n, _) = parse_trailing_u32(&s[idx + 1..]);
                        let val = if let Some(v) = n {
                            idx = bytes.len();
                            Some(v)
                        } else if let Some(a) = args.get(i + 1) {
                            a.to_string_lossy().parse::<u32>().ok().inspect(|_| i += 1)
                        } else {
                            None
                        };
                        match c {
                            'k' => cli.capitals = val,
                            'g' => cli.word_gap = val,
                            'b' => cli.input_encoding = val,
                            _ => {} // -l: accepted, no effect
                        }
                    }
                    'd' => {
                        // Audio device: no playback here, so it is parsed (and
                        // its argument consumed) but never used.
                        if idx + 1 < bytes.len() {
                            cli.device = Some(s[idx + 1..].to_string());
                            idx = bytes.len();
                        } else if let Some(a) = args.get(i + 1) {
                            cli.device = Some(a.to_string_lossy().into_owned());
                            i += 1;
                        }
                    }
                    'z' => cli.no_final_pause = true,
                    'D' => cli.deterministic = true,
                    'X' => cli.trace_rules = true,
                    'w' => {
                        if idx + 1 < bytes.len() {
                            cli.wave_out = Some(PathBuf::from(&s[idx + 1..]));
                            idx = bytes.len();
                        } else if let Some(a) = args.get(i + 1) {
                            cli.wave_out = Some(PathBuf::from(a));
                            i += 1;
                        }
                    }
                    'f' => {
                        if idx + 1 < bytes.len() {
                            cli.file_input = Some(PathBuf::from(&s[idx + 1..]));
                            idx = bytes.len();
                        } else if let Some(a) = args.get(i + 1) {
                            cli.file_input = Some(PathBuf::from(a));
                            i += 1;
                        }
                    }
                    _ => {
                        cli.had_unknown.get_or_insert(format!("-{c}"));
                        idx = bytes.len();
                    }
                }
                idx += 1;
            }
            i += 1;
            continue;
        }
        cli.positionals.push(arg.clone());
        i += 1;
    }
    // The character belongs to whichever mode the flag selected.
    if tie_mode {
        cli.tie = cli.sep.take().or(Some('\u{361}'));
    }
    cli
}

fn parse_trailing_u32(rest: &str) -> (Option<u32>, ()) {
    if rest.is_empty() {
        return (None, ());
    }
    if let Ok(v) = rest.parse::<u32>() {
        return (Some(v), ());
    }
    (None, ())
}

/// `--tie[=<c>]`: no value means U+0361 (combining double inverted breve) and
/// `z` means U+200D (zero-width joiner), as upstream documents.
fn parse_tie_value(s: &str) -> Option<char> {
    if s.is_empty() {
        return Some('\u{361}');
    }
    if s == "z" {
        return Some('\u{200d}');
    }
    s.chars().next()
}

/// Insert `tie` inside a phoneme's name, before every character after the first
/// that is a letter — C's `--tie` handling in `GetTranslatedPhonemeString`,
/// which turns `tʃ` into `t͡ʃ` and leaves `ˈiː` alone.  Modifier letters and
/// combining marks (U+02B0-U+036F) never take one.
fn tie_unit(unit: &str, tie: char) -> String {
    let mut out = String::with_capacity(unit.len() + 2);
    for (i, c) in unit.chars().enumerate() {
        if i > 0 && c.is_alphabetic() && !matches!(c as u32, 0x2b0..=0x36f) {
            out.push(tie);
        }
        out.push(c);
    }
    out
}

fn parse_sep_value(s: &str) -> Option<char> {
    if s == "z" {
        return Some('\u{200c}');
    }
    let mut it = s.chars();
    let c = it.next()?;
    Some(c)
}

fn print_help() {
    let prog = argv0_display();
    println!(
        "\
{prog} — Rust port of eSpeak NG (subset of upstream CLI).

{prog} [options] [\"text …\"]

Phonemes / IPA
  --ipa[=1|2|3]    IPA to stdout (or --phonout).  The deprecated numeric forms
                   are 1 = `_` between phonemes, 2 = a U+0361 tie, 3 = a ZWJ tie
  -x               Phoneme mnemonics (Kirshenbaum-style)
  -q               No audio (useful with --ipa / -x)
  --sep[=<c>]      Separator between phonemes (none = space, `z` = U+200C)
  --tie[=<c>]      Tie *inside* a phoneme (none = U+0361, `z` = U+200D).
                   --sep and --tie share one slot: the last one given wins
  --pho            MBROLA .pho phoneme/duration/pitch script to stdout
  --phonout=<f>    Write phoneme output to file
  -X               Trace the translation rules that match each letter

Voice / data
  -v <voice>       Voice / language tag (e.g. en-us, de, fr)
  --load           Read the -v voice from a file path instead of the installed
                   voices (its language and pitch are applied)
  --voices[=<lang>]  List available voices (optionally filtered by language)
  --path=<dir>     Parent of espeak-ng-data/ or data dir itself

Speech (WAV only; playback not implemented)
  -w <wav>         Write WAV
  --stdout         WAV to stdout
  --split[=<min>]  Split -w output into <name>_01, _02, … at the first sentence
                   boundary past every <min> minutes (default 30)
  --word-events    Emit word starts as versioned records on stderr:
                   espeak-word-v1<TAB>audio-ms<TAB>source-byte-offset
  -s -p -P -a      Speed, pitch, pitch range, amplitude (same ranges as upstream)
  -g <n>           Word gap, in units of 10 ms
  -z               No pause at the end of the text
  -d <device>      Audio device (accepted; this port has no playback)

Text
  -f <file>        Input text file
  --stdin          Read all stdin as one string
  -m, --markup     Interpret SSML markup
  --ssml-break=<n> Scale every SSML <break time=…> by <n> percent
  --punct[=CHARS]  Announce punctuation by name (all, or only the given chars)
  -k <n>           Announce capital letters: 1 = a tone, 2 = \"capital\", ≥3 = a
                   pitch raise of <n> Hz
  -b <n>           Input encoding: 1 = UTF-8, 2 = 8-bit, 4 = 16-bit
  -l <n>           Line length (accepted for parity; no effect)

Compile
  --compile[=<lang>]  Compile <lang>_list + <lang>_rules (in the data dir) into
                      <lang>_dict (default <lang> = the -v voice's language).
                      --compile-debug[=<lang>] is accepted as the same thing
  --compile-mbrola=<src>      Compile an MBROLA phoneme-translation source into
                              <data>/mbrola_ph/<name>_phtrans
  --compile-phonemes[=<src>]  Compile a phoneme-table source (default: the data
                      dir's `phonemes`) into `phontab` (table only)

Other
  -D               Deterministic random mode (pin the unvoiced-noise seed)
  -h, --help       This help
  --version        Version and data directory

Environment
  ESPEAK_DATA_PATH   Directory containing en_dict, phontab, …

Installation (cargo)
  cargo install espeak-ng              # installs espeak-ng-rs + espeak-ng (default)
  cargo install espeak-ng --no-default-features   # only espeak-ng-rs (keeps C espeak-ng on PATH)
  cargo install espeak-ng --bin espeak-ng-rs     # install a single binary
",
    );
}

/// C prints "Invalid phoneme code N" on standard output for each phoneme it
/// drops reading a word against a table that lacks it (see
/// `take_invalid_phoneme_codes`).
fn print_invalid_phoneme_codes() {
    for code in espeak_ng::translate::take_invalid_phoneme_codes() {
        println!("Invalid phoneme code {code}");
    }
}
