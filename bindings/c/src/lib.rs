//! C ABI for espeak-ng-rs.
//!
//! Every function is prefixed `espeak_rs_` so the library can be linked next
//! to the C `libespeak-ng` without clashing. The header is
//! `include/espeak_ng_rs.h`; keep the two in step.
//!
//! Conventions:
//!
//! - Functions that can fail return an [`EspeakRsStatus`] (or `NULL`); the
//!   message is then available from [`espeak_rs_last_error`] on the same
//!   thread until the next failing call.
//! - Strings are UTF-8 and NUL-terminated. Text offsets are byte offsets.
//! - Everything the library allocates is released with the matching
//!   `espeak_rs_*_free` function, never `free()`.
//! - An engine may be used from any thread, but not from two at once.
//! - No call unwinds into C: a panic is caught and reported as
//!   [`EspeakRsStatus::Panic`].

#![allow(clippy::missing_safety_doc)]

use std::cell::RefCell;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::ptr;

use espeak_ng::{EspeakNg, Parameter};

/// The result of a call.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EspeakRsStatus {
    Ok = 0,
    /// A required pointer was `NULL`, a string was not UTF-8, or a value was
    /// out of range.
    InvalidArgument = 1,
    /// The requested voice or language has no data.
    VoiceNotFound = 2,
    /// The data directory does not exist or is incomplete.
    DataPath = 3,
    /// Reading a data file failed.
    Io = 4,
    /// A data file is corrupt.
    InvalidData = 5,
    /// Any other engine error.
    Other = 6,
    /// The library panicked; this is a bug, please report it.
    Panic = 7,
    /// The streaming callback asked to stop.
    Stopped = 8,
}

/// Speech parameters, numbered as C's `espeak_PARAMETER`.
pub const ESPEAK_RS_RATE: c_int = 1;
pub const ESPEAK_RS_VOLUME: c_int = 2;
pub const ESPEAK_RS_PITCH: c_int = 3;
pub const ESPEAK_RS_RANGE: c_int = 4;
pub const ESPEAK_RS_PUNCTUATION: c_int = 5;
pub const ESPEAK_RS_CAPITALS: c_int = 6;
pub const ESPEAK_RS_WORDGAP: c_int = 7;
pub const ESPEAK_RS_SSML_BREAK_MUL: c_int = 10;

fn parameter(p: c_int) -> Option<Parameter> {
    Some(match p {
        ESPEAK_RS_RATE => Parameter::Rate,
        ESPEAK_RS_VOLUME => Parameter::Volume,
        ESPEAK_RS_PITCH => Parameter::Pitch,
        ESPEAK_RS_RANGE => Parameter::Range,
        ESPEAK_RS_PUNCTUATION => Parameter::Punctuation,
        ESPEAK_RS_CAPITALS => Parameter::Capitals,
        ESPEAK_RS_WORDGAP => Parameter::WordGap,
        ESPEAK_RS_SSML_BREAK_MUL => Parameter::SsmlBreak,
        _ => return None,
    })
}

/// An engine: a voice, its parameters and its data directory.
pub struct EspeakRsEngine {
    inner: EspeakNg,
}

/// One spoken word: its source span and where it falls in the audio.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct EspeakRsWordEvent {
    /// Index of the word within the utterance.
    pub index: u32,
    /// Byte offset of the word in the input text.
    pub byte_offset: usize,
    /// Length of the word in bytes.
    pub byte_len: usize,
    /// First sample of the word.
    pub start_sample: usize,
    /// First sample after the word.
    pub end_sample: usize,
    pub start_ms: u32,
    pub end_ms: u32,
}

/// One installed voice.
#[repr(C)]
pub struct EspeakRsVoice {
    /// Display name, e.g. `English (America)`.
    pub name: *mut c_char,
    /// Language tag to pass to `espeak_rs_engine_new`, e.g. `en-us`.
    pub language: *mut c_char,
    /// Path of the definition below `lang/`, e.g. `gmw/en-US`.
    pub identifier: *mut c_char,
    /// `'M'`, `'F'` or `0` when unspecified.
    pub gender: c_char,
    /// Age in years, `0` when unspecified.
    pub age: u8,
}

