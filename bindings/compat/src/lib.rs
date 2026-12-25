//! A drop-in replacement for `libespeak-ng`.
//!
//! Exports eSpeak NG's C API — `speak_lib.h` (`espeak_*`) and `espeak_ng.h`
//! (`espeak_ng_*`) — with the same names, types and calling conventions, built
//! on espeak-ng-rs. Programs written against the C library link against this
//! one unchanged (`-lespeak-ng`), or load it in place of the C library at run
//! time.
//!
//! Like the C library the API is process-wide: one voice, one set of
//! parameters, one synth callback. The output modes behave as in C:
//!
//! - `AUDIO_OUTPUT_SYNCHRONOUS`: `espeak_Synth` renders the text, calls the
//!   synth callback with buffers of `buflength` ms and their events, and
//!   returns.
//! - `AUDIO_OUTPUT_RETRIEVAL`: calls are queued and run in order on a worker
//!   thread, which calls the callback; `espeak_Synchronize` waits for the
//!   queue, `espeak_Cancel` empties it.
//! - `AUDIO_OUTPUT_PLAYBACK` / `SYNCH_PLAYBACK`: initialise (so phoneme
//!   translation works) but synthesis reports an audio error: this library
//!   does not drive a sound card.
//!
//! Differences from C: each `espeak_Synth` call is rendered whole before its
//! first buffer is delivered (the events are only known then); phoneme events
//! (`espeakINITIALIZE_PHONEME_EVENTS`) and `<audio>` PLAY events are not
//! produced; the `espeak_ng_Compile*` functions report `ENS_NOT_SUPPORTED`.

#![allow(clippy::missing_safety_doc)]
#![allow(non_camel_case_types, non_snake_case)]

use std::cell::Cell;
use std::collections::VecDeque;
use std::ffi::{c_char, c_int, c_short, c_uint, c_void, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};

use espeak_ng::{EspeakNg, EventKind, Parameter, PhonemeFormat};

mod encoding;
pub use encoding::*;

// ---------------------------------------------------------------------------
// C types
// ---------------------------------------------------------------------------

#[cfg(windows)]
pub type wchar_t = u16;
#[cfg(not(windows))]
pub type wchar_t = i32;

/// `FILE *`, only ever passed through to the C runtime.
pub type FILE = c_void;

/// `espeak_EVENT`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct espeak_EVENT {
    pub type_: c_int,
    pub unique_identifier: c_uint,
    pub text_position: c_int,
    pub length: c_int,
    pub audio_position: c_int,
    pub sample: c_int,
    pub user_data: *mut c_void,
    pub id: espeak_EVENT_id,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub union espeak_EVENT_id {
    pub number: c_int,
    pub name: *const c_char,
    pub string: [c_char; 8],
}

/// `espeak_VOICE`.
#[repr(C)]
pub struct espeak_VOICE {
    pub name: *const c_char,
    pub languages: *const c_char,
    pub identifier: *const c_char,
    pub gender: u8,
    pub age: u8,
    pub variant: u8,
    pub xx1: u8,
    pub score: c_int,
    pub spare: *mut c_void,
}

pub type t_espeak_callback = unsafe extern "C" fn(*mut c_short, c_int, *mut espeak_EVENT) -> c_int;
pub type t_uri_callback = unsafe extern "C" fn(c_int, *const c_char, *const c_char) -> c_int;
pub type t_phoneme_callback = unsafe extern "C" fn(*const c_char) -> c_int;

/// `espeak_ng_ERROR_CONTEXT`: always NULL here.
pub type espeak_ng_ERROR_CONTEXT = *mut c_void;

// espeak_EVENT_TYPE
const EV_LIST_TERMINATED: c_int = 0;
const EV_WORD: c_int = 1;
const EV_SENTENCE: c_int = 2;
const EV_MARK: c_int = 3;
const EV_END: c_int = 5;
const EV_MSG_TERMINATED: c_int = 6;
const EV_SAMPLERATE: c_int = 8;

// espeak_AUDIO_OUTPUT
const AUDIO_OUTPUT_PLAYBACK: c_int = 0;
const AUDIO_OUTPUT_RETRIEVAL: c_int = 1;
const AUDIO_OUTPUT_SYNCHRONOUS: c_int = 2;
const AUDIO_OUTPUT_SYNCH_PLAYBACK: c_int = 3;

// espeak_ng_OUTPUT_MODE
const ENOUTPUT_MODE_SYNCHRONOUS: c_int = 0x0001;
const ENOUTPUT_MODE_SPEAK_AUDIO: c_int = 0x0002;

// espeak_ERROR
pub const EE_OK: c_int = 0;
pub const EE_INTERNAL_ERROR: c_int = -1;
pub const EE_BUFFER_FULL: c_int = 1;
pub const EE_NOT_FOUND: c_int = 2;

// espeak_ng_STATUS
pub const ENS_OK: c_uint = 0;
pub const ENS_COMPILE_ERROR: c_uint = 0x1000_01FF;
pub const ENS_VERSION_MISMATCH: c_uint = 0x1000_02FF;
pub const ENS_FIFO_BUFFER_FULL: c_uint = 0x1000_03FF;
pub const ENS_NOT_INITIALIZED: c_uint = 0x1000_04FF;
pub const ENS_AUDIO_ERROR: c_uint = 0x1000_05FF;
pub const ENS_VOICE_NOT_FOUND: c_uint = 0x1000_06FF;
pub const ENS_MBROLA_NOT_FOUND: c_uint = 0x1000_07FF;
pub const ENS_MBROLA_VOICE_NOT_FOUND: c_uint = 0x1000_08FF;
pub const ENS_EVENT_BUFFER_FULL: c_uint = 0x1000_09FF;
pub const ENS_NOT_SUPPORTED: c_uint = 0x1000_0AFF;
pub const ENS_UNSUPPORTED_PHON_FORMAT: c_uint = 0x1000_0BFF;
pub const ENS_NO_SPECT_FRAMES: c_uint = 0x1000_0CFF;
pub const ENS_EMPTY_PHONEME_MANIFEST: c_uint = 0x1000_0DFF;
pub const ENS_SPEECH_STOPPED: c_uint = 0x1000_0EFF;
pub const ENS_UNKNOWN_PHONEME_FEATURE: c_uint = 0x1000_0FFF;
pub const ENS_UNKNOWN_TEXT_ENCODING: c_uint = 0x1000_10FF;
const EIO: c_uint = 5;

// Synth flags
const CHARS_MASK: c_uint = 0x7;
const CHARS_UTF8: c_uint = 1;
const CHARS_8BIT: c_uint = 2;
const CHARS_WCHAR: c_uint = 3;
const CHARS_16BIT: c_uint = 4;
const FLAG_SSML: c_uint = 0x10;
const FLAG_ENDPAUSE: c_uint = 0x1000;
const FLAG_KEEP_NAMEDATA: c_uint = 0x2000;

// espeak_POSITION_TYPE
const POS_CHARACTER: c_int = 1;
const POS_WORD: c_int = 2;
const POS_SENTENCE: c_int = 3;

/// `N_SPEECH_PARAM`: espeakSILENCE … espeakVOICETYPE.
const N_PARAMS: usize = 15;
const DEFAULT_PARAMS: [c_int; N_PARAMS] = [0, 175, 100, 50, 50, 0, 0, 0, 0, 0, 100, 0, 0, 0, 0];

const SAMPLE_RATE: c_int = 22050;

fn parameter(p: c_int) -> Option<Parameter> {
    Some(match p {
        1 => Parameter::Rate,
        2 => Parameter::Volume,
        3 => Parameter::Pitch,
        4 => Parameter::Range,
        5 => Parameter::Punctuation,
        6 => Parameter::Capitals,
        7 => Parameter::WordGap,
        10 => Parameter::SsmlBreak,
        _ => return None,
    })
}

