<script lang="ts">
	import { onMount, tick } from 'svelte';
	import { asset } from '$app/paths';
	import { Cancelled, Engine, type Manifest } from './engine';
	import { StreamPlayer } from './player';

	const samples: { voice: string; label: string; text: string }[] = [
		{ voice: 'en-us', label: 'English', text: 'Hello! This voice is running entirely in your browser, compiled from Rust to WebAssembly.' },
		{ voice: 'de', label: 'Deutsch', text: 'Guten Morgen, wie geht es dir heute?' },
		{ voice: 'fr-fr', label: 'Français', text: 'Bonjour tout le monde, il fait beau aujourd’hui.' },
		{ voice: 'es', label: 'Español', text: 'El veloz murciélago hindú comía feliz cardillo y kiwi.' },
		{ voice: 'ru', label: 'Русский', text: 'Съешь же ещё этих мягких французских булок, да выпей чаю.' },
		{ voice: 'uk', label: 'Українська', text: 'Доброго ранку! Як справи? Цей голос звучить просто у вашому браузері.' },
		{ voice: 'he', label: 'עברית', text: 'שלום! מה שלומך? אני מדבר עברית.' },
		{ voice: 'hi', label: 'हिन्दी', text: 'नमस्ते, आप कैसे हैं?' }
	];

	let engine: Engine | undefined;
	let manifest = $state<Manifest>();
	let loadError = $state('');

	let text = $state(samples[0].text);
	let voice = $state('en-us');
	let variant = $state('');
	let rate = $state(175);
	let pitch = $state(50);
	/** A voice preset; '' is eSpeak NG's own voice. */
	let sound = $state('');
	const sounds = [
		['', 'eSpeak NG (default)'],
		['natural', 'Natural'],
		['warm', 'Warm'],
		['female', 'Female'],
		['clear', 'Clear']
	] as const;

	let busy = $state(false);
	let error = $state('');
	let ipa = $state('');
	let audioUrl = $state('');
	let audioName = $state('espeak-ng-rs.wav');
	let timing = $state('');
	let audioEl = $state<HTMLAudioElement>();
	/** Play each clause as it is rendered, rather than after the whole text. */
	let streaming = $state(true);
	/** Plays the streamed clauses; set until the last has played. */
	let live = $state<StreamPlayer>();
	let paused = $state(false);
	/** The finished clip's playback, from the `<audio>` element's events. */
	let clipPlaying = $state(false);
	let clipPausedMidway = $state(false);
	/** The run in progress. */
	let running: Promise<void> = Promise.resolve();

	onMount(() => {
		// `?voice=de&text=…`, as the languages page links here.
		const params = new URLSearchParams(location.search);
		const sample = samples.find((s) => s.voice === params.get('voice'));
		voice = params.get('voice') ?? voice;
		// Numbers show off a language's own number rules, without a phrase per language.
		const numbers = '1, 2, 3, 10, 42, 100, 2026.';
		text = params.get('text') ?? sample?.text ?? (params.has('voice') ? numbers : text);

		engine = new Engine();
		const abs = (p: string) => new URL(p, location.href).href;
		engine
			.init(abs(asset('espeak-ng-web.wasm')), abs(asset('data/manifest.json')))
			.then((m) => {
				if (!m.voices.some((v) => v.id === voice)) voice = 'en-us';
				manifest = m;
			})
			.catch((e: Error) => (loadError = e.message));
		return () => {
			engine?.terminate();
			silence();
			if (audioUrl) URL.revokeObjectURL(audioUrl);
		};
	});

	const options = () => ({ voice, variant, rate, pitch, sound, text });

	/** The `fmt ` facts and length of a PCM WAV, walking its chunks rather than assuming a 44-byte header. */
	function wavInfo(buf: ArrayBuffer) {
		const v = new DataView(buf);
		const tag = (o: number) => String.fromCharCode(v.getUint8(o), v.getUint8(o + 1), v.getUint8(o + 2), v.getUint8(o + 3));
		if (buf.byteLength < 12 || tag(0) !== 'RIFF' || tag(8) !== 'WAVE') throw new Error('not a WAV file');
		let fmt: { sampleRate: number; channels: number; bits: number } | undefined;
		for (let o = 12; o + 8 <= buf.byteLength; ) {
			const id = tag(o);
			const size = v.getUint32(o + 4, true);
			if (id === 'fmt ') {
				fmt = { channels: v.getUint16(o + 10, true), sampleRate: v.getUint32(o + 12, true), bits: v.getUint16(o + 22, true) };
			} else if (id === 'data' && fmt) {
				const bytes = Math.min(size, buf.byteLength - o - 8);
				return { ...fmt, seconds: bytes / (fmt.sampleRate * fmt.channels * (fmt.bits / 8)) };
			}
			o += 8 + size + (size & 1); // chunks are word aligned
		}
		throw new Error('WAV file has no audio data');
	}

	/** `espeak-ng-rs-en-us-hello-world.wav`, from the first few words spoken. */
	function wavName(o: ReturnType<typeof options>) {
		const words = o.text.toLowerCase().match(/[\p{L}\p{M}\p{N}]+/gu)?.slice(0, 4).join('-').slice(0, 40);
		return ['espeak-ng-rs', o.voice, words].filter(Boolean).join('-') + '.wav';
	}

	/** A canonical 16-bit mono PCM WAV of `chunks`, as the engine's own `wav` mode writes. */
	function makeWav(chunks: Int16Array[], sampleRate: number): ArrayBuffer {
		const bytes = chunks.reduce((n, c) => n + c.byteLength, 0);
		const buf = new ArrayBuffer(44 + bytes);
		const v = new DataView(buf);
		const ascii = (o: number, s: string) => [...s].forEach((c, i) => v.setUint8(o + i, c.charCodeAt(0)));
		ascii(0, 'RIFF');
		v.setUint32(4, 36 + bytes, true);
		ascii(8, 'WAVEfmt ');
		v.setUint32(16, 16, true);
		v.setUint16(20, 1, true); // PCM
		v.setUint16(22, 1, true); // mono
		v.setUint32(24, sampleRate, true);
		v.setUint32(28, sampleRate * 2, true);
		v.setUint16(32, 2, true);
		v.setUint16(34, 16, true);
		ascii(36, 'data');
		v.setUint32(40, bytes, true);
		let at = 44;
		for (const c of chunks) {
			for (let i = 0; i < c.length; i++, at += 2) v.setInt16(at, c[i], true);
		}
		return buf;
	}

	/** Stop the streamed playback. */
	function silence() {
		live?.close();
		live = undefined;
		paused = false;
	}

	// The transport buttons work on whichever is playing: the live stream while
	// it is being made, or the finished clip in the <audio> element after.

	/** Play from the start: the stream again, keeping up with what is still being
	 * made, or the last clip; with nothing made yet, speak the text. */
	function play() {
		if (live) {
			live.restart();
			paused = false;
		} else if (audioUrl && audioEl) {
			audioEl.currentTime = 0;
			audioEl.play().catch(() => {});
		} else {
			speak();
		}
	}

	/** Pause playback; synthesis carries on. */
	async function pause() {
		if (live) {
			await live.pause();
			paused = live?.paused ?? false;
		} else {
			audioEl?.pause();
		}
	}

	/** Carry on from where it was paused. */
	async function resume() {
		if (live) {
			await live.resume();
			paused = live?.paused ?? false;
		} else {
			audioEl?.play().catch(() => {});
		}
	}

	/** Silence the playback, rewind the clip, and cancel whatever the engine is still doing. */
	function stop() {
		if (busy) engine?.cancel();
		silence();
		if (audioEl) {
			audioEl.pause();
			audioEl.currentTime = 0;
		}
	}

	const canPause = $derived((live !== undefined && !paused) || clipPlaying);
	const canResume = $derived((live !== undefined && paused) || (!live && clipPausedMidway));
	const canStop = $derived(busy || live !== undefined || clipPlaying || clipPausedMidway);

	/** The settings the current clip was made with, to tell when the text or a
	 * setting has changed since and "Play" should become "Speak" again. */
	let renderedKey = $state('');
	const stale = $derived(JSON.stringify(options()) !== renderedKey);

	/** What the one main button does now. */
	const main = $derived(
		canPause
			? { label: '❚❚ Pause', title: 'Pause playback', act: pause }
			: canResume
				? { label: '▶ Resume', title: 'Carry on where it was paused', act: resume }
				: busy
					? { label: 'Rendering…', title: 'Synthesizing the text', act: undefined }
					: audioUrl && !stale
						? { label: '▶ Play', title: 'Play it again, without synthesizing again', act: play }
						: { label: '▶ Speak', title: 'Synthesize the text and play it', act: speak }
	);

	/**
	 * Stream `opts`, playing each clause back to back as it arrives, and return
	 * the whole utterance as a WAV, or as much as was rendered if it was
	 * stopped. Must be called straight from the click, as browsers only let a
	 * user gesture start an `AudioContext`.
	 */
	async function streamWav(e: Engine, opts: ReturnType<typeof options>) {
		const out = new StreamPlayer();
		live = out;
		out.onended = () => live === out && silence();
		const chunks: Int16Array[] = [];
		let sampleRate = 22050;
		let firstMs: number | undefined;
		let ms: number | undefined;
		const r = await e
			.stream(opts, (pcm, rate, chunkMs) => {
				ms = chunkMs;
				chunks.push(pcm);
				sampleRate = rate;
				if (pcm.length) firstMs ??= chunkMs;
				if (live === out) out.push(pcm, rate);
			})
			.catch(ignoreCancelled);
		out.finish();
		return { wav: makeWav(chunks, sampleRate), ms: r?.ms ?? ms ?? 0, firstMs, stopped: !r };
	}

	const ignoreCancelled = (e: unknown) => {
		if (e instanceof Cancelled) return undefined;
		throw e;
	};

	function speak() {
		if (engine && !busy) running = run(engine);
	}

	async function run(engine: Engine) {
		busy = true;
		error = '';
		silence();
		try {
			const opts = options();
			const stream = streaming;
			const a = stream
				? await streamWav(engine, opts)
				: { ...(await engine.wav(opts)), firstMs: undefined, stopped: false };
			const info = wavInfo(a.wav);
			// Stopped before any audio: a plain stop, leaving the last result up.
			if (a.stopped && !info.seconds) throw new Cancelled();
			// Stopping while the IPA renders keeps the audio already made.
			const p = a.stopped ? undefined : await engine.ipa(opts).catch(ignoreCancelled);
			if (audioUrl) URL.revokeObjectURL(audioUrl);
			audioUrl = URL.createObjectURL(new Blob([a.wav], { type: 'audio/wav' }));
			audioName = wavName(opts);
			renderedKey = JSON.stringify(opts);
			ipa = p?.ipa ?? '';
			const format =
				`${info.sampleRate / 1000} kHz, ${info.bits}-bit` +
				(info.channels === 1 ? ' mono' : `, ${info.channels} ch`);
			timing = a.stopped
				? `stopped after ${info.seconds.toFixed(2)} s of audio (${format}) in ${a.ms.toFixed(0)} ms`
				: `${info.seconds.toFixed(2)} s of audio (${format}) synthesized in ${a.ms.toFixed(0)} ms` +
					(a.firstMs === undefined ? '' : `, first audio after ${a.firstMs.toFixed(0)} ms`);
			if (!stream) {
				await tick();
				audioEl?.play().catch(() => {});
			}
		} catch (e) {
			silence();
			if (e instanceof Cancelled) timing = 'stopped';
			else error = (e as Error).message;
		} finally {
			busy = false;
		}
	}

	function transcribe() {
		if (engine && !busy) running = runIpa(engine);
	}

	async function runIpa(engine: Engine) {
		busy = true;
		error = '';
		try {
			const p = await engine.ipa(options());
			ipa = p.ipa;
			timing = `transcribed in ${p.ms.toFixed(0)} ms`;
		} catch (e) {
			if (e instanceof Cancelled) timing = 'stopped';
			else error = (e as Error).message;
		} finally {
			busy = false;
		}
	}

	function useSample(s: (typeof samples)[number]) {
		voice = s.voice;
		text = s.text;
	}
