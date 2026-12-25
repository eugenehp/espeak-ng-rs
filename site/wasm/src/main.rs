//! `espeak-ng-web <ipa|wav|stream> <voice> <rate> <pitch> [<sound>]`, with the
//! text on stdin. `<sound>` is a voice preset (`natural`, `clear`, `warm`,
//! `female`); absent or empty, eSpeak NG's own voice.
//!
//! `ipa` writes the IPA transcription to stdout; `wav` writes a 16-bit mono
//! WAV file; `stream` writes the sample rate as a little-endian `u32`, then
//! each clause as soon as it is rendered: its byte length as a `u32` and its
//! 16-bit mono samples, flushed so the page can play it while the rest renders. The data directory is `/data`, which the page's worker fills
//! before each run. On failure the message goes to stderr and the exit code
//! is 1.

use std::io::{Read, Write};
use std::path::Path;
use std::process::ExitCode;

use espeak_ng::engine::Parameter;
use espeak_ng::EspeakNg;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (mode, voice, rate, pitch, sound) = match args.as_slice() {
        [m, v, r, p] => (m, v, r, p, ""),
        [m, v, r, p, s] => (m, v, r, p, s.as_str()),
        _ => return Err("usage: espeak-ng-web <ipa|wav|stream> <voice> <rate> <pitch> [<sound>]".into()),
    };
    let rate: i32 = rate.parse().map_err(|_| format!("bad rate: {rate}"))?;
    let pitch: i32 = pitch.parse().map_err(|_| format!("bad pitch: {pitch}"))?;

    let mut text = String::new();
    std::io::stdin()
        .read_to_string(&mut text)
        .map_err(|e| e.to_string())?;

    let mut engine =
        EspeakNg::with_data_dir(voice, Path::new("/data")).map_err(|e| e.to_string())?;
    // The preset first, so the page's rate and pitch still apply.
    match sound {
        "" | "default" => {}
        name => engine.apply_preset(
            espeak_ng::Preset::from_name(name).ok_or_else(|| format!("unknown sound: {name}"))?,
        ),
    }
    engine.set_parameter(Parameter::Rate, rate);
    engine.set_parameter(Parameter::Pitch, pitch);

    let out = match mode.as_str() {
        "ipa" => engine
            .text_to_phonemes(&text)
            .map_err(|e| e.to_string())?
            .into_bytes(),
        "wav" => {
            let (pcm, sample_rate) = engine.synth(&text).map_err(|e| e.to_string())?;
            wav(&pcm, sample_rate)
        }
        "stream" => return stream(&engine, &text),
        _ => return Err(format!("unknown mode: {mode}")),
    };
    std::io::stdout().write_all(&out).map_err(|e| e.to_string())
}

/// The `stream` mode: clause by clause, each chunk flushed as it is rendered.
fn stream(engine: &EspeakNg, text: &str) -> Result<(), String> {
    let mut out = std::io::stdout().lock();
    out.write_all(&engine.sample_rate().to_le_bytes())
        .and_then(|()| out.flush())
        .map_err(|e| e.to_string())?;
    let mut failed = None;
    engine
        .synth_streaming(text, |pcm, _is_final| {
            let mut frame = Vec::with_capacity(4 + pcm.len() * 2);
            frame.extend_from_slice(
                &u32::try_from(pcm.len() * 2)
                    .unwrap_or(u32::MAX)
                    .to_le_bytes(),
            );
            for s in pcm {
                frame.extend_from_slice(&s.to_le_bytes());
            }
            failed = out.write_all(&frame).and_then(|()| out.flush()).err();
            failed.is_some()
        })
        .map_err(|e| e.to_string())?;
    failed.map_or(Ok(()), |e| Err(e.to_string()))
}

/// A canonical 44-byte-header PCM WAV file: 16-bit, mono.
fn wav(pcm: &[i16], sample_rate: u32) -> Vec<u8> {
    let data_len = u32::try_from(pcm.len() * 2).unwrap_or(u32::MAX);
    let mut out = Vec::with_capacity(44 + pcm.len() * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in pcm {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}
