# Parts catalog

KAGRA's core idea: **a game is assembled from shared parts, declared in
JSON.** This is the shelf. Before writing a system, check here (and in
`kagra-shared/src/game_core/mod.rs`, whose doc comments are the canonical
one-liners) — if a part exists, compose it; if your game grows a part
another game could use, move it into `game_core`.

How a game is put together:

| Layer | Where | Notes |
|---|---|---|
| Manifest | `games/<slug>_minimal.json` | `title` / `icon` / `version` / `entry` / `world` required; optional `bundle_assets`, `page` (page features), `platform` (ads), `meta` (currency + unlock catalog) |
| World | `kagra-shared/tests/fixtures/<slug>_world.json` | A `WorldDoc`: scene, props, walkers, and the kit's spec section (all tuning values, with defaults; unknown keys are errors) |
| Logic | one Rust kit in `kagra-shared/src/` | Implements `KitHost`, registered with one line in `kit_host::KITS` |
| Shell | `scripts/preview_site/play.html` + the wasm build | Reads only the manifest's declarations — never branches on a game |

## The frame every kit stands on

| Part | What it gives you |
|---|---|
| `kit_host::KitHost` | The session's contract with a kit: `document()` (the drawable world), `tick`, `hud`, `pointer` / `walk` / `buttons` / `touch`, `confirm`, `state_json` (the per-frame state the page reads), `save_json` (what persists on the device, with the manifest's `page.save`). The optional hooks have defaults and are easy to miss: `buttons` (second/third buttons), `touch` (every pointer event, for swipes), `uses_swipe`, `set_lang`, `pause_run` / `resume_run`, and the quality hooks below |
| `game_core::Kit` + `tick_frame` | The fixed-step frame driver: a kit supplies one sim step; the core owns substepping, hitstop, title attract and juice decay in a fixed order, so runs replay exactly |
| `game_core::Core` | The bundle most kits hold: run stats, juice, lives, mission tracker |
| `game_core::declare_models` / `declare_walkers` | Name every model (or skinned walker) a game may show **up front**. The GPU mesh set is then constant from frame 1 — a model that first appears mid-run forces a full re-upload and a multi-second hitch on a phone. Non-negotiable for anything that spawns later (bosses, companions, summons) |
| `WorldDoc` (`world_doc.rs`) | The world as data: props, walkers, cameras, timers, events. Schema: `docs/schemas/world.json` |
| `flow` (`flow.rs`) | Title → play → pause → result phase management, shared by kits and the page |
| `hud_kit` | Story/clear cards, list menus, gauges, pill buttons, button hit tests drawn from the same rectangles that are drawn |
| `hud_art` | Illustrated HUD on a phone-first design stage: glossy panels and buttons, ribbons, chips, speech bubbles, confetti, transitions, scrollable lists |
| `vector` / `image2d` / `raster2d` | CPU-tessellated vector drawing (fills, gradients, glows, clipping); baking a drawing once into a texture; rendering a `DrawList` to PNG with no GPU (reviews, CI) |
| Fonts (`font.rs`, `glyph_symbols.rs`) | Subset fonts embedded in the wasm build (Public Sans, Zen Maru Gothic, Cinzel, PixelMplus off-wasm). A character outside the subset **does not render** — new Japanese text needs `python tools/subset_fonts.py`, and a Rust test names any missing glyph |

## game_core — the parts shelf

All 35 modules in `kagra-shared/src/game_core/`. "Used by" names the kits
that prove the part today. Each part also carries an honest state, from
the 2026-11-26 engine audit (code- and grep-verified):

- **field-proven** (25) — a shipped or preview-running game exercises it.
- **built, unfielded** (7) — implemented (usually tested), but its only
  consumer is the Engine Lab, a single kit, or nothing yet:
  `collide`, `dialogue`, `floats`, `grid`, `items`, `physics2d`, `platform`.
- **partial** (3) — `companion` (intact, no consumer), `feel` (spec
  wiring only), `meta` (the Rust body has no Rust consumer; the Python/JS
  mirrors are the live implementations).

No part is fully dead. A part with one consumer is a dedicated line, not
a failure — the second consumer is what makes it a shared part.

### Run structure

