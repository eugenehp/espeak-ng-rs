'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const espeak = require('..');

test('presets', () => {
  assert.deepEqual(espeak.presets(), ['default', 'natural', 'clear', 'warm', 'female']);
  const plain = new espeak.EspeakNg('en');
  const natural = new espeak.EspeakNg('en', { preset: 'natural' });
  assert.equal(natural.rate, 165);
  assert.notDeepEqual(natural.synth('Hello world.'), plain.synth('Hello world.'));
  natural.setPreset('default');
  assert.deepEqual(natural.synth('Hello world.'), plain.synth('Hello world.'));
  assert.equal(new espeak.EspeakNg('en', { preset: 'natural', rate: 200 }).rate, 200);
  assert.throws(() => new espeak.EspeakNg('en', { preset: 'robot' }), /unknown preset/);
});
