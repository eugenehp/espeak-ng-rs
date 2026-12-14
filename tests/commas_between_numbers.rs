// tests/commas_between_numbers.rs
//
// C's `ReadClause` ends a clause at a comma only when a space (or a bracket,
// or the end of the text) follows it, so a comma glued to the number after it
// is read inside the clause, while a comma and a space between two numbers
// end it as anywhere else.  The expected strings are C espeak-ng's, run on the
// bundled data, one line per clause.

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
fn a_comma_and_a_space_between_numbers_end_the_clause() {
    check(
        "en",
        &[
            ("3, 2, 1, go", "θɹˈiː\ntˈuː\nwˈɒn\nɡˈəʊ"),
            ("1, 2, 3.", "wˈɒn\ntˈuː\nθɹˈiː"),
        ],
    );
}

#[test]
fn a_comma_glued_to_the_number_after_it_does_not_end_the_clause() {
    check(
        "en",
        &[
            ("3,14", "θɹˈiː fˈɔːtiːn"),
            ("10, 20 and 30,40", "tˈɛn\ntwˈɛnti and θˈɜːti fˈɔːti"),
        ],
    );
}
