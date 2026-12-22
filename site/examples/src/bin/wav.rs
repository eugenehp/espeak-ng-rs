//! Speak to a WAV file
//! Build an engine with a voice, rate and pitch, synthesize, and write 16-bit mono WAV.

use std::fs::File;
use std::io::{BufWriter, Write};

use espeak_ng::EspeakNg;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let engine = EspeakNg::builder()
        .voice("en-gb")
        .rate(160) // words per minute
        .pitch(40) // 0–100
        .build()?;

    let (samples, rate) = engine.synth("The quick brown fox jumps over the lazy dog.")?;

    let mut out = BufWriter::new(File::create("fox.wav")?);
    let data_len = (samples.len() * 2) as u32;
    out.write_all(b"RIFF")?;
    out.write_all(&(36 + data_len).to_le_bytes())?;
    out.write_all(b"WAVEfmt ")?;
    out.write_all(&16u32.to_le_bytes())?;
    out.write_all(&1u16.to_le_bytes())?; // PCM
    out.write_all(&1u16.to_le_bytes())?; // mono
    out.write_all(&rate.to_le_bytes())?;
    out.write_all(&(rate * 2).to_le_bytes())?;
    out.write_all(&2u16.to_le_bytes())?;
    out.write_all(&16u16.to_le_bytes())?;
    out.write_all(b"data")?;
    out.write_all(&data_len.to_le_bytes())?;
    for s in &samples {
        out.write_all(&s.to_le_bytes())?;
    }
    println!("wrote fox.wav: {:.2} s at {rate} Hz", samples.len() as f32 / rate as f32);
    Ok(())
}
