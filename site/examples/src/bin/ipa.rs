//! Text to IPA
//! Transcribe text in any supported language with the one-shot helper.

fn main() -> Result<(), espeak_ng::Error> {
    for (lang, text) in [
        ("en", "hello world"),
        ("en-us", "tomato"),
        ("de", "schön"),
        ("fr", "bonjour"),
        ("en", "I walked 42 miles"),
    ] {
        println!("{lang:6} {text:20} {}", espeak_ng::text_to_ipa(lang, text)?);
    }
    Ok(())
}
