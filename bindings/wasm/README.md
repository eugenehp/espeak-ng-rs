# espeak-ng-wasm — espeak-ng-rs in the browser

[eSpeak NG](https://github.com/espeak-ng/espeak-ng) text-to-speech in pure
Rust ([espeak-ng-rs](https://github.com/eugenehp/espeak-ng-rs)) as a
wasm-bindgen module of about 0.8 MB, for browsers and other JavaScript
runtimes. A page has no filesystem, so the data files a voice needs are handed
over in memory first (or build with `--features bundled-data` to embed all of
them, about 30 MB).

```bash
wasm-pack build --release --target web
```

```js
import init, { EspeakNg, addDataFile, sharedDataFiles } from './pkg/espeak_ng_wasm.js';

await init();
const base = 'https://example.com/espeak-ng-data/';
const files = [...sharedDataFiles(), 'en_dict', 'lang/gmw/en', 'lang/gmw/en-US'];
await Promise.all(files.map(async (f) => {
  addDataFile('/espeak-ng-data/' + f, new Uint8Array(await (await fetch(base + f)).arrayBuffer()));
}));

const tts = new EspeakNg('en-us');
tts.textToPhonemes('hello');                        // IPA
const pcm = tts.synth('Hello from the browser.');   // Int16Array at tts.sampleRate
```

Each GitHub release carries the data files (`espeak-ng-data-core.zip` and
every `<lang>_dict`) to host next to the page.

MIT OR Apache-2.0; eSpeak NG's data is GPL-3.0-or-later.
