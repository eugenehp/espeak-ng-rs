#!/bin/sh
# install.sh - install espeak-ng-rs's drop-in libespeak-ng.
#
#   ./install.sh [PREFIX]        # default ~/.local
#
# Builds the library (cargo build --release -p espeak-ng-compat) unless it is
# already built, then installs, under PREFIX:
#
#   lib/libespeak-ng.so.1 (+ libespeak-ng.so)        Linux
#   lib/libespeak-ng.1.dylib (+ libespeak-ng.dylib)  macOS
#   lib/libespeak-ng.a
#   include/espeak-ng/{speak_lib.h,espeak_ng.h,encoding.h}
#   lib/pkgconfig/espeak-ng.pc
#
# so `cc app.c $(pkg-config --cflags --libs espeak-ng)` and existing builds
# link against it, and programs already linked against libespeak-ng load it
# when PREFIX/lib comes first on the library path.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
prefix=${1:-$HOME/.local}
target=$here/../target/release

case $(uname -s) in
  Darwin) built=libespeak_ng_compat.dylib; name=libespeak-ng.1.dylib; link=libespeak-ng.dylib ;;
  *)      built=libespeak_ng_compat.so;    name=libespeak-ng.so.1;    link=libespeak-ng.so ;;
esac

if [ ! -f "$target/$built" ]; then
  (cd "$here/.." && cargo build --release -p espeak-ng-compat)
fi

mkdir -p "$prefix/lib/pkgconfig" "$prefix/include/espeak-ng"
cp "$target/$built" "$prefix/lib/$name"
ln -sf "$name" "$prefix/lib/$link"
cp "$target/libespeak_ng_compat.a" "$prefix/lib/libespeak-ng.a"
cp "$here"/include/espeak-ng/*.h "$prefix/include/espeak-ng/"
version=$(sed -n 's/^version *= *"\([^"]*\)".*/\1/p' "$here/../Cargo.toml" | head -1)
cat > "$prefix/lib/pkgconfig/espeak-ng.pc" <<PC
prefix=$prefix
libdir=\${prefix}/lib
includedir=\${prefix}/include

Name: espeak-ng
Description: eSpeak NG text-to-speech (espeak-ng-rs $version, drop-in libespeak-ng)
Version: 1.53.0
Libs: -L\${libdir} -lespeak-ng
Libs.private: -lpthread -ldl -lm
Cflags: -I\${includedir}
PC

echo "libespeak-ng (espeak-ng-rs $version) installed in $prefix"
echo "  build:   cc app.c \$(PKG_CONFIG_PATH=$prefix/lib/pkgconfig pkg-config --cflags --libs espeak-ng)"
case $(uname -s) in
  Darwin) echo "  run existing programs with it: DYLD_LIBRARY_PATH=$prefix/lib program" ;;
  *)      echo "  run existing programs with it: LD_LIBRARY_PATH=$prefix/lib program" ;;
esac
