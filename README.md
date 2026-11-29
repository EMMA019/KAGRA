# KAGRA

KAGRA is a game engine under active development: one person's attempt at
**an engine humans don't need to touch**. A game is not written by
editing engine code. It is assembled from shared parts (`game_core`) and
declared in **JSON** — a game is a **kit** (one Rust file implementing
the `KitHost` trait) plus a manifest and a world file that name the parts
it composes and how they are tuned. When a game needs a part that does
not exist yet, the part is built once, and later games pick it up by
naming it.

The engine is Rust — one runtime (`kagra-shared`, wgpu) that outputs to
the browser, Android and native from the same definition. The technology
followed from the goal: the final goal is a 3D game like *Senran
Kagura*, so the destination was always 3D and speed. (There was an early
Python prototype era, archived under `old/`; nothing new is built on it.)

So far exactly one game has been released — Moonlit Swarm, below.
Everything else here is a work in progress.

[日本語 README](README.ja.md) · [Getting started](docs/GETTING_STARTED.md) · [Making a game](docs/making_a_game.md) · [Parts catalog](docs/PARTS.md)

## Play

**Moonlit Swarm** — an arena survivor, and the only game released so
far. Play it in the browser:

https://emma019.github.io/KAGRA/moonlit/play.html?game=survivor_arena

## In development

**city_action**, a top-down action game, running on the same engine — a
night street lit by an image-based environment, with soft shadows,
screen-space ambient occlusion and temporal anti-aliasing, all switched
on by the kit's data alone:

