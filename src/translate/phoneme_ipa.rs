//! IPA rendering straight from the clause's phoneme-code list.
//!
//! This is a port of C's `GetTranslatedPhonemeString()` (dictionary.c) together
//! with the `use_ipa` half of `WritePhMnemonic()`.  Both walk the *finished*
//! phoneme list — the same list `-x` prints — so `--ipa` and `-x` can never
//! disagree about which phonemes a clause contains, only about how each one is
//! spelled.
//!
//! The important part is where the spelling comes from.  C does not have a
//! table of IPA names: it **runs each phoneme's bytecode program** with that
//! phoneme's real neighbours and takes whatever `ipa <string>` the executed
//! path reached (`phdata->ipa_string`).  The name is therefore contextual —
//! Italian `*` is `r` between vowels and `ɾ` elsewhere, and Spanish `i;` is
//! plain `i` rather than the `iʲ` its mnemonic would suggest.  Only when the
//! program reaches no `ipa` instruction does C fall back to mapping the
//! mnemonic's characters through `ipa1[]`.

use crate::bytes::Bounded;
use std::path::Path;

use crate::phoneme::{
    PhonemeData, PHON_END_WORD, PHON_LENGTHEN, PHON_STRESS_2, PHON_STRESS_3, PHON_STRESS_D,
    PHON_STRESS_P, PHON_STRESS_P2, PHON_STRESS_PREV, PHON_STRESS_TONIC, PHON_STRESS_U,
    PHON_SYLLABIC,
};
use crate::synthesize::bytecode::{interpret_phoneme, Neighbours};

use super::ipa_table::{encode_utf8, ipa1_char};
use super::{CodeMarker, PhonemeCode};

/// C `WritePhMnemonic(..., use_ipa = 1)` for one phoneme of the list.
///
/// `nb` supplies the neighbours the phoneme's program conditions on; pass
/// [`Neighbours::default`] for a phoneme with no context (C's
/// `InterpretPhoneme2`, which surrounds it with pauses).
pub fn write_ph_mnemonic_ipa(phdata: &PhonemeData, code: u8, nb: &Neighbours) -> String {
    // phonEND_WORD is a list marker, not a sound.
    if code == PHON_END_WORD {
        return String::new();
    }
    let Some(ph) = phdata.get(code) else {
        return String::new();
    };

    if ph.program != 0 {
        let fx = interpret_phoneme(ph.program, &phdata.phonindex, nb, |c| {
            phdata.get(c).cloned()
        });
        if let Some(s) = fx.ipa_string.as_deref() {
            let b = s.as_bytes();
            // A leading space is C's "this phoneme has no IPA name" marker.
            if b.first() == Some(&0x20) {
                return String::new();
            }
            // A leading byte below 0x20 is a flags byte, not text.
            let s = match b.first() {
                Some(&c) if c < 0x20 => &s[1..],
                _ => s,
            };
            if !s.is_empty() {
                return s.to_string();
            }
        }
    }

    mnemonic_to_ipa_c(ph.mnemonic, ph.typ == 2 /* phVOWEL */)
}

/// The mnemonic fallback of `WritePhMnemonic`, character for character.
///
/// Unlike [`super::ipa_table::mnemonic_to_ipa`] this keeps a `-` in a vowel
/// mnemonic, because C does: French's reducible schwa `@-` prints `ə-`.
fn mnemonic_to_ipa_c(mnemonic: u32, is_vowel: bool) -> String {
    let mut out = Vec::new();
    let mut first = true;
    let mut mnem = mnemonic;
    while mnem != 0 {
        let c = (mnem & 0xff) as u8;
        mnem >>= 8;
        if c == 0 || c == b'/' {
            break; // end, or the phoneme-variant indicator
        }
        if first && c == b'_' {
            break; // pause phonemes are not shown
        }
        if c == b'#' && is_vowel {
            break; // `#` is subscript-h, and only for consonants
        }
        if !first && c.is_ascii_digit() {
            continue; // digits after the first character are variant numbers
        }
        encode_utf8(ipa1_char(c), &mut out);
        first = false;
    }
    String::from_utf8(out).unwrap_or_default()
}