| Part | What it does | Used by |
|---|---|---|
| `run` | Score, pickups, death reason; the HUD score panel and result hand-off | every kit (via `Core`) |
| `lives` | Lives and the invincibility blink after a hit, from the spec's `lives` section | kits via `Core` |
| `missions` | Per-run goals (collect N, reach, survive) from the spec's `missions` section | neon line, kits via `Core` |
| `result` | Game-over / clear banner state and best-score display | kits via `Core` |
| `progress` | Stages unlocked + a record per stage, kept on the device (`page.save`); the stage select on the first story card | Moonlit Tactics, Station Escape, city_action, Forest Obby |
| `meta` | Retention rules: the coin formula, daily seed and streak, JSON patches for unlocks and run modifiers. **Three implementations exist and are kept in agreement by shared test vectors: this Rust part, `kagra/meta_spec.py` and `scripts/preview_site/meta.js`. The Rust body currently has no Rust consumer — the Python/JS mirrors are what the fielded games run (partial)** | the mirrors serve HOP-BEAT, Moonlit Swarm |
| `upgrades` | Permanent base-stat levels as a data-driven table (per-level gain, cap, geometric price curve); the level state lives in the kit's save | city_action (CATALOG / UPGRADES) |
| `mission_cycle` | Timed missions: quota × time limit; the clock and the count both freeze while a boss is up; opening the reward card is the kit's job | Dusk Horde |

### Input & camera

| Part | What it does | Used by |
|---|---|---|
| `stick` | The floating thumb stick (ぷにコン): landing, follow, analog push, jelly look — plus `ActionButtons`, the buffered physical-button input (its buffer window is part of the spec). Its `layout` module holds the **cross-title control layout** (MOVE / CAMERA / ACTION / SUB-ACTION slots, fixed across all games by Saka's 2026-11-27 order): the standard is [`docs/CONTROLS.md`](CONTROLS.md), and kits read the slot constants from there | Moonlit Swarm, Dusk Horde, city_action, both forest FPS kits, Forest Obby, Station Escape, Engine Lab, Starter (9 kits — the widest reach) |
| `view` | Camera math for touch: fit either orientation, project, the ground under a finger, pick the thing a thumb meant | crate/lantern/tactics/station/survivor kits |
| `camera_rig` | The shared 3D camera rigs. `FollowRig`: the yaw is the player's (set at spawn, moved only by `orbit` — the player's drag), the focus is exponentially damped (horizontal and vertical rates separate, vertical softer), a fast fall pulls the view back, `snap_to` cuts on teleports. `OrbitRig`: a cinematic orbit (sweep + dolly-in + height bob, pure function of the clock; the garden's title shot is its parameter set, pinned by tests). **Start every 3D title from these rigs instead of hand-rolling a camera.** Invariants, pinned by tests named after them: (1) the yaw never turns without orbit input, whatever the body does; (2) a held stick direction runs straight (cross-track ≈ 0 over a long drive, the kit's camera-relative convention); (3) a jump's bob is damped, not transmitted to the eye (per-frame and at the peak). The invariants exist because the pre-rig follow camera trailed the velocity and made players sick on device (forest_obby slice 1.1) — a rig change must now break CI, not a playtest. The FPS kits' first-person camera is the documented next adopter (still per-kit today) | Forest Obby (via `platform3d`), Garden Demo's orbit path is pinned for adoption |
| `feel` | Declarative feel presets (movement, camera, feedback) chosen by name and validated against the spec. Named bundles exist (`snappy_runner`, `classic`, `arcade_punchy`, `chill`) — **partial: only the spec parsing is wired today; no fielded kit selects a bundle yet** | — |

### Bodies, enemies, combat

