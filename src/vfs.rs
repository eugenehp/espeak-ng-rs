//! Where the engine reads its data files from.
//!
//! Every read of the data directory goes through this module. By itself that
//! is `std::fs`; files registered with [`add_file`] (or a whole data set with
//! [`add_files`] / [`mount_bundled_data`]) are served from memory instead,
//! under whatever path they were given, and take precedence over the disk.
//!
//! That lets the engine run where there is no filesystem — a browser, through
//! wasm-bindgen — and lets a native program use the bundled data without
//! writing it out first:
//!
//! ```rust,no_run
//! # #[cfg(feature = "bundled-data")]
//! # {
//! use std::path::Path;
//!
//! let root = Path::new("/espeak-ng-data");
//! espeak_ng::vfs::mount_bundled_data(root);
//! let engine = espeak_ng::EspeakNg::with_data_dir("en", root)?;
//! # }
//! # Ok::<(), espeak_ng::Error>(())
//! ```
//!
//! The table is process-wide, so every engine sees the same files. Paths are
//! compared component by component (`/a/b/` and `/a/b` are the same path) but
//! are not otherwise normalised: mount and read through the same spelling.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{RwLock, RwLockReadGuard, RwLockWriteGuard};

type Table = BTreeMap<PathBuf, Cow<'static, [u8]>>;

static FILES: RwLock<Table> = RwLock::new(BTreeMap::new());

/// Whether any file was ever registered — the common case of a program that
/// only reads from disk then never takes the lock.
static USED: AtomicBool = AtomicBool::new(false);

fn table() -> RwLockReadGuard<'static, Table> {
    FILES.read().unwrap_or_else(|e| e.into_inner())
}

fn table_mut() -> RwLockWriteGuard<'static, Table> {
    USED.store(true, Ordering::Release);
    FILES.write().unwrap_or_else(|e| e.into_inner())
}

fn in_use() -> bool {
    USED.load(Ordering::Acquire)
}

/// Serve `bytes` as the file at `path`, replacing any earlier registration.
pub fn add_file(path: impl Into<PathBuf>, bytes: impl Into<Cow<'static, [u8]>>) {
    table_mut().insert(path.into(), bytes.into());
}

/// Serve each `(relative path, bytes)` pair under `root` — the shape of the
/// data crates' `ALL_FILES` tables. The bytes are borrowed, not copied.
pub fn add_files(root: &Path, files: &[(&str, &'static [u8])]) {
    let mut t = table_mut();
    for (rel, bytes) in files {
        t.insert(root.join(rel), Cow::Borrowed(*bytes));
    }
}

/// Stop serving every registered file under `root` (or `root` itself).
pub fn remove(root: &Path) {
    table_mut().retain(|p, _| !p.starts_with(root));
}

/// Stop serving every registered file.
pub fn clear() {
    table_mut().clear();
}

/// Serve every bundled data file — phoneme tables, language and voice
/// definitions, and all dictionaries — from memory under `root`, without
/// writing anything to disk. The in-memory counterpart of
/// [`install_bundled_data`](crate::install_bundled_data).
#[cfg(feature = "bundled-data")]
pub fn mount_bundled_data(root: &Path) {
    add_files(root, espeak_ng_data_phonemes::ALL_FILES);
    add_files(root, espeak_ng_data_dict_ru::ALL_FILES);
    add_files(root, espeak_ng_data_dict_fo::ALL_FILES);
    add_files(root, espeak_ng_data_dict_ps::ALL_FILES);
    add_files(root, espeak_ng_data_dicts::ALL_FILES);
}

/// A data directory holding the bundled data, mounted in memory on the first
/// call: pass it to [`EspeakNg::with_data_dir`](crate::EspeakNg::with_data_dir).
/// The language bindings use it as their default data directory.
#[cfg(feature = "bundled-data")]
pub fn bundled_data_dir() -> &'static Path {
    static ROOT: std::sync::OnceLock<&'static Path> = std::sync::OnceLock::new();
    ROOT.get_or_init(|| {
        let root = Path::new("/__espeak-ng-rs-bundled__/espeak-ng-data");
        mount_bundled_data(root);
        root
    })
}

/// The registered paths: whether `path` is a file, and whether any file lies
/// below it (making it a directory).
fn lookup(path: &Path) -> (bool, bool) {
    let t = table();
    let file = t.contains_key(path);
    let dir = t
        .range::<Path, _>((std::ops::Bound::Excluded(path), std::ops::Bound::Unbounded))
        .next()
        .is_some_and(|(p, _)| p.starts_with(path));
    (file, dir)
}

/// `std::fs::read`, memory first.
pub(crate) fn read(path: &Path) -> io::Result<Vec<u8>> {
    if in_use() {
        if let Some(bytes) = table().get(path) {
            return Ok(bytes.to_vec());
        }
    }
    std::fs::read(path)
}

/// `std::fs::read_to_string`, memory first.
pub(crate) fn read_to_string(path: &Path) -> io::Result<String> {
    String::from_utf8(read(path)?).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// `Path::exists`, memory first: a registered file, or a directory with one
/// below it.
pub(crate) fn exists(path: &Path) -> bool {
    if in_use() {
        let (file, dir) = lookup(path);
        if file || dir {
            return true;
        }
    }
    path.exists()
}

/// `Path::is_dir`, memory first.
pub(crate) fn is_dir(path: &Path) -> bool {
    (in_use() && lookup(path).1) || path.is_dir()
}

/// The entries directly inside `dir`, from memory and disk together, in no
/// particular order. An error only when neither knows the directory.
pub(crate) fn read_dir(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    if in_use() {
        for p in table().keys() {
            if let Ok(rest) = p.strip_prefix(dir) {
                if let Some(first) = rest.components().next() {
                    let child = dir.join(first);
                    if out.last() != Some(&child) {
                        out.push(child);
                    }
                }
            }
        }
    }
    match std::fs::read_dir(dir) {
        Ok(rd) => {
            for entry in rd.flatten() {
                let p = entry.path();
                if !out.contains(&p) {
                    out.push(p);
                }
            }
            Ok(out)
        }
        Err(_) if !out.is_empty() => Ok(out),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_files_shadow_the_disk_and_form_directories() {
        let root = Path::new("/vfs-test-root");
        add_file(root.join("a/x"), b"one".to_vec());
        add_files(root, &[("a/y", b"two"), ("b", b"three")]);

        assert_eq!(read(&root.join("a/x")).ok(), Some(b"one".to_vec()));
        assert_eq!(read_to_string(&root.join("b")).ok(), Some("three".into()));
        assert!(exists(root) && exists(&root.join("a")) && exists(&root.join("a/y")));
        assert!(is_dir(&root.join("a")) && !is_dir(&root.join("b")));
        assert!(!exists(&root.join("c")));
        // A sibling whose name merely starts the same is not inside.
        assert!(!exists(Path::new("/vfs-test-roo")));

        let mut entries = read_dir(root).unwrap_or_default();
        entries.sort();
        assert_eq!(entries, [root.join("a"), root.join("b")]);

        remove(root);
        assert!(!exists(root));
        assert!(read(&root.join("a/x")).is_err());
    }
}