/// Render a whole clause's code list as IPA — C's `GetTranslatedPhonemeString`
/// with `espeakPHONEMES_IPA` set.
///
/// The structure deliberately mirrors the CLI's `-x` writer: the same code list,
/// the same word/clause boundaries, the same `(lang)` switch markers.  Only the
/// per-phoneme spelling and the stress characters differ.
///
/// `preserve_punctuation` is the port's phonemizer mode: the punctuation that
/// upstream simply drops is echoed into the output, and a clause's terminator is
/// printed before its line break.
pub fn codes_to_ipa(
    codes: &[PhonemeCode],
    phdata: &PhonemeData,
    data_dir: &Path,
    lang: &str,
    preserve_punctuation: bool,
) -> String {
    codes_to_ipa_tied(codes, phdata, data_dir, lang, preserve_punctuation, None)
}

/// [`codes_to_ipa`] with the `--tie` character: it goes *inside* each phoneme's
/// IPA name, before every character after the first that is a letter, so `tʃ`
/// prints as `t͡ʃ`.  Only the writer knows where one phoneme's name ends, which
/// is why this cannot be done to the finished string.
pub fn codes_to_ipa_tied(
    codes: &[PhonemeCode],
    phdata: &PhonemeData,
    data_dir: &Path,
    lang: &str,
    preserve_punctuation: bool,
    tie: Option<char>,
) -> String {
    codes_to_ipa_opts(
        codes,
        phdata,
        data_dir,
        lang,
        preserve_punctuation,
        tie,
        None,
    )
}

/// [`codes_to_ipa`] with both of upstream's phoneme-name options: `tie` goes
/// *inside* a multi-letter name, `sep` between phonemes.  Only one is ever set —
/// `--sep` and `--tie` share a slot in the CLI, as they do upstream.
///
/// The separator is placed as C places it: before every phoneme but the first
/// of a clause, never directly after a word break (unless it *is* a space, which
/// is why `--sep` doubles the space between words), and not before a name that
/// starts with a modifier letter.  A stress mark belongs to the phoneme that
/// follows it, so the separator goes before the stress: `tʃ.ˈiː.z`.
#[allow(clippy::too_many_arguments)]
pub fn codes_to_ipa_opts(
    codes: &[PhonemeCode],
    phdata: &PhonemeData,
    data_dir: &Path,
    lang: &str,
    preserve_punctuation: bool,
    tie: Option<char>,
    sep: Option<char>,
) -> String {
    codes_to_ipa_lines(
        codes,
        phdata,
        data_dir,
        lang,
        preserve_punctuation,
        tie,
        sep,
    )
    .join("\n")
    .trim_end_matches([' ', '\n'])
    .to_string()
}