| Part | What it does | Used by |
|---|---|---|
| `platform` | A platformer body: run, jump, dash, coyote time, jump buffering, one-way and moving platforms. **Built, unfielded beyond its one kit** (the 3D sibling is `platform3d`) | Station Escape |
| `platform3d` | A third-person 3D platformer body: follow camera from `camera_rig` (player yaw, drag to orbit, damped focus — never auto-turns), run/jump with coyote time, jump buffering and variable jump height, AABB platform collision from data boxes, one-way and moving platforms with rider carry, checkpoints, fall-out reset, data-declared character abilities (a flutter-glide flight: decaying lift, gentle sink, stamina + ceiling) | Forest Obby |
| `physics2d` | Side-view rigid boxes and balls: stack, roll, topple, blast, sleep. **Built, unfielded — Engine Lab is its only consumer** (Crate Tower does not use it) | Engine Lab |
| `collide` | Entity hitboxes from a spec row (glb AABB × scale, inset), plus swept tests (`sweep_hit`, `sweep_hit_body`, `free_between`, `ramp_side_hit`). **Built, unfielded: sole consumer Neon Cat, and the shelf's one part with no tests** | Neon Cat |
| `swarm` | Arena parts: a fixed foe pool (SoA), a spatial grid, a spawn budget, a seeded RNG | Moonlit Swarm; the RNG also serves Diamond Days |
| `enemies` | Enemy types defined in JSON: movement, unlock stages, spawn weights, hit/stomp rules, a placement-fairness hook (`docs/enemy_kit.md`) | HOP-BEAT, Moonlit Swarm |
| `combat` | Top-down action combat: hurt cylinders on bodies, attack volumes (sectors, circles) that exist only for the swing, damage / poison / hitstun / knockback / brief invincibility, `HitEvent`s the kit turns into sound, juice and drops. city_action fields the base layer (`AttackDef`, `Weapon`, `ComboStage`, `apply_hit`). **Built and tested but not yet fielded: `Telegraph` / `TelegraphDef` (enemy attack warnings), `ChargeLadder` (charge stages), `ComboTree`, `Projectile`, `Element` / `Status`** | city_action (base layer) |
| `boss` | The boss entrance beat (slow motion, camera push, name card) and the named HP bar with a weakness marker; weakness rules and damage stay kit-side | Dusk Horde |
| `companion` | A follower's core only: where to stand, how to close in, stopping to cast, whether an aura shows. The role (healer, caster, buffer) is kit data. A companion is not a combat body — no hitbox, no HP, never targeted, never blocks. **Partial: the part is intact and tested but currently has no consumer — city_action's companions were removed from its mainline on 2026-11-24 (old saves still load; their companion data is ignored). It stays on the shelf deliberately** | — |
| `pickup` | World items collected by walking over them: placed fixtures and combat drops, magnet drift, lifetimes with a warning blink, drop caps. Collection is edge-triggered (the step-in moment), never level-triggered | city_action |
| `grid` | Square-grid tactics math: reach with move costs, paths, ranges. **Built, unfielded beyond its one kit** | Moonlit Tactics |
| `motion` | Body motion for a crowd of static models: bob, squash, sway, lean, flinch, parsed from JSON | Lantern Watch, Moonlit Swarm |
| `anim` | A character's moves as crossfaded glTF clips or a procedural pose: locomotion by speed, one-shot attacks with the frame the blow lands, hurt, death hold (`MoveSet::kaykit()` for the KayKit rigs) | city_action, Engine Lab |

### Presentation

| Part | What it does | Used by |
|---|---|---|
| `juice` | Springs, camera shake, hitstop, spark bursts — seeded, so replays are deterministic | kits via `Core` |
| `tween` | Easing curves named in JSON, tweens with delay and retargeting, one-shot and repeating timers, there-and-back motion, a breathing pulse | `hud_kit`, kits |
| `floats` | Damage numbers and words that pop, rise and fade over a world spot, drawn through the camera. **Built, unfielded beyond the lab and one tactics kit** (city_action does not use it) | Engine Lab, Moonlit Tactics |
| `fx` | Pooled particle emitters from a declarative spec, with flipbook atlases; plus ambient emitters (mist, ash) and light flicker. Every atlas uploads at declaration time, so effects never hitch on first use. (Creature Tamer does not reference it yet — the cheapest dormant win on the shelf: the `FxPool::{declare_slots, write_doc, prime}` plumbing is already proven by four kits) | Moonlit Swarm, Dusk Horde, city_action, Garden Demo |
| `portrait` | Line-art faces drawn as cached vector meshes: 8 expressions, 8 haircuts, caps and jerseys — a cast of thousands with no image files | Diamond Days |
| `chibi` / `chibi3d` | Full-body chibi figures (a portrait head on a vector body / on toon-shaded primitives): stand, run, pitch, swing, cheer, from the front or behind | Diamond Days |

