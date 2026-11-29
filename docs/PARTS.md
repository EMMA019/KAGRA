# Parts catalog

KAGRA's core idea: **a game is assembled from shared parts, declared in
JSON.** This is the shelf. Before writing a system, check here (and in
`kagra-shared/src/game_core/mod.rs`, whose module doc comments are the
canonical one-liners) — if a part exists, compose it; if your game
grows a part another game could use, move it into `game_core`.

This catalog is re-derived from the code: every entry below is a module
that exists in `kagra-shared/src/game_core/` today (35 modules).

How a game is put together:

| Layer | Where | Notes |
|---|---|---|
| Manifest | `games/<slug>_minimal.json` | `title` / `icon` / `version` / `entry` / `world` required; optional `bundle_assets`, `page` (page features), `platform` (ads), `meta` (currency + unlock catalog) |
| World | `kagra-shared/tests/fixtures/<slug>_world.json` | A `WorldDoc`: scene, props, walkers, and the kit's spec section (all tuning values, with defaults; unknown keys are errors) |
| Logic | one Rust kit in `kagra-shared/src/` | Implements `KitHost`, registered with one line in `kit_host::KITS` (19 entries: 18 games + the Starter template) |
| Shell | `scripts/preview_site/play.html` + the wasm build | Reads only the manifest's declarations — never branches on a game |

## The frame every kit stands on

| Part | What it gives you |
|---|---|
| `kit_host::KitHost` | The session's contract with a kit: `document()` (the drawable world), `tick`, `hud`, `pointer` / `walk` / `buttons` / `touch`, `confirm`, `state_json` (the per-frame state the page reads), `save_json` (what persists on the device, with the manifest's `page.save`). Optional hooks have defaults: `buttons`, `touch`, `uses_swipe`, `set_lang`, `pause_run` / `resume_run`, and the quality hooks below |
| `game_core::Kit` + `tick_frame` | The fixed-step frame driver: a kit supplies one sim step; the core owns substepping, hitstop, title attract and juice decay in a fixed order, so runs replay exactly |
| `game_core::Core` | The bundle most kits hold: run stats (`run`), juice, lives, the mission tracker and the result state |
| `game_core::declare_models` / `declare_walkers` | Name every model (or skinned walker) a game may show **up front**. The GPU mesh set is then constant from frame 1 — a model that first appears mid-run forces a full re-upload and a multi-second hitch on a phone. Non-negotiable for anything that spawns later (bosses, summons, drops) |
| `WorldDoc` (`world_doc.rs`) | The world as data: props, walkers, cameras, timers, events. Schema: `docs/schemas/world.json` |
| `flow` (`flow.rs`) | Title → play → pause → result phase management, shared by kits and the page |
| `hud_kit` | Story/clear cards, list menus, gauges, pill buttons, button hit tests drawn from the same rectangles that are drawn |
| `hud_art` | Illustrated HUD on a phone-first design stage: glossy panels and buttons, ribbons, chips, speech bubbles, confetti, transitions, scrollable lists |
| `vector` / `image2d` / `raster2d` | CPU-tessellated vector drawing (fills, gradients, glows, clipping); baking a drawing once into a texture; rendering a `DrawList` to PNG with no GPU (reviews, CI) |
| Fonts (`font.rs`, `glyph_symbols.rs`) | Subset fonts embedded in the wasm build (Public Sans, Zen Maru Gothic, Cinzel; PixelMplus off-wasm). A character outside the subset **does not render** — new Japanese text needs `python tools/subset_fonts.py`, and a Rust test names any missing glyph |
| Quality tiers (`quality.rs` + `quality_tiers.json`) | Four tiers (`safe` / `mid` / `high` / `max`) as data: render scale, SSAO, TAA, shadow cascades, PCSS, bloom scale, atmosphere and particle shares. A game can override per tier in its world/manifest; the auto ladder probes and guards at run time. A kit opts in with `KitHost::supports_quality_tiers` |

## game_core — the parts shelf

All 35 modules in `kagra-shared/src/game_core/`. "First home" names the
kit a part was built for, where its module doc says so.

### Run structure

| Part | What it does | First home |
|---|---|---|
| `run` | Score, pickups, death reason, and the in-play score panel (part of `Core`) | every kit via `Core` |
| `lives` | How many hits a run survives, and the blink of protection after one (part of `Core`) | kits via `Core` |
| `missions` | Per-run goals (collect N, pass M, …) shown on the HUD and the result card (part of `Core`) | kits via `Core` |
| `mission_cycle` | Timed missions on a cycle: the run's recurring goal posts | city_action |
| `result` | The game-over cue that waits for the freeze to finish, the banner a finished goal shows, and the best score on the HUD (part of `Core`) | kits via `Core` |
| `progress` | What a staged game keeps between visits: stages unlocked and a record per stage, kept on the device | staged kits |
| `meta` | Retention rules: the coin formula, the daily seed and streak, and the JSON patch that unlocks, skins and run modifiers use. Kept in agreement across three implementations (this Rust part, `kagra/meta_spec.py`, `scripts/preview_site/meta.js`); the mirrors are what the fielded games currently run | HOP-BEAT, Moonlit Swarm (via the mirrors) |
| `upgrades` | Permanent upgrades: a data-driven table of base-stat levels declared in JSON; the level state lives in the kit's save | city_action |
| `raising` | The care-and-growth state machine for tamer kits: time moves only when the player acts — one action is one week, a raising period is 48 actions | Creature Tamer |

