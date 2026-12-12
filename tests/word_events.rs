// tests/word_events.rs
//
// Word/sentence boundary events (`EspeakNg::synth_with_events`): each spoken
// word gets a `Word` event carrying its start time in the audio and a
// best-effort source `text_position`, bracketed by `Sentence` and
// `End`/`MsgTerminated`.  Skips when the local espeak-ng data is absent.

use std::path::Path;

use espeak_ng::{EspeakNg, EventKind};

fn engine(voice: &str) -> Option<EspeakNg> {
    let dir = Path::new("espeak-ng-data");
    if !dir.join("phontab").exists() {
        eprintln!("[SKIP] no local espeak-ng-data");
        return None;
    }
    EspeakNg::builder().voice(voice).data_dir(dir).build().ok()
}

#[test]
fn two_words_get_ordered_word_events() {
    let Some(e) = engine("en") else { return };
    let (pcm, rate, events) = e.synth_with_events("hello world").expect("synth");
    assert_eq!(rate, 22050);

    let words: Vec<_> = events
        .iter()
        .filter(|ev| matches!(ev.kind, EventKind::Word(_)))
        .collect();
    assert_eq!(
        words.len(),
        2,
        "expected one Word event per spoken word: {events:?}"
    );

    // Word indices are 0,1 and source positions land on "hello"@0, "world"@6.
    assert_eq!(words[0].kind, EventKind::Word(0));
    assert_eq!(words[1].kind, EventKind::Word(1));
    assert_eq!(words[0].text_position, 0);
    assert_eq!(words[1].text_position, 6);

    // Audio times: word 0 at/near the start, word 1 strictly later but before
    // the audio ends.
    assert!(words[0].audio_position_ms <= words[1].audio_position_ms);
    assert!(
        words[1].audio_position_ms > 0,
        "second word must start after the first"
    );
    let total_ms = pcm.len() as u32 * 1000 / rate;
    assert!(
        words[1].audio_position_ms < total_ms,
        "word start must be within the audio"
    );

    // Bracketed by Sentence … MsgTerminated.
    assert_eq!(events.first().map(|e| &e.kind), Some(&EventKind::Sentence));
    assert!(events.iter().any(|e| e.kind == EventKind::MsgTerminated));
    assert!(events.iter().any(|e| e.kind == EventKind::End));
}

#[test]
fn single_word_gets_one_word_event() {
    let Some(e) = engine("en") else { return };
    let (_pcm, _rate, events) = e.synth_with_events("hello").expect("synth");
    let words = events
        .iter()
        .filter(|ev| matches!(ev.kind, EventKind::Word(_)))
        .count();
    assert_eq!(words, 1, "single word → one Word event: {events:?}");
    assert_eq!(
        events
            .iter()
            .find(|e| matches!(e.kind, EventKind::Word(_)))
            .unwrap()
            .text_position,
        0
    );
}

#[test]
fn multi_clause_emits_multiple_sentence_events() {
    let Some(e) = engine("en") else { return };
    let (_pcm, _rate, events) = e
        .synth_with_events("Hello there. How are you?")
        .expect("synth");

    let sentences: Vec<_> = events
        .iter()
        .filter(|ev| ev.kind == EventKind::Sentence)
        .collect();
    assert!(
        sentences.len() >= 2,
        "two clauses → ≥2 Sentence events: {events:?}"
    );
    assert_eq!(
        sentences[0].audio_position_ms, 0,
        "first sentence at the start"
    );
    assert!(
        sentences[1].audio_position_ms > 0,
        "second sentence starts later"
    );

    // The full stream (minus terminal markers) stays in audio order, with each
    // Sentence marker landing at or before its clause's first Word.
    let times: Vec<u32> = events
        .iter()
        .filter(|e| !matches!(e.kind, EventKind::End | EventKind::MsgTerminated))
        .map(|e| e.audio_position_ms)
        .collect();
    assert!(
        times.windows(2).all(|w| w[0] <= w[1]),
        "events out of audio order: {times:?}"
    );
}

#[test]
fn trailing_period_opens_no_phantom_word_or_sentence() {
    let Some(e) = engine("en") else { return };
    // The final clause boundary must not invent a word (or sentence) starting
    // in the end-of-utterance silence at `text.len()` — C emits no
    // `espeakEVENT_WORD` there, and consumers pairing events with source
    // words would read a phantom last word.
    let (pcm, rate, events) = e.synth_with_events("I have 42 cats.").expect("synth");
    let words: Vec<_> = events
        .iter()
        .filter(|ev| matches!(ev.kind, EventKind::Word(_)))
        .collect();
    assert_eq!(words.len(), 4, "four spoken words: {events:?}");
    assert!(
        words
            .iter()
            .all(|w| w.text_position < "I have 42 cats.".len()),
        "no word at end of text: {words:?}"
    );
    let sentences: Vec<_> = events
        .iter()
        .filter(|ev| ev.kind == EventKind::Sentence)
        .collect();
    assert_eq!(sentences.len(), 1, "one sentence: {events:?}");
    let total_ms = pcm.len() as u32 * 1000 / rate;
    assert!(words.iter().all(|w| w.audio_position_ms < total_ms));
}