/// Called with each chunk of audio as it is rendered. Return non-zero to stop.
pub type EspeakRsChunkCallback = Option<
    unsafe extern "C" fn(samples: *const i16, len: usize, is_final: c_int, user: *mut c_void) -> c_int,
>;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

thread_local! {
    static LAST_ERROR: RefCell<CString> = RefCell::new(CString::default());
}

fn set_error(msg: impl Into<String>) {
    let msg = CString::new(msg.into().replace('\0', " ")).unwrap_or_default();
    LAST_ERROR.with(|e| *e.borrow_mut() = msg);
}

fn status_of(e: &espeak_ng::Error) -> EspeakRsStatus {
    use espeak_ng::Error as E;
    match e {
        E::VoiceNotFound(_) | E::MbrolaVoiceNotFound => EspeakRsStatus::VoiceNotFound,
        E::DataPath(_) => EspeakRsStatus::DataPath,
        E::Io(_) => EspeakRsStatus::Io,
        E::InvalidData(_) | E::VersionMismatch { .. } | E::CompileError => EspeakRsStatus::InvalidData,
        _ => EspeakRsStatus::Other,
    }
}

fn fail(e: espeak_ng::Error) -> EspeakRsStatus {
    set_error(e.to_string());
    status_of(&e)
}

fn invalid(msg: &str) -> EspeakRsStatus {
    set_error(msg);
    EspeakRsStatus::InvalidArgument
}

/// Run `f`, turning a panic into [`EspeakRsStatus::Panic`].
fn guard(f: impl FnOnce() -> EspeakRsStatus) -> EspeakRsStatus {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| {
        set_error("espeak-ng-rs panicked; this is a bug");
        EspeakRsStatus::Panic
    })
}

/// Run `f`, turning a panic into `fallback`.
fn guard_or<T>(fallback: T, f: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| {
        set_error("espeak-ng-rs panicked; this is a bug");
        fallback
    })
}

unsafe fn str_arg<'a>(p: *const c_char, what: &str) -> Result<&'a str, EspeakRsStatus> {
    if p.is_null() {
        return Err(invalid(&format!("{what} is NULL")));
    }
    CStr::from_ptr(p)
        .to_str()
        .map_err(|_| invalid(&format!("{what} is not valid UTF-8")))
}

fn c_string(s: &str) -> *mut c_char {
    CString::new(s.replace('\0', " ")).unwrap_or_default().into_raw()
}

/// Hand a vector to C, which gives it back to the matching `_free`.
fn leak<T>(v: Vec<T>) -> (*mut T, usize) {
    let boxed = v.into_boxed_slice();
    let len = boxed.len();
    (Box::into_raw(boxed).cast::<T>(), len)
}

unsafe fn unleak<T>(p: *mut T, len: usize) -> Option<Box<[T]>> {
    (!p.is_null()).then(|| Box::from_raw(ptr::slice_from_raw_parts_mut(p, len)))
}

/// The data directory a `NULL` argument means: the bundled data when built
/// with it, otherwise the usual search (`ESPEAK_DATA_PATH`, next to the
/// executable, `./espeak-ng-data`, the system install).
fn default_data_dir() -> PathBuf {
    #[cfg(feature = "bundled-data")]
    {
        espeak_ng::vfs::bundled_data_dir().to_path_buf()
    }
    #[cfg(not(feature = "bundled-data"))]
    {
        PathBuf::from(espeak_ng::translate::default_data_dir())
    }
}

unsafe fn data_dir_arg(p: *const c_char) -> Result<PathBuf, EspeakRsStatus> {
    if p.is_null() {
        Ok(default_data_dir())
    } else {
        str_arg(p, "data_dir").map(PathBuf::from)
    }
}

// ---------------------------------------------------------------------------
// Library
// ---------------------------------------------------------------------------

/// The library version, e.g. `0.4.0`. Static; do not free.
#[no_mangle]
pub extern "C" fn espeak_rs_version() -> *const c_char {
    concat!(env!("CARGO_PKG_VERSION"), "\0").as_ptr().cast()
}

/// The message of the last failed call on this thread (empty if none).
/// Valid until the next failing call on this thread; do not free.
#[no_mangle]
pub extern "C" fn espeak_rs_last_error() -> *const c_char {
    LAST_ERROR.with(|e| e.borrow().as_ptr())
}