### Bodies and action

| Part | What it does | First home |
|---|---|---|
| `stick` | Thumb sticks: the analog push with a dead zone, and the pinned-base layout of the cross-title controls standard ([CONTROLS.md](CONTROLS.md)) | Moonlit Swarm |
| `motion` | Body motion for a crowd of static models — a bob, a squash on the beat, a sway, a lean, a flinch — each figure with its own phase, so a crowd never moves in lockstep. Picture only; a sim never reads it | Moonlit Swarm's foes |
| `anim` | Which clip plays now and how it blends: the kit states locomotion (speed, grounded, rising/falling) and one-shot acts ("attack", "hurt", "die", "cheer") | character kits |
| `platform` | A platformer body in the x-y plane: run, jump, dash against box solids, with coyote time, a jump buffer, a short hop on early release, one air dash, one-way platforms | side-on platformers |
| `platform3d` | A third-person platformer body for 3D kits: run/jump with the same feel set, AABB platform collision the part owns, one-way platforms | forest_obby |
| `physics2d` | Rigid bodies in a side view: boxes and balls that fall, roll, tip over, stack and topple | physics kits |
| `collide` | Entity hitboxes built from a spec row: mesh AABB × scale, floor-seated, centred on an anchor, inset so a graze survives | — |
| `combat` | Combat for top-down action kits: bodies, projectiles, and the split that matters — a body's **hurt volume** is separate from a weapon's **attack volume** | city_action |
| `enemies` | The genre-neutral half of enemies: JSON-defined creature types, how they move, when they unlock, how often they are picked, what touching one does, and fairness checks a kit can run on its own placements | HOP-BEAT |
| `swarm` | Arena swarm parts: a fixed pool of foes in structure-of-arrays form, a uniform grid that answers "who is near here", and the director's spawn budget | survivor arenas |
| `boss` | Boss presentation: the entrance beat and the named HP bar | city_action |
| `companion` | One ally who walks with the hero: where the companion stands, how fast she closes the gap, when a cast roots her feet. The part is intact; no kit currently fields a companion in its mainline | city_action (meta round) |
| `pickup` | Pickups lying in the world, collected by walking over them: placed fixtures and combat drops. The part owns the bookkeeping; kits own the kinds and effects | city_action |
| `camera_rig` | Shared camera rigs for 3D kits — the camera as a part, not a per-kit hand-roll, with invariant tests pinning that a rig never turns its own yaw | forest_obby |

### World and interaction

| Part | What it does | First home |
|---|---|---|
| `grid` | A square grid for tactics and puzzle games: where a unit can walk this turn, the path to a cell, which cells are in range | Moonlit Tactics |
| `dialogue` | Conversations: who says what, with a face, typed out; choices that branch and set flags; events the kit acts on. The script is JSON, next to the world | — |
| `items` | Things a player carries: item kinds (JSON), a bag of stacks, coins, equipment slots that add up to stats, and shops that buy and sell. Everything saves to JSON | — |
| `view` | Camera math for touch: fit a view to a phone in either orientation, put a world point on the canvas, find the ground under a finger | Moonlit Swarm |
| `tween` | Easing and timing: the usual curves by name in JSON, one value moving over a fixed time, timelines | HUD and kits |
| `feel` | Declarative feel presets: a game names whole experiences instead of tuning dozens of numbers | neon line |

### Presentation

| Part | What it does | First home |
|---|---|---|
| `floats` | Words and numbers that rise from a spot in the world and fade — damage, heals, "+100", "MISS" — projected through the camera so they stay over the thing on any screen | — |
| `juice` | Springs, shake, hitstop, sparks. Deterministic (seeded LCG), part of `Core` | every kit via `Core` |
| `fx` | Shared particle emitters: a declarative spec, a pooled simulation, rendered through textured point clouds | survivor_arena |
| `portrait` | Portraits drawn as line art with the vector renderer — faces for talk scenes, rosters and result cards, with no picture files | talk scenes |
| `chibi` | Chibi players drawn with vector shapes: a portrait head on a small body, with ball-game poses and team uniforms | Diamond Days |
| `chibi3d` | The chibi poses and uniforms in 3D, built from `toon` primitives (cel shading, dark outline) — no glTF, no textures, so a whole team costs a few props | Diamond Days |

## The census and parked manifests

The preview census (`tests/test_browser_preview.py`) caps the staged
site at **500 files / 160 MB**. Kits whose assets would break it
(Creature Tamer, both forest FPS kits, forest_obby, Synty Cast,
Garden Demo) keep their manifests **parked outside `games/`** and ship
through the pack route instead (`scripts/make_asset_pack.py`). A
parked kit does not appear in the staged catalog until it is
productized.
