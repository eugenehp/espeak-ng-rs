#!/usr/bin/env python3

from __future__ import annotations

import shutil
from pathlib import Path


ROOT = Path(__file__).resolve().parent.parent
SOURCE_DATA_DIR = ROOT / "espeak-ng-data"
TARGET_ROOT = ROOT / "data-crates"
ROOT_CARGO_TOML = ROOT / "Cargo.toml"
ROOT_BUNDLED_DATA_RS = ROOT / "src" / "bundled_data_generated.rs"
BUILD_RS = """// build.rs — generates `files.rs` in OUT_DIR.
//
// The generated file contains:
//   pub static ALL_FILES: &[(&str, &[u8])] = &[…];
//
// Every file under data/ is embedded with include_bytes! so the crate is
// fully self-contained and works without any installed data at runtime.

use std::fs;
use std::path::Path;

fn main() {
    let out_dir = std::env::var("OUT_DIR").unwrap();
    let data_dir = Path::new("data");

    // Collect all file paths relative to data/
    let mut entries: Vec<String> = Vec::new();
    collect_files(data_dir, data_dir, &mut entries);
    entries.sort();

    // Generate the static array
    let mut code = String::new();
    code.push_str("/// All data files embedded in this crate.\n");
    code.push_str("///\n");
    code.push_str("/// Each entry is `(relative_path, file_bytes)`.\n");
    code.push_str("pub static ALL_FILES: &[(&str, &[u8])] = &[\n");
    for rel in &entries {
        let abs_expr = format!(
            r#"concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/data/{rel}\")"#
        );
        code.push_str(&format!("    ({rel:?}, include_bytes!({abs_expr})),\n"));
    }
    code.push_str("];\n");

    fs::write(format!("{out_dir}/files.rs"), code)
        .expect("could not write generated files.rs");

    println!("cargo:rerun-if-changed=data");
    println!("cargo:rerun-if-changed=build.rs");
}

fn collect_files(base: &Path, current: &Path, out: &mut Vec<String>) {
    let mut entries: Vec<_> = fs::read_dir(current)
        .unwrap_or_else(|e| panic!("cannot read dir {}: {e}", current.display()))
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();

    for path in entries {
        if path.is_dir() {
            collect_files(base, &path, out);
        } else {
            let rel = path
                .strip_prefix(base)
                .unwrap()
                .to_string_lossy()
                .replace('\\\\', "/");
            out.push(rel);
        }
    }
}
"""

CARGO_FEATURES_BEGIN = "# BEGIN generated per-language features"
CARGO_FEATURES_END = "# END generated per-language features"
CARGO_DEPS_BEGIN = "# BEGIN generated per-language dependencies"
CARGO_DEPS_END = "# END generated per-language dependencies"


def workspace_version() -> str:
    """The library's version: what a new data crate starts at."""
    for line in ROOT_CARGO_TOML.read_text(encoding="utf-8").splitlines():
        if line.startswith("version"):
            return line.split('"')[1]
    raise SystemExit("no version in Cargo.toml")


def crate_version(crate_name: str) -> str:
    """A data crate's own version. Data crates are versioned by their content:
    an existing crate keeps its version (`publish.sh reuse` points an unchanged
    one back at its published release), and a new one starts at the library's."""
    manifest = TARGET_ROOT / crate_name / "Cargo.toml"
    if manifest.exists():
        for line in manifest.read_text(encoding="utf-8").splitlines():
            if line.startswith("version"):
                return line.split('"')[1]
    return workspace_version()


