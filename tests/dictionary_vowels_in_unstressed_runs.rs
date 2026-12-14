// tests/dictionary_vowels_in_unstressed_runs.rs
//
// English diminishes the next unstressed vowel before its phoneme program runs
// (C's `MakePhonemeList` with `stress_flags & 0x08`), but a vowel the
// dictionary gave keeps its quality: `StressCondition` does not reduce a
// phoneme with `SFLAG_DICTIONARY`.  Each diminished vowel adds a stress code to
// the clause, which must not move the dictionary flags of the codes after it.
// The expected strings are C espeak-ng's, run on the bundled data.

use espeak_ng::Translator;

fn check(lang: &str, cases: &[(&str, &str)]) {
    let Ok(t) = Translator::new(lang, None) else {
        eprintln!("[SKIP] no {lang} data");
        return;
    };
    for (text, want) in cases {
        assert_eq!(&t.text_to_ipa(text).unwrap(), want, "{lang} {text:?}");
    }
}

#[test]
fn a_dictionary_vowel_after_two_unstressed_words_keeps_its_quality() {
    check(
        "en",
        &[
            ("we can see", "wiː kan sˈiː"),
            ("this we can see", "ðɪs wiː kan sˈiː"),
            ("and we can see", "and wiː kan sˈiː"),
            (
                "the dog can run and we can see",
                "ðə dˈɒɡ kan ɹˈʌn and wiː kan sˈiː",
            ),
        ],
    );
    check(
        "en-us",
        &[
            ("we can see", "wiː kæn sˈiː"),
            ("this we can see", "ðɪs wiː kæn sˈiː"),
            ("and we can see", "ænd wiː kæn sˈiː"),
            (
                "the dog can run and we can see",
                "ðə dˈɑːɡ kæn ɹˈʌn ænd wiː kæn sˈiː",
            ),
        ],
    );
}

#[test]
fn a_vowel_from_the_rules_after_two_unstressed_words_is_still_reduced() {
    check(
        "en",
        &[
            ("we am here", "wiː ɐm hˈiə"),
            ("this we am here", "ðɪs wiː ɐm hˈiə"),
            ("and we am here", "and wiː ɐm hˈiə"),
        ],
    );
}