/// Whether the library was built with the bundled data (`1`) or not (`0`).
#[no_mangle]
pub extern "C" fn espeak_rs_has_bundled_data() -> c_int {
    c_int::from(cfg!(feature = "bundled-data"))
}

/// Serve `bytes` as the data file at `path`, from memory, ahead of the disk.
/// The bytes are copied. Use it to supply data where there is no filesystem,
/// then pass the directory the files were added under as `data_dir`.
#[no_mangle]
pub unsafe extern "C" fn espeak_rs_add_data_file(
    path: *const c_char,
    bytes: *const u8,
    len: usize,
) -> EspeakRsStatus {
    guard(|| {
        let path = match str_arg(path, "path") {
            Ok(p) => p,
            Err(s) => return s,
        };
        if bytes.is_null() && len != 0 {
            return invalid("bytes is NULL");
        }
        let data = if len == 0 {
            Vec::new()
        } else {
            std::slice::from_raw_parts(bytes, len).to_vec()
        };
        espeak_ng::vfs::add_file(path, data);
        EspeakRsStatus::Ok
    })
}

// ---------------------------------------------------------------------------
// Engine
// ---------------------------------------------------------------------------

/// Create an engine for `lang` (e.g. `en`, `en-us`, `de`, `en+f3`).
/// `data_dir` may be `NULL` for the default. Returns `NULL` on failure.
#[no_mangle]
pub unsafe extern "C" fn espeak_rs_engine_new(
    lang: *const c_char,
    data_dir: *const c_char,
) -> *mut EspeakRsEngine {
    guard_or(ptr::null_mut(), || {
        let (Ok(lang), Ok(dir)) = (str_arg(lang, "lang"), data_dir_arg(data_dir)) else {
            return ptr::null_mut();
        };
        match EspeakNg::with_data_dir(lang, &dir) {
            Ok(inner) => Box::into_raw(Box::new(EspeakRsEngine { inner })),
            Err(e) => {
                fail(e);
                ptr::null_mut()
            }
        }
    })
}

/// Destroy an engine. `NULL` is ignored.
#[no_mangle]
pub unsafe extern "C" fn espeak_rs_engine_free(engine: *mut EspeakRsEngine) {
    if !engine.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| drop(Box::from_raw(engine))));
    }
}

macro_rules! engine {
    ($p:expr) => {
        match $p.as_ref() {
            Some(e) => e,
            None => return invalid("engine is NULL"),
        }
    };
    (mut $p:expr) => {
        match $p.as_mut() {
            Some(e) => e,
            None => return invalid("engine is NULL"),
        }
    };
}

macro_rules! out {
    ($p:expr, $v:expr) => {
        if !$p.is_null() {
            *$p = $v;
        }
    };
}

/// Switch the engine to another voice.
#[no_mangle]
pub unsafe extern "C" fn espeak_rs_set_voice(
    engine: *mut EspeakRsEngine,
    lang: *const c_char,
) -> EspeakRsStatus {
    guard(|| {
        let e = engine!(mut engine);
        match str_arg(lang, "lang") {
            Ok(lang) => {
                e.inner.set_voice(lang);
                EspeakRsStatus::Ok
            }
            Err(s) => s,
        }
    })
}

/// Set a parameter (`ESPEAK_RS_RATE`, …) to `value`.
#[no_mangle]
pub unsafe extern "C" fn espeak_rs_set_parameter(
    engine: *mut EspeakRsEngine,
    param: c_int,
    value: c_int,
) -> EspeakRsStatus {
    guard(|| {
        let e = engine!(mut engine);
        match parameter(param) {
            Some(p) => {
                e.inner.set_parameter(p, value);
                EspeakRsStatus::Ok
            }
            None => invalid("unknown parameter"),
        }
    })
}

/// Apply a named voice preset — `default`, `natural`, `clear`, `warm` or
/// `female` (see `espeak_ng::Preset`): a voice variant, rate, intonation and
/// word gap chosen together. `default` is eSpeak NG's own voice.
#[no_mangle]
pub unsafe extern "C" fn espeak_rs_set_preset(
    engine: *mut EspeakRsEngine,
    name: *const c_char,
) -> EspeakRsStatus {
    guard(|| {
        let e = engine!(mut engine);
        let name = match str_arg(name, "name") {
            Ok(n) => n,
            Err(s) => return s,
        };
        match espeak_ng::Preset::from_name(name) {
            Some(p) => {
                e.inner.apply_preset(p);
                EspeakRsStatus::Ok
            }
            None => invalid("unknown preset (default, natural, clear, warm, female)"),
        }
    })
}

