// tests/phoneme_clauses.rs
//
// `Translator::text_to_ipa_clauses` against calling C's
// `espeak_TextToPhonemesWithTerminator` until the text runs out: the same
// clauses, the same phonemes, and the same terminator, less the
// `CLAUSE_DOT_AFTER_LAST_WORD` flag C adds after a full stop.  The expected
// values are C espeak-ng's, run on the bundled data.

use espeak_ng::translate::{clause_type_of, ClauseFlags, PhonemeClause, Translator};
use espeak_ng::EspeakNg;

fn clauses(text: &str) -> Option<Vec<(String, ClauseFlags)>> {
    let Ok(t) = Translator::new("en-us", None) else {
        eprintln!("[SKIP] no en-us data");
        return None;
    };
    Some(
        t.text_to_ipa_clauses(text)
            .unwrap()
            .into_iter()
            .map(
                |PhonemeClause {
                     phonemes,
                     terminator,
                 }| (phonemes, terminator),
            )
            .collect(),
    )
}

fn check(text: &str, want: &[(&str, ClauseFlags)]) {
    let Some(got) = clauses(text) else {
        return;
    };
    let want: Vec<(String, ClauseFlags)> = want.iter().map(|(p, t)| (p.to_string(), *t)).collect();
    assert_eq!(got, want, "{text:?}");
}

fn flags(bits: u32) -> ClauseFlags {
    ClauseFlags::from_bits_retain(bits)
}

#[test]
fn a_dash_ends_a_clause_as_a_semicolon_does() {
    check(
        "Stop — go",
        &[
            ("stˈɑːp", ClauseFlags::SEMICOLON),
            ("ɡˈoʊ", ClauseFlags::EOF),
        ],
    );
    check(
        "Stop – go",
        &[
            ("stˈɑːp", ClauseFlags::SEMICOLON),
            ("ɡˈoʊ", ClauseFlags::EOF),
        ],
    );
}

#[test]
fn each_clause_has_the_value_of_its_own_mark() {
    check(
        "a, b: c; d. e? f! g",
        &[
            ("ˈeɪ", ClauseFlags::COMMA),
            ("bˈiː", ClauseFlags::COLON),
            ("sˈiː", ClauseFlags::SEMICOLON),
            ("dˈiː ˈiː", ClauseFlags::QUESTION),
            ("ˈɛf", ClauseFlags::EXCLAMATION),
            ("dʒˈiː", ClauseFlags::EOF),
        ],
    );
    check(
        "Hi! Go?! No",
        &[
            ("hˈaɪ", ClauseFlags::EXCLAMATION),
            ("ɡˈoʊ", ClauseFlags::QUESTION),
            ("nˈoʊ", ClauseFlags::EOF),
        ],
    );
    check(
        "Mr. Smith",
        &[("mˈɪstɚ", ClauseFlags::PERIOD), ("smˈɪθ", ClauseFlags::EOF)],
    );
}

#[test]
fn marks_with_flags_keep_them() {
    let ellipsis = flags(0x0024_901e);
    check("So… go", &[("sˈoʊ", ellipsis), ("ɡˈoʊ", ClauseFlags::EOF)]);
    check(
        "So... go",
        &[("sˈoʊ", ellipsis), ("ɡˈoʊ", ClauseFlags::EOF)],
    );
    check(
        "x ¿Que? y",
        &[
            ("ˈɛks", flags(0x0004_901e)),
            ("kwˈɛ", ClauseFlags::QUESTION),
            ("wˈaɪ", ClauseFlags::EOF),
        ],
    );
    check(
        "Hello。World",
        &[("həlˈoʊ", flags(0x0008_8028)), ("wˈɜːld", ClauseFlags::EOF)],
    );
}

#[test]
fn a_text_without_a_mark_is_one_clause_that_runs_out() {
    check("!?", &[("ˈɛkskləmˌeɪʃən", ClauseFlags::EOF)]);
    check(
        "e.g. a plank",
        &[("fˌɔːɹɛɡzˈæmpəl ɐ plˈæŋk", ClauseFlags::EOF)],
    );
    check("", &[("", ClauseFlags::EOF)]);
}

#[test]
fn a_mark_at_the_end_ends_the_last_clause() {
    check("Hello.", &[("həlˈoʊ", ClauseFlags::PERIOD)]);
    check("Hello. ", &[("həlˈoʊ", ClauseFlags::PERIOD)]);
}

#[test]
fn anything_but_space_after_the_last_mark_is_one_more_clause() {
    check(
        "Hello. )",
        &[("həlˈoʊ", ClauseFlags::PERIOD), ("", ClauseFlags::EOF)],
    );
}

