# Getting started

From a clone to every game running in your browser, and the test suites
green. KAGRA is a work in progress: one shared Rust runtime
(`kagra-shared`) runs every game, in the browser (wasm), on Android and
on Windows. A game is a **kit** — one Rust file implementing `KitHost` —
plus **JSON**: its world and its manifest.

## Prerequisites

| Tool | Version | Why |
|---|---|---|
| Git | any recent | clone |
| Rust | stable, MSRV **1.88** (`rust-toolchain.toml` selects stable + rustfmt + clippy) | the engine core (`kagra-shared`) |
| `wasm32-unknown-unknown` target | — | the browser build; `scripts/build_wasm.sh` adds it via rustup for you |
| `wasm-bindgen` CLI | matching the `wasm-bindgen` crate in `Cargo.lock` | generates the JS glue for the wasm build |
| Python | 3.10+ | build/preview/packaging scripts and the Python test suite |
| pytest + hypothesis | `pytest>=7`, `hypothesis==6.168.5` | the Python test suite only |
| Node | 18+ | only for the optional browser smoke test |
| playwright + Chromium | any recent | only for the optional browser smoke test |

Install the Python test deps without building anything:

```bash
pip install "pytest>=7" "hypothesis==6.168.5"
```

Install the wasm-bindgen CLI at the version the lockfile pins:

```bash
cargo install wasm-bindgen-cli --version "$(cargo pkgid wasm-bindgen | sed 's/.*[@#]//')"
```

(Run that inside the repo, after the first `cargo` command below has
fetched the lockfile's crates.)

## 1. Clone and run the Rust tests

```bash
git clone https://github.com/EMMA019/KAGRA.git
cd KAGRA
cargo test -p kagra-shared --locked
```

This is the engine's main gate: every kit and shared part carries unit
tests next to its code. A green run ends with `test result: ok` for each
target. (Two failures are known and pre-existing on a clean clone: a
font-subset test naming the glyphs 土・楽・邪， and a forest_obby roster
test that needs local asset files a public clone does not carry.)

## 2. Run the Python tests

```bash
pytest tests -m "not golden"
```

These cover the manifest specs (`page`, `platform`, `meta`), the preview
site census (the staged site must stay under **500 files / 160 MB**),
the asset ledger, and the rule that `play.html` contains no per-game
branches. The `golden` marker (excluded above) is screenshot comparisons
that need the compiled Python extension; the kit line does not.

## 3. Build the browser build

```bash
bash scripts/build_wasm.sh
```

This compiles `kagra-shared` for `wasm32-unknown-unknown` (features
`wasm,render`) and writes the bindings to `kagra-shared/www/pkg/`. The
preview script below only *copies* this package — it does not build it —
so this step is never optional. It is a release build; the first run
takes a few minutes.

## 4. Stage and serve the preview site

```bash
python scripts/build_browser_preview.py --out dist/preview --require-pkg
python -m http.server -d dist/preview 8000
```

Open:

- **http://localhost:8000/** — the catalog of every game in `games/`
- **http://localhost:8000/play.html?game=starter** — one game directly
  (replace `starter` with any manifest slug: `survivor_arena` is
  Moonlit Swarm, `diamond_days`, `hop_beat`, `neon_cat`, …)

The page is shared by all games; each game's manifest declares what the
page must do for it (audio, save, language, pause, fixed step — see
`kagra/page_spec.py`). Some kits keep their manifests parked outside
`games/` to stay under the census above; those ship through the pack
route instead (see [docs/PARTS.md](PARTS.md)).

## 5. (Optional) Browser smoke test

CI opens every staged game in headless Chromium and fails if one does
not start. Locally:

```bash
node scripts/browser_smoke.mjs dist/preview starter
```

(needs `playwright` with its Chromium installed; drop the slug to smoke
every game — that takes a while.)

## 6. (Optional) Check the code style gates

```bash
cargo fmt -p kagra-shared -- --check
cargo clippy -p kagra-shared --all-targets --locked -- -D warnings
cargo clippy -p kagra-shared --all-targets --features render --locked -- -D warnings
python3 tools/asset_ledger.py check
```

## Next steps

- **Make a game:** [docs/making_a_game.md](making_a_game.md) — one
  command (`python scripts/new_kit.py <slug> "<Title>"`) to a playable
  kit, then the parts to compose.
- **Browse the shared parts:** [docs/PARTS.md](PARTS.md).
- **Controls standard:** [docs/CONTROLS.md](CONTROLS.md) — the stick
  and button layout every title shares.
- **Ship a game:** [docs/publishing/](publishing/) — portal packages
  and the pack route.
- **Work with an AI agent on this repo:** [AGENTS.md](../AGENTS.md) is
  the rulebook the agents follow.

## Troubleshooting

- **`build_wasm.sh` says `python: command not found`** — the script
  calls `python` (for a cargo-metadata probe). If your system only has
  `python3`, put a `python` shim on your `PATH` (a symlink or your
  distro's `python-is-python3` package).
- **`wasm-bindgen` version mismatch** — the CLI must match the crate in
  `Cargo.lock`; reinstall with the `cargo install` line above.
- **A Rust font test names a missing character** — the wasm build embeds
  subset fonts; new Japanese text needs `python tools/subset_fonts.py`
  once, then re-run the tests.
- **`build_browser_preview.py` refuses (`--require-pkg`)** — the wasm
  pkg is missing or stale; re-run step 3.
- **Preview census failure in pytest** — the staged site went over
  500 files / 160 MB; a game's `bundle_assets` grew. Productized games
  ship as one asset pack instead (`scripts/make_asset_pack.py`).

## The legacy Python line

The desktop Python engine (VRM avatars, RendererV2, the `WorldPlay`
genre sessions) still lives under `old/` and its tests still run, but
no new game is built on it. Everything above is the current line;
[docs/AGENT.md](AGENT.md) maps the legacy side.
