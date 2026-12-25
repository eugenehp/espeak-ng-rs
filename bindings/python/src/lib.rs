//! The native half of the `espeak_ng` Python package. The Python half
//! (`python/espeak_ng/__init__.py`) adds the iterator, WAV and numpy helpers.

use std::path::PathBuf;
use std::sync::Mutex;

use espeak_ng::{EspeakNg as Engine, Parameter};
use pyo3::exceptions::{PyFileNotFoundError, PyOSError, PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PyBytes;

pyo3::create_exception!(_espeak_ng, EspeakError, PyRuntimeError, "An eSpeak NG engine error.");

fn err(e: espeak_ng::Error) -> PyErr {
    use espeak_ng::Error as E;
    match e {
        E::VoiceNotFound(_) | E::MbrolaVoiceNotFound => PyValueError::new_err(e.to_string()),
        E::DataPath(_) => PyFileNotFoundError::new_err(e.to_string()),
        E::Io(_) => PyOSError::new_err(e.to_string()),
        _ => EspeakError::new_err(e.to_string()),
    }
}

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

fn pcm_bytes<'py>(py: Python<'py>, pcm: &[i16]) -> Bound<'py, PyBytes> {
    let mut out = Vec::with_capacity(pcm.len() * 2);
    for s in pcm {
        out.extend_from_slice(&s.to_le_bytes());
    }
    PyBytes::new(py, &out)
}

/// One spoken word: its place in the text and in the audio.
#[pyclass(frozen, get_all, module = "espeak_ng")]
#[derive(Clone)]
struct WordEvent {
    /// The word as written in the input.
    text: String,
    /// Index of the word within the utterance.
    index: u32,
    /// Offset of the word in the input, in characters (Python string indices).
    offset: usize,
    /// Length of the word in characters.
    length: usize,
    /// First sample of the word.
    start_sample: usize,
    /// First sample after the word.
    end_sample: usize,
    start_ms: u32,
    end_ms: u32,
}

#[pymethods]
impl WordEvent {
    fn __repr__(&self) -> String {
        format!(
            "WordEvent(text={:?}, index={}, offset={}, start_ms={}, end_ms={})",
            self.text, self.index, self.offset, self.start_ms, self.end_ms
        )
    }
}

/// One installed voice.
#[pyclass(frozen, get_all, module = "espeak_ng")]
#[derive(Clone)]
struct Voice {
    /// Display name, e.g. ``English (America)``.
    name: String,
    /// Language tag to pass to :class:`EspeakNg`, e.g. ``en-us``.
    language: String,
    /// Path of the definition below ``lang/``, e.g. ``gmw/en-US``.
    identifier: String,
    /// ``"M"``, ``"F"`` or ``None``.
    gender: Option<String>,
    /// Age in years, or ``None``.
    age: Option<u8>,
}

#[pymethods]
impl Voice {
    fn __repr__(&self) -> String {
        format!("Voice(language={:?}, name={:?})", self.language, self.name)
    }
}

/// A text-to-speech engine: a voice, its parameters and its data.
///
/// ``data_dir`` defaults to the data bundled in the package.
#[pyclass(module = "espeak_ng._espeak_ng", subclass)]
struct EspeakNg {
    inner: Mutex<Engine>,
}

impl EspeakNg {
    /// Run `f` on the engine with the GIL released. Waiting for the lock with
    /// the GIL held could deadlock against a `synth_streaming` on another
    /// thread, which holds the lock and needs the GIL for its callback.
    fn with<T: Send>(&self, py: Python<'_>, f: impl FnOnce(&mut Engine) -> T + Send) -> T {
        py.detach(|| f(&mut self.inner.lock().unwrap_or_else(|e| e.into_inner())))
    }

    fn set(&self, py: Python<'_>, p: Parameter, v: i32) {
        self.with(py, |e| e.set_parameter(p, v));
    }

    fn get(&self, py: Python<'_>, p: Parameter) -> i32 {
        self.with(py, |e| e.get_parameter(p))
    }
}

