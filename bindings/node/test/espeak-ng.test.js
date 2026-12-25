'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const espeak = require('..');

test('version and data', () => {
  assert.equal(espeak.version(), '0.4.0');
  assert.equal(espeak.hasBundledData(), true);
});

test('ipa', () => {
  assert.equal(new espeak.EspeakNg('en').textToPhonemes('hello world'), 'həlˈəʊ wˈɜːld');
  assert.equal(espeak.textToIpa('schön', 'de'), 'ʃˈøːn');
});

test('parameters', () => {
  const tts = new espeak.EspeakNg('en', { rate: 200, pitch: 60 });
  assert.deepEqual([tts.rate, tts.pitch, tts.volume], [200, 60, 100]);
  tts.rate = 120;
  const slow = tts.synth('Hello world.').length;
  tts.rate = 300;
  assert.ok(tts.synth('Hello world.').length < slow);
  tts.voice = 'de';
  assert.equal(tts.voice, 'de');
});

test('synth, async and wav', async () => {
  const tts = new espeak.EspeakNg();
  const pcm = tts.synth('Hello world.');
  assert.ok(pcm instanceof Int16Array && pcm.length > 5000);
  assert.equal(tts.sampleRate, 22050);
  assert.deepEqual(await tts.synthAsync('Hello world.'), pcm);
  const wav = espeak.toWav(pcm, tts.sampleRate);
  assert.equal(wav.toString('ascii', 0, 4), 'RIFF');
  assert.equal(wav.length, 44 + pcm.length * 2);
});

test('streaming matches synth, and stops', () => {
  const tts = new espeak.EspeakNg();
  const text = 'One. Two, three. Four?';
  const chunks = [];
  assert.equal(tts.synthStreaming(text, (c) => { chunks.push(c); }), true);
  assert.ok(chunks.length > 1);
  const joined = Int16Array.from(chunks.flatMap((c) => Array.from(c)));
  assert.deepEqual(joined, tts.synth(text));

  let n = 0;
  assert.equal(tts.synthStreaming(text, () => { n++; return true; }), false);
  assert.equal(n, 1);
  assert.throws(() => tts.synthStreaming(text, () => { throw new Error('boom'); }), /boom/);
});

test('word events use JS string offsets', async () => {
  const text = 'Schöne Grüße 👋 aus Köln.';
  const tts = new espeak.EspeakNg('de');
  for (const r of [tts.synthWithWordEvents(text), await tts.synthWithWordEventsAsync(text)]) {
    const words = r.words.map((w) => w.text);
    assert.ok(words.includes('Köln'), words.join(','));
    for (const w of r.words) assert.equal(text.slice(w.offset, w.offset + w.length), w.text);
  }
});

test('voices and errors', () => {
  const voices = espeak.listVoices();
  assert.ok(voices.length > 100);
  assert.ok(voices.some((v) => v.language === 'en-us'));
  assert.throws(() => new espeak.EspeakNg('en', { dataDir: '/no/such/dir' }), /not found/);
});