#[test]
fn the_clauses_are_the_lines_of_text_to_ipa() {
    let Ok(t) = Translator::new("en-us", None) else {
        eprintln!("[SKIP] no en-us data");
        return;
    };
    for text in ["Stop — go", "a, b: c; d. e? f! g", "So… go", "Hello. )"] {
        let lines: Vec<String> = t
            .text_to_ipa_clauses(text)
            .unwrap()
            .into_iter()
            .map(|clause| clause.phonemes)
            .collect();
        assert_eq!(
            lines.join("\n").trim_end_matches(['\n', ' ']),
            t.text_to_ipa(text).unwrap(),
            "{text:?}"
        );
    }
}

#[test]
fn the_engine_gives_the_translators_clauses() {
    let Ok(engine) = EspeakNg::new("en-us") else {
        eprintln!("[SKIP] no en-us data");
        return;
    };
    let Ok(t) = Translator::new("en-us", None) else {
        return;
    };
    assert_eq!(
        engine.text_to_phoneme_clauses("Stop — go").unwrap(),
        t.text_to_ipa_clauses("Stop — go").unwrap()
    );
}

#[test]
fn only_the_six_plain_values_have_a_mark() {
    for (value, mark) in [
        (ClauseFlags::PERIOD, '.'),
        (ClauseFlags::QUESTION, '?'),
        (ClauseFlags::EXCLAMATION, '!'),
        (ClauseFlags::COMMA, ','),
        (ClauseFlags::COLON, ':'),
        (ClauseFlags::SEMICOLON, ';'),
    ] {
        assert_eq!(value.punctuation(), Some(mark), "{value:?}");
        assert_eq!(
            value.union(ClauseFlags::DOT_AFTER_LAST_WORD).punctuation(),
            Some(mark),
            "{value:?}"
        );
        assert_eq!(
            value.union(ClauseFlags::OPTIONAL_SPACE_AFTER).punctuation(),
            None,
            "{value:?}"
        );
    }
    for value in [
        ClauseFlags::NONE,
        ClauseFlags::EOF,
        ClauseFlags::PARAGRAPH,
        flags(0x0024_901e),
    ] {
        assert_eq!(value.punctuation(), None, "{value:?}");
    }
}

#[test]
fn sentences_end_at_full_stops_questions_exclamations_paragraphs_and_the_end() {
    for value in [
        ClauseFlags::PERIOD,
        ClauseFlags::QUESTION,
        ClauseFlags::EXCLAMATION,
        ClauseFlags::PARAGRAPH,
        ClauseFlags::EOF,
    ] {
        assert!(value.is_sentence(), "{value:?}");
    }
    for value in [
        ClauseFlags::NONE,
        ClauseFlags::COMMA,
        ClauseFlags::COLON,
        ClauseFlags::SEMICOLON,
    ] {
        assert!(!value.is_sentence(), "{value:?}");
    }
}

#[test]
fn clause_values_are_cs_for_each_class_of_mark() {
    for (c, bits) in [
        (',', 0x0004_1014),
        (':', 0x0004_001e),
        (';', 0x0004_101e),
        ('\u{2013}', 0x0004_101e),
        ('\u{2014}', 0x0004_101e),
        ('.', 0x0008_0028),
        ('?', 0x0008_2028),
        ('!', 0x0008_302d),
        ('\u{2026}', 0x0024_901e),
        ('\u{bf}', 0x0004_901e),
        ('\u{3001}', 0x0004_9014),
        ('\u{ff1a}', 0x0004_801e),
        ('\u{3002}', 0x0008_8028),
        ('\u{ff1f}', 0x0008_a028),
        ('\u{ff01}', 0x0008_b02d),
        ('\u{55e}', 0x0018_2028),
        ('\u{55b}', 0x0018_302d),
        ('\u{965}', 0x0008_0046),
        ('\u{2029}', 0x0008_0046),
    ] {
        assert_eq!(clause_type_of(c), Some(flags(bits)), "{c:?}");
    }
    for c in ['a', ' ', '-', '\u{2048}', '\u{2049}', '\u{e000}'] {
        assert_eq!(clause_type_of(c), None, "{c:?}");
    }
}

#[test]
fn a_break_at_a_character_without_a_clause_value_is_ended_with_none() {
    let Some(got) = clauses("a \u{e000} b") else {
        return;
    };
    let terminators: Vec<ClauseFlags> = got.iter().map(|(_, t)| *t).collect();
    assert_eq!(terminators, [ClauseFlags::NONE, ClauseFlags::EOF]);
}