/// [`codes_to_ipa_opts`] as one line per clause, before the empty clauses at
/// the end are dropped: a line for each clause boundary in `codes` and one for
/// the codes after the last of them, which is empty when nothing follows it.
#[allow(clippy::too_many_arguments)]
pub fn codes_to_ipa_lines(
    codes: &[PhonemeCode],
    phdata: &PhonemeData,
    data_dir: &Path,
    lang: &str,
    preserve_punctuation: bool,
    tie: Option<char>,
    sep: Option<char>,
) -> Vec<String> {
    // Indices of the codes that are actual sounds, for neighbour lookups.
    // (the lengthener is a flag on its phoneme in C, not a neighbour).
    let is_sound = |c: &PhonemeCode| {
        !c.is_boundary
            && (c.code > 8 && c.code != crate::phoneme::PHON_STRESS_TONIC)
            && c.code != PHON_END_WORD
            && c.code != PHON_LENGTHEN
    };
    let real: Vec<usize> = codes
        .iter()
        .enumerate()
        .filter(|(_, c)| is_sound(c))
        .map(|(i, _)| i)
        .collect();
    let starts = super::word_starts(codes, &real);
    // Position within `real` for each code index, so the loop below can find a
    // phoneme's neighbours without rescanning.
    let mut rank = vec![usize::MAX; codes.len()];
    for (n, &i) in real.iter().enumerate() {
        rank.put(i, n);
    }

    let mut out = String::new();
    // The table the codes that follow belong to; `None` = the clause's own.
    let mut switched: Option<PhonemeData> = None;
    // What the phoneme programs see, as when the list was built: an `ipa`
    // chosen by `nextVowel(isStressed)` needs the real stress levels.
    let context = super::ProgramContext::new(codes, phdata);
    let mut straight_quote_open = false;
    // `--sep` bookkeeping: whether a phoneme has been written in this clause,
    // whether a word break has just happened (no separator straight after one,
    // unless the separator is itself a space), and the stress mark waiting for
    // the phoneme it belongs to.
    let mut wrote_phoneme = false;
    let mut after_word_break = true;
    let mut pending_stress = String::new();
    // The last sound written, for the markers that modify it.

    for (i, pc) in codes.iter().enumerate() {
        if let Some(CodeMarker::Punctuation(c)) = &pc.marker {
            if preserve_punctuation {
                // An opening bracket or quote binds to the word that follows.
                let opening = match c {
                    '(' | '[' | '{' | '\u{201c}' | '\u{2018}' => true,
                    '"' => !straight_quote_open,
                    _ => false,
                };
                if *c == '"' {
                    straight_quote_open = !straight_quote_open;
                }
                if opening && !out.is_empty() && !out.ends_with([' ', '\n']) {
                    out.push(' ');
                }
                out.push(*c);
                if opening {
                    // Swallow the separator the tokenizer emits after it.
                    continue;
                }
            }
            continue;
        }
        if let Some(CodeMarker::LangSwitch(target)) = &pc.marker {
            // A *closing* marker binds to the word it follows, so the word-space
            // moves after it — as in `-x`.
            // Put back exactly as many spaces as were taken, so a space
            // separator keeps the doubling the word break already wrote.
            let mut popped_spaces = 0usize;
            while target == lang && out.ends_with(' ') {
                out.pop();
                popped_spaces += 1;
            }
            let trailing_space = popped_spaces > 0;
            // C writes the marker through `WritePhMnemonic` like a phoneme name,
            // so `--sep` separates it and `--tie` goes inside it: `(en).ð.ə.(de)`
            // and `(-e-n)`.
            let marker = format!("({})", super::switch_marker_name(data_dir, target));
            if let Some(sep) = sep {
                // A closing marker took the word space back, so the phoneme
                // before it is still the one to separate from.
                if wrote_phoneme && (!after_word_break || trailing_space) {
                    out.push(sep);
                }
            }
            out.push_str(&match tie {
                Some(t) => tie_phoneme_name(&marker, t),
                None => marker,
            });
            wrote_phoneme = true;
            if trailing_space {
                // Still at a word break: the next word starts a run of its own.
                for _ in 0..popped_spaces {
                    out.push(' ');
                }
            } else {
                after_word_break = false;
            }
            switched = if target == lang {
                None
            } else {
                PhonemeData::load(data_dir).ok().and_then(|mut d| {
                    super::select_phoneme_table(&mut d, data_dir, target)
                        .ok()
                        .map(|_| d)
                })
            };
            continue;
        }
        let clause_phdata = phdata;
        let phdata: &PhonemeData = switched.as_ref().unwrap_or(phdata);

        if pc.is_boundary || pc.code == PHON_END_WORD {
            out.push_str(&std::mem::take(&mut pending_stress));
            after_word_break = true;
            if pc.is_boundary && pc.code == 0 && pc.clause_char.is_some() {
                if preserve_punctuation {
                    if let Some(c) = pc.clause_char.filter(|c| ".,!?;:".contains(*c)) {
                        while out.ends_with(' ') {
                            out.pop();
                        }
                        out.push(c);
                    }
                }
                out.push('\n');
                wrote_phoneme = false; // a new clause starts the run again
            } else {
                out.push(' ');
                // A *space* separator is emitted at a word start too, which is
                // why `--sep` doubles the space between words — but only once,
                // even where two boundaries meet (a switched word brings its
                // own).
                if sep == Some(' ') && !out.ends_with("  ") {
                    out.push(' ');
                }
            }
            continue;
        }

        match pc.code {
            PHON_STRESS_P | PHON_STRESS_P2 | PHON_STRESS_TONIC => pending_stress.push('\u{2c8}'),
            PHON_STRESS_2 | PHON_STRESS_3 => pending_stress.push('\u{2cc}'),
            PHON_STRESS_U | PHON_STRESS_PREV | PHON_STRESS_D => {}
            0 => {}
            code => {
                // A stress *marker* phoneme (type 1 with no program) encodes its
                // level in `std_length`, exactly as the `-x` writer reads it.
                if let Some(ph) = phdata.get(code) {
                    if ph.typ == 1 && ph.program == 0 {
                        match ph.std_length {
                            4 => pending_stress.push('\u{2c8}'),
                            2 | 3 => pending_stress.push('\u{2cc}'),
                            _ => {}
                        }
                        continue;
                    }
                }
                // A pause has no IPA, but it stands where `-x` writes its name,
                // so the spaces either side of it aren't one.
                if phdata.get(code).is_some_and(|ph| ph.typ == 0) {
                    out.push(PAUSE_MARK);
                }
                let nb = if switched.is_none() && rank.at(i) != usize::MAX {
                    context.neighbours(codes, phdata, rank.at(i), false, 0)
                } else {
                    neighbours_at(codes, &real, &starts, rank.at(i), phdata)
                };
                // A tone, the lengthener and the syllabic marker are written
                // through their own phoneme, without the sound's context
                // (`InterpretPhoneme2WithData`): Danish `A:` is "ɑː", and a
                // Mandarin tone the IPA its table gives it.
                let clause_tone = matches!(pc.marker, Some(CodeMarker::ClauseTone));
                let own = if clause_tone { clause_phdata } else { phdata };
                let tone = own.get(code).filter(|ph| ph.typ == 1 && ph.program != 0);
                let name = if tone.is_some() || code == PHON_SYLLABIC || code == PHON_LENGTHEN {
                    write_ph_mnemonic_ipa(own, code, &nb)
                } else {
                    write_ph_mnemonic_ipa(phdata, code, &nb)
                };
                if let Some(sep) = sep {
                    // Not before the clause's first phoneme, not straight after
                    // a word break, and not before a modifier letter.
                    let starts_modifier = name
                        .chars()
                        .next()
                        .is_some_and(|c| matches!(c as u32, 0x2b0..=0x36f));
                    if wrote_phoneme && !after_word_break && !starts_modifier {
                        out.push(sep);
                    }
                }
                out.push_str(&std::mem::take(&mut pending_stress));
                match tie {
                    Some(t) => out.push_str(&tie_phoneme_name(&name, t)),
                    None => out.push_str(&name),
                }
                if !name.is_empty() {
                    wrote_phoneme = true;
                    after_word_break = false;
                }
            }
        }
    }

    out.push_str(&pending_stress);
    // As in `-x`: a suppressed clause boundary leaves doubled separators behind,
    // and word boundaries either side of a clause break leave stray edge spaces.
    // With a space separator the doubling is upstream's own.
    if sep != Some(' ') {
        while out.contains("  ") {
            out = out.replace("  ", " ");
        }
    }
    let _ = straight_quote_open;
    out.split('\n')
        .map(|line| line.trim_matches(' ').replace(PAUSE_MARK, ""))
        .collect()
}

