# espeak-ng-data-phonemes

The language-independent half of eSpeak NG's data, embedded at compile time,
for [espeak-ng-rs](https://github.com/eugenehp/espeak-ng-rs) — eSpeak NG
text-to-speech in pure Rust: the phoneme tables (`phontab`, `phonindex`,
`phondata`), the intonation tunes, every language definition under `lang/`
and the voice variants under `voices/`.

Every language needs it, together with that language's dictionary crate
(`espeak-ng-data-dict-<lang>`). Most programs get both through a feature of
the main crate rather than depending on them directly:

```toml
[dependencies]
espeak-ng = { version = "0.4", features = ["bundled-data-en"] }   # or "bundled-data" for all
```

```rust
let dir = std::env::temp_dir().join("espeak-ng-data");
espeak_ng::install_bundled_languages(&dir, &["en"])?;
let engine = espeak_ng::EspeakNg::with_data_dir("en", &dir)?;
```

On its own it writes its files into a data directory, or hands over their
bytes to serve from memory:

```rust
espeak_ng_data_phonemes::install(std::path::Path::new("/tmp/espeak-ng-data"))?;

for (path, bytes) in espeak_ng_data_phonemes::ALL_FILES {
    // e.g. espeak_ng::vfs::add_file(format!("/espeak-ng-data/{path}"), *bytes);
}
```

## License

GPL-3.0-or-later: this is eSpeak NG's data, under eSpeak NG's license. The
espeak-ng-rs library that reads it is MIT OR Apache-2.0.
