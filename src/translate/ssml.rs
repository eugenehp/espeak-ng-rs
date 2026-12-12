//! SSML markup preprocessing.
//!
//! Port of the text-transforming subset of eSpeak NG's `ssml.c` /
//! `readclause.c`.  In eSpeak NG, SSML handling is only active when *markup
//! mode* is enabled (the `-m` command-line flag / `espeakSSML`); otherwise the
//! angle-bracket tags are read out as literal text.
//!
//! [`process_markup`] converts an SSML fragment into a list of
//! [`Segment`]s — runs of plain text, each tagged with the language selected by
//! the enclosing `<voice>` element (or `None` for the document language).
//! [`strip_markup`] is the language-agnostic convenience that concatenates the
//! segment texts.  Both handle:
//!
//! - XML / HTML entities: `&amp; &lt; &gt; &quot; &apos; &nbsp;` and numeric
//!   `&#NN;` / `&#xHH;`.
//! - `<say-as interpret-as="characters">…</say-as>` — spell the content out.
//! - `<sub alias="…">…</sub>` — replace the content with the alias.
//! - `<phoneme ph="…">…</phoneme>` — pronounce the `ph` attribute directly
//!   (bridged to the always-on `[[…]]` inline-phoneme syntax); the element
//!   content is discarded.
//! - `<break/>`, `<p>…</p>`, `<s>…</s>` — insert clause boundaries.
//! - `<voice xml:lang="fr">…</voice>` — translate the content in another
//!   language (also `lang=` / `name=`).
//! - `<emphasis>`, `<prosody>`, `<speak>` and unknown tags — the tag itself is
//!   removed but its text content is kept.
//! - Comments (`<!-- … -->`), PIs (`<? … ?>`) and declarations (`<! … >`) are
//!   discarded.
//!
//! # Not yet handled
//! - Forced letter-name spelling for `<say-as characters>` (the "capitals"
//!   mechanism).
//! - `<phoneme alphabet="ipa">` — the `ph` attribute is passed through as
//!   eSpeak phoneme mnemonics (the default `alphabet="espeak"`); IPA input is
//!   not yet transliterated.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::indexing_slicing))]

/// Sentinel character emitted at SSML clause boundaries (`<break/>`, `</p>`,
/// `</s>`).  Chosen from the Unicode Private Use Area so it never collides with
/// real input text.  The tokenizer maps it to a
/// [`Token::ClauseBoundary`](crate::translate::Token::ClauseBoundary).
pub(crate) const SSML_BREAK: char = '\u{E000}';
/// Opens a word read in a `<say-as>` mode (C's `option_sayas`): the next
/// character is the mode (`2` characters, `3` glyphs, `4` tts:char, `K`
/// tts:key, `D` a digit mode), the word runs to [`SAYAS_END`].
pub(crate) const SAYAS_START: char = '\u{E002}';
/// Closes a [`SAYAS_START`] word.
pub(crate) const SAYAS_END: char = '\u{E003}';

/// The embedded-command letter that carries an SSML pause length, in
/// milliseconds (`\x01<ms>Z`).
///
/// In C a `<break>` becomes part of the *clause terminator*, which has no
/// equivalent in the port's text stream, so the duration travels as an embedded
/// command instead — the one channel that already survives tokenizing,
/// translation and phoneme-code assembly in order.  It is not one of upstream's
/// own command letters (`PSARHTIVYMUBF`), so text written for C can never
/// collide with it; C itself drops an unknown letter.
pub(crate) const BREAK_LETTER: char = 'Z';

/// Parse an SSML `time` attribute (`"500ms"`, `"2s"`, `"1.5s"`, a bare number of
/// milliseconds) into milliseconds.  Mirrors C's `attrnumber(attr, 0, 1)`.
fn parse_break_time(value: &str) -> Option<u32> {
    let v = value.trim();
    let digits_end = v
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(v.len());
    let number: f64 = v[..digits_end].parse().ok()?;
    let unit = v[digits_end..].trim().to_ascii_lowercase();
    let ms = match unit.as_str() {
        "s" => number * 1000.0,
        _ => number, // "ms" and a bare number are both milliseconds
    };
    if ms < 0.0 {
        return None;
    }
    Some(ms.round() as u32)
}

/// How a segment's content should be interpreted.  Text-level `<say-as>` modes
/// (spelling) are applied inline in the walker; this carries the modes that
/// need the *translate* layer (which knows the language), threaded to
/// `text_to_ipa_with_options`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SayAs {
    /// Ordinary reading.
    #[default]
    Normal,
    /// `<say-as interpret-as="ordinal">` — read numbers as ordinals
    /// ("3" → "third").
    Ordinal,
    /// `<say-as interpret-as="date">` — `YYYY-MM-DD` → "Month Dayth Year".
    Date,
    /// `<say-as interpret-as="time">` — `HH:MM` → hour + minute.
    Time,
}

/// Rate / pitch / volume multipliers from a `<prosody>` element (`1.0` = no
/// change).  `None` fields keep the current value.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Prosody {
    pub rate: Option<f32>,
    pub pitch: Option<f32>,
    pub volume: Option<f32>,
}

impl Prosody {
    fn is_empty(&self) -> bool {
        self.rate.is_none() && self.pitch.is_none() && self.volume.is_none()
    }
}

/// Parse a `<prosody>` `rate`/`pitch`/`volume` attribute value into a
/// multiplier: `"50%"` → 0.5, keywords (`slow`/`fast`/`high`/`loud`/…) → fixed
/// factors, `"+20%"`/`"-10%"` → relative.  Returns `None` for unparseable
/// values (e.g. absolute `"200Hz"`, which we don't map).
fn parse_prosody_value(v: &str) -> Option<f32> {
    let v = v.trim();
    match v.to_ascii_lowercase().as_str() {
        "x-slow" | "x-low" | "x-soft" => return Some(0.5),
        "slow" | "low" | "soft" => return Some(0.75),
        "medium" | "default" | "" => return Some(1.0),
        "fast" | "high" | "loud" => return Some(1.4),
        "x-fast" | "x-high" | "x-loud" => return Some(1.8),
        _ => {}
    }
    if let Some(pct) = v.strip_suffix('%') {
        let pct = pct.trim();
        // Relative (`+20%` / `-10%`) or absolute (`80%`).
        if let Some(rest) = pct.strip_prefix(['+', '-']) {
            let mag = rest.trim().parse::<f32>().ok()?;
            let signed = if pct.starts_with('-') { -mag } else { mag };
            return Some(1.0 + signed / 100.0);
        }
        return pct.parse::<f32>().ok().map(|p| p / 100.0);
    }
    None
}

