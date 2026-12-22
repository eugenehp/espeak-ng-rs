<script lang="ts">
	import { resolve } from '$app/paths';
	import Seo from '#lib/Seo.svelte';
	import data from '#lib/generated/site.json';

	let query = $state('');
	let family = $state('');

	const families = [...new Set(data.voices.map((v) => v.family).filter(Boolean))].sort();
	const shown = $derived(
		data.voices.filter((v) => {
			const q = query.trim().toLowerCase();
			return (
				(!family || v.family === family) &&
				(!q || v.name.toLowerCase().includes(q) || v.id.toLowerCase().includes(q))
			);
		})
	);
</script>

<Seo
	title="Languages"
	description="All {data.voices.length} eSpeak NG voices espeak-ng-rs speaks, from Afrikaans to Zulu, with their language codes and families. Try any of them in the browser."
	path="/languages"
/>

<h1>Languages</h1>
<p class="lead">
	{data.voices.length} voices across {families.length} language families, backed by {data.dicts} compiled
	dictionaries. Pass the code to <code>EspeakNg::new</code>, or <code>-v</code> on the command line.
</p>

<div class="filters">
	<input type="search" placeholder="Search by name or code" bind:value={query} aria-label="Search languages" />
	<select bind:value={family} aria-label="Language family">
		<option value="">All families</option>
		{#each families as f (f)}
			<option value={f}>{f}</option>
		{/each}
	</select>
	<span class="muted">{shown.length} shown</span>
</div>

<table>
	<thead>
		<tr><th>Language</th><th>Code</th><th class="family">Family</th><th></th></tr>
	</thead>
	<tbody>
		{#each shown as v (v.id)}
			<tr>
				<td>{v.name}</td>
				<td><code>{v.id}</code></td>
				<td class="muted family">{v.family}</td>
				<td><a href="{resolve('/')}?voice={encodeURIComponent(v.id)}#demo">Try it</a></td>
			</tr>
		{/each}
	</tbody>
</table>

<h2 id="variants">Voice variants</h2>
<p>
	Any voice can take a variant, which changes the speaker but not the language:
	<code>en-us+f3</code>, <code>de+whisper</code>. The {data.variants.length} variants are:
</p>
<ul class="variants">
	{#each data.variants as v (v)}<li><code>{v}</code></li>{/each}
</ul>

<style>
	.filters {
		display: flex;
		flex-wrap: wrap;
		gap: 0.6rem;
		align-items: center;
		margin: 1.5rem 0 1rem;
	}
	input,
	select {
		font: inherit;
		padding: 0.45rem 0.7rem;
		border-radius: 8px;
		border: 1px solid var(--line);
		background: var(--card);
		color: var(--fg);
	}
	input {
		flex: 1 1 240px;
	}
	table {
		width: 100%;
		border-collapse: collapse;
		font-size: 0.95rem;
	}
	th {
		text-align: left;
		font-weight: 600;
		color: var(--muted);
		font-size: 0.85rem;
	}
	th,
	td {
		padding: 0.45rem 0.6rem;
		border-bottom: 1px solid var(--line);
	}
	td:last-child {
		text-align: right;
		white-space: nowrap;
	}
	h2 {
		margin-top: 3rem;
	}
	.variants {
		list-style: none;
		padding: 0;
		display: flex;
		flex-wrap: wrap;
		gap: 0.4rem;
	}
	@media (max-width: 640px) {
		.family {
			display: none;
		}
		th,
		td {
			padding: 0.45rem 0.3rem;
		}
	}
</style>