/// The current value of a parameter, or `-1` for an unknown one or a `NULL`
/// engine.
#[no_mangle]
pub unsafe extern "C" fn espeak_rs_get_parameter(
    engine: *const EspeakRsEngine,
    param: c_int,
) -> c_int {
    guard_or(-1, || match (engine.as_ref(), parameter(param)) {
        (Some(e), Some(p)) => e.inner.get_parameter(p),
        _ => -1,
    })
}

/// The sample rate of the engine's audio, in Hz (`0` for a `NULL` engine).
#[no_mangle]
pub unsafe extern "C" fn espeak_rs_sample_rate(engine: *const EspeakRsEngine) -> u32 {
    engine.as_ref().map_or(0, |e| e.inner.sample_rate())
}

/// Translate `text` to IPA. Returns a string to release with
/// `espeak_rs_string_free`, or `NULL` on failure.
#[no_mangle]
pub unsafe extern "C" fn espeak_rs_text_to_phonemes(
    engine: *const EspeakRsEngine,
    text: *const c_char,
) -> *mut c_char {
    guard_or(ptr::null_mut(), || {
        let Some(e) = engine.as_ref() else {
            invalid("engine is NULL");
            return ptr::null_mut();
        };
        let Ok(text) = str_arg(text, "text") else {
            return ptr::null_mut();
        };
        match e.inner.text_to_phonemes(text) {
            Ok(ipa) => c_string(&ipa),
            Err(err) => {
                fail(err);
                ptr::null_mut()
            }
        }
    })
}

/// Synthesize `text` to 16-bit mono PCM. On success `*samples` holds
/// `*len` samples to release with `espeak_rs_samples_free`, and
/// `*sample_rate` the rate in Hz. Any out-pointer may be `NULL` except
/// `samples`/`len`.
#[no_mangle]
pub unsafe extern "C" fn espeak_rs_synth(
    engine: *const EspeakRsEngine,
    text: *const c_char,
    samples: *mut *mut i16,
    len: *mut usize,
    sample_rate: *mut u32,
) -> EspeakRsStatus {
    guard(|| {
        let e = engine!(engine);
        if samples.is_null() || len.is_null() {
            return invalid("samples and len must not be NULL");
        }
        let text = match str_arg(text, "text") {
            Ok(t) => t,
            Err(s) => return s,
        };
        match e.inner.synth(text) {
            Ok((pcm, rate)) => {
                let (p, n) = leak(pcm);
                *samples = p;
                *len = n;
                out!(sample_rate, rate);
                EspeakRsStatus::Ok
            }
            Err(err) => fail(err),
        }
    })
}

/// As `espeak_rs_synth`, also returning one event per spoken word in
/// `*events` (`*n_events` of them), to release with
/// `espeak_rs_word_events_free`.
#[no_mangle]
pub unsafe extern "C" fn espeak_rs_synth_with_word_events(
    engine: *const EspeakRsEngine,
    text: *const c_char,
    samples: *mut *mut i16,
    len: *mut usize,
    sample_rate: *mut u32,
    events: *mut *mut EspeakRsWordEvent,
    n_events: *mut usize,
) -> EspeakRsStatus {
    guard(|| {
        let e = engine!(engine);
        if samples.is_null() || len.is_null() || events.is_null() || n_events.is_null() {
            return invalid("samples, len, events and n_events must not be NULL");
        }
        let text = match str_arg(text, "text") {
            Ok(t) => t,
            Err(s) => return s,
        };
        match e.inner.synth_with_word_events(text) {
            Ok((pcm, rate, words)) => {
                let words = words
                    .iter()
                    .map(|w| EspeakRsWordEvent {
                        index: w.index,
                        byte_offset: w.byte_offset,
                        byte_len: w.byte_len,
                        start_sample: w.start_sample,
                        end_sample: w.end_sample,
                        start_ms: w.start_ms,
                        end_ms: w.end_ms,
                    })
                    .collect();
                let (p, n) = leak(pcm);
                *samples = p;
                *len = n;
                let (p, n) = leak(words);
                *events = p;
                *n_events = n;
                out!(sample_rate, rate);
                EspeakRsStatus::Ok
            }
            Err(err) => fail(err),
        }
    })
}