/// If the *entire* speakable content of `input` is wrapped in a single
/// `<prosody>` element (optionally inside `<speak>`), return its rate/pitch/
/// volume multipliers.  Returns `None` for scoped, partial, or multiple
/// `<prosody>` spans, so a caller applies nothing and never changes text that
/// wasn't fully wrapped.  Used to apply document-level prosody to the audio
/// path (the phoneme output is unaffected by prosody).
pub fn document_prosody(input: &str) -> Option<Prosody> {
    let lower = input.to_ascii_lowercase();
    // Exactly one <prosody> element (no nesting / multiple spans).
    if lower.matches("<prosody").count() != 1 || lower.matches("</prosody").count() != 1 {
        return None;
    }
    let open_start = lower.find("<prosody")?;
    let open_end = input[open_start..].find('>')? + open_start; // inclusive of '>'
    let close_start = lower.find("</prosody")?;
    if close_start < open_end {
        return None;
    }
    // Everything outside the <prosody>…</prosody> must be non-speakable
    // (only <speak>/whitespace/comments) — else the span is partial.
    let before = &input[..open_start];
    let after_close = input[close_start..]
        .find('>')
        .map(|p| close_start + p + 1)?;
    let after = &input[after_close..];
    if !strip_markup(before).trim().is_empty() || !strip_markup(after).trim().is_empty() {
        return None;
    }
    let attrs = &input[open_start + "<prosody".len()..open_end];
    let p = Prosody {
        rate: get_attr(attrs, "rate")
            .as_deref()
            .and_then(parse_prosody_value),
        pitch: get_attr(attrs, "pitch")
            .as_deref()
            .and_then(parse_prosody_value),
        volume: get_attr(attrs, "volume")
            .as_deref()
            .and_then(parse_prosody_value),
    };
    (!p.is_empty()).then_some(p)
}

/// A run of plain text produced from SSML, tagged with the language selected by
/// the enclosing `<voice>` element (`None` = the document's own language) and
/// how the run should be interpreted ([`SayAs`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    pub text: String,
    pub lang: Option<String>,
    pub interpret: SayAs,
}

/// An SSML `<mark name="…"/>` reference point: its `name` and the character
/// offset into the stripped output text where it occurs.  eSpeak NG fires an
/// `espeak_EVENT_MARK` when synthesis reaches this point.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark {
    pub name: String,
    /// Character offset into `strip_markup(input)` where the mark sits.
    pub position: usize,
}

/// Convert an SSML fragment to plain text for the tokenizer.
///
/// Equivalent to concatenating the text of every [`process_markup`] segment;
/// language information from `<voice>` is discarded.
pub fn strip_markup(input: &str) -> String {
    process_markup(input).into_iter().map(|s| s.text).collect()
}

/// Convert an SSML fragment into language-tagged [`Segment`]s.
pub fn process_markup(input: &str) -> Vec<Segment> {
    process_markup_with_marks(input).0
}

/// Like [`process_markup`], but also returns the `<mark>` reference points found
/// in the fragment (each with its offset into the stripped text).
pub fn process_markup_with_marks(input: &str) -> (Vec<Segment>, Vec<Mark>) {
    process_markup_opts(input, 100)
}

/// [`process_markup_with_marks`] with the `--ssml-break` percentage
/// (`espeakSSML_BREAK_MUL`) that scales every `<break time=…>`.
pub fn process_markup_opts(input: &str, break_mul: u32) -> (Vec<Segment>, Vec<Mark>) {
    let (segments, marks, _map) = process_markup_with_map(input, break_mul);
    (segments, marks)
}

/// Like [`process_markup_opts`], plus a per-char source map: entry *k* of the
/// returned `Vec<usize>` is the byte offset in `input` of char *k* of the
/// concatenated segment texts, so timing/span work on the stripped text can
/// be reported against the original SSML. Chars inserted by the walker
/// (entity decodings map to the `&…;`, `<sub alias>`/`<phoneme ph>` text to
/// the tag, spelling markers to the char they surround) map to the source
/// position that produced them.
pub fn process_markup_with_map(
    input: &str,
    break_mul: u32,
) -> (Vec<Segment>, Vec<Mark>, Vec<usize>) {
    let chars: Vec<char> = input.chars().collect();
    let offs: Vec<usize> = input.char_indices().map(|(i, _)| i).collect();
    let n = chars.len();
    let mut w = Walker {
        break_mul,
        ..Walker::default()
    };
    let mut i = 0;

    while i < n {
        let Some(&c) = chars.get(i) else { break };
        w.src = offs.get(i).copied().unwrap_or(input.len());

        // ---- markup tag ------------------------------------------------
        if c == '<' {
            if starts_with(&chars, i, "<!--") {
                i = find_seq(&chars, i + 4, "-->").map(|p| p + 3).unwrap_or(n);
                continue;
            }
            if matches!(chars.get(i + 1), Some('!') | Some('?')) {
                i = find_char(&chars, i + 1, '>').map(|p| p + 1).unwrap_or(n);
                continue;
            }
            let close = find_char(&chars, i + 1, '>').unwrap_or(n);
            let inner: String = chars.iter().take(close).skip(i + 1).collect();
            i = (close + 1).min(n);
            w.apply_tag(&inner);
            continue;
        }

        // ---- entity ----------------------------------------------------
        if c == '&' {
            if let Some((decoded, len)) = decode_entity(chars.get(i..).unwrap_or_default()) {
                for dc in decoded.chars() {
                    w.emit_char(dc);
                }
                i += len;
                continue;
            }
        }

        // ---- literal character ----------------------------------------
        w.emit_char(c);
        i += 1;
    }

    let marks = std::mem::take(&mut w.marks);
    let (segments, map) = w.finish_mapped();
    (segments, marks, map)
}

