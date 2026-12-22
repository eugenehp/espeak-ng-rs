// tests/word_events_cli.rs
//
// `--word-events`: plain-text word starts as `espeak-word-v1` records on
// stderr, WAV on stdout — the CLI surface of `EspeakNg::synth_with_events`
// consumed by the rust-tts-wrapper eSpeak engine.  Skips without local data.

use std::path::Path;
use std::process::Command;

fn have_data() -> bool {
    Path::new("espeak-ng-data/en_dict").exists()
}

/// Run the CLI with --stdout --word-events; return (stderr records, stdout wav bytes).
fn run_word_events(text: &str) -> (Vec<(u64, usize)>, Vec<u8>) {
    run_word_events_args(text, &[])
}

fn run_word_events_args(text: &str, extra: &[&str]) -> (Vec<(u64, usize)>, Vec<u8>) {
    let out = Command::new(env!("CARGO_BIN_EXE_espeak_cli"))
        .args([
            "--path=espeak-ng-data",
            "-v",
            "en",
            "--stdout",
            "--word-events",
            "-b",
            "1",
        ])
        .args(extra)
        .arg("--stdin")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("run");
    let mut child = out;
    {
        use std::io::Write as _;
        child
            .stdin
            .as_mut()
            .expect("stdin")
            .write_all(text.as_bytes())
            .expect("write stdin");
    }
    let out = child.wait_with_output().expect("output");
    assert!(out.status.success(), "exit: {}", out.status);
    assert!(out.stdout.starts_with(b"RIFF"), "stdout must stay pure WAV");
    let stderr = String::from_utf8_lossy(&out.stderr);
    let records = stderr
        .lines()
        .filter_map(|line| {
            let rest = line.strip_prefix("espeak-word-v1\t")?;
            let (ms, offset) = rest.split_once('\t')?;
            Some((ms.parse().ok()?, offset.parse().ok()?))
        })
        .collect();
    (records, out.stdout)
}

#[test]
fn word_events_records_match_spoken_words() {
    if !have_data() {
        eprintln!("[SKIP] no en data");
        return;
    }
    let (records, wav) = run_word_events("hello world");
    assert_eq!(records.len(), 2, "one record per word: {records:?}");
    assert_eq!(records[0].1, 0, "hello at byte 0");
    assert_eq!(records[1].1, 6, "world at byte 6");
    assert_eq!(records[0].0, 0, "first word at audio 0 ms");
    assert!(records[1].0 > 0, "second word starts later");
    let total_ms = (wav.len() as u64 - 44) / 2 * 1000 / 22050;
    assert!(records[1].0 < total_ms, "within the WAV");
}

#[test]
fn word_events_no_phantom_word_after_final_period() {
    if !have_data() {
        eprintln!("[SKIP] no en data");
        return;
    }
    // Regression: the trailing clause boundary used to label the final
    // pause a word at the end of the text (`offset == text.len()` at the
    // exact audio end), which consumers had to filter out.
    let text = "hello world.";
    let (records, wav) = run_word_events(text);
    assert_eq!(records.len(), 2, "two words, no phantom: {records:?}");
    assert!(records.iter().all(|&(_, off)| off < text.len()));
    let total_ms = (wav.len() as u64 - 44) / 2 * 1000 / 22050;
    assert!(records.iter().all(|&(ms, _)| ms < total_ms));
}

#[test]
fn word_events_absent_without_the_flag() {
    if !have_data() {
        eprintln!("[SKIP] no en data");
        return;
    }
    let out = Command::new(env!("CARGO_BIN_EXE_espeak_cli"))
        .args([
            "--path=espeak-ng-data",
            "-v",
            "en",
            "--stdout",
            "hello world",
        ])
        .output()
        .expect("run");
    assert!(out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !stderr.contains("espeak-word-v1"),
        "no records without --word-events: {stderr:?}"
    );
}

#[test]
fn word_events_with_markup_use_ssml_source_offsets() {
    if !have_data() {
        eprintln!("[SKIP] no en data");
        return;
    }
    // Measured through the splice now: offsets are byte offsets in the SSML
    // source, so they land on the words inside the tags.
    let text = "<speak>hello world</speak>";
    let (records, _wav) = run_word_events_args(text, &["-m"]);
    assert_eq!(records.len(), 2, "{records:?}");
    assert_eq!(records[0].1, text.find("hello").unwrap());
    assert_eq!(records[1].1, text.find("world").unwrap());
    assert!(
        records[1].0 > records[0].0,
        "measured, ordered: {records:?}"
    );
}

#[test]
fn help_advertises_word_events() {
    // Engines detect the facility by scanning --help (the wrapper does).
    let out = Command::new(env!("CARGO_BIN_EXE_espeak_cli"))
        .arg("--help")
        .output()
        .expect("run");
    assert!(out.status.success());
    let help = String::from_utf8_lossy(&out.stdout);
    assert!(
        help.contains("--word-events"),
        "help must mention it:\n{help}"
    );
}