#[test]
fn sentence_events_carry_their_clause_text_position() {
    let Some(e) = engine("en") else { return };
    let (_pcm, _rate, events) = e
        .synth_with_events("Hello there. How are you?")
        .expect("synth");
    let positions: Vec<usize> = events
        .iter()
        .filter(|ev| ev.kind == EventKind::Sentence)
        .map(|ev| ev.text_position)
        .collect();
    // Sentence 2 starts at "How" (byte 13), not at 0 again.
    assert_eq!(positions, vec![0, 13], "sentence positions: {events:?}");
}

#[test]
fn word_events_carry_length_sample_and_source_slice() {
    let Some(e) = engine("en") else { return };
    // Non-ASCII: positions/lengths are byte offsets, so the span slices
    // the `&str` the caller passed in (`world` at byte 6, length 5).
    let text = "Hélo world";
    let (pcm, rate, events) = e.synth_with_events(text).expect("synth");
    let words: Vec<_> = events
        .iter()
        .filter(|ev| matches!(ev.kind, EventKind::Word(_)))
        .collect();
    assert_eq!(words.len(), 2, "{events:?}");
    assert_eq!(words[0].word_text(text), Some("Hélo"));
    assert_eq!(words[0].length, "Hélo".len());
    assert_eq!(words[1].word_text(text), Some("world"));
    assert_eq!((words[1].text_position, words[1].length), (6, 5));
    // `sample` addresses the returned PCM; `audio_position_ms` derives from it.
    let total_ms = pcm.len() as u32 * 1000 / rate;
    for w in &words {
        assert!(w.sample <= pcm.len(), "sample out of range: {w:?}");
        assert_eq!(
            w.audio_position_ms,
            w.sample as u32 * 1000 / rate,
            "ms must derive from sample: {w:?}"
        );
        assert!(w.audio_position_ms < total_ms);
    }
    // Non-word events carry no length (C: `length == 0` off WORD rows).
    assert!(
        events
            .iter()
            .filter(|ev| !matches!(ev.kind, EventKind::Word(_)))
            .all(|ev| ev.length == 0),
        "{events:?}"
    );
}

#[test]
fn synth_with_word_events_gives_boundaries() {
    let Some(e) = engine("en") else { return };
    let (pcm, rate, words) = e.synth_with_word_events("hello world").expect("synth");
    assert_eq!(words.len(), 2, "{words:?}");
    assert_eq!(words[0].text, "hello");
    assert_eq!(words[1].text, "world");
    assert_eq!((words[0].index, words[1].index), (0, 1));
    assert_eq!((words[0].byte_offset, words[0].byte_len), (0, 5));
    assert_eq!((words[1].byte_offset, words[1].byte_len), (6, 5));
    assert_eq!(words[0].start_sample, 0);
    assert!(words[1].start_sample > 0);
    // Each word ends where the next begins; the last ends at the audio end.
    assert_eq!(words[0].end_sample, words[1].start_sample);
    assert_eq!(words[1].end_sample, pcm.len());
    assert_eq!(words[0].end_ms, words[1].start_ms);
    assert_eq!(
        words[1].end_ms,
        pcm.len() as u32 * 1000 / rate,
        "last end is the utterance end (trailing pause included)"
    );
    // Agrees with the event stream it is derived from.
    let (_pcm2, _rate2, events) = e.synth_with_events("hello world").expect("synth");
    let event_words: Vec<_> = events
        .iter()
        .filter(|ev| matches!(ev.kind, EventKind::Word(_)))
        .collect();
    assert_eq!(event_words.len(), words.len());
    for (ev, w) in event_words.iter().zip(&words) {
        assert_eq!(ev.sample, w.start_sample, "{ev:?} vs {w:?}");
        assert_eq!(ev.audio_position_ms, w.start_ms, "{ev:?} vs {w:?}");
    }
}

