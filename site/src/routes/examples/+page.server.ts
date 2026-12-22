import { highlight } from '#lib/server/highlight.ts';

// The examples are real programs in `site/examples`, compiled in CI; each
// starts with a `//!` title line and a `//!` description line. This runs at
// build time only, so the page ships highlighted HTML.
const files = import.meta.glob('../../../examples/src/bin/*.rs', {
	query: '?raw',
	import: 'default',
	eager: true
}) as Record<string, string>;

const order = ['ipa', 'wav', 'words', 'word_timings', 'streaming', 'background', 'voices', 'bundled'];

export async function load() {
	const examples = await Promise.all(
		Object.entries(files).map(async ([path, source]) => {
			const name = path.split('/').pop()!.replace(/\.rs$/, '');
			const lines = source.split('\n');
			const docs = lines.filter((l) => l.startsWith('//!')).map((l) => l.slice(3).trim());
			const code = lines.slice(lines.findIndex((l) => !l.startsWith('//!'))).join('\n').trim();
			return {
				name,
				title: docs[0] ?? name,
				body: docs.slice(1).join(' '),
				html: await highlight(code, 'rust')
			};
		})
	);
	return { examples: examples.sort((a, b) => order.indexOf(a.name) - order.indexOf(b.name)) };
}
