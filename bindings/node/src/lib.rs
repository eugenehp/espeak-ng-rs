//! The native half of the `espeak-ng` npm package; `index.js` loads it and
//! `index.d.ts` describes it.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use espeak_ng::{EspeakNg as Engine, Parameter};
use napi::bindgen_prelude::*;
use napi_derive::napi;

fn err(e: espeak_ng::Error) -> Error {
    Error::new(Status::GenericFailure, e.to_string())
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

/// Options for `new EspeakNg(voice, options)`.
#[napi(object)]
pub struct EngineOptions {
    /// Data directory; defaults to the bundled data.
    pub data_dir: Option<String>,
    pub rate: Option<i32>,
    pub pitch: Option<i32>,
    pub volume: Option<i32>,
    pub range: Option<i32>,
    /// A voice preset: "default", "natural", "clear", "warm" or "female".
    pub preset: Option<String>,
}

fn preset_named(name: &str) -> Result<espeak_ng::Preset> {
    espeak_ng::Preset::from_name(name).ok_or_else(|| {
        Error::new(
            Status::InvalidArg,
            format!("unknown preset {name:?}: choose one of default, natural, clear, warm, female"),
        )
    })
}

/// One spoken word: its place in the text and in the audio.
#[napi(object)]
pub struct WordEvent {
    /// The word as written in the input.
    pub text: String,
    pub index: u32,
    /// Offset of the word in the input, in UTF-16 code units (JS string indices).
    pub offset: u32,
    /// Length of the word in UTF-16 code units.
    pub length: u32,
    pub start_sample: u32,
    pub end_sample: u32,
    pub start_ms: u32,
    pub end_ms: u32,
}

/// Audio plus its word timings.
#[napi(object)]
pub struct SynthResult {
    pub samples: Int16Array,
    pub sample_rate: u32,
    pub words: Vec<WordEvent>,
}

/// One installed voice.
#[napi(object)]
pub struct Voice {
    pub name: String,
    /// Language tag to pass to `new EspeakNg`, e.g. `en-us`.
    pub language: String,
    pub identifier: String,
    /// `"M"`, `"F"`, or undefined.
    pub gender: Option<String>,
    pub age: Option<u32>,
}

type Shared = Arc<Mutex<Engine>>;

fn lock(e: &Shared) -> MutexGuard<'_, Engine> {
    e.lock().unwrap_or_else(|p| p.into_inner())
}

fn word_events(text: &str, words: Vec<espeak_ng::WordEvent>) -> Vec<WordEvent> {
    // JS indexes strings by UTF-16 code unit; the engine reports bytes.
    let units = |byte: usize| text.get(..byte).map_or(0, |s| s.encode_utf16().count()) as u32;
    words
        .into_iter()
        .map(|w| WordEvent {
            offset: units(w.byte_offset),
            length: units(w.byte_offset + w.byte_len) - units(w.byte_offset),
            text: w.text,
            index: w.index,
            start_sample: w.start_sample as u32,
            end_sample: w.end_sample as u32,
            start_ms: w.start_ms,
            end_ms: w.end_ms,
        })
        .collect()
}

/// A text-to-speech engine: a voice, its parameters and its data.
#[napi]
pub struct EspeakNg {
    inner: Shared,
}

#[napi]
impl EspeakNg {
    #[napi(constructor)]
    pub fn new(voice: Option<String>, options: Option<EngineOptions>) -> Result<Self> {
        let o = options.unwrap_or(EngineOptions {
            data_dir: None,
            rate: None,
            pitch: None,
            volume: None,
            range: None,
            preset: None,
        });
        let dir = o.data_dir.map_or_else(default_data_dir, PathBuf::from);
        let mut e = Engine::with_data_dir(voice.as_deref().unwrap_or("en"), &dir).map_err(err)?;
        if let Some(name) = &o.preset {
            e.apply_preset(preset_named(name)?);
        }
        for (p, v) in [
            (Parameter::Rate, o.rate),
            (Parameter::Pitch, o.pitch),
            (Parameter::Volume, o.volume),
            (Parameter::Range, o.range),
        ] {
            if let Some(v) = v {
                e.set_parameter(p, v);
            }
        }
        Ok(Self { inner: Arc::new(Mutex::new(e)) })
    }

    #[napi(getter)]
    pub fn voice(&self) -> String {
        lock(&self.inner).current_voice().language.clone().unwrap_or_default()
    }
    #[napi(setter)]
    pub fn set_voice(&self, voice: String) {
        lock(&self.inner).set_voice(&voice);
    }

    #[napi(getter)]
    pub fn rate(&self) -> i32 {
        lock(&self.inner).get_parameter(Parameter::Rate)
    }
    #[napi(setter)]
    pub fn set_rate(&self, v: i32) {
        lock(&self.inner).set_parameter(Parameter::Rate, v);
    }

    #[napi(getter)]
    pub fn pitch(&self) -> i32 {
        lock(&self.inner).get_parameter(Parameter::Pitch)
    }
    #[napi(setter)]
    pub fn set_pitch(&self, v: i32) {
        lock(&self.inner).set_parameter(Parameter::Pitch, v);
    }

    #[napi(getter)]
    pub fn volume(&self) -> i32 {
        lock(&self.inner).get_parameter(Parameter::Volume)
    }
    #[napi(setter)]
    pub fn set_volume(&self, v: i32) {
        lock(&self.inner).set_parameter(Parameter::Volume, v);
    }

    #[napi(getter)]
    pub fn range(&self) -> i32 {
        lock(&self.inner).get_parameter(Parameter::Range)
    }
    #[napi(setter)]
    pub fn set_range(&self, v: i32) {
        lock(&self.inner).set_parameter(Parameter::Range, v);
    }