/// The fragment as C's `ReadClause` splits it into clauses: each a list of
/// segments, and whether it has a tonic.
///
/// A `<voice>` that changes the voice, `<break>`, `<p>`, `<s>`, `<br>` and
/// `</speak>` each end a clause, which C prints as a line of its own even when
/// it is empty, and the text after the last of them (or nothing) is one more.
/// A clause ended by a `<voice>` or a `<break>` has no tonic syllable (one a
/// `</voice>` ends has).
///
/// `resolve` names the language a `<voice>` selector picks, for telling
/// whether it changes the voice from `base`'s.
pub fn process_markup_clauses(
    input: &str,
    break_mul: u32,
    base: &str,
    resolve: &dyn Fn(&str) -> String,
) -> Vec<(Vec<Segment>, bool)> {
    let chars: Vec<char> = input.chars().collect();
    let n = chars.len();
    let mut w = Walker {
        break_mul,
        ..Walker::default()
    };
    w.voice_lang = Some((base.to_string(), resolve));
    let offs: Vec<usize> = input.char_indices().map(|(i, _)| i).collect();
    let mut i = 0;
    while i < n {
        let Some(&c) = chars.get(i) else { break };
        w.src = offs.get(i).copied().unwrap_or(input.len());
        if c == '<' {
            if starts_with(&chars, i, "<!--") {
                i = find_seq(&chars, i + 4, "-->").map(|p| p + 3).unwrap_or(n);
                continue;
            }
            if matches!(chars.get(i + 1), Some('!') | Some('?')) {
                i = find_char(&chars, i + 1, '>').map(|p| p + 1).unwrap_or(n);
                continue;
            }
            let close = find_char(&chars, i + 1, '>').unwrap_or(n);
            let inner: String = chars.iter().take(close).skip(i + 1).collect();
            i = (close + 1).min(n);
            w.apply_tag(&inner);
            continue;
        }
        if c == '&' {
            if let Some((decoded, len)) = decode_entity(chars.get(i..).unwrap_or_default()) {
                for dc in decoded.chars() {
                    w.emit_char(dc);
                }
                i += len;
                continue;
            }
        }
        w.emit_char(c);
        i += 1;
    }
    let ends = std::mem::take(&mut w.clause_ends);
    let mut segments = w.finish().into_iter();
    let mut out = Vec::with_capacity(ends.len() + 1);
    let mut taken = 0usize;
    for (end, tonic) in ends {
        out.push((segments.by_ref().take(end - taken).collect(), tonic));
        taken = end;
    }
    out.push((segments.collect(), true));
    out
}

/// What an open `<say-as>` element is doing, so the close tag can undo it.
#[derive(Clone, Copy)]
enum SayAsKind {
    /// Sets a `<say-as>` mode; holds the one it replaced.
    Mode(Option<char>),
    /// No text/interpret effect (e.g. `cardinal`, unknown).
    Other,
}

/// Mutable state for one pass over an SSML fragment.
struct Walker<'a> {
    segments: Vec<Segment>,
    cur: String,
    /// Byte offset in the source fragment of the char currently being
    /// emitted (set by the scanning loops before each `emit_char`/tag), and
    /// the per-char source map being built alongside `cur`/`segments`: entry
    /// *k* is the source byte offset of output char *k* of the stripped text.
    /// Inserted chars (say-as/spell markers, alias text, embedded commands)
    /// map to the source position that produced them.
    src: usize,
    cur_map: Vec<usize>,
    map: Vec<usize>,
    /// `<mark>` reference points collected during the pass.
    marks: Vec<Mark>,
    /// Effective language for each open `<voice>` element (innermost last).
    voice_stack: Vec<Option<String>>,
    /// Whether each open `<voice>` changed the voice (and so its close does).
    voice_changed: Vec<bool>,
    /// Where each clause ends, in finished segments, and whether it has a
    /// tonic ([`process_markup_clauses`]).
    clause_ends: Vec<(usize, bool)>,
    /// The base language and a voice-selector resolver, when clauses are kept.
    voice_lang: Option<(String, &'a dyn Fn(&str) -> String)>,
    /// What each open `<say-as>` element does (to undo on close).
    sayas_stack: Vec<SayAsKind>,
    /// Current interpretation applied to emitted segments.
    interpret: SayAs,
    /// One bool per open `<sub>` — true when its content is suppressed.
    sub_stack: Vec<bool>,
    /// One bool per open `<phoneme>` — true when its content is suppressed
    /// (i.e. a `ph` attribute was present and emitted as `[[…]]`).
    phoneme_stack: Vec<bool>,
    spell_depth: usize,
    /// The `<say-as>` mode in force (C's `option_sayas`), and whether a word
    /// of it is open.
    sayas_mode: Option<char>,
    sayas_open: bool,
    /// `<speak>` set a language of its own.
    speak_lang: bool,
    /// Where in the buffer a dot stands that a tag followed: C decides only
    /// after the tag whether it ends the sentence (an upper-case letter).
    dot_before_tag: Option<usize>,
    /// The `<emphasis>` level in force, and the ones it replaced.
    emphasis: u32,
    emphasis_stack: Vec<u32>,
    suppress_depth: usize,
    /// One entry per open `<prosody>`: the rate / volume / pitch in force when
    /// it opened, so `</prosody>` can restore them.
    ///
    /// Upstream keeps the same stack (`PARAM_STACK`) and writes the resulting
    /// values into the text as embedded commands, which is how a prosody span
    /// affects only the words inside it.
    prosody_stack: Vec<(i32, i32, i32)>,
    /// Current rate (wpm), volume (0-200) and pitch (0-100).
    prosody: (i32, i32, i32),
    /// `espeakSSML_BREAK_MUL` as a percentage (`--ssml-break`): every
    /// `<break time=…>` is scaled by it.  100 = unchanged.
    break_mul: u32,
}

/// The engine's own rate / volume / pitch, which a `<prosody>` percentage is
/// taken against (upstream's `param_stack[0]`).
const PROSODY_BASE: (i32, i32, i32) = (175, 100, 50);

impl Default for Walker<'_> {
    fn default() -> Self {
        Walker {
            segments: Vec::new(),
            cur: String::new(),
            src: 0,
            cur_map: Vec::new(),
            map: Vec::new(),
            marks: Vec::new(),
            voice_stack: Vec::new(),
            voice_changed: Vec::new(),
            clause_ends: Vec::new(),
            voice_lang: None,
            sayas_stack: Vec::new(),
            interpret: SayAs::default(),
            sub_stack: Vec::new(),
            phoneme_stack: Vec::new(),
            spell_depth: 0,
            sayas_mode: None,
            sayas_open: false,
            speak_lang: false,
            dot_before_tag: None,
            emphasis: 0,
            emphasis_stack: Vec::new(),
            suppress_depth: 0,
            prosody_stack: Vec::new(),
            // Start at the engine's own parameters, so a span that changes
            // nothing emits nothing.
            prosody: PROSODY_BASE,
            break_mul: 100,
        }
    }
}

