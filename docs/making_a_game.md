# Making a game

A new KAGRA game is a **kit** (one Rust file implementing `KitHost`)
plus **JSON** (its world and its manifest). The browser page is shared
by every game — you never add a per-game branch to it. This page walks
through the whole flow: generate a kit, change the marked parts, check
it the way CI will.

## 1. Generate the kit (one command)

```bash
python scripts/new_kit.py lantern_run "Lantern Run"
cargo fmt -p kagra-shared   # once: a longer slug can push a renamed line past the width
cargo test -p kagra-shared --lib lantern_run::
```

You now have a playable game — the Starter template: move with the
stick, collect stars, dodge the bouncing hazards, survive 60 seconds.
The command writes:

| File | Role |
|---|---|
| `kagra-shared/src/lantern_run.rs` | The kit (a renamed copy of `starter.rs`). This is the file you change |
| `kagra-shared/src/lib.rs` | One line: `pub mod lantern_run;` |
| `kagra-shared/src/kit_host.rs` | One line in the `KITS` registry (detect + load), above the `new_kit.py adds kits above this line` marker |
| `kagra-shared/tests/fixtures/lantern_run_world.json` | The world the page loads — the spec's defaults, baked |
| `games/lantern_run_minimal.json` | The manifest (title, bundled assets, page features) |
| `examples/lantern_run_minimal.py` | A `--check` stub (world + asset files exist) |

The game appears in the preview (`play.html?game=lantern_run`) and in
CI's browser smoke with no other edit.

## 2. Change the parts marked `GAME:`

The kit file marks everything a new game is expected to change:

- **The spec** — the kit's tuning values as a typed struct with
  defaults. Every number a designer would argue about lives here, and
  the same values are what the world JSON carries.
- **`step_sim`** — the rules: what happens each fixed step.
- **`build_doc`** — the look: the `WorldDoc` the kit hands the
  renderer (props, walkers, cameras, lights).
- **The HUD** — what the page draws over the world, built from the
  shared HUD parts.

Whenever the spec's defaults change, re-bake the world fixture:

```bash
KAGRA_BAKE=1 cargo test -p kagra-shared --lib lantern_run::
```

## 3. The manifest

`games/<slug>_minimal.json` — the page and the packager read only this:

```json
{
  "title": "Starter",
  "icon": "assets/icons/game_placeholder.png",
  "version": "0.1.0",
  "entry": "examples/starter_minimal.py",
  "world": "kagra-shared/tests/fixtures/starter_world.json",
  "bundle_assets": ["assets/models/kenney/mini-characters/character-female-a.glb"],
  "page": {"best": true, "audio": true, "lang": true, "pause": true,
           "fixed_step": true, "blurb": "blurb.stick"}
}
```

- `bundle_assets`: every file the game needs at run time. If it is not
  listed, it is not in the preview.
- `page`: the page features this game declares (best score, audio,
  language, pause, fixed 60 Hz step, …). The schema is
  `kagra/page_spec.py`; the page reads the declaration, never the
  genre. `tests/test_page_spec.py` keeps per-game branches out of
  `play.html`.
- Optional blocks: `platform` (portal/ads switches) and `meta`
  (currency + unlock catalog — see `game_core::meta`).

## 4. Reuse the shared parts first

Before writing a system, check [docs/PARTS.md](PARTS.md) — the parts
catalog re-derived from `kagra-shared/src/game_core/`. Sticks, cameras,
enemies, missions, dialogue, items, particles and more already exist as
parts a kit composes by naming them. If your game grows a part another
game could use, move it into `game_core` in the same PR series.

Two engine rules shape every kit:

- **Declare every model up front.** Anything that can appear mid-run
  (a boss, a summon, a pickup model) is named in the kit's first
  document via `game_core::declare_models` / `declare_walkers`. The
  GPU mesh set is then constant from frame 1; a model that first
  appears mid-run forces a full re-upload and a multi-second hitch on
  a phone.
- **Controls are the cross-title standard.** Stick bases, sizes and
  the action slots are fixed for every game — see
  [docs/CONTROLS.md](CONTROLS.md). Games differ in what the buttons
  do, never in where they are.

## 5. Assets

CC0 or original only, and every asset is recorded in
`assets/LEDGER.json`:

```bash
python3 tools/asset_ledger.py credits --write
python3 tools/asset_ledger.py check   # must say 0 errors
```

No Quaternius assets. Ask the owner before anything paid. The
collection workflow is [docs/assets.md](assets.md). New Japanese text
needs the font subset refreshed (`python tools/subset_fonts.py`) — a
character outside the subset does not render, and a Rust test names
any missing glyph.

## 6. Ship checklist

Close the loop before calling it done:

```bash
cargo fmt -p kagra-shared -- --check
cargo clippy -p kagra-shared --all-targets --locked -- -D warnings
cargo clippy -p kagra-shared --all-targets --features render --locked -- -D warnings
cargo test -p kagra-shared --locked
pytest tests -m "not golden"
bash scripts/build_wasm.sh
python scripts/build_browser_preview.py --out dist/preview --require-pkg
node scripts/browser_smoke.mjs dist/preview <slug>
```

Look at a screenshot of anything visual. A headless pass is not a
phone pass: every PR gets a phone preview link
(`https://emma019.github.io/KAGRA/pr/<n>/play.html?game=<slug>`), and
the owner plays it on a real phone before it ships.

## The census, and parked manifests

The staged preview site must stay under **500 files / 160 MB**
(`tests/test_browser_preview.py`). Kits whose assets would break the
census keep their manifests **parked outside `games/`** and ship as a
single asset pack instead (`scripts/make_asset_pack.py`,
`scripts/package_portal.py`; see [docs/publishing/](publishing/)). A
parked kit does not appear in the staged catalog until it is
productized.
