//! Word timings
//! Synthesize and find when each word starts and ends, e.g. to highlight words as they play.

use espeak_ng::EspeakNg;

fn main() -> Result<(), espeak_ng::Error> {
    let engine = EspeakNg::new("en")?;
    let (samples, rate, words) = engine.synth_with_word_events("Karaoke needs word timings.")?;
    println!("{} samples at {rate} Hz", samples.len());
    for w in words {
        println!("{:>5} ms – {:>5} ms  {}", w.start_ms, w.end_ms, w.text);
    }
    Ok(())
}
