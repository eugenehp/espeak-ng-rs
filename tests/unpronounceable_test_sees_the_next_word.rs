// tests/unpronounceable_test_sees_the_next_word.rs
//
// C's `Unpronouncable2` runs the start-of-word rules on the word where it
// stands in the clause buffer, so a rule's post-context reads the word after
// it.  "McGill" is split into "mc" and "gill" at the change of case, and
// English `_) mc (_L05` (a word break, then `c`, `g`, or `k`) makes "mc"
// pronounceable rather than spelled.  The expected strings are C espeak-ng's,
// run on the bundled data.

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
fn a_rule_that_reads_the_next_word_makes_a_word_pronounceable() {
    check(
        "en",
        &[
            ("McGill", "mə ɡˈɪl"),
            ("McDonald's", "mək dˈɒnəldz"),
            ("McKenzie Press", "mə kˈɛnzi pɹˈɛs"),
        ],
    );
}

#[test]
fn a_word_no_start_of_word_rule_reads_is_still_spelled() {
    check(
        "en",
        &[
            ("BBC", "bˌiːbˌiːsˈiː"),
            ("FBI", "ˌɛfbˌiːˈaɪ"),
            ("mcg", "ˌɛmsˌiːdʒˈiː"),
        ],
    );
}
