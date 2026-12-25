# espeak-ng-ffi — C ABI for espeak-ng-rs

`libespeak_ng_rs` (shared and static) and [`include/espeak_ng_rs.h`](include/espeak_ng_rs.h):
a small C API over [espeak-ng-rs](https://github.com/eugenehp/espeak-ng-rs),
eSpeak NG text-to-speech in pure Rust, with the data for every language built
in. It is what the Go, C#, Swift, Java, Kotlin, Ruby and Zig bindings load.

```bash
cargo build --release -p espeak-ng-ffi        # in bindings/
cc -Iinclude app.c -L../target/release -lespeak_ng_rs
```

```c
#include "espeak_ng_rs.h"

EspeakRsEngine *tts = espeak_rs_engine_new("en", NULL);      /* NULL: the built-in data */
char *ipa = espeak_rs_text_to_phonemes(tts, "hello world");  /* "həlˈəʊ wˈɜːld" */
espeak_rs_string_free(ipa);

int16_t *pcm; size_t len; uint32_t rate;
espeak_rs_synth(tts, "Hello world.", &pcm, &len, &rate);
espeak_rs_samples_free(pcm, len);
espeak_rs_engine_free(tts);
```

Symbols are prefixed `espeak_rs_`, so the library can sit next to the C
`libespeak-ng`. Engines are independent (no global state); failing calls
return a status and leave a message in `espeak_rs_last_error()`; everything
the library allocates has a matching `espeak_rs_*_free`. Also: streaming with
a callback, word events, the voice list, parameters and voice presets.
[`examples/smoke.c`](examples/smoke.c) exercises all of it.

To replace eSpeak NG's own API (`speak_lib.h`) instead, see
[`../compat`](../compat), a drop-in `libespeak-ng`.

MIT OR Apache-2.0; the embedded eSpeak NG data is GPL-3.0-or-later.
