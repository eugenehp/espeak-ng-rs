# Language bindings

espeak-ng-rs for languages other than Rust. Every binding offers the same
engine — text to IPA, synthesis to 16-bit mono PCM (22 050 Hz), streaming
chunk by chunk, per-word timings, voice listing, the speech parameters, and
the voice presets (`natural`, `clear`, `warm`, `female`) —
and every one is built with the data for all languages embedded and served from
memory, so nothing else needs installing: no system eSpeak NG, no data
directory. Pass a data directory to use another copy.

| Language | Directory | Built on | Package | Tests |
|---|---|---|---|---|
| C / C++, eSpeak NG's API | [`compat/`](compat/) | Rust: a drop-in `libespeak-ng` | `libespeak-ng` + `speak_lib.h`, `espeak_ng.h`, `encoding.h` | `tests/compat_test.c`, against the C library |
| C / C++ | [`c/`](c/) | Rust (`cdylib` + `staticlib`) | `libespeak_ng_rs` + [`espeak_ng_rs.h`](c/include/espeak_ng_rs.h) | `examples/smoke.c` |
| Python | [`python/`](python/) | Rust, PyO3 (abi3, 3.9+) | `espeak-ng` on PyPI, via maturin | pytest |
| Node.js | [`node/`](node/) | Rust, napi-rs | `espeak-ng` on npm | `node --test` |
| WebAssembly | [`wasm/`](wasm/) | Rust, wasm-bindgen | npm, via wasm-pack | `node --test` |
| Go | [`go/`](go/) | C ABI, cgo | Go module | `go test` |
| C# / .NET | [`csharp/`](csharp/) | C ABI, `LibraryImport` | `EspeakNg.Rs` on NuGet | `dotnet run` |
| Swift | [`swift/`](swift/) | C ABI | Swift package | XCTest |
| Java | [`java/`](java/) | C ABI, FFM API (Java 22+) | Maven artifact | JUnit |
| Kotlin | [`kotlin/`](kotlin/) | the Java binding | Maven artifact | kotlin.test |
| Ruby | [`ruby/`](ruby/) | C ABI, Fiddle | `espeak_ng` gem | minitest |
| Zig | [`zig/`](zig/) | C ABI | Zig package | `zig build test` |

## Building and testing

The Rust crates form a workspace of their own here, kept apart from the root
one so none of them joins the crates.io release. Build the C ABI first; every
binding below it loads `target/release/libespeak_ng_rs`.

```bash
cd bindings
cargo build --release -p espeak-ng-ffi          # target/release/libespeak_ng_rs.{dylib,so,dll,a}

# C
cc -Ic/include c/examples/smoke.c -Ltarget/release -lespeak_ng_rs -o c/smoke && c/smoke

# C/C++ against eSpeak NG's own API: the drop-in libespeak-ng
compat/install.sh /tmp/espeak-ng-rs
cc compat/tests/compat_test.c -I/tmp/espeak-ng-rs/include -L/tmp/espeak-ng-rs/lib -lespeak-ng \
    -Wl,-rpath,/tmp/espeak-ng-rs/lib -o compat/test && compat/test

# Python
cd python && maturin develop --release && pytest tests && cd ..

# Node.js
cargo build --release -p espeak-ng-node
cp target/release/libespeak_ng_node.dylib node/espeak-ng.node   # .so on Linux, .dll on Windows
cd node && node --test && cd ..                 # or: npm install && npm run build && npm test

# WebAssembly
cd wasm && wasm-pack build --release --target nodejs --out-dir pkg-node && node --test && cd ..
#   for browsers: wasm-pack build --release --target web

cd go && go test ./... && cd ..
cd csharp && dotnet run --project EspeakNg.Tests && cd ..
cd swift && swift test && cd ..
cd java && gradle test && cd ..                 # needs JDK 22+
cd kotlin && gradle test && cd ..
cd ruby && ruby test/test_espeak_ng.rb && cd ..
cd zig && zig build test && cd ..
```

On Linux, the C-based bindings find the library through the rpath their build
sets, or `LD_LIBRARY_PATH`; an installed copy is found by name, or through
`ESPEAK_NG_RS_LIB` (Ruby), the `espeakng.library` system property (Java and
Kotlin), `CGO_LDFLAGS` (Go), `ESPEAK_NG_RS_LIB_DIR` (Swift) or `-Dlib-dir`
(Zig).

## Replacing C eSpeak NG

[`compat/`](compat/) is a drop-in `libespeak-ng`: eSpeak NG's own C API
(`speak_lib.h`, `espeak_ng.h`, `encoding.h`, every public symbol) on top of
espeak-ng-rs. Existing C and C++ programs build against it unchanged, and
programs already linked against the C library run on it through
`LD_LIBRARY_PATH` / `DYLD_LIBRARY_PATH`. A test compiled against eSpeak NG's
headers gives the same transcript on both libraries but for three documented
details. See [`compat/README.md`](compat/README.md).

## The C ABI

[`c/include/espeak_ng_rs.h`](c/include/espeak_ng_rs.h) is the contract the
other bindings are written against. Symbols are prefixed `espeak_rs_` so the
library can be linked next to the C `libespeak-ng`. Calls that fail return an
`EspeakRsStatus` (or `NULL`) and leave a message in `espeak_rs_last_error()`;
everything the library allocates has a matching `espeak_rs_*_free`; no panic
crosses the boundary. Keep the header, `c/src/lib.rs` and the bindings in step
when the API changes.

## Text offsets

The C ABI reports word positions as UTF-8 byte offsets. Bindings whose strings
index differently convert: Python reports characters, Node.js and the browser
build UTF-16 code units, Kotlin string indices. The rest keep byte offsets and
offer a helper (`TextIn`, `text(in:)`, `textIn`, `text_in`) to cut the word out.

## In the browser

The wasm build has no filesystem and, by default, no embedded data (all of it
makes a ~30 MB module; without it the module is ~0.8 MB). Fetch the files a
voice needs and register them before creating an engine:

```js
import init, { EspeakNg, addDataFile, sharedDataFiles } from './pkg/espeak_ng_wasm.js';

await init();
const base = 'https://example.com/espeak-ng-data/';
const files = [...sharedDataFiles(), 'en_dict', 'lang/gmw/en', 'lang/gmw/en-US'];
await Promise.all(files.map(async (f) => {
  addDataFile(`/espeak-ng-data/${f}`, new Uint8Array(await (await fetch(base + f)).arrayBuffer()));
}));

const tts = new EspeakNg('en-us');
const pcm = tts.synth('Hello from the browser.');   // Int16Array at tts.sampleRate
```

Build with `--features bundled-data` to skip that step.

## Licensing

The bindings are MIT OR Apache-2.0, like the library. The eSpeak NG data they
embed is GPL-3.0-or-later: a package or application that ships it is subject to
the GPL. Build without the `bundled-data` feature (the C ABI, Python and Node.js
crates have it on by default) and supply a data directory to keep it separate.

## Versions

The bindings carry the library's version. When it changes, update it in
`Cargo.toml` (the `[workspace.package]` here), `node/package.json`,
`csharp/EspeakNg/EspeakNg.csproj`, `java/build.gradle.kts`,
`kotlin/build.gradle.kts`, `ruby/espeak_ng.gemspec` and `ruby/lib/espeak_ng.rb`,
`zig/build.zig.zon`, and the version assertions in the tests
(`grep -rn '0\.4\.0' bindings`). Python takes its version from Cargo.