/// Synthesize `text`, calling `callback` with each chunk of audio as soon as
/// it is rendered (the chunks add up to what `espeak_rs_synth` returns). The
/// samples passed to the callback are only valid during the call. Returns
/// `ESPEAK_RS_STATUS_STOPPED` if the callback stopped it.
#[no_mangle]
pub unsafe extern "C" fn espeak_rs_synth_streaming(
    engine: *const EspeakRsEngine,
    text: *const c_char,
    callback: EspeakRsChunkCallback,
    user: *mut c_void,
) -> EspeakRsStatus {
    guard(|| {
        let e = engine!(engine);
        let Some(cb) = callback else {
            return invalid("callback is NULL");
        };
        let text = match str_arg(text, "text") {
            Ok(t) => t,
            Err(s) => return s,
        };
        let mut stopped = false;
        let r = e.inner.synth_streaming(text, |pcm, is_final| {
            stopped = cb(pcm.as_ptr(), pcm.len(), c_int::from(is_final), user) != 0;
            stopped
        });
        match r {
            Ok(_) if stopped => {
                set_error("stopped by the callback");
                EspeakRsStatus::Stopped
            }
            Ok(_) => EspeakRsStatus::Ok,
            Err(err) => fail(err),
        }
    })
}

// ---------------------------------------------------------------------------
// Voices
// ---------------------------------------------------------------------------

/// The voices installed under `data_dir` (`NULL` for the default), sorted by
/// language. Release with `espeak_rs_voices_free`.
#[no_mangle]
pub unsafe extern "C" fn espeak_rs_list_voices(
    data_dir: *const c_char,
    voices: *mut *mut EspeakRsVoice,
    n_voices: *mut usize,
) -> EspeakRsStatus {
    guard(|| {
        if voices.is_null() || n_voices.is_null() {
            return invalid("voices and n_voices must not be NULL");
        }
        let dir = match data_dir_arg(data_dir) {
            Ok(d) => d,
            Err(s) => return s,
        };
        let list: Vec<EspeakRsVoice> = espeak_ng::voices::list_voices(Path::new(&dir))
            .iter()
            .map(|v| EspeakRsVoice {
                name: c_string(&v.name),
                language: c_string(&v.language),
                identifier: c_string(&v.file),
                gender: match v.gender {
                    'M' | 'm' => b'M' as c_char,
                    'F' | 'f' => b'F' as c_char,
                    _ => 0,
                },
                age: v.age,
            })
            .collect();
        let (p, n) = leak(list);
        *voices = p;
        *n_voices = n;
        EspeakRsStatus::Ok
    })
}

// ---------------------------------------------------------------------------
// Freeing
// ---------------------------------------------------------------------------

/// Release a string returned by the library. `NULL` is ignored.
#[no_mangle]
pub unsafe extern "C" fn espeak_rs_string_free(s: *mut c_char) {
    if !s.is_null() {
        drop(CString::from_raw(s));
    }
}

/// Release samples returned by the library. `NULL` is ignored.
#[no_mangle]
pub unsafe extern "C" fn espeak_rs_samples_free(samples: *mut i16, len: usize) {
    drop(unleak(samples, len));
}

/// Release word events returned by the library. `NULL` is ignored.
#[no_mangle]
pub unsafe extern "C" fn espeak_rs_word_events_free(events: *mut EspeakRsWordEvent, n: usize) {
    drop(unleak(events, n));
}

/// Release a voice list returned by the library. `NULL` is ignored.
#[no_mangle]
pub unsafe extern "C" fn espeak_rs_voices_free(voices: *mut EspeakRsVoice, n: usize) {
    if let Some(list) = unleak(voices, n) {
        for v in list.iter() {
            espeak_rs_string_free(v.name);
            espeak_rs_string_free(v.language);
            espeak_rs_string_free(v.identifier);
        }
    }
}