impl Walker<'_> {
    fn current_lang(&self) -> Option<String> {
        self.voice_stack.last().cloned().flatten()
    }

    /// Close the current text run, attributing it to the active voice language.
    /// Total characters emitted to the stripped output so far (finished
    /// segments plus the pending buffer) — the offset a `<mark>` sits at.
    fn output_len(&self) -> usize {
        self.segments
            .iter()
            .map(|s| s.text.chars().count())
            .sum::<usize>()
            + self.cur.chars().count()
    }

    /// Push one char onto the current run, recording its source offset.
    fn pch(&mut self, c: char) {
        self.cur.push(c);
        self.cur_map.push(self.src);
    }

    /// [`pch`](Walker::pch) for a string (alias/`ph` text, command digits):
    /// every char maps to the current source position.
    fn pstr(&mut self, s: &str) {
        for c in s.chars() {
            self.pch(c);
        }
    }

    fn flush(&mut self) {
        self.dot_before_tag = None;
        self.map.extend(std::mem::take(&mut self.cur_map));
        if !self.cur.is_empty() {
            let text = std::mem::take(&mut self.cur);
            let lang = self.current_lang();
            self.segments.push(Segment {
                text,
                lang,
                interpret: self.interpret,
            });
        }
    }

    /// `\x01<value><letter>`, C's embedded command.
    fn push_embedded(&mut self, value: u32, letter: char) {
        if self.suppress_depth == 0 {
            self.pch(crate::translate::CTRL_EMBEDDED);
            self.pstr(&value.to_string());
            self.pch(letter);
        }
    }

    fn close_sayas_word(&mut self) {
        if self.sayas_open {
            self.pch(SAYAS_END);
            self.sayas_open = false;
        }
    }

    /// A clause ends here.
    fn end_clause(&mut self, tonic: bool) {
        if self.suppress_depth > 0 {
            return;
        }
        self.flush();
        self.clause_ends.push((self.segments.len(), tonic));
    }

    fn finish(self) -> Vec<Segment> {
        self.finish_mapped().0
    }

    /// Like [`finish`](Walker::finish), plus the per-char source map of the
    /// concatenated segment texts.
    fn finish_mapped(mut self) -> (Vec<Segment>, Vec<usize>) {
        self.flush();
        (self.segments, self.map)
    }

    fn emit_char(&mut self, c: char) {
        if self.suppress_depth > 0 {
            return;
        }
        if !c.is_whitespace() {
            if let Some(at) = self.dot_before_tag.take() {
                if !c.is_uppercase() && self.cur.get(at..at + 1) == Some(".") {
                    self.cur.replace_range(at..at + 1, " ");
                }
            }
        }
        if let Some(mode) = self.sayas_mode {
            // (Punctuation doesn't end a clause during a say-as: the word
            // runs to the next space.  In a digit mode only the digits are
            // read differently.)
            let digit_mode = !matches!(mode, '2' | '3' | '4' | 'K');
            if c.is_whitespace() || digit_mode && !c.is_ascii_digit() {
                self.close_sayas_word();
                self.pch(c);
            } else {
                if !self.sayas_open {
                    self.pch(SAYAS_START);
                    self.pch(mode);
                    self.sayas_open = true;
                }
                self.pch(c);
            }
            return;
        }
        if self.spell_depth > 0 && !c.is_whitespace() {
            self.pch(' ');
            self.pch(c);
            self.pch(' ');
        } else {
            self.pch(c);
        }
    }

    /// Emit `\x01<value><letter>` for each parameter a `<prosody>` element
    /// changed — the same embedded commands upstream writes, so the change
    /// applies from here to the closing tag rather than to the whole utterance.
    fn emit_prosody(&mut self, next: (i32, i32, i32)) {
        if self.suppress_depth > 0 {
            self.prosody = next;
            return;
        }
        for (cur, new, letter) in [
            (self.prosody.0, next.0, 'S'),
            (self.prosody.1, next.1, 'A'),
            (self.prosody.2, next.2, 'P'),
        ] {
            if cur != new {
                self.pch(crate::translate::CTRL_EMBEDDED);
                self.pstr(&new.max(0).to_string());
                self.pch(letter);
            }
        }
        self.prosody = next;
    }

    /// A clause boundary whose silence lasts `ms` — the pause value C packs
    /// into the clause terminator (`CLAUSE_PAUSE`, in units of 10 ms).  The
    /// duration rides along as an embedded command so it survives the
    /// tokenizer; [`BREAK_LETTER`] documents the encoding.
    fn emit_break_ms(&mut self, ms: u32) {
        self.push_break_cmd(ms, false);
        if self.suppress_depth == 0 {
            self.pch(SSML_BREAK);
        }
        self.end_clause(true);
    }

    /// `\x01[+]<ms>Z`: the pause length, and whether it is wall-clock exact.
    /// A `+` means it is — C compensates a `<break time=…>` for the speaking
    /// rate so the requested duration is what the listener gets, while its
    /// `strength` pauses are clause units that get faster with the voice.
    fn push_break_cmd(&mut self, ms: u32, exact: bool) {
        if self.suppress_depth != 0 {
            return;
        }
        self.pch(crate::translate::CTRL_EMBEDDED);
        if exact {
            self.pch('+');
        }
        self.pstr(&ms.to_string());
        self.pch(BREAK_LETTER);
    }

    /// Silence without a clause boundary: C turns a `<break strength>` weaker
    /// than `medium` into a *prepause* on the next word, which leaves the
    /// clause (and so the intonation) alone.
    /// A zero-length one is still emitted: C writes `\x01 0B` for
    /// `strength="none"`, and the command is what keeps the words on either
    /// side of the tag apart.
    fn emit_prepause_ms(&mut self, ms: u32) {
        self.push_break_cmd(ms, false);
    }

    /// `<break>`: `strength` picks one of C's six pause lengths and `time`
    /// overrides it with an explicit duration (scaled by `--ssml-break`).
    fn emit_break(&mut self, attrs: &str) {
        // C `ssml.c`: `break_value[6] = { 0, 7, 14, 21, 40, 80 }` (×10 ms),
        // with `value = 21` when no `strength` is given.
        const BREAK_VALUE: [u32; 6] = [0, 70, 140, 210, 400, 800];
        let mut ms = 210;
        let mut weak = false;
        let mut exact = false;
        if let Some(a) = get_attr(attrs, "strength") {
            let level = match a.trim().to_ascii_lowercase().as_str() {
                "none" => 0,
                "x-weak" => 1,
                "weak" => 2,
                "medium" => 3,
                "strong" => 4,
                "x-strong" => 5,
                _ => 2, // C's `if (value < 0) value = 2`
            };
            ms = BREAK_VALUE.get(level).copied().unwrap_or_default();
            weak = level < 3;
            if weak {
                // (C writes `\x01<level>B`, a pre-pause on the next word but
                // one, whatever `time` then says.)
                self.push_embedded(u32::try_from(level).unwrap_or(2), 'B');
            }
        }
        if let Some(t) = get_attr(attrs, "time")
            .as_deref()
            .and_then(parse_break_time)
        {
            // `time` wins, and restores the clause boundary a weak `strength`
            // had taken away.
            ms = (t as u64 * self.break_mul as u64 / 100).min(u32::MAX as u64) as u32;
            weak = false;
            exact = true;
        }
        if weak {
            self.emit_prepause_ms(ms);
        } else {
            self.push_break_cmd(ms, exact);
            if self.suppress_depth == 0 {
                self.pch(SSML_BREAK);
            }
            self.end_clause(false);
        }
    }

    fn apply_tag(&mut self, inner: &str) {
        if self.dot_before_tag.is_none() {
            let kept = self.cur.trim_end().len();
            if self
                .cur
                .get(..kept)
                .is_some_and(|t| t.ends_with('.') && !t.ends_with(".."))
            {
                self.dot_before_tag = Some(kept - 1);
            }
        }
        let mut t = inner.trim();
        if t.is_empty() {
            return;
        }
        let is_close = t.starts_with('/');
        if is_close {
            t = t[1..].trim_start();
        }
        let self_close = t.ends_with('/');
        if self_close {
            t = t[..t.len() - 1].trim_end();
        }
        let name_end = t.find(char::is_whitespace).unwrap_or(t.len());
        let name = t[..name_end].to_ascii_lowercase();
        let attrs = &t[name_end..];

        match name.as_str() {
            "prosody" => {
                // Percentages and the named steps (`x-slow`, `loud`, …) are
                // taken against the engine's own parameters, as upstream's
                // `SetProsodyParameter` does with `param_stack[0]`.
                if is_close {
                    if let Some(prev) = self.prosody_stack.pop() {
                        self.emit_prosody(prev);
                    }
                } else if !self_close {
                    self.prosody_stack.push(self.prosody);
                    let scale = |attr: &str, base: i32, cur: i32| -> i32 {
                        match get_attr(attrs, attr)
                            .as_deref()
                            .and_then(parse_prosody_value)
                        {
                            Some(m) => (base as f32 * m).round() as i32,
                            None => cur,
                        }
                    };
                    let next = (
                        scale("rate", PROSODY_BASE.0, self.prosody.0),
                        scale("volume", PROSODY_BASE.1, self.prosody.1),
                        scale("pitch", PROSODY_BASE.2, self.prosody.2),
                    );
                    self.emit_prosody(next);
                }
            }
            "break" => self.emit_break(attrs),
            // C's `SSML_EMPHASIS`: the level as an embedded `F` command, which
            // marks the words in it from `moderate` up (`FLAG_EMPHASIZED`).
            "emphasis" if !self_close => {
                if is_close {
                    let prev = self.emphasis_stack.pop().unwrap_or(0);
                    self.emphasis = prev;
                    self.push_embedded(prev, 'F');
                } else {
                    let level = match get_attr(attrs, "level")
                        .map(|l| l.trim().to_ascii_lowercase())
                        .as_deref()
                    {
                        Some("none") => 1,
                        Some("reduced") => 2,
                        Some("strong") => 4,
                        Some("x-strong") => 5,
                        _ => 3,
                    };
                    self.emphasis_stack.push(self.emphasis);
                    self.emphasis = level;
                    self.push_embedded(level, 'F');
                }
            }
            // C: `<p>`/`<s>` open with CLAUSE_PARAGRAPH (700 ms), `</s>` ends
            // with CLAUSE_PERIOD (400 ms) and `</p>` with CLAUSE_PARAGRAPH.
            "p" => self.emit_break_ms(700),
            "s" => self.emit_break_ms(if is_close { 400 } else { 700 }),
            // HTML `<br>` is C's HTML_BREAK — CLAUSE_COLON, 300 ms.
            "br" => self.emit_break_ms(300),
            "mark" => {
                // `<mark name="x"/>`: record the name and its offset into the
                // stripped output (finished segments + the current buffer).
                if let Some(name) = get_attr(attrs, "name") {
                    let position = self.output_len();
                    self.marks.push(Mark {
                        name: name.to_string(),
                        position,
                    });
                }
            }

            "voice" => {
                if is_close {
                    self.flush();
                    self.voice_stack.pop();
                    // (C's `</voice>` ends the clause with a full stop's
                    // tune, "but no pause"; it's `<voice>` that has none.)
                    if self.voice_changed.pop().unwrap_or(false) {
                        self.end_clause(true);
                    }
                } else if !self_close {
                    self.flush();
                    let lang = get_attr(attrs, "xml:lang")
                        .or_else(|| get_attr(attrs, "lang"))
                        .or_else(|| get_attr(attrs, "name"))
                        .map(|l| l.to_ascii_lowercase())
                        .or_else(|| self.current_lang());
                    // (A voice no different from the one speaking changes
                    // nothing; a gender, age or variant does.)
                    let changed = match &self.voice_lang {
                        Some((base, resolve)) => {
                            let key =
                                |l: Option<&str>| l.map_or_else(|| base.clone(), |l| resolve(l));
                            key(lang.as_deref()) != key(self.current_lang().as_deref())
                        }
                        None => lang != self.current_lang(),
                    } || ["gender", "age", "variant"]
                        .iter()
                        .any(|a| get_attr(attrs, a).is_some());
                    if changed {
                        self.end_clause(false);
                    }
                    self.voice_stack.push(lang);
                    self.voice_changed.push(changed);
                }
            }
            "speak" if is_close => {
                self.end_clause(true);
                if self.speak_lang {
                    self.voice_stack.pop();
                    self.voice_changed.pop();
                }
            }
            // `<speak xml:lang=…>` sets the document's voice, as a `<voice>` does.
            "speak" if !self_close => {
                if let Some(lang) = get_attr(attrs, "xml:lang").or_else(|| get_attr(attrs, "lang"))
                {
                    let lang = Some(lang.to_ascii_lowercase());
                    let changed = match &self.voice_lang {
                        Some((base, resolve)) => {
                            let key =
                                |l: Option<&str>| l.map_or_else(|| base.clone(), |l| resolve(l));
                            key(lang.as_deref()) != key(self.current_lang().as_deref())
                        }
                        None => lang != self.current_lang(),
                    };
                    self.flush();
                    if changed {
                        self.end_clause(false);
                    }
                    self.voice_stack.push(lang);
                    self.voice_changed.push(changed);
                    self.speak_lang = true;
                }
            }

            "say-as" => {
                if is_close {
                    if let Some(SayAsKind::Mode(prev)) = self.sayas_stack.pop() {
                        self.close_sayas_word();
                        self.sayas_mode = prev;
                    }
                } else if !self_close {
                    // C's `mnem_interpret_as`: only these change the reading
                    // (`ReadClause` writes `\x01<mode>Y`); any other value is
                    // read as plain text.
                    let ia = get_attr(attrs, "interpret-as")
                        .unwrap_or_default()
                        .to_ascii_lowercase();
                    let detail = get_attr(attrs, "detail")
                        .and_then(|d| d.trim().parse::<u32>().ok())
                        .unwrap_or(0);
                    let glyphs = get_attr(attrs, "format")
                        .is_some_and(|f| f.trim().eq_ignore_ascii_case("glyphs"));
                    let mode = if glyphs {
                        Some('3')
                    } else {
                        match ia.as_str() {
                            "characters" => Some('2'),
                            "tts:char" => Some('4'),
                            "tts:key" => Some('K'),
                            "telephone" => Some('D'),
                            "tts:digits" if detail <= 1 => Some('D'),
                            // `SAYAS_DIGITS + n`: groups of `n` digits, written
                            // as the letter `a` + n.
                            "tts:digits" => Some(char::from(
                                b'a' + u8::try_from(detail.min(15)).unwrap_or(15),
                            )),
                            _ => None,
                        }
                    };
                    let kind = match mode {
                        Some(m) => {
                            self.close_sayas_word();
                            SayAsKind::Mode(std::mem::replace(&mut self.sayas_mode, Some(m)))
                        }
                        None => SayAsKind::Other,
                    };
                    self.sayas_stack.push(kind);
                }
            }

            "sub" => {
                if is_close {
                    if let Some(true) = self.sub_stack.pop() {
                        self.suppress_depth = self.suppress_depth.saturating_sub(1);
                    }
                } else if !self_close {
                    match get_attr(attrs, "alias") {
                        Some(alias) => {
                            self.pch(' ');
                            self.pstr(&alias);
                            self.pch(' ');
                            self.sub_stack.push(true);
                            self.suppress_depth += 1;
                        }
                        None => self.sub_stack.push(false),
                    }
                }
            }

            "phoneme" => {
                if is_close {
                    // Match the most recent open `<phoneme>`; only lift the
                    // suppression it started.
                    if let Some(true) = self.phoneme_stack.pop() {
                        self.suppress_depth = self.suppress_depth.saturating_sub(1);
                    }
                } else {
                    // `ph` holds eSpeak phoneme mnemonics; emit them as an
                    // inline-phoneme span so the always-on `[[…]]` tokenizer
                    // renders them, and drop the element's readable content.
                    match get_attr(attrs, "ph").filter(|p| !p.is_empty()) {
                        Some(ph) => {
                            if self.suppress_depth == 0 {
                                self.pstr("[[");
                                self.pstr(&ph);
                                self.pstr("]]");
                            }
                            if !self_close {
                                self.phoneme_stack.push(true);
                                self.suppress_depth += 1;
                            }
                        }
                        // No usable `ph`: behave like an unknown tag (strip the
                        // tag, keep content). Track the open so the close pops.
                        None => {
                            if !self_close {
                                self.phoneme_stack.push(false);
                            }
                        }
                    }
                }
            }

            // Formatting / prosody / root: strip the tag, keep content.
            _ => {}
        }
    }
}

