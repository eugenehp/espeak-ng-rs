// Facts about the site that several pages and the SEO tags share.

/** Where GitHub Pages serves the site; canonical URLs and the sitemap use it. */
export const siteUrl = 'https://eugenehp.github.io/espeak-ng-rs';
export const repoUrl = 'https://github.com/eugenehp/espeak-ng-rs';
export const docsUrl = 'https://docs.rs/espeak-ng';
export const crateUrl = 'https://crates.io/crates/espeak-ng';
export const siteName = 'espeak-ng-rs';
export const tagline = 'eSpeak NG text-to-speech in pure Rust';

/** Pages, for the navigation and the sitemap. */
export const pages = [
	{ path: '/', label: 'Home' },
	{ path: '/docs', label: 'Docs' },
	{ path: '/examples', label: 'Examples' },
	{ path: '/bindings', label: 'Bindings' },
	{ path: '/languages', label: 'Languages' },
	{ path: '/changelog', label: 'Changelog' }
] as const;
