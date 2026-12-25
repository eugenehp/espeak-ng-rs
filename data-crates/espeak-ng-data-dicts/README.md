# espeak-ng-data-dicts

eSpeak NG's pronunciation dictionaries for 120 languages in one crate,
embedded at compile time, for
[espeak-ng-rs](https://github.com/eugenehp/espeak-ng-rs) — eSpeak NG
text-to-speech in pure Rust.

The three largest dictionaries — Russian, Faroese and Pashto — are crates of
their own (`espeak-ng-data-dict-ru`, `-fo`, `-ps`), which keeps this one
under crates.io's 10 MB limit. The main crate's `bundled-data` feature pulls
in all four plus the phoneme tables, so the split is invisible:

```toml
[dependencies]
espeak-ng = { version = "0.4", features = ["bundled-data"] }
```

```rust
let dir = std::env::temp_dir().join("espeak-ng-data");
espeak_ng::install_bundled_data(&dir)?;
let engine = espeak_ng::EspeakNg::with_data_dir("de", &dir)?;
```

For only some languages, use the per-language crates through the
`bundled-data-<lang>` features instead. On its own this crate writes its
files into a data directory (`espeak_ng_data_dicts::install(dir)`) or hands
over their bytes as `ALL_FILES`.

## License

GPL-3.0-or-later: this is eSpeak NG's data, under eSpeak NG's license. The
espeak-ng-rs library that reads it is MIT OR Apache-2.0.
