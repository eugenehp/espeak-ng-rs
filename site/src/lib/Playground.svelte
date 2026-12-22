<script lang="ts">
	import { onMount, tick } from 'svelte';
	import { asset } from '$app/paths';
	import { Engine, type Manifest } from './engine';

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

	let busy = $state(false);
	let error = $state('');
	let ipa = $state('');
	let audioUrl = $state('');
	let timing = $state('');
	let player = $state<HTMLAudioElement>();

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
			if (audioUrl) URL.revokeObjectURL(audioUrl);
		};
	});

	const options = () => ({ voice, variant, rate, pitch, text });

	async function speak() {
		if (!engine || busy) return;
		busy = true;
		error = '';
		try {
			const [a, p] = [await engine.wav(options()), await engine.ipa(options())];
			if (audioUrl) URL.revokeObjectURL(audioUrl);
			audioUrl = URL.createObjectURL(new Blob([a.wav], { type: 'audio/wav' }));
			ipa = p.ipa;
			const seconds = (a.wav.byteLength - 44) / 2 / 22050;
			timing = `${seconds.toFixed(2)} s of audio synthesized in ${a.ms.toFixed(0)} ms`;
			await tick();
			player?.play().catch(() => {});
		} catch (e) {
			error = (e as Error).message;
		} finally {
			busy = false;
		}
	}

	async function transcribe() {
		if (!engine || busy) return;
		busy = true;
		error = '';
		try {
			const p = await engine.ipa(options());
			ipa = p.ipa;
			timing = `transcribed in ${p.ms.toFixed(0)} ms`;
		} catch (e) {
			error = (e as Error).message;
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

	<textarea bind:value={text} rows="4" aria-label="Text to speak" spellcheck="false" dir="auto"></textarea>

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
		<button type="button" class="primary" onclick={speak} disabled={!manifest || busy || !text.trim()}>
			{busy ? 'Working…' : 'Speak'}
		</button>
		<button type="button" onclick={transcribe} disabled={!manifest || busy || !text.trim()}>Show IPA</button>
		{#if audioUrl}
			<a class="button" href={audioUrl} download="espeak-ng-rs.wav">Download WAV</a>
		{/if}
		<span class="status">
			{#if loadError}
				<span class="error">Could not load the engine: {loadError}</span>
			{:else if !manifest}
				Loading engine…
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
		<audio src={audioUrl} controls bind:this={player}></audio>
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
</style>
