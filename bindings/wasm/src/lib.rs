//! espeak-ng-rs for browsers and other JavaScript runtimes, via wasm-bindgen.
//!
//! There is no filesystem here, so the data is handed over first: fetch the
//! files a voice needs and register each with [`add_data_file`] under one
//! directory (default `/espeak-ng-data`), then create an engine. Built with
//! the `bundled-data` feature, every file is already in the module and that
//! step disappears.

use std::path::PathBuf;

use espeak_ng::{EspeakNg as Engine, Parameter};
use js_sys::{Array, Function, Int16Array, Object, Reflect};
use wasm_bindgen::prelude::*;

/// Where [`add_data_file`] paths are expected to live unless told otherwise.
const DEFAULT_DATA_DIR: &str = "/espeak-ng-data";

fn err(e: espeak_ng::Error) -> JsError {
    JsError::new(&e.to_string())
}

fn data_dir(dir: Option<String>) -> PathBuf {
    if let Some(d) = dir {
        return PathBuf::from(d);
    }
    #[cfg(feature = "bundled-data")]
    {
        espeak_ng::vfs::bundled_data_dir().to_path_buf()
    }
    #[cfg(not(feature = "bundled-data"))]
    {
        PathBuf::from(DEFAULT_DATA_DIR)
    }
}

fn set(obj: &Object, key: &str, value: impl Into<JsValue>) {
    // Setting a property on a fresh plain object cannot fail.
    let _ = Reflect::set(obj, &JsValue::from_str(key), &value.into());
}

/// Serve `data` as the data file at `path` (e.g.
/// `/espeak-ng-data/en_dict`). The bytes are copied.
#[wasm_bindgen(js_name = addDataFile)]
pub fn add_data_file(path: &str, data: &[u8]) {
    espeak_ng::vfs::add_file(path, data.to_vec());
}

/// Forget every data file registered under `path`.
#[wasm_bindgen(js_name = removeDataFiles)]
pub fn remove_data_files(path: &str) {
    espeak_ng::vfs::remove(std::path::Path::new(path));
}

/// The library version.
#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").into()
}

/// Whether every language's data is built into this module.
#[wasm_bindgen(js_name = hasBundledData)]
pub fn has_bundled_data() -> bool {
    cfg!(feature = "bundled-data")
}

/// The data files every voice reads, relative to the data directory;
/// add these, plus the voice's `<lang>_dict` and the `lang/` and
/// `voices/!v/` definitions.
#[wasm_bindgen(js_name = sharedDataFiles)]
pub fn shared_data_files() -> Array {
    ["phontab", "phonindex", "phondata", "intonations"]
        .into_iter()
        .map(JsValue::from_str)
        .collect()
}

/// The voices under `dataDir`: `{ name, language, identifier, gender?, age? }`.
#[wasm_bindgen(js_name = listVoices)]
pub fn list_voices(data_dir_path: Option<String>) -> Array {
    espeak_ng::voices::list_voices(&data_dir(data_dir_path))
        .into_iter()
        .map(|v| {
            let o = Object::new();
            set(&o, "name", v.name);
            set(&o, "language", v.language);
            set(&o, "identifier", v.file);
            match v.gender {
                'M' | 'm' => set(&o, "gender", "M"),
                'F' | 'f' => set(&o, "gender", "F"),
                _ => {}
            }
            if v.age != 0 {
                set(&o, "age", v.age);
            }
            JsValue::from(o)
        })
        .collect()
}

/// A text-to-speech engine: a voice, its parameters and its data.
#[wasm_bindgen]
pub struct EspeakNg {
    inner: Engine,
}

#[wasm_bindgen]
impl EspeakNg {
    /// An engine for `voice` (default `en`), reading data from `dataDir`
    /// (default `/espeak-ng-data`, or the bundled data).
    #[wasm_bindgen(constructor)]
    pub fn new(voice: Option<String>, data_dir_path: Option<String>) -> Result<EspeakNg, JsError> {
        let inner = Engine::with_data_dir(
            voice.as_deref().unwrap_or("en"),
            &data_dir(data_dir_path),
        )
        .map_err(err)?;
        Ok(Self { inner })
    }

    #[wasm_bindgen(getter)]
    pub fn voice(&self) -> String {
        self.inner.current_voice().language.clone().unwrap_or_default()
    }
    #[wasm_bindgen(setter)]
    pub fn set_voice(&mut self, voice: &str) {
        self.inner.set_voice(voice);
    }

    /// Words per minute, 80–450 (default 175).
    #[wasm_bindgen(getter)]
    pub fn rate(&self) -> i32 {
        self.inner.get_parameter(Parameter::Rate)
    }
    #[wasm_bindgen(setter)]
    pub fn set_rate(&mut self, v: i32) {
        self.inner.set_parameter(Parameter::Rate, v);
    }

