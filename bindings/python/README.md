# espeak-ng for Python

[eSpeak NG](https://github.com/espeak-ng/espeak-ng) text-to-speech in pure
Rust ([espeak-ng-rs](https://github.com/eugenehp/espeak-ng-rs)): text to IPA
and to 16-bit PCM, in 100+ languages. The data for every language is bundled,
so there is nothing else to install — no system eSpeak NG, no C library.

```bash
pip install espeak-ng
```

```python
from espeak_ng import EspeakNg

tts = EspeakNg("en", rate=170)
tts.text_to_phonemes("hello world")          # 'həlˈəʊ wˈɜːld'

pcm = tts.synth("Hello world.")              # bytes: int16 LE mono at tts.sample_rate
open("hello.wav", "wb").write(tts.synth_wav("Hello world."))
samples = tts.synth_numpy("Hello world.")    # numpy int16 array (pip install espeak-ng[numpy])

for chunk in tts.stream(long_text):          # first chunk after the first sentence
    player.write(chunk)

pcm, words = tts.synth_with_word_events("The quick brown fox.")
for w in words:                              # for highlighting text as it is spoken
    print(w.text, w.offset, w.start_ms, w.end_ms)

tts.voice = "de"                             # switch voice; also .rate .pitch .volume .range .word_gap
```

`list_voices()` returns every installed voice. Synthesis releases the GIL, so
engines on different threads run in parallel; one engine serialises its calls.

The library is MIT OR Apache-2.0. The bundled eSpeak NG data is
GPL-3.0-or-later, so a distribution that includes it is subject to the GPL.

## Building

```bash
pip install maturin
maturin develop --release        # into the current virtualenv
maturin build --release          # a wheel in ../target/wheels
pytest tests
```