extern "C" {
    fn fputs(s: *const c_char, stream: *mut FILE) -> c_int;
    fn fflush(stream: *mut FILE) -> c_int;
}

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

struct Config {
    initialized: bool,
    synchronous: bool,
    playback: bool,
    buf_ms: c_int,
    data_dir: PathBuf,
    callback: Option<t_espeak_callback>,
    uri_callback: Option<t_uri_callback>,
    phoneme_callback: Option<t_phoneme_callback>,
    params: [c_int; N_PARAMS],
    uid: c_uint,
    trace_mode: c_int,
    trace_stream: usize,
    /// SAMPLERATE events owed: C queues one per voice change and delivers them
    /// with the next synthesis.
    pending_rate_events: usize,
}

impl Config {
    const fn new() -> Self {
        Config {
            initialized: false,
            synchronous: true,
            playback: false,
            buf_ms: 60,
            data_dir: PathBuf::new(),
            callback: None,
            uri_callback: None,
            phoneme_callback: None,
            params: DEFAULT_PARAMS,
            uid: 0,
            trace_mode: 0,
            trace_stream: 0,
            pending_rate_events: 0,
        }
    }
}

static CONFIG: Mutex<Config> = Mutex::new(Config::new());
static ENGINE: Mutex<Option<EspeakNg>> = Mutex::new(None);
static INIT_PATH: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Storage that must outlive the call that returned it, as C's statics do.
struct Statics {
    phonemes: Option<CString>,
    info: Option<CString>,
    data_path: Option<CString>,
    voices: Vec<VoiceRecord>,
    voice_ptrs: Vec<*const espeak_VOICE>,
    current: Option<VoiceRecord>,
    kept_names: Vec<CString>,
}
// The raw pointers point into the records held alongside them.
unsafe impl Send for Statics {}

static STATICS: Mutex<Statics> = Mutex::new(Statics {
    phonemes: None,
    info: None,
    data_path: None,
    voices: Vec::new(),
    voice_ptrs: Vec::new(),
    current: None,
    kept_names: Vec::new(),
});

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

thread_local! {
    /// Set while a synth callback runs on this thread: API calls made from
    /// inside it must not wait for the engine the synthesis holds.
    static IN_CALLBACK: Cell<bool> = const { Cell::new(false) };
}

fn in_callback() -> bool {
    IN_CALLBACK.with(Cell::get)
}

// ---------------------------------------------------------------------------
// The asynchronous queue (AUDIO_OUTPUT_RETRIEVAL)
// ---------------------------------------------------------------------------

enum Job {
    Synth(SynthJob),
    Parameter(c_int, c_int, bool),
    VoiceByName(String),
    VoiceByProperties(VoiceQuery),
    Punctuation(Option<Vec<char>>),
}

#[derive(Default)]
struct Queue {
    jobs: VecDeque<Job>,
    busy: bool,
    stop: bool,
}

struct Worker {
    queue: Mutex<Queue>,
    changed: Condvar,
    cancel: AtomicBool,
}

static WORKER: OnceLock<Arc<Worker>> = OnceLock::new();
static WORKER_THREAD: Mutex<Option<std::thread::JoinHandle<()>>> = Mutex::new(None);

fn worker() -> &'static Arc<Worker> {
    WORKER.get_or_init(|| {
        Arc::new(Worker {
            queue: Mutex::new(Queue::default()),
            changed: Condvar::new(),
            cancel: AtomicBool::new(false),
        })
    })
}

fn start_worker() {
    let mut handle = lock(&WORKER_THREAD);
    if handle.is_some() {
        return;
    }
    lock(&worker().queue).stop = false;
    *handle = Some(std::thread::spawn(|| {
        let w = worker();
        loop {
            let job = {
                let mut q = lock(&w.queue);
                loop {
                    if q.stop {
                        return;
                    }
                    if let Some(job) = q.jobs.pop_front() {
                        q.busy = true;
                        break job;
                    }
                    q = w.changed.wait(q).unwrap_or_else(|e| e.into_inner());
                }
            };
            let _ = catch_unwind(AssertUnwindSafe(|| run_job(job)));
            let mut q = lock(&w.queue);
            q.busy = false;
            w.changed.notify_all();
        }
    }));
}

fn stop_worker() {
    let w = worker();
    {
        let mut q = lock(&w.queue);
        q.stop = true;
        q.jobs.clear();
        w.cancel.store(true, Ordering::SeqCst);
        w.changed.notify_all();
    }
    if let Some(h) = lock(&WORKER_THREAD).take() {
        let _ = h.join();
    }
    w.cancel.store(false, Ordering::SeqCst);
}

/// Run `job` now (synchronous mode) or queue it (asynchronous mode).
fn submit(job: Job) -> c_uint {
    let synchronous = lock(&CONFIG).synchronous;
    if synchronous {
        run_job(job)
    } else {
        let w = worker();
        let mut q = lock(&w.queue);
        q.jobs.push_back(job);
        w.changed.notify_all();
        ENS_OK
    }
}

fn run_job(job: Job) -> c_uint {
    match job {
        Job::Synth(s) => synthesize(s),
        Job::Parameter(p, v, relative) => with_engine(|e| {
            if let Some(param) = parameter(p) {
                if relative {
                    e.set_parameter_relative(param, v);
                } else {
                    e.set_parameter(param, v);
                }
            }
            ENS_OK
        }),
        Job::VoiceByName(name) => with_engine(|e| set_voice_by_name(e, &name)),
        Job::VoiceByProperties(q) => with_engine(|e| set_voice_by_properties(e, &q)),
        Job::Punctuation(list) => with_engine(|e| {
            e.set_punctuation_list(list);
            ENS_OK
        }),
    }
}

/// Run `f` on the engine. From inside a synth callback the engine is busy, so
/// that reports an error rather than deadlocking.
fn with_engine(f: impl FnOnce(&mut EspeakNg) -> c_uint) -> c_uint {
    if in_callback() {
        return ENS_SPEECH_STOPPED;
    }
    match lock(&ENGINE).as_mut() {
        Some(e) => f(e),
        None => ENS_NOT_INITIALIZED,
    }
}

// ---------------------------------------------------------------------------
// Text
// ---------------------------------------------------------------------------

/// Decoded text: the characters, and for each the number of source code units
/// it took (bytes, or wide characters), so a position can be mapped back.
struct Text {
    chars: Vec<char>,
    units: Vec<usize>,
    unit_size: usize,
}

impl Text {
    fn string(&self, from: usize, to: usize) -> String {
        self.chars[from.min(self.chars.len())..to.min(self.chars.len())].iter().collect()
    }
}

unsafe fn decode(text: *const c_void, flags: c_uint) -> Text {
    let mut out = Text { chars: Vec::new(), units: Vec::new(), unit_size: 1 };
    if text.is_null() {
        return out;
    }
    match flags & CHARS_MASK {
        CHARS_WCHAR | CHARS_16BIT => {
            let wide = (flags & CHARS_MASK) == CHARS_WCHAR && std::mem::size_of::<wchar_t>() == 4;
            if wide {
                out.unit_size = 4;
                let mut p = text as *const u32;
                while *p != 0 {
                    out.chars.push(char::from_u32(*p).unwrap_or('\u{fffd}'));
                    out.units.push(1);
                    p = p.add(1);
                }
            } else {
                out.unit_size = 2;
                let mut p = text as *const u16;
                let mut units = Vec::new();
                while *p != 0 {
                    units.push(*p);
                    p = p.add(1);
                }
                for r in char::decode_utf16(units.iter().copied()) {
                    let c = r.unwrap_or('\u{fffd}');
                    out.units.push(c.len_utf16());
                    out.chars.push(c);
                }
            }
        }
        mode => {
            let bytes = CStr::from_ptr(text as *const c_char).to_bytes();
            let utf8 = match mode {
                CHARS_UTF8 => true,
                CHARS_8BIT => false,
                _ => std::str::from_utf8(bytes).is_ok(), // espeakCHARS_AUTO
            };
            if utf8 {
                for c in String::from_utf8_lossy(bytes).chars() {
                    out.units.push(c.len_utf8());
                    out.chars.push(c);
                }
            } else {
                // ISO-8859-1: each byte is the code point.
                for &b in bytes {
                    out.chars.push(char::from(b));
                    out.units.push(1);
                }
            }
        }
    }
    out
}