/// Where a pause stands in the IPA, until the spaces are tidied.
const PAUSE_MARK: char = '\u{1}';

/// The neighbour context for the phoneme that is `real[n]`, built the same way
/// the code-list phoneme-program pass builds it.
fn neighbours_at(
    codes: &[PhonemeCode],
    real: &[usize],
    starts: &[bool],
    n: usize,
    phdata: &PhonemeData,
) -> Neighbours {
    if n == usize::MAX {
        return Neighbours::default();
    }
    let i = real.at(n);
    let at = |k: Option<&usize>| k.and_then(|&k| codes.get(k)).map_or(0, |c| c.code);
    let next_wordstart = real.get(n + 1).is_some_and(|&k| {
        codes
            .get(i + 1..k)
            .unwrap_or_default()
            .iter()
            .any(|c| c.is_boundary || c.code == PHON_END_WORD)
    });
    // Stress level of the syllable this phoneme belongs to, for programs that
    // condition on it.
    let stress = codes
        .get(..i)
        .unwrap_or_default()
        .iter()
        .rev()
        .take_while(|c| !c.is_boundary)
        .find_map(|c| match c.code {
            PHON_STRESS_P | PHON_STRESS_P2 | PHON_STRESS_TONIC => Some(4u8),
            PHON_STRESS_2 | PHON_STRESS_3 => Some(3),
            c2 if matches!(phdata.get(c2), Some(p) if p.typ == 2) => Some(0),
            _ => None,
        })
        .unwrap_or(1);
    Neighbours {
        prev: at(n.checked_sub(1).and_then(|k| real.get(k))),
        this: codes.get(i).map_or(0, |c| c.code),
        next: at(real.get(n + 1)),
        next2: at(real.get(n + 2)),
        stress,
        this_wordstart: starts.at(n),
        prev_wordstart: n.checked_sub(1).is_some_and(|k| starts.at(k)),
        next_wordstart,
        next2_wordstart: starts.get(n + 2).copied().unwrap_or(false),
        prev2: at(n.checked_sub(2).and_then(|k| real.get(k))),
        next3: at(real.get(n + 3)),
        next3_wordstart: starts.get(n + 3).copied().unwrap_or(false),
        ..Default::default()
    }
}

