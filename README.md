<div align="center">

# espeak-ng-rs

**A pure-Rust port of the [eSpeak NG](https://github.com/espeak-ng/espeak-ng) text-to-speech engine.**

[![crates.io](https://img.shields.io/crates/v/espeak-ng.svg)](https://crates.io/crates/espeak-ng)
[![docs.rs](https://docs.rs/espeak-ng/badge.svg)](https://docs.rs/espeak-ng)
[![CI](https://github.com/eugenehp/espeak-ng-rs/actions/workflows/ci.yml/badge.svg)](https://github.com/eugenehp/espeak-ng-rs/actions/workflows/ci.yml)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![Live demo](https://img.shields.io/badge/demo-try%20in%20browser-b7410e.svg)](https://eugenehp.github.io/espeak-ng-rs/)

[**Live demo**](https://eugenehp.github.io/espeak-ng-rs/) ·
[**Documentation**](https://eugenehp.github.io/espeak-ng-rs/docs/) ·
[**API reference**](https://docs.rs/espeak-ng) ·
[**Examples**](https://eugenehp.github.io/espeak-ng-rs/examples/) ·
[**Languages**](https://eugenehp.github.io/espeak-ng-rs/languages/) ·
[**Changelog**](CHANGELOG.md)

</div>

---

`espeak-ng-rs` turns text into IPA phonemes and speech audio in more than 100
languages. It reads eSpeak NG's own compiled data (dictionaries, phoneme tables,
voices) and has no C code or system libraries in it.

The C engine is the reference. Every change is checked against a build of
upstream eSpeak NG, and the goal is **byte-identical phoneme output** and audio
that sounds the same.

## Highlights

- **Pure Rust.** No C toolchain, no `libespeak-ng`, `#![forbid(unsafe_code)]`
  (the one exception is the opt-in `c-oracle` test feature).
- **Matches upstream.** Phoneme and IPA output is compared against C eSpeak NG
  across dictionary words, numbers, symbols, SSML and random sentences in dozens
  of languages. See [`GAPS.md`](GAPS.md) for current parity figures.
- **Drop-in API.** `EspeakNg` maps one-to-one onto the C session API
  (`Initialize`, `SetVoiceByName`, `SetParameter`, `Synthesize`, `TextToPhonemes`).
- **Self-contained.** Language data can be compiled into your binary, all of it
  or one crate per language.
- **Full pipeline.** Text normalisation, numbers, abbreviations, SSML, stress,
  intonation, the harmonic and Klatt synthesizers, MBROLA voices, sound icons,
  and word/sentence events.
- **Streaming and concurrency.** Clause-by-clause streaming, `rayon` batch
  synthesis and `tokio` async support.
- **Runs anywhere Rust does,** including WebAssembly ([try it in the browser](https://eugenehp.github.io/espeak-ng-rs/)).
- **Hardened.** Clippy denies `unwrap` and unchecked indexing, so malformed input
  and data cannot panic the library. Parsers are fuzzed in CI.

## Contents

- [Installation](#installation)
- [Quick start](#quick-start)
- [Command-line tool](#command-line-tool)
- [Language data](#language-data)
- [Cargo features](#cargo-features)
- [Language bindings](#language-bindings)
- [Performance](#performance)
- [Compatibility and limitations](#compatibility-and-limitations)
- [Development](#development)
- [Contributing](#contributing)
- [License](#license)

## Installation

Library:

```toml
[dependencies]
espeak-ng = "0.4"

# Optional: embed the language data in your binary
# espeak-ng = { version = "0.4", features = ["bundled-data"] }
```

Command-line tool:

```bash
cargo install espeak-ng
```

> Upgrading from 0.2? Version 0.3 changes the lower-level API. See
> [`MIGRATION.md`](MIGRATION.md).

## Quick start

### Text to IPA

```rust
let ipa = espeak_ng::text_to_ipa("en", "hello world")?;
assert_eq!(ipa, "həlˈəʊ wˈɜːld");

espeak_ng::text_to_ipa("en", "42")?;        // "fˈɔːti tˈuː"
espeak_ng::text_to_ipa("en", "walked")?;    // "wˈɔːkt"
espeak_ng::text_to_ipa("en", "happily")?;   // "hˈapɪli"
espeak_ng::text_to_ipa("de", "schön")?;     // "ʃˈøːn"
espeak_ng::text_to_ipa("fr", "bonjour")?;   // "bɔ̃ʒˈuʁ"
# Ok::<(), espeak_ng::Error>(())
```

### Text to audio

```rust
// 16-bit mono PCM at 22 050 Hz
let (samples, rate) = espeak_ng::text_to_pcm("en", "hello world")?;
assert_eq!(rate, 22050);
# Ok::<(), espeak_ng::Error>(())
```

### A reusable engine

For more than a single call, build an `EspeakNg` engine once and reuse it.

```rust
use espeak_ng::{EspeakNg, Parameter};

let mut engine = EspeakNg::builder()
    .voice("en-us")
    .rate(160)     // words per minute
    .pitch(55)     // 0–100
    .build()?;

let phonemes = engine.text_to_phonemes("Good morning.")?;
let (samples, rate) = engine.synth("Good morning.")?;

engine.set_voice("de");
engine.set_parameter(Parameter::Volume, 120);
# Ok::<(), espeak_ng::Error>(())
```

| C API (`libespeak-ng`)        | Rust                            |
|-------------------------------|---------------------------------|
| `espeak_ng_Initialize()`      | `EspeakNg::new()` / `builder()` |
| `espeak_ng_SetVoiceByName()`  | `EspeakNg::set_voice()`         |
| `espeak_ng_SetParameter()`    | `EspeakNg::set_parameter()`     |
| `espeak_ng_Synthesize()`      | `EspeakNg::synth()`             |
| `espeak_TextToPhonemes()`     | `EspeakNg::text_to_phonemes()`  |
| `espeak_ng_GetSampleRate()`   | `EspeakNg::sample_rate()`       |
| `espeak_ng_Terminate()`       | `drop(engine)`                  |

### Streaming and word events

```rust
use espeak_ng::EspeakNg;

let engine = EspeakNg::new("en")?;

// Audio arrives one run of sentences at a time; the chunks add up to `synth()`.
engine.synth_streaming("One. Two. Three.", |chunk, is_final| {
    // play or forward `chunk` here
    false // return true to stop early
})?;

// Word timings, e.g. for highlighting text as it is spoken.
let (_pcm, _rate, words) = engine.synth_with_word_events("Hello there, world.")?;
for w in &words {
    println!("{:>6} ms  {}", w.start_ms, w.text);
}
# Ok::<(), espeak_ng::Error>(())
```

More examples live in [`examples/`](examples/) and on the
[project site](https://eugenehp.github.io/espeak-ng-rs/examples/).

## Command-line tool

`cargo install espeak-ng` installs two binaries:

| Binary         | Installed                     | Purpose                                                    |
|----------------|-------------------------------|------------------------------------------------------------|
| `espeak-ng-rs` | always                        | The Rust port under its own name                           |
| `espeak-ng`    | by default (`install-espeak-ng-shim`) | Drop-in name; may shadow a system `espeak-ng` on `PATH` |

To keep a system `espeak-ng` first on your `PATH`, install only the Rust name:

```bash
cargo install espeak-ng --no-default-features
```

Usage follows the C tool:

```bash
espeak-ng-rs -q --ipa -v en-us "When choices cease"   # print IPA
espeak-ng-rs -q -x --sep=_ -v en "hello world"        # eSpeak mnemonics
espeak-ng-rs -v fr -w out.wav "Bonjour tout le monde" # write a WAV file
espeak-ng-rs --stdout "hello" | aplay                 # WAV to stdout
espeak-ng-rs --word-events --stdout "hello world" > out.wav   # word timings on stderr
```

Supported options include `-v`, `-q`, `--ipa`, `-x`, `--sep`, `--path`,
`--phonout`, `-w`, `--stdout`, `--stdin`, `--word-events`, the prosody options
`-s`/`-p`/`-P`/`-a`, `--help` and `--version`. Run `espeak-ng-rs --help` for the
full list.

> The CLI does not play audio through the sound card. Write WAV with `-w` or
> `--stdout` and pipe it to a player.

## Language data

The engine reads compiled eSpeak NG data: `phondata`, `phontab`, `phonindex`,
`intonations`, the `*_dict` dictionaries, `lang/` and `voices/`. The repository
ships a full copy built from upstream eSpeak NG `master` (`ee9fa7cc`, 1.53.0-dev):
123 dictionaries and 151 language definitions.

You can provide the data in one of several ways.

**1. At runtime.** The data directory is looked up in this order:

1. the `ESPEAK_DATA_PATH` environment variable
2. `espeak-ng-data/` next to the running executable
3. `espeak-ng-data/` in the current directory
4. the per-user data directory: `$XDG_DATA_HOME/espeak-ng-data` or
   `~/.local/share/espeak-ng-data` (`%LOCALAPPDATA%\espeak-ng-data` on Windows)
5. `/usr/share/espeak-ng-data` (a system eSpeak NG installation)

Or pass it explicitly with `EspeakNg::with_data_dir(lang, path)`.

Every [GitHub release](https://github.com/eugenehp/espeak-ng-rs/releases) carries
the data as downloads: the whole set (`espeak-ng-data.tar.gz` / `.zip`), the
core files without dictionaries (`espeak-ng-data-core.*`), each `<lang>_dict` on
its own, a `manifest.json` listing every file's checksum and the dictionary each
voice reads, and `SHA256SUMS`. The download scripts fetch and verify them into
the per-user directory, where the CLI and every binding find them:

```bash
curl -fsSL https://github.com/eugenehp/espeak-ng-rs/releases/latest/download/get-espeak-ng-data.sh | sh
curl -fsSL https://github.com/eugenehp/espeak-ng-rs/releases/latest/download/get-espeak-ng-data.sh | sh -s -- --lang en,de
```

```powershell
irm https://github.com/eugenehp/espeak-ng-rs/releases/latest/download/get-espeak-ng-data.ps1 | iex
```

`--version v0.4.0` pins a release and `--dest DIR` picks the directory. The asset
names carry no version, so `releases/latest/download/espeak-ng-data.tar.gz` is a
stable link for scripts and Dockerfiles.

**2. Embedded at compile time.** The data is published as separate crates under
[`data-crates/`](data-crates/) and pulled in through Cargo features. At startup,
write it to a directory and point the engine at that directory:

```rust
let dir = std::env::temp_dir().join("espeak-ng-data");
espeak_ng::install_bundled_data(&dir)?;                    // feature "bundled-data"
// espeak_ng::install_bundled_languages(&dir, &["en", "uk"])?; // "bundled-data-en,bundled-data-uk"

let engine = espeak_ng::EspeakNg::with_data_dir("en", &dir)?;
```

Embed only the languages you ship to keep binaries small. The related helpers are
`bundled_languages()`, `has_bundled_language()`, `install_bundled_language()` and
`install_bundled_languages()`.

**3. From memory.** Every data read goes through `espeak_ng::vfs`, which serves
registered files ahead of the disk. Mount the bundled data without writing
anything out, or hand over files where there is no filesystem (a browser):

```rust
let dir = espeak_ng::vfs::bundled_data_dir();              // feature "bundled-data"
let engine = espeak_ng::EspeakNg::with_data_dir("en", dir)?;

espeak_ng::vfs::add_file("/espeak-ng-data/en_dict", bytes); // any file, any path
```

## Cargo features

| Feature                            | Description                                                                                       |
|------------------------------------|---------------------------------------------------------------------------------------------------|
| `install-espeak-ng-shim` *(default)* | Also builds the `espeak-ng` executable next to `espeak-ng-rs`.                                  |
| `bundled-data`                     | Embeds the full dataset (phonemes and all dictionaries) and enables `install_bundled_data()`.      |
| `bundled-data-<lang>`              | Embeds the phoneme data plus one language's dictionary, e.g. `bundled-data-en`.                    |
| `parallel`                         | `EspeakNg::synth_many` renders many utterances on the `rayon` thread pool.                         |
| `tokio-runtime`                    | `espeak_ng::tokio_synth`: async `synth`, `synth_with_events` and a clause-by-clause `synth_stream`. |
| `c-oracle`                         | Links `libespeak-ng` over FFI to compare against C in tests and benchmarks. Needs `pkg-config: espeak-ng`. |
| `bundled-espeak`                   | Downloads and builds eSpeak NG 1.52.0 with CMake as a benchmark baseline.                          |
| `wav-analysis`                     | WAV analysis tooling (pitch, energy, duration) and the `spectral` binary. For development.        |

## Voice presets

A preset chooses a voice variant, rate, pitch range and word gap together:
`natural` (a calmer pace, livelier intonation), `clear` (slower, with clear
word boundaries, for long listening), `warm` (`natural` on the lower `m1`
voice) and `female` (`natural` on `f2`). `default` is eSpeak NG's own voice.
They are eSpeak NG's own settings, so each still sounds like eSpeak NG.

```rust
let mut tts = espeak_ng::EspeakNg::new("en-us")?.with_preset(espeak_ng::Preset::Natural);
tts.set_parameter(espeak_ng::Parameter::Rate, 180);   // explicit settings still apply
```

```bash
espeak-ng-rs --preset natural -w out.wav "Hello there."
```

Every binding has them too (`preset=` / `set_preset`).

## Language bindings

[`bindings/`](bindings/) wraps the engine for other languages, each with the
bundled data built in so nothing else needs installing: a **drop-in
`libespeak-ng`** that exports eSpeak NG's own C API (existing C/C++ programs
build against it unchanged, or load it in place of the C library), a C ABI of
its own, and on top of it or of the Rust API directly, **Python**, **Node.js**,
**WebAssembly** (browsers), **Go**, **C#/.NET**, **Swift**, **Java**,
**Kotlin**, **Ruby** and **Zig**. They share one API — text to IPA, synthesis
to 16-bit PCM, streaming, word events, voice listing — and each has its own
tests. See [`bindings/README.md`](bindings/README.md).

## Performance

![Benchmark chart](benches/results/benchmark_chart.svg)

| Metric                     | Rust               | C (subprocess) |
|----------------------------|--------------------|----------------|
| First-phoneme latency      | **~606 ns**        | ~5.5 ms        |
| Synthesis throughput       | **380× real time** | n/a            |
| Resonator DSP (per sample) | **3.2 ns**         | n/a            |
| Encoding name lookup       | **3.0 ns**         | n/a            |

The latency gap against the C command-line tool comes from avoiding process
startup and library initialisation. The Rust engine runs in-process. Full
Criterion results are in [`BENCHMARK.md`](BENCHMARK.md). To reproduce them, run
`./benches/bench.sh` (needs `espeak-ng` on `PATH` for the C baseline).

## Compatibility and limitations

- **Phonemes / IPA (`--ipa`, `-x`).** Matches C eSpeak NG on the large majority
  of inputs, but a small set of edge cases still differs.
  [`GAPS.md`](GAPS.md) tracks every known difference module by module, with
  parity numbers against a specific upstream commit.
- **Audio.** Uses the same synthesis algorithms and data as C and sounds the
  same, but the samples are not yet bit-identical. Waveform and timing
  comparisons are in [`GAPS.md`](GAPS.md).
- **No audio device output.** The library returns PCM, and the CLI writes WAV.
- **Sample rate** is 22 050 Hz, 16-bit mono, as in eSpeak NG.

Found a difference from C eSpeak NG? Please
[open an issue](https://github.com/eugenehp/espeak-ng-rs/issues) with the text,
the voice and both outputs.

## Development

```bash
git clone https://github.com/eugenehp/espeak-ng-rs
cd espeak-ng-rs

cargo test                                    # unit and integration tests
cargo clippy --lib --bins                     # lints (unwrap/indexing are denied)
cargo test --features c-oracle                # compare against libespeak-ng
cargo test --test oracle_comparison -- --nocapture
```

Tests that need the C oracle are skipped with a `[SKIP]` notice when
`espeak-ng` or `libespeak-ng` is not available, so `cargo test` passes on a
machine without eSpeak NG. CI ([`.github/workflows/ci.yml`](.github/workflows/ci.yml))
runs the test suite, the oracle feature matrix, clippy and the fuzzers.

### Repository layout

```
src/
├── lib.rs            public API, convenience functions
├── engine.rs         EspeakNg engine (C session API equivalent)
├── encoding/         UTF-8, ISO-8859-*, KOI8-R, ISCII
├── phoneme/          phoneme table loader, IPA scanner
├── dictionary/       dictionary reader, rule engine, stress, compiler
├── translate/        text → phonemes: tokeniser, numbers, SSML, IPA rendering
├── synthesize/       harmonic / Klatt synthesis from phondata → PCM
├── voices.rs         voice files and voice selection
├── mbrola.rs         MBROLA voice support
├── soundicon/        sound icons
├── tokio_synth.rs    async API (tokio-runtime)
├── oracle/           FFI to libespeak-ng (c-oracle)
└── bin/              espeak-ng-rs / espeak-ng CLI, spectral tool
data-crates/          espeak-ng-data-* crates (phonemes + per-language dicts)
espeak-ng-data/       compiled upstream data used in development
tests/                integration and oracle tests
benches/              Criterion benchmarks against C
fuzz/                 cargo-fuzz targets
site/                 project site and WebAssembly demo (SvelteKit)
```

### Releasing

The crate and its data crates are published in order by
`scripts/publish_all_crates.py`, which runs the test gates first. See
[`PUBLISHING.md`](PUBLISHING.md).

## Contributing

Contributions are welcome: bug reports, parity fixes, new tests and
documentation. Please read [`CONTRIBUTING.md`](CONTRIBUTING.md) for the full
guide. In short:

1. Open an issue describing the problem or the difference from C eSpeak NG.
2. Add a test that fails. Where possible, take the expected value from C
   (`espeak-ng -q -x -v <lang> "<text>"`).
3. Make the fix and keep `cargo test` and `cargo clippy` clean.
4. Add an entry under *Unreleased* in [`CHANGELOG.md`](CHANGELOG.md).

## Acknowledgements

This project rests on the decades of work behind
[eSpeak NG](https://github.com/espeak-ng/espeak-ng) and the original eSpeak by
Jonathan Duddington, including the language data contributed by its community.
The dictionaries, phoneme definitions and voices bundled here come from the
upstream project.

## License

The `espeak-ng` library and command line are licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

This is a from-scratch Rust implementation and does not copy C source from
eSpeak NG. The eSpeak NG data — `espeak-ng-data/` and the
`espeak-ng-data-*` crates that ship it (dictionaries, phoneme tables, language
and voice definitions) — keeps its upstream license,
[GPL-3.0-or-later](LICENSE-GPL). Enabling `bundled-data` or any
`bundled-data-<lang>` feature links that data into your binary, so a build
that embeds it is subject to the GPL's terms; loading the data from a
directory at run time keeps it separate.

Copyright © 2026–2027 [Eugene Hauptmann](https://github.com/eugenehp)
