# Project site

The GitHub Pages site for espeak-ng-rs: a SvelteKit app, prerendered with
`adapter-static`, with an in-browser demo of the engine.

```bash
cd site
npm ci
npm run dev      # builds the engine and data, then serves on localhost
npm run build    # static site in build/ (set BASE_PATH=/espeak-ng-rs for Pages)
npm run check    # type-check
```

Needs Node 22+, and Rust with the `wasm32-wasip1` target
(`rustup target add wasm32-wasip1`).

| Path | What it is |
|------|------------|
| `wasm/` | The engine as a WASI command (`ipa`/`wav`, text on stdin). Excluded from the repository's workspace. |
| `src/lib/engine.worker.ts` | Runs the command in a Web Worker against an in-memory `/data` directory ([browser_wasi_shim](https://github.com/bjorn3/browser_wasi_shim)). |
| `scripts/assets.mjs` | Builds the wasm and copies the data into `static/`, and writes the voice list and contributors to `src/lib/generated/`. Runs before `dev` and `build`. |
| `examples/` | The Examples page's programs, as a cargo package so CI compiles them. |
| `brand/` | SVG sources of the icon and social card. The PNGs in `static/` are rendered from them at 1200×630 (card) and 32, 180, 192, 512 px (icons). |

The `Pages` workflow builds and deploys on every push to `main`. In the
repository's settings, **Pages → Source** must be **GitHub Actions**.
