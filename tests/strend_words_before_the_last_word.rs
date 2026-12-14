// tests/strend_words_before_the_last_word.rs
//
// C stresses a `$strend2` word in `TranslateWord` only when it is the
// clause's last word.  One before the last word is stressed only by
// `MakePhonemeList`'s `SFLAG_PROMOTE_STRESS`, after the last word has its
// own stress, and only when the last word has none.  English "get" and "up"
// are both `$strend2`.  The expected strings are C espeak-ng's, run on the
// bundled data.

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
fn a_strend2_word_before_a_stressed_last_word_stays_unstressed() {
    check(
        "en",
        &[
            ("get up", "ɡɛt ˈʌp"),
            ("Get-Up", "ɡɛtˈʌp"),
            ("we get up", "wiː ɡɛt ˈʌp"),
        ],
    );
}

#[test]
fn a_strend2_word_is_stressed_at_the_end_or_before_an_unstressed_last_word() {
    check(
        "en",
        &[
            ("get", "ɡˈɛt"),
            ("get it", "ɡˈɛt ɪt"),
            ("they get it", "ðeɪ ɡˈɛt ɪt"),
        ],
    );
}
