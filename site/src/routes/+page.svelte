<script lang="ts">
	import { asset, resolve } from '$app/paths';
	import Playground from '#lib/Playground.svelte';
	import Seo from '#lib/Seo.svelte';
	import Contributors from '#lib/Contributors.svelte';
	import data from '#lib/generated/site.json';
	import { crateUrl, docsUrl, repoUrl, siteUrl, tagline } from '#lib/site.ts';

	const description = `A pure-Rust port of the eSpeak NG speech synthesizer: text to IPA and speech in ${data.voices.length} voices, bit-identical to the C engine. Try it in your browser.`;

	const features = [
		{
			title: 'Bit-identical to the C engine',
			body: 'The C library is the test oracle: the port must produce the same phonemes and the same samples for the same input.'
		},
		{
			title: `${data.voices.length} voices, ${data.dicts} dictionaries`,
			body: 'Reads the compiled eSpeak NG data, with its language definitions and voice variants.',
			href: '/languages'
		},
		{
			title: 'No unsafe, no panics',
			body: 'The library forbids unsafe code, and its lints deny unwrap and unchecked indexing: no input should make it panic.'
		},
		{
			title: 'Runs anywhere Rust does',
			body: 'The demo on this page is the same crate compiled to WebAssembly (WASI), reading its data from memory.'
		},
		{
			title: 'Data as crates',
			body: 'The bundled-data features embed the data at compile time, all of it or one language at a time.',
			href: '/docs#bundled-data'
		},
		{
			title: 'Voice presets',
			body: 'natural, clear, warm and female: eSpeak NG voice variants, pace and intonation chosen together, in the library, the CLI and every binding.',
			href: '/docs#presets'
		},
		{
			title: 'Drop-in CLI',
			body: 'Installs an espeak-ng compatible command line, with IPA output and WAV to a file or stdout.',
			href: '/docs#cli'
		}
	] as const;

	const jsonLd = {
		'@context': 'https://schema.org',
		'@type': 'SoftwareSourceCode',
		name: 'espeak-ng-rs',
		description: tagline,
		url: siteUrl,
		codeRepository: repoUrl,
		programmingLanguage: 'Rust',
		license: ['https://opensource.org/license/mit', 'https://www.apache.org/licenses/LICENSE-2.0'],
		author: { '@type': 'Person', name: 'Eugene Hauptmann' },
		keywords: 'text-to-speech, TTS, speech synthesis, eSpeak NG, IPA, phonemes, Rust, WebAssembly'
	};
</script>

<Seo title="espeak-ng-rs — eSpeak NG text-to-speech in pure Rust" {description} path="/" {jsonLd} />

<section class="hero">
	<h1>eSpeak NG text&#8209;to&#8209;speech,<br class="wide" /> in pure Rust.</h1>
	<p class="lead">
		A port of <a href="https://github.com/espeak-ng/espeak-ng">eSpeak NG</a> that turns text into IPA
		and speech in over 100 languages, matching the C engine's output bit for bit.
	</p>
	<div class="cta">
		<a class="button primary" href="#demo">Try it in the browser</a>
		<a class="button" href={resolve('/docs')}>Get started</a>
		<a class="button" href={resolve('/bindings')}>Python, JS, Go, C#…</a>
		<a class="button" href={crateUrl}>crates.io</a>
		<a class="button" href={docsUrl}>API docs</a>
	</div>
	<pre data-lang="bash" class="install"><code>cargo add espeak-ng</code></pre>
</section>

<section id="demo">
	<h2>Live demo</h2>
	<p class="muted">
		Synthesis runs on your machine in a Web Worker. The page fetches the engine (under 1 MB) and the
		shared phoneme data once, then each language's dictionary the first time you use it.
	</p>
	<Playground />
</section>