/// Where the clause starting at `from` ends: after the first `.,;:!?` (or
/// their full-width forms) that is followed by a space or the end, after a
/// blank line, or at the end of the text.
fn clause_end(chars: &[char], from: usize) -> usize {
    let mut i = from;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        let is_punct = matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | '…');
        let full_width = matches!(c, '。' | '，' | '、' | '；' | '：' | '！' | '？');
        if full_width || (is_punct && next.is_none_or(char::is_whitespace)) {
            // A run of the same mark (`...`, `?!`) ends the clause together.
            let mut j = i + 1;
            while j < chars.len() && matches!(chars[j], '.' | '!' | '?') {
                j += 1;
            }
            return j;
        }
        if c == '\n' && next == Some('\n') {
            return i + 1;
        }
        i += 1;
    }
    chars.len()
}

// ---------------------------------------------------------------------------
// Voices
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct VoiceQuery {
    name: Option<String>,
    language: Option<String>,
    gender: u8,
    age: u8,
    variant: u8,
}

/// An `espeak_VOICE` and the strings it points at.
struct VoiceRecord {
    voice: Box<espeak_VOICE>,
    _strings: [CString; 2],
    /// (priority byte, language, NUL)… NUL — not a C string, so not a CString.
    _languages: Box<[u8]>,
}

fn record(v: &espeak_ng::voices::VoiceEntry) -> VoiceRecord {
    let name = CString::new(v.name.replace('\0', "")).unwrap_or_default();
    let identifier = CString::new(v.file.replace('\0', "")).unwrap_or_default();
    // (priority byte, language, NUL)… NUL
    let mut langs: Vec<u8> = Vec::new();
    let list: Vec<(String, u8)> = if v.languages.is_empty() {
        vec![(v.language.clone(), v.priority)]
    } else {
        v.languages.clone()
    };
    for (lang, prio) in list {
        langs.push(prio.max(1));
        langs.extend(lang.bytes().filter(|&b| b != 0));
        langs.push(0);
    }
    langs.push(0);
    let languages = langs.into_boxed_slice();
    let voice = Box::new(espeak_VOICE {
        name: name.as_ptr(),
        languages: languages.as_ptr().cast(),
        identifier: identifier.as_ptr(),
        gender: match v.gender {
            'M' | 'm' => 1,
            'F' | 'f' => 2,
            _ => 0,
        },
        age: v.age,
        variant: 0,
        xx1: 0,
        score: 0,
        spare: std::ptr::null_mut(),
    });
    VoiceRecord { voice, _strings: [name, identifier], _languages: languages }
}

fn data_dir() -> PathBuf {
    lock(&CONFIG).data_dir.clone()
}

fn all_voices() -> Vec<espeak_ng::voices::VoiceEntry> {
    espeak_ng::voices::list_voices(&data_dir())
}

/// Voices matching a selector, best first, the way C scores them: a language
/// match by priority, then gender and age.
fn select_voices(q: &VoiceQuery) -> Vec<espeak_ng::voices::VoiceEntry> {
    let mut scored: Vec<(i32, espeak_ng::voices::VoiceEntry)> = all_voices()
        .into_iter()
        .filter_map(|v| {
            let mut score = 0;
            if let Some(name) = &q.name {
                let id_base = v.file.rsplit('/').next().unwrap_or(&v.file);
                if v.name.eq_ignore_ascii_case(name) || v.file == *name || id_base.eq_ignore_ascii_case(name) {
                    score += 1000;
                } else if q.language.is_none() {
                    return None;
                }
            }
            if let Some(lang) = &q.language {
                let lang = lang.to_ascii_lowercase();
                let langs: Vec<(String, u8)> = if v.languages.is_empty() {
                    vec![(v.language.clone(), v.priority)]
                } else {
                    v.languages.clone()
                };
                let best = langs
                    .iter()
                    .filter_map(|(l, prio)| {
                        let l = l.to_ascii_lowercase();
                        if l == lang {
                            Some(500 - i32::from(*prio) * 10)
                        } else if l.starts_with(&format!("{lang}-")) || lang.starts_with(&format!("{l}-")) {
                            Some(300 - i32::from(*prio) * 10)
                        } else {
                            None
                        }
                    })
                    .max()?;
                score += best;
            }
            let gender = match v.gender {
                'M' | 'm' => 1,
                'F' | 'f' => 2,
                _ => 0,
            };
            if q.gender != 0 && gender == q.gender {
                score += 50;
            }
            if q.age != 0 && v.age != 0 {
                score -= i32::from(q.age.abs_diff(v.age));
            }
            Some((score, v))
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.language.cmp(&b.1.language)));
    scored.into_iter().map(|(_, v)| v).collect()
}

fn set_voice_by_name(e: &mut EspeakNg, name: &str) -> c_uint {
    let (base, variant) = match name.split_once('+') {
        Some((b, v)) if !b.is_empty() => (b, Some(v)),
        _ => (name, None),
    };
    let voices = all_voices();
    let lower = base.to_ascii_lowercase();
    let found = voices.iter().find(|v| {
        v.name.eq_ignore_ascii_case(base)
            || v.file.eq_ignore_ascii_case(base)
            || v.file.rsplit('/').next().is_some_and(|f| f.eq_ignore_ascii_case(base))
            || v.language == lower
    });
    let Some(v) = found else { return ENS_VOICE_NOT_FOUND };
    let tag = match variant {
        Some(var) if !var.is_empty() => format!("{}+{var}", v.language),
        _ => v.language.clone(),
    };
    e.set_voice(&tag);
    remember_voice(v);
    ENS_OK
}

fn set_voice_by_properties(e: &mut EspeakNg, q: &VoiceQuery) -> c_uint {
    let matches = select_voices(q);
    let Some(v) = matches.get(usize::from(q.variant)).or(matches.first()) else {
        return ENS_VOICE_NOT_FOUND;
    };
    e.set_voice(&v.language);
    remember_voice(v);
    ENS_OK
}

fn remember_voice(v: &espeak_ng::voices::VoiceEntry) {
    lock(&STATICS).current = Some(record(v));
    lock(&CONFIG).pending_rate_events += 1;
}

unsafe fn query(spec: *const espeak_VOICE) -> Option<VoiceQuery> {
    let s = spec.as_ref()?;
    let string = |p: *const c_char| {
        (!p.is_null())
            .then(|| CStr::from_ptr(p).to_string_lossy().into_owned())
            .filter(|s| !s.is_empty())
    };
    Some(VoiceQuery {
        name: string(s.name),
        language: string(s.languages),
        gender: s.gender,
        age: s.age,
        variant: s.variant,
    })
}

// ---------------------------------------------------------------------------
// Synthesis
// ---------------------------------------------------------------------------

struct SynthJob {
    text: Text,
    position: c_uint,
    position_type: c_int,
    end_position: c_uint,
    flags: c_uint,
    mark: Option<String>,
    uid: c_uint,
    user_data: usize,
}

fn is_word_start(chars: &[char], i: usize) -> bool {
    !chars[i].is_whitespace() && (i == 0 || chars[i - 1].is_whitespace())
}

