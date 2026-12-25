# espeak-ng-data-dict-ba

The eSpeak NG pronunciation dictionary for **Bashkir** (`ba_dict`,
78 KiB), embedded at compile time, for
[espeak-ng-rs](https://github.com/eugenehp/espeak-ng-rs) — eSpeak NG
text-to-speech in pure Rust.

It holds the data only. Most programs get it through the main crate's
`bundled-data-ba` feature instead of depending on it directly:

```toml
[dependencies]
espeak-ng = { version = "0.4", features = ["bundled-data-ba"] }
```

```rust
let dir = std::env::temp_dir().join("espeak-ng-data");
espeak_ng::install_bundled_languages(&dir, &["ba"])?;
let engine = espeak_ng::EspeakNg::with_data_dir("ba", &dir)?;
```

Used on its own, alongside `espeak-ng-data-phonemes` (the phoneme tables
and voice definitions every language needs), it writes its file into a data
directory, or hands over its bytes to serve from memory:

```rust
espeak_ng_data_dict_ba::install(std::path::Path::new("/tmp/espeak-ng-data"))?;

for (path, bytes) in espeak_ng_data_dict_ba::ALL_FILES {
    // e.g. espeak_ng::vfs::add_file(format!("/espeak-ng-data/{path}"), *bytes);
}
```

## License

GPL-3.0-or-later: this is eSpeak NG's data, under eSpeak NG's license. The
espeak-ng-rs library that reads it is MIT OR Apache-2.0.
