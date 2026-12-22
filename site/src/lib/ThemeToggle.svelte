<!-- Cycles the colour theme: system → light → dark. The choice is kept in
     localStorage and applied as <html data-theme>, which app.html also reads
     before the first paint. -->
<script lang="ts">
	import { onMount } from 'svelte';

	type Theme = 'system' | 'light' | 'dark';
	const next: Record<Theme, Theme> = { system: 'light', light: 'dark', dark: 'system' };
	const label: Record<Theme, string> = {
		system: 'Theme: system',
		light: 'Theme: light',
		dark: 'Theme: dark'
	};

	let theme = $state<Theme>('system');

	onMount(() => {
		const saved = document.documentElement.dataset.theme;
		if (saved === 'light' || saved === 'dark') theme = saved;
	});

	function cycle() {
		theme = next[theme];
		const root = document.documentElement;
		try {
			if (theme === 'system') {
				delete root.dataset.theme;
				localStorage.removeItem('theme');
			} else {
				root.dataset.theme = theme;
				localStorage.setItem('theme', theme);
			}
		} catch {
			// Storage blocked: the theme still applies to this page.
		}
	}
</script>

<button type="button" onclick={cycle} aria-label={label[theme]} title={label[theme]}>
	<svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true">
		{#if theme === 'light'}
			<circle cx="12" cy="12" r="4.5" />
			<path d="M12 2v2.5M12 19.5V22M2 12h2.5M19.5 12H22M4.9 4.9l1.8 1.8M17.3 17.3l1.8 1.8M4.9 19.1l1.8-1.8M17.3 6.7l1.8-1.8" />
		{:else if theme === 'dark'}
			<path d="M20.5 14.5A8.5 8.5 0 0 1 9.5 3.5a8.5 8.5 0 1 0 11 11z" />
		{:else}
			<rect x="3" y="4.5" width="18" height="12" rx="2" />
			<path d="M8.5 20h7M12 16.5V20" />
		{/if}
	</svg>
</button>

<style>
	button {
		display: grid;
		place-items: center;
		width: 34px;
		height: 34px;
		padding: 0;
		border: 1px solid var(--line);
		border-radius: 8px;
		background: var(--card);
		color: var(--muted);
		cursor: pointer;
	}
	button:hover {
		color: var(--fg);
	}
	svg {
		fill: none;
		stroke: currentColor;
		stroke-width: 1.8;
		stroke-linecap: round;
		stroke-linejoin: round;
	}
</style>