def cargo_toml(crate_name: str, dict_name: str, lang: str) -> str:
    return f"""[package]
name        = \"{crate_name}\"
version     = \"{crate_version(crate_name)}\"
edition     = \"2021\"
description = \"eSpeak NG dictionary data for {dict_name}\"
license     = \"GPL-3.0-or-later\"
authors     = [\"Eugene Hauptmann\"]
repository  = \"https://github.com/eugenehp/espeak-ng-rs\"
homepage    = \"https://github.com/eugenehp/espeak-ng-rs\"
readme      = \"README.md\"

keywords    = [\"espeak\", \"tts\", \"{lang}\", \"dictionary\", \"data\"]
categories  = [\"multimedia::audio\", \"accessibility\"]

include = [
    \"build.rs\",
    \"src/**\",
    \"README.md\",
    \"data/{dict_name}\",
]
"""


def language_names() -> dict[str, str]:
    """Each dictionary's language name, from the voice that reads it: a voice
    whose language is the dictionary's stem, else one with a `dictionary` line
    naming it, else one whose file is named after it."""
    by_lang: dict[str, str] = {}
    by_dict: dict[str, str] = {}
    by_file: dict[str, str] = {}
    for path in sorted((SOURCE_DATA_DIR / "lang").rglob("*")):
        if not path.is_file():
            continue
        name = language = dictionary = ""
        for line in path.read_text(encoding="latin-1").splitlines():
            parts = line.split()
            if len(parts) < 2:
                continue
            if parts[0] == "name" and not name:
                name = " ".join(parts[1:])
            elif parts[0] == "language" and not language:
                language = parts[1]
            elif parts[0] == "dictionary" and not dictionary:
                dictionary = parts[1]
        if not name:
            continue
        by_lang.setdefault(language, name)
        if dictionary:
            by_dict.setdefault(dictionary, name)
        by_file.setdefault(path.name.lower(), name)
    names: dict[str, str] = {}
    for stem in {p.name.removesuffix("_dict") for p in SOURCE_DATA_DIR.glob("*_dict")}:
        names[stem] = by_lang.get(stem) or by_dict.get(stem) or by_file.get(stem) or stem
    return names


def readme_md(crate_name: str, dict_name: str, lang: str, language: str, size: int) -> str:
    ident = crate_name.replace("-", "_")
    return f"""# {crate_name}

The eSpeak NG pronunciation dictionary for **{language}** (`{dict_name}`,
{size / 1024:,.0f} KiB), embedded at compile time, for
[espeak-ng-rs](https://github.com/eugenehp/espeak-ng-rs) — eSpeak NG
text-to-speech in pure Rust.

It holds the data only. Most programs get it through the main crate's
`bundled-data-{lang}` feature instead of depending on it directly:

```toml
[dependencies]
espeak-ng = {{ version = "0.4", features = ["bundled-data-{lang}"] }}
```

```rust
let dir = std::env::temp_dir().join("espeak-ng-data");
espeak_ng::install_bundled_languages(&dir, &["{lang}"])?;
let engine = espeak_ng::EspeakNg::with_data_dir("{lang}", &dir)?;
```

Used on its own, alongside `espeak-ng-data-phonemes` (the phoneme tables
and voice definitions every language needs), it writes its file into a data
directory, or hands over its bytes to serve from memory:

```rust
{ident}::install(std::path::Path::new("/tmp/espeak-ng-data"))?;

for (path, bytes) in {ident}::ALL_FILES {{
    // e.g. espeak_ng::vfs::add_file(format!("/espeak-ng-data/{{path}}"), *bytes);
}}
```

## License

GPL-3.0-or-later: this is eSpeak NG's data, under eSpeak NG's license. The
espeak-ng-rs library that reads it is MIT OR Apache-2.0.
"""


