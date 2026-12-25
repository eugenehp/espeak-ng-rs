// Builds what the demo loads at run time into `static/`:
//
//   static/espeak-ng-web.wasm   the engine, from `site/wasm` (wasm32-wasip1)
//   static/data/                the espeak-ng data the engine reads
//   static/data/manifest.json   which files to load, and the voice list
//   src/lib/generated/site.json the voice list and contributors, for the pages
//   static/samples/*.wav        one sentence in each voice preset, rendered by
//                               the engine above, for the home page
//
// The worker loads the shared files once and a language's dictionary when the
// language is first used, so the page never fetches all 30 MB.

import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { WASI } from 'node:wasi';

const site = path.resolve(import.meta.dirname, '..');
const repo = path.resolve(site, '..');
const src = path.join(repo, 'espeak-ng-data');
const out = path.join(site, 'static');
const dataOut = path.join(out, 'data');

// --- engine ---------------------------------------------------------------

execFileSync(
	'cargo',
	['build', '--release', '--target', 'wasm32-wasip1', '--manifest-path', 'wasm/Cargo.toml'],
	{ cwd: site, stdio: 'inherit' }
);
fs.copyFileSync(
	path.join(site, 'wasm/target/wasm32-wasip1/release/espeak-ng-web.wasm'),
	path.join(out, 'espeak-ng-web.wasm')
);

// --- data -----------------------------------------------------------------

/** Every file under `dir`, as paths relative to `src`. */
function walk(dir) {
	return fs.readdirSync(path.join(src, dir), { withFileTypes: true }).flatMap((e) => {
		const rel = path.posix.join(dir, e.name);
		return e.isDirectory() ? walk(rel) : [rel];
	});
}

// `voices/mb` describes MBROLA voices, which need databases the demo lacks.
const shared = [
	'phontab',
	'phonindex',
	'phondata',
	'intonations',
	...walk('lang'),
	...walk('voices/!v')
];
const dicts = fs
	.readdirSync(src)
	.filter((f) => f.endsWith('_dict'))
	.map((f) => f.slice(0, -'_dict'.length))
	.sort();

fs.rmSync(dataOut, { recursive: true, force: true });
for (const rel of [...shared, ...dicts.map((d) => `${d}_dict`)]) {
	fs.mkdirSync(path.dirname(path.join(dataOut, rel)), { recursive: true });
	fs.copyFileSync(path.join(src, rel), path.join(dataOut, rel));
}

/** The `name`, first `language` and `dictionary` lines of a voice file. */
function parseVoice(rel) {
	const v = {};
	for (const line of fs.readFileSync(path.join(src, rel), 'latin1').split('\n')) {
		const [key, value] = line.trim().split(/\s+/, 2);
		if (key === 'name' && !v.name) v.name = line.trim().slice(5).trim();
		if (key === 'language' && !v.language) v.language = value;
		if (key === 'dictionary' && !v.dictionary) v.dictionary = value;
	}
	return v;
}

// The dictionaries a voice may open, mirroring `resolve_dict_stem`: its
// `dictionary` line, then each prefix of its language tag. English is always
// added, since many languages switch to it for English words.
function dictsFor(v) {
	const parts = v.language.split('-');
	const stems = [v.dictionary, ...parts.map((_, i) => parts.slice(0, parts.length - i).join('-'))];
	return [...new Set([...stems, 'en'])].filter((s) => s && dicts.includes(s));
}

// `lang/<family>/…`; a voice file directly under `lang/` is a language isolate.
const families = {
	aav: 'Austroasiatic',
	art: 'Constructed',
	azc: 'Uto-Aztecan',
	bat: 'Baltic',
	bnt: 'Bantu',
	cau: 'Caucasian',
	ccs: 'Kartvelian',
	cel: 'Celtic',
	cus: 'Cushitic',
	dra: 'Dravidian',
	esx: 'Eskimo-Aleut',
	eu: 'Language isolate',
	gmq: 'North Germanic',
	gmw: 'West Germanic',
	grk: 'Greek',
	inc: 'Indic',
	ine: 'Indo-European',
	ira: 'Iranian',
	iro: 'Iroquoian',
	itc: 'Italic',
	jpx: 'Japonic',
	ko: 'Koreanic',
	map: 'Austronesian',
	miz: 'Mixe-Zoque',
	myn: 'Mayan',
	poz: 'Malayo-Polynesian',
	qu: 'Quechuan',
	roa: 'Romance',
	sai: 'South American',
	sem: 'Semitic',
	sit: 'Sino-Tibetan',
	tai: 'Tai',
	trk: 'Turkic',
	urj: 'Uralic',
	xgn: 'Mongolic',
	zle: 'East Slavic',
	zls: 'South Slavic',
	zlw: 'West Slavic'
};

