// tests/roman_numbers_listed_as_abbreviations.rs
//
// C reads a word as a Roman number only when the list does not mark it
// `$abbrev`: such a word is spelled, as `TranslateWord3` sets `spell_word`
// before it tries `TranslateRoman`.  English lists `VI` (in capitals only),
// `xl`, and `xxx`.  The expected strings are C espeak-ng's, run on the bundled
// data.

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
fn a_roman_number_listed_as_an_abbreviation_is_spelled() {
    check(
        "en",
        &[
            ("VI", "vˌiːˈaɪ"),
            ("Phase VI", "fˈeɪz vˌiːˈaɪ"),
            ("XL", "ˌɛksˈɛl"),
            ("XL shirt", "ˌɛksˈɛl ʃˈɜːt"),
            ("xxx", "ˌɛksˌɛksˈɛks"),
            ("XXX", "ˌɛksˌɛksˈɛks"),
        ],
    );
}

#[test]
fn other_roman_numbers_are_still_read_as_numbers() {
    check(
        "en",
        &[
            ("vi", "ɹˌəʊmən sˈɪks"),
            ("II", "ɹˌəʊmən tˈuː"),
            ("Henry VIII", "hˈɛnɹi ɹˌəʊmən ˈeɪt"),
        ],
    );
}
