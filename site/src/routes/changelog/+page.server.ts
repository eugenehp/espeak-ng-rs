import { Marked } from 'marked';
import changelog from '../../../../CHANGELOG.md?raw';
import { repoUrl } from '#lib/site.ts';

// Renders the repository's CHANGELOG.md at build time.

/** `## [0.3.0] - 2026-11-28` → `0.3.0`, the release's anchor. */
const slug = (text: string) =>
	text
		.replace(/^\[([^\]]+)\].*$/, '$1')
		.toLowerCase()
		.replace(/[^a-z0-9.]+/g, '-');

/** Issue numbers: this repository's are small; four-digit ones are eSpeak NG's. */
const issueLinks = (html: string) =>
	html.replace(/(^|[\s(/,-])#(\d{1,5})\b/g, (_m, pre: string, n: string) => {
		const repo = Number(n) >= 1000 ? 'https://github.com/espeak-ng/espeak-ng' : repoUrl;
		return `${pre}<a href="${repo}/issues/${n}">#${n}</a>`;
	});

export function load() {
	const releases: { id: string; title: string }[] = [];
	const marked = new Marked({
		renderer: {
			heading({ tokens, depth }) {
				const text = this.parser.parseInline(tokens);
				if (depth === 2) {
					const raw = tokens.map((t) => t.raw).join('');
					const id = slug(raw);
					releases.push({ id, title: raw.replace(/^\[([^\]]+)\]/, '$1') });
					return `<h2 id="${id}"><a href="#${id}">${text}</a></h2>\n`;
				}
				return `<h${depth}>${text}</h${depth}>\n`;
			}
		}
	});
	// The page has its own title and introduction.
	const body = changelog.replace(/^# Changelog[\s\S]*?(?=^## )/m, '');
	const html = issueLinks(marked.parse(body, { async: false }));
	return { html, releases };
}
