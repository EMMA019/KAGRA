# Controls — the cross-title layout standard

**The rule (Saka, 2026-11-27): 「移動キーとカメラキー全ゲーム固定」 — the movement
key and the camera key are fixed across all games.** A player who learns one
KAGRA title's controls has learned every title's: the two sticks never move,
never change size, and the main action always sits in the same place. Games
differ in what their buttons *do*, never in where the controls *are*.

The canonical numbers are forest_fps_dark's twin-stick layout — the layout
Saka rated 「だいぶ良くなった」 after its 2026-11-26 rework — and they live in
one shared code location: **`game_core::stick::layout`** (`kagra-shared/src/
game_core/stick.rs`). Kits read the constants from there. A kit that cannot
call them (e.g. its stick size is data in its spec) must still match the
values exactly, and a test must pin that it does — a layout that drifts in
one title is a bug in that title, not a variation.

**Amendment (Saka, 2026-11-27, later the same day): 「土台固定」 — the stick
bases are pinned.** The standard first shipped with floating bases (the base
landed where the thumb fell and followed it past the rim). Saka played the
unified build and clarified: the MOVE and CAMERA bases stay at their rest
centres for the whole touch, in every game. The knob still travels and
clamps at the rim, and the analog push is computed from the pinned base, so
the feel is "a stick that is always exactly where your thumb learned it
is". `game_core::stick::layout::move_base` / `cam_base` are the contract;
`stick::land` / `stick::follow` remain only for free-form sticks outside
this standard.

## The slots

All numbers are in HUD scale units: `s = hud_scale(w, h) = max(min(w, h) / 400, 0.8)`
(1.0 at a 400 px short side). `(w, h)` is the screen size in HUD pixels,
origin top-left, y down.

| Slot | Position (rest centre) | Size | Claim region |
|---|---|---|---|
| **MOVE** (move stick) | `(74s, h − 108s)` — bottom-left | radius `52s` | left half (`x < w/2`) |
| **CAMERA** (camera stick) | `(w − 84s, h − 118s)` — bottom-right | radius `52s` | bottom-right quadrant (`x ≥ w/2`, `y ≥ h/2`) |
| **ACTION** (main action disc) | `(w/2, h − 120s)` — centre-bottom | radius `50s` | the disc (+ a small slop) |
| **SUB-ACTION** (secondary action) | directly above ACTION, centred on ACTION's x, near rim `10s` above ACTION's rim | game's own | the control itself |

- Both sticks are **anchored**: the base is pinned at the slot's rest centre
  (`stick::layout::move_base` / `cam_base`) for the whole touch, wherever
  inside the claim region the thumb fell and however far it drags. The knob
  travels from the pinned base and clamps at the rim (`stick::knob`); the
  resting hint waits at the same centre when no thumb is down, so the stick
  a player sees at rest is the stick they get under their thumb. The rest
  centre never moves between titles — and now never moves at all.
- Both sticks share one size (`52s`) and one analog feel: dead zone `0.12`
  of the radius, full push at the rim (`stick::analog`).
- The CAMERA stick turns the view with the finger's travel (drag semantics,
  the dark FPS's scheme); a title whose camera is a rig (forest_obby's
  `FollowRig`) feeds the same travel into the rig's `orbit` channel. A free
  drag elsewhere on the right half may *also* orbit — it is the same
  channel, not a second control — but the stick's slot is the fixed home.
- ACTION is a hold/tap disc: FIRE in the FPS kits, JUMP in forest_obby.
  SUB-ACTION is the game's second verb (RELOAD in forest_fps_dark, FLY in
  forest_obby), always in the same place relative to ACTION.
- Game-specific extras (forest_fps_dark's BACK quick-turn chip over CAMERA,
  its ROLL chip over MOVE, city_action's button column) may fill the space
  *around* the slots. They never displace a slot, and chips that belong to a
  stick sit above that stick.

## Keyboard (the page's one mapping, every title)

`play.html` owns the keyboard; kits never see raw keys for movement:

- **WASD / arrow keys** → the move axes (one `keyAxis` → the host `walk`
  channel). Arrows mirror WASD exactly.
- **Mouse drag** on the canvas → the same pointer path as touch: drag in
  the CAMERA region turns the camera.
- **Space** → the ACTION slot's key (jump / fire, per title), **J / K** →
  action alternates, **Shift** → the dodge-class verb. Titles add their own
  keys (weapon numbers, R reload, M menu) freely — movement and camera
  never move.

## Conformance

| Title | MOVE | CAMERA | ACTION / SUB-ACTION |
|---|---|---|---|
| forest_fps_dark | ✅ canonical source (delegates to `stick::layout`); base pinned 2026-11-27 (amendment, in code — rides the kit's next build) | ✅ base pinned with MOVE | FIRE / RELOAD chip |
| forest_obby | ✅ delegates (base pinning is the amendment's next adoption for this kit) | ✅ stick added 2026-11-27 (was: drag only, JUMP bottom-right) | JUMP / FLY, moved to the slots 2026-11-27 |
| city_action | ✅ values aligned 2026-11-27 (stick 70s → 52s, rest → the MOVE slot; pinned by a conformance test); base pinned 2026-11-27 (amendment, both its main and FPS-spike sticks) | — top-down: no camera stick; its FPS spike mode drags to look | its own button column (game-specific, right side) |

Titles without a stick (one-button, menu-driven) are out of scope until
they grow one — when they do, it lands in these slots. The Starter
template still ships its own `stick_px` default (70); aligning the
template is the noted follow-up so new kits are born conforming.
