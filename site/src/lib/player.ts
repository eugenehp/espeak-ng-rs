// Plays a stream of 16-bit PCM chunks back to back as they arrive.
//
// Every chunk is kept, so playback can be paused, resumed and started over
// from the first chunk without synthesizing anything again, while chunks
// still to come keep joining the end.

export class StreamPlayer {
	#ctx: AudioContext;
	#chunks: { pcm: Int16Array; rate: number }[] = [];
	#sources = new Set<AudioBufferSourceNode>();
	/** Where the next chunk starts, in the context's time. */
	#at = 0;
	/** Set once the last chunk has been pushed. */
	#done = false;
	/** Called when the last chunk has finished playing. */
	onended?: () => void;

	/** Browsers only let a user gesture start audio, so make one from a click. */
	constructor() {
		this.#ctx = new AudioContext();
	}

	get paused(): boolean {
		return this.#ctx.state === 'suspended';
	}

	push(pcm: Int16Array, rate: number) {
		if (!pcm.length) return;
		this.#chunks.push({ pcm, rate });
		this.#schedule(pcm, rate);
	}

	/** No more chunks are coming. */
	finish() {
		this.#done = true;
		this.#checkEnded();
	}

	pause(): Promise<void> {
		return this.#ctx.suspend();
	}

	resume(): Promise<void> {
		return this.#ctx.resume();
	}

	/** Play again from the first chunk, unpaused, keeping up with chunks still to come. */
	restart() {
		this.#teardown();
		this.#ctx = new AudioContext();
		this.#at = 0;
		for (const c of this.#chunks) this.#schedule(c.pcm, c.rate);
		this.#checkEnded();
	}

	close() {
		this.#teardown();
	}

	#schedule(pcm: Int16Array, rate: number) {
		const ctx = this.#ctx;
		const buf = ctx.createBuffer(1, pcm.length, rate);
		const ch = buf.getChannelData(0);
		for (let i = 0; i < pcm.length; i++) ch[i] = pcm[i] / 32768;
		const src = ctx.createBufferSource();
		src.buffer = buf;
		src.connect(ctx.destination);
		// A little lead on the first chunk, then each starts where the last ends.
		// (The context's clock stands still while paused, so this holds then too.)
		this.#at = Math.max(this.#at, ctx.currentTime + 0.05);
		src.start(this.#at);
		this.#at += buf.duration;
		this.#sources.add(src);
		src.onended = () => {
			this.#sources.delete(src);
			this.#checkEnded();
		};
	}

	#checkEnded() {
		if (this.#done && this.#sources.size === 0) this.onended?.();
	}

	#teardown() {
		for (const s of this.#sources) s.onended = null;
		this.#sources.clear();
		this.#ctx.close().catch(() => {});
	}
}
