import fs from 'node:fs';
import adapter from '@sveltejs/adapter-static';
import { sveltekit } from '@sveltejs/kit/vite';
import { defineConfig } from 'vite';
import { highlightCode } from './src/lib/server/highlight';

// The crate's version, from the root manifest, so the install snippets follow
// each release without anyone editing the site.
const version = fs
	.readFileSync(new URL('../Cargo.toml', import.meta.url), 'utf8')
	.match(/^\[package\][^[]*?^version\s*=\s*"([^"]+)"/m)?.[1];
if (!version) throw new Error('vite.config: no [package] version in ../Cargo.toml');

export default defineConfig({
	plugins: [
		sveltekit({
			compilerOptions: {
				runes: ({ filename }) =>
					filename.split(/[/\\]/).includes('node_modules') ? undefined : true
			},
			preprocess: [highlightCode({ version })],
			adapter: adapter(),
			// GitHub Pages serves a project site from `/<repo>`; the deploy
			// workflow sets BASE_PATH to that.
			paths: { base: (process.env.BASE_PATH ?? '') as '' | `/${string}` }
		})
	],
	worker: { format: 'es' },
	// `npm run preview:lan` serves the built site to the local network: allow
	// mDNS names (`<machine>.local`) as well as IP addresses.
	preview: { allowedHosts: ['.local'] }
});
