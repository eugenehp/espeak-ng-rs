<script lang="ts">
	import { resolve } from '$app/paths';
	import Seo from '#lib/Seo.svelte';
	import { repoUrl } from '#lib/site.ts';

	const tree = `${repoUrl}/tree/main/bindings`;

	const sections = [
		['overview', 'Overview'],
		['c', 'Replacing C eSpeak NG'],
		['python', 'Python'],
		['node', 'Node.js'],
		['browser', 'Browser (WebAssembly)'],
		['go', 'Go'],
		['csharp', 'C# / .NET'],
		['swift', 'Swift'],
		['java', 'Java'],
		['kotlin', 'Kotlin'],
		['ruby', 'Ruby'],
		['zig', 'Zig'],
		['data', 'Data and licensing']
	] as const;

	const bindings = [
		['c', 'C / C++ and the CLI', 'Rust: a drop-in libespeak-ng, and a C ABI of its own', 'libespeak-ng + eSpeak NG\'s headers, espeak-ng'],
		['python', 'Python', 'Rust: PyO3, abi3 (3.9+)', 'pip, built with maturin'],
		['node', 'Node.js', 'Rust: napi-rs', 'npm'],
		['browser', 'Browser', 'Rust: wasm-bindgen', 'npm, built with wasm-pack'],
		['go', 'Go', 'C ABI: cgo', 'Go module'],
		['csharp', 'C# / .NET', 'C ABI: LibraryImport', 'NuGet'],
		['swift', 'Swift', 'C ABI', 'Swift package'],
		['java', 'Java', 'C ABI: FFM API (Java 22+)', 'Maven'],
		['kotlin', 'Kotlin', 'the Java binding', 'Maven'],
		['ruby', 'Ruby', 'C ABI: Fiddle', 'gem'],
		['zig', 'Zig', 'C ABI', 'Zig package']
	] as const;
</script>

<Seo
	title="Language bindings"
	description="espeak-ng-rs from C, C++, Python, Node.js, the browser (WebAssembly), Go, C#, Swift, Java, Kotlin, Ruby and Zig: text to IPA, synthesis, streaming and word timings, with every language's data built in."
	path="/bindings"
/>

