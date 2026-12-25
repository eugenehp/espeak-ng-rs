# libespeak-ng, in Rust

A drop-in replacement for eSpeak NG's C library. It exports the whole public
C API: `speak_lib.h` (`espeak_*`), `espeak_ng.h` (`espeak_ng_*`) and
`encoding.h`, with the same names, types, struct layouts and calling
conventions, and runs espeak-ng-rs underneath. Programs written for
`libespeak-ng` build against it unchanged, and programs already linked against
`libespeak-ng` run on it when it comes first on the library path. The data for
every language is built in, so it needs no `espeak-ng-data` installed.

## Install

```bash
cd bindings
compat/install.sh ~/.local         # builds, then installs lib/, include/espeak-ng/, lib/pkgconfig/espeak-ng.pc
```

`install.sh` installs the library under the names C programs link against:
`libespeak-ng.so.1` (soname `libespeak-ng.so.1`) on Linux,
`libespeak-ng.1.dylib` (install name `@rpath/libespeak-ng.1.dylib`,
compatibility version 3.0.0) on macOS, and `libespeak-ng.a`. It also installs
headers and an `espeak-ng.pc`.

## Use

Build existing code against it, unchanged:

```bash
cc app.c $(PKG_CONFIG_PATH=~/.local/lib/pkgconfig pkg-config --cflags --libs espeak-ng)
```

Run a program already linked against the C library with this one instead, no
rebuild:

```bash
LD_LIBRARY_PATH=~/.local/lib some-program      # Linux
DYLD_LIBRARY_PATH=~/.local/lib some-program    # macOS
```

On Windows cargo writes `espeak_ng_compat.dll` with its import library
`libespeak_ng_compat.dll.a`. Link against those, or rename the DLL to the name
your program loads (`libespeak-ng.dll`) and create a matching import library
with `dlltool`.

## How it was checked

[`tests/compat_test.c`](tests/compat_test.c) works through the API: phoneme
translation (IPA, ASCII mnemonics, separators, ties, wide-character input),
synchronous synthesis with its buffers and events, parameters, voice listing
and selection, status messages, asynchronous synthesis with
`espeak_Synchronize`/`espeak_Cancel`, and the text decoder. It is compiled
against eSpeak NG's own headers and run on the C library (1.52 on macOS, 1.51
on Ubuntu) and on this one. The transcripts agree on every line except these:

| | C libespeak-ng | here |
|---|---|---|
| END events in SSML | an extra END at the closing `</speak>` | one END at the end |
| Asynchronous mode after `espeak_Terminate` + re-initialisation | the Synthesize calls fail (status 12) | works |
| `espeak_ng_EncodingFromName("koi8-r")` | unknown: names are case-sensitive | KOI8-R: any case |

It was also compiled against the headers in [`include/`](include/), in C and
C++, linked dynamically and statically, and run in place of the C library
without a rebuild (`LD_LIBRARY_PATH` / `DYLD_LIBRARY_PATH`), with the same
transcript each time. Every symbol of the C library's public API is exported.

```bash
cc compat/tests/compat_test.c $(pkg-config --cflags --libs espeak-ng) -o test-c         # the C library
cc compat/tests/compat_test.c -Icompat/include -L<prefix>/lib -lespeak-ng -o test-rs    # this one
diff <(./test-c) <(./test-rs)
```

## Behaviour

- **Output modes.** `AUDIO_OUTPUT_SYNCHRONOUS` renders the text and calls the
  synth callback with buffers of `buflength` ms (60 by default) and their
  events, then once more with `wav == NULL`, as C does.
  `AUDIO_OUTPUT_RETRIEVAL` queues the calls (synthesis, parameter and voice
  changes) and runs them in order on a worker thread; each message ends with
  a `MSG_TERMINATED` event carrying its unique identifier, and `espeak_Cancel`
  delivers one for every message it drops. `AUDIO_OUTPUT_PLAYBACK` initialises,
  so phoneme translation works, but synthesis reports `ENS_AUDIO_ERROR`: this
  library does not drive a sound card.
- **Latency.** A message is rendered whole before its first buffer is
  delivered, because its events are only known then. C delivers the first
  buffer sooner.
- **Events.** WORD (numbered from 1), SENTENCE, END (one per clause), MARK
  (placed at the word that follows it) and SAMPLERATE (one per voice change)
  events, with C's 1-based character positions. PHONEME and `<audio>` PLAY
  events are not produced.
- **Data.** `espeak_Initialize(…, path, …)` uses `path/espeak-ng-data`, or
  `path` itself. NULL means `ESPEAK_DATA_PATH`, then the built-in data.
  Translating without selecting a voice first uses English; the C library
  crashes in that case.
- **Not supported.** The data compilers (`espeak_ng_Compile*` return
  `ENS_NOT_SUPPORTED`, `espeak_CompileDictionary` logs that), output hooks and
  `espeak_ng_SetConstF0`.

## Licensing

The library and its headers are MIT OR Apache-2.0. The headers were written
for espeak-ng-rs from the published ABI, not copied from eSpeak NG's (which are
GPL-3.0-or-later). The eSpeak NG data built into the library is
GPL-3.0-or-later, so a distribution that includes it is subject to the GPL.
Build with `--no-default-features` and pass a data path to keep it separate.
