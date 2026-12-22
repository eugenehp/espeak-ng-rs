<script lang="ts">
	import Seo from '#lib/Seo.svelte';
	import { repoUrl } from '#lib/site.ts';

	// The examples are real programs in `site/examples`, compiled in CI; each
	// starts with a `//!` title line and a `//!` description line.
	const files = import.meta.glob('../../../examples/src/bin/*.rs', {
		query: '?raw',
		import: 'default',
		eager: true
	}) as Record<string, string>;

	const order = ['ipa', 'wav', 'words', 'word_timings', 'streaming', 'background', 'voices', 'bundled'];
	const examples = Object.entries(files)
		.map(([path, source]) => {
			const name = path.split('/').pop()!.replace(/\.rs$/, '');
			const lines = source.split('\n');
			const docs = lines.filter((l) => l.startsWith('//!')).map((l) => l.slice(3).trim());
			const code = lines.slice(lines.findIndex((l) => !l.startsWith('//!'))).join('\n').trim();
			return { name, title: docs[0] ?? name, body: docs.slice(1).join(' '), code };
		})
		.sort((a, b) => order.indexOf(a.name) - order.indexOf(b.name));
</script>

<Seo
	title="Examples"
	description="Rust examples for espeak-ng-rs: text to IPA, WAV output, per-word phonemes and timings, streaming, a background queue, voices and bundled data."
	path="/examples"
/>

<h1>Examples</h1>
<p class="lead">
	Complete programs, each compiled against the current crate. Run one from a checkout with
	<code>cargo run --manifest-path site/examples/Cargo.toml --bin &lt;name&gt;</code>.
</p>

<nav class="toc" aria-label="Examples">
	{#each examples as e (e.name)}
		<a href="#{e.name}">{e.title}</a>
	{/each}
</nav>

{#each examples as e (e.name)}
	<section id={e.name}>
		<h2>{e.title}</h2>
		<p>{e.body}</p>
		<pre><code>{e.code}</code></pre>
		<p class="source">
			<a href="{repoUrl}/blob/main/site/examples/src/bin/{e.name}.rs">{e.name}.rs</a>
		</p>
	</section>
{/each}

<style>
	.toc {
		display: flex;
		flex-wrap: wrap;
		gap: 0.4rem;
		margin: 1.5rem 0 1rem;
	}
	.toc a {
		border: 1px solid var(--line);
		border-radius: 999px;
		padding: 0.2rem 0.8rem;
		font-size: 0.85rem;
		text-decoration: none;
		color: var(--fg);
		background: var(--card);
	}
	section {
		padding-top: 1.5rem;
	}
	h2 {
		font-size: 1.3rem;
		margin: 0 0 0.25rem;
	}
	h2 + p {
		margin-top: 0;
		color: var(--muted);
	}
	.source {
		font-size: 0.85rem;
		margin-top: -0.5rem;
	}
</style>