/// The character range of the text to speak, from `position` and
/// `end_position` (1-based character counts, as in C; 0 = not set).
fn spoken_range(job: &SynthJob) -> (usize, usize) {
    let chars = &job.text.chars;
    let n = chars.len();
    let end = if job.end_position == 0 { n } else { (job.end_position as usize).min(n) };
    let skip = job.position.saturating_sub(1) as usize;
    let start = match job.position_type {
        _ if job.position == 0 => 0,
        POS_WORD => (0..n).filter(|&i| is_word_start(chars, i)).nth(skip).unwrap_or(n),
        POS_SENTENCE => {
            let mut at = 0;
            for _ in 0..skip {
                at = clause_end(chars, at);
                while at < n && chars[at].is_whitespace() {
                    at += 1;
                }
            }
            at
        }
        _ => skip.min(n),
    };
    (start, end.max(start))
}

/// Call the synth callback, flagging the thread so re-entrant calls fail fast.
unsafe fn call_back(cb: t_espeak_callback, wav: *mut c_short, n: c_int, events: &mut [espeak_EVENT]) -> bool {
    IN_CALLBACK.with(|f| f.set(true));
    let r = catch_unwind(AssertUnwindSafe(|| cb(wav, n, events.as_mut_ptr())));
    IN_CALLBACK.with(|f| f.set(false));
    r.map_or(true, |r| r != 0)
}

fn terminator() -> espeak_EVENT {
    espeak_EVENT {
        type_: EV_LIST_TERMINATED,
        unique_identifier: 0,
        text_position: 0,
        length: 0,
        audio_position: 0,
        sample: 0,
        user_data: std::ptr::null_mut(),
        id: espeak_EVENT_id { number: 0 },
    }
}

fn synthesize(job: SynthJob) -> c_uint {
    if in_callback() {
        return ENS_SPEECH_STOPPED;
    }
    let (callback, playback, buf_ms, trace_mode, trace_stream, phoneme_cb) = {
        let c = lock(&CONFIG);
        (c.callback, c.playback, c.buf_ms, c.trace_mode, c.trace_stream, c.phoneme_callback)
    };
    if playback {
        return ENS_AUDIO_ERROR;
    }
    let (start, end) = spoken_range(&job);
    let text = job.text.string(start, end);
    // Characters skipped before the spoken text, for C's text positions.
    let offset_chars = start;

    let mut guard = lock(&ENGINE);
    let Some(engine) = guard.as_mut() else { return ENS_NOT_INITIALIZED };
    engine.set_markup(job.flags & FLAG_SSML != 0);
    engine.set_no_final_pause(job.flags & FLAG_ENDPAUSE == 0);

    if trace_mode & 7 != 0 || phoneme_cb.is_some() {
        let format = PhonemeFormat { ipa: trace_mode & 7 == 2, ..PhonemeFormat::default() };
        if let Ok(ph) = engine.text_to_phonemes_formatted(&text, format) {
            if trace_mode & 7 != 0 {
                write_stream(trace_stream as *mut FILE, &format!("{ph}\n"), false);
            }
            if let Some(cb) = phoneme_cb {
                let s = CString::new(ph.replace('\0', "")).unwrap_or_default();
                unsafe { cb(s.as_ptr()) };
            }
        }
    }

    let synchronous = lock(&CONFIG).synchronous;
    let rendered = engine.synth_with_events(&text);
    drop(guard);
    let (pcm, rate, events) = match rendered {
        Ok(r) => r,
        Err(e) => return status_of(&e),
    };
    let Some(cb) = callback else { return ENS_OK };

    // Byte offset in `text` -> character count before it.
    let byte_to_char = |b: usize| text.get(..b).map_or(0, |s| s.chars().count());
    let total_chars = offset_chars + text.chars().count();
    // C reports no message id in synchronous mode.
    let uid = if synchronous { 0 } else { job.uid };
    let event = |type_: c_int, text_position: usize, length: usize, sample: usize, id: espeak_EVENT_id| espeak_EVENT {
        type_,
        unique_identifier: uid,
        text_position: text_position as c_int,
        length: length as c_int,
        audio_position: (sample as u64 * 1000 / u64::from(rate.max(1))) as c_int,
        sample: sample as c_int,
        user_data: job.user_data as *mut c_void,
        id,
    };
    let mut names: Vec<CString> = Vec::new();
    // (sample, order among events at one sample, event)
    let mut c_events: Vec<(usize, u8, espeak_EVENT)> = Vec::new();
    let pending_rate = std::mem::take(&mut lock(&CONFIG).pending_rate_events);
    for _ in 0..pending_rate {
        c_events.push((0, 0, event(EV_SAMPLERATE, 0, 0, 0, espeak_EVENT_id { number: rate as c_int })));
    }
    let mut first_sentence = true;
    for ev in &events {
        let pos = offset_chars + byte_to_char(ev.text_position) + 1;
        let (type_, order, id) = match &ev.kind {
            // C numbers words from 1.
            EventKind::Word(n) => (EV_WORD, 4, espeak_EVENT_id { number: *n as c_int + 1 }),
            EventKind::Sentence => {
                // C ends each clause with an END event, just before the next
                // sentence starts.
                if !std::mem::take(&mut first_sentence) {
                    c_events.push((ev.sample, 1, event(EV_END, pos - 1, 0, ev.sample, espeak_EVENT_id { number: 0 })));
                }
                (EV_SENTENCE, 2, espeak_EVENT_id { number: 0 })
            }
            EventKind::End => {
                let at = pos.min(total_chars).max(1);
                c_events.push((ev.sample, 1, event(EV_END, at, 0, ev.sample, espeak_EVENT_id { number: 0 })));
                continue;
            }
            EventKind::Mark(name) => {
                let s = CString::new(name.replace('\0', "")).unwrap_or_default();
                let id = espeak_EVENT_id { name: s.as_ptr() };
                names.push(s);
                // C places a mark at the word that follows it.
                let next_word = events
                    .iter()
                    .filter(|e| matches!(e.kind, EventKind::Word(_)) && e.text_position >= ev.text_position)
                    .min_by_key(|e| e.text_position);
                let at = next_word.map_or(pos, |w| offset_chars + byte_to_char(w.text_position) + 1);
                c_events.push((ev.sample, 3, event(EV_MARK, at, 0, ev.sample, id)));
                continue;
            }
            EventKind::MsgTerminated | EventKind::Phoneme(_) => continue,
        };
        let length = if ev.length > 0 {
            byte_to_char(ev.text_position + ev.length) - byte_to_char(ev.text_position)
        } else {
            0
        };
        c_events.push((ev.sample, order, event(type_, pos, length, ev.sample, id)));
    }
    c_events.sort_by_key(|&(sample, order, _)| (sample, order));

    // espeak_Synth_Mark: speak from the named mark on.
    let mut from_sample = 0;
    if let Some(mark) = &job.mark {
        let at = events.iter().find(|e| matches!(&e.kind, EventKind::Mark(m) if m == mark));
        match at {
            Some(e) => from_sample = e.sample,
            None => return ENS_OK,
        }
        c_events.retain(|(s, _, _)| *s >= from_sample);
    }

    let chunk = ((buf_ms.max(1) as i64 * i64::from(rate)) / 1000).max(1) as usize;
    let mut pcm = pcm;
    let cancel = &worker().cancel;
    let mut next_event = 0;
    let mut at = from_sample;
    let mut aborted = false;
    while at < pcm.len() {
        if cancel.load(Ordering::SeqCst) {
            aborted = true;
            break;
        }
        let end = (at + chunk).min(pcm.len());
        let mut evs: Vec<espeak_EVENT> = Vec::new();
        while next_event < c_events.len() && (c_events[next_event].0 < end || end == pcm.len()) {
            evs.push(c_events[next_event].2);
            next_event += 1;
        }
        evs.push(terminator());
        let n = (end - at) as c_int;
        if unsafe { call_back(cb, pcm[at..end].as_mut_ptr(), n, &mut evs) } {
            aborted = true;
            break;
        }
        at = end;
    }
    if !aborted {
        // Events after the last sample (or with no audio at all).
        let mut evs: Vec<espeak_EVENT> = c_events[next_event..].iter().map(|e| e.2).collect();
        if !evs.is_empty() {
            evs.push(terminator());
            if unsafe { call_back(cb, pcm.as_mut_ptr().wrapping_add(pcm.len()), 0, &mut evs) } {
                aborted = true;
            }
        }
    }
    if synchronous {
        // C's synchronous mode ends with a NULL buffer and no MSG_TERMINATED.
        if !aborted {
            let mut evs = [terminator()];
            unsafe { call_back(cb, std::ptr::null_mut(), 0, &mut evs) };
        }
    } else if !aborted || cancel.load(Ordering::SeqCst) {
        deliver_terminated(cb, job.uid, job.user_data, pcm.len(), rate);
    }
    if job.flags & FLAG_KEEP_NAMEDATA != 0 {
        lock(&STATICS).kept_names.extend(names);
    }
    if aborted && cancel.load(Ordering::SeqCst) {
        ENS_SPEECH_STOPPED
    } else {
        ENS_OK
    }
}

