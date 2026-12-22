//! Streaming
//! Receive audio clause by clause, so playback can start before the whole text is rendered.

use espeak_ng::EspeakNg;

fn main() -> Result<(), espeak_ng::Error> {
    let engine = EspeakNg::new("en")?;
    let text = "This is the first clause. Here is the second; and a third, at last.";
    let mut chunks = 0;
    let rate = engine.synth_streaming(text, |samples, is_final| {
        chunks += 1;
        println!("chunk {chunks}: {} samples, final: {is_final}", samples.len());
        false // return true to stop early
    })?;
    println!("sample rate {rate} Hz");
    Ok(())
}
