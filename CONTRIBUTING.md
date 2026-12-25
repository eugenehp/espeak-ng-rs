# Contributing to espeak-ng-rs

Thank you for your interest in improving espeak-ng-rs! Bug reports, parity fixes,
tests, documentation and new language coverage are all welcome.

This guide covers how the project works and what a good change looks like.

## Table of contents

- [Guiding principle: C is the oracle](#guiding-principle-c-is-the-oracle)
- [Reporting a bug](#reporting-a-bug)
- [Setting up](#setting-up)
- [Building the C oracle](#building-the-c-oracle)
- [Making a change](#making-a-change)
- [Code style](#code-style)
- [Testing](#testing)
- [Language data](#language-data)
- [Pull requests](#pull-requests)
- [License](#license)

## Guiding principle: C is the oracle

espeak-ng-rs is a port, not a reinterpretation. For any input, the right output
is whatever upstream [eSpeak NG](https://github.com/espeak-ng/espeak-ng)
produces with the same data. This includes its quirks.

- A fix should make the port behave **more like C**, not "more correct" by some
  other standard. If you think eSpeak NG itself is wrong, report it
  [upstream](https://github.com/espeak-ng/espeak-ng/issues).
- Expected values in tests come from a real C build, not from memory or a
  dictionary.
- Known differences are tracked in [`GAPS.md`](GAPS.md). If your change closes
  or narrows a gap, update that file.

## Reporting a bug

Before opening an issue, search [existing issues](https://github.com/eugenehp/espeak-ng-rs/issues).
A useful report includes:

- the exact input text and voice (`-v en-us`, `-v fr`, …)
- the port's output and C eSpeak NG's output for the same input, for example:

  ```bash
  espeak-ng-rs -q -x -v <voice> "<text>"
  espeak-ng    -q -x -v <voice> "<text>"   # upstream C
  ```

- the crate version (`espeak-ng-rs --version`) and, if you know it, the upstream
  eSpeak NG version or commit you compared against
- for audio problems, a short description of what sounds wrong. A WAV from both
  engines is even better.

A crash or panic on any input is always a bug. Please include the input that
triggers it.

## Setting up

You need a stable Rust toolchain ([rustup](https://rustup.rs/)). The repository
includes the compiled eSpeak NG data in `espeak-ng-data/`, so no system
eSpeak NG installation is required.

```bash
git clone https://github.com/eugenehp/espeak-ng-rs
cd espeak-ng-rs
cargo build
cargo test
```

Optional tools:

| Tool                                        | Needed for                                   |
|---------------------------------------------|----------------------------------------------|
| `libespeak-ng-dev` + `pkg-config`           | `--features c-oracle` (FFI comparison)       |
| `cmake`, a C compiler, `curl`/`wget`, `tar` | `--features bundled-espeak`                  |
| nightly Rust + `cargo-fuzz`                 | running the fuzzers                          |
| Python 3                                    | scripts in [`scripts/`](scripts/)            |
| Node.js                                     | the project site in [`site/`](site/)         |

## Building the C oracle

To compare against current upstream behaviour, build eSpeak NG from source:

```bash
git clone --depth 1 https://github.com/espeak-ng/espeak-ng /tmp/espeak-up
cd /tmp/espeak-up
cmake -B build -DCMAKE_BUILD_TYPE=Release \
      -DUSE_MBROLA=OFF -DUSE_LIBSONIC=OFF -DUSE_LIBPCAUDIO=OFF
cmake --build build
```

Run it against its own data:

```bash
ESPEAK_DATA_PATH=/tmp/espeak-up/build /tmp/espeak-up/build/src/espeak-ng -q -x -v en "hello"
```

The test harness picks up the same binary through `ESPEAK_NG_BIN`:

```bash
ESPEAK_NG_BIN=/tmp/espeak-up/build/src/espeak-ng \
  cargo test --test oracle_comparison -- --nocapture
```

For bulk comparisons across every shipped language, use
[`scripts/oracle_sweep.py`](scripts/oracle_sweep.py). Its header documents the
`record` / `compare --baseline` workflow, which shows exactly which cases a change
fixed or broke.

## Making a change

1. **Open or find an issue** for anything bigger than a small fix, so the
   approach can be discussed first.
2. **Write a failing test first.** Put it in an existing file under
   [`tests/`](tests/) that covers the same feature, or add a new file named
   after the behaviour (e.g. `tests/french_number_liaison.rs`). Take the expected
   value from C.
3. **Port the C logic.** When you mirror a C function, name it in a comment
   (e.g. `// C: SetWordStress() in dictionary.c`) so the next reader can compare
   the two.
4. **Check for regressions** with `cargo test` and, for text changes, an
   oracle sweep before and after.
5. **Update the docs:** add a line under *Unreleased* in
   [`CHANGELOG.md`](CHANGELOG.md), update [`GAPS.md`](GAPS.md) if parity changed,
   and update the README or rustdoc if public behaviour changed.

## Code style

- Format the code you change with `rustfmt`. The tree isn't fully
  `cargo fmt`-clean yet, so don't reformat unrelated files in the same PR.
- Lint with `cargo clippy --lib --bins`. CI fails on denied lints.
- **The library must never panic on any input or any data file.** Clippy denies
  `unwrap_used` and `indexing_slicing` outside tests. Use `get`, `?`, or the
  bounded helpers in `src/bytes.rs`. When an index cannot go out of bounds, add
  `#[expect(...)]` with a comment saying why.
- **No `unsafe`.** The crate is `#![forbid(unsafe_code)]`, and the only exception
  is the FFI behind the `c-oracle` feature.
- Arithmetic overflow fails tests (`overflow-checks = true` in the test profile).
  Use explicit `wrapping_*` / `saturating_*` where C relies on wrap-around.
- Keep the public API documented. Every new public item needs rustdoc, and
  examples should match real output (`tests/readme_examples.rs` pins the
  README's IPA examples).
- Avoid new dependencies in the core library. Optional integrations belong
  behind a feature flag, like `rayon` (`parallel`) and `tokio` (`tokio-runtime`).

## Testing

```bash
cargo test                                         # everything that needs no C
cargo test --test <name>                           # one integration test file
cargo test --features c-oracle                     # FFI comparison (libespeak-ng)
cargo test --features "c-oracle,bundled-espeak"    # what CI runs
cargo test --features bundled-data                 # embedded-data path
```

Oracle tests skip with a `[SKIP]` notice when no C engine is available, so the
default suite passes on any machine. Run them with C available before submitting
a change that affects text or audio output.

### Fuzzing

The dictionary loader, phoneme table loader and text pipeline are fuzzed in CI.
To run a target locally:

```bash
cargo +nightly fuzz run text_to_ipa      # or: dictionary, phontab
```

If the fuzzer finds a crash, add the input as a regression test in
`tests/crash_safety.rs` or `tests/fuzz_parsers.rs` along with the fix.

### Benchmarks

Changes on the synthesis or lookup hot paths should not regress performance:

```bash
./benches/bench.sh --filter <group>
```

See [`BENCHMARK.md`](BENCHMARK.md) for the groups and the latest results.

## Language data

- `espeak-ng-data/` is a compiled copy of upstream data. **Don't hand-edit
  compiled files.** Fix pronunciation rules upstream in eSpeak NG's
  `dictsource/`, then refresh the bundle from a new upstream build.
- The `data-crates/` crates and the per-language Cargo features are generated by
  [`scripts/generate_dict_crates.py`](scripts/generate_dict_crates.py). After
  refreshing the data, re-run the script instead of editing the generated
  sections (`# BEGIN generated …`) by hand.
- When you refresh the data, record the upstream commit in the README and
  `GAPS.md`.

## Pull requests

- Keep pull requests focused: one fix or feature each.
- Explain **what changed and why**, and link the issue. For parity work, include
  before/after numbers (oracle sweep counts, or the specific inputs that now
  match C).
- Make sure `cargo clippy --lib --bins` and `cargo test` pass.
- Expect review feedback. Bit-exactness questions sometimes need a careful look
  at the C source.

Releases are published by the maintainer. The process is described in
[`PUBLISHING.md`](PUBLISHING.md).

## License

The `espeak-ng` crate is licensed under either of the
[Apache License, Version 2.0](LICENSE-APACHE) or the [MIT license](LICENSE-MIT),
at your option. Unless you explicitly state otherwise, any contribution
intentionally submitted for inclusion in it, as defined in the Apache-2.0
license, shall be dual licensed as above, without any additional terms or
conditions.

Contributions must be your own work, or work you have the right to submit under
those terms. Code ported from eSpeak NG must be a rewrite, not copied C
source.

The eSpeak NG data in `espeak-ng-data/` and the `espeak-ng-data-*` crates is
eSpeak NG's, under [GPL-3.0-or-later](LICENSE-GPL); changes to it are
contributed under that license.