### Data & dialogue

| Part | What it does | Used by |
|---|---|---|
| `dialogue` | JSON conversations: a cast, typed-out lines, faces drawn from shapes, choices that branch on and set flags, events back to the kit. **Built, unfielded — Engine Lab is its only consumer** (the novel/RPG genre lines keep their own conversation code) | Engine Lab |
| `items` | Item kinds in JSON (consumable, equipment with stats, key, material), a bag of stacks with coins, shops with prices and stock, selling at half, save/load. **Built, unfielded — Engine Lab is its only consumer** | Engine Lab |
| `raising` | A raising sim as pure, save-shaped logic — the `Creature` struct **is** the save payload, and every number lives in the world's `Balance` table: a 24-week year / 48-action calendar, five stats (HP / MP / attack / defense / special), care meters, a hidden nature axis shown as a 5-band label, trainings with failure / great-success / slack rolls, evolution thresholds, money and a C→B→A→S rank ladder, 4- and 6-entry tournament brackets, events, SP-bought passive skills, 8 battle techniques, a training camp, graduation with evaluation and reincarnation inheritance. Hunger is an optional capability of the part (on by default); a game can switch it off in its own Balance. **Scale warning: the `Balance` table alone carries 120+ fields (nature, techniques, skills, camp, evaluation, inheritance factors, titles) — a second raising game cannot be re-tuned from prose; read the struct in `raising.rs`** | Creature Tamer |

## 3D & avatars

| Part | What it does |
|---|---|
| `gltf_load` | A minimal glTF 2.0 loader with CPU skinning and clip sampling, spring-bone integration, MToon shading. Constraint: 64 GPU joints max; renderer texture side caps at 8192 px, and a model's texture is laid out **per primitive** — merge multi-primitive models before shipping |
| `anim_mixer` | Named clip playback with two-clip crossfades |
| `spring` / `morph` | VRM spring bones (0.x and VRMC) and expression (blend-shape) handling |
| `mixamo` | Binds Mixamo locomotion onto a clipless humanoid at run time (walking only — baked GLB clips are the production route for full move sets) |
| `render/` | The wgpu renderer: HDR + bloom, FXAA, IBL, PCF shadows, toon shading with outlines, the 2D stack (rounded quads, glyph atlas, vector meshes). Quality tiers live in `quality.rs` + `scripts/preview_site/quality.js` — see "Quality tiers" below; they do **not** reach a kit that has not opted in |

## Cross-cutting systems

- **Audio takes three layers, all of them:** the manifest declares
  `page.audio: true`; the world carries a `game.audio` table (cue name →
  file); the engine fires cues (`audio_plan.rs` plans, `mixer.rs` queues,
  the page plays them with WebAudio). Miss one layer and the game is
  silent.
- **Asset packs:** `scripts/make_asset_pack.py` +
  `build_browser_preview.py --pack` fold a game's files into one
  reproducible `assets.pack.zip` (sorted entries, fixed timestamps), which
  the page fetches once and mounts. This is how productized games stay
  inside the preview census (500 files / 80 MB) and how
  usable-but-not-redistributable material (e.g. Mixamo) ships without its
  loose files entering the repo.
- **The census and parked manifests:** the 500-file / 80 MB census is not
  a builder limit — it is one assertion in `tests/test_browser_preview.py`
  over **all** `games/*.json` staged together. That is why six compiled,
  registered kits (Creature Tamer, both forest FPS kits, Forest Obby,
  Synty Cast, Garden Demo) keep their manifests **parked outside
  `games/`**: they run from working-directory previews and ship through
  the pack route instead. A parked kit does not appear in the staged
  catalog until it is productized.
- **`bundle_assets: ["assets"]` is a sentinel, not a shortcut:** the one
  string stages the entire `assets/` tree into a build. It works, and it
  will blow the census apart — list the files a game actually needs.
