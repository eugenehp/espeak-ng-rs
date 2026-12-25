# espeak-ng-data-dict-nci

The eSpeak NG pronunciation dictionary for **Nahuatl (Classical)** (`nci_dict`,
1 KiB), embedded at compile time, for
[espeak-ng-rs](https://github.com/eugenehp/espeak-ng-rs) — eSpeak NG
text-to-speech in pure Rust.

It holds the data only. Most programs get it through the main crate's
`bundled-data-nci` feature instead of depending on it directly:

```toml
[dependencies]
espeak-ng = { version = "0.4", features = ["bundled-data-nci"] }
```

```rust
let dir = std::env::temp_dir().join("espeak-ng-data");
espeak_ng::install_bundled_languages(&dir, &["nci"])?;
let engine = espeak_ng::EspeakNg::with_data_dir("nci", &dir)?;
```

Used on its own, alongside `espeak-ng-data-phonemes` (the phoneme tables
and voice definitions every language needs), it writes its file into a data
directory, or hands over its bytes to serve from memory:

```rust
espeak_ng_data_dict_nci::install(std::path::Path::new("/tmp/espeak-ng-data"))?;

for (path, bytes) in espeak_ng_data_dict_nci::ALL_FILES {
    // e.g. espeak_ng::vfs::add_file(format!("/espeak-ng-data/{path}"), *bytes);
}
```

## License

GPL-3.0-or-later: this is eSpeak NG's data, under eSpeak NG's license. The
espeak-ng-rs library that reads it is MIT OR Apache-2.0.