#[pymethods]
impl EspeakNg {
    #[new]
    #[pyo3(signature = (voice = "en", data_dir = None, *, preset = None, rate = None, pitch = None, volume = None, range = None))]
    fn new(
        voice: &str,
        data_dir: Option<PathBuf>,
        preset: Option<&str>,
        rate: Option<i32>,
        pitch: Option<i32>,
        volume: Option<i32>,
        range: Option<i32>,
    ) -> PyResult<Self> {
        let dir = data_dir.unwrap_or_else(default_data_dir);
        let mut e = Engine::with_data_dir(voice, &dir).map_err(err)?;
        if let Some(name) = preset {
            e.apply_preset(preset_named(name)?);
        }
        for (p, v) in [
            (Parameter::Rate, rate),
            (Parameter::Pitch, pitch),
            (Parameter::Volume, volume),
            (Parameter::Range, range),
        ] {
            if let Some(v) = v {
                e.set_parameter(p, v);
            }
        }
        Ok(Self { inner: Mutex::new(e) })
    }

    /// The current voice's language tag.
    #[getter]
    fn voice(&self, py: Python<'_>) -> String {
        self.with(py, |e| e.current_voice().language.clone().unwrap_or_default())
    }

    #[setter]
    fn set_voice(&self, py: Python<'_>, voice: &str) {
        self.with(py, |e| e.set_voice(voice));
    }

    /// Speaking rate in words per minute (80–450, default 175).
    #[getter]
    fn rate(&self, py: Python<'_>) -> i32 {
        self.get(py, Parameter::Rate)
    }
    #[setter]
    fn set_rate(&self, py: Python<'_>, v: i32) {
        self.set(py, Parameter::Rate, v);
    }

    /// Base pitch (0–100, default 50).
    #[getter]
    fn pitch(&self, py: Python<'_>) -> i32 {
        self.get(py, Parameter::Pitch)
    }
    #[setter]
    fn set_pitch(&self, py: Python<'_>, v: i32) {
        self.set(py, Parameter::Pitch, v);
    }

    /// Volume (0–200, default 100).
    #[getter]
    fn volume(&self, py: Python<'_>) -> i32 {
        self.get(py, Parameter::Volume)
    }
    #[setter]
    fn set_volume(&self, py: Python<'_>, v: i32) {
        self.set(py, Parameter::Volume, v);
    }

    /// Pitch range (0–100, default 50; 0 is monotone).
    #[getter]
    fn range(&self, py: Python<'_>) -> i32 {
        self.get(py, Parameter::Range)
    }
    #[setter]
    fn set_range(&self, py: Python<'_>, v: i32) {
        self.set(py, Parameter::Range, v);
    }

    /// Pause between words, in units of 10 ms.
    #[getter]
    fn word_gap(&self, py: Python<'_>) -> i32 {
        self.get(py, Parameter::WordGap)
    }
    #[setter]
    fn set_word_gap(&self, py: Python<'_>, v: i32) {
        self.set(py, Parameter::WordGap, v);
    }

    /// Apply a voice preset: ``"default"`` (eSpeak NG's own voice),
    /// ``"natural"``, ``"clear"``, ``"warm"`` or ``"female"`` — a variant,
    /// rate, intonation and word gap; rate and the like set afterwards apply.
    fn set_preset(&self, py: Python<'_>, name: &str) -> PyResult<()> {
        let preset = preset_named(name)?;
        self.with(py, |e| e.apply_preset(preset));
        Ok(())
    }

    /// Sample rate of the audio, in Hz.
    #[getter]
    fn sample_rate(&self, py: Python<'_>) -> u32 {
        self.with(py, |e| e.sample_rate())
    }

    /// The IPA transcription of ``text``.
    fn text_to_phonemes(&self, py: Python<'_>, text: &str) -> PyResult<String> {
        self.with(py, |e| e.text_to_phonemes(text)).map_err(err)
    }

