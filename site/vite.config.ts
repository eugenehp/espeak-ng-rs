import adapter from '@sveltejs/adapter-static';
import { sveltekit } from '@sveltejs/kit/vite';
import { defineConfig } from 'vite';
import { highlightCode } from './src/lib/server/highlight';

export default defineConfig({
	plugins: [
		sveltekit({
			compilerOptions: {
				runes: ({ filename }) =>
					filename.split(/[/\\]/).includes('node_modules') ? undefined : true
			},
			preprocess: [highlightCode()],
			adapter: adapter(),
			// GitHub Pages serves a project site from `/<repo>`; the deploy
			// workflow sets BASE_PATH to that.
			paths: { base: (process.env.BASE_PATH ?? '') as '' | `/${string}` }
		})
	],
	worker: { format: 'es' }
});