<section id="presets">
	<h2>Voice presets</h2>
	<p class="muted">
		The same sentence in eSpeak NG's own voice and in each
		<a href={resolve('/docs') + '#presets'}>preset</a>, rendered by the engine in the demo above. Pick one
		there under <em>Preset</em> to try it on your own text.
	</p>
	<p class="sample-text">“{data.samples.text}”</p>
	<div class="samples">
		{#each data.samples.voices as s (s.file)}
			<figure class={["sample", { baseline: !s.sound }]}>
				<figcaption><strong>{s.label}</strong> <span>{s.note}</span></figcaption>
				<audio controls preload="none" src={asset(s.file as Parameters<typeof asset>[0])}></audio>
			</figure>
		{/each}
	</div>
</section>

<section>
	<h2>Why this port</h2>
	<div class="grid">
		{#each features as f (f.title)}
			<div class="card">
				<h3>
					{#if 'href' in f}<a href={resolve(f.href as '/')}>{f.title}</a>{:else}{f.title}{/if}
				</h3>
				<p>{f.body}</p>
			</div>
		{/each}
	</div>
</section>

<section>
	<h2>In ten lines</h2>
	<pre data-lang="rust"><code>{`use espeak_ng::EspeakNg;

let engine = EspeakNg::new("en")?;

// Text → IPA
let ipa = engine.text_to_phonemes("hello world")?;
assert_eq!(ipa, "həlˈəʊ wˈɜːld");

// Text → 22 050 Hz mono PCM
let (samples, rate) = engine.synth("hello world")?;`}</code></pre>
	<p>
		More in the <a href={resolve('/docs')}>documentation</a> and the
		<a href={resolve('/examples')}>examples</a>.
	</p>
</section>

<section id="contributors">
	<h2>Contributors</h2>
	<p class="muted">
		Thank you to everyone who has sent a fix. eSpeak NG itself is the work of Jonathan Duddington, Reece
		H. Dunn and the many <a href="https://github.com/espeak-ng/espeak-ng/graphs/contributors">eSpeak NG
		contributors</a>, whose data this port reads.
	</p>
	<Contributors contributors={data.contributors} />
	<p>
		<a href="{repoUrl}/blob/main/GAPS.md">Known gaps</a> are a good place to start; issues and pull
		requests are welcome on <a href={repoUrl}>GitHub</a>.
	</p>
</section>

<style>
	section {
		padding: 2.5rem 0;
	}
	.hero {
		padding-top: 3.5rem;
	}
	@media (max-width: 640px) {
		section {
			padding: 1.75rem 0;
		}
		.hero {
			padding-top: 1.5rem;
		}
		.wide {
			display: none;
		}
		.cta .button {
			flex: 1 1 auto;
			text-align: center;
		}
		.grid {
			grid-template-columns: 1fr;
		}
	}
	.cta {
		display: flex;
		flex-wrap: wrap;
		gap: 0.6rem;
		margin: 1.5rem 0;
	}
	.button {
		padding: 0.55rem 1.2rem;
		border-radius: 8px;
		border: 1px solid var(--line);
		color: var(--fg);
		text-decoration: none;
		background: var(--card);
	}
	.button.primary {
		background: var(--accent);
		border-color: var(--accent);
		color: var(--accent-fg);
		font-weight: 600;
	}
	.install {
		display: inline-block;
		margin: 0;
	}
	.grid {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(250px, 1fr));
		gap: 1rem;
	}
	.card {
		background: var(--card);
		border: 1px solid var(--line);
		border-radius: var(--radius);
		padding: 1rem 1.2rem;
	}
	.card h3 {
		margin: 0 0 0.4rem;
	}
	.card h3 a {
		color: inherit;
	}
	.card p {
		margin: 0;
		color: var(--muted);
		font-size: 0.95rem;
	}
	.sample-text {
		font-style: italic;
		margin: 0.5rem 0 1rem;
	}
	.samples {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(280px, 1fr));
		gap: 0.8rem;
	}
	.sample {
		margin: 0;
		background: var(--card);
		border: 1px solid var(--line);
		border-radius: var(--radius);
		padding: 0.8rem 1rem;
	}
	.sample.baseline {
		border-style: dashed;
	}
	.sample figcaption {
		margin-bottom: 0.5rem;
	}
	.sample figcaption span {
		color: var(--muted);
		font-size: 0.9rem;
	}
	.sample audio {
		width: 100%;
	}
</style>
