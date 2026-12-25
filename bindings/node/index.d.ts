/** Options for `new EspeakNg(voice, options)`. */
export interface EngineOptions {
  /** Data directory; defaults to the bundled data. */
  dataDir?: string;
  /** Words per minute, 80–450 (default 175). */
  rate?: number;
  /** 0–100 (default 50). */
  pitch?: number;
  /** 0–200 (default 100). */
  volume?: number;
  /** Pitch range, 0–100 (default 50). */
  range?: number;
  /** Voice preset: "natural", "clear", "warm", "female" ("default" = eSpeak NG's own). */
  preset?: 'default' | 'natural' | 'clear' | 'warm' | 'female';
}

/** One spoken word: its place in the text and in the audio. */
export interface WordEvent {
  /** The word as written in the input. */
  text: string;
  index: number;
  /** Offset in the input, in UTF-16 code units (JS string indices). */
  offset: number;
  /** Length in UTF-16 code units. */
  length: number;
  startSample: number;
  endSample: number;
  startMs: number;
  endMs: number;
}

/** Audio plus its word timings. */
export interface SynthResult {
  samples: Int16Array;
  sampleRate: number;
  words: WordEvent[];
}

/** One installed voice. */
export interface Voice {
  name: string;
  /** Language tag to pass to `new EspeakNg`, e.g. `en-us`. */
  language: string;
  identifier: string;
  gender?: 'M' | 'F';
  age?: number;
}

/** A text-to-speech engine: a voice, its parameters and its data. */
export declare class EspeakNg {
  constructor(voice?: string, options?: EngineOptions);
  voice: string;
  rate: number;
  pitch: number;
  volume: number;
  range: number;
  /** Pause between words, in units of 10 ms. */
  wordGap: number;
  /** Apply a voice preset. */
  setPreset(name: 'default' | 'natural' | 'clear' | 'warm' | 'female'): void;
  readonly sampleRate: number;
  /** The IPA transcription of `text`. */
  textToPhonemes(text: string): string;
  /** `text` as 16-bit mono PCM at `sampleRate`, blocking. */
  synth(text: string): Int16Array;
  /** As `synth`, on the libuv threadpool. */
  synthAsync(text: string): Promise<Int16Array>;
  synthWithWordEvents(text: string): SynthResult;
  synthWithWordEventsAsync(text: string): Promise<SynthResult>;
  /**
   * Calls `callback` with each chunk as soon as it is rendered (the chunks
   * add up to `synth(text)`); returning `true` stops. Returns `false` if stopped.
   */
  synthStreaming(text: string, callback: (chunk: Int16Array, isFinal: boolean) => boolean | void): boolean;
}

/** The voices under `dataDir` (default: the bundled data), by language. */
export declare function listVoices(dataDir?: string): Voice[];
/** Serve `data` as the data file at `path`, from memory, ahead of the disk. */
export declare function addDataFile(path: string, data: Uint8Array): void;
export declare function version(): string;
/** The voice presets' names. */
export declare function presets(): string[];
export declare function hasBundledData(): boolean;
/** `samples` as a complete 16-bit mono WAV file. */
export declare function toWav(samples: Int16Array, sampleRate: number): Buffer;
/** The IPA transcription of `text` in `voice`. */
export declare function textToIpa(text: string, voice?: string): string;