def lib_rs(crate_name: str, dict_name: str) -> str:
    return f"""//! eSpeak NG dictionary data for `{dict_name}`, embedded at compile time.
//!
//! ## Usage
//!
//! ```rust,no_run
//! use std::path::Path;
//!
//! let data_dir = Path::new(\"/tmp/espeak-data\");
//! {crate_name.replace('-', '_')}::install(data_dir).unwrap();
//! ```

include!(concat!(env!(\"OUT_DIR\"), \"/files.rs\"));

/// Install the embedded `{dict_name}` into `dest_dir`.
pub fn install(dest_dir: &std::path::Path) -> std::io::Result<()> {{
    for (rel_path, data) in ALL_FILES {{
        let dest = dest_dir.join(rel_path);
        if let Some(parent) = dest.parent() {{
            std::fs::create_dir_all(parent)?;
        }}
        std::fs::write(dest, data)?;
    }}
    Ok(())
}}

#[cfg(test)]
mod tests {{
    use super::*;

    #[test]
    fn all_files_nonempty() {{
        assert!(!ALL_FILES.is_empty(), \"ALL_FILES must not be empty\");
        for (path, data) in ALL_FILES {{
            assert!(!data.is_empty(), \"embedded file {{path:?}} is empty\");
        }}
    }}
}}
"""


def replace_between(text: str, begin: str, end: str, body: str) -> str:
    start = text.index(begin) + len(begin)
    finish = text.index(end)
    return text[:start] + "\n" + body.rstrip() + "\n" + text[finish:]


def root_dependency_name(lang: str) -> str:
    if lang == "ru":
        return "espeak-ng-data-dict-ru"
    return f"espeak-ng-data-dict-{lang}"


def feature_name(lang: str) -> str:
    return f"bundled-data-{lang}"


def generate_root_feature_block(langs: list[str]) -> str:
    lines = [
        f'{feature_name(lang)} = ["dep:espeak-ng-data-phonemes", "dep:{root_dependency_name(lang)}"]'
        for lang in langs
    ]
    return "\n".join(lines)


def generate_root_dependency_block(langs: list[str]) -> str:
    lines = []
    for lang in langs:
        if lang == "ru":
            continue
        dep_name = root_dependency_name(lang)
        lines.append(
            f'{dep_name} = {{ version = "{crate_version(dep_name)}", path = "data-crates/{dep_name}", optional = true }}'
        )
    return "\n".join(lines)


def generate_bundled_data_rs(langs: list[str]) -> str:
    active_cfg = ", ".join(f'feature = "{feature_name(lang)}"' for lang in langs)

    constant_entries = []
    for lang in langs:
        constant_entries.append(f'    #[cfg(feature = "{feature_name(lang)}")]')
        constant_entries.append(f'    "{lang}",')

    match_arms = []
    for lang in langs:
        crate_mod = root_dependency_name(lang).replace('-', '_')
        match_arms.append(f'        #[cfg(feature = "{feature_name(lang)}")]')
        match_arms.append(f'        "{lang}" => {crate_mod}::install(dest_dir),')

    return f'''// This file is generated by scripts/generate_dict_crates.py.
// Do not edit manually.

use std::io;
use std::path::Path;

pub const BUNDLED_LANGUAGES: &[&str] = &[
{chr(10).join(constant_entries)}
];

pub fn bundled_languages() -> &'static [&'static str] {{
    BUNDLED_LANGUAGES
}}

pub fn has_bundled_language(lang: &str) -> bool {{
    BUNDLED_LANGUAGES.contains(&lang)
}}

fn unsupported_language_error(lang: &str) -> io::Error {{
    let available = if BUNDLED_LANGUAGES.is_empty() {{
        "none".to_string()
    }} else {{
        BUNDLED_LANGUAGES.join(", ")
    }};
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("language {{lang:?}} is not bundled in this build; enabled bundled languages: {{available}}"),
    )
}}

#[allow(dead_code)]
#[cfg(any({active_cfg}))]
fn install_selected_dictionary(dest_dir: &Path, lang: &str) -> io::Result<()> {{
    match lang {{
{chr(10).join(match_arms)}
        _ => Err(unsupported_language_error(lang)),
    }}
}}

#[allow(dead_code)]
#[cfg(not(any({active_cfg})))]
fn install_selected_dictionary(_dest_dir: &Path, lang: &str) -> io::Result<()> {{
    Err(unsupported_language_error(lang))
}}

#[cfg(any({active_cfg}))]
pub fn install_bundled_language(dest_dir: &Path, lang: &str) -> io::Result<()> {{
    espeak_ng_data_phonemes::install(dest_dir)?;
    install_selected_dictionary(dest_dir, lang)
}}

#[cfg(not(any({active_cfg})))]
pub fn install_bundled_language(_dest_dir: &Path, lang: &str) -> io::Result<()> {{
    Err(unsupported_language_error(lang))
}}

#[cfg(any({active_cfg}))]
pub fn install_bundled_languages(dest_dir: &Path, languages: &[&str]) -> io::Result<()> {{
    espeak_ng_data_phonemes::install(dest_dir)?;
    for &lang in languages {{
        install_selected_dictionary(dest_dir, lang)?;
    }}
    Ok(())
}}

#[cfg(not(any({active_cfg})))]
pub fn install_bundled_languages(_dest_dir: &Path, languages: &[&str]) -> io::Result<()> {{
    if let Some(lang) = languages.first() {{
        Err(unsupported_language_error(lang))
    }} else {{
        Ok(())
    }}
}}
'''


