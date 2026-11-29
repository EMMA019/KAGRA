# KAGRA

**A game engine for mass-producing small, polished 3D browser games — built
around shared parts.** One Rust runtime (`kagra-shared`, wgpu) runs every
game in the browser, on Android and natively. A game is not a fork of the
engine: it is a **kit** — one Rust file implementing the `KitHost` trait —
plus **JSON** that declares its world, its manifest, and which shared parts
(`game_core`) it composes. New games are assembled from parts that earlier
games already proved, so the second game in a genre is mostly data.

[日本語 README](README.ja.md) · [Play the games](https://emma019.github.io/KAGRA/latest/) · [Getting started](docs/GETTING_STARTED.md) · [Making a game](docs/making_a_game.md) · [Parts catalog](docs/PARTS.md)

https://github.com/user-attachments/assets/1a1af44d-d6cc-4ea4-a05d-6f8ad6c193c2

**city_action, running on the same engine at its highest quality tier** —
a night street lit by an image-based environment, with soft shadows,
screen-space ambient occlusion and temporal anti-aliasing, all switched on
by the kit's data alone:

[Watch: city_action gameplay clip (16 s, MP4)](docs/media/city_gameplay_readme.mp4)

## Play

Every game runs in the browser — no install:

**https://emma019.github.io/KAGRA/latest/**

**Moonlit Swarm — playable demo:**
https://emma019.github.io/KAGRA/pr/000/play.html?game=survivor_arena
(the first title built on this engine, playable start to finish in your
browser; also live on CrazyGames)

Shipped and in-progress titles include **Moonlit Swarm** (arena survivor,
live on CrazyGames), **Diamond Days** (high-school baseball manager),
**HOP-BEAT** (one-button rhythm hopper), **Neon Cat** (lane runner),
**Lantern Watch** (tap defense), **Crate Tower** (one-button stacker) and
**Station Escape** (side-on platformer).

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
sim's whole calendar, named bosses with weakness meters, companions that
follow and cast — each was built for one game and is now a part the next
game picks up by naming it. When a game grows a part another game could
use, the part moves into `game_core`.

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
| `examples/` | One `--check` stub per kit game, plus the legacy Python-line demos |
| `kagra/` | The Python shell: packaging (`distribute.py`, manifest specs), the asset tools, the legacy desktop line |
| `assets/` | Game assets committed under the ledger (CC0 / original; fonts OFL) + `LEDGER.json` |
| `tests/` | Python test suite (manifest specs, preview census, page rules) |
| `docs/` | Guides: [getting started](docs/GETTING_STARTED.md), [making a game](docs/making_a_game.md), [parts](docs/PARTS.md), [publishing](docs/PUBLISHING.md) |
| `old/` | The archived first engine (the `pip install kagra` VRM demo's renderer) |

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

KAGRA は、共有部品を組み合わせて小さな 3D ブラウザゲームを量産するための
ゲームエンジンです。ゲームは「キット」（`KitHost` を実装した Rust 1 ファイル）
＋ JSON（ワールドとマニフェスト）でできていて、部品は
`game_core` に宣言的に用意されています。詳しくは
[日本語 README](README.ja.md) と [ゲームの作り方](docs/making_a_game.md) を
見てください。遊ぶだけなら https://emma019.github.io/KAGRA/latest/ から。

## Legacy lines

Two older lines still build and their tests still run, but new games do not
start there:

- **The Python / WorldPlay line** — genre sessions with the world as data
  (`python -m kagra.play_world`, `examples/*_minimal.py`). Mapped in
  [docs/AGENT.md](docs/AGENT.md).
- **The pip demo** — the original "a few lines of Python and a VRM sings
  and dances" demo (0.1.4, PyPI) on the first renderer, archived under
  [`old/`](old/README.md).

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

KAGRA is named after the Kamioka Gravitational Wave Detector. Solid,
precise, and built for fun.
