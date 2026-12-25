<script lang="ts">
	import { resolve } from '$app/paths';
	import Seo from '#lib/Seo.svelte';
	import data from '#lib/generated/site.json';
	import { docsUrl, repoUrl } from '#lib/site.ts';

	const sections = [
		['install', 'Installation'],
		['quick-start', 'Quick start'],
		['data', 'Data directory'],
		['bundled-data', 'Bundled data'],
		['engine', 'Voices and parameters'],
		['presets', 'Voice presets'],
		['ipa', 'IPA output'],
		['audio', 'Audio output'],
		['cli', 'Command line'],
		['features', 'Cargo features'],
		['wasm', 'WebAssembly'],
		['bindings', 'Other languages'],
		['limitations', 'Known limitations']
	] as const;
</script>

<Seo
	title="Documentation"
	description="How to use espeak-ng-rs: installation, the data directory, bundled data crates, voices and parameters, IPA and audio output, the espeak-ng command line, Cargo features and WebAssembly."
	path="/docs"
/>

<div class="layout">
	<aside>
		<nav aria-label="On this page">
			{#each sections as [id, label] (id)}
				<a href="#{id}">{label}</a>
			{/each}
			<hr />
			<a class="external" href={docsUrl}>API reference ↗</a>
			<a class="external" href="{repoUrl}/blob/main/MIGRATION.md">Migrating from 0.2 ↗</a>
			<a class="external" href={resolve('/changelog')}>Changelog</a>
		</nav>
	</aside>

	<article>
		<h1>Documentation</h1>
		<p class="lead">
			A guide to the crate. The <a href={docsUrl}>API reference on docs.rs</a> lists every type and
			function.
		</p>

		<h2 id="install">Installation</h2>
		<pre data-lang="bash"><code>{`# the library
cargo add espeak-ng

# the command line: espeak-ng-rs, and an espeak-ng that may shadow the C one
cargo install espeak-ng
# only espeak-ng-rs, so the C espeak-ng stays first on PATH
cargo install espeak-ng --no-default-features`}</code></pre>
		<p>
			The crate needs eSpeak NG's compiled data at run time: a system install, the copy in the
			repository, or the <a href="#bundled-data">bundled data crates</a>.
		</p>

		<h2 id="quick-start">Quick start</h2>
		<pre data-lang="rust"><code>{`use espeak_ng::EspeakNg;

let engine = EspeakNg::new("en")?;          // espeak_ng_Initialize + SetVoiceByName
let ipa = engine.text_to_phonemes("hello")?; // espeak_TextToPhonemes
let (samples, rate) = engine.synth("hello")?; // espeak_ng_Synthesize: i16 PCM, 22 050 Hz

// or, for a single call
let ipa = espeak_ng::text_to_ipa("de", "schön")?;   // "ʃˈøːn"
let (pcm, rate) = espeak_ng::text_to_pcm("en", "hi")?;`}</code></pre>
		<p>The engine maps onto the C API one call at a time:</p>
		<table>
			<thead><tr><th>C</th><th>Rust</th></tr></thead>
			<tbody>
				<tr><td><code>espeak_ng_Initialize()</code></td><td><code>EspeakNg::new()</code></td></tr>
				<tr><td><code>espeak_ng_SetVoiceByName()</code></td><td><code>EspeakNg::set_voice()</code></td></tr>
				<tr><td><code>espeak_ng_SetParameter()</code></td><td><code>EspeakNg::set_parameter()</code></td></tr>
				<tr><td><code>espeak_ng_Synthesize()</code></td><td><code>EspeakNg::synth()</code></td></tr>
				<tr><td><code>espeak_TextToPhonemes()</code></td><td><code>EspeakNg::text_to_phonemes()</code></td></tr>
				<tr><td><code>espeak_ng_GetSampleRate()</code></td><td><code>EspeakNg::sample_rate()</code></td></tr>
				<tr><td><code>espeak_ng_Terminate()</code></td><td><code>drop(engine)</code></td></tr>
			</tbody>
		</table>

		<h2 id="data">Data directory</h2>
		<p><code>EspeakNg::new</code> looks for the data in this order:</p>
		<ol>
			<li>the <code>ESPEAK_DATA_PATH</code> environment variable;</li>
			<li><code>espeak-ng-data/</code> next to the running executable;</li>
			<li><code>espeak-ng-data/</code> in the current directory;</li>
			<li>
				the per-user directory: <code>$XDG_DATA_HOME/espeak-ng-data</code> or
				<code>~/.local/share/espeak-ng-data</code>, <code>%LOCALAPPDATA%\espeak-ng-data</code> on
				Windows;
			</li>
			<li><code>/usr/share/espeak-ng-data</code>, the system install.</li>
		</ol>
		<p>
			Or name it yourself with <code>EspeakNg::with_data_dir(lang, path)</code> or
			<code>EspeakNg::builder().data_dir(path)</code>. The repository carries a full copy, built from
			eSpeak NG <code>master</code>: {data.dicts} dictionaries, the language definitions under
			<code>lang/</code>, voice variants, MBROLA voice definitions and the phoneme tables.
		</p>

		<h3>Downloading the data</h3>
		<p>
			Each <a href="{repoUrl}/releases">release</a> carries the data as downloads: the whole set
			(<code>espeak-ng-data.tar.gz</code> or <code>.zip</code>), the core files without dictionaries
			(<code>espeak-ng-data-core.*</code>), every <code>&lt;lang&gt;_dict</code> on its own, a
			<code>manifest.json</code> with each file's checksum and the dictionary each voice reads, and
			<code>SHA256SUMS</code>. The download scripts verify the files and put them in the per-user
			directory, where the command line and every <a href={resolve('/bindings')}>binding</a> find them:
		</p>
		<pre data-lang="bash"><code>{`# everything
curl -fsSL https://github.com/eugenehp/espeak-ng-rs/releases/latest/download/get-espeak-ng-data.sh | sh
# the core files and two languages, from a given release
curl -fsSL https://github.com/eugenehp/espeak-ng-rs/releases/latest/download/get-espeak-ng-data.sh \\
    | sh -s -- --lang en,de --version v{%version%}
# Windows (PowerShell)
irm https://github.com/eugenehp/espeak-ng-rs/releases/latest/download/get-espeak-ng-data.ps1 | iex`}</code></pre>
		<p>
			The file names carry no version, so
			<code>releases/latest/download/espeak-ng-data.tar.gz</code> is a stable link for scripts and
			container images.
		</p>

		<h2 id="bundled-data">Bundled data</h2>
		<p>
			To ship without a system install, the data is published as crates and embedded at compile time.
			Enable everything, or only the languages you need, then write the files out at start-up:
		</p>
		<pre data-lang="toml"><code>{`# Cargo.toml
espeak-ng = { version = "{%version%}", features = ["bundled-data"] }            # all languages
espeak-ng = { version = "{%version%}", features = ["bundled-data-en", "bundled-data-uk"] }`}</code></pre>
		<pre data-lang="rust"><code>{`let dir = std::env::temp_dir().join("espeak-ng-data");
espeak_ng::install_bundled_languages(&dir, &["en", "uk"])?; // or install_bundled_data(&dir)
let engine = espeak_ng::EspeakNg::with_data_dir("uk", &dir)?;

espeak_ng::bundled_languages();          // which languages this build embeds
espeak_ng::has_bundled_language("uk");   // true`}</code></pre>
		<p>
			Or skip the disk: every data read goes through <code>espeak_ng::vfs</code>, which serves files
			registered in memory ahead of the disk, under any path.
		</p>
		<pre data-lang="rust"><code>{`let dir = espeak_ng::vfs::bundled_data_dir();   // the bundled data, mounted in memory
let engine = espeak_ng::EspeakNg::with_data_dir("en", dir)?;

espeak_ng::vfs::add_file("/espeak-ng-data/en_dict", bytes);   // any file, e.g. where there is no filesystem`}</code></pre>

		<h2 id="engine">Voices and parameters</h2>
		<p>
			A voice is a language code from the <a href={resolve('/languages')}>languages list</a>, with an
			optional <a href="{resolve('/languages')}#variants">variant</a> after a <code>+</code>:
			<code>en-us+f3</code>. Parameters take the same ranges as eSpeak NG:
		</p>
		<pre data-lang="rust"><code>{`use espeak_ng::{EspeakNg, Gender, Parameter, VoiceSpec};

let mut engine = EspeakNg::builder().voice("en-us").rate(175).pitch(50).build()?;
engine.set_parameter(Parameter::Rate, 220);   // words per minute, 80–450
engine.set_parameter(Parameter::Pitch, 60);   // 0–100
engine.set_parameter(Parameter::Range, 20);   // 0 = monotone
engine.set_parameter(Parameter::WordGap, 5);  // ×10 ms between words

engine.set_voice("fr");
engine.set_voice_by_spec(VoiceSpec::builder().language("en").gender(Gender::Female).build());`}</code></pre>
		<p>
			<code>espeak_ng::voices::list_voices(dir)</code> enumerates the installed voices, and
			<code>find_voice</code> picks the best match for a language, name and gender, as
			<code>espeak_ng_SetVoiceByProperties</code> does.
		</p>

		<h2 id="presets">Voice presets</h2>
		<p>
			A preset chooses a voice variant, rate, pitch range and word gap together: <code>natural</code> (a
			calmer pace, livelier intonation), <code>clear</code> (slower, with clear word boundaries, for long
			listening), <code>warm</code> (<code>natural</code> on the lower <code>m1</code> voice) and
			<code>female</code> (<code>natural</code> on <code>f2</code>); <code>default</code> is eSpeak NG's
			own voice. They are eSpeak NG's own settings, so each still sounds like eSpeak NG.
		</p>
		<pre data-lang="rust"><code>{`use espeak_ng::{EspeakNg, Parameter, Preset};

let mut engine = EspeakNg::new("en-us")?.with_preset(Preset::Natural);
engine.set_parameter(Parameter::Rate, 180);    // settings given afterwards still apply`}</code></pre>
		<pre data-lang="bash"><code>{`espeak-ng-rs --preset natural -w out.wav "Hello there."`}</code></pre>
		<p>Every <a href={resolve('/bindings')}>binding</a> has them too.</p>

		<h2 id="ipa">IPA output</h2>
		<p>
			<code>text_to_phonemes</code> returns IPA with stress marks, one clause per line. For a
			phonemizer-style pipeline, keep the punctuation and join the clauses:
		</p>
		<pre data-lang="rust"><code>{`engine.text_to_phonemes("Hello, world. How are you?")?;
// "həlˈəʊ\\nwˈɜːld\\nhˈaʊ ɑː juː"
engine.text_to_phonemes_phonemizer("Hello, world. How are you?")?;
// "həlˈəʊ, wˈɜːld. hˈaʊ ɑː juː?"

engine.text_to_phoneme_words("read the record")?; // per word: text, byte span, IPA`}</code></pre>
		<p>
			<code>text_to_phonemes_with_options</code> sets punctuation, clause flattening and SSML one at a
			time.
		</p>

		<h2 id="audio">Audio output</h2>
		<p>
			Audio is 16-bit mono PCM at 22 050 Hz. Besides <code>synth</code>, which returns the whole
			utterance:
		</p>
		<ul>
			<li><code>synth_streaming</code> calls back clause by clause, so playback can start early;</li>
			<li><code>synth_with_word_events</code> adds each word's start and end, in samples and ms;</li>
			<li><code>synth_with_events</code> returns the full event list (words, sentences, marks);</li>
			<li>
				<code>async_synth::AsyncSynth</code> runs a cancellable queue on a worker thread;
				<code>tokio_synth</code> (feature <code>tokio-runtime</code>) does the same on tokio;
			</li>
			<li><code>synth_many</code> (feature <code>parallel</code>) renders many texts on rayon.</li>
		</ul>
		<p>
			With <code>set_markup(true)</code> the input is SSML. See the
			<a href={resolve('/examples')}>examples</a> for complete programs.
		</p>

		<h2 id="cli">Command line</h2>
		<p>
			<code>espeak-ng-rs</code> accepts the upstream options it implements. There is no audio playback:
			write WAV with <code>-w</code> or <code>--stdout</code>.
		</p>
		<pre data-lang="bash"><code>{`espeak-ng-rs -q --ipa -v en-us "When choices cease"   # IPA to stdout
espeak-ng-rs -x -v de "Guten Morgen"                   # phoneme mnemonics
espeak-ng-rs -v fr -s 150 -p 60 -w out.wav "Bonjour"   # speed, pitch, WAV file
espeak-ng-rs --stdout -v es "Hola" > hola.wav
espeak-ng-rs -m -v en "<speak>Hi <break time='1s'/> there</speak>" -w ssml.wav
espeak-ng-rs --voices=pt                               # list voices
espeak-ng-rs --help`}</code></pre>

		<h2 id="features">Cargo features</h2>
		<table>
			<thead><tr><th>Feature</th><th>What it does</th></tr></thead>
			<tbody>
				<tr><td><code>install-espeak-ng-shim</code> (default)</td><td>Also builds an <code>espeak-ng</code> executable.</td></tr>
				<tr><td><code>bundled-data</code></td><td>Embeds all the data; enables <code>install_bundled_data()</code>.</td></tr>
				<tr><td><code>bundled-data-&lt;lang&gt;</code></td><td>Embeds the phoneme data and one language's dictionary.</td></tr>
				<tr><td><code>parallel</code></td><td><code>synth_many</code> on the rayon thread pool.</td></tr>
				<tr><td><code>tokio-runtime</code></td><td>Async synthesis on tokio (<code>tokio_synth</code>).</td></tr>
				<tr><td><code>c-oracle</code></td><td>Links <code>libespeak-ng</code> to compare against C (tests, benchmarks).</td></tr>
				<tr><td><code>bundled-espeak</code></td><td>Builds eSpeak NG 1.52.0 from source for the benchmarks.</td></tr>
				<tr><td><code>wav-analysis</code></td><td>WAV and pitch analysis helpers for verifying output.</td></tr>
			</tbody>
		</table>

		<h2 id="wasm">WebAssembly</h2>
		<p>
			The library compiles for <code>wasm32-wasip1</code> unchanged. The <a href={resolve('/')}>demo</a>
			wraps it in a small WASI command (<a href="{repoUrl}/tree/main/site/wasm"><code>site/wasm</code></a>)
			and runs it in a Web Worker with
			<a href="https://github.com/bjorn3/browser_wasi_shim">browser_wasi_shim</a>, which gives the
			engine an in-memory data directory. Under a WASI runtime such as wasmtime, point it at the data
			on disk:
		</p>
		<pre data-lang="bash"><code>{`cargo build --release --target wasm32-wasip1 --manifest-path site/wasm/Cargo.toml
echo "hello" | wasmtime run --dir espeak-ng-data::/data \\
    site/wasm/target/wasm32-wasip1/release/espeak-ng-web.wasm ipa en-us 175 50`}</code></pre>

		<h2 id="bindings">Other languages</h2>
		<p>
			The engine is also available from C, C++, Python, Node.js, the browser (wasm-bindgen), Go, C#,
			Swift, Java, Kotlin, Ruby and Zig, each with every language's data built in. See
			<a href={resolve('/bindings')}>Language bindings</a>.
		</p>

		<h2 id="limitations">Known limitations</h2>
		<ul>
			<li>No audio device playback; output is PCM or WAV.</li>
			<li>Number translation does not yet cover every format in <code>numbers.c</code>.</li>
			<li>Prefix stripping is not implemented (rare in English).</li>
			<li>Mid-word language switching (<code>phonSWITCH</code>) is not handled.</li>
		</ul>
		<p>
			<a href="{repoUrl}/blob/main/GAPS.md">GAPS.md</a> tracks the remaining differences from the C
			engine.
		</p>
	</article>
</div>

<style>
	.layout {
		display: grid;
		grid-template-columns: 190px minmax(0, 1fr);
		gap: 2.5rem;
		padding-top: 2rem;
	}
	aside nav {
		position: sticky;
		top: 1rem;
		display: grid;
		gap: 0.3rem;
		font-size: 0.9rem;
	}
	aside a {
		color: var(--muted);
		text-decoration: none;
	}
	aside a:hover {
		color: var(--accent);
	}
	hr {
		border: none;
		border-top: 1px solid var(--line);
		width: 100%;
		margin: 0.5rem 0;
	}
	h2 {
		margin-top: 2.5rem;
		scroll-margin-top: 1rem;
	}
	table {
		width: 100%;
		border-collapse: collapse;
		font-size: 0.92rem;
		margin: 1rem 0;
	}
	th {
		text-align: left;
		color: var(--muted);
		font-weight: 600;
	}
	th,
	td {
		padding: 0.4rem 0.6rem;
		border-bottom: 1px solid var(--line);
		vertical-align: top;
		overflow-wrap: anywhere;
	}
	li {
		margin: 0.25rem 0;
	}
	@media (max-width: 760px) {
		.layout {
			grid-template-columns: minmax(0, 1fr);
			padding-top: 1rem;
		}
		/* The contents become a row of chips that stays in view. */
		aside {
			position: sticky;
			top: 0;
			z-index: 1;
			background: var(--bg);
			margin: 0 -1.25rem;
			padding: 0.5rem 1.25rem;
			border-bottom: 1px solid var(--line);
		}
		aside nav {
			position: static;
			display: flex;
			gap: 0.4rem;
			overflow-x: auto;
			scrollbar-width: none;
			white-space: nowrap;
		}
		aside a {
			border: 1px solid var(--line);
			border-radius: 999px;
			padding: 0.15rem 0.7rem;
			font-size: 0.82rem;
			background: var(--card);
		}
		aside hr,
		aside .external {
			display: none;
		}
		h2 {
			scroll-margin-top: 3.5rem;
		}
	}
</style>