def update_root_files(langs: list[str]) -> None:
    cargo_text = ROOT_CARGO_TOML.read_text(encoding="utf-8")
    cargo_text = replace_between(
        cargo_text,
        CARGO_FEATURES_BEGIN,
        CARGO_FEATURES_END,
        generate_root_feature_block(langs),
    )
    cargo_text = replace_between(
        cargo_text,
        CARGO_DEPS_BEGIN,
        CARGO_DEPS_END,
        generate_root_dependency_block(langs),
    )
    ROOT_CARGO_TOML.write_text(cargo_text, encoding="utf-8")

    ROOT_BUNDLED_DATA_RS.write_text(generate_bundled_data_rs(langs), encoding="utf-8")


def main() -> None:
    dict_files = sorted(SOURCE_DATA_DIR.glob("*_dict"))
    if not dict_files:
        raise SystemExit("no *_dict files found under espeak-ng-data")

    langs = [dict_path.name.removesuffix("_dict") for dict_path in dict_files]
    update_root_files(langs)

    generated = 0
    updated = 0
    names = language_names()

    for dict_path in dict_files:
        lang = dict_path.name.removesuffix("_dict")
        if lang == "ru":
            continue

        crate_name = f"espeak-ng-data-dict-{lang}"
        crate_dir = TARGET_ROOT / crate_name
        data_dir = crate_dir / "data"
        src_dir = crate_dir / "src"
        crate_dir.mkdir(parents=True, exist_ok=True)
        data_dir.mkdir(parents=True, exist_ok=True)
        src_dir.mkdir(parents=True, exist_ok=True)

        files = {
            crate_dir / "Cargo.toml": cargo_toml(crate_name, dict_path.name, lang),
            crate_dir / "build.rs": BUILD_RS,
            src_dir / "lib.rs": lib_rs(crate_name, dict_path.name),
            crate_dir / "README.md": readme_md(
                crate_name, dict_path.name, lang, names.get(lang, lang), dict_path.stat().st_size
            ),
        }

        created_here = False
        for path, content in files.items():
            encoded = content.encode("utf-8")
            if not path.exists() or path.read_bytes() != encoded:
                path.write_bytes(encoded)
                created_here = True

        target_dict_path = data_dir / dict_path.name
        source_bytes = dict_path.read_bytes()
        if not target_dict_path.exists() or target_dict_path.read_bytes() != source_bytes:
            shutil.copyfile(dict_path, target_dict_path)
            created_here = True

        if created_here:
            if (crate_dir / "Cargo.toml").exists() and (crate_dir / "src" / "lib.rs").exists():
                updated += 1
            else:
                generated += 1

    total = len(dict_files) - 1
    print(f"generated or updated {updated + generated} per-language crates ({total} non-Russian dictionaries)")


if __name__ == "__main__":
    main()