- **`meta.patchable` — unlocks with no kit code:** a manifest's `meta`
  block may declare `patchable`: the list of spec dot-paths the meta
  layer is allowed to rewrite. Catalog entries and run modifiers then
  carry a `patch` (an RFC 7386 merge patch over those paths), so
  unlockables and daily modifiers can change a game's own spec values —
  look, difficulty knobs, lives — without touching the kit. Only paths
  named in `patchable` may be patched. Spec: `kagra/meta_spec.py`,
  mirrored by `game_core::meta` and `scripts/preview_site/meta.js`.
- **Portal SDK:** kits and pages never touch a portal SDK directly;
  `scripts/preview_site/portal.js` hosts the lifecycle
  (loading / gameplay start-stop, ads) for the crazygames / gamemonetize /
  none providers.
- **Ads are declared, not coded:** the manifest's `platform.ads`
  (validated by `kagra/platform_spec.py`) says where commercial and
  rewarded ads may fire; the portal host enforces interval, phase and
  per-run caps.
- **Saves:** a kit returns `save_json()`; with `page.save` the page keeps
  it per game in localStorage (`kagra.save.v1.<slug>`) and hands it back
  as `save` on the next load. Native shells do the same on-device through
  a bridge in `session.rs`, which injects the save as a
  `kit-<genre>.json` file. New fields in a save struct must be
  `#[serde(default)]` — a parse failure silently restarts the player's
  game. (Three save systems coexist: this kit save, `flow.rs`'s
  `ProgressFile` for best/progress/volume, and the legacy `save.rs`
  `SaveGame`, which serves the old driving demo only.)
- **Asset ledger:** every asset is recorded in `assets/LEDGER.json`.
  What is **committed to this repository** is CC0 or original, with two
  declared exceptions: the fonts (SIL OFL 1.1, licence text alongside)
  and one OpenStreetMap-derived data set (ODbL 1.0). Some builds also use
  commercially licensed packs (Synty POLYGON Fantasy Kingdom / Enchanted
  Forest, Adobe Mixamo) that are **never committed** and not
  redistributable — the ledger lists them as `private-*` packs living
  under `assets-private/`, and they ship only inside integrated asset
  packs. `python3 tools/asset_ledger.py check` must say 0 errors (the
  equivalent gate runs in the pytest suite, `tests/test_asset_ledger.py`),
  and `credits --write` regenerates `CREDITS.md`.

## Quality tiers — a kit opts in, and `max` exists

Graphics tiers (`safe` / `mid` / `high` / `max`) are defined once in
`kagra-shared/src/quality_tiers.json` (full guide:
[docs/quality_tiers.md](quality_tiers.md)). The facts that are easy to
get wrong:

- **A tier only reaches a kit that opts in** by overriding
  `KitHost::supports_quality_tiers()` (and optionally `quality_hints`).
  Today 3 of 18 kits do (HOP-BEAT, Moonlit Swarm, city_action). Every
  other kit keeps its own picture settings and only the page's
  render-scale cap applies.
- **Auto never selects `max`.** The auto ladder's ceiling is `high`;
  `max` (render scale 2.5, SSAO, TAA, 3 shadow cascades, PCSS) is
  manual-only — via `?quality=max` or the page's Graphics setting. No
  kit has ever shipped with `max` selected; the one scene that shows
  that picture level (Garden Demo) sets the equivalent WorldDoc fields
  directly instead of going through the tier.
- A game may override tier values with a top-level `quality_tiers`
  object in its world JSON; the session strips it before the kit's
  loader runs.
- Two lower layers exist under the tiers, both native/dump-side
  developer knobs: the `KAGRA_QUALITY` environment variable, and the
  WorldDoc `quality: "high"` **fill** — which shares the tier's name
  but not its values (the fill sets SSAO 8 / TAA on / 3 cascades /
  PCSS on). Do not confuse them.
- On the 8-bit (mobile WebGPU) path, TAA, PCSS, DOF and motion blur are
  forced off regardless of tier; the full post chain runs on the HDR
  path (native / float WebGPU).

## WorldDoc declarations that are easy to miss

These are plain fields on the world document (`world_doc.rs`). All of
them work today; most were documented nowhere before this catalog.

