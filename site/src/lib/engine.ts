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

export type Mode = 'ipa' | 'wav';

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
			text: string;
	  };

export type Response =
	| { id: number; ok: true; mode: 'init'; manifest: Manifest }
	| { id: number; ok: true; mode: 'ipa'; ipa: string; ms: number }
	| { id: number; ok: true; mode: 'wav'; wav: ArrayBuffer; ms: number }
	| { id: number; ok: false; error: string };

type RunOptions = Omit<Extract<Request, { type: 'run' }>, 'id' | 'type' | 'mode'>;

export class Engine {
	#worker = new Worker(new URL('./engine.worker.ts', import.meta.url), { type: 'module' });
	#next = 0;
	#pending = new Map<number, (r: Response) => void>();

	constructor() {
		this.#worker.onmessage = (e: MessageEvent<Response>) => {
			this.#pending.get(e.data.id)?.(e.data);
			this.#pending.delete(e.data.id);
		};
	}

	#call(req: Request): Promise<Response> {
		return new Promise((resolve, reject) => {
			this.#pending.set(req.id, (r) => (r.ok ? resolve(r) : reject(new Error(r.error))));
			this.#worker.postMessage(req);
		});
	}

	/** Load the engine and the shared data. URLs must be absolute. */
	async init(wasmUrl: string, manifestUrl: string): Promise<Manifest> {
		const r = await this.#call({ id: this.#next++, type: 'init', wasmUrl, manifestUrl });
		if (r.ok && r.mode === 'init') return r.manifest;
		throw new Error('unexpected response');
	}

	async ipa(opts: RunOptions): Promise<{ ipa: string; ms: number }> {
		const r = await this.#call({ id: this.#next++, type: 'run', mode: 'ipa', ...opts });
		if (r.ok && r.mode === 'ipa') return r;
		throw new Error('unexpected response');
	}

	async wav(opts: RunOptions): Promise<{ wav: ArrayBuffer; ms: number }> {
		const r = await this.#call({ id: this.#next++, type: 'run', mode: 'wav', ...opts });
		if (r.ok && r.mode === 'wav') return r;
		throw new Error('unexpected response');
	}

	terminate() {
		this.#worker.terminate();
	}
}