/// Insert `tie` before every character after the first that is a letter — C's
/// `--tie` handling in `GetTranslatedPhonemeString`.  Modifier letters and
/// combining marks (U+02B0-U+036F) never take one.
fn tie_phoneme_name(name: &str, tie: char) -> String {
    let mut out = String::with_capacity(name.len() + 2);
    for (i, c) in name.chars().enumerate() {
        if i > 0 && c.is_alphabetic() && !matches!(c as u32, 0x2b0..=0x36f) {
            out.push(tie);
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> Option<PhonemeData> {
        let dir = std::path::Path::new("espeak-ng-data");
        dir.join("phontab")
            .exists()
            .then(|| PhonemeData::load(dir).ok())?
    }

    /// The mnemonic fallback keeps a vowel's `-` (French `@-` → `ə-`) and drops
    /// a `/` variant, a leading `_`, a consonant-only `#`, and later digits.
    #[test]
    fn mnemonic_fallback_matches_c() {
        let p =
            |s: &str, v: bool| mnemonic_to_ipa_c(crate::phoneme::PhonemeTab::pack_mnemonic(s), v);
        assert_eq!(p("@-", true), "ə-");
        assert_eq!(p("a/2", true), "a");
        assert_eq!(p("_:", false), "");
        assert_eq!(p("a#", true), "a");
        assert_eq!(p("t#", false), "tʰ");
        assert_eq!(p("i2", true), "i");
        assert_eq!(p("3:", true), "ɜː");
    }

    /// Spanish `i;` carries an explicit `ipa i` in its program, so it must not
    /// come out as the mnemonic's `iʲ`.
    #[test]
    fn program_ipa_beats_the_mnemonic() {
        let Some(mut phdata) = data() else { return };
        if phdata.select_table_by_name("es").is_err() {
            return;
        }
        let code = (0..255u8).find(|&c| phdata.get(c).is_some_and(|p| p.mnemonic_str() == "i;"));
        let Some(code) = code else { return };
        assert_eq!(
            write_ph_mnemonic_ipa(&phdata, code, &Neighbours::default()),
            "i"
        );
    }
}