    /// ``text`` as 16-bit little-endian mono PCM at :attr:`sample_rate`.
    fn synth<'py>(&self, py: Python<'py>, text: &str) -> PyResult<Bound<'py, PyBytes>> {
        let (pcm, _) = self.with(py, |e| e.synth(text)).map_err(err)?;
        Ok(pcm_bytes(py, &pcm))
    }

    /// As :meth:`synth`, plus a :class:`WordEvent` per spoken word.
    fn synth_with_word_events<'py>(
        &self,
        py: Python<'py>,
        text: &str,
    ) -> PyResult<(Bound<'py, PyBytes>, Vec<WordEvent>)> {
        let (pcm, _, words) = self
            .with(py, |e| e.synth_with_word_events(text))
            .map_err(err)?;
        // Python indexes strings by character; the engine reports bytes.
        let chars = |byte: usize| text.get(..byte).map_or(0, |s| s.chars().count());
        let events = words
            .into_iter()
            .map(|w| WordEvent {
                offset: chars(w.byte_offset),
                length: chars(w.byte_offset + w.byte_len) - chars(w.byte_offset),
                text: w.text,
                index: w.index,
                start_sample: w.start_sample,
                end_sample: w.end_sample,
                start_ms: w.start_ms,
                end_ms: w.end_ms,
            })
            .collect();
        Ok((pcm_bytes(py, &pcm), events))
    }

    /// Call ``callback(chunk: bytes, is_final: bool)`` with each chunk of
    /// audio as soon as it is rendered; a truthy return value stops early.
    /// Returns ``False`` if stopped. :meth:`stream` is the iterator form.
    /// The callback must not use this engine.
    fn synth_streaming(&self, py: Python<'_>, text: &str, callback: Py<PyAny>) -> PyResult<bool> {
        let mut failure: Option<PyErr> = None;
        let mut stopped = false;
        let r = self.with(py, |e| {
            e.synth_streaming(text, |pcm, is_final| {
                Python::attach(|py| {
                    match callback
                        .call1(py, (pcm_bytes(py, pcm), is_final))
                        .and_then(|v| v.is_truthy(py))
                    {
                        Ok(stop) => stopped = stop,
                        Err(e) => failure = Some(e),
                    }
                });
                stopped || failure.is_some()
            })
        });
        if let Some(e) = failure {
            return Err(e);
        }
        r.map_err(err)?;
        Ok(!stopped)
    }
}

fn preset_named(name: &str) -> PyResult<espeak_ng::Preset> {
    espeak_ng::Preset::from_name(name).ok_or_else(|| {
        let names: Vec<&str> = espeak_ng::Preset::ALL.iter().map(|p| p.name()).collect();
        PyValueError::new_err(format!("unknown preset {name:?}: choose one of {}", names.join(", ")))
    })
}

/// The voice presets' names.
#[pyfunction]
fn presets() -> Vec<&'static str> {
    espeak_ng::Preset::ALL.iter().map(|p| p.name()).collect()
}

/// The voices under ``data_dir`` (default: the bundled data), by language.
#[pyfunction]
#[pyo3(signature = (data_dir = None))]
fn list_voices(data_dir: Option<PathBuf>) -> Vec<Voice> {
    let dir = data_dir.unwrap_or_else(default_data_dir);
    espeak_ng::voices::list_voices(&dir)
        .into_iter()
        .map(|v| Voice {
            gender: match v.gender {
                'M' | 'm' => Some("M".into()),
                'F' | 'f' => Some("F".into()),
                _ => None,
            },
            age: (v.age != 0).then_some(v.age),
            name: v.name,
            language: v.language,
            identifier: v.file,
        })
        .collect()
}

/// Serve ``data`` as the data file at ``path``, from memory, ahead of the
/// disk. Pass the directory the files were added under as ``data_dir``.
#[pyfunction]
fn add_data_file(path: PathBuf, data: Vec<u8>) {
    espeak_ng::vfs::add_file(path, data);
}

#[pymodule]
fn _espeak_ng(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    m.add("HAS_BUNDLED_DATA", cfg!(feature = "bundled-data"))?;
    m.add("EspeakError", m.py().get_type::<EspeakError>())?;
    m.add_class::<EspeakNg>()?;
    m.add_class::<WordEvent>()?;
    m.add_class::<Voice>()?;
    m.add_function(wrap_pyfunction!(list_voices, m)?)?;
    m.add_function(wrap_pyfunction!(add_data_file, m)?)?;
    m.add_function(wrap_pyfunction!(presets, m)?)?;
    Ok(())
}
