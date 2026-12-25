#!/usr/bin/env bash
# package-data.sh - package espeak-ng-data/ as GitHub release assets.
#
#   ./scripts/package-data.sh [out-dir]      # default: target/release-data
#
# Writes, with names that carry no version so that
# https://github.com/<repo>/releases/latest/download/<name> stays a stable URL:
#
#   espeak-ng-data.tar.gz / .zip         every file: phoneme tables, lang/, voices/, all dictionaries
#   espeak-ng-data-core.tar.gz / .zip    everything except the *_dict dictionaries
#   <lang>_dict                          each dictionary on its own, to add to the core
#   manifest.json                        version, every file with size and sha256, and per voice
#                                        the dictionaries it reads
#   SHA256SUMS                           checksums of all of the above
#   get-espeak-ng-data.sh / .ps1         the download scripts, so they can be fetched from a release
#
# The archives unpack to a single `espeak-ng-data/` directory.
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
SRC=$ROOT/espeak-ng-data
OUT=${1:-$ROOT/target/release-data}
VERSION=$(sed -n 's/^version *= *"\([^"]*\)".*/\1/p' "$ROOT/Cargo.toml" | head -1)

sha256() { if command -v sha256sum >/dev/null; then sha256sum "$@"; else shasum -a 256 "$@"; fi; }

rm -rf "$OUT"
mkdir -p "$OUT"
# Absolute, as the archives are written from inside the staging directory.
OUT=$(cd "$OUT" && pwd)
STAGE=$(mktemp -d)
trap 'rm -rf "$STAGE"' EXIT

# A clean copy: no editor or OS litter, files in a stable order, fixed mtimes,
# so the archives' contents depend only on the data.
mkdir -p "$STAGE/espeak-ng-data"
(cd "$SRC" && find . -type f ! -name '.DS_Store' ! -name '*~' | LC_ALL=C sort) > "$STAGE/all.txt"
(cd "$SRC" && tar -cf - -T "$STAGE/all.txt") | (cd "$STAGE/espeak-ng-data" && tar -xf -)
find "$STAGE/espeak-ng-data" -exec touch -t 200001010000 {} +
grep -v '_dict$' "$STAGE/all.txt" > "$STAGE/core.txt"

archive() { # name, file list
  local name=$1 list=$2
  sed 's|^\./|espeak-ng-data/|' "$list" > "$STAGE/$name.list"
  (cd "$STAGE" && tar -czf "$OUT/$name.tar.gz" -T "$name.list")
  (cd "$STAGE" && zip -q -X "$OUT/$name.zip" -@ < "$name.list")
}
archive espeak-ng-data "$STAGE/all.txt"
archive espeak-ng-data-core "$STAGE/core.txt"

for d in "$STAGE"/espeak-ng-data/*_dict; do
  cp "$d" "$OUT/"
done

python3 - "$STAGE/espeak-ng-data" "$OUT/manifest.json" "$VERSION" <<'PY'
import hashlib, json, os, sys

src, out, version = sys.argv[1:]
files = []
for dirpath, _, names in os.walk(src):
    for n in names:
        p = os.path.join(dirpath, n)
        rel = os.path.relpath(p, src).replace(os.sep, "/")
        with open(p, "rb") as f:
            data = f.read()
        files.append({"path": rel, "size": len(data), "sha256": hashlib.sha256(data).hexdigest()})
files.sort(key=lambda f: f["path"])
dicts = sorted(f["path"][:-5] for f in files if f["path"].endswith("_dict") and "/" not in f["path"])

def voice(rel):
    """name, language and dictionary stem of a lang/ voice file (as the engine reads them)."""
    name = language = dictionary = ""
    with open(os.path.join(src, rel), encoding="latin-1") as f:
        for line in f:
            parts = line.split()
            if len(parts) < 2:
                continue
            key, value = parts[0], parts[1]
            if key == "name" and not name:
                name = " ".join(parts[1:])
            elif key == "language" and not language:
                language = value
            elif key == "dictionary" and not dictionary:
                dictionary = value
    return name, language, dictionary

voices = []
for f in files:
    if not f["path"].startswith("lang/"):
        continue
    name, language, dictionary = voice(f["path"])
    if not language:
        continue
    # The dictionary the engine loads: an explicit `dictionary` line, else the
    # longest prefix of the language tag that has one.
    parts = language.split("-")
    stems = [dictionary] + ["-".join(parts[:i]) for i in range(len(parts), 0, -1)]
    stem = next((s for s in stems if s and s in dicts), None)
    voices.append({
        "language": language,
        "name": name,
        "file": f["path"],
        "dictionary": f"{stem}_dict" if stem else None,
    })
voices.sort(key=lambda v: (v["language"], v["name"]))

json.dump({
    "version": version,
    "archives": {
        "full": ["espeak-ng-data.tar.gz", "espeak-ng-data.zip"],
        "core": ["espeak-ng-data-core.tar.gz", "espeak-ng-data-core.zip"],
    },
    "dictionaries": [f"{d}_dict" for d in dicts],
    "voices": voices,
    "files": files,
}, open(out, "w"), indent=1)
PY

cp "$ROOT/scripts/get-espeak-ng-data.sh" "$ROOT/scripts/get-espeak-ng-data.ps1" "$OUT/"
(cd "$OUT" && sha256 $(ls | grep -v '^SHA256SUMS$') > SHA256SUMS)

echo "espeak-ng-data $VERSION -> $OUT"
ls -l "$OUT" | awk 'NR > 1 { n++; s += $5 } END { printf "%d files, %.1f MB\n", n, s / 1048576 }'