/// Look up an attribute value in the tag's attribute string.
///
/// Handles `name="value"` and `name='value'`; whitespace around `=` is
/// tolerated.  Namespaced names (`xml:lang`) match on the local part too.
fn get_attr(attrs: &str, key: &str) -> Option<String> {
    let bytes: Vec<char> = attrs.chars().collect();
    let at = |i: usize| bytes.get(i).copied();
    let span = |from: usize, to: usize| bytes.iter().take(to).skip(from).collect::<String>();
    let mut i = 0;
    while let Some(c) = at(i) {
        if !is_name_start(c) {
            i += 1;
            continue;
        }
        let start = i;
        while at(i).is_some_and(is_name_char) {
            i += 1;
        }
        let raw = span(start, i);
        let local = raw.rsplit(':').next().unwrap_or(&raw);
        let matches = raw.eq_ignore_ascii_case(key) || local.eq_ignore_ascii_case(key);

        while at(i).is_some_and(char::is_whitespace) {
            i += 1;
        }
        if at(i) != Some('=') {
            continue;
        }
        i += 1;
        while at(i).is_some_and(char::is_whitespace) {
            i += 1;
        }
        let quote = at(i)?;
        if quote == '"' || quote == '\'' {
            i += 1;
            let vstart = i;
            while at(i).is_some_and(|c| c != quote) {
                i += 1;
            }
            let value = span(vstart, i);
            if matches {
                return Some(value);
            }
            i += 1;
        } else {
            let vstart = i;
            while at(i).is_some_and(|c| !c.is_whitespace()) {
                i += 1;
            }
            if matches {
                return Some(span(vstart, i));
            }
        }
    }
    None
}

