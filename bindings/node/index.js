'use strict';

// Loads the native addon built for this platform: `napi build --platform`
// names it `espeak-ng.<platform>-<arch>[-<abi>].node`; a plain
// `espeak-ng.node` (a local cargo build, copied) is accepted too.

const { existsSync } = require('node:fs');
const { join } = require('node:path');

function abi() {
  if (process.platform === 'linux') {
    const report = process.report && process.report.getReport();
    return report && report.header && report.header.glibcVersionRuntime ? '-gnu' : '-musl';
  }
  return process.platform === 'win32' ? '-msvc' : '';
}

function load() {
  const names = [
    `espeak-ng.${process.platform}-${process.arch}${abi()}.node`,
    'espeak-ng.node',
  ];
  for (const name of names) {
    const path = join(__dirname, name);
    if (existsSync(path)) return require(path);
  }
  throw new Error(
    `espeak-ng: no native addon for ${process.platform}-${process.arch} (looked for ${names.join(', ')})`,
  );
}

const native = load();

/** `samples` as a complete 16-bit mono WAV file. */
function toWav(samples, sampleRate) {
  const data = samples.length * 2;
  const buf = Buffer.alloc(44 + data);
  buf.write('RIFF', 0);
  buf.writeUInt32LE(36 + data, 4);
  buf.write('WAVEfmt ', 8);
  buf.writeUInt32LE(16, 16);
  buf.writeUInt16LE(1, 20); // PCM
  buf.writeUInt16LE(1, 22); // mono
  buf.writeUInt32LE(sampleRate, 24);
  buf.writeUInt32LE(sampleRate * 2, 28);
  buf.writeUInt16LE(2, 32);
  buf.writeUInt16LE(16, 34);
  buf.write('data', 36);
  buf.writeUInt32LE(data, 40);
  Buffer.from(samples.buffer, samples.byteOffset, data).copy(buf, 44);
  return buf;
}

/** The IPA transcription of `text` in `voice`. */
function textToIpa(text, voice = 'en') {
  return new native.EspeakNg(voice).textToPhonemes(text);
}

module.exports = { ...native, toWav, textToIpa };
