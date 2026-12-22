<script lang="ts">
	interface Contributor {
		name: string;
		commits: number;
		url?: string;
		avatar?: string;
	}

	let { contributors }: { contributors: Contributor[] } = $props();
</script>

<ul>
	{#each contributors as c (c.name)}
		<li>
			<a href={c.url} title="{c.commits} commit{c.commits === 1 ? '' : 's'}">
				{#if c.avatar}
					<img src="{c.avatar}&s=96" alt="" width="48" height="48" loading="lazy" />
				{:else}
					<span class="initial" aria-hidden="true">{c.name[0]}</span>
				{/if}
				<span>{c.name}</span>
			</a>
		</li>
	{/each}
</ul>

<style>
	ul {
		list-style: none;
		padding: 0;
		margin: 1rem 0;
		display: flex;
		flex-wrap: wrap;
		gap: 1rem 1.5rem;
	}
	a {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 0.35rem;
		color: var(--fg);
		text-decoration: none;
		font-size: 0.85rem;
	}
	a:hover span:last-child {
		color: var(--accent);
	}
	img,
	.initial {
		width: 48px;
		height: 48px;
		border-radius: 50%;
		border: 1px solid var(--line);
	}
	.initial {
		display: grid;
		place-items: center;
		background: var(--code);
		color: var(--muted);
		font-weight: 600;
	}
</style>
