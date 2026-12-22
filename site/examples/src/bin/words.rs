//! IPA per word
//! Get each word's transcription with its position in the input text.

use espeak_ng::EspeakNg;

fn main() -> Result<(), espeak_ng::Error> {
    let engine = EspeakNg::new("en")?;
    let text = "Read the record, then record the read.";
    for w in engine.text_to_phoneme_words(text)? {
        let source = text.get(w.offset..w.offset + w.length).unwrap_or("?");
        println!("{source:10} {}", w.phonemes);
    }
    Ok(())
}
