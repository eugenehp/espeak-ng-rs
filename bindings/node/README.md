# espeak-ng for Node.js

[eSpeak NG](https://github.com/espeak-ng/espeak-ng) text-to-speech in pure
Rust ([espeak-ng-rs](https://github.com/eugenehp/espeak-ng-rs)), as a native
Node.js addon: text to IPA and to 16-bit PCM in 100+ languages, with every
language's data built in — no system eSpeak NG to install.

```js
const { EspeakNg, toWav } = require('espeak-ng');

const tts = new EspeakNg('en', { rate: 170 });      // or { preset: 'natural' }
tts.textToPhonemes('hello world');                   // 'həlˈəʊ wˈɜːld'

const pcm = await tts.synthAsync('Hello world.');    // Int16Array, on the libuv threadpool
require('fs').writeFileSync('hello.wav', toWav(pcm, tts.sampleRate));

tts.synthStreaming(longText, (chunk, isFinal) => { speaker.write(chunk); });
const { words } = await tts.synthWithWordEventsAsync('The quick brown fox.');
```

TypeScript types are in [`index.d.ts`](index.d.ts). Word offsets are JS
string indices.

## Building

```bash
npm install && npm run build       # napi build --platform --release
npm test
```

MIT OR Apache-2.0; the embedded eSpeak NG data is GPL-3.0-or-later.
