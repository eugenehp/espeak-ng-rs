//! Bundled data
//! Ship the data inside the binary: enable a `bundled-data-<lang>` feature and write it out at start-up.

use espeak_ng::EspeakNg;

// Cargo.toml: espeak-ng = { version = "…", features = ["bundled-data-uk"] }
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::temp_dir().join("espeak-ng-data");
    espeak_ng::install_bundled_language(&dir, "uk")?;

    let engine = EspeakNg::with_data_dir("uk", &dir)?;
    println!("{}", engine.text_to_phonemes("Добрий день")?);
    Ok(())
}