[Watch: city_action gameplay clip (16 s, MP4)](https://github.com/user-attachments/assets/127a66d9-2804-4f0a-a153-caaf88c60126)

Other titles in development: **Diamond Days** (high-school baseball
manager), **HOP-BEAT** (one-button rhythm hopper), **Neon Cat** (lane
runner), **Lantern Watch** (tap defense), **Crate Tower** (one-button
stacker) and **Station Escape** (side-on platformer). None of these are
released; they live in this repository as kits and data, and they run
locally in the browser (see the quickstart).

## Quickstart — run every game locally in the browser

You need a Rust toolchain (stable, MSRV 1.88), Python 3.10+, and the
`wasm-bindgen` CLI. Full prerequisites and troubleshooting:
[docs/GETTING_STARTED.md](docs/GETTING_STARTED.md).

```bash
git clone https://github.com/EMMA019/KAGRA.git
cd KAGRA

bash scripts/build_wasm.sh                                   # Rust core -> kagra-shared/www/pkg
python scripts/build_browser_preview.py --out dist/preview --require-pkg
python -m http.server -d dist/preview 8000
# -> http://localhost:8000/play.html?game=starter
#    http://localhost:8000/           (the whole catalog)
```

One page (`play.html`) serves every game. What the page does — pads, audio,
saves, language, pause — is declared by each game's manifest, never by
per-game branches in the page.

## Make a game

```bash
python scripts/new_kit.py lantern_run "Lantern Run"   # a playable game, from the template
cargo fmt -p kagra-shared                             # once, after generating
cargo test -p kagra-shared --lib lantern_run::
```

`new_kit.py` copies the Starter kit, registers it, and writes the world
fixture, the manifest and a `--check` example. You then change only the
places marked `GAME:` — the spec (tuning values), `step_sim` (the rules),
`build_doc` (the 3D look) and the HUD. The full walkthrough is
[docs/making_a_game.md](docs/making_a_game.md); the parts you can compose
instead of writing are catalogued in [docs/PARTS.md](docs/PARTS.md).

## The shared-parts idea

The engine's core bet: **gameplay pieces belong in `game_core`, declared in
JSON, and get reused by every later game.** A floating thumb stick, a
platformer body with coyote time, a swarm spawner with a seeded budget,
JSON-defined enemies, dialogue with drawn faces, items and shops, a raising
sim's whole calendar, named bosses with weakness meters — each was built
for one game and is now a part the next game picks up by naming it. When a
game grows a part another game could use, the part moves into `game_core`.
Not every part on the shelf is in use: the companion part, built for
city_action, is intact and tested but currently has no consumer —
city_action's companions were removed from its mainline in November 2026.
It stays on the shelf deliberately.

Assets follow a ledger rule: everything committed to this repository is
CC0 or original and recorded in `assets/LEDGER.json` (check with
`python3 tools/asset_ledger.py check`). The exceptions are the fonts
(SIL OFL 1.1, licence text alongside each) and one OpenStreetMap-derived
data set (ODbL 1.0). Some game builds additionally use commercially
licensed packs (Synty, Adobe Mixamo) that are **not** in this repository
and may not be redistributed — they live outside the tree and ship only
inside integrated asset packs.

## Repository layout

| Path | What |
|---|---|
| `kagra-shared/` | The Rust runtime: renderer (wgpu, WebGPU/WebGL2/native), the session, every kit, `game_core` |
| `kagra-shared/src/game_core/` | The shared parts (see [docs/PARTS.md](docs/PARTS.md)) |
| `kagra-shared/src/kit_host.rs` | The `KitHost` trait and the `KITS` registry — a kit is one entry |
| `games/` | One manifest JSON per game (`page`, `platform`, `meta`, `bundle_assets`) |
| `kagra-shared/tests/fixtures/` | Each game's world JSON (the spec defaults a kit loads) |
| `scripts/` | Build / preview / packaging tools (`build_wasm.sh`, `build_browser_preview.py`, `new_kit.py`, …) |
| `scripts/preview_site/` | The shared browser page (`play.html`, portal SDK host, quality tiers) |
| `examples/` | One `--check` stub per kit game |
| `assets/` | Game assets committed under the ledger (CC0 / original; fonts OFL) + `LEDGER.json` |
| `tests/` | Python test suite (manifest specs, preview census, page rules) |
| `docs/` | Guides: [getting started](docs/GETTING_STARTED.md), [making a game](docs/making_a_game.md), [parts](docs/PARTS.md), [publishing](docs/PUBLISHING.md) |

## Build & test

```bash
cargo fmt -p kagra-shared -- --check
cargo clippy -p kagra-shared --all-targets --locked -- -D warnings
cargo clippy -p kagra-shared --all-targets --features render --locked -- -D warnings
cargo test -p kagra-shared --locked
pip install "pytest>=7" "hypothesis==6.168.5"
pytest tests -m "not golden"
node scripts/browser_smoke.mjs dist/preview starter   # a staged game starts in Chromium (needs playwright)
```

CI runs the same gates on pull requests to `main`/`master`; a separate
Preview workflow additionally browser-smokes every staged game.

## Working with an AI agent

KAGRA is developed with AI coding agents in the loop, and the repo is set up
for them: [AGENTS.md](AGENTS.md) holds the house rules (start from the
template, reuse parts before writing new ones, the page reads the manifest,
close the loop with tests and a screenshot), and
[docs/API_INDEX.md](docs/API_INDEX.md) indexes the Python API so an agent
searches instead of guessing signatures. A human owner's role in this
workflow is playing the phone preview and saying what feels wrong.

## 日本語

KAGRA は、共有部品を組み合わせて小さな 3D ブラウザゲームを作るための、
開発中のゲームエンジンです。ゲームは「キット」（`KitHost` を実装した Rust 1 ファイル）
＋ JSON（ワールドとマニフェスト）でできていて、部品は
`game_core` に宣言的に用意されています。詳しくは
[日本語 README](README.ja.md) と [ゲームの作り方](docs/making_a_game.md) を
見てください。公開しているゲームは Moonlit Swarm の 1 本だけで、
上の Play のリンクから遊べます。

## License

Code: MIT — [LICENSE](LICENSE).

Assets committed to this repository are CC0 or original, except the
fonts (SIL OFL 1.1) and the OpenStreetMap-derived map data (ODbL 1.0);
third-party credits live in [CREDITS.md](CREDITS.md) and
`assets/LEDGER.json`. Some builds use additional commercially licensed
packs (Synty, Adobe Mixamo) that are not part of this repository and are
not redistributable. The sample VRM downloaded
by the old pip demo is Alicia Solid (ニコニ立体ちゃん) © Dwango, used under
[their terms](https://3d.nicovideo.jp/alicia/rule.html).