/// The last callback of a message: no audio, a MSG_TERMINATED event.
fn deliver_terminated(cb: t_espeak_callback, uid: c_uint, user_data: usize, samples: usize, rate: u32) {
    let mut evs = [
        espeak_EVENT {
            type_: EV_MSG_TERMINATED,
            unique_identifier: uid,
            text_position: 0,
            length: 0,
            audio_position: (samples as u64 * 1000 / u64::from(rate.max(1))) as c_int,
            sample: samples as c_int,
            user_data: user_data as *mut c_void,
            id: espeak_EVENT_id { number: 0 },
        },
        terminator(),
    ];
    unsafe { call_back(cb, std::ptr::null_mut(), 0, &mut evs) };
}

fn status_of(e: &espeak_ng::Error) -> c_uint {
    use espeak_ng::Error as E;
    match e {
        E::CompileError => ENS_COMPILE_ERROR,
        E::VersionMismatch { .. } => ENS_VERSION_MISMATCH,
        E::FifoBufferFull => ENS_FIFO_BUFFER_FULL,
        E::NotInitialized => ENS_NOT_INITIALIZED,
        E::AudioError => ENS_AUDIO_ERROR,
        E::VoiceNotFound(_) => ENS_VOICE_NOT_FOUND,
        E::MbrolaNotFound => ENS_MBROLA_NOT_FOUND,
        E::MbrolaVoiceNotFound => ENS_MBROLA_VOICE_NOT_FOUND,
        E::EventBufferFull => ENS_EVENT_BUFFER_FULL,
        E::UnsupportedPhonFormat => ENS_UNSUPPORTED_PHON_FORMAT,
        E::NoSpectFrames => ENS_NO_SPECT_FRAMES,
        E::EmptyPhonemeManifest => ENS_EMPTY_PHONEME_MANIFEST,
        E::SpeechStopped => ENS_SPEECH_STOPPED,
        E::UnknownPhonemeFeature(_) => ENS_UNKNOWN_PHONEME_FEATURE,
        E::UnknownTextEncoding(_) => ENS_UNKNOWN_TEXT_ENCODING,
        E::Io(io) => io.raw_os_error().map_or(EIO, |c| c as c_uint & 0xff),
        _ => ENS_NOT_SUPPORTED,
    }
}

/// espeak_ERROR for an espeak_ng_STATUS.
fn ee(status: c_uint) -> c_int {
    match status {
        ENS_OK => EE_OK,
        ENS_FIFO_BUFFER_FULL => EE_BUFFER_FULL,
        ENS_VOICE_NOT_FOUND | ENS_MBROLA_VOICE_NOT_FOUND => EE_NOT_FOUND,
        _ => EE_INTERNAL_ERROR,
    }
}

/// Write `s` to a C stream, or to stdout/stderr when it is NULL.
fn write_stream(stream: *mut FILE, s: &str, stderr: bool) {
    use std::io::Write;
    if stream.is_null() {
        if stderr {
            let _ = std::io::stderr().write_all(s.as_bytes());
        } else {
            let mut out = std::io::stdout();
            let _ = out.write_all(s.as_bytes());
            let _ = out.flush();
        }
    } else if let Ok(c) = CString::new(s.replace('\0', "")) {
        unsafe {
            fputs(c.as_ptr(), stream);
            fflush(stream);
        }
    }
}

// ---------------------------------------------------------------------------
// Initialisation
// ---------------------------------------------------------------------------

/// The data directory for a path given to espeak_Initialize: C looks for
/// `<path>/espeak-ng-data`, then takes `path` itself. NULL means
/// ESPEAK_DATA_PATH, then the bundled data (or the usual search without it).
fn resolve_data_dir(path: Option<&Path>) -> PathBuf {
    if let Some(p) = path {
        let nested = p.join("espeak-ng-data");
        if nested.join("phontab").exists() {
            return nested;
        }
        return p.to_path_buf();
    }
    if let Some(env) = std::env::var_os("ESPEAK_DATA_PATH").filter(|v| !v.is_empty()) {
        return resolve_data_dir(Some(Path::new(&env)));
    }
    #[cfg(feature = "bundled-data")]
    {
        espeak_ng::vfs::bundled_data_dir().to_path_buf()
    }
    #[cfg(not(feature = "bundled-data"))]
    {
        PathBuf::from(espeak_ng::translate::default_data_dir())
    }
}

fn initialize() -> c_uint {
    let path = lock(&INIT_PATH).clone();
    let dir = resolve_data_dir(path.as_deref());
    let engine = match EspeakNg::with_data_dir(espeak_ng::translate::normalize_voice_tag("en").as_str(), &dir) {
        Ok(e) => e,
        Err(e) => return status_of(&e),
    };
    if !dir.join("phontab").exists() && !espeak_ng_vfs_has(&dir) {
        return ENS_NOT_INITIALIZED;
    }
    *lock(&ENGINE) = Some(engine);
    let mut c = lock(&CONFIG);
    c.data_dir = dir;
    c.params = DEFAULT_PARAMS;
    c.initialized = true;
    drop(c);
    if let Some(v) = all_voices().iter().find(|v| v.language == "en") {
        lock(&STATICS).current = Some(record(v));
    }
    ENS_OK
}

/// Whether the data directory is served from memory (the bundled data).
fn espeak_ng_vfs_has(dir: &Path) -> bool {
    #[cfg(feature = "bundled-data")]
    {
        dir == espeak_ng::vfs::bundled_data_dir()
    }
    #[cfg(not(feature = "bundled-data"))]
    {
        let _ = dir;
        false
    }
}

fn initialize_output(mode: c_int, buf_ms: c_int) -> c_uint {
    {
        let mut c = lock(&CONFIG);
        c.synchronous = mode & ENOUTPUT_MODE_SYNCHRONOUS != 0;
        c.playback = mode & ENOUTPUT_MODE_SPEAK_AUDIO != 0;
        c.buf_ms = if buf_ms <= 0 { 60 } else { buf_ms };
    }
    if mode & ENOUTPUT_MODE_SYNCHRONOUS == 0 {
        start_worker();
    }
    if mode & ENOUTPUT_MODE_SPEAK_AUDIO != 0 {
        ENS_AUDIO_ERROR
    } else {
        ENS_OK
    }
}

fn initialized() -> bool {
    lock(&CONFIG).initialized
}

fn guard<T>(fallback: T, f: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(fallback)
}

unsafe fn opt_str(p: *const c_char) -> Option<String> {
    (!p.is_null()).then(|| CStr::from_ptr(p).to_string_lossy().into_owned())
}

unsafe fn wide_list(p: *const wchar_t) -> Option<Vec<char>> {
    if p.is_null() {
        return None;
    }
    let t = decode(p as *const c_void, CHARS_WCHAR);
    Some(t.chars)
}

