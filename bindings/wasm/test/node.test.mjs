// Runs the wasm build under Node, with the data handed over in memory exactly
// as a browser page would.
//
//   wasm-pack build --release --target nodejs --out-dir pkg-node
//   node --test
import test from 'node:test';
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { join, relative } from 'node:path';

const require = createRequire(import.meta.url);
const espeak = require(process.env.ESPEAK_WASM_PKG ?? '../pkg-node');
const data = new URL('../../../espeak-ng-data/', import.meta.url).pathname;

function walk(dir) {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    return statSync(path).isDirectory() ? walk(path) : [path];
  });
}

const files = [
  ...espeak.sharedDataFiles().map((f) => join(data, f)),
  ...walk(join(data, 'lang')),
  ...walk(join(data, 'voices', '!v')),
  join(data, 'en_dict'),
  join(data, 'de_dict'),
];
for (const f of files) espeak.addDataFile(`/espeak-ng-data/${relative(data, f)}`, readFileSync(f));

test('version', () => {
  assert.equal(espeak.version(), '0.4.0');
  assert.equal(espeak.hasBundledData(), false);
});

test('ipa and parameters', () => {
  const tts = new espeak.EspeakNg('en');
  assert.equal(tts.textToPhonemes('hello world'), 'həlˈəʊ wˈɜːld');
  tts.rate = 220;
  assert.equal(tts.rate, 220);
  tts.voice = 'de';
  assert.equal(tts.textToPhonemes('schön'), 'ʃˈøːn');
});

test('synth and streaming', () => {
  const tts = new espeak.EspeakNg('en');
  const text = 'One. Two, three. Four?';
  const pcm = tts.synth(text);
  assert.ok(pcm instanceof Int16Array && pcm.length > 5000);
  assert.equal(tts.sampleRate, 22050);
  const chunks = [];
  assert.equal(tts.synthStreaming(text, (c) => { chunks.push(...c); }), true);
  assert.deepEqual(Int16Array.from(chunks), pcm);
  assert.equal(tts.synthStreaming(text, () => true), false);
  assert.throws(() => tts.synthStreaming(text, () => { throw new Error('boom'); }), /boom/);
});

test('word events', () => {
  const text = 'Schöne Grüße aus Köln.';
  const r = new espeak.EspeakNg('de').synthWithWordEvents(text);
  assert.deepEqual(r.words.map((w) => w.text), ['Schöne', 'Grüße', 'aus', 'Köln']);
  for (const w of r.words) assert.equal(text.slice(w.offset, w.offset + w.length), w.text);
});

test('presets', () => {
  const tts = new espeak.EspeakNg('en');
  const plain = tts.synth('Hello world.');
  tts.setPreset('natural');
  assert.equal(tts.rate, 165);
  assert.notDeepEqual(tts.synth('Hello world.'), plain);
  tts.setPreset('default');
  assert.deepEqual(tts.synth('Hello world.'), plain);
  assert.throws(() => tts.setPreset('robot'), /unknown preset/);
});

test('voices and errors', () => {
  assert.ok(espeak.listVoices().some((v) => v.language === 'en-us'));
  assert.throws(() => new espeak.EspeakNg('en', '/nowhere'), /not found/);
});
