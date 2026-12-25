#!/bin/sh
# get-espeak-ng-data.sh - download the eSpeak NG data espeak-ng-rs reads.
#
#   curl -fsSL https://github.com/eugenehp/espeak-ng-rs/releases/latest/download/get-espeak-ng-data.sh | sh
#   sh get-espeak-ng-data.sh --lang en,de            # the core files plus two dictionaries
#   sh get-espeak-ng-data.sh --version v0.4.0 --dest ./espeak-ng-data
#
# Options:
#   --lang LIST      comma-separated dictionaries to fetch (en, de, cmn, ...); default all
#   --version TAG    release tag, e.g. v0.4.0; default the latest release
#   --dest DIR       where to put the data; default the per-user data directory
#                    espeak-ng-rs searches: $XDG_DATA_HOME/espeak-ng-data, or
#                    ~/.local/share/espeak-ng-data
#   --repo OWNER/NAME   default eugenehp/espeak-ng-rs
#   --base-url URL   fetch from here instead of GitHub (a mirror, or a local directory as file://...)
#
# Every file is checked against the release's SHA256SUMS. Existing files in
# the destination are replaced; others are left alone, so dictionaries can be
# added to a directory a run at a time.
set -eu

repo=eugenehp/espeak-ng-rs
version=latest
langs=
base=
dest=${XDG_DATA_HOME:-$HOME/.local/share}/espeak-ng-data

while [ $# -gt 0 ]; do
  case $1 in
    --lang) langs=$2; shift 2 ;;
    --version) version=$2; shift 2 ;;
    --dest) dest=$2; shift 2 ;;
    --repo) repo=$2; shift 2 ;;
    --base-url) base=$2; shift 2 ;;
    -h|--help) sed -n '2,/^set -eu/p' "$0" | sed '$d; s/^# \{0,1\}//'; exit 0 ;;
    *) echo "get-espeak-ng-data: unknown option $1" >&2; exit 2 ;;
  esac
done

if [ -z "$base" ]; then
  if [ "$version" = latest ]; then
    base=https://github.com/$repo/releases/latest/download
  else
    base=https://github.com/$repo/releases/download/$version
  fi
fi

fetch() { # url, file
  case $1 in
    file://*) cp "${1#file://}" "$2" ;;
    *) if command -v curl >/dev/null 2>&1; then curl -fsSL --retry 3 -o "$2" "$1"
       elif command -v wget >/dev/null 2>&1; then wget -q -O "$2" "$1"
       else echo "get-espeak-ng-data: needs curl or wget" >&2; exit 1; fi ;;
  esac
}

sha256() {
  if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1" | cut -d' ' -f1
  else shasum -a 256 "$1" | cut -d' ' -f1; fi
}

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT INT TERM

get() { # asset name -> $tmp/name, verified
  fetch "$base/$1" "$tmp/$1" || { echo "get-espeak-ng-data: cannot download $base/$1" >&2; exit 1; }
  want=$(awk -v f="$1" '$2 == f || $2 == "*" f { print $1 }' "$tmp/SHA256SUMS")
  if [ -z "$want" ]; then echo "get-espeak-ng-data: $1 is not in this release" >&2; exit 1; fi
  if [ "$(sha256 "$tmp/$1")" != "$want" ]; then echo "get-espeak-ng-data: checksum mismatch for $1" >&2; exit 1; fi
}

fetch "$base/SHA256SUMS" "$tmp/SHA256SUMS" ||
  { echo "get-espeak-ng-data: no release data at $base" >&2; exit 1; }

mkdir -p "$dest"
if [ -z "$langs" ]; then
  get espeak-ng-data.tar.gz
  tar -xzf "$tmp/espeak-ng-data.tar.gz" -C "$tmp"
else
  get espeak-ng-data-core.tar.gz
  tar -xzf "$tmp/espeak-ng-data-core.tar.gz" -C "$tmp"
  for lang in $(echo "$langs" | tr ',' ' '); do
    get "${lang}_dict"
    cp "$tmp/${lang}_dict" "$tmp/espeak-ng-data/"
  done
fi
cp -R "$tmp/espeak-ng-data/." "$dest/"

echo "eSpeak NG data installed in $dest"
case $dest in
  "${XDG_DATA_HOME:-$HOME/.local/share}/espeak-ng-data") ;;
  *) echo "point espeak-ng-rs at it with ESPEAK_DATA_PATH=$dest or --path $dest" ;;
esac