| Field | What it does |
|---|---|
| `sky_atmosphere` | `true` swaps the sky for a physical Rayleigh/Mie atmosphere. One bool; fielded so far only by Garden Demo |
| `env_map` | Image-based lighting from `"preset:studio"` or an equirect PNG, baked to a prefiltered strip. Omitting it keeps the procedural SH IBL |
| `tonemap_curve` | `"aces"` (default), `"agx"` or `"neutral"` — three tone-mapping curves ship in the renderer |
| `hemi_sky` / `hemi_ground` | Hemisphere light colours, per world |
| `mesh_lod` / `prop_lod` / `cull` | Performance knobs: mesh LOD selection, a prop-LOD radius, and frustum culling |
| `contact_blobs` | Soft contact discs under small props and walkers; on by default — set `false` to turn them off |
| `grass` | Wind-grass fields (`GrassField`): a kit declares centre/size, density (blades/m² at its full set), blade height/width, tip colour (plus an optional second tint and the share of blades wearing it), sway amplitude, seed and `avoid` rects; compile generates the blade instances deterministically (resident from frame 1, one instanced draw, 5 triangles per blade — a curved strip with per-blade lean/roll from the same seed) and the vertex shader bends them by `uv.y²` with a per-root phase and a travelling gust. Generation is STATIC (G7): instances are generated once per field table and cached across frames (`grass_table_key` → the batch's `cache_key`), and the renderer reuses the converted instance run and skips re-uploading an unchanged frame's buffer — per-frame CPU cost of a meadow is ~zero, density is a GPU question again. Fragment shading: scene shadow reception, root AO over the root third, and a backlight wrap + forward-scatter term so backlit fields glow. Tier thinning is the kit's job: scale `density` before building the doc. Blades never cast shadows. Fielded by Garden Demo (G5, G7) |
| Per-prop PBR overrides | A `WorldProp` can name its own `roughness_map` and sibling maps, without going through a GLB |
| Shadow exclusion rule | Not a field, a behaviour: an instance whose alpha is under 0.72, or whose emissive is strong, **casts no shadow**. The shadow pass has no per-fragment alpha test, so an alpha card that *does* cast throws its full quad shadow |

## The kits (registered in `kit_host::KITS`)

| Kit | Game |
|---|---|
| `starter` | The template every new game copies (`scripts/new_kit.py`) |
| `survivor_arena` | Moonlit Swarm — arena survivor (live on CrazyGames) |
| `city_action` | Fallen Streets — top-down action RPG |
| `creature_tamer` | Creature Tamer — raising × evolution × arena |
| `forest_fps` / `forest_fps_dark` | The forest FPS (bright / photoreal-night variants) |
| `forest_obby` | Forest Obby — cute 3D platformer (obby) on `platform3d` |
| `diamond_days` | Diamond Days — baseball manager (the largest kit) |
| `hop_beat` | HOP-BEAT — one-button rhythm hopper |
| `neon_cat` / `neon_run` | Neon Cat (lane runner) / Lumen (3D flyer) |
| `lantern_watch` | Lantern Watch — tap defense |
| `crate_tower` | Crate Tower — one-button stacker |
| `station_escape` | Station Escape — side-on platformer |
| `moonlit_tactics` | Moonlit Tactics — turn tactics |
| `engine_lab` | Engine Lab — the parts playground |
| `synty_cast` | Synty cast demo (development) |
| `garden_demo` | Garden Demo — the renderer's max-picture showcase (in-flight WIP; registered in the working tree, not yet committed) |

Six of these kits (Creature Tamer, both forest FPS kits, Forest Obby,
Synty Cast, Garden Demo) have their manifests parked outside `games/` —
see "The census and parked manifests" above.

One hybrid: **Dusk Horde** (`world_survivor.rs`) runs its survivor loop
inside `WorldPlay` rather than as a `KITS` entry — it predates the kit
contract and is the first consumer of `mission_cycle`, `boss` and `fx`.

Genre sessions from the older Python line (`card`, `fishcook`, `td`,
`fps`, …) are mapped in [docs/AGENT.md](AGENT.md); new games use kits.

*This catalog is refreshed by hand when parts land. The Japanese working
notes carry per-part line counts and maturity grades; the source of truth
is always the code.*