const voices = [];
for (const rel of walk('lang')) {
	const v = parseVoice(rel);
	if (!v.language || voices.some((x) => x.id === v.language)) continue;
	const dict = dictsFor(v);
	if (dict.length === 0) continue;
	voices.push({
		id: v.language,
		name: v.name || v.language,
		family: families[rel.split('/')[1]] ?? '',
		dicts: dict.map((d) => `${d}_dict`)
	});
}
voices.sort((a, b) => a.name.localeCompare(b.name));

const variants = walk('voices/!v')
	.map((rel) => path.posix.basename(rel))
	.sort((a, b) => a.localeCompare(b));

fs.writeFileSync(
	path.join(dataOut, 'manifest.json'),
	JSON.stringify(
		{ shared, voices: voices.map(({ id, name, dicts }) => ({ id, name, dicts })), variants },
		null,
		'\t'
	) + '\n'
);

// --- samples --------------------------------------------------------------

// The same sentence with eSpeak NG's own voice and each preset,
// rendered by the engine the demo runs, under Node's WASI.
const sampleText = 'The birch canoe slid on the smooth planks, and the sun rose over the quiet lake.';
const samples = [
	{ sound: '', label: 'eSpeak NG', note: 'the default, identical to C' },
	{ sound: 'natural', label: 'Natural', note: 'calmer pace, livelier intonation' },
	{ sound: 'warm', label: 'Warm', note: 'natural, on a lower voice' },
	{ sound: 'female', label: 'Female', note: 'natural, on the f2 voice' },
	{ sound: 'clear', label: 'Clear', note: 'slower and plainer, for long listening' }
];
const samplesOut = path.join(out, 'samples');
fs.rmSync(samplesOut, { recursive: true, force: true });
fs.mkdirSync(samplesOut, { recursive: true });
const wasmModule = await WebAssembly.compile(fs.readFileSync(path.join(out, 'espeak-ng-web.wasm')));
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'espeak-samples-'));
fs.writeFileSync(path.join(tmp, 'text'), sampleText);
for (const s of samples) {
	s.file = `samples/${s.sound || 'default'}.wav`;
	const stdin = fs.openSync(path.join(tmp, 'text'), 'r');
	const stdout = fs.openSync(path.join(out, s.file), 'w');
	const rate = { '': 175, clear: 160 }[s.sound] ?? 165;
	const wasi = new WASI({
		version: 'preview1',
		args: ['espeak-ng-web', 'wav', 'en-us', String(rate), '50', s.sound],
		preopens: { '/data': src },
		stdin,
		stdout,
		returnOnExit: true
	});
	const code = wasi.start(await WebAssembly.instantiate(wasmModule, wasi.getImportObject()));
	fs.closeSync(stdin);
	fs.closeSync(stdout);
	if (code !== 0) throw new Error(`assets: rendering the ${s.label} sample failed (${code})`);
}
fs.rmSync(tmp, { recursive: true, force: true });

// --- contributors ---------------------------------------------------------

// From the GitHub API, which links commits to accounts; `anon=1` adds the
// authors it can't link, by name only. Offline, fall back to the git log.
async function contributors() {
	const headers = { Accept: 'application/vnd.github+json' };
	if (process.env.GITHUB_TOKEN) headers.Authorization = `Bearer ${process.env.GITHUB_TOKEN}`;
	try {
		const res = await fetch(
			'https://api.github.com/repos/eugenehp/espeak-ng-rs/contributors?anon=1&per_page=100',
			{ headers, signal: AbortSignal.timeout(10_000) }
		);
		if (!res.ok) throw new Error(`HTTP ${res.status}`);
		return (await res.json())
			.filter((c) => c.type !== 'Bot')
			.map((c) =>
				c.type === 'Anonymous'
					? { name: c.name, commits: c.contributions }
					: { name: c.login, url: c.html_url, avatar: c.avatar_url, commits: c.contributions }
			);
	} catch (e) {
		console.warn(`assets: GitHub contributors unavailable (${e.message}); using git log`);
		const log = execFileSync('git', ['shortlog', '-sn', '--no-merges', 'HEAD'], { cwd: repo, encoding: 'utf8' });
		return log
			.trim()
			.split('\n')
			.map((line) => line.trim().match(/^(\d+)\s+(.+)$/))
			.filter(Boolean)
			.map(([, n, name]) => ({ name, commits: Number(n) }));
	}
}

const generated = path.join(site, 'src/lib/generated');
fs.mkdirSync(generated, { recursive: true });
fs.writeFileSync(
	path.join(generated, 'site.json'),
	JSON.stringify(
		{
			voices: voices.map(({ id, name, family }) => ({ id, name, family })),
			variants,
			dicts: dicts.length,
			samples: { text: sampleText, voices: samples },
			contributors: await contributors()
		},
		null,
		'\t'
	) + '\n'
);
console.log(
	`assets: ${voices.length} voices, ${variants.length} variants, ${dicts.length} dictionaries, ${samples.length} samples`
);
