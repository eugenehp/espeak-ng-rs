<!-- Title, description, canonical URL, Open Graph / Twitter card and
     optional JSON-LD for one page. -->
<script lang="ts">
	import { siteName, siteUrl } from './site';

	interface Props {
		title: string;
		description: string;
		/** The page's path from the site root, e.g. `/docs`. */
		path: string;
		jsonLd?: Record<string, unknown>;
	}

	let { title, description, path, jsonLd }: Props = $props();

	const url = $derived(siteUrl + (path === '/' ? '/' : `${path}/`));
	const fullTitle = $derived(path === '/' ? title : `${title} · ${siteName}`);
	const image = `${siteUrl}/social-card.png`;
	// Kept out of the template literal below so the closing tag is not read
	// as the end of this component's script.
	const ld = $derived(
		jsonLd
			? `<script type="application/ld+json">${JSON.stringify(jsonLd).replace(/</g, '\\u003c')}</` +
					'script>'
			: ''
	);
</script>

<svelte:head>
	<title>{fullTitle}</title>
	<meta name="description" content={description} />
	<link rel="canonical" href={url} />

	<meta property="og:type" content="website" />
	<meta property="og:site_name" content={siteName} />
	<meta property="og:title" content={fullTitle} />
	<meta property="og:description" content={description} />
	<meta property="og:url" content={url} />
	<meta property="og:image" content={image} />
	<meta property="og:image:width" content="1200" />
	<meta property="og:image:height" content="630" />
	<meta property="og:image:alt" content="espeak-ng-rs — eSpeak NG text-to-speech in pure Rust" />

	<meta name="twitter:card" content="summary_large_image" />
	<meta name="twitter:title" content={fullTitle} />
	<meta name="twitter:description" content={description} />
	<meta name="twitter:image" content={image} />

	{@html ld}
</svelte:head>
