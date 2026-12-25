// The page's handle on the engine running in `engine.worker.ts`.

export interface Voice {
	/** The language tag passed to the engine, e.g. `en-us`. */
	id: string;
	name: string;
	/** Dictionary files the voice may open. */
	dicts: string[];
}

export interface Manifest {
	shared: string[];
	voices: Voice[];
	/** Voice variants (`voices/!v`), appended as `<voice>+<variant>`. */
	variants: string[];
}

export type Mode = 'ipa' | 'wav' | 'stream';

export type Request =
	| { id: number; type: 'init'; wasmUrl: string; manifestUrl: string }
	| {
			id: number;
			type: 'run';
			mode: Mode;
			voice: string;
			variant: string;
			rate: number;
			pitch: number;
			/** A voice preset (`natural`, …); empty for eSpeak NG's own voice. */
			sound: string;
			text: string;
	  };

export type Response =
	| { id: number; ok: true; mode: 'init'; manifest: Manifest }
	| { id: number; ok: true; mode: 'ipa'; ipa: string; ms: number }
	| { id: number; ok: true; mode: 'wav'; wav: ArrayBuffer; ms: number }
	/** One clause of a `stream` run, posted while the rest is still rendering. */
	| { id: number; ok: true; mode: 'chunk'; pcm: Int16Array<ArrayBuffer>; sampleRate: number; ms: number }
	/** The end of a `stream` run, after its last chunk. */
	| { id: number; ok: true; mode: 'stream'; ms: number }
	| { id: number; ok: false; error: string };

type RunOptions = Omit<Extract<Request, { type: 'run' }>, 'id' | 'type' | 'mode'>;

/** The rejection of a run that {@link Engine.cancel} stopped. */
export class Cancelled extends Error {
	constructor() {
		super('cancelled');
		this.name = 'Cancelled';
	}
}

export class Engine {
	#worker!: Worker;
	#next = 0;
	#pending = new Map<number, { settle: (r: Response) => void; cancel: () => void }>();
	#chunks = new Map<number, (c: Extract<Response, { mode: 'chunk' }>) => void>();
	#urls?: { wasmUrl: string; manifestUrl: string };
	/** The current worker's `init`; runs wait for it, so they never reach a worker still loading. */
	#ready: Promise<unknown> = Promise.resolve();

	constructor() {
		this.#spawn();
	}

	#spawn() {
		this.#worker = new Worker(new URL('./engine.worker.ts', import.meta.url), { type: 'module' });
		this.#worker.onmessage = (e: MessageEvent<Response>) => {
			const r = e.data;
			if (r.ok && r.mode === 'chunk') return this.#chunks.get(r.id)?.(r);
			this.#pending.get(r.id)?.settle(r);
			this.#pending.delete(r.id);
			this.#chunks.delete(r.id);
		};
	}

	#call(req: Request): Promise<Response> {
		return new Promise((resolve, reject) => {
			this.#pending.set(req.id, {
				settle: (r) => (r.ok ? resolve(r) : reject(new Error(r.error))),
				cancel: () => reject(new Cancelled())
			});
			this.#worker.postMessage(req);
		});
	}

	#load(urls: { wasmUrl: string; manifestUrl: string }): Promise<Response> {
		const r = this.#call({ id: this.#next++, type: 'init', ...urls });
		this.#ready = r;
		r.catch(() => {}); // reported to whoever awaits it
		return r;
	}

	async #run(req: Extract<Request, { type: 'run' }>): Promise<Response> {
		await this.#ready;
		return this.#call(req);
	}

	/** Load the engine and the shared data. URLs must be absolute. */
	async init(wasmUrl: string, manifestUrl: string): Promise<Manifest> {
		this.#urls = { wasmUrl, manifestUrl };
		const r = await this.#load(this.#urls);
		if (r.ok && r.mode === 'init') return r.manifest;
		throw new Error('unexpected response');
	}

	async ipa(opts: RunOptions): Promise<{ ipa: string; ms: number }> {
		const r = await this.#run({ id: this.#next++, type: 'run', mode: 'ipa', ...opts });
		if (r.ok && r.mode === 'ipa') return r;
		throw new Error('unexpected response');
	}

	async wav(opts: RunOptions): Promise<{ wav: ArrayBuffer; ms: number }> {
		const r = await this.#run({ id: this.#next++, type: 'run', mode: 'wav', ...opts });
		if (r.ok && r.mode === 'wav') return r;
		throw new Error('unexpected response');
	}

	/**
	 * Synthesize clause by clause: `onChunk` gets each clause's samples as soon
	 * as it is rendered, with `ms` since the run started. Resolves when the last
	 * one has been delivered.
	 */
	async stream(
		opts: RunOptions,
		onChunk: (pcm: Int16Array<ArrayBuffer>, sampleRate: number, ms: number) => void
	): Promise<{ ms: number }> {
		const id = this.#next++;
		this.#chunks.set(id, (c) => onChunk(c.pcm, c.sampleRate, c.ms));
		const r = await this.#run({ id, type: 'run', mode: 'stream', ...opts });
		if (r.ok && r.mode === 'stream') return r;
		throw new Error('unexpected response');
	}

	/**
	 * Stop every run in flight; each rejects with {@link Cancelled}. A run can't
	 * be interrupted inside the worker, which is busy until it ends, so the
	 * worker is replaced by a fresh one that reloads (from the HTTP cache) while
	 * later runs wait for it.
	 */
	cancel() {
		this.#worker.terminate();
		for (const p of this.#pending.values()) p.cancel();
		this.#pending.clear();
		this.#chunks.clear();
		this.#spawn();
		if (this.#urls) this.#load(this.#urls);
	}

	terminate() {
		this.#worker.terminate();
	}
}
