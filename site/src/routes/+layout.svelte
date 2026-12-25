<script lang="ts">
	import { asset, resolve } from '$app/paths';
	import { page } from '$app/state';
	import ThemeToggle from '#lib/ThemeToggle.svelte';
	import { crateUrl, docsUrl, pages, repoUrl } from '#lib/site.ts';
	import type { LayoutProps } from './$types';

	let { children }: LayoutProps = $props();

	const current = (path: string) =>
		path === '/' ? page.route.id === '/' : page.route.id?.startsWith(path);
</script>

<svelte:head>
	<link rel="icon" href={asset('favicon.svg')} type="image/svg+xml" />
	<link rel="icon" href={asset('favicon-32.png')} sizes="32x32" type="image/png" />
	<link rel="apple-touch-icon" href={asset('apple-touch-icon.png')} />
	<link rel="manifest" href={asset('site.webmanifest')} />
	<meta name="theme-color" content="#b7410e" />
</svelte:head>

<header>
	<nav aria-label="Main">
		<a class="brand" href={resolve('/')}>
			<img src={asset('favicon.svg')} alt="" width="24" height="24" />
			espeak-ng-rs
		</a>
		<div class="links">
			{#each pages.slice(1) as p (p.path)}
				<a href={resolve(p.path)} aria-current={current(p.path) ? 'page' : undefined}>{p.label}</a>
			{/each}
			<a href={repoUrl}>GitHub</a>
		</div>
		<ThemeToggle />
	</nav>
</header>

<main>
	{@render children()}
</main>

<footer>
	<p>
		espeak-ng-rs is free software under the
		<a href="{repoUrl}/blob/main/LICENSE-MIT">MIT</a> or
		<a href="{repoUrl}/blob/main/LICENSE-APACHE">Apache-2.0</a> license; the
		<a href="https://github.com/espeak-ng/espeak-ng">eSpeak NG</a> data it reads keeps its
		<a href="https://www.gnu.org/licenses/gpl-3.0.html">GPL-3.0-or-later</a> license.
	</p>
	<p>
		<a href={repoUrl}>GitHub</a> · <a href={docsUrl}>API docs</a> · <a href={crateUrl}>crates.io</a> ·
		<a href={resolve('/changelog')}>Changelog</a> ·
		<a href="{repoUrl}/issues">Issues</a>
	</p>
</footer>

<style>
	/* Each colour is light-dark(light, dark); color-scheme picks one. It
	   follows the system unless ThemeToggle has set data-theme. */
	:global(:root) {
		color-scheme: light dark;
		--bg: light-dark(#fbfaf8, #141312);
		--fg: light-dark(#1d1b19, #ece8e3);
		--muted: light-dark(#6b655f, #a09890);
		--line: light-dark(#e4dfd9, #2e2b28);
		--card: light-dark(#ffffff, #1c1a18);
		--code: light-dark(#f3f0ec, #23201e);
		--accent: light-dark(#b7410e, #e8743b);
		--accent-fg: light-dark(#ffffff, #141312);
		--error: light-dark(#c62828, #ff8a80);
		--radius: 10px;
		--mono: ui-monospace, 'SF Mono', Menlo, Consolas, monospace;
	}
	:global(:root[data-theme='light']) {
		color-scheme: light;
	}
	:global(:root[data-theme='dark']) {
		color-scheme: dark;
	}
	:global(*) {
		box-sizing: border-box;
	}
	:global(body) {
		margin: 0;
		background: var(--bg);
		color: var(--fg);
		font:
			16px/1.6 system-ui,
			-apple-system,
			'Segoe UI',
			sans-serif;
	}
	:global(a) {
		color: var(--accent);
	}
	:global(code),
	:global(pre) {
		font-family: var(--mono);
		font-size: 0.9em;
	}
	:global(:not(pre) > code) {
		background: var(--code);
		padding: 0.1em 0.35em;
		border-radius: 4px;
	}
	:global(h1) {
		font-size: clamp(2rem, 5vw, 3.2rem);
		line-height: 1.1;
		letter-spacing: -0.02em;
		margin: 0 0 1rem;
	}
	:global(h2) {
		font-size: 1.6rem;
		margin: 0 0 0.75rem;
	}
	:global(h3) {
		font-size: 1.05rem;
		margin: 1.5rem 0 0.5rem;
	}
	:global(.muted) {
		color: var(--muted);
	}
	:global(.lead) {
		font-size: 1.2rem;
		color: var(--muted);
		max-width: 40em;
	}
	header,
	main,
	footer {
		max-width: 960px;
		margin: 0 auto;
		padding: 0 1.25rem;
	}
	nav {
		display: flex;
		flex-wrap: wrap;
		gap: 0.4rem 1.25rem;
		align-items: center;
		padding: 1rem 0;
		font-size: 0.95rem;
	}
	nav a {
		color: var(--muted);
		text-decoration: none;
	}
	nav a:hover,
	nav a[aria-current='page'] {
		color: var(--fg);
	}
	.links {
		display: contents;
	}
	/* Phones: the brand and theme toggle on one row, the links in one row below
	   scrolls sideways if it must, rather than wrapping raggedly. */
	@media (max-width: 640px) {
		nav {
			display: grid;
			grid-template-columns: 1fr auto;
			grid-template-areas: 'brand toggle' 'links links';
			gap: 0.5rem;
			padding: 0.75rem 0 0.5rem;
		}
		.brand {
			grid-area: brand;
		}
		nav > :global(button) {
			grid-area: toggle;
		}
		.links {
			grid-area: links;
			display: flex;
			gap: 1.1rem;
			overflow-x: auto;
			white-space: nowrap;
			scrollbar-width: none;
			margin: 0 -1.25rem;
			padding: 0.25rem 1.25rem;
		}
		:global(body) {
			font-size: 15px;
		}
		:global(.lead) {
			font-size: 1.05rem;
		}
		:global(h2) {
			font-size: 1.35rem;
		}
		:global(pre) {
			padding: 0.8rem 0.9rem;
			font-size: 0.82em;
			margin-left: -0.25rem;
			margin-right: -0.25rem;
		}
	}
	.brand {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		font-weight: 700;
		font-family: var(--mono);
		color: var(--fg) !important;
		margin-right: auto;
	}
	footer {
		border-top: 1px solid var(--line);
		margin-top: 3rem;
		padding-top: 1.5rem;
		padding-bottom: 3rem;
		color: var(--muted);
		font-size: 0.9rem;
	}
	footer p {
		margin: 0.3rem 0;
	}
	:global(pre) {
		background: var(--code);
		border: 1px solid var(--line);
		border-radius: var(--radius);
		padding: 1rem 1.2rem;
		overflow-x: auto;
		line-height: 1.5;
	}
	/* Highlighted at build time (#lib/server/highlight.ts): each token carries
	   its two colours as --shiki-light and --shiki-dark. */
	:global(pre[data-lang] span) {
		color: light-dark(var(--shiki-light), var(--shiki-dark));
	}
</style>
