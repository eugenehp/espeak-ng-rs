//! List voices
//! Enumerate the voices in the data directory, then use one by name or with a variant.

use espeak_ng::voices::list_voices;
use espeak_ng::EspeakNg;

fn main() -> Result<(), espeak_ng::Error> {
    let engine = EspeakNg::new("en")?;
    let voices = list_voices(engine.data_path());
    println!("{} voices", voices.len());
    for v in voices.iter().filter(|v| v.language.starts_with("pt")) {
        println!("{:8} {}", v.language, v.name);
    }

    // `+variant` picks one of the voice variants (voices/!v): f1–f5, m1–m7, whisper, …
    let (pcm, _) = EspeakNg::new("pt-br+f3")?.synth("Olá, tudo bem?")?;
    println!("{} samples", pcm.len());
    Ok(())
}
