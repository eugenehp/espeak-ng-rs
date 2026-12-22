<script lang="ts">
	import Seo from '#lib/Seo.svelte';
	import { repoUrl } from '#lib/site.ts';

	let { data } = $props();
</script>

<Seo
	title="Changelog"
	description="Every notable change to espeak-ng-rs, release by release: new APIs, parity fixes against the C engine, and data updates."
	path="/changelog"
/>

<h1>Changelog</h1>
<p class="lead">
	Notable changes in each release, following <a href="https://keepachangelog.com/en/1.1.0/">Keep a
	Changelog</a> and <a href="https://semver.org/spec/v2.0.0.html">Semantic Versioning</a>. The source
	is <a href="{repoUrl}/blob/main/CHANGELOG.md">CHANGELOG.md</a>.
</p>

<nav class="releases" aria-label="Releases">
	{#each data.releases as r (r.id)}
		<a href="#{r.id}">{r.title.replace(/ - .*/, '')}</a>
	{/each}
</nav>

<article class="changelog">
	{@html data.html}
</article>

<style>
	.releases {
		display: flex;
		flex-wrap: wrap;
		gap: 0.4rem;
		margin: 1.5rem 0 1rem;
	}
	.releases a {
		border: 1px solid var(--line);
		border-radius: 999px;
		padding: 0.2rem 0.8rem;
		font-size: 0.85rem;
		text-decoration: none;
		color: var(--fg);
		background: var(--card);
	}
	.changelog :global(h2) {
		margin-top: 2.5rem;
		padding-top: 1rem;
		border-top: 1px solid var(--line);
		scroll-margin-top: 1rem;
	}
	.changelog :global(h2 a) {
		color: inherit;
		text-decoration: none;
	}
	.changelog :global(h3) {
		color: var(--muted);
		text-transform: uppercase;
		letter-spacing: 0.05em;
		font-size: 0.8rem;
	}
	.changelog :global(li) {
		margin: 0.4rem 0;
	}
	.changelog :global(p),
	.changelog :global(li) {
		overflow-wrap: anywhere;
	}
</style>
