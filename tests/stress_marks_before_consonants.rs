// tests/stress_marks_before_consonants.rs
//
// A stress mark the rules or the dictionary write before a syllable's
// consonants belongs to the next vowel of the word: C's `TranslateWord2` gives
// a stress code's level to the next vowel it reaches.  English `_) re (` is
// `,ri:`, so a prefixed word keeps the prefix's secondary stress.  The
// expected strings are C espeak-ng's, run on the bundled data.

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
fn a_prefix_keeps_the_stress_its_rule_gives_it() {
    check(
        "en",
        &[
            ("rediscover", "ɹˌiːdɪskˈʌvə"),
            ("reconvene", "ɹˌiːkənvˈiːn"),
            ("disadvantaging", "dˌɪsɐdvˈantɪdʒɪŋ"),
            ("redistributor", "ɹˌiːdɪstɹˈɪbjuːtə"),
            ("reconsideration", "ɹˌiːkənsˌɪdəɹˈeɪʃən"),
        ],
    );
}
