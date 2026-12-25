//! The bundled data served from memory must behave exactly like the same data
//! on disk: same voices, same IPA, same audio. This is what the browser
//! (wasm-bindgen) build and the language bindings rely on.
#![cfg(feature = "bundled-data")]

use std::path::{Path, PathBuf};

use espeak_ng::EspeakNg;

fn temp_dir(prefix: &str) -> PathBuf {
    std::env::temp_dir().join(format!("{prefix}_{}", std::process::id()))
}

#[test]
fn memory_mounted_bundled_data_matches_disk() {
    let disk = temp_dir("espeak_vfs_disk");
    std::fs::create_dir_all(&disk).unwrap();
    espeak_ng::install_bundled_data(&disk).unwrap();

    // A path that does not exist on disk, so every read must come from memory.
    let mem = Path::new("/espeak-ng-rs-vfs-test/espeak-ng-data");
    assert!(!mem.exists());
    espeak_ng::vfs::mount_bundled_data(mem);

    let disk_voices = espeak_ng::voices::list_voices(&disk);
    let mem_voices = espeak_ng::voices::list_voices(mem);
    assert!(!mem_voices.is_empty());
    assert_eq!(
        disk_voices
            .iter()
            .map(|v| (&v.language, &v.name))
            .collect::<Vec<_>>(),
        mem_voices
            .iter()
            .map(|v| (&v.language, &v.name))
            .collect::<Vec<_>>()
    );

    for (lang, text) in [
        ("en", "Hello world, it's 3.14 o'clock."),
        ("de", "Schöne Grüße."),
        ("ru", "Привет, мир."),
        ("en-us+f3", "A variant voice."),
    ] {
        let d = EspeakNg::with_data_dir(lang, &disk).unwrap();
        let m = EspeakNg::with_data_dir(lang, mem).unwrap();
        assert_eq!(
            d.text_to_phonemes(text).unwrap(),
            m.text_to_phonemes(text).unwrap(),
            "{lang}"
        );
        assert_eq!(d.synth(text).unwrap(), m.synth(text).unwrap(), "{lang}");
    }

    espeak_ng::vfs::remove(Path::new("/espeak-ng-rs-vfs-test"));
    assert!(EspeakNg::with_data_dir("en", mem).is_err());
    let _ = std::fs::remove_dir_all(&disk);
}