</script>

<div class="playground">
	<div class="samples">
		{#each samples as s (s.voice)}
			<button type="button" class={['chip', { active: voice === s.voice && text === s.text }]} onclick={() => useSample(s)}>
				{s.label}
			</button>
		{/each}
	</div>

	<textarea bind:value={text} readonly={busy} rows="4" aria-label="Text to speak" spellcheck="false" dir="auto"></textarea>

	<div class="controls">
		<label>
			Voice
			<select bind:value={voice} disabled={!manifest}>
				{#if manifest}
					{#each manifest.voices as v (v.id)}
						<option value={v.id}>{v.name} ({v.id})</option>
					{/each}
				{:else}
					<option value={voice}>{voice}</option>
				{/if}
			</select>
		</label>
		<label>
			Variant
			<select bind:value={variant} disabled={!manifest}>
				<option value="">default</option>
				{#each manifest?.variants ?? [] as v (v)}
					<option value={v}>{v}</option>
				{/each}
			</select>
		</label>
		<label title="Voice presets: a variant, pace and intonation. Choosing one sets its pace; the sliders still adjust it.">
			Preset
			<select
				bind:value={sound}
				onchange={() => {
					// Each preset's own pace and pitch, which the sliders then adjust.
					rate = ({ '': 175, clear: 160 } as Record<string, number>)[sound] ?? 165;
					pitch = 50;
				}}
			>
				{#each sounds as [value, label] (value)}
					<option {value}>{label}</option>
				{/each}
			</select>
		</label>
		<label>
			Rate <span class="value">{rate} wpm</span>
			<input type="range" min="80" max="450" step="5" bind:value={rate} />
		</label>
		<label>
			Pitch <span class="value">{pitch}</span>
			<input type="range" min="0" max="99" bind:value={pitch} />
		</label>
	</div>

	<div class="actions">
		<!-- One button for the whole cycle: Speak, then Pause / Resume while it
		     plays, then Play to hear it again until the text or a setting changes. -->
		<button
			type="button"
			class="primary main"
			onclick={() => main.act?.()}
			disabled={!manifest || !main.act || (main.act === speak && !text.trim())}
			title={main.title}
			aria-label={main.label.replace(/^\W+\s*/, '')}
		>
			{main.label}
		</button>
		{#if canStop}
			<button type="button" class="stop" onclick={stop} title="Stop playback and synthesis" aria-label="Stop">■ Stop</button>
		{/if}
		<button type="button" onclick={transcribe} disabled={!manifest || busy || !text.trim()}>Show IPA</button>
		<label class="toggle" title="Play each clause as soon as it is rendered">
			<input type="checkbox" bind:checked={streaming} disabled={busy} />
			Stream
		</label>
		{#if audioUrl}
			<a class="button" href={audioUrl} download={audioName}>Download WAV</a>
		{/if}
		<span class="status">
			{#if loadError}
				<span class="error">Could not load the engine: {loadError}</span>
			{:else if !manifest}
				Loading engine…
			{:else if busy}
				Working…
			{:else if timing}
				{timing}
			{/if}
		</span>
	</div>

	{#if error}
		<p class="error">{error}</p>
	{/if}

	{#if audioUrl}
		<!-- svelte-ignore a11y_media_has_caption -->
		<audio
			src={audioUrl}
			controls
			bind:this={audioEl}
			onplay={() => {
				clipPlaying = true;
				clipPausedMidway = false;
			}}
			onpause={() => {
				clipPlaying = false;
				clipPausedMidway = !!audioEl && audioEl.currentTime > 0 && !audioEl.ended;
			}}
			onended={() => {
				clipPlaying = false;
				clipPausedMidway = false;
			}}
		></audio>
	{/if}

	{#if ipa}
		<div class="ipa" lang="und-fonipa">{ipa}</div>
	{/if}
</div>

<style>
	.playground {
		background: var(--card);
		border: 1px solid var(--line);
		border-radius: var(--radius);
		padding: 1.25rem;
		display: grid;
		gap: 1rem;
	}
	.samples {
		display: flex;
		flex-wrap: wrap;
		gap: 0.4rem;
	}
	.chip {
		border-radius: 999px;
		padding: 0.25rem 0.8rem;
		font-size: 0.85rem;
	}
	.chip.active {
		border-color: var(--accent);
		color: var(--accent);
	}
	textarea {
		width: 100%;
		font: inherit;
		font-size: 1.05rem;
		padding: 0.75rem 0.9rem;
		border-radius: 8px;
		border: 1px solid var(--line);
		background: var(--bg);
		color: var(--fg);
		resize: vertical;
	}
	.controls {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(180px, 1fr));
		gap: 0.75rem 1rem;
	}
	label {
		display: grid;
		gap: 0.3rem;
		font-size: 0.85rem;
		color: var(--muted);
	}
	.value {
		float: right;
		font-family: var(--mono);
	}
	select {
		font: inherit;
		font-size: 0.95rem;
		padding: 0.4rem 0.5rem;
		border-radius: 6px;
		border: 1px solid var(--line);
		background: var(--bg);
		color: var(--fg);
		min-width: 0;
	}
	input[type='range'] {
		accent-color: var(--accent);
		width: 100%;
	}
	.toggle {
		display: flex;
		align-items: center;
		gap: 0.35rem;
		cursor: pointer;
	}
	.toggle input {
		accent-color: var(--accent);
		margin: 0;
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.6rem;
	}
	button,
	.button {
		font: inherit;
		font-size: 0.95rem;
		padding: 0.5rem 1.1rem;
		border-radius: 8px;
		border: 1px solid var(--line);
		background: var(--bg);
		color: var(--fg);
		cursor: pointer;
		text-decoration: none;
	}
	button:disabled {
		opacity: 0.5;
		cursor: default;
	}
	.primary {
		background: var(--accent);
		border-color: var(--accent);
		color: var(--accent-fg);
		font-weight: 600;
	}
	.status {
		color: var(--muted);
		font-size: 0.85rem;
	}
	.error {
		color: var(--error);
		margin: 0;
	}
	audio {
		width: 100%;
	}
	.ipa {
		font-size: 1.2rem;
		white-space: pre-wrap;
		background: var(--code);
		border-radius: 8px;
		padding: 0.75rem 1rem;
	}
	.main {
		min-width: 7.5rem;
	}
</style>