#[test]
fn expansions_keep_their_token_span() {
    let Some(e) = engine("en") else { return };
    // Tracked alignment (was index-pairing against a text scan, which
    // drifted on every one of these):
    // - "3.14" speaks "three point one four" as one code-word group; the
    //   next word must still land on "pies", not on the "14" digits.
    // - "U.S.A." speaks as one token; "is"/"big" must keep their marks.
    // - "hundred"'s codes ride in the following token's tracked range
    //   (repeat-plus-skip), which the alignment detects and falls back.
    for (text, want_offsets) in [
        ("3.14 pies", vec![0, 5]),
        ("the U.S.A. is big", vec![0, 4, 11, 14]),
        (
            "one hundred and twenty three tulips",
            vec![0, 4, 12, 16, 23, 29],
        ),
    ] {
        let (_pcm, _rate, events) = e.synth_with_events(text).expect("synth");
        let words: Vec<&espeak_ng::SynthEvent> = events
            .iter()
            .filter(|ev| matches!(ev.kind, EventKind::Word(_)))
            .collect();
        let offsets: Vec<usize> = words.iter().map(|w| w.text_position).collect();
        assert_eq!(offsets, want_offsets, "{text:?}: {events:?}");
        for w in &words {
            assert!(
                w.word_text(text).is_some(),
                "span must slice the input: {text:?} {w:?}"
            );
        }
    }
    // The decimal's span is the whole token, not a digit fragment.
    let (_pcm, _rate, events) = e.synth_with_events("3.14 pies").expect("synth");
    let first = events
        .iter()
        .find(|ev| matches!(ev.kind, EventKind::Word(_)))
        .expect("word");
    assert_eq!(first.word_text("3.14 pies"), Some("3.14"));
}

#[test]
fn ssml_word_timing_is_measured_through_the_splice() {
    let dir = Path::new("espeak-ng-data");
    if !dir.join("phontab").exists() {
        eprintln!("[SKIP] no local espeak-ng-data");
        return;
    }
    let mut e = EspeakNg::builder()
        .voice("en")
        .data_dir(dir)
        .build()
        .expect("engine");
    e.set_markup(true);

    // A <mark> between two words: measured at the following word's onset
    // (not interpolated over the utterance), and reported against the
    // original SSML source offsets.
    let text = "<speak>hello <mark name=\"x\"/>world</speak>";
    let (pcm, _rate, events) = e.synth_with_events(text).expect("synth");
    assert_eq!(
        pcm,
        e.synth(text).expect("synth").0,
        "event-path audio must equal synth()"
    );
    let words: Vec<&espeak_ng::SynthEvent> = events
        .iter()
        .filter(|ev| matches!(ev.kind, EventKind::Word(_)))
        .collect();
    assert_eq!(words.len(), 2, "{events:?}");
    assert_eq!(words[0].word_text(text), Some("hello"));
    assert_eq!(words[0].text_position, text.find("hello").unwrap());
    assert_eq!(words[1].word_text(text), Some("world"));
    assert_eq!(words[1].text_position, text.find("world").unwrap());
    let mark = events
        .iter()
        .find(|ev| matches!(ev.kind, EventKind::Mark(_)))
        .expect("mark event");
    assert_eq!(mark.kind, EventKind::Mark("x".to_string()));
    assert_eq!(
        mark.sample, words[1].sample,
        "mark measured at world's onset: {events:?}"
    );
    assert_eq!(mark.text_position, text.find("world").unwrap());

    // Boundary-shaped view over SSML: same measured words, original spans.
    let (_pcm, _rate, wevents) = e.synth_with_word_events(text).expect("synth");
    assert_eq!(
        wevents
            .iter()
            .map(|w| (w.text.as_str(), w.byte_offset))
            .collect::<Vec<_>>(),
        vec![
            ("hello", text.find("hello").unwrap()),
            ("world", text.find("world").unwrap()),
        ]
    );

    // A <break> inside SSML: the following word's onset includes the break
    // silence, and its sentence opens there.
    let text2 = "<speak>one<break time=\"500ms\"/>two three</speak>";
    let (_pcm, _rate, events2) = e.synth_with_events(text2).expect("synth");
    let words2: Vec<&espeak_ng::SynthEvent> = events2
        .iter()
        .filter(|ev| matches!(ev.kind, EventKind::Word(_)))
        .collect();
    assert_eq!(words2.len(), 3, "{events2:?}");
    assert_eq!(words2[1].word_text(text2), Some("two"));
    assert!(
        words2[1].audio_position_ms >= 500,
        "break silence precedes 'two': {events2:?}"
    );
    let sentence2 = events2
        .iter()
        .filter(|ev| ev.kind == EventKind::Sentence)
        .last()
        .expect("second sentence");
    assert_eq!(sentence2.text_position, text2.find("two").unwrap());
    assert_eq!(sentence2.sample, words2[1].sample);
}

#[test]
fn word_audio_positions_are_monotonic() {
    let Some(e) = engine("en") else { return };
    let (_pcm, _rate, events) = e.synth_with_events("one two three four").expect("synth");
    let times: Vec<u32> = events
        .iter()
        .filter(|ev| matches!(ev.kind, EventKind::Word(_)))
        .map(|ev| ev.audio_position_ms)
        .collect();
    assert_eq!(times.len(), 4, "four words expected: {events:?}");
    assert!(
        times.windows(2).all(|w| w[0] <= w[1]),
        "word times must not go backwards: {times:?}"
    );
}