    /// 0–100 (default 50).
    #[wasm_bindgen(getter)]
    pub fn pitch(&self) -> i32 {
        self.inner.get_parameter(Parameter::Pitch)
    }
    #[wasm_bindgen(setter)]
    pub fn set_pitch(&mut self, v: i32) {
        self.inner.set_parameter(Parameter::Pitch, v);
    }

    /// 0–200 (default 100).
    #[wasm_bindgen(getter)]
    pub fn volume(&self) -> i32 {
        self.inner.get_parameter(Parameter::Volume)
    }
    #[wasm_bindgen(setter)]
    pub fn set_volume(&mut self, v: i32) {
        self.inner.set_parameter(Parameter::Volume, v);
    }

    /// Pitch range, 0–100 (default 50).
    #[wasm_bindgen(getter)]
    pub fn range(&self) -> i32 {
        self.inner.get_parameter(Parameter::Range)
    }
    #[wasm_bindgen(setter)]
    pub fn set_range(&mut self, v: i32) {
        self.inner.set_parameter(Parameter::Range, v);
    }

    /// Pause between words, in units of 10 ms.
    #[wasm_bindgen(getter, js_name = wordGap)]
    pub fn word_gap(&self) -> i32 {
        self.inner.get_parameter(Parameter::WordGap)
    }
    #[wasm_bindgen(setter, js_name = wordGap)]
    pub fn set_word_gap(&mut self, v: i32) {
        self.inner.set_parameter(Parameter::WordGap, v);
    }

    /// Apply a voice preset: `default`, `natural`, `clear`, `warm` or `female`.
    #[wasm_bindgen(js_name = setPreset)]
    pub fn set_preset(&mut self, name: &str) -> Result<(), JsError> {
        let preset = espeak_ng::Preset::from_name(name).ok_or_else(|| {
            JsError::new(&format!("unknown preset {name:?}: choose one of default, natural, clear, warm, female"))
        })?;
        self.inner.apply_preset(preset);
        Ok(())
    }

    #[wasm_bindgen(getter, js_name = sampleRate)]
    pub fn sample_rate(&self) -> u32 {
        self.inner.sample_rate()
    }

    /// The IPA transcription of `text`.
    #[wasm_bindgen(js_name = textToPhonemes)]
    pub fn text_to_phonemes(&self, text: &str) -> Result<String, JsError> {
        self.inner.text_to_phonemes(text).map_err(err)
    }

    /// `text` as 16-bit mono PCM at `sampleRate`.
    pub fn synth(&self, text: &str) -> Result<Vec<i16>, JsError> {
        Ok(self.inner.synth(text).map_err(err)?.0)
    }

    /// `{ samples, sampleRate, words }`, where each word is `{ text, index,
    /// offset, length, startSample, endSample, startMs, endMs }` and
    /// `offset`/`length` are JS string indices.
    #[wasm_bindgen(js_name = synthWithWordEvents)]
    pub fn synth_with_word_events(&self, text: &str) -> Result<Object, JsError> {
        let (pcm, rate, words) = self.inner.synth_with_word_events(text).map_err(err)?;
        let units = |byte: usize| text.get(..byte).map_or(0, |s| s.encode_utf16().count()) as u32;
        let list: Array = words
            .into_iter()
            .map(|w| {
                let o = Object::new();
                set(&o, "text", w.text);
                set(&o, "index", w.index);
                set(&o, "offset", units(w.byte_offset));
                set(&o, "length", units(w.byte_offset + w.byte_len) - units(w.byte_offset));
                set(&o, "startSample", w.start_sample as u32);
                set(&o, "endSample", w.end_sample as u32);
                set(&o, "startMs", w.start_ms);
                set(&o, "endMs", w.end_ms);
                JsValue::from(o)
            })
            .collect();
        let out = Object::new();
        set(&out, "samples", Int16Array::from(pcm.as_slice()));
        set(&out, "sampleRate", rate);
        set(&out, "words", list);
        Ok(out)
    }

    /// Call `callback(chunk: Int16Array, isFinal: boolean)` with each chunk of
    /// audio as soon as it is rendered; a truthy return stops early. Returns
    /// `false` if stopped. An exception from the callback is rethrown.
    #[wasm_bindgen(js_name = synthStreaming)]
    pub fn synth_streaming(&self, text: &str, callback: &Function) -> Result<bool, JsValue> {
        let mut failure = None;
        let mut stopped = false;
        let r = self.inner.synth_streaming(text, |pcm, is_final| {
            let chunk = Int16Array::from(pcm);
            match callback.call2(&JsValue::NULL, &chunk, &JsValue::from_bool(is_final)) {
                Ok(v) => stopped = v.is_truthy(),
                Err(e) => failure = Some(e),
            }
            stopped || failure.is_some()
        });
        if let Some(e) = failure {
            return Err(e);
        }
        r.map_err(|e| JsValue::from(err(e)))?;
        Ok(!stopped)
    }
}