    #[napi(getter)]
    pub fn word_gap(&self) -> i32 {
        lock(&self.inner).get_parameter(Parameter::WordGap)
    }
    #[napi(setter)]
    pub fn set_word_gap(&self, v: i32) {
        lock(&self.inner).set_parameter(Parameter::WordGap, v);
    }

    /// Apply a voice preset: "default", "natural", "clear", "warm" or "female".
    #[napi]
    pub fn set_preset(&self, name: String) -> Result<()> {
        let preset = preset_named(&name)?;
        lock(&self.inner).apply_preset(preset);
        Ok(())
    }

    #[napi(getter)]
    pub fn sample_rate(&self) -> u32 {
        lock(&self.inner).sample_rate()
    }

    /// The IPA transcription of `text`.
    #[napi]
    pub fn text_to_phonemes(&self, text: String) -> Result<String> {
        lock(&self.inner).text_to_phonemes(&text).map_err(err)
    }

    /// `text` as 16-bit mono PCM at `sampleRate`, blocking.
    #[napi]
    pub fn synth(&self, text: String) -> Result<Int16Array> {
        let (pcm, _) = lock(&self.inner).synth(&text).map_err(err)?;
        Ok(pcm.into())
    }

    /// As `synth`, on the libuv threadpool.
    #[napi(ts_return_type = "Promise<Int16Array>")]
    pub fn synth_async(&self, text: String) -> AsyncTask<SynthTask> {
        AsyncTask::new(SynthTask { engine: self.inner.clone(), text })
    }

    /// Audio plus a `WordEvent` per spoken word, blocking.
    #[napi]
    pub fn synth_with_word_events(&self, text: String) -> Result<SynthResult> {
        let (pcm, rate, words) = lock(&self.inner).synth_with_word_events(&text).map_err(err)?;
        Ok(SynthResult {
            samples: pcm.into(),
            sample_rate: rate,
            words: word_events(&text, words),
        })
    }

    /// As `synthWithWordEvents`, on the libuv threadpool.
    #[napi(ts_return_type = "Promise<SynthResult>")]
    pub fn synth_with_word_events_async(&self, text: String) -> AsyncTask<WordEventsTask> {
        AsyncTask::new(WordEventsTask { engine: self.inner.clone(), text })
    }

    /// Call `callback(chunk, isFinal)` with each chunk of audio as soon as it
    /// is rendered; returning `true` stops early. Returns `false` if stopped.
    #[napi(ts_args_type = "text: string, callback: (chunk: Int16Array, isFinal: boolean) => boolean | void")]
    pub fn synth_streaming(
        &self,
        text: String,
        callback: Function<'_, FnArgs<(Int16Array, bool)>, Unknown<'_>>,
    ) -> Result<bool> {
        let mut failure = None;
        let mut stopped = false;
        let r = lock(&self.inner).synth_streaming(&text, |pcm, is_final| {
            match callback
                .call((Int16Array::from(pcm.to_vec()), is_final).into())
                .and_then(|v| v.coerce_to_bool())
            {
                Ok(stop) => stopped = stop,
                Err(e) => failure = Some(e),
            }
            stopped || failure.is_some()
        });
        if let Some(e) = failure {
            return Err(e);
        }
        r.map_err(err)?;
        Ok(!stopped)
    }
}

pub struct SynthTask {
    engine: Shared,
    text: String,
}

impl Task for SynthTask {
    type Output = Vec<i16>;
    type JsValue = Int16Array;

    fn compute(&mut self) -> Result<Self::Output> {
        Ok(lock(&self.engine).synth(&self.text).map_err(err)?.0)
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output.into())
    }
}

pub struct WordEventsTask {
    engine: Shared,
    text: String,
}

impl Task for WordEventsTask {
    type Output = (Vec<i16>, u32, Vec<espeak_ng::WordEvent>);
    type JsValue = SynthResult;

    fn compute(&mut self) -> Result<Self::Output> {
        lock(&self.engine).synth_with_word_events(&self.text).map_err(err)
    }

    fn resolve(&mut self, _env: Env, (pcm, rate, words): Self::Output) -> Result<Self::JsValue> {
        Ok(SynthResult {
            samples: pcm.into(),
            sample_rate: rate,
            words: word_events(&self.text, words),
        })
    }
}

/// The voices under `dataDir` (default: the bundled data), by language.
#[napi]
pub fn list_voices(data_dir: Option<String>) -> Vec<Voice> {
    let dir = data_dir.map_or_else(default_data_dir, PathBuf::from);
    espeak_ng::voices::list_voices(&dir)
        .into_iter()
        .map(|v| Voice {
            gender: match v.gender {
                'M' | 'm' => Some("M".into()),
                'F' | 'f' => Some("F".into()),
                _ => None,
            },
            age: (v.age != 0).then_some(u32::from(v.age)),
            name: v.name,
            language: v.language,
            identifier: v.file,
        })
        .collect()
}

/// Serve `data` as the data file at `path`, from memory, ahead of the disk.
#[napi]
pub fn add_data_file(path: String, data: Uint8Array) {
    espeak_ng::vfs::add_file(path, data.to_vec());
}

/// The voice presets' names.
#[napi]
pub fn presets() -> Vec<&'static str> {
    espeak_ng::Preset::ALL.iter().map(|p| p.name()).collect()
}

/// The library version.
#[napi]
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Whether the data for every language is built in.
#[napi]
pub fn has_bundled_data() -> bool {
    cfg!(feature = "bundled-data")
}
