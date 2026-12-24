// Runs `espeak-ng-web.wasm` (see `site/wasm`) off the main thread.
//
// The engine is a WASI command that reads its data through `std::fs`; here
// that is an in-memory directory preopened as `/data`. Each request is one
// run of the command: arguments in, text on stdin, IPA or WAV bytes on stdout.
// A `stream` run's stdout is framed, and each clause is posted to the page as
// soon as its frame is complete, while the engine renders the next.

import {
	ConsoleStdout,
	Directory,
	File,
	OpenFile,
	PreopenDirectory,
	WASI,
	type Inode
} from '@bjorn3/browser_wasi_shim';
import type { Manifest, Request, Response } from './engine';

let module: WebAssembly.Module;
let manifest: Manifest;
let dataUrl: URL;
/** The top level of `/data`; dictionaries are added as voices need them. */
const root = new Map<string, Inode>();

async function fetchBytes(rel: string): Promise<Uint8Array> {
	const res = await fetch(new URL(rel, dataUrl));
	if (!res.ok) throw new Error(`${rel}: HTTP ${res.status}`);
	return new Uint8Array(await res.arrayBuffer());
}

/** Turn `a/b/c` paths and their contents into nested WASI directories. */
function tree(files: [string, Uint8Array][]): Map<string, Inode> {
	type Node = Map<string, Node | Uint8Array>;
	const top: Node = new Map();
	for (const [rel, bytes] of files) {
		const parts = rel.split('/');
		let dir = top;
		for (const part of parts.slice(0, -1)) {
			if (!dir.has(part)) dir.set(part, new Map());
			dir = dir.get(part) as Node;
		}
		dir.set(parts[parts.length - 1], bytes);
	}
	const convert = (node: Node): Map<string, Inode> =>
		new Map(
			[...node].map(([name, v]) => [
				name,
				v instanceof Map ? new Directory(convert(v)) : new File(v, { readonly: true })
			])
		);
	return convert(top);
}

async function init(wasmUrl: string, manifestUrl: string): Promise<Manifest> {
	dataUrl = new URL('.', manifestUrl);
	const [mod, man] = await Promise.all([
		WebAssembly.compileStreaming(fetch(wasmUrl)),
		fetch(manifestUrl).then((r) => r.json() as Promise<Manifest>)
	]);
	module = mod;
	manifest = man;
	const files = await Promise.all(
		manifest.shared.map(async (rel) => [rel, await fetchBytes(rel)] as [string, Uint8Array])
	);
	for (const [name, inode] of tree(files)) root.set(name, inode);
	return manifest;
}

async function ensureDicts(voice: string) {
	const entry = manifest.voices.find((v) => v.id === voice);
	if (!entry) throw new Error(`unknown voice: ${voice}`);
	await Promise.all(
		entry.dicts
			.filter((d) => !root.has(d))
			.map(async (d) => root.set(d, new File(await fetchBytes(d), { readonly: true })))
	);
}

function concat(chunks: Uint8Array[]): Uint8Array {
	const out = new Uint8Array(chunks.reduce((n, c) => n + c.length, 0));
	let at = 0;
	for (const c of chunks) {
		out.set(c, at);
		at += c.length;
	}
	return out;
}

/**
 * Parses a `stream` run's stdout (a `u32` sample rate, then `u32`-length PCM
 * frames, all little-endian) as it arrives in arbitrary pieces, and posts each
 * complete frame.
 */
function streamer(id: number, started: number) {
	let pending: Uint8Array = new Uint8Array(0);
	let sampleRate = 0;
	return (bytes: Uint8Array) => {
		pending = concat([pending, bytes]);
		const view = new DataView(pending.buffer);
		let at = 0;
		if (!sampleRate && pending.length >= 4) {
			sampleRate = view.getUint32(0, true);
			at = 4;
		}
		while (sampleRate && pending.length - at >= 4) {
			const len = view.getUint32(at, true);
			if (pending.length - at - 4 < len) break;
			const pcm = new Int16Array(len / 2);
			new Uint8Array(pcm.buffer).set(pending.subarray(at + 4, at + 4 + len));
			at += 4 + len;
			const ms = performance.now() - started;
			self.postMessage({ id, ok: true, mode: 'chunk', pcm, sampleRate, ms } satisfies Response, {
				transfer: [pcm.buffer]
			});
		}
		pending = pending.slice(at);
	};
}

async function run(req: Extract<Request, { type: 'run' }>): Promise<Response> {
	await ensureDicts(req.voice);
	const started = performance.now();
	const stream = req.mode === 'stream' ? streamer(req.id, started) : undefined;
	const stdout: Uint8Array[] = [];
	const stderr: Uint8Array[] = [];
	const voice = req.variant ? `${req.voice}+${req.variant}` : req.voice;
	const wasi = new WASI(
		['espeak-ng-web', req.mode, voice, String(req.rate), String(req.pitch)],
		[],
		[
			new OpenFile(new File(new TextEncoder().encode(req.text))),
			new ConsoleStdout((b) => (stream ? stream(b) : stdout.push(b.slice()))),
			new ConsoleStdout((b) => stderr.push(b.slice())),
			new PreopenDirectory('/data', root)
		],
		{ debug: false }
	);
	const instance = await WebAssembly.instantiate(module, { wasi_snapshot_preview1: wasi.wasiImport });
	const code = wasi.start(instance as { exports: { memory: WebAssembly.Memory; _start: () => unknown } });
	const ms = performance.now() - started;
	if (code !== 0) throw new Error(new TextDecoder().decode(concat(stderr)).trim() || `exit ${code}`);
	if (req.mode === 'stream') return { id: req.id, ok: true, mode: 'stream', ms };
	const bytes = concat(stdout);
	return req.mode === 'ipa'
		? { id: req.id, ok: true, mode: 'ipa', ipa: new TextDecoder().decode(bytes), ms }
		: { id: req.id, ok: true, mode: 'wav', wav: bytes.buffer as ArrayBuffer, ms };
}

self.onmessage = async (e: MessageEvent<Request>) => {
	const req = e.data;
	try {
		if (req.type === 'init') {
			const m = await init(req.wasmUrl, req.manifestUrl);
			self.postMessage({ id: req.id, ok: true, mode: 'init', manifest: m } satisfies Response);
		} else {
			const res = await run(req);
			const transfer = res.ok && res.mode === 'wav' ? [res.wav] : [];
			self.postMessage(res, { transfer });
		}
	} catch (err) {
		self.postMessage({ id: req.id, ok: false, error: String((err as Error)?.message ?? err) } satisfies Response);
	}
};