// ---------------------------------------------------------------------------
// espeak_ng.h
// ---------------------------------------------------------------------------

#[no_mangle]
pub unsafe extern "C" fn espeak_ng_InitializePath(path: *const c_char) {
    guard((), || *lock(&INIT_PATH) = opt_str(path).map(PathBuf::from));
}

#[no_mangle]
pub unsafe extern "C" fn espeak_ng_Initialize(context: *mut espeak_ng_ERROR_CONTEXT) -> c_uint {
    guard(ENS_NOT_INITIALIZED, || {
        if !context.is_null() {
            *context = std::ptr::null_mut();
        }
        initialize()
    })
}

#[no_mangle]
pub extern "C" fn espeak_ng_InitializeOutput(output_mode: c_int, buffer_length: c_int, _device: *const c_char) -> c_uint {
    guard(ENS_AUDIO_ERROR, || initialize_output(output_mode, buffer_length))
}

#[no_mangle]
pub extern "C" fn espeak_ng_GetSampleRate() -> c_int {
    SAMPLE_RATE
}

#[no_mangle]
pub extern "C" fn espeak_ng_SetParameter(param: c_int, value: c_int, relative: c_int) -> c_uint {
    guard(ENS_NOT_INITIALIZED, || {
        if !initialized() {
            return ENS_NOT_INITIALIZED;
        }
        // C: a relative value is a percentage of the default, for rate,
        // volume, pitch and range; the others take it as absolute.
        let i = param as usize;
        let value = match DEFAULT_PARAMS.get(i) {
            Some(&d) if relative != 0 && (1..5).contains(&i) => d + d * value / 100,
            _ => value,
        };
        if let Some(slot) = lock(&CONFIG).params.get_mut(i) {
            *slot = value;
        }
        if parameter(param).is_none() {
            return ENS_OK; // accepted and remembered, as C does for its internal ones
        }
        submit(Job::Parameter(param, value, false))
    })
}

#[no_mangle]
pub extern "C" fn espeak_ng_SetPhonemeEvents(_enable: c_int, _ipa: c_int) -> c_uint {
    ENS_OK
}

#[no_mangle]
pub unsafe extern "C" fn espeak_ng_SetPunctuationList(punctlist: *const wchar_t) -> c_uint {
    guard(ENS_NOT_INITIALIZED, || {
        if !initialized() {
            return ENS_NOT_INITIALIZED;
        }
        submit(Job::Punctuation(wide_list(punctlist)))
    })
}

#[no_mangle]
pub unsafe extern "C" fn espeak_ng_SetVoiceByName(name: *const c_char) -> c_uint {
    guard(ENS_VOICE_NOT_FOUND, || match opt_str(name) {
        _ if !initialized() => ENS_NOT_INITIALIZED,
        Some(n) if !n.is_empty() => {
            // C checks the name before queueing it, so an unknown voice is
            // reported to the caller even in asynchronous mode.
            if lock(&CONFIG).synchronous {
                submit(Job::VoiceByName(n))
            } else if select_voices(&VoiceQuery { name: Some(n.split('+').next().unwrap_or(&n).to_string()), language: Some(n.split('+').next().unwrap_or(&n).to_string()), gender: 0, age: 0, variant: 0 }).is_empty() {
                ENS_VOICE_NOT_FOUND
            } else {
                submit(Job::VoiceByName(n))
            }
        }
        _ => ENS_VOICE_NOT_FOUND,
    })
}