/// Decode an XML/HTML entity beginning at `s[0] == '&'`.
///
/// Returns `(decoded, chars_consumed)` including the trailing `;`, or `None`
/// if the text is not a recognised entity.
fn decode_entity(s: &[char]) -> Option<(String, usize)> {
    debug_assert_eq!(s.first(), Some(&'&'));
    let semi = s.iter().take(12).position(|&c| c == ';')?;
    if semi < 2 {
        return None;
    }
    let body: String = s.iter().take(semi).skip(1).collect();
    let decoded = if let Some(num) = body.strip_prefix('#') {
        let cp = if let Some(hex) = num.strip_prefix(['x', 'X']) {
            u32::from_str_radix(hex, 16).ok()?
        } else {
            num.parse::<u32>().ok()?
        };
        char::from_u32(cp)?.to_string()
    } else {
        match body.as_str() {
            "amp" => "&",
            "lt" => "<",
            "gt" => ">",
            "quot" => "\"",
            "apos" => "'",
            "nbsp" => " ",
            _ => return None,
        }
        .to_string()
    };
    Some((decoded, semi + 1))
}

// ---------------------------------------------------------------------------
// Small char-slice helpers
// ---------------------------------------------------------------------------

fn is_name_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_' || c == ':'
}
fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == ':' || c == '-' || c == '.'
}

fn starts_with(chars: &[char], at: usize, pat: &str) -> bool {
    pat.chars()
        .enumerate()
        .all(|(k, pc)| chars.get(at + k) == Some(&pc))
}

fn find_char(chars: &[char], from: usize, target: char) -> Option<usize> {
    (from..chars.len()).find(|&k| chars.get(k) == Some(&target))
}

fn find_seq(chars: &[char], from: usize, pat: &str) -> Option<usize> {
    let pc: Vec<char> = pat.chars().collect();
    if pc.is_empty() || from >= chars.len() {
        return None;
    }
    (from..=chars.len().saturating_sub(pc.len())).find(|&k| {
        pc.iter()
            .enumerate()
            .all(|(j, p)| chars.get(k + j) == Some(p))
    })
}

