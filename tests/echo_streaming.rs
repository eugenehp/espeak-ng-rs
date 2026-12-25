//! A voice with an echo (`+f2`, `+f3`, …) streams clause by clause like any
//! other, and the chunks still add up to `synth` exactly.

use std::path::Path;

use espeak_ng::EspeakNg;

#[test]
fn echo_voices_stream_and_match_synth() {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("espeak-ng-data");
    if !data.join("en_dict").exists() {
        return;
    }
    let text = "One. Two, three. The birch canoe slid on the smooth planks.";
    for voice in ["en-us+f2", "en-us+f3", "en-us"] {
        let e = EspeakNg::with_data_dir(voice, &data).unwrap();
        let (pcm, _) = e.synth(text).unwrap();
        let mut chunks = 0;
        let mut joined = Vec::new();
        e.synth_streaming(text, |c, _| {
            chunks += 1;
            joined.extend_from_slice(c);
            false
        })
        .unwrap();
        assert!(chunks > 1, "{voice}: {chunks} chunk(s)");
        assert_eq!(joined, pcm, "{voice}: streamed audio differs from synth");

        let mut with_events = Vec::new();
        e.synth_streaming_with_events(text, |c, _, _| {
            with_events.extend_from_slice(c);
            false
        })
        .unwrap();
        assert_eq!(
            with_events, pcm,
            "{voice}: streamed-with-events audio differs"
        );
    }
}