#[no_mangle]
pub unsafe extern "C" fn espeak_ng_SetVoiceByFile(filename: *const c_char) -> c_uint {
    guard(ENS_VOICE_NOT_FOUND, || {
        if !initialized() {
            return ENS_NOT_INITIALIZED;
        }
        let Some(path) = opt_str(filename) else { return ENS_VOICE_NOT_FOUND };
        match espeak_ng::voices::load_voice_file(Path::new(&path)) {
            Some(v) => with_engine(|e| {
                e.set_voice(&v.language);
                remember_voice(&v);
                ENS_OK
            }),
            None => ENS_VOICE_NOT_FOUND,
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn espeak_ng_SetVoiceByProperties(voice_selector: *mut espeak_VOICE) -> c_uint {
    guard(ENS_VOICE_NOT_FOUND, || {
        if !initialized() {
            return ENS_NOT_INITIALIZED;
        }
        let Some(q) = query(voice_selector) else { return ENS_VOICE_NOT_FOUND };
        if select_voices(&q).is_empty() {
            return ENS_VOICE_NOT_FOUND;
        }
        submit(Job::VoiceByProperties(q))
    })
}

#[allow(clippy::too_many_arguments)] // espeak_Synth's own parameters
unsafe fn queue_synth(
    text: *const c_void,
    position: c_uint,
    position_type: c_int,
    end_position: c_uint,
    flags: c_uint,
    mark: Option<String>,
    unique_identifier: *mut c_uint,
    user_data: *mut c_void,
) -> c_uint {
    if !initialized() {
        return ENS_NOT_INITIALIZED;
    }
    let (uid, synchronous) = {
        let mut c = lock(&CONFIG);
        c.uid = c.uid.wrapping_add(1).max(1);
        (c.uid, c.synchronous)
    };
    // As in C, only queued (asynchronous) messages get an identifier.
    if !unique_identifier.is_null() && !synchronous {
        *unique_identifier = uid;
    }
    submit(Job::Synth(SynthJob {
        text: decode(text, flags),
        position,
        position_type,
        end_position,
        flags,
        mark,
        uid,
        user_data: user_data as usize,
    }))
}

#[no_mangle]
pub unsafe extern "C" fn espeak_ng_Synthesize(
    text: *const c_void,
    _size: usize,
    position: c_uint,
    position_type: c_int,
    end_position: c_uint,
    flags: c_uint,
    unique_identifier: *mut c_uint,
    user_data: *mut c_void,
) -> c_uint {
    guard(ENS_NOT_SUPPORTED, || {
        queue_synth(text, position, position_type, end_position, flags, None, unique_identifier, user_data)
    })
}

#[no_mangle]
pub unsafe extern "C" fn espeak_ng_SynthesizeMark(
    text: *const c_void,
    _size: usize,
    index_mark: *const c_char,
    end_position: c_uint,
    flags: c_uint,
    unique_identifier: *mut c_uint,
    user_data: *mut c_void,
) -> c_uint {
    guard(ENS_NOT_SUPPORTED, || {
        let mark = opt_str(index_mark).unwrap_or_default();
        queue_synth(text, 0, POS_CHARACTER, end_position, flags | FLAG_SSML, Some(mark), unique_identifier, user_data)
    })
}

fn speak_markup(markup: String) -> c_uint {
    if !initialized() {
        return ENS_NOT_INITIALIZED;
    }
    let chars: Vec<char> = markup.chars().collect();
    let units = vec![1; chars.len()];
    submit(Job::Synth(SynthJob {
        text: Text { chars, units, unit_size: 1 },
        position: 0,
        position_type: POS_CHARACTER,
        end_position: 0,
        flags: FLAG_SSML | CHARS_UTF8,
        mark: None,
        uid: 0,
        user_data: 0,
    }))
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn speak_char(c: char) -> c_uint {
    speak_markup(format!(
        "<speak><say-as interpret-as=\"characters\">{}</say-as></speak>",
        escape(&c.to_string())
    ))
}

#[no_mangle]
pub unsafe extern "C" fn espeak_ng_SpeakKeyName(key_name: *const c_char) -> c_uint {
    guard(ENS_NOT_SUPPORTED, || {
        let name = opt_str(key_name).unwrap_or_default();
        let mut chars = name.chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) => speak_char(c),
            _ => speak_markup(format!("<speak>{}</speak>", escape(&name))),
        }
    })
}

#[no_mangle]
pub extern "C" fn espeak_ng_SpeakCharacter(character: wchar_t) -> c_uint {
    guard(ENS_NOT_SUPPORTED, || speak_char(char::from_u32(character as u32).unwrap_or('\u{fffd}')))
}

#[no_mangle]
pub extern "C" fn espeak_ng_Cancel() -> c_uint {
    guard(ENS_OK, || {
        let w = worker();
        let pending: Vec<Job> = {
            let mut q = lock(&w.queue);
            q.jobs.drain(..).collect()
        };
        w.cancel.store(true, Ordering::SeqCst);
        if !in_callback() {
            let mut q = lock(&w.queue);
            while q.busy {
                q = w.changed.wait(q).unwrap_or_else(|e| e.into_inner());
            }
        }
        if let Some(cb) = lock(&CONFIG).callback {
            for job in pending {
                if let Job::Synth(s) = job {
                    deliver_terminated(cb, s.uid, s.user_data, 0, SAMPLE_RATE as u32);
                }
            }
        }
        if !in_callback() {
            w.cancel.store(false, Ordering::SeqCst);
        }
        ENS_OK
    })
}

#[no_mangle]
pub extern "C" fn espeak_ng_Synchronize() -> c_uint {
    guard(ENS_OK, || {
        if in_callback() {
            return ENS_OK;
        }
        let w = worker();
        let mut q = lock(&w.queue);
        while q.busy || !q.jobs.is_empty() {
            q = w.changed.wait(q).unwrap_or_else(|e| e.into_inner());
        }
        ENS_OK
    })
}

#[no_mangle]
pub extern "C" fn espeak_ng_Terminate() -> c_uint {
    guard(ENS_OK, || {
        stop_worker();
        *lock(&ENGINE) = None;
        let mut c = lock(&CONFIG);
        let callback = c.callback;
        *c = Config::new();
        c.callback = callback;
        ENS_OK
    })
}

#[no_mangle]
pub unsafe extern "C" fn espeak_ng_ClearErrorContext(context: *mut espeak_ng_ERROR_CONTEXT) {
    if !context.is_null() {
        *context = std::ptr::null_mut();
    }
}

fn status_message(status: c_uint) -> String {
    let m = match status {
        ENS_OK => "Success",
        ENS_COMPILE_ERROR => "Compile error",
        ENS_VERSION_MISMATCH => "Wrong version of espeak-ng-data",
        ENS_FIFO_BUFFER_FULL => "The FIFO buffer is full",
        ENS_NOT_INITIALIZED => "The espeak-ng library has not been initialized",
        ENS_AUDIO_ERROR => "Cannot initialize the audio device",
        ENS_VOICE_NOT_FOUND => "The specified espeak-ng voice does not exist",
        ENS_MBROLA_NOT_FOUND => "Could not load the mbrola.dll file",
        ENS_MBROLA_VOICE_NOT_FOUND => "Could not load the specified mbrola voice file",
        ENS_EVENT_BUFFER_FULL => "The event buffer is full",
        ENS_NOT_SUPPORTED => "The requested functionality has not been built into espeak-ng",
        ENS_UNSUPPORTED_PHON_FORMAT => "The phoneme file is not in a supported format",
        ENS_NO_SPECT_FRAMES => "The spectral file does not contain any frame data",
        ENS_EMPTY_PHONEME_MANIFEST => "The phoneme manifest file does not contain any phonemes",
        ENS_SPEECH_STOPPED => "The speech playback was stopped",
        ENS_UNKNOWN_PHONEME_FEATURE => "The phoneme feature is not recognised",
        ENS_UNKNOWN_TEXT_ENCODING => "The text encoding is not supported",
        s if s < 256 => return std::io::Error::from_raw_os_error(s as i32).to_string(),
        _ => return format!("Unspecified error 0x{status:x}"),
    };
    m.to_string()
}

#[no_mangle]
pub unsafe extern "C" fn espeak_ng_GetStatusCodeMessage(status: c_uint, buffer: *mut c_char, length: usize) {
    guard((), || {
        if buffer.is_null() || length == 0 {
            return;
        }
        let msg = status_message(status);
        let n = msg.len().min(length - 1);
        std::ptr::copy_nonoverlapping(msg.as_ptr().cast::<c_char>(), buffer, n);
        *buffer.add(n) = 0;
    })
}

#[no_mangle]
pub unsafe extern "C" fn espeak_ng_PrintStatusCodeMessage(status: c_uint, out: *mut FILE, _context: espeak_ng_ERROR_CONTEXT) {
    guard((), || write_stream(out, &format!("Error: {}.\n", status_message(status)), true));
}

macro_rules! not_supported {
    ($($name:ident($($arg:ident: $ty:ty),*);)*) => {$(
        #[no_mangle]
        pub extern "C" fn $name($(_: $ty),*) -> c_uint {
            ENS_NOT_SUPPORTED
        }
    )*};
}

not_supported! {
    espeak_ng_CompileDictionary(dsource: *const c_char, dict_name: *const c_char, log: *mut FILE, flags: c_int, context: *mut espeak_ng_ERROR_CONTEXT);
    espeak_ng_CompileMbrolaVoice(path: *const c_char, log: *mut FILE, context: *mut espeak_ng_ERROR_CONTEXT);
    espeak_ng_CompilePhonemeData(rate: std::ffi::c_long, log: *mut FILE, context: *mut espeak_ng_ERROR_CONTEXT);
    espeak_ng_CompileIntonation(log: *mut FILE, context: *mut espeak_ng_ERROR_CONTEXT);
    espeak_ng_CompileIntonationPath(source: *const c_char, dest: *const c_char, log: *mut FILE, context: *mut espeak_ng_ERROR_CONTEXT);
    espeak_ng_CompilePhonemeDataPath(rate: std::ffi::c_long, source: *const c_char, dest: *const c_char, log: *mut FILE, context: *mut espeak_ng_ERROR_CONTEXT);
    espeak_ng_SetOutputHooks(hooks: *mut c_void);
    espeak_ng_SetConstF0(f0: c_int);
}

#[no_mangle]
pub extern "C" fn espeak_ng_SetRandSeed(seed: std::ffi::c_long) -> c_uint {
    guard(ENS_OK, || {
        with_engine(|e| {
            e.set_rand_seed(seed as u32);
            ENS_OK
        })
    })
}

// ---------------------------------------------------------------------------
// speak_lib.h
// ---------------------------------------------------------------------------

#[no_mangle]
pub unsafe extern "C" fn espeak_Initialize(output: c_int, buflength: c_int, path: *const c_char, options: c_int) -> c_int {
    guard(EE_INTERNAL_ERROR, || {
        let _ = options;
        espeak_ng_InitializePath(path);
        if initialize() != ENS_OK {
            return EE_INTERNAL_ERROR;
        }
        let mode = match output {
            AUDIO_OUTPUT_PLAYBACK => ENOUTPUT_MODE_SPEAK_AUDIO,
            AUDIO_OUTPUT_RETRIEVAL => 0,
            AUDIO_OUTPUT_SYNCHRONOUS => ENOUTPUT_MODE_SYNCHRONOUS,
            AUDIO_OUTPUT_SYNCH_PLAYBACK => ENOUTPUT_MODE_SYNCHRONOUS | ENOUTPUT_MODE_SPEAK_AUDIO,
            _ => ENOUTPUT_MODE_SYNCHRONOUS,
        };
        // Playback modes still initialise, so phoneme translation works;
        // synthesis then reports the missing audio device.
        let _ = initialize_output(mode, buflength);
        SAMPLE_RATE
    })
}

#[no_mangle]
pub extern "C" fn espeak_SetSynthCallback(callback: Option<t_espeak_callback>) {
    guard((), || lock(&CONFIG).callback = callback);
}

#[no_mangle]
pub extern "C" fn espeak_SetUriCallback(callback: Option<t_uri_callback>) {
    guard((), || lock(&CONFIG).uri_callback = callback);
}

#[no_mangle]
pub extern "C" fn espeak_SetPhonemeCallback(callback: Option<t_phoneme_callback>) {
    guard((), || lock(&CONFIG).phoneme_callback = callback);
}

#[no_mangle]
pub unsafe extern "C" fn espeak_Synth(
    text: *const c_void,
    size: usize,
    position: c_uint,
    position_type: c_int,
    end_position: c_uint,
    flags: c_uint,
    unique_identifier: *mut c_uint,
    user_data: *mut c_void,
) -> c_int {
    ee(espeak_ng_Synthesize(text, size, position, position_type, end_position, flags, unique_identifier, user_data))
}

#[no_mangle]
pub unsafe extern "C" fn espeak_Synth_Mark(
    text: *const c_void,
    size: usize,
    index_mark: *const c_char,
    end_position: c_uint,
    flags: c_uint,
    unique_identifier: *mut c_uint,
    user_data: *mut c_void,
) -> c_int {
    ee(espeak_ng_SynthesizeMark(text, size, index_mark, end_position, flags, unique_identifier, user_data))
}

#[no_mangle]
pub unsafe extern "C" fn espeak_Key(key_name: *const c_char) -> c_int {
    ee(espeak_ng_SpeakKeyName(key_name))
}

#[no_mangle]
pub extern "C" fn espeak_Char(character: wchar_t) -> c_int {
    ee(espeak_ng_SpeakCharacter(character))
}

#[no_mangle]
pub extern "C" fn espeak_SetParameter(parameter: c_int, value: c_int, relative: c_int) -> c_int {
    ee(espeak_ng_SetParameter(parameter, value, relative))
}

#[no_mangle]
pub extern "C" fn espeak_GetParameter(parameter: c_int, current: c_int) -> c_int {
    guard(0, || {
        let i = parameter as usize;
        if current != 0 {
            lock(&CONFIG).params.get(i).copied().unwrap_or(0)
        } else {
            DEFAULT_PARAMS.get(i).copied().unwrap_or(0)
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn espeak_SetPunctuationList(punctlist: *const wchar_t) -> c_int {
    ee(espeak_ng_SetPunctuationList(punctlist))
}

#[no_mangle]
pub extern "C" fn espeak_SetPhonemeTrace(phonememode: c_int, stream: *mut FILE) {
    guard((), || {
        let mut c = lock(&CONFIG);
        c.trace_mode = phonememode;
        c.trace_stream = stream as usize;
    });
}

#[no_mangle]
pub unsafe extern "C" fn espeak_TextToPhonemes(textptr: *mut *const c_void, textmode: c_int, phonememode: c_int) -> *const c_char {
    guard(std::ptr::null(), || {
        if textptr.is_null() || (*textptr).is_null() {
            return std::ptr::null();
        }
        let text = decode(*textptr, textmode as c_uint);
        let end = clause_end(&text.chars, 0);
        // Advance past the clause and the spaces after it, in source units.
        let mut consumed = end;
        while consumed < text.chars.len() && text.chars[consumed].is_whitespace() {
            consumed += 1;
        }
        let units: usize = text.units[..consumed].iter().sum();
        *textptr = if consumed >= text.chars.len() {
            std::ptr::null()
        } else {
            (*textptr as *const u8).add(units * text.unit_size) as *const c_void
        };

        let mode = phonememode as u32;
        let ch = char::from_u32((mode >> 8) & 0xffff).filter(|&c| c != '\0');
        let format = PhonemeFormat {
            ipa: mode & 0x02 != 0,
            separator: if mode & 0x80 == 0 { ch } else { None },
            tie: if mode & 0x80 != 0 { ch.or(Some('\u{361}')) } else { None },
        };
        let clause = text.string(0, end);
        let guard_engine = lock(&ENGINE);
        let Some(engine) = guard_engine.as_ref() else { return std::ptr::null() };
        let phonemes = engine.text_to_phonemes_formatted(&clause, format).unwrap_or_default();
        drop(guard_engine);
        let joined = phonemes.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ");
        let mut s = lock(&STATICS);
        s.phonemes.insert(CString::new(joined.replace('\0', "")).unwrap_or_default()).as_ptr()
    })
}

#[no_mangle]
pub unsafe extern "C" fn espeak_CompileDictionary(_path: *const c_char, log: *mut FILE, _flags: c_int) {
    guard((), || write_stream(log, "espeak_CompileDictionary is not supported by espeak-ng-rs\n", true));
}

#[no_mangle]
pub unsafe extern "C" fn espeak_ListVoices(voice_spec: *mut espeak_VOICE) -> *mut *const espeak_VOICE {
    guard(std::ptr::null_mut(), || {
        let voices = match query(voice_spec) {
            Some(q) if q.language.is_some() || q.name.is_some() || q.gender != 0 => select_voices(&q),
            _ => {
                let mut all = all_voices();
                all.sort_by(|a, b| a.language.cmp(&b.language).then_with(|| a.name.cmp(&b.name)));
                all
            }
        };
        let mut s = lock(&STATICS);
        s.voices = voices.iter().map(record).collect();
        s.voice_ptrs = s.voices.iter().map(|r| &*r.voice as *const espeak_VOICE).collect();
        s.voice_ptrs.push(std::ptr::null());
        s.voice_ptrs.as_mut_ptr()
    })
}

#[no_mangle]
pub unsafe extern "C" fn espeak_SetVoiceByFile(filename: *const c_char) -> c_int {
    ee(espeak_ng_SetVoiceByFile(filename))
}

#[no_mangle]
pub unsafe extern "C" fn espeak_SetVoiceByName(name: *const c_char) -> c_int {
    ee(espeak_ng_SetVoiceByName(name))
}

#[no_mangle]
pub unsafe extern "C" fn espeak_SetVoiceByProperties(voice_spec: *mut espeak_VOICE) -> c_int {
    ee(espeak_ng_SetVoiceByProperties(voice_spec))
}

#[no_mangle]
pub extern "C" fn espeak_GetCurrentVoice() -> *mut espeak_VOICE {
    guard(std::ptr::null_mut(), || {
        let mut s = lock(&STATICS);
        s.current.as_mut().map_or(std::ptr::null_mut(), |r| &mut *r.voice as *mut espeak_VOICE)
    })
}

#[no_mangle]
pub extern "C" fn espeak_Cancel() -> c_int {
    ee(espeak_ng_Cancel())
}

#[no_mangle]
pub extern "C" fn espeak_IsPlaying() -> c_int {
    guard(0, || {
        let q = lock(&worker().queue);
        c_int::from(q.busy || !q.jobs.is_empty())
    })
}

#[no_mangle]
pub extern "C" fn espeak_Synchronize() -> c_int {
    ee(espeak_ng_Synchronize())
}

#[no_mangle]
pub extern "C" fn espeak_Terminate() -> c_int {
    ee(espeak_ng_Terminate())
}

#[no_mangle]
pub unsafe extern "C" fn espeak_Info(path_data: *mut *const c_char) -> *const c_char {
    guard(std::ptr::null(), || {
        let dir = lock(&CONFIG).data_dir.clone();
        let dir = if dir.as_os_str().is_empty() { resolve_data_dir(lock(&INIT_PATH).as_deref()) } else { dir };
        let mut s = lock(&STATICS);
        let data_path = s.data_path.insert(CString::new(dir.to_string_lossy().into_owned()).unwrap_or_default()).as_ptr();
        if !path_data.is_null() {
            *path_data = data_path;
        }
        let version = format!("1.53.0-dev espeak-ng-rs-{}", env!("CARGO_PKG_VERSION"));
        s.info.insert(CString::new(version).unwrap_or_default()).as_ptr()
    })
}
