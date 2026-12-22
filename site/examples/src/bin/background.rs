//! Background queue
//! Queue utterances on a worker thread, change voice between them, and wait for the queue to drain.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use espeak_ng::async_synth::AsyncSynth;

fn main() -> Result<(), espeak_ng::Error> {
    let total = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&total);
    let synth = AsyncSynth::new("en", None, move |chunk| {
        counter.fetch_add(chunk.samples.len(), Ordering::Relaxed);
        if chunk.is_final {
            println!("finished: {:?}", chunk.text);
        }
        false // return true to stop
    })?;

    synth.speak("Hello from a background thread.");
    synth.set_voice("de");
    synth.speak("Und jetzt auf Deutsch.");
    synth.synchronize();

    println!("{} samples in total", total.load(Ordering::Relaxed));
    Ok(())
}
