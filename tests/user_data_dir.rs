//! Data downloaded by `scripts/get-espeak-ng-data.sh` lands in the per-user
//! data directory, and the engine must find it there with no configuration —
//! even when only some languages (not English) were fetched.

use std::path::{Path, PathBuf};
use std::process::Command;

fn copy(from: &Path, to: &Path, keep: &dyn Fn(&str) -> bool) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let (src, name) = (
            entry.path(),
            entry.file_name().to_string_lossy().into_owned(),
        );
        if src.is_dir() {
            copy(&src, &to.join(&name), keep);
        } else if keep(&name) {
            std::fs::copy(&src, to.join(&name)).unwrap();
        }
    }
}

#[test]
fn cli_finds_data_in_the_per_user_directory() {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("espeak-ng-data");
    if !data.join("de_dict").exists() {
        return;
    }
    let home: PathBuf =
        std::env::temp_dir().join(format!("espeak_user_dir_{}", std::process::id()));
    let user = home.join("share").join("espeak-ng-data");
    // The core files and German only, as `get-espeak-ng-data.sh --lang de` leaves them.
    copy(&data, &user, &|name| {
        !name.ends_with("_dict") || name == "de_dict"
    });
    let cwd = home.join("elsewhere");
    std::fs::create_dir_all(&cwd).unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_espeak_cli"))
        .args(["-q", "--ipa", "-v", "de", "Guten Tag"])
        .current_dir(&cwd)
        .env_remove("ESPEAK_DATA_PATH")
        .env("XDG_DATA_HOME", home.join("share"))
        .env("LOCALAPPDATA", home.join("share"))
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&home);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "ɡˈuːtən tˈɑːk");
}