<div class="layout">
	<aside>
		<nav aria-label="On this page">
			{#each sections as [id, label] (id)}
				<a href="#{id}">{label}</a>
			{/each}
			<hr />
			<a class="external" href={tree}>Source on GitHub ↗</a>
		</nav>
	</aside>

	<article>
		<h1>Language bindings</h1>
		<p class="lead">
			The engine from other languages. Every binding has the same API — text to IPA, synthesis to
			16-bit mono PCM at 22 050 Hz, streaming chunk by chunk, per-word timings, the voice list, the
			speech parameters and the <a href="{resolve('/docs')}#presets">voice presets</a> — and all
			but the browser build carry the data for
			every language, so there is nothing else to install.
		</p>

		<h2 id="overview">Overview</h2>
		<table>
			<thead><tr><th>Language</th><th>Built on</th><th>Distributed as</th></tr></thead>
			<tbody>
				{#each bindings as [id, name, on, pkg] (id)}
					<tr><td><a href="#{id}">{name}</a></td><td>{on}</td><td>{pkg}</td></tr>
				{/each}
			</tbody>
		</table>
		<p>
			Python, Node.js and the browser build wrap the Rust API directly; the others load the C library,
			whose header is the contract they share. Each binding has its own test suite, run on macOS and
			Linux. Build and test commands for all of them are in
			<a href="{tree}/README.md"><code>bindings/README.md</code></a>.
		</p>
		<p>
			Word positions follow each language's own string indexing: characters in Python, UTF-16 code units
			in JavaScript, string indices in Kotlin. The C-based bindings report UTF-8 byte offsets and offer a
			helper that cuts the word out of the text.
		</p>

		<h2 id="c">Replacing C eSpeak NG</h2>
		<p>
			espeak-ng-rs gives the same output as the C engine, so it can stand in for it at three levels: the
			<code>espeak-ng</code> command, the <code>libespeak-ng</code> C library itself, and the Rust API
			that mirrors <code>speak_lib.h</code>.
		</p>

		<h3>The command</h3>
		<p>
			<code>cargo install espeak-ng</code> puts an <code>espeak-ng</code> executable on your
			<code>PATH</code> that takes the C tool's options, so scripts and tools that run
			<code>espeak-ng</code> keep working unchanged. Anything that calls it, such as phonemizers, TTS
			front ends or shell pipelines, now runs the Rust engine:
		</p>
		<pre data-lang="bash"><code>{`cargo install espeak-ng          # installs espeak-ng and espeak-ng-rs into ~/.cargo/bin
which espeak-ng                   # ~/.cargo/bin/espeak-ng, ahead of /usr/bin/espeak-ng

# the same invocations as before
espeak-ng -q --ipa -v en-us "When choices cease"      # IPA to stdout
espeak-ng -q -x --sep=_ -v de "Guten Tag"             # eSpeak mnemonics
espeak-ng -v fr -s 160 -p 60 -w out.wav "Bonjour"     # rate, pitch, WAV file
echo "Piped text." | espeak-ng --stdin --stdout | aplay
espeak-ng -m -v en '<speak>Hi <break time="300ms"/> there</speak>' -w ssml.wav

# keep the C tool first on PATH and call the port by its own name
cargo install espeak-ng --no-default-features         # only espeak-ng-rs
espeak-ng-rs -q --ipa "hello"`}</code></pre>
		<p>
			It doesn't play through the sound card: write a WAV with <code>-w</code> or <code>--stdout</code>
			and pipe it to a player.
		</p>

		<h3>The C library: a drop-in libespeak-ng</h3>
		<p>
			<a href="{tree}/compat"><code>bindings/compat</code></a> is <code>libespeak-ng</code> rebuilt on
			espeak-ng-rs: eSpeak NG's own C API — <code>speak_lib.h</code>, <code>espeak_ng.h</code> and
			<code>encoding.h</code>, every public function with the same types, struct layouts and calling
			conventions — with the data for every language built in. C and C++ programs written for eSpeak NG
			build against it without a single change, and programs already linked against the C library run on
			it with no rebuild:
		</p>
		<pre data-lang="bash"><code>{`cd bindings && compat/install.sh ~/.local     # libespeak-ng.so.1 / .1.dylib / .a, headers, espeak-ng.pc

# build existing code against it, unchanged
cc app.c $(PKG_CONFIG_PATH=~/.local/lib/pkgconfig pkg-config --cflags --libs espeak-ng)

# or run a program linked against the C library on it instead
LD_LIBRARY_PATH=~/.local/lib some-program       # Linux
DYLD_LIBRARY_PATH=~/.local/lib some-program     # macOS`}</code></pre>
		<p>The code stays what it was. A typical eSpeak NG client runs on it as is:</p>
		<pre data-lang="c"><code>{`#include <espeak-ng/speak_lib.h>

static int on_audio(short *wav, int n, espeak_EVENT *ev) {
    if (wav == NULL) return 0;                 /* end of the message */
    for (; ev->type != espeakEVENT_LIST_TERMINATED; ev++)
        if (ev->type == espeakEVENT_WORD)
            printf("word %d at %d ms\n", ev->id.number, ev->audio_position);
    fwrite(wav, sizeof(short), n, out);
    return 0;
}

int main(void) {
    espeak_Initialize(AUDIO_OUTPUT_SYNCHRONOUS, 0, NULL, 0);   /* NULL: the built-in data */
    espeak_SetVoiceByName("en-us");
    espeak_SetParameter(espeakRATE, 170, 0);
    espeak_SetSynthCallback(on_audio);
    espeak_Synth(text, 0, 0, POS_CHARACTER, 0, espeakCHARS_AUTO | espeakENDPAUSE, NULL, NULL);

    const void *p = text;                      /* phonemes, clause by clause */
    while (p) puts(espeak_TextToPhonemes(&p, espeakCHARS_AUTO, espeakPHONEMES_IPA));
    espeak_Terminate();
}`}</code></pre>
		<p>
			It was checked the hard way: a test that works through the API was compiled against eSpeak NG's own
			headers and run on the C library (1.52 on macOS, 1.51 on Ubuntu) and on this one. Phonemes in every
			mode, events with their positions, parameters, voices and status codes come out the same, with
			three documented exceptions; the same binary, unrebuilt, gives the same results with either library
			loaded. Synchronous and queued (<code>AUDIO_OUTPUT_RETRIEVAL</code>) synthesis work; there is no
			sound card output (<code>AUDIO_OUTPUT_PLAYBACK</code>), and each message is rendered whole before its
			first buffer arrives. The details are in
			<a href="{tree}/compat/README.md"><code>bindings/compat/README.md</code></a>.
		</p>
		<p>
			For new code there is also a smaller API of its own,
			<a href="{tree}/c/include/espeak_ng_rs.h"><code>espeak_ng_rs.h</code></a> in
			<a href="{tree}/c"><code>bindings/c</code></a>: engines instead of global state, so several run
			at once, audio returned instead of delivered to a callback, and <code>espeak_rs_</code> names that
			can sit next to <code>libespeak-ng</code>. It is what the Go, C#, Swift, Java, Kotlin, Ruby and Zig
			bindings are built on.
		</p>
		<pre data-lang="c"><code>{`#include "espeak_ng_rs.h"

EspeakRsEngine *tts = espeak_rs_engine_new("en", NULL);
int16_t *pcm; size_t len;
espeak_rs_synth(tts, "Hello world.", &pcm, &len, NULL);
espeak_rs_samples_free(pcm, len);
espeak_rs_engine_free(tts);`}</code></pre>

		<h3>The Rust API</h3>
		<p>
			In Rust, <code>EspeakNg</code> follows the same calls, as methods on an engine value instead of
			process-wide functions. The <a href={resolve('/docs')}>documentation</a> covers it in full.
		</p>
		<pre data-lang="rust"><code>{`use espeak_ng::{EspeakNg, Parameter};

let mut tts = EspeakNg::new("en")?;                  // espeak_Initialize + SetVoiceByName
tts.set_parameter(Parameter::Rate, 170);             // espeak_SetParameter(espeakRATE, 170)
let (pcm, rate) = tts.synth("Hello world.")?;        // espeak_Synth, collected
let ipa = tts.text_to_phonemes("Hello world.")?;     // espeak_TextToPhonemes(…, IPA)`}</code></pre>

		<h2 id="python">Python</h2>
		<pre data-lang="bash"><code>{`cd bindings/python && maturin develop --release   # or: maturin build --release`}</code></pre>
		<pre data-lang="python"><code>{`from espeak_ng import EspeakNg, list_voices

tts = EspeakNg("en", rate=170)                 # or EspeakNg("en", preset="natural")
tts.text_to_phonemes("hello world")            # 'həlˈəʊ wˈɜːld'
pcm = tts.synth("Hello world.")                # bytes: int16 LE at tts.sample_rate
open("hello.wav", "wb").write(tts.synth_wav("Hello world."))

for chunk in tts.stream(long_text):            # the first chunk after the first sentence
    player.write(chunk)

pcm, words = tts.synth_with_word_events("The quick brown fox.")
for w in words:
    print(w.text, w.offset, w.start_ms, w.end_ms)`}</code></pre>
		<p>
			Synthesis releases the GIL, so engines on different threads run in parallel.
			<code>synth_numpy()</code> returns an <code>int16</code> array.
		</p>

		<h2 id="node">Node.js</h2>
		<pre data-lang="bash"><code>{`cd bindings/node && npm install && npm run build   # napi build --platform --release`}</code></pre>
		<pre data-lang="javascript"><code>{`const { EspeakNg, toWav } = require('espeak-ng');

const tts = new EspeakNg('en', { rate: 170 });
tts.textToPhonemes('hello world');             // 'həlˈəʊ wˈɜːld'
const pcm = await tts.synthAsync('Hello world.');   // Int16Array, on the libuv threadpool
fs.writeFileSync('hello.wav', toWav(pcm, tts.sampleRate));

tts.synthStreaming(longText, (chunk, isFinal) => { speaker.write(chunk); });
const { words } = await tts.synthWithWordEventsAsync('The quick brown fox.');`}</code></pre>

		<h2 id="browser">Browser (WebAssembly)</h2>
		<p>
			<a href="{tree}/wasm"><code>bindings/wasm</code></a> is a wasm-bindgen module of about 0.8 MB.
			There is no filesystem in a page, so the data files a voice needs are handed over in memory first;
			build with <code>--features bundled-data</code> to embed all of them instead (about 30 MB).
		</p>
		<pre data-lang="bash"><code>{`cd bindings/wasm && wasm-pack build --release --target web`}</code></pre>
		<pre data-lang="javascript"><code>{`import init, { EspeakNg, addDataFile, sharedDataFiles } from './pkg/espeak_ng_wasm.js';

await init();
const base = 'https://example.com/espeak-ng-data/';
const files = [...sharedDataFiles(), 'en_dict', 'lang/gmw/en', 'lang/gmw/en-US'];
await Promise.all(files.map(async (f) => {
  const bytes = new Uint8Array(await (await fetch(base + f)).arrayBuffer());
  addDataFile('/espeak-ng-data/' + f, bytes);
}));

const tts = new EspeakNg('en-us');
const pcm = tts.synth('Hello from the browser.');   // Int16Array at tts.sampleRate`}</code></pre>
		<p>
			The <a href={resolve('/')}>demo on the home page</a> uses a separate WASI build of the engine;
			see <a href="{resolve('/docs')}#wasm">WebAssembly</a> in the docs.
		</p>

		<h2 id="go">Go</h2>
		<pre data-lang="go"><code>{`import espeakng "github.com/eugenehp/espeak-ng-rs/bindings/go"

tts, err := espeakng.New("en", "")   // "": the bundled data
defer tts.Close()
ipa, _ := tts.TextToPhonemes("hello world")
pcm, rate, _ := tts.Synth("Hello world.")
err = tts.SynthStreaming(longText, func(chunk []int16, final bool) bool {
	return false // true stops
})`}</code></pre>
		<p>
			cgo links <code>libespeak_ng_rs</code> from <code>bindings/target/release</code>; point
			<code>CGO_LDFLAGS</code> at an installed copy instead. An engine is safe for concurrent use.
		</p>

		<h2 id="csharp">C# / .NET</h2>
		<pre data-lang="csharp"><code>{`using EspeakNg;

using var tts = new Engine("en") { Rate = 170 };
string ipa = tts.TextToPhonemes("hello world");
short[] pcm = tts.Synth("Hello world.");
var (samples, words) = tts.SynthWithWordEvents("The quick brown fox.");
tts.SynthStreaming(longText, (chunk, isFinal) => false);`}</code></pre>
		<p>
			Source-generated P/Invoke and a <code>SafeHandle</code>; targets .NET 8. The package carries the
			native library under <code>runtimes/&lt;rid&gt;/native/</code>.
		</p>

		<h2 id="swift">Swift</h2>
		<pre data-lang="swift"><code>{`import EspeakNg

let tts = try EspeakNg(voice: "en")
tts.rate = 170
let ipa = try tts.textToPhonemes("hello world")
let pcm = try tts.synth("Hello world.")      // [Int16]
try tts.synthStreaming(longText) { chunk, isFinal in false }`}</code></pre>

		<h2 id="java">Java</h2>
		<pre data-lang="java"><code>{`import io.github.eugenehp.espeakng.EspeakNg;

try (var tts = new EspeakNg("en")) {
    tts.setParameter(EspeakNg.Parameter.RATE, 170);
    String ipa = tts.textToPhonemes("hello world");
    short[] pcm = tts.synth("Hello world.");
    tts.synthStreaming(longText, (chunk, isFinal) -> false);
}`}</code></pre>
		<p>
			Built on the Foreign Function &amp; Memory API, so there is no JNI code to compile. Run with
			<code>--enable-native-access=ALL-UNNAMED</code>; the library is found through the
			<code>espeakng.library</code> system property or <code>java.library.path</code>.
		</p>

		<h2 id="kotlin">Kotlin</h2>
		<pre data-lang="kotlin"><code>{`import io.github.eugenehp.espeakng.*

EspeakNg("en") { rate = 170 }.use { tts ->
    println(tts.textToPhonemes("hello world"))
    tts.stream(longText).collect { chunk -> player.write(chunk) }   // a Flow<ShortArray>
    val (pcm, words) = tts.synthWords("The quick brown fox.")       // words by string index
}`}</code></pre>

		<h2 id="ruby">Ruby</h2>
		<pre data-lang="ruby"><code>{`require "espeak_ng"

tts = EspeakNg::Engine.new("en", rate: 170)
tts.text_to_phonemes("hello world")           # => "həlˈəʊ wˈɜːld"
pcm = tts.synth("Hello world.")                # Array of Integer samples
tts.synth_streaming(long_text) { |chunk, final| player << chunk; false }`}</code></pre>
		<p>Uses Fiddle from the standard library, so installing the gem compiles nothing.</p>

		<h2 id="zig">Zig</h2>
		<pre data-lang="zig"><code>{`const espeak_ng = @import("espeak_ng");

var tts = try espeak_ng.Engine.init("en", null);
defer tts.deinit();
const ipa = try tts.textToPhonemes(allocator, "hello world");
defer allocator.free(ipa);
const pcm = try tts.synth(allocator, "Hello world.");   // []i16
defer allocator.free(pcm);`}</code></pre>

		<h2 id="data">Data and licensing</h2>
		<p>
			The bindings serve the bundled data from memory through the library's <code>vfs</code> module,
			without writing it to disk. To use another copy, pass a data directory when creating an engine.
		</p>
		<p>
			The bindings are MIT OR Apache-2.0, like the library. The eSpeak NG data they embed is
			GPL-3.0-or-later, so a package or application that ships it is subject to the GPL. Build without
			the <code>bundled-data</code> feature and supply a data directory to keep it separate.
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
	h3 {
		margin-top: 1.8rem;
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
	}
	@media (max-width: 760px) {
		.layout {
			grid-template-columns: minmax(0, 1fr);
			padding-top: 1rem;
		}
		aside {
			display: none;
		}
	}
</style>
