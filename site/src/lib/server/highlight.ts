// Syntax highlighting with Shiki, run at build time only: code blocks reach
// the browser as coloured HTML, and no highlighter is shipped to it.
//
// Each token gets its colours as `--shiki-light` and `--shiki-dark`
// variables; the layout's CSS picks one with `light-dark()`.

import { getSingletonHighlighter } from 'shiki';

const langs = ['rust', 'bash', 'toml'] as const;
export type Lang = (typeof langs)[number];

const themes = { light: 'github-light', dark: 'github-dark' } as const;

/** The highlighted lines of `code`, as the inner HTML of a `<code>` element. */
export async function highlight(code: string, lang: Lang): Promise<string> {
	const shiki = await getSingletonHighlighter({ themes: Object.values(themes), langs: [...langs] });
	const html = shiki.codeToHtml(code, { lang, themes, defaultColor: false });
	return html.slice(html.indexOf('<code>') + '<code>'.length, html.lastIndexOf('</code>'));
}

/**
 * A Svelte preprocessor that highlights `<pre data-lang="…"><code>…</code></pre>`
 * blocks in components. The code may be plain text or a `{`…`}` template
 * literal, as written for text with braces in it.
 */
export function highlightCode() {
	const block = /<pre([^>]*?)\sdata-lang="(\w+)"([^>]*)><code>(\{`([\s\S]*?)`\}|[^{<]*)<\/code><\/pre>/g;
	return {
		name: 'highlight-code',
		async markup({ content }: { content: string }) {
			if (!content.includes('data-lang=')) return;
			const jobs: Promise<string>[] = [];
			content.replace(block, (_m, before: string, lang: string, after: string, body: string, literal?: string) => {
				// Undo the template literal's escapes (`\\`, `\``, `\${`), or the
				// HTML entities of plain text.
				const code =
					literal !== undefined
						? literal.replace(/\\(.)/g, '$1')
						: body.replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&amp;/g, '&');
				jobs.push(
					highlight(code, lang as Lang).then(
						// Braces in the output would read as Svelte expressions.
						(html) =>
							`<pre${before} data-lang="${lang}"${after}><code>${html.replace(/\{/g, '&#123;').replace(/\}/g, '&#125;')}</code></pre>`
					)
				);
				return '';
			});
			const out = await Promise.all(jobs);
			let i = 0;
			return { code: content.replace(block, () => out[i++]) };
		}
	};
}