// ===========================================================================
// Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Render the break encoding readably: `|` for a clause boundary and
    /// `{ms}` (or `{+ms}` for a wall-clock one) for the pause it carries.
    fn show(s: &str) -> String {
        let mut out = String::new();
        let mut it = s.chars().peekable();
        while let Some(c) = it.next() {
            if c == crate::translate::CTRL_EMBEDDED {
                let mut n = String::new();
                while matches!(it.peek(), Some(d) if d.is_ascii_digit() || *d == '+') {
                    n.push(it.next().unwrap());
                }
                it.next(); // the command letter
                out.push('{');
                out.push_str(&n);
                out.push('}');
                continue;
            }
            out.push(if c == SSML_BREAK { '|' } else { c });
        }
        out
    }

    #[test]
    fn plain_text_unchanged() {
        assert_eq!(strip_markup("hello world"), "hello world");
    }

    #[test]
    fn mark_captures_name_and_position() {
        let (_segs, marks) =
            process_markup_with_marks("one <mark name=\"a\"/> two <mark name=\"b\"/>");
        assert_eq!(marks.len(), 2);
        assert_eq!(marks[0].name, "a");
        assert_eq!(marks[1].name, "b");
        // Positions are offsets into the stripped text; "a" comes before "b".
        assert!(marks[0].position < marks[1].position, "{marks:?}");
        // A mark before any text sits at position 0.
        let (_s, m) = process_markup_with_marks("<mark name=\"start\"/>hi");
        assert_eq!(m[0].position, 0, "{m:?}");
        // A mark carries no text and doesn't disturb the stripped output.
        assert_eq!(strip_markup("a<mark name=\"x\"/>b"), "ab");
    }

    #[test]
    fn strips_unknown_and_formatting_tags() {
        // `<p>`/`</p>` are both C's CLAUSE_PARAGRAPH (700 ms).
        assert_eq!(show(&strip_markup("<p>hello</p>")), "{700}|hello{700}|");
        // `<s>` opens with a paragraph pause and closes with a period's.
        assert_eq!(show(&strip_markup("<s>hello</s>")), "{700}|hello{400}|");
        // HTML `<br>` is C's HTML_BREAK — a colon, 300 ms.
        assert_eq!(show(&strip_markup("a<br/>b")), "a{300}|b");
        // (`<emphasis>` is C's embedded `F` command, its level.)
        assert_eq!(
            strip_markup("a <emphasis>b</emphasis> c"),
            "a \u{1}3Fb\u{1}0F c"
        );
        assert_eq!(strip_markup("<speak>hi</speak>"), "hi");
        assert_eq!(strip_markup("x <foo bar='1'>y</foo> z"), "x y z");
    }

    #[test]
    fn decodes_named_entities() {
        assert_eq!(strip_markup("Tom &amp; Jerry"), "Tom & Jerry");
        assert_eq!(strip_markup("3 &lt; 5 &gt; 1"), "3 < 5 > 1");
        assert_eq!(strip_markup("q&quot;s &apos;t&apos;"), "q\"s 't'");
        assert_eq!(strip_markup("a &bogus; b"), "a &bogus; b");
    }

    #[test]
    fn decodes_numeric_entities() {
        assert_eq!(strip_markup("x &#65; y"), "x A y");
        assert_eq!(strip_markup("x &#x41; y"), "x A y");
        assert_eq!(strip_markup("&#233;"), "é");
    }

    #[test]
    fn say_as_characters_marks_the_word() {
        // C's `SAYAS_CHARS`: each word is spelled whole (punctuation and all),
        // which the tokenizer reads from the marked word.
        assert_eq!(
            strip_markup(r#"<say-as interpret-as="characters">cat a.b</say-as>"#),
            "\u{e002}2cat\u{e003} \u{e002}2a.b\u{e003}"
        );
        assert_eq!(
            strip_markup(r#"<say-as interpret-as="cardinal">42</say-as>"#),
            "42"
        );
    }

    #[test]
    fn say_as_telephone_marks_the_digits() {
        // `SAYAS_DIGITS1`: only the digits are read differently.
        assert_eq!(
            strip_markup(r#"<say-as interpret-as="telephone">+1 555-12</say-as>"#),
            "+\u{e002}D1\u{e003} \u{e002}D555\u{e003}-\u{e002}D12\u{e003}"
        );
    }

    #[test]
    fn say_as_values_c_does_not_know_are_plain_text() {
        // C's `mnem_interpret_as` has characters, tts:char, tts:key,
        // tts:digits and telephone; anything else reads as written.
        for ia in ["digits", "ordinal", "date", "time", "tel", "spell-out"] {
            let text = format!(r#"the <say-as interpret-as="{ia}">3</say-as> item"#);
            assert_eq!(strip_markup(&text), "the 3 item", "{ia}");
        }
    }

    #[test]
    fn document_prosody_whole_wrap() {
        let p = document_prosody(r#"<prosody rate="50%">hello world</prosody>"#).unwrap();
        assert_eq!(p.rate, Some(0.5));
        // Inside <speak>, keyword value.
        let p = document_prosody(r#"<speak><prosody rate="fast">x</prosody></speak>"#).unwrap();
        assert_eq!(p.rate, Some(1.4));
        // Pitch (relative) + volume (keyword).
        let p = document_prosody(r#"<prosody pitch="+20%" volume="soft">x</prosody>"#).unwrap();
        assert_eq!(p.pitch, Some(1.2));
        assert_eq!(p.volume, Some(0.75));
    }

    #[test]
    fn document_prosody_partial_or_multiple_is_none() {
        // Not wrapping all speakable content → None (never applied globally).
        assert!(document_prosody(r#"plain <prosody rate="50%">x</prosody>"#).is_none());
        assert!(document_prosody(r#"<prosody rate="50%">x</prosody> plain"#).is_none());
        // Multiple prosody spans → None.
        assert!(document_prosody(
            r#"<prosody rate="50%">a</prosody><prosody rate="200%">b</prosody>"#
        )
        .is_none());
        // No prosody, or no mappable attribute → None.
        assert!(document_prosody("hello").is_none());
        assert!(document_prosody(r#"<prosody pitch="200Hz">x</prosody>"#).is_none());
    }

    #[test]
    fn sub_replaces_with_alias() {
        assert_eq!(
            strip_markup(r#"<sub alias="World Health Organization">WHO</sub>"#).trim(),
            "World Health Organization"
        );
        assert_eq!(strip_markup("<sub>WHO</sub>"), "WHO");
    }

    #[test]
    fn phoneme_ph_becomes_inline_brackets() {
        // `ph` is emitted as inline-phoneme brackets; content is discarded.
        assert_eq!(
            strip_markup(r#"<phoneme ph="h@l'oU">hello</phoneme>"#),
            "[[h@l'oU]]"
        );
        assert_eq!(
            strip_markup(r#"x <phoneme ph="k">see</phoneme> y"#),
            "x [[k]] y"
        );
        // Self-closing form: no content to discard.
        assert_eq!(strip_markup(r#"<phoneme ph="t"/>"#), "[[t]]");
        // alphabet attribute is tolerated; ph still passes through.
        assert_eq!(
            strip_markup(r#"<phoneme alphabet="espeak" ph="s">ess</phoneme>"#),
            "[[s]]"
        );
        // No `ph`: strip the tag, keep the content (unknown-tag behaviour).
        assert_eq!(strip_markup("<phoneme>hello</phoneme>"), "hello");
        // Empty `ph`: treated as no `ph`.
        assert_eq!(strip_markup(r#"<phoneme ph="">hi</phoneme>"#), "hi");
    }

    #[test]
    fn phoneme_suppression_is_balanced_with_siblings() {
        // Text after a </phoneme> must not stay suppressed.
        assert_eq!(
            strip_markup(r#"a <phoneme ph="k">x</phoneme> b <sub alias="cee">c</sub> d"#)
                .split_whitespace()
                .collect::<Vec<_>>(),
            ["a", "[[k]]", "b", "cee", "d"]
        );
    }

    #[test]
    fn break_inserts_boundary() {
        // `time` is wall-clock exact (`+`); a bare break is C's 210 ms.
        assert_eq!(
            show(&strip_markup("one<break time=\"500ms\"/>two")),
            "one{+500}|two"
        );
        assert_eq!(show(&strip_markup("a<break/>b")), "a{210}|b");
        assert_eq!(show(&strip_markup("a<break time=\"2s\"/>b")), "a{+2000}|b");
        assert_eq!(
            show(&strip_markup("a<break time=\"1.5s\"/>b")),
            "a{+1500}|b"
        );
    }

    /// `strength` picks one of C's six pause lengths; below `medium` it is a
    /// prepause on the next word rather than a clause boundary, so there is no
    /// `|`.  `none` still emits the command, which is what keeps `a` and `b`
    /// apart.
    #[test]
    fn break_strength_sets_the_pause() {
        assert_eq!(
            show(&strip_markup("a<break strength=\"x-strong\"/>b")),
            "a{800}|b"
        );
        assert_eq!(
            show(&strip_markup("a<break strength=\"strong\"/>b")),
            "a{400}|b"
        );
        assert_eq!(
            show(&strip_markup("a<break strength=\"medium\"/>b")),
            "a{210}|b"
        );
        assert_eq!(
            show(&strip_markup("a<break strength=\"weak\"/>b")),
            // (C's `\x01<level>B` pre-pause, then the duration.)
            "a{2}{140}b"
        );
        assert_eq!(
            show(&strip_markup("a<break strength=\"x-weak\"/>b")),
            "a{1}{70}b"
        );
        assert_eq!(
            show(&strip_markup("a<break strength=\"none\"/>b")),
            "a{0}{0}b"
        );
        // An unknown strength is C's `weak`, and `time` wins over `strength`.
        assert_eq!(
            show(&strip_markup("a<break strength=\"huh\"/>b")),
            "a{2}{140}b"
        );
        assert_eq!(
            show(&strip_markup("a<break strength=\"weak\" time=\"300ms\"/>b")),
            "a{2}{+300}|b"
        );
    }

    /// `--ssml-break` scales `time`, and only `time` — C applies
    /// `espeakSSML_BREAK_MUL` where it reads the attribute.
    #[test]
    fn ssml_break_percentage_scales_time() {
        let text = |mul| {
            show(
                &process_markup_opts("a<break time=\"400ms\"/>b", mul)
                    .0
                    .into_iter()
                    .map(|s| s.text)
                    .collect::<String>(),
            )
        };
        assert_eq!(text(100), "a{+400}|b");
        assert_eq!(text(50), "a{+200}|b");
        assert_eq!(text(250), "a{+1000}|b");
        assert_eq!(text(0), "a{+0}|b");
        let strength = |mul| {
            show(
                &process_markup_opts("a<break strength=\"strong\"/>b", mul)
                    .0
                    .into_iter()
                    .map(|s| s.text)
                    .collect::<String>(),
            )
        };
        assert_eq!(strength(50), "a{400}|b", "strength is not scaled");
    }

    #[test]
    fn comments_and_pis_discarded() {
        assert_eq!(strip_markup("a<!-- hidden -->b"), "ab");
        assert_eq!(strip_markup("a<?xml version='1.0'?>b"), "ab");
        assert_eq!(strip_markup("<!DOCTYPE speak>hi"), "hi");
    }

    #[test]
    fn nested_say_as_and_sub_are_balanced() {
        let out = strip_markup(r#"say <sub alias="one">1</sub> then <sub alias="two">2</sub>"#);
        assert_eq!(
            out.split_whitespace().collect::<Vec<_>>(),
            ["say", "one", "then", "two"]
        );
    }

    #[test]
    fn unterminated_tag_is_ignored() {
        assert_eq!(strip_markup("hello <broken"), "hello ");
    }

    #[test]
    fn voice_produces_language_tagged_segments() {
        let segs = process_markup(r#"hello <voice xml:lang="fr">bonjour</voice> bye"#);
        let non_empty: Vec<_> = segs
            .into_iter()
            .filter(|s| !s.text.trim().is_empty())
            .collect();
        assert_eq!(non_empty.len(), 3);
        assert_eq!(non_empty[0].lang, None);
        assert_eq!(non_empty[1].lang.as_deref(), Some("fr"));
        assert_eq!(non_empty[1].text.trim(), "bonjour");
        assert_eq!(non_empty[2].lang, None);
    }

    #[test]
    fn voice_name_and_lang_attrs() {
        assert_eq!(
            process_markup(r#"<voice name="de">x</voice>"#)[0]
                .lang
                .as_deref(),
            Some("de")
        );
        assert_eq!(
            process_markup(r#"<voice lang="es">x</voice>"#)[0]
                .lang
                .as_deref(),
            Some("es")
        );
    }

    #[test]
    fn no_voice_means_no_language_tags() {
        let segs = process_markup("just plain <emphasis>text</emphasis> here");
        assert!(segs.iter().all(|s| s.lang.is_none()));
    }
}
