//! Forest FPS: a standalone first-person shooter (game #5).
//!
//! One wide forest map (240 m x 240 m of Synty Enchanted Forest
//! stock), five capture hubs, three weapons — a hitscan blaster, a
//! hitscan rifle and a rocket launcher whose projectiles are the
//! title's new capability — and tap-to-select lock-on aiming, the
//! phone-first answer to drag-aim stress. The design memo is
//! `~/workspace/fps-game-design.md`; Saka's decisions of 2026-11-24
//! (forest setting, standalone title, several weapons with a rocket
//! launcher, tap-to-select targeting) override its body where they
//! differ.
//!
//! The technique is the city_action FPS spike's, proven on
//! :8904 the same night: an eye-level camera named `"eye"`, the
//! gun re-anchored to the eye every frame through the prop channel,
//! ray-vs-capsule hitscan with occlusion, and every model that can
//! appear mid-run declared at boot (the first-occurrence rule).
//! What is new here is the game's own shape: the hub loop, the
//! lock-on, the projectile/splash part (kept kit-local in this
//! slice, shaped so a later slice can lift it into `game_core`),
//! and a save that keeps captured hubs between visits.

use std::cell::Cell;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::anim_mixer::AnimMixer;
use crate::flow::{FlowPhase, GameFlow};
use crate::game_core::stick;
use crate::game_core::view::View;
use crate::game_core::{declare_models, declare_walkers, tick_frame, Core, Kit};
use crate::hop_beat::{glb_prop, glb_ready, light, prop};
use crate::input::{PointerEvent, PointerPhase};
use crate::scene::{DrawList, Quad, TextAlign, TextQuad};
use crate::world_doc::{WorldCamera, WorldDoc, WorldWalker};

/// The `genre` of this kit's world file (and the `game.id` default).
pub const GAME_ID: &str = "forest_fps";

/// True for a world file whose `genre` is this kit's.
pub fn is_forest_fps_dump(json: &str) -> bool {
    serde_json::from_str::<Value>(json)
        .ok()
        .and_then(|v| {
            v.get("genre")
                .and_then(|g| g.as_str())
                .map(|s| s == GAME_ID)
        })
        .unwrap_or(false)
}

// ----------------------------------------------------------------- math ----

/// The spike's look direction: yaw 0 looks down +Z, pi down -Z,
/// and a positive pitch raises the eye.
fn look_dir(yaw: f32, pitch: f32) -> [f32; 3] {
    let cp = pitch.cos();
    [yaw.sin() * cp, pitch.sin(), yaw.cos() * cp]
}

/// The fps_range kit's proven ray-vs-vertical-capsule test, as
/// copied by the spike: returns the ray distance of the first
/// touch, or `None` on a miss. `center` is the capsule's middle.
fn ray_hit_t(
    origin: [f32; 3],
    dir: [f32; 3],
    center: [f32; 3],
    radius: f32,
    half_h: f32,
    range: f32,
) -> Option<f32> {
    let ox = origin[0] - center[0];
    let oz = origin[2] - center[2];
    let a = dir[0] * dir[0] + dir[2] * dir[2];
    let b = 2.0 * (ox * dir[0] + oz * dir[2]);
    let c = ox * ox + oz * oz - radius * radius;
    let mut best: Option<f32> = None;
    if a > 1e-9 {
        let disc = b * b - 4.0 * a * c;
        if disc >= 0.0 {
            let root = disc.sqrt();
            for t in [(-b - root) / (2.0 * a), (-b + root) / (2.0 * a)] {
                if t > 0.02 && t <= range {
                    let y = origin[1] + dir[1] * t;
                    if (y - center[1]).abs() <= half_h && best.is_none_or(|old| t < old) {
                        best = Some(t);
                    }
                }
            }
        }
    }
    if dir[1].abs() > 1e-6 {
        for cap_y in [center[1] + half_h, center[1] - half_h] {
            let t = (cap_y - origin[1]) / dir[1];
            if t > 0.02 && t <= range {
                let px = origin[0] + dir[0] * t - center[0];
                let pz = origin[2] + dir[2] * t - center[2];
                if px * px + pz * pz <= radius * radius && best.is_none_or(|old| t < old) {
                    best = Some(t);
                }
            }
        }
    }
    best
}

/// Does the ground-plane segment (x0, z0)-(x1, z1) pass within `r`
/// of the point (cx, cz)? The forest's occlusion primitive: trees
/// and rocks are circles here, not the city's slabs.
fn segment_near_circle(x0: f32, z0: f32, x1: f32, z1: f32, cx: f32, cz: f32, r: f32) -> bool {
    let (dx, dz) = (x1 - x0, z1 - z0);
    let len2 = dx * dx + dz * dz;
    let t = if len2 < 1e-9 {
        0.0
    } else {
        (((cx - x0) * dx + (cz - z0) * dz) / len2).clamp(0.0, 1.0)
    };
    let (px, pz) = (x0 + dx * t - cx, z0 + dz * t - cz);
    px * px + pz * pz <= r * r
}

/// The ray's distance to a vertical cylinder (a trunk, a rock):
/// the ground-plane circle test, accepted only while the ray is
/// below the cylinder's top. `None` when the ray passes it by.
fn ray_cylinder_t(
    origin: [f32; 3],
    dir: [f32; 3],
    cx: f32,
    cz: f32,
    r: f32,
    top: f32,
) -> Option<f32> {
    let ox = origin[0] - cx;
    let oz = origin[2] - cz;
    let a = dir[0] * dir[0] + dir[2] * dir[2];
    if a < 1e-9 {
        return None;
    }
    let b = 2.0 * (ox * dir[0] + oz * dir[2]);
    let c = ox * ox + oz * oz - r * r;
    let disc = b * b - 4.0 * a * c;
    if disc < 0.0 {
        return None;
    }
    let root = disc.sqrt();
    for t in [(-b - root) / (2.0 * a), (-b + root) / (2.0 * a)] {
        if t > 0.02 {
            let y = origin[1] + dir[1] * t;
            if y <= top {
                return Some(t);
            }
        }
    }
    None
}

/// A small deterministic RNG (xorshift32): the shipped forest
/// layout and the spawn rings are pure functions of the seed, so
/// the fixture, the tests and the phone all grow the same forest.
fn xorshift(state: &mut u32) -> u32 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    *state = x;
    x
}

fn rng_f32(state: &mut u32) -> f32 {
    (xorshift(state) % 10_000) as f32 / 10_000.0
}

// ----------------------------------------------------------------- spec ----

/// The game's numbers, all in one table (the memo's rule: every
/// number lives in data and is pinned by a test).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Balance {
    pub player_hp: f32,
    pub eye_h: f32,
    pub fov: f32,
    /// The playable square's half side (the map is 2x this wide).
    pub play_half: f32,
    pub walk_speed: f32,
    /// Stick pushed past `dash_threshold` runs at this speed.
    pub dash_speed: f32,
    pub dash_threshold: f32,
    pub player_radius: f32,
    /// Entering this radius of a dormant hub starts its wave.
    pub activation_radius: f32,
    /// Enemies this close act; beyond `sleep_radius` they freeze.
    pub wake_radius: f32,
    pub sleep_radius: f32,
    /// Live-enemy budget across the whole map (the memo's cap).
    pub active_cap: usize,
    /// An enemy this close to the player grabs instead of walking.
    pub grab_range: f32,
    /// HP restored when a hub falls (the checkpoint's kindness).
    pub capture_heal: f32,
    pub look_sens: f32,
    pub pitch_min: f32,
    pub pitch_max: f32,
    /// Seconds the trigger is locked out after a weapon switch.
    pub switch_secs: f32,
    /// A tap (for lock-on) is a press released within this long
    /// and this many pixels of where it landed.
    pub tap_secs: f32,
    pub tap_slop_px: f32,
    /// Screen distance (at 400 px short side) a tap may sit from
    /// an enemy's chest and still select it.
    pub lock_pick_px: f32,
    /// The lock refuses targets farther than this (metres).
    pub lock_range: f32,
}

impl Default for Balance {
    fn default() -> Self {
        Self {
            player_hp: 100.0,
            eye_h: 1.6,
            fov: 70.0,
            play_half: 120.0,
            walk_speed: 3.5,
            dash_speed: 6.0,
            dash_threshold: 0.92,
            player_radius: 0.55,
            activation_radius: 22.0,
            wake_radius: 60.0,
            sleep_radius: 90.0,
            active_cap: 24,
            grab_range: 1.7,
            capture_heal: 40.0,
            look_sens: 0.0042,
            pitch_min: -0.7,
            pitch_max: 0.55,
            switch_secs: 0.35,
            tap_secs: 0.3,
            tap_slop_px: 14.0,
            lock_pick_px: 100.0,
            lock_range: 120.0,
        }
    }
}

/// One weapon. `kind` is `"hitscan"` or `"rocket"`; the rocket's
/// extra fields ride along unused for the hitscan pair.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WeaponDef {
    pub id: String,
    pub name_en: String,
    pub name_ja: String,
    pub glb: String,
    pub kind: String,
    /// Damage of one hit (a rocket's direct hit).
    pub damage: f32,
    /// Seconds between shots while the trigger is held.
    pub interval: f32,
    pub mag: u32,
    pub reload_secs: f32,
    /// Hitscan reach / lock usefulness, metres.
    pub range: f32,
    /// Splash radius (rocket only).
    pub splash_radius: f32,
    /// Damage fraction at the splash edge (rocket only).
    pub splash_min_frac: f32,
    /// Projectile speed (rocket only).
    pub rocket_speed: f32,
    /// Viewmodel placement (the spike's rule, tuned per model):
    /// uniform scale, origin distance ahead of the eye, offset to
    /// the right and down, in metres.
    pub vm_scale: f32,
    pub vm_dist: f32,
    pub vm_right: f32,
    pub vm_drop: f32,
}

impl Default for WeaponDef {
    fn default() -> Self {
        Self {
            id: String::new(),
            name_en: String::new(),
            name_ja: String::new(),
            glb: String::new(),
            kind: "hitscan".into(),
            damage: 10.0,
            interval: 0.14,
            mag: 12,
            reload_secs: 0.9,
            range: 60.0,
            splash_radius: 0.0,
            splash_min_frac: 0.25,
            rocket_speed: 38.0,
            vm_scale: 0.6,
            vm_dist: 0.55,
            vm_right: 0.2,
            vm_drop: 0.18,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn weapon(
    id: &str,
    name_en: &str,
    name_ja: &str,
    glb: &str,
    kind: &str,
    damage: f32,
    interval: f32,
    mag: u32,
    reload_secs: f32,
    range: f32,
) -> WeaponDef {
    WeaponDef {
        id: id.into(),
        name_en: name_en.into(),
        name_ja: name_ja.into(),
        glb: glb.into(),
        kind: kind.into(),
        damage,
        interval,
        mag,
        reload_secs,
        range,
        ..WeaponDef::default()
    }
}

/// The shipped three (slice 1): all available from the start,
/// switchable at any time. The blaster is the spike's proven gun;
/// the rifle and the launcher are CC0 (3dassets.dev Mega Weapon
/// Pack, merged to a single primitive with baked vertex colours).
fn default_weapons() -> Vec<WeaponDef> {
    let mut blaster = weapon(
        "blaster",
        "BLASTER",
        "ブラスター",
        "assets/models/kenney/blaster-kit/blaster-a.glb",
        "hitscan",
        10.0,
        0.14,
        12,
        0.9,
        60.0,
    );
    blaster.vm_scale = 0.6;
    blaster.vm_dist = 0.55;
    let mut rifle = weapon(
        "rifle",
        "RIFLE",
        "ライフル",
        "assets/models/forest_fps/rifle.glb",
        "hitscan",
        16.0,
        0.11,
        30,
        1.4,
        95.0,
    );
    rifle.vm_scale = 0.6;
    rifle.vm_dist = 0.55;
    rifle.vm_drop = 0.16;
    let mut launcher = weapon(
        "launcher",
        "ROCKET",
        "ロケット",
        "assets/models/forest_fps/launcher.glb",
        "rocket",
        70.0,
        0.8,
        4,
        2.2,
        120.0,
    );
    launcher.splash_radius = 4.5;
    // Slice 2: the slice-1 launcher filled the frame (a 1.2 m
    // tube at 0.5 scale, 0.62 m out). Scaled to the other guns'
    // footprint class and pushed a little farther out; the
    // model's rear overhang (0.47 m of tube behind its origin)
    // still stops ~0.5 m from the eye, clear of the 0.2 m near
    // plane.
    launcher.vm_scale = 0.38;
    launcher.vm_dist = 0.70;
    launcher.vm_right = 0.26;
    launcher.vm_drop = 0.17;
    vec![blaster, rifle, launcher]
}

/// One enemy role: which body, how tough, how fast, how hard it
/// grabs. Speeds follow the memo's principle — the near-spawned
/// walker is slow (the spike's 1.9 m/s dove under the eye), only
/// the runner, seen from far off, is quick.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RoleDef {
    pub id: String,
    pub glb: String,
    pub hp: f32,
    pub speed: f32,
    pub damage: f32,
    pub scale: f32,
    /// Walker albedo multiply: the forest recolour (mossy for the
    /// walker, pale for the runner, deep moss for the brute).
    /// Slice 2 lifted all three toward white — over the
    /// texture-level brightening of the bodies themselves — so
    /// the roles stay identifiable at 15-30 m against the forest.
    pub tint: [u32; 3],
    pub hurt_radius: f32,
    pub height: f32,
    /// Seconds between grabs while in range.
    pub attack_secs: f32,
}

impl Default for RoleDef {
    fn default() -> Self {
        Self {
            id: String::new(),
            glb: String::new(),
            hp: 30.0,
            speed: 1.2,
            damage: 8.0,
            scale: 1.0,
            tint: [255, 255, 255],
            hurt_radius: 0.42,
            height: 1.8,
            attack_secs: 0.9,
        }
    }
}

fn default_roles() -> Vec<RoleDef> {
    vec![
        RoleDef {
            id: "walker".into(),
            glb: "assets/models/forest_fps/cop_zombie.glb".into(),
            hp: 30.0,
            speed: 1.2,
            damage: 8.0,
            tint: [228, 238, 205],
            ..RoleDef::default()
        },
        RoleDef {
            id: "runner".into(),
            glb: "assets/models/forest_fps/survivor_zombie.glb".into(),
            hp: 20.0,
            speed: 2.4,
            damage: 6.0,
            scale: 0.98,
            tint: [240, 228, 198],
            ..RoleDef::default()
        },
        RoleDef {
            id: "brute".into(),
            glb: "assets/models/forest_fps/brute.glb".into(),
            hp: 160.0,
            speed: 0.9,
            damage: 20.0,
            scale: 1.25,
            tint: [215, 228, 200],
            hurt_radius: 0.62,
            height: 2.2,
            ..RoleDef::default()
        },
    ]
}

/// One capture hub: a landmark clearing with a crystal at its
/// heart. The wave is a role-count triple (walkers, runners,
/// brutes); spawn points ring the hub at 13-21 m, in the trees'
/// shadow, never in the player's face.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HubDef {
    pub name_en: String,
    pub name_ja: String,
    pub pos: [f32; 2],
    pub wave: [u32; 3],
}

impl Default for HubDef {
    fn default() -> Self {
        Self {
            name_en: String::new(),
            name_ja: String::new(),
            pos: [0.0, 0.0],
            wave: [0, 0, 0],
        }
    }
}

fn hub(name_en: &str, name_ja: &str, pos: [f32; 2], wave: [u32; 3]) -> HubDef {
    HubDef {
        name_en: name_en.into(),
        name_ja: name_ja.into(),
        pos,
        wave,
    }
}

fn default_hubs() -> Vec<HubDef> {
    vec![
        hub("South Glade", "みなみの ひろば", [0.0, 55.0], [6, 0, 0]),
        hub("West Hollow", "にしの くぼち", [-70.0, 10.0], [8, 1, 0]),
        hub("Old Arch", "ふるい アーチ", [65.0, 25.0], [10, 2, 0]),
        hub(
            "Northwest Deep",
            "ほくせいの おくち",
            [-45.0, -70.0],
            [10, 3, 1],
        ),
        hub(
            "Great Tree Root",
            "たいじゅの ねもと",
            [55.0, -75.0],
            [12, 3, 1],
        ),
    ]
}

/// One placed piece of forest: a converted Enchanted Forest prop
/// (or its primitive stand-in where the model is not mounted).
/// Solid pieces collide with the player and block shots; their
/// `radius`/`height` are the cylinder the sim tests against.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ScatterDef {
    pub glb: String,
    /// Fallback primitive when the GLB is absent: its kind and
    /// colour (a green blob for a tree, a grey lump for a rock).
    pub fallback: String,
    pub color: [u32; 3],
    pub pos: [f32; 2],
    pub scale: f32,
    pub yaw: f32,
    pub radius: f32,
    pub height: f32,
    pub solid: bool,
    pub occludes: bool,
}

impl Default for ScatterDef {
    fn default() -> Self {
        Self {
            glb: String::new(),
            fallback: "sphere".into(),
            color: [90, 120, 70],
            pos: [0.0, 0.0],
            scale: 1.0,
            yaw: 0.0,
            radius: 0.5,
            height: 6.0,
            solid: false,
            occludes: false,
        }
    }
}

const TREE_LARGE_GLB: &str = "assets/models/forest_fps/tree_large.glb";
const TREE_MEDIUM_GLB: &str = "assets/models/forest_fps/tree_medium.glb";
const TREE_GIANT_GLB: &str = "assets/models/forest_fps/tree_giant.glb";
const FERN_TREE_GLB: &str = "assets/models/forest_fps/fern_tree.glb";
const CLIFF_GLB: &str = "assets/models/forest_fps/cliff.glb";
const LOG_GLB: &str = "assets/models/forest_fps/log.glb";
const TRUNK_GLB: &str = "assets/models/forest_fps/trunk.glb";
const MUSHROOM_GLB: &str = "assets/models/forest_fps/mushroom.glb";
const CRYSTAL_GLB: &str = "assets/models/forest_fps/crystal.glb";
const ARCHWAY_GLB: &str = "assets/models/forest_fps/archway.glb";
// Slice 2 (the scenery pass): more of the Enchanted Forest stock
// plus three CC0 packs (KayKit Forest Nature, Riclmbr stylized
// trees, UnnamedReal starter nature — see assets/LEDGER.json).
// Native heights below are the converted models' measured bounds
// (Synty conversions carry a 0.01 node scale; the KayKit/Riclmbr
// files are authored in metres).
const TREE_LARGE2_GLB: &str = "assets/models/forest_fps/tree_large2.glb";
const CLIFF2_GLB: &str = "assets/models/forest_fps/cliff2.glb";
const FERN_GLB: &str = "assets/models/forest_fps/fern.glb";
const UNDERGROWTH_GLB: &str = "assets/models/forest_fps/undergrowth.glb";
const MOSS_GLB: &str = "assets/models/forest_fps/moss.glb";
const PEBBLES_GLB: &str = "assets/models/forest_fps/pebbles.glb";
const MUSHROOM_GROUP_GLB: &str = "assets/models/forest_fps/mushroom_group.glb";
const LOG2_GLB: &str = "assets/models/forest_fps/log2.glb";
const ROOTS_GLB: &str = "assets/models/forest_fps/roots.glb";
const BG_TREES_GLB: &str = "assets/models/forest_fps/bg_trees.glb";
const GEODE_GLB: &str = "assets/models/forest_fps/geode.glb";
const LANTERN_GLB: &str = "assets/models/forest_fps/lantern_stand.glb";
const KK_TREE1_GLB: &str = "assets/models/forest_fps/kk_tree1.glb";
const KK_TREE2_GLB: &str = "assets/models/forest_fps/kk_tree2.glb";
const KK_TREE3_GLB: &str = "assets/models/forest_fps/kk_tree3.glb";
const KK_TREE_BARE_GLB: &str = "assets/models/forest_fps/kk_tree_bare.glb";
const KK_GRASS1_GLB: &str = "assets/models/forest_fps/kk_grass1.glb";
const KK_GRASS2_GLB: &str = "assets/models/forest_fps/kk_grass2.glb";
const KK_ROCK1_GLB: &str = "assets/models/forest_fps/kk_rock1.glb";
const KK_ROCK3_GLB: &str = "assets/models/forest_fps/kk_rock3.glb";
const RB_OAK_GLB: &str = "assets/models/forest_fps/rb_oak.glb";
const RB_ROUND_GLB: &str = "assets/models/forest_fps/rb_round.glb";
const RB_PINE_GLB: &str = "assets/models/forest_fps/rb_pine.glb";
const RB_BIRCH_GLB: &str = "assets/models/forest_fps/rb_birch.glb";
const RB_SPRUCE_GLB: &str = "assets/models/forest_fps/rb_spruce.glb";
const UR_FLOWERS_RED_GLB: &str = "assets/models/forest_fps/ur_flowers_red.glb";
const UR_FLOWERS_YELLOW_GLB: &str = "assets/models/forest_fps/ur_flowers_yellow.glb";
const UR_GRASS_GLB: &str = "assets/models/forest_fps/ur_grass.glb";
const UR_MUSHROOM_GLB: &str = "assets/models/forest_fps/ur_mushroom.glb";
const UR_STUMP_GLB: &str = "assets/models/forest_fps/ur_stump.glb";

/// The shipped forest: a jittered 20 m grid over the play square,
/// grown from the spec seed. Hub clearings (20 m), the spawn
/// apron and the great tree's plot stay empty; everything else is
/// filled densely enough that sight lines break every 30-60 m
/// (the memo's "width made of density"). Deterministic: the same
/// seed grows the same forest on every device. Slice 2 layers on
/// top, in order: a species variety pass over the canopy, a 10 m
/// non-solid detail pass, a sparse feature pass, and a square
/// tree-line ring past the play square for the map edge.
fn default_scatter(seed: u32, hubs: &[HubDef]) -> Vec<ScatterDef> {
    let mut out: Vec<ScatterDef> = Vec::new();
    let mut push = |glb: &str,
                    fallback: &str,
                    color: [u32; 3],
                    pos: [f32; 2],
                    scale: f32,
                    yaw: f32,
                    radius: f32,
                    height: f32,
                    solid: bool,
                    occludes: bool| {
        out.push(ScatterDef {
            glb: glb.into(),
            fallback: fallback.into(),
            color,
            pos,
            scale,
            yaw,
            radius,
            height,
            solid,
            occludes,
        });
    };
    // The great tree at the map's heart: the landmark every hub
    // run orients by. (The Synty giant is 85 m tall native; at
    // 0.55 it stands ~47 m — grand, not absurd. All scales in
    // this table are calibrated against the converted models'
    // measured bounds, noted in the slice report.)
    push(
        TREE_GIANT_GLB,
        "sphere",
        [64, 110, 58],
        [0.0, -5.0],
        0.55,
        0.7,
        1.6,
        40.0,
        true,
        true,
    );
    // The old arch stands over hub 3.
    if let Some(h) = hubs.get(2) {
        push(
            ARCHWAY_GLB,
            "box",
            [150, 140, 120],
            h.pos,
            1.2,
            0.4,
            1.6,
            6.0,
            true,
            true,
        );
    }
    let mut st = seed.max(1);
    let cell = 20.0f32;
    let half = 120.0f32;
    let mut gx = -half + cell * 0.5;
    while gx < half {
        let mut gz = -half + cell * 0.5;
        while gz < half {
            let jx = gx + (rng_f32(&mut st) - 0.5) * 11.0;
            let jz = gz + (rng_f32(&mut st) - 0.5) * 11.0;
            let roll = rng_f32(&mut st);
            let yaw = rng_f32(&mut st) * std::f32::consts::TAU;
            // Keep the clearings clear: hubs, the spawn apron and
            // the great tree's plot.
            let near_hub = hubs.iter().any(|h| {
                let (dx, dz) = (jx - h.pos[0], jz - h.pos[1]);
                dx * dx + dz * dz < 20.0 * 20.0
            });
            let near_spawn = {
                let (dx, dz) = (jx - 0.0, jz - 102.0);
                dx * dx + dz * dz < 13.0 * 13.0
            };
            let near_giant = {
                let (dx, dz) = (jx - 0.0, jz + 5.0);
                dx * dx + dz * dz < 10.0 * 10.0
            };
            if !near_hub && !near_spawn && !near_giant {
                let pos = [jx, jz];
                if roll < 0.30 {
                    let s = 0.28 + rng_f32(&mut st) * 0.1;
                    push(
                        TREE_LARGE_GLB,
                        "sphere",
                        [58, 104, 52],
                        pos,
                        s,
                        yaw,
                        0.7,
                        14.0,
                        true,
                        true,
                    );
                } else if roll < 0.44 {
                    let s = 0.65 + rng_f32(&mut st) * 0.25;
                    push(
                        TREE_MEDIUM_GLB,
                        "sphere",
                        [66, 116, 56],
                        pos,
                        s,
                        yaw,
                        0.55,
                        12.0,
                        true,
                        true,
                    );
                } else if roll < 0.52 {
                    let s = 1.1 + rng_f32(&mut st) * 0.5;
                    push(
                        FERN_TREE_GLB,
                        "sphere",
                        [80, 130, 66],
                        pos,
                        s,
                        yaw,
                        0.4,
                        6.0,
                        true,
                        true,
                    );
                } else if roll < 0.60 {
                    let s = 0.8 + rng_f32(&mut st) * 0.5;
                    push(
                        CLIFF_GLB,
                        "box",
                        [128, 118, 104],
                        pos,
                        s,
                        yaw,
                        3.6,
                        8.0,
                        true,
                        true,
                    );
                } else if roll < 0.66 {
                    let s = 0.65 + rng_f32(&mut st) * 0.25;
                    push(
                        LOG_GLB,
                        "cylinder",
                        [120, 96, 62],
                        pos,
                        s,
                        yaw,
                        1.6,
                        1.6,
                        true,
                        true,
                    );
                } else if roll < 0.71 {
                    let s = 0.26 + rng_f32(&mut st) * 0.1;
                    push(
                        TRUNK_GLB,
                        "cylinder",
                        [110, 88, 58],
                        pos,
                        s,
                        yaw,
                        2.0,
                        10.0,
                        true,
                        true,
                    );
                } else if roll < 0.80 {
                    let s = 0.7 + rng_f32(&mut st) * 0.5;
                    push(
                        MUSHROOM_GLB,
                        "sphere",
                        [196, 120, 90],
                        pos,
                        s,
                        yaw,
                        0.0,
                        1.2,
                        false,
                        false,
                    );
                }
            }
            gz += cell;
        }
        gx += cell;
    }
    // Slice 2, variety: re-skin part of the canopy with the new
    // species. Positions, radii and heights (the sim's cylinders)
    // do not move — only the model and its visual scale change,
    // the scale re-calibrated by the ratio of native heights so
    // each swap keeps its predecessor's stature.
    // Slice 2.1: three slice-2 species are retired here. The
    // per-model render audit showed tree_small and tree_medium2
    // canopies sampling whole slabs of the shared atlas (a
    // kaleidoscope of mushroom caps, planks and palette strips)
    // and fern_tree's fronds banding the same way — their canopy
    // cards were authored against a texture that never survived
    // the FBX conversion. Every fern tree now swaps too, and the
    // two broken mediums give their slots to coherent species.
    let (mut n_large, mut n_medium, mut n_fern, mut n_cliff, mut n_trunk) =
        (0usize, 0usize, 0usize, 0usize, 0usize);
    for s in out.iter_mut() {
        let swap: Option<(&str, f32)> = if s.glb == TREE_LARGE_GLB {
            let k = n_large;
            n_large += 1;
            match k % 4 {
                1 => Some((TREE_LARGE2_GLB, 44.84 / 23.39)),
                2 => Some((KK_TREE1_GLB, 44.84 / 4.16)),
                3 => Some((RB_OAK_GLB, 44.84 / 7.5)),
                _ => None,
            }
        } else if s.glb == TREE_MEDIUM_GLB {
            let k = n_medium;
            n_medium += 1;
            match k % 5 {
                1 => Some((KK_TREE3_GLB, 18.08 / 3.51)),
                2 => Some((RB_ROUND_GLB, 18.08 / 6.0)),
                3 => Some((KK_TREE2_GLB, 18.08 / 4.67)),
                4 => Some((RB_BIRCH_GLB, 18.08 / 8.5)),
                _ => None,
            }
        } else if s.glb == FERN_TREE_GLB {
            let k = n_fern;
            n_fern += 1;
            match k % 5 {
                1 => Some((RB_SPRUCE_GLB, 12.51 / 11.0)),
                2 => Some((RB_PINE_GLB, 12.51 / 12.0)),
                3 => Some((KK_TREE3_GLB, 12.51 / 3.51)),
                4 => Some((RB_BIRCH_GLB, 12.51 / 8.5)),
                _ => Some((RB_ROUND_GLB, 12.51 / 6.0)),
            }
        } else if s.glb == CLIFF_GLB {
            let k = n_cliff;
            n_cliff += 1;
            match k % 2 {
                1 => Some((CLIFF2_GLB, 10.59 / 10.22)),
                _ => None,
            }
        } else if s.glb == TRUNK_GLB {
            let k = n_trunk;
            n_trunk += 1;
            match k % 3 {
                2 => Some((KK_TREE_BARE_GLB, 43.99 / 2.86)),
                _ => None,
            }
        } else {
            None
        };
        if let Some((glb, k)) = swap {
            s.glb = glb.into();
            s.scale *= k;
        }
    }
    // Slice 2, the detail layer: a finer 10 m pass of non-solid
    // dressing (ferns, grass tufts, leaf litter, flowers,
    // mushrooms, pebbles, moss) so the floor reads as a forest
    // floor at eye
    // level, plus a sparse feature pass (roots, logs, stumps,
    // boulders). Pure decoration: nothing here collides or
    // occludes, and the clearings stay clear.
    let solids: Vec<[f32; 2]> = out.iter().filter(|s| s.solid).map(|s| s.pos).collect();
    let clear_of = |x: f32, z: f32| -> bool {
        if hubs.iter().any(|h| {
            let (dx, dz) = (x - h.pos[0], z - h.pos[1]);
            dx * dx + dz * dz < 16.0 * 16.0
        }) {
            return false;
        }
        let (dx, dz) = (x, z - 102.0);
        if dx * dx + dz * dz < 12.0 * 12.0 {
            return false;
        }
        let (dx, dz) = (x, z + 5.0);
        if dx * dx + dz * dz < 10.5 * 10.5 {
            return false;
        }
        !solids.iter().any(|p| {
            let (dx, dz) = (x - p[0], z - p[1]);
            dx * dx + dz * dz < 1.2 * 1.2
        })
    };
    let mut push2 = |glb: &str, color: [u32; 3], pos: [f32; 2], scale: f32, yaw: f32| {
        out.push(ScatterDef {
            glb: glb.into(),
            fallback: "sphere".into(),
            color,
            pos,
            scale,
            yaw,
            radius: 0.0,
            height: 1.0,
            solid: false,
            occludes: false,
        });
    };
    let dcell = 10.0f32;
    let mut cx = -half + dcell * 0.5;
    while cx < half {
        let mut cz = -half + dcell * 0.5;
        while cz < half {
            if rng_f32(&mut st) < 0.62 {
                let x = cx + (rng_f32(&mut st) - 0.5) * 7.0;
                let z = cz + (rng_f32(&mut st) - 0.5) * 7.0;
                let yaw = rng_f32(&mut st) * std::f32::consts::TAU;
                let pick = rng_f32(&mut st);
                if clear_of(x, z) {
                    if pick < 0.16 {
                        // Slice 2.1: the KayKit bushes read as
                        // vivid-green gumdrops (smooth untextured
                        // blobs), so the bush slots now grow the
                        // Synty fern (its real frond texture was
                        // restored in 2.1) and leaf litter instead.
                        let s = 0.55 + rng_f32(&mut st) * 0.3;
                        push2(FERN_GLB, [80, 130, 66], [x, z], s, yaw);
                    } else if pick < 0.30 {
                        let s = 2.2 + rng_f32(&mut st) * 0.9;
                        push2(UNDERGROWTH_GLB, [84, 126, 62], [x, z], s, yaw);
                    } else if pick < 0.48 {
                        if rng_f32(&mut st) < 0.5 {
                            let s = 1.2 + rng_f32(&mut st) * 0.5;
                            push2(KK_GRASS1_GLB, [86, 128, 64], [x, z], s, yaw);
                        } else {
                            let s = 0.8 + rng_f32(&mut st) * 0.35;
                            push2(KK_GRASS2_GLB, [90, 132, 66], [x, z], s, yaw);
                        }
                    } else if pick < 0.60 {
                        let s = 0.9 + rng_f32(&mut st) * 0.4;
                        push2(FERN_GLB, [80, 130, 66], [x, z], s, yaw);
                    } else if pick < 0.70 {
                        let s = 2.6 + rng_f32(&mut st) * 1.0;
                        push2(UNDERGROWTH_GLB, [84, 126, 62], [x, z], s, yaw);
                    } else if pick < 0.78 {
                        let s = 1.2 + rng_f32(&mut st) * 0.4;
                        if rng_f32(&mut st) < 0.5 {
                            push2(UR_FLOWERS_RED_GLB, [196, 110, 100], [x, z], s, yaw);
                        } else {
                            push2(UR_FLOWERS_YELLOW_GLB, [210, 180, 90], [x, z], s, yaw);
                        }
                    } else if pick < 0.86 {
                        if rng_f32(&mut st) < 0.5 {
                            let s = 0.6 + rng_f32(&mut st) * 0.35;
                            push2(MUSHROOM_GROUP_GLB, [196, 120, 90], [x, z], s, yaw);
                        } else {
                            let s = 1.5 + rng_f32(&mut st) * 0.6;
                            push2(UR_MUSHROOM_GLB, [200, 130, 96], [x, z], s, yaw);
                        }
                    } else if pick < 0.93 {
                        let s = 2.4 + rng_f32(&mut st) * 1.0;
                        push2(PEBBLES_GLB, [140, 134, 120], [x, z], s, yaw);
                    } else {
                        let s = 0.6 + rng_f32(&mut st) * 0.35;
                        push2(MOSS_GLB, [96, 128, 70], [x, z], s, yaw);
                    }
                }
            }
            cz += dcell;
        }
        cx += dcell;
    }
    // The feature pass: one larger dressing piece per few cells.
    let mut fx = -half + cell * 0.5;
    let mut feat = 0usize;
    while fx < half {
        let mut fz = -half + cell * 0.5;
        while fz < half {
            if rng_f32(&mut st) < 0.16 {
                let x = fx + (rng_f32(&mut st) - 0.5) * 9.0;
                let z = fz + (rng_f32(&mut st) - 0.5) * 9.0;
                let yaw = rng_f32(&mut st) * std::f32::consts::TAU;
                if clear_of(x, z) {
                    match feat % 5 {
                        0 => {
                            let s = 1.0 + rng_f32(&mut st) * 0.3;
                            push2(ROOTS_GLB, [110, 88, 58], [x, z], s, yaw);
                        }
                        1 => {
                            let s = 0.75 + rng_f32(&mut st) * 0.25;
                            push2(LOG2_GLB, [120, 96, 62], [x, z], s, yaw);
                        }
                        2 => {
                            let s = 1.0 + rng_f32(&mut st) * 0.3;
                            push2(UR_STUMP_GLB, [116, 94, 62], [x, z], s, yaw);
                        }
                        3 => {
                            let s = 2.2 + rng_f32(&mut st) * 0.8;
                            push2(KK_ROCK3_GLB, [128, 122, 110], [x, z], s, yaw);
                        }
                        _ => {
                            let s = 2.4 + rng_f32(&mut st) * 0.8;
                            push2(KK_ROCK1_GLB, [132, 126, 114], [x, z], s, yaw);
                        }
                    }
                    feat += 1;
                }
            }
            fz += cell;
        }
        fx += cell;
    }
    // Slice 2, the map edge: a dense tree line on a square ring
    // just past the play square, plus rocky outcrops, so the
    // world ends in forest, not in a green void. Out of the
    // player's reach — non-solid silhouettes only.
    for side in 0..4 {
        let mut t = -half + 5.5;
        while t < half {
            let off = 128.0 + rng_f32(&mut st) * 12.0;
            let jit = (rng_f32(&mut st) - 0.5) * 5.0;
            let pos = match side {
                0 => [t + jit, -off],
                1 => [t + jit, off],
                2 => [-off, t + jit],
                _ => [off, t + jit],
            };
            let yaw = rng_f32(&mut st) * std::f32::consts::TAU;
            match (t as i32).rem_euclid(6) {
                0 => {
                    let s = 1.3 + rng_f32(&mut st) * 0.4;
                    push2(RB_PINE_GLB, [52, 96, 50], pos, s, yaw);
                }
                1 => {
                    let s = 0.65 + rng_f32(&mut st) * 0.25;
                    push2(TREE_LARGE2_GLB, [58, 104, 52], pos, s, yaw);
                }
                2 => {
                    let s = 3.6 + rng_f32(&mut st) * 1.4;
                    push2(KK_TREE1_GLB, [62, 108, 54], pos, s, yaw);
                }
                3 => {
                    let s = 1.4 + rng_f32(&mut st) * 0.4;
                    push2(RB_SPRUCE_GLB, [54, 100, 52], pos, s, yaw);
                }
                4 => {
                    let s = 0.7 + rng_f32(&mut st) * 0.25;
                    push2(TREE_LARGE2_GLB, [66, 116, 56], pos, s, yaw);
                }
                _ => {
                    let s = 2.0 + rng_f32(&mut st) * 0.7;
                    push2(RB_OAK_GLB, [60, 106, 54], pos, s, yaw);
                }
            }
            t += 11.0;
        }
    }
    for k in 0..8 {
        // On the square, like the tree ring (a circle would cut
        // the play square's corners).
        let off = 133.0 + rng_f32(&mut st) * 8.0;
        let along = -60.0 + (k % 4) as f32 * 40.0 + (rng_f32(&mut st) - 0.5) * 10.0;
        let pos = match k % 4 {
            0 => [along, -off],
            1 => [along, off],
            2 => [-off, along],
            _ => [off, along],
        };
        let yaw = rng_f32(&mut st) * std::f32::consts::TAU;
        let s = 1.5 + rng_f32(&mut st) * 0.6;
        push2(CLIFF2_GLB, [128, 118, 104], pos, s, yaw);
    }
    // Slice 2.1, ground-cover clusters: tight groups of small
    // dressing along the spawn -> hub approaches and in open
    // mid-field cells, so the 15-40 m band reads as forest floor
    // instead of empty lawn. Appended last on purpose: the pass
    // consumes the rng stream after every earlier pass, so no
    // slice-1/2 placement moves. Same clearances as the detail
    // pass (hub aprons stay clear past the 15 m the tests pin,
    // the dirt path itself stays walkable — clusters sit beside
    // it, never on it).
    let cluster = |st: &mut u32, cx: f32, cz: f32, out: &mut Vec<ScatterDef>| {
        let n = 4 + (rng_f32(st) * 3.0) as usize;
        for _ in 0..n {
            let a = rng_f32(st) * std::f32::consts::TAU;
            let r = rng_f32(st) * 2.4;
            let (x, z) = (cx + a.cos() * r, cz + a.sin() * r);
            if !clear_of(x, z) {
                continue;
            }
            let yaw = rng_f32(st) * std::f32::consts::TAU;
            let pick = rng_f32(st);
            let mut emit = |glb: &str, color: [u32; 3], scale: f32| {
                out.push(ScatterDef {
                    glb: glb.into(),
                    fallback: "sphere".into(),
                    color,
                    pos: [x, z],
                    scale,
                    yaw,
                    radius: 0.0,
                    height: 1.0,
                    solid: false,
                    occludes: false,
                });
            };
            if pick < 0.22 {
                let s = 0.5 + rng_f32(st) * 0.3;
                emit(FERN_GLB, [80, 130, 66], s);
            } else if pick < 0.44 {
                if rng_f32(st) < 0.5 {
                    let s = 1.2 + rng_f32(st) * 0.5;
                    emit(KK_GRASS1_GLB, [86, 128, 64], s);
                } else {
                    let s = 0.8 + rng_f32(st) * 0.35;
                    emit(KK_GRASS2_GLB, [90, 132, 66], s);
                }
            } else if pick < 0.60 {
                let s = 2.0 + rng_f32(st) * 0.9;
                emit(UNDERGROWTH_GLB, [84, 126, 62], s);
            } else if pick < 0.72 {
                let s = 2.2 + rng_f32(st) * 1.0;
                emit(UR_GRASS_GLB, [88, 130, 64], s);
            } else if pick < 0.82 {
                let s = 1.2 + rng_f32(st) * 0.4;
                if rng_f32(st) < 0.5 {
                    emit(UR_FLOWERS_RED_GLB, [196, 110, 100], s);
                } else {
                    emit(UR_FLOWERS_YELLOW_GLB, [210, 180, 90], s);
                }
            } else if pick < 0.91 {
                let s = 1.8 + rng_f32(st) * 0.8;
                emit(PEBBLES_GLB, [140, 134, 120], s);
            } else {
                let s = 1.1 + rng_f32(st) * 0.6;
                emit(KK_ROCK3_GLB, [128, 122, 110], s);
            }
        }
    };
    let spawn = [0.0f32, 102.0f32];
    for h in hubs {
        let (dx, dz) = (h.pos[0] - spawn[0], h.pos[1] - spawn[1]);
        let dist = (dx * dx + dz * dz).sqrt();
        if dist < 40.0 {
            continue;
        }
        let (ux, uz) = (dx / dist, dz / dist);
        let (px, pz) = (-uz, ux);
        let mut d = 20.0f32;
        while d < dist - 18.0 {
            if rng_f32(&mut st) < 0.5 {
                let side = (rng_f32(&mut st) - 0.5) * 9.0;
                let (cx, cz) = (spawn[0] + ux * d + px * side, spawn[1] + uz * d + pz * side);
                if clear_of(cx, cz) {
                    cluster(&mut st, cx, cz, &mut out);
                }
            }
            d += 11.0;
        }
    }
    let mut mx = -half + cell * 0.5;
    while mx < half {
        let mut mz = -half + cell * 0.5;
        while mz < half {
            let near_hub = hubs.iter().any(|h| {
                let (dx, dz) = (mx - h.pos[0], mz - h.pos[1]);
                dx * dx + dz * dz < 26.0 * 26.0
            });
            if !near_hub && rng_f32(&mut st) < 0.13 {
                let x = mx + (rng_f32(&mut st) - 0.5) * 9.0;
                let z = mz + (rng_f32(&mut st) - 0.5) * 9.0;
                if clear_of(x, z) {
                    cluster(&mut st, x, z, &mut out);
                }
            }
            mz += cell;
        }
        mx += cell;
    }
    out
}

// GAME: the whole spec. Every field has a default, unknown keys are an error.

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ForestFpsSpec {
    pub id: String,
    pub title: String,
    pub seed: u32,
    pub balance: Balance,
    pub weapons: Vec<WeaponDef>,
    pub roles: Vec<RoleDef>,
    pub hubs: Vec<HubDef>,
    /// The forest layout. The default grows from `seed`; a world
    /// JSON may ship the grown list verbatim (the fixture does).
    #[serde(default = "default_scatter_field")]
    pub scatter: Vec<ScatterDef>,
    /// Music and sound cues for the page. Passed through; slice 1 is silent.
    pub audio: Option<Value>,
}

fn default_scatter_field() -> Vec<ScatterDef> {
    default_scatter(7, &default_hubs())
}

impl Default for ForestFpsSpec {
    fn default() -> Self {
        let hubs = default_hubs();
        Self {
            id: GAME_ID.into(),
            title: "Forest FPS".into(),
            seed: 7,
            balance: Balance::default(),
            weapons: default_weapons(),
            roles: default_roles(),
            scatter: default_scatter(7, &hubs),
            hubs,
            audio: Some(json!({"enabled": false})),
        }
    }
}

impl ForestFpsSpec {
    pub fn from_value(v: &Value) -> Result<Self, String> {
        let spec: Self =
            serde_json::from_value(v.clone()).map_err(|e| format!("forest_fps spec: {e}"))?;
        spec.validate()?;
        Ok(spec)
    }

    pub fn validate(&self) -> Result<(), String> {
        let b = &self.balance;
        if b.play_half < 60.0 || b.player_hp <= 0.0 {
            return Err("forest_fps: bad balance (play_half / player_hp)".into());
        }
        if self.weapons.len() != 3 {
            return Err(format!(
                "forest_fps: slice 1 ships exactly 3 weapons, got {}",
                self.weapons.len()
            ));
        }
        let rockets = self.weapons.iter().filter(|w| w.kind == "rocket").count();
        if rockets != 1 {
            return Err("forest_fps: exactly one weapon must be the rocket launcher".into());
        }
        for (i, w) in self.weapons.iter().enumerate() {
            if w.glb.is_empty() || w.mag == 0 || w.damage <= 0.0 || w.interval <= 0.0 {
                return Err(format!("forest_fps: weapons[{i}] is incomplete"));
            }
            if w.kind != "hitscan" && w.kind != "rocket" {
                return Err(format!("forest_fps: weapons[{i}] kind {:?}", w.kind));
            }
        }
        if self.roles.len() != 3 {
            return Err(format!(
                "forest_fps: exactly 3 enemy roles, got {}",
                self.roles.len()
            ));
        }
        for (i, r) in self.roles.iter().enumerate() {
            if r.glb.is_empty() || r.hp <= 0.0 || r.speed <= 0.0 {
                return Err(format!("forest_fps: roles[{i}] is incomplete"));
            }
        }
        if self.hubs.len() != 5 {
            return Err(format!(
                "forest_fps: exactly 5 hubs, got {}",
                self.hubs.len()
            ));
        }
        for (i, h) in self.hubs.iter().enumerate() {
            if h.pos[0].abs() > b.play_half || h.pos[1].abs() > b.play_half {
                return Err(format!("forest_fps: hubs[{i}] sits outside the map"));
            }
            if h.wave.iter().sum::<u32>() == 0 {
                return Err(format!("forest_fps: hubs[{i}] has an empty wave"));
            }
        }
        if self.scatter.len() < 40 {
            return Err(format!(
                "forest_fps: the forest is too sparse ({} pieces)",
                self.scatter.len()
            ));
        }
        Ok(())
    }
}

/// What the kit keeps on the device between visits (the page's
/// `page.save` store): captured hubs, the checkpoint state and
/// the run record. Mid-fight state is not kept — a reload resumes
/// at the last captured hub, the checkpoint rule.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Save {
    v: u32,
    captured: Vec<bool>,
    hp: f32,
    weapon: usize,
    ammo: Vec<u32>,
    pos: [f32; 2],
    clears: u32,
    best_secs: Option<f32>,
}

impl Default for Save {
    fn default() -> Self {
        Self {
            v: 1,
            captured: Vec::new(),
            hp: 0.0,
            weapon: 0,
            ammo: Vec::new(),
            pos: [0.0, 102.0],
            clears: 0,
            best_secs: None,
        }
    }
}

// ------------------------------------------------------------- runtime ----

#[derive(Clone, Copy, Debug, PartialEq)]
enum EState {
    /// In a hub's wave, not yet dripped onto the field.
    Pending,
    /// On the field (awake or asleep by distance).
    Live,
    /// Shot down; the corpse plays its fall, then is gone.
    Dead,
    Gone,
}

#[derive(Debug)]
struct Enemy {
    role: usize,
    hub: Option<usize>,
    x: f32,
    z: f32,
    /// Facing (radians, the walker's yaw): toward the player
    /// while hunting, the spawn's angle while idle.
    facing: f32,
    hp: f32,
    state: EState,
    awake: bool,
    /// Walk-cycle clock, drives clip choice only.
    phase: f32,
    attack_cd: f32,
    /// Seconds the current one-shot clip (hit / attack) holds.
    anim_lock: f32,
    death_t: f32,
    clip: String,
    mixer: AnimMixer,
}

impl Enemy {
    fn new(role: usize, hub: Option<usize>, x: f32, z: f32, hp: f32) -> Self {
        let mut mixer = AnimMixer::new();
        mixer.play("idle");
        Self {
            role,
            hub,
            x,
            z,
            facing: 0.0,
            hp,
            state: EState::Pending,
            awake: false,
            phase: 0.0,
            attack_cd: 0.0,
            anim_lock: 0.0,
            death_t: 0.0,
            clip: "idle".into(),
            mixer,
        }
    }

    fn set_clip(&mut self, name: &str, fade: f32) {
        if self.clip != name {
            self.clip = name.into();
            self.mixer.cross_fade_to(name, fade);
        }
    }
}

/// One rocket in flight: a straight line from the muzzle, ended
/// by ground, wood, stone or flesh — then the splash. Shaped as a
/// self-contained part (spawn / step / explode) so a later slice
/// can lift it into `game_core` unchanged.
#[derive(Clone, Debug)]
struct Rocket {
    pos: [f32; 3],
    vel: [f32; 3],
    alive: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    /// The title beat: the camera orbits the great tree.
    Title,
    Play,
    /// HP hit zero: the down beat; a tap restarts at the checkpoint.
    Down,
    /// All five hubs captured.
    Clear,
}

#[derive(Debug)]
pub struct ForestFps {
    spec: ForestFpsSpec,
    core: Core,
    flow: GameFlow,
    doc: WorldDoc,
    phase: Phase,
    t: f32,
    /// Run clock (for the clear record).
    run_t: f32,
    // player
    pos: [f32; 2],
    yaw: f32,
    pitch: f32,
    hp: f32,
    // input
    finger: Option<(f32, f32)>,
    finger_id: Option<u32>,
    base: (f32, f32),
    keys: (f32, f32),
    look_id: Option<u32>,
    look_last: (f32, f32),
    /// A press in the look region that may still become a tap
    /// (lock-on) if it ends quickly and near its start.
    tap_cand: Option<(u32, f32, f32, f32)>, // id, x, y, t
    fire_id: Option<u32>,
    host_fire: bool,
    live_pointers: Vec<u32>,
    // weapons
    weapon: usize,
    ammo: Vec<u32>,
    fire_t: f32,
    reload_t: f32,
    switch_t: f32,
    flash_t: f32,
    hitmark_t: f32,
    hurt_t: f32,
    // lock-on
    lock: Option<usize>,
    // world state
    enemies: Vec<Enemy>,
    rockets: Vec<Rocket>,
    hub_active: Vec<bool>,
    hub_captured: Vec<bool>,
    kills: u32,
    clears: u32,
    best_secs: Option<f32>,
    /// The explosion's flash, drawn while its clock runs.
    boom: Option<([f32; 3], f32)>,
    /// Set when the persistent state changed since the last poll.
    save_dirty: bool,
    lang_ja: bool,
    size: Cell<(f32, f32)>,
}

impl ForestFps {
    pub fn new(spec: ForestFpsSpec) -> Self {
        let mut flow = GameFlow::new(spec.id.clone());
        flow.title = spec.title.clone();
        flow.tagline = String::new();
        let ammo = spec.weapons.iter().map(|w| w.mag).collect();
        let mut g = Self {
            spec,
            core: Core::default(),
            flow,
            doc: WorldDoc::default(),
            phase: Phase::Title,
            t: 0.0,
            run_t: 0.0,
            pos: [0.0, 102.0],
            yaw: std::f32::consts::PI,
            pitch: 0.0,
            hp: 100.0,
            finger: None,
            finger_id: None,
            base: (0.0, 0.0),
            keys: (0.0, 0.0),
            look_id: None,
            look_last: (0.0, 0.0),
            tap_cand: None,
            fire_id: None,
            host_fire: false,
            live_pointers: Vec::new(),
            weapon: 0,
            ammo,
            fire_t: 0.0,
            reload_t: 0.0,
            switch_t: 0.0,
            flash_t: 0.0,
            hitmark_t: 0.0,
            hurt_t: 0.0,
            lock: None,
            enemies: Vec::new(),
            rockets: Vec::new(),
            hub_active: Vec::new(),
            hub_captured: Vec::new(),
            kills: 0,
            clears: 0,
            best_secs: None,
            boom: None,
            save_dirty: false,
            lang_ja: false,
            size: Cell::new((390.0, 844.0)),
        };
        g.reset_world();
        g.hp = g.spec.balance.player_hp;
        g.build_doc();
        g
    }

    pub fn from_json(json: &str) -> Result<Self, String> {
        let value: Value =
            serde_json::from_str(json).map_err(|e| format!("forest_fps dump: {e}"))?;
        let spec = match value.get("game") {
            Some(g) => ForestFpsSpec::from_value(g)?,
            None => ForestFpsSpec::default(),
        };
        let mut g = Self::new(spec);
        if let Some(best) = value.get("best").and_then(|v| v.as_u64()) {
            g.flow.best_score = best as u32;
        }
        // The kept save, handed in as `world.save` by a page with
        // `page.save`. A corrupt blob just starts a fresh forest.
        if let Some(save) = value.get("save") {
            if let Ok(parsed) = serde_json::from_value::<Save>(save.clone()) {
                if parsed.v == 1 && parsed.captured.len() == g.spec.hubs.len() {
                    g.hub_captured = parsed.captured;
                    g.clears = parsed.clears;
                    g.best_secs = parsed.best_secs;
                    if parsed.hp > 0.0 {
                        g.hp = parsed.hp.min(g.spec.balance.player_hp);
                    }
                    if parsed.weapon < g.spec.weapons.len() {
                        g.weapon = parsed.weapon;
                    }
                    for (i, a) in parsed.ammo.iter().enumerate() {
                        if i < g.ammo.len() {
                            g.ammo[i] = (*a).min(g.spec.weapons[i].mag);
                        }
                    }
                    let half = g.spec.balance.play_half - 2.0;
                    g.pos = [
                        parsed.pos[0].clamp(-half, half),
                        parsed.pos[1].clamp(-half, half),
                    ];
                    // A save that already cleared the forest opens
                    // a fresh run (the record is kept).
                    if g.hub_captured.iter().all(|c| *c) {
                        g.hub_captured = vec![false; g.spec.hubs.len()];
                        g.hp = g.spec.balance.player_hp;
                        g.pos = [0.0, 102.0];
                    }
                    g.reset_world();
                    g.build_doc();
                }
            }
        }
        Ok(g)
    }

    /// The world file this spec ships as (the baked fixture is exactly this).
    pub fn world_value(&self) -> Value {
        let game: Value =
            serde_json::from_str(&serde_json::to_string(&self.spec).unwrap_or_default())
                .unwrap_or_default();
        json!({"version": 1, "genre": GAME_ID, "game": game})
    }

    fn tr<'a>(&self, en: &'a str, ja: &'a str) -> &'a str {
        if self.lang_ja {
            ja
        } else {
            en
        }
    }

    fn save_json_inner(&self) -> String {
        let save = Save {
            v: 1,
            captured: self.hub_captured.clone(),
            hp: self.hp,
            weapon: self.weapon,
            ammo: self.ammo.clone(),
            pos: self.pos,
            clears: self.clears,
            best_secs: self.best_secs,
        };
        serde_json::to_string(&save).unwrap_or_default()
    }

    // ------------------------------------------------------------ world ----

    /// (Re)build the enemy roster: two strays on the spawn road
    /// plus every hub's wave, all pending. Captured hubs' waves
    /// are simply never dripped.
    fn reset_world(&mut self) {
        let mut enemies = Vec::new();
        // The strays: the first frame's targets, shambling on the
        // road between spawn and hub 1 (memo: a kill inside 15 s).
        enemies.push(Enemy::new(0, None, 3.0, 84.0, self.spec.roles[0].hp));
        enemies.push(Enemy::new(0, None, -4.0, 74.0, self.spec.roles[0].hp));
        for (hi, h) in self.spec.hubs.iter().enumerate() {
            for (role, &count) in h.wave.iter().enumerate() {
                for k in 0..count {
                    // Ring the hub at 13-21 m, golden-angle spread:
                    // in the trees' shadow, never in the face.
                    let ang = (k as f32) * 2.39996 + (hi as f32) * 0.7;
                    let dist = 13.0 + ((k % 3) as f32) * 4.0;
                    let x = h.pos[0] + ang.sin() * dist;
                    let z = h.pos[1] + ang.cos() * dist;
                    enemies.push(Enemy::new(role, Some(hi), x, z, self.spec.roles[role].hp));
                }
            }
        }
        // Strays are on the field from the start.
        enemies[0].state = EState::Live;
        enemies[1].state = EState::Live;
        self.enemies = enemies;
        self.rockets.clear();
        self.hub_active = vec![false; self.spec.hubs.len()];
        if self.hub_captured.len() != self.spec.hubs.len() {
            self.hub_captured = vec![false; self.spec.hubs.len()];
        }
        self.lock = None;
        self.kills = 0;
        self.run_t = 0.0;
    }

    /// Where a respawn stands: the last captured hub, or spawn.
    fn checkpoint_pos(&self) -> [f32; 2] {
        for (i, h) in self.spec.hubs.iter().enumerate().rev() {
            if self.hub_captured[i] {
                return [h.pos[0], h.pos[1] + 10.0];
            }
        }
        [0.0, 102.0]
    }

    pub fn confirm(&mut self) {
        match self.phase {
            Phase::Title => {
                self.phase = Phase::Play;
                self.flow.enter_play();
            }
            Phase::Down => self.respawn(),
            Phase::Clear => {
                // A fresh run in the same forest; the record stays.
                self.hub_captured = vec![false; self.spec.hubs.len()];
                self.hp = self.spec.balance.player_hp;
                self.pos = [0.0, 102.0];
                self.yaw = std::f32::consts::PI;
                self.pitch = 0.0;
                self.ammo = self.spec.weapons.iter().map(|w| w.mag).collect();
                self.weapon = 0;
                self.reset_world();
                self.phase = Phase::Play;
                self.flow.enter_play();
                self.save_dirty = true;
            }
            Phase::Play => {}
        }
        self.build_doc();
    }

    pub fn show_title(&mut self) {
        self.flow.show_title();
        self.phase = Phase::Title;
    }

    fn respawn(&mut self) {
        self.hp = self.spec.balance.player_hp;
        self.pos = self.checkpoint_pos();
        self.yaw = std::f32::consts::PI;
        self.pitch = 0.0;
        self.lock = None;
        self.rockets.clear();
        // The active hub's wave resets (its dead come back); the
        // captured hubs stay captured, the memo's checkpoint rule.
        for e in self.enemies.iter_mut() {
            let reset = match e.hub {
                Some(hi) => self.hub_active[hi] && !self.hub_captured[hi],
                None => false,
            };
            if reset {
                e.state = EState::Pending;
                e.hp = self.spec.roles[e.role].hp;
                e.death_t = 0.0;
                e.set_clip("idle", 0.0);
            }
        }
        self.phase = Phase::Play;
        self.save_dirty = true;
        self.build_doc();
    }

    // ------------------------------------------------------------- sim ----

    fn eye(&self) -> [f32; 3] {
        [self.pos[0], self.spec.balance.eye_h, self.pos[1]]
    }

    fn input_dir(&self) -> (f32, f32) {
        let (w, h) = self.size.get();
        match self.finger {
            Some(f) => stick::analog(self.base, f, self.stick_radius(w, h), 0.12),
            None => {
                let (x, y) = self.keys;
                let l = x.hypot(y);
                if l > 1.0 {
                    (x / l, y / l)
                } else {
                    (x, y)
                }
            }
        }
    }

    fn stick_radius(&self, w: f32, h: f32) -> f32 {
        52.0 * hud_scale(w, h)
    }

    fn stick_rest(&self, w: f32, h: f32) -> (f32, f32) {
        let s = hud_scale(w, h);
        (74.0 * s, h - 108.0 * s)
    }

    /// Push a point out of every solid scatter circle (trees,
    /// rocks, the arch, the great tree). Shared by the player and
    /// the horde, so nothing walks through a trunk. An associated
    /// function (not a method) so callers can pass points borrowed
    /// from other fields of the kit.
    fn push_out(spec: &ForestFpsSpec, x: &mut f32, z: &mut f32, r: f32) {
        for s in spec.scatter.iter().filter(|s| s.solid) {
            let (dx, dz) = (*x - s.pos[0], *z - s.pos[1]);
            let want = s.radius + r;
            let d2 = dx * dx + dz * dz;
            if d2 < want * want && d2 > 1e-6 {
                let d = d2.sqrt();
                *x = s.pos[0] + dx / d * want;
                *z = s.pos[1] + dz / d * want;
            }
        }
        // The hub crystals are solid too.
        for h in spec.hubs.iter() {
            let (dx, dz) = (*x - h.pos[0], *z - h.pos[1]);
            let want = 0.9 + r;
            let d2 = dx * dx + dz * dz;
            if d2 < want * want && d2 > 1e-6 {
                let d = d2.sqrt();
                *x = h.pos[0] + dx / d * want;
                *z = h.pos[1] + dz / d * want;
            }
        }
    }

    /// Is the shot from the eye to (tx, tz) blocked by wood or
    /// stone? The lock's blocked test and the hitscan's occlusion
    /// share this ground-plane form.
    fn shot_blocked(&self, tx: f32, tz: f32) -> bool {
        let (x0, z0) = (self.pos[0], self.pos[1]);
        self.spec
            .scatter
            .iter()
            .filter(|s| s.occludes)
            .any(|s| segment_near_circle(x0, z0, tx, tz, s.pos[0], s.pos[1], s.radius + 0.1))
    }

    fn live_count(&self) -> usize {
        self.enemies
            .iter()
            .filter(|e| e.state == EState::Live)
            .count()
    }

    /// Drip pending enemies of active hubs onto the field while
    /// the live budget lasts.
    fn drip_spawns(&mut self) {
        let cap = self.spec.balance.active_cap;
        let mut live = self.live_count();
        for i in 0..self.enemies.len() {
            if live >= cap {
                break;
            }
            if self.enemies[i].state != EState::Pending {
                continue;
            }
            let hi = self.enemies[i].hub;
            let wanted = match hi {
                Some(h) => self.hub_active[h] && !self.hub_captured[h],
                None => true,
            };
            if wanted {
                self.enemies[i].state = EState::Live;
                live += 1;
            }
        }
    }

    fn activate_hubs(&mut self) {
        let b = self.spec.balance;
        for (hi, h) in self.spec.hubs.iter().enumerate() {
            if self.hub_active[hi] || self.hub_captured[hi] {
                continue;
            }
            let (dx, dz) = (self.pos[0] - h.pos[0], self.pos[1] - h.pos[1]);
            if dx * dx + dz * dz <= b.activation_radius * b.activation_radius {
                self.hub_active[hi] = true;
            }
        }
    }

    fn check_captures(&mut self) {
        for hi in 0..self.spec.hubs.len() {
            if !self.hub_active[hi] || self.hub_captured[hi] {
                continue;
            }
            let done = self
                .enemies
                .iter()
                .filter(|e| e.hub == Some(hi))
                .all(|e| matches!(e.state, EState::Dead | EState::Gone));
            if done {
                self.hub_captured[hi] = true;
                self.hp =
                    (self.hp + self.spec.balance.capture_heal).min(self.spec.balance.player_hp);
                self.save_dirty = true;
                if self.hub_captured.iter().all(|c| *c) {
                    self.phase = Phase::Clear;
                    self.lock = None;
                    self.clears += 1;
                    let secs = self.run_t;
                    if self.best_secs.is_none_or(|b| secs < b) {
                        self.best_secs = Some(secs);
                    }
                    self.flow.best_score = self.clears;
                    let kills = self.kills;
                    self.flow.finish(kills, 5, "ALL HUBS CLEAR");
                    self.save_dirty = true;
                }
            }
        }
    }

    /// Damage one enemy; death clears the lock and counts the kill.
    fn damage_enemy(&mut self, idx: usize, dmg: f32) {
        if idx >= self.enemies.len() {
            return;
        }
        let e = &mut self.enemies[idx];
        if e.state != EState::Live {
            return;
        }
        e.hp -= dmg;
        self.hitmark_t = 0.09;
        if e.hp <= 0.0 {
            e.state = EState::Dead;
            e.death_t = 0.0;
            e.set_clip("die", 0.08);
            self.kills += 1;
            if self.lock == Some(idx) {
                self.lock = None;
            }
        } else {
            e.set_clip("hit", 0.05);
            e.anim_lock = 0.18;
        }
    }

    /// The locked target's chest point (the aim the lock sells).
    fn chest_of(&self, idx: usize) -> [f32; 3] {
        let e = &self.enemies[idx];
        let role = &self.spec.roles[e.role];
        [e.x, role.height * role.scale * 0.62, e.z]
    }

    /// Is the current lock still usable (alive, on the field)?
    fn lock_valid(&self) -> Option<usize> {
        let i = self.lock?;
        let e = self.enemies.get(i)?;
        if e.state == EState::Live {
            Some(i)
        } else {
            None
        }
    }

    /// The lock's blocked state, for the marker's colour: a tree
    /// or rock between the eye and the chest, or out of range.
    fn lock_blocked(&self, idx: usize) -> bool {
        let chest = self.chest_of(idx);
        let eye = self.eye();
        let (dx, dz) = (chest[0] - eye[0], chest[2] - eye[2]);
        if (dx * dx + dz * dz).sqrt() > self.spec.weapons[self.weapon].range {
            return true;
        }
        self.shot_blocked(chest[0], chest[2])
    }
}

impl ForestFps {
    /// One fixed step while playing (the `Kit` step).
    fn step_play(&mut self, dt: f32) {
        let b = self.spec.balance;
        self.run_t += dt;
        self.flash_t = (self.flash_t - dt).max(0.0);
        self.fire_t = (self.fire_t - dt).max(0.0);
        self.hitmark_t = (self.hitmark_t - dt).max(0.0);
        self.hurt_t = (self.hurt_t - dt).max(0.0);
        self.switch_t = (self.switch_t - dt).max(0.0);
        if let Some((_, t)) = &mut self.boom {
            *t -= dt;
            if *t <= 0.0 {
                self.boom = None;
            }
        }
        if self.reload_t > 0.0 {
            self.reload_t -= dt;
            if self.reload_t <= 0.0 {
                self.reload_t = 0.0;
                self.ammo[self.weapon] = self.spec.weapons[self.weapon].mag;
            }
        }
        // Movement: the stick's screen vector on the camera's
        // ground plane (the spike's basis). A stick pushed to its
        // edge dashes — the wide map's travel gear, no new button.
        let dir = self.input_dir();
        let mag = (dir.0 * dir.0 + dir.1 * dir.1).sqrt();
        let (sy, cy) = (self.yaw.sin(), self.yaw.cos());
        let wish = (-cy * dir.0 - sy * dir.1, sy * dir.0 - cy * dir.1);
        let wl = (wish.0 * wish.0 + wish.1 * wish.1).sqrt();
        if wl > 1e-4 {
            let speed = if mag > b.dash_threshold {
                b.dash_speed
            } else {
                b.walk_speed
            };
            let step = speed * dt / wl.max(1.0);
            self.pos[0] += wish.0 * step;
            self.pos[1] += wish.1 * step;
        }
        let m = b.play_half - b.player_radius;
        let (mut nx, mut nz) = (self.pos[0].clamp(-m, m), self.pos[1].clamp(-m, m));
        Self::push_out(&self.spec, &mut nx, &mut nz, b.player_radius);
        self.pos = [nx, nz];
        // Hubs wake as the player closes in; their waves drip out
        // under the live cap.
        self.activate_hubs();
        self.drip_spawns();
        // Fire while the trigger is held.
        let held = self.fire_id.is_some() || self.host_fire;
        if held && self.fire_t <= 0.0 && self.reload_t <= 0.0 && self.switch_t <= 0.0 {
            if self.ammo[self.weapon] == 0 {
                self.start_reload();
            } else {
                self.fire_weapon();
            }
        }
        self.step_rockets(dt);
        self.step_enemies(dt);
        // The lock dies with its target (damage_enemy clears it
        // too; this catches every other path).
        if self.lock.is_some() && self.lock_valid().is_none() {
            self.lock = None;
        }
        self.check_captures();
        if self.hp <= 0.0 && self.phase == Phase::Play {
            self.phase = Phase::Down;
            self.lock = None;
        }
    }

    fn start_reload(&mut self) {
        let w = &self.spec.weapons[self.weapon];
        if self.ammo[self.weapon] < w.mag && self.reload_t <= 0.0 {
            self.reload_t = w.reload_secs;
        }
    }

    fn switch_weapon(&mut self, idx: usize) {
        if idx >= self.spec.weapons.len() || idx == self.weapon {
            return;
        }
        self.weapon = idx;
        self.switch_t = self.spec.balance.switch_secs;
        self.reload_t = 0.0;
        self.save_dirty = true;
    }

    /// The muzzle point and the shot direction for the current
    /// aim: the lock's chest when locked, the eye's centre ray
    /// otherwise.
    fn aim(&self) -> ([f32; 3], [f32; 3]) {
        let eye = self.eye();
        if let Some(i) = self.lock_valid() {
            let chest = self.chest_of(i);
            let d = [chest[0] - eye[0], chest[1] - eye[1], chest[2] - eye[2]];
            let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-5);
            return (eye, [d[0] / l, d[1] / l, d[2] / l]);
        }
        (eye, look_dir(self.yaw, self.pitch))
    }

    /// One trigger pull of the current weapon.
    fn fire_weapon(&mut self) {
        let wi = self.weapon;
        let w = self.spec.weapons[wi].clone();
        self.ammo[wi] -= 1;
        self.fire_t = w.interval;
        self.flash_t = 0.06;
        let (eye, dir) = self.aim();
        if w.kind == "rocket" {
            // The rocket leaves from just under the eye, along the
            // aim — a visible traveller, not a ray.
            let origin = [
                eye[0] + dir[0] * 0.7,
                eye[1] - 0.12 + dir[1] * 0.7,
                eye[2] + dir[2] * 0.7,
            ];
            self.rockets.push(Rocket {
                pos: origin,
                vel: [
                    dir[0] * w.rocket_speed,
                    dir[1] * w.rocket_speed,
                    dir[2] * w.rocket_speed,
                ],
                alive: true,
            });
        } else {
            self.fire_hitscan(&w, eye, dir);
        }
        if self.ammo[wi] == 0 {
            self.start_reload();
        }
    }

    /// The spike's shot, with the forest's round occluders: the
    /// nearest capsule on the ray takes the hit unless wood or
    /// stone is nearer — then the tree eats it.
    fn fire_hitscan(&mut self, w: &WeaponDef, eye: [f32; 3], dir: [f32; 3]) {
        let mut best: Option<(usize, f32)> = None;
        for (i, e) in self.enemies.iter().enumerate() {
            if e.state != EState::Live {
                continue;
            }
            let role = &self.spec.roles[e.role];
            let center = [e.x, role.height * role.scale * 0.5, e.z];
            if let Some(t) = ray_hit_t(
                eye,
                dir,
                center,
                role.hurt_radius * role.scale,
                role.height * role.scale * 0.5,
                w.range,
            ) {
                if best.is_none_or(|(_, old)| t < old) {
                    best = Some((i, t));
                }
            }
        }
        let mut occ_t = f32::INFINITY;
        for s in self.spec.scatter.iter().filter(|s| s.occludes) {
            if let Some(t) = ray_cylinder_t(eye, dir, s.pos[0], s.pos[1], s.radius + 0.1, s.height)
            {
                if t < occ_t {
                    occ_t = t;
                }
            }
        }
        if let Some((i, t)) = best {
            if t < occ_t {
                self.damage_enemy(i, w.damage);
            }
        }
    }

    /// Rockets travel, then burst: ground, a solid prop, or a
    /// body ends the flight; the splash falls off to
    /// `splash_min_frac` at the rim.
    fn step_rockets(&mut self, dt: f32) {
        let wi = self
            .spec
            .weapons
            .iter()
            .position(|w| w.kind == "rocket")
            .unwrap_or(self.weapon);
        let w = self.spec.weapons[wi].clone();
        // Flight first, bursts second: `explode` needs the whole
        // kit, which the flight loop cannot lend it mid-iteration.
        let mut bursts: Vec<[f32; 3]> = Vec::new();
        for r in self.rockets.iter_mut() {
            if !r.alive {
                continue;
            }
            r.pos[0] += r.vel[0] * dt;
            r.pos[1] += r.vel[1] * dt;
            r.pos[2] += r.vel[2] * dt;
            let mut boom = r.pos[1] <= 0.05;
            if !boom {
                for s in self.spec.scatter.iter().filter(|s| s.solid) {
                    let (dx, dz) = (r.pos[0] - s.pos[0], r.pos[2] - s.pos[1]);
                    if dx * dx + dz * dz < s.radius * s.radius && r.pos[1] < s.height {
                        boom = true;
                        break;
                    }
                }
            }
            if !boom {
                for e in self.enemies.iter().filter(|e| e.state == EState::Live) {
                    let role = &self.spec.roles[e.role];
                    let (dx, dz) = (r.pos[0] - e.x, r.pos[2] - e.z);
                    let rr = role.hurt_radius * role.scale + 0.3;
                    if dx * dx + dz * dz < rr * rr && r.pos[1] < role.height * role.scale + 0.3 {
                        boom = true;
                        break;
                    }
                }
            }
            if boom {
                r.alive = false;
                bursts.push(r.pos);
            }
        }
        self.rockets.retain(|r| r.alive);
        for at in bursts {
            self.explode(at, &w);
        }
    }

    fn explode(&mut self, at: [f32; 3], w: &WeaponDef) {
        self.boom = Some((at, 0.22));
        let radius = w.splash_radius;
        let mut hits: Vec<(usize, f32)> = Vec::new();
        for (i, e) in self.enemies.iter().enumerate() {
            if e.state != EState::Live {
                continue;
            }
            let (dx, dz) = (e.x - at[0], e.z - at[2]);
            let d = (dx * dx + dz * dz).sqrt();
            if d <= radius + self.spec.roles[e.role].hurt_radius {
                let frac = 1.0 - (1.0 - w.splash_min_frac) * (d / radius).min(1.0);
                hits.push((i, w.damage * frac));
            }
        }
        for (i, dmg) in hits {
            self.damage_enemy(i, dmg);
        }
    }

    fn step_enemies(&mut self, dt: f32) {
        let b = self.spec.balance;
        let (px, pz) = (self.pos[0], self.pos[1]);
        // Separation first (positions only), so the horde reads as
        // bodies, not a stack.
        let n = self.enemies.len();
        for i in 0..n {
            if self.enemies[i].state != EState::Live {
                continue;
            }
            for j in (i + 1)..n {
                if self.enemies[j].state != EState::Live {
                    continue;
                }
                let (dx, dz) = (
                    self.enemies[j].x - self.enemies[i].x,
                    self.enemies[j].z - self.enemies[i].z,
                );
                let d2 = dx * dx + dz * dz;
                if d2 < 0.81 && d2 > 1e-6 {
                    let d = d2.sqrt();
                    let push = (0.9 - d) * 0.5;
                    let (ux, uz) = (dx / d, dz / d);
                    self.enemies[i].x -= ux * push;
                    self.enemies[i].z -= uz * push;
                    self.enemies[j].x += ux * push;
                    self.enemies[j].z += uz * push;
                }
            }
        }
        for i in 0..n {
            // The per-enemy work runs in a block: the collision
            // pass after it needs the spec whole, which a live
            // &mut enemy would block. The block yields the new
            // position of a hunter that moved this tick.
            let moved: Option<(f32, f32, f32)> = {
                let e = &mut self.enemies[i];
                match e.state {
                    EState::Dead => {
                        e.death_t += dt;
                        e.mixer.update(dt);
                        if e.death_t > 4.0 {
                            e.state = EState::Gone;
                        }
                        None
                    }
                    EState::Live => {
                        let (speed, damage, attack_secs, hurt_r, is_runner) = {
                            let r = &self.spec.roles[e.role];
                            (
                                r.speed,
                                r.damage,
                                r.attack_secs,
                                r.hurt_radius,
                                r.id == "runner",
                            )
                        };
                        let (dx, dz) = (px - e.x, pz - e.z);
                        let dist = (dx * dx + dz * dz).sqrt();
                        // Wake / sleep hysteresis (the memo's
                        // budget): inside 60 m they hunt; beyond
                        // 90 m they freeze mid-pose.
                        if e.awake && dist > b.sleep_radius {
                            e.awake = false;
                        } else if !e.awake && dist < b.wake_radius {
                            e.awake = true;
                        }
                        e.attack_cd = (e.attack_cd - dt).max(0.0);
                        e.anim_lock = (e.anim_lock - dt).max(0.0);
                        if !e.awake {
                            e.set_clip("idle", 0.2);
                            e.mixer.update(dt);
                            None
                        } else {
                            e.facing = dx.atan2(dz);
                            if dist > b.grab_range {
                                e.x += dx / dist.max(1e-4) * speed * dt;
                                e.z += dz / dist.max(1e-4) * speed * dt;
                                e.phase += dt * speed * 2.6;
                                if e.anim_lock <= 0.0 {
                                    e.set_clip(if is_runner { "run" } else { "walk" }, 0.12);
                                }
                            } else {
                                if e.anim_lock <= 0.0 {
                                    e.set_clip("attack", 0.1);
                                }
                                if e.attack_cd <= 0.0 {
                                    e.attack_cd = attack_secs;
                                    e.anim_lock = 0.45;
                                    // The grab lands.
                                    self.hp -= damage;
                                    self.hurt_t = 0.35;
                                }
                            }
                            e.mixer.update(dt);
                            Some((e.x, e.z, hurt_r))
                        }
                    }
                    _ => None,
                }
            };
            if let Some((mut ex, mut ez, hr)) = moved {
                Self::push_out(&self.spec, &mut ex, &mut ez, hr);
                self.enemies[i].x = ex;
                self.enemies[i].z = ez;
            }
        }
    }

    // ------------------------------------------------------------ input ----

    fn cam_view(&self) -> View {
        if self.phase == Phase::Title {
            // The attract orbit: a slow circle over the great tree.
            let a = self.t * 0.07;
            let eye = [a.sin() * 30.0, 10.0, -5.0 + a.cos() * 30.0];
            return View {
                eye,
                target: [0.0, 6.0, -5.0],
                fov: 55.0,
            };
        }
        let eye = self.eye();
        let dir = look_dir(self.yaw, self.pitch);
        View {
            eye,
            target: [
                eye[0] + dir[0] * 8.0,
                eye[1] + dir[1] * 8.0,
                eye[2] + dir[2] * 8.0,
            ],
            fov: self.spec.balance.fov,
        }
    }

    /// A tap (pointer() path): the title and the down beat take
    /// any tap; in play the tap is the touch stream's business
    /// (it must first prove it is not a drag), so this claims the
    /// press and lets `touch` decide on release.
    fn pointer_tap(&mut self, _x: f32, _y: f32, _w: u32, _h: u32) -> bool {
        match self.phase {
            Phase::Title | Phase::Down => {
                self.confirm();
                true
            }
            Phase::Clear => {
                self.confirm();
                true
            }
            Phase::Play => true,
        }
    }

    /// The tap that ended quickly in the look region: weapon
    /// chips first, then lock-on selection, then empty space
    /// (which clears the lock).
    fn handle_tap(&mut self, x: f32, y: f32, w: f32, h: f32) {
        if self.phase != Phase::Play {
            return;
        }
        // Weapon chips (bottom centre).
        for (i, r) in weapon_chip_rects(w, h).iter().enumerate() {
            if in_rect(x, y, *r) {
                self.switch_weapon(i);
                return;
            }
        }
        // The reload chip (left of the FIRE disc).
        if in_rect(x, y, reload_rect(w, h)) {
            self.start_reload();
            return;
        }
        // Lock-on: the nearest enemy chest within the pick radius.
        let view = self.cam_view();
        let s = hud_scale(w, h);
        let pick = self.spec.balance.lock_pick_px * s;
        let mut best: Option<(usize, f32)> = None;
        for (i, e) in self.enemies.iter().enumerate() {
            if e.state != EState::Live {
                continue;
            }
            let chest = self.chest_of(i);
            let eye = self.eye();
            let (dx, dz) = (chest[0] - eye[0], chest[2] - eye[2]);
            if (dx * dx + dz * dz).sqrt() > self.spec.balance.lock_range {
                continue;
            }
            if let Some((px, py)) = view.project(chest, w, h) {
                let d = ((px - x) * (px - x) + (py - y) * (py - y)).sqrt();
                if d <= pick && best.is_none_or(|(_, old)| d < old) {
                    best = Some((i, d));
                }
            }
        }
        self.lock = best.map(|(i, _)| i);
    }

    fn touch_ev(&mut self, ev: PointerEvent, w: f32, h: f32, t: f32) {
        let b = self.spec.balance;
        match ev.phase {
            PointerPhase::Begin => {
                if self.live_pointers.contains(&ev.id) {
                    return;
                }
                self.live_pointers.push(ev.id);
                if self.phase != Phase::Play {
                    return;
                }
                let (fc, fr) = fire_layout(w, h);
                let d_fire = ((ev.x - fc.0).powi(2) + (ev.y - fc.1).powi(2)).sqrt();
                if d_fire <= fr * 1.35 {
                    if self.fire_id.is_none() {
                        self.fire_id = Some(ev.id);
                    }
                } else if ev.x < w * 0.5 && self.finger_id.is_none() {
                    self.finger_id = Some(ev.id);
                    self.finger = Some((ev.x, ev.y));
                    self.base = stick::land(
                        ev.x,
                        ev.y,
                        self.stick_radius(w, h),
                        4.0 * hud_scale(w, h),
                        w,
                        h,
                    );
                } else if self.look_id.is_none() {
                    self.look_id = Some(ev.id);
                    self.look_last = (ev.x, ev.y);
                    self.tap_cand = Some((ev.id, ev.x, ev.y, t));
                }
            }
            PointerPhase::Move => {
                if Some(ev.id) == self.finger_id {
                    self.finger = Some((ev.x, ev.y));
                    self.base = stick::follow(self.base, (ev.x, ev.y), self.stick_radius(w, h));
                } else if Some(ev.id) == self.look_id {
                    // A press that strays past the slop is a drag,
                    // not a tap: it joins the look from here.
                    if let Some((_, sx, sy, _)) = self.tap_cand {
                        let d = ((ev.x - sx).powi(2) + (ev.y - sy).powi(2)).sqrt();
                        if d > b.tap_slop_px {
                            self.tap_cand = None;
                            self.look_last = (sx, sy);
                        }
                    }
                    if self.tap_cand.is_none() {
                        let dx = ev.x - self.look_last.0;
                        let dy = ev.y - self.look_last.1;
                        self.look_last = (ev.x, ev.y);
                        self.yaw -= dx * b.look_sens;
                        self.pitch =
                            (self.pitch - dy * b.look_sens).clamp(b.pitch_min, b.pitch_max);
                    }
                }
            }
            PointerPhase::End | PointerPhase::Cancel => {
                self.live_pointers.retain(|&p| p != ev.id);
                if Some(ev.id) == self.finger_id {
                    self.finger = None;
                    self.finger_id = None;
                }
                if Some(ev.id) == self.fire_id {
                    self.fire_id = None;
                }
                if Some(ev.id) == self.look_id {
                    self.look_id = None;
                    if let Some((_, sx, sy, t0)) = self.tap_cand.take() {
                        let d = ((ev.x - sx).powi(2) + (ev.y - sy).powi(2)).sqrt();
                        if ev.phase == PointerPhase::End
                            && t - t0 <= b.tap_secs
                            && d <= b.tap_slop_px
                        {
                            self.handle_tap(ev.x, ev.y, w, h);
                        }
                    }
                }
            }
        }
    }
}

/// Point-in-rect, for the kit's own tap targets.
fn in_rect(x: f32, y: f32, r: [f32; 4]) -> bool {
    x >= r[0] && x <= r[0] + r[2] && y >= r[1] && y <= r[1] + r[3]
}

/// HUD scale: 1.0 at a 400 px short side (the kits' convention).
fn hud_scale(w: f32, h: f32) -> f32 {
    (w.min(h) / 400.0).max(0.8)
}

/// The FIRE disc: bottom right, where the thumb already lives.
fn fire_layout(w: f32, h: f32) -> ((f32, f32), f32) {
    let s = hud_scale(w, h);
    ((w - 84.0 * s, h - 118.0 * s), 52.0 * s)
}

/// The reload chip: a small disc left of FIRE.
fn reload_rect(w: f32, h: f32) -> [f32; 4] {
    let s = hud_scale(w, h);
    let (cx, cy) = (w - 196.0 * s, h - 118.0 * s);
    let r = 30.0 * s;
    [cx - r, cy - r, r * 2.0, r * 2.0]
}

/// The three weapon chips along the bottom centre.
fn weapon_chip_rects(w: f32, h: f32) -> Vec<[f32; 4]> {
    let s = hud_scale(w, h);
    let cw = 92.0 * s;
    let ch = 40.0 * s;
    let gap = 8.0 * s;
    let total = cw * 3.0 + gap * 2.0;
    let x0 = (w - total) * 0.5;
    let y = h - ch - 10.0 * s;
    (0..3)
        .map(|i| [x0 + (cw + gap) * i as f32, y, cw, ch])
        .collect()
}

impl ForestFps {
    /// A slow beat for the down / clear screens: corpses settle,
    /// mixers keep breathing, the world stays drawn.
    fn step_idle(&mut self, dt: f32) {
        self.flash_t = (self.flash_t - dt).max(0.0);
        if let Some((_, t)) = &mut self.boom {
            *t -= dt;
            if *t <= 0.0 {
                self.boom = None;
            }
        }
        for e in self.enemies.iter_mut() {
            if e.state == EState::Dead {
                e.death_t += dt;
                if e.death_t > 4.0 {
                    e.state = EState::Gone;
                }
            }
            e.mixer.update(dt);
        }
    }

    fn build_doc(&mut self) {
        let b = self.spec.balance;
        let mut doc = WorldDoc {
            version: 1,
            genre: Some(GAME_ID.into()),
            half: b.play_half + 6.0,
            ground: Some(false),
            // Slice 2.1 palette: the sky doubles as the fog
            // colour in the lowering, so deepening it deepens
            // the whole distance read at once; the fog band
            // starts a little later and ends a little farther
            // so the mid-field keeps its contrast while the
            // horizon still melts into forest.
            sky: Some([124, 174, 148, 255]),
            hemi_sky: Some([0.56, 0.63, 0.48]),
            hemi_ground: Some([0.26, 0.27, 0.16]),
            bloom: Some(0.35),
            vignette: Some(0.32),
            fxaa: Some(true),
            tonemap: Some(true),
            ..WorldDoc::default()
        };
        doc.fog_start = Some(55.0);
        doc.fog_end = Some(215.0);
        // The forest floor (slice 2): a dark moss underlay slab
        // past the walls, then a 20 m tile grid of real ground
        // textures (ambientCG, CC0) over the play square. Tiles
        // share a handful of GPU meshes (same shape/texture/uv
        // per class); per-tile yaw in 90-degree steps, a slow
        // sine patchiness in the tint, dirt at the hub clearings
        // and a worn feel along the spawn-to-hub lines keep the
        // tiling from reading as wallpaper.
        let side = (b.play_half + 26.0) * 2.0;
        doc.props.push(prop(
            "ground",
            "box",
            "ground",
            [0.0, -0.16, 0.0],
            [side, 0.2, side],
            [46, 66, 36],
            0.0,
            0.95,
            0.0,
        ));
        let dist_seg = |px: f32, pz: f32, a: [f32; 2], c: [f32; 2]| -> f32 {
            let (abx, abz) = (c[0] - a[0], c[1] - a[1]);
            let t = (((px - a[0]) * abx + (pz - a[1]) * abz) / (abx * abx + abz * abz).max(1.0))
                .clamp(0.0, 1.0);
            let (qx, qz) = (a[0] + abx * t, a[1] + abz * t);
            ((px - qx) * (px - qx) + (pz - qz) * (pz - qz)).sqrt()
        };
        for ti in -6..=6 {
            for tj in -6..=6 {
                let (x, z) = (ti as f32 * 20.0, tj as f32 * 20.0);
                // A small integer hash: the tile pattern is a
                // pure function of position, stable per frame.
                let h = ((ti * 73856093) ^ (tj * 19349663) ^ 0x5eed) as u32;
                let near_hub = self
                    .spec
                    .hubs
                    .iter()
                    .any(|hb| (x - hb.pos[0]).hypot(z - hb.pos[1]) < 13.0);
                let on_path = self
                    .spec
                    .hubs
                    .iter()
                    .any(|hb| dist_seg(x, z, [0.0, 102.0], hb.pos) < 4.2);
                let path_edge = self
                    .spec
                    .hubs
                    .iter()
                    .any(|hb| dist_seg(x, z, [0.0, 102.0], hb.pos) < 8.5);
                let (tex, uv): (&str, f32) = if near_hub || on_path {
                    ("assets/textures/forest_fps/ground_dirt.png", 2.0)
                } else if path_edge || h % 10 >= 7 {
                    ("assets/textures/forest_fps/ground_forest.png", 2.0)
                } else if h % 10 == 6 {
                    ("assets/textures/forest_fps/ground_grass.png", 3.0)
                } else {
                    ("assets/textures/forest_fps/ground_grass.png", 2.0)
                };
                let patch =
                    0.84 + 0.13 * (0.5 + 0.5 * (x * 0.045 + 1.7).sin() * (z * 0.038 - 0.6).cos());
                let tint = [
                    (232.0 * patch) as u32,
                    (238.0 * patch) as u32,
                    (222.0 * patch) as u32,
                ];
                let mut p = prop(
                    &format!("ground-tile-{ti}-{tj}"),
                    "box",
                    "ground_tile",
                    [x, -0.05, z],
                    [20.0, 0.1, 20.0],
                    tint,
                    0.0,
                    1.0,
                    0.0,
                );
                p.texture = Some(tex.into());
                p.uv_scale = Some([uv, uv]);
                p.yaw = ((h >> 3) % 4) as f32 * std::f32::consts::FRAC_PI_2;
                doc.props.push(p);
            }
        }
        // The backdrop: four merged tree-line strips (Synty
        // Background Trees) standing past the ground's edge, a
        // silhouette bowl the fog softens. Pure scenery.
        if glb_ready(BG_TREES_GLB) {
            for (k, (pos, yaw)) in [
                ([0.0, -168.0], 0.0),
                ([0.0, 168.0], std::f32::consts::PI),
                ([-168.0, 0.0], std::f32::consts::FRAC_PI_2),
                ([168.0, 0.0], -std::f32::consts::FRAC_PI_2),
            ]
            .iter()
            .enumerate()
            {
                let mut p = glb_prop(
                    &format!("backdrop-{k}"),
                    BG_TREES_GLB,
                    "backdrop",
                    [pos[0], 0.0, pos[1]],
                    [0.55, 0.55, 0.55],
                    [110, 140, 112],
                    0.0,
                    None,
                );
                p.yaw = *yaw;
                doc.props.push(p);
            }
        }
        // Hub clearings: a dirt disc and the crystal at its heart.
        for (hi, h) in self.spec.hubs.iter().enumerate() {
            let captured = self.hub_captured[hi];
            let active = self.hub_active[hi];
            let ring_col = if captured {
                [110, 170, 95]
            } else if active {
                [170, 140, 85]
            } else {
                [105, 88, 62]
            };
            doc.props.push(prop(
                &format!("hub-ring-{hi}"),
                "cylinder",
                "hub_ring",
                [h.pos[0], 0.02, h.pos[1]],
                [10.0, 0.05, 10.0],
                ring_col,
                0.0,
                0.95,
                0.0,
            ));
            let (tint, emissive) = if captured {
                ([150, 255, 175], 0.55)
            } else if active {
                ([215, 130, 255], 0.85)
            } else {
                ([150, 150, 165], 0.0)
            };
            if glb_ready(CRYSTAL_GLB) {
                doc.props.push(glb_prop(
                    &format!("hub-crystal-{hi}"),
                    CRYSTAL_GLB,
                    "hub_crystal",
                    [h.pos[0], 0.0, h.pos[1]],
                    [1.15, 1.15, 1.15],
                    tint,
                    emissive,
                    None,
                ));
            } else {
                doc.props.push(prop(
                    &format!("hub-crystal-{hi}"),
                    "sphere",
                    "hub_crystal",
                    [h.pos[0], 1.1, h.pos[1]],
                    [1.1, 1.5, 1.1],
                    tint,
                    emissive,
                    0.4,
                    0.0,
                ));
            }
            // Slice 2, hub dressing: a hub is a PLACE — satellite
            // shards ring the crystal, geodes and moss sit at the
            // clearing's edge, and two lantern stands carry a
            // warm glow that reads from down the path. All of it
            // is visual only (placed here, not in the spec's
            // scatter, so the clearings' sim rules never change);
            // the arrangement is a pure function of the hub index.
            // Hub 0 is the spawn's first sight: its rotation keeps
            // the grey rock dressing (geodes, pebbles) out of the
            // sector facing the spawn, so the opening frame reads
            // as the road to the crystal — a crystal shard and a
            // lantern stay near the axis as landmarks — instead of
            // opening on a rock pile at the crosshair.
            let rot = if hi == 0 { 4.9 } else { hi as f32 * 1.13 };
            let (sat_tint, sat_em) = if captured {
                ([120, 220, 150], 0.3)
            } else if active {
                ([180, 110, 220], 0.5)
            } else {
                ([130, 130, 145], 0.0)
            };
            if glb_ready(CRYSTAL_GLB) {
                for k in 0..3 {
                    let ang = rot + 0.5 + k as f32 * std::f32::consts::TAU / 3.0;
                    doc.props.push(glb_prop(
                        &format!("hub-sat-{hi}-{k}"),
                        CRYSTAL_GLB,
                        "hub_satellite",
                        [h.pos[0] + ang.cos() * 7.5, 0.0, h.pos[1] + ang.sin() * 7.5],
                        [0.55, 0.55, 0.55],
                        sat_tint,
                        sat_em,
                        None,
                    ));
                }
            }
            if glb_ready(GEODE_GLB) {
                for k in 0..2 {
                    let ang = rot + 2.2 + k as f32 * 2.6;
                    let mut p = glb_prop(
                        &format!("hub-geode-{hi}-{k}"),
                        GEODE_GLB,
                        "hub_geode",
                        [h.pos[0] + ang.cos() * 9.2, 0.0, h.pos[1] + ang.sin() * 9.2],
                        [1.05, 1.05, 1.05],
                        [205, 195, 220],
                        0.0,
                        None,
                    );
                    p.yaw = ang;
                    doc.props.push(p);
                }
            }
            if glb_ready(LANTERN_GLB) {
                let glow = if captured {
                    1.4
                } else if active {
                    1.0
                } else {
                    0.55
                };
                for k in 0..2 {
                    let ang = rot + 0.9 + k as f32 * 3.1;
                    let (lx, lz) = (h.pos[0] + ang.cos() * 5.6, h.pos[1] + ang.sin() * 5.6);
                    doc.props.push(glb_prop(
                        &format!("hub-lantern-{hi}-{k}"),
                        LANTERN_GLB,
                        "hub_lantern",
                        [lx, 0.0, lz],
                        [1.0, 1.0, 1.0],
                        [215, 205, 185],
                        0.0,
                        None,
                    ));
                    doc.props.push(prop(
                        &format!("hub-lamp-{hi}-{k}"),
                        "sphere",
                        "hub_lamp",
                        [lx, 1.12, lz],
                        [0.15, 0.15, 0.15],
                        [255, 196, 120],
                        glow,
                        0.4,
                        0.0,
                    ));
                }
            }
            for k in 0..3 {
                let ang = rot + 1.7 + k as f32 * 2.1;
                let r = 8.6 + (k % 2) as f32 * 1.8;
                let (mx, mz) = (h.pos[0] + ang.cos() * r, h.pos[1] + ang.sin() * r);
                if k % 2 == 0 && glb_ready(MOSS_GLB) {
                    doc.props.push(glb_prop(
                        &format!("hub-moss-{hi}-{k}"),
                        MOSS_GLB,
                        "hub_moss",
                        [mx, 0.0, mz],
                        [0.55, 0.55, 0.55],
                        [255, 255, 255],
                        0.0,
                        None,
                    ));
                } else if glb_ready(PEBBLES_GLB) {
                    doc.props.push(glb_prop(
                        &format!("hub-pebbles-{hi}-{k}"),
                        PEBBLES_GLB,
                        "hub_pebbles",
                        [mx, 0.0, mz],
                        [2.6, 2.6, 2.6],
                        [255, 255, 255],
                        0.0,
                        None,
                    ));
                }
            }
        }
        // The forest itself.
        for (i, s) in self.spec.scatter.iter().enumerate() {
            if glb_ready(&s.glb) {
                let mut p = glb_prop(
                    &format!("scatter-{i}"),
                    &s.glb,
                    "scatter",
                    [s.pos[0], 0.0, s.pos[1]],
                    [s.scale; 3],
                    [255, 255, 255],
                    0.0,
                    None,
                );
                p.yaw = s.yaw;
                doc.props.push(p);
            } else {
                // The primitive stand-in (the kits' honesty: a
                // blob for a tree, a lump for a rock — never an
                // invisible wall).
                let (model, pos, scale) = match s.fallback.as_str() {
                    "cylinder" => (
                        "cylinder",
                        [s.pos[0], s.height * s.scale * 0.5, s.pos[1]],
                        [
                            s.radius * 2.0 * s.scale,
                            s.height * s.scale,
                            s.radius * 2.0 * s.scale,
                        ],
                    ),
                    "box" => (
                        "box",
                        [s.pos[0], s.height * s.scale * 0.32, s.pos[1]],
                        [
                            s.radius * 2.2 * s.scale,
                            s.height * s.scale * 0.64,
                            s.radius * 2.2 * s.scale,
                        ],
                    ),
                    _ => (
                        "sphere",
                        [s.pos[0], s.height * s.scale * 0.52, s.pos[1]],
                        [
                            s.radius * 5.0 * s.scale,
                            s.height * s.scale * 0.7,
                            s.radius * 5.0 * s.scale,
                        ],
                    ),
                };
                let mut p = prop(
                    &format!("scatter-{i}"),
                    model,
                    "scatter",
                    pos,
                    scale,
                    s.color,
                    0.0,
                    0.9,
                    0.0,
                );
                p.yaw = s.yaw;
                doc.props.push(p);
            }
        }
        // The horde.
        for (i, e) in self.enemies.iter().enumerate() {
            if !matches!(e.state, EState::Live | EState::Dead) {
                continue;
            }
            let role = &self.spec.roles[e.role];
            let mut w = WorldWalker {
                id: format!("walker:e{i}"),
                name: format!("enemy-{i}"),
                position: [e.x, 0.0, e.z],
                yaw: e.facing,
                gltf: glb_ready(&role.glb).then(|| role.glb.clone()),
                ..WorldWalker::default()
            };
            e.mixer.apply(&mut w);
            w.anim_blend = 1.0;
            w.scale = Some([role.scale; 3]);
            w.color = Some(role.tint);
            doc.walkers.push(w);
        }
        // The lock ring under the selected target.
        if let Some(i) = self.lock_valid() {
            let e = &self.enemies[i];
            let col = if self.lock_blocked(i) {
                [255, 90, 70]
            } else {
                [255, 200, 80]
            };
            doc.props.push(prop(
                "lock-ring",
                "cylinder",
                "lock_ring",
                [e.x, 0.05, e.z],
                [1.2, 0.05, 1.2],
                col,
                0.9,
                0.4,
                0.0,
            ));
        }
        // Rockets in flight: a stretched box and a hot tail.
        for (i, r) in self.rockets.iter().enumerate() {
            let yaw = r.vel[0].atan2(r.vel[2]);
            let pitch = (r.vel[1] / self.spec.weapons[self.weapon].rocket_speed.max(1.0))
                .clamp(-1.0, 1.0)
                .asin();
            let mut body = prop(
                &format!("rocket-{i}"),
                "box",
                "rocket",
                r.pos,
                [0.1, 0.1, 0.6],
                [210, 120, 60],
                0.4,
                0.5,
                0.1,
            );
            body.yaw = yaw;
            body.pitch = pitch;
            doc.props.push(body);
            let tail = [
                r.pos[0] - r.vel[0] * 0.012,
                r.pos[1] - r.vel[1] * 0.012,
                r.pos[2] - r.vel[2] * 0.012,
            ];
            doc.props.push(prop(
                &format!("rocket-tail-{i}"),
                "sphere",
                "rocket_tail",
                tail,
                [0.16, 0.16, 0.16],
                [255, 190, 90],
                2.0,
                0.4,
                0.0,
            ));
        }
        // The explosion's flash.
        if let Some((at, t)) = self.boom {
            let k = 1.0 - (t / 0.22).clamp(0.0, 1.0);
            let splash = self
                .spec
                .weapons
                .iter()
                .find(|w| w.kind == "rocket")
                .map(|w| w.splash_radius)
                .unwrap_or(4.5);
            let r = 0.6 + k * splash * 0.75;
            doc.props.push(prop(
                "boom",
                "sphere",
                "boom",
                [at[0], at[1].max(0.5), at[2]],
                [r, r * 0.7, r],
                [255, 170, 80],
                2.4,
                0.4,
                0.0,
            ));
        }
        // The viewmodel (in play beats only).
        if matches!(self.phase, Phase::Play | Phase::Clear) {
            self.gun_props(&mut doc);
        }
        // First-occurrence: every model that can appear mid-run is
        // named from the first frame — the three guns, every
        // scatter piece, and the three bodies as pinned walkers.
        let mut models: Vec<&str> = self.spec.scatter.iter().map(|s| s.glb.as_str()).collect();
        models.push(CRYSTAL_GLB);
        // The slice-2 dressing and backdrop models ride the same
        // first-frame declaration (they are in the doc from the
        // first frame anyway; naming them keeps the loader from
        // ever fetching one mid-run).
        models.extend([GEODE_GLB, LANTERN_GLB, BG_TREES_GLB]);
        models.extend(self.spec.weapons.iter().map(|w| w.glb.as_str()));
        declare_models(&mut doc, &models);
        let walker_refs: Vec<&str> = self.spec.roles.iter().map(|r| r.glb.as_str()).collect();
        declare_walkers(&mut doc, &walker_refs);
        // The camera.
        let view = self.cam_view();
        doc.cameras.push(WorldCamera {
            id: "camera:main".into(),
            kind: "camera".into(),
            name: if self.phase == Phase::Title {
                "orbit".into()
            } else {
                "eye".into()
            },
            position: view.eye,
            target: view.target,
            fov: view.fov,
            roll: 0.0,
        });
        doc.lights.push(light(
            0,
            "key",
            [50.0, 90.0, -30.0],
            [0.0, 0.0, 0.0],
            [1.06, 1.0, 0.88],
            1.45,
            260.0,
            false,
        ));
        self.doc = doc;
    }

    /// The viewmodel: the current gun rides the eye through the
    /// per-frame prop channel (the spike's pattern), placed by
    /// the weapon's own numbers so no part of it crosses the
    /// renderer's 0.2 m near plane. Without the model mounted,
    /// two dark boxes stand in.
    fn gun_props(&self, doc: &mut WorldDoc) {
        let w = &self.spec.weapons[self.weapon];
        let eye = self.eye();
        let dir = look_dir(self.yaw, self.pitch);
        let right = [-self.yaw.cos(), 0.0, self.yaw.sin()];
        let pos = [
            eye[0] + dir[0] * w.vm_dist + right[0] * w.vm_right,
            eye[1] + dir[1] * w.vm_dist - w.vm_drop,
            eye[2] + dir[2] * w.vm_dist + right[2] * w.vm_right,
        ];
        let yaw = dir[0].atan2(dir[2]);
        if glb_ready(&w.glb) {
            let mut gun = glb_prop(
                "gun",
                &w.glb,
                "gun",
                pos,
                [w.vm_scale; 3],
                [255, 255, 255],
                0.0,
                None,
            );
            gun.yaw = yaw;
            gun.pitch = self.pitch;
            doc.props.push(gun);
        } else {
            let mut body = prop(
                "gun-body",
                "box",
                "gun_body",
                pos,
                [0.09, 0.13, 0.4],
                [38, 40, 46],
                0.0,
                0.7,
                0.2,
            );
            body.yaw = yaw;
            body.pitch = self.pitch;
            doc.props.push(body);
        }
        if self.flash_t > 0.0 {
            let tip = [
                pos[0] + dir[0] * 0.34,
                pos[1] + dir[1] * 0.34 + 0.03,
                pos[2] + dir[2] * 0.34,
            ];
            doc.props.push(prop(
                "flash",
                "sphere",
                "flash",
                tip,
                [0.1, 0.1, 0.1],
                [255, 205, 105],
                2.2,
                0.4,
                0.0,
            ));
        }
    }

    // -------------------------------------------------------------- HUD ----

    pub fn hud(&self, w: u32, h: u32, _menu: bool) -> DrawList {
        self.size.set((w as f32, h as f32));
        let (w, h) = (w as f32, h as f32);
        let s = hud_scale(w, h);
        let mut list = DrawList::default();
        if self.phase == Phase::Title {
            self.hud_title(&mut list, w, h, s);
            return list;
        }
        // Hurt vignette.
        if self.hurt_t > 0.0 {
            let a = (self.hurt_t / 0.35 * 90.0) as u8;
            list.quads.push(Quad::new(0.0, 0.0, w, h, [255, 40, 30, a]));
        }
        // Crosshair (+ hitmarker while it lasts).
        let (cx, cy) = (w * 0.5, h * 0.5);
        let ink = [240, 244, 248, 235];
        let (gap, len, th) = (7.0 * s, 11.0 * s, 2.0 * s);
        list.quads
            .push(Quad::new(cx - th * 0.5, cy - th * 0.5, th, th, ink));
        for (x, y, qw, qh) in [
            (cx - gap - len, cy - th * 0.5, len, th),
            (cx + gap, cy - th * 0.5, len, th),
            (cx - th * 0.5, cy - gap - len, th, len),
            (cx - th * 0.5, cy + gap, th, len),
        ] {
            list.quads.push(Quad::new(x, y, qw, qh, ink));
        }
        if self.hitmark_t > 0.0 {
            let hk = [255, 210, 90, 255];
            let d = 10.0 * s;
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                list.quads.push(Quad::new(
                    cx + sx * d - th * 0.5,
                    cy + sy * d - th * 0.5,
                    th,
                    th * 3.0,
                    hk,
                ));
            }
        }
        // HP bar + hub count, top left.
        let b = self.spec.balance;
        let bar_w = 150.0 * s;
        list.quads.push(Quad::new(
            14.0 * s,
            14.0 * s,
            bar_w,
            12.0 * s,
            [30, 34, 30, 200],
        ));
        let frac = (self.hp / b.player_hp).clamp(0.0, 1.0);
        let hp_col = if frac > 0.35 {
            [110, 205, 110, 235]
        } else {
            [235, 90, 70, 235]
        };
        list.quads.push(Quad::new(
            14.0 * s,
            14.0 * s,
            bar_w * frac,
            12.0 * s,
            hp_col,
        ));
        let captured = self.hub_captured.iter().filter(|c| **c).count();
        list.texts.push(
            TextQuad::new(
                &format!(
                    "{} {}/{}",
                    self.tr("HUB", "きょてん"),
                    captured,
                    self.spec.hubs.len()
                ),
                14.0 * s,
                34.0 * s,
                16.0 * s,
                [240, 244, 248, 255],
            )
            .aligned(TextAlign::Left),
        );
        // The objective line, top centre.
        let any_active = self.hub_active.iter().any(|a| *a);
        let objective = if self.phase == Phase::Clear {
            self.tr("ALL HUBS CLEAR", "ぜん きょてん せいあつ")
        } else if any_active {
            self.tr("CLEAR THE HUB", "きょてんを せいあつちゅう")
        } else {
            self.tr("FIND A HUB", "きょてんを さがせ")
        };
        list.texts.push(
            TextQuad::new(objective, cx, 16.0 * s, 15.0 * s, [255, 226, 160, 255])
                .aligned(TextAlign::Center),
        );
        // Ammo + weapon name, top right.
        let wdef = &self.spec.weapons[self.weapon];
        let ammo_line = if self.reload_t > 0.0 {
            self.tr("RELOADING", "リロードちゅう").to_string()
        } else {
            format!("{} / {}", self.ammo[self.weapon], wdef.mag)
        };
        list.texts.push(
            TextQuad::new(
                &ammo_line,
                w - 14.0 * s,
                16.0 * s,
                20.0 * s,
                [240, 244, 248, 255],
            )
            .aligned(TextAlign::Right),
        );
        list.texts.push(
            TextQuad::new(
                self.tr(wdef.name_en.as_str(), wdef.name_ja.as_str()),
                w - 14.0 * s,
                40.0 * s,
                13.0 * s,
                [200, 208, 200, 255],
            )
            .aligned(TextAlign::Right),
        );
        // The lock bracket around the selected target (play only:
        // the down / clear panels own the screen there).
        if self.phase == Phase::Play {
            if let Some(i) = self.lock_valid() {
                let chest = self.chest_of(i);
                if let Some((px, py)) = self.cam_view().project(chest, w, h) {
                    let blocked = self.lock_blocked(i);
                    let col = if blocked {
                        [255, 90, 70, 255]
                    } else {
                        [255, 200, 80, 255]
                    };
                    let half = 26.0 * s;
                    let arm = 10.0 * s;
                    let t2 = 3.0 * s;
                    for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                        list.quads.push(Quad::new(
                            px + sx * half - if sx > 0.0 { arm } else { 0.0 },
                            py + sy * half,
                            arm,
                            t2,
                            col,
                        ));
                        list.quads.push(Quad::new(
                            px + sx * half,
                            py + sy * half - if sy > 0.0 { arm } else { 0.0 },
                            t2,
                            arm,
                            col,
                        ));
                    }
                    list.texts.push(
                        TextQuad::new(
                            if blocked { "BLOCKED" } else { "LOCK" },
                            px,
                            py - half - 12.0 * s,
                            12.0 * s,
                            col,
                        )
                        .aligned(TextAlign::Center),
                    );
                }
            }
        }
        // The stick.
        let rad = self.stick_radius(w, h);
        let look = stick::StickLook::default();
        match self.finger {
            Some(f) => stick::draw(
                &mut list,
                self.base,
                stick::knob(self.base, f, rad),
                rad,
                s,
                true,
                &look,
            ),
            None => {
                let c = self.stick_rest(w, h);
                stick::draw(&mut list, c, c, rad, s, false, &look);
            }
        }
        // The FIRE disc.
        let (fc, fr) = fire_layout(w, h);
        let held = self.fire_id.is_some() || self.host_fire;
        let fill = if self.reload_t > 0.0 {
            [70, 76, 84, 190]
        } else if held {
            [255, 120, 60, 235]
        } else {
            [196, 52, 40, 205]
        };
        let mut disc = Quad::new(fc.0 - fr, fc.1 - fr, fr * 2.0, fr * 2.0, fill);
        disc.radius = fr;
        list.quads.push(disc);
        list.texts.push(
            TextQuad::new(
                if self.reload_t > 0.0 {
                    "RELOAD"
                } else {
                    "FIRE"
                },
                fc.0,
                fc.1,
                16.0 * s,
                [255, 244, 230, 255],
            )
            .aligned(TextAlign::Center),
        );
        // The reload chip.
        let rr = reload_rect(w, h);
        let mut chip = Quad::new(rr[0], rr[1], rr[2], rr[3], [52, 58, 52, 200]);
        chip.radius = 8.0 * s;
        list.quads.push(chip);
        list.texts.push(
            TextQuad::new(
                "RELOAD",
                rr[0] + rr[2] * 0.5,
                rr[1] + rr[3] * 0.5,
                11.0 * s,
                [230, 236, 230, 255],
            )
            .aligned(TextAlign::Center),
        );
        // Weapon chips.
        for (i, r) in weapon_chip_rects(w, h).iter().enumerate() {
            let active = i == self.weapon;
            let mut q = Quad::new(
                r[0],
                r[1],
                r[2],
                r[3],
                if active {
                    [86, 110, 70, 235]
                } else {
                    [40, 46, 40, 200]
                },
            );
            q.radius = 8.0 * s;
            list.quads.push(q);
            let wd = &self.spec.weapons[i];
            list.texts.push(
                TextQuad::new(
                    &format!(
                        "{} {}",
                        i + 1,
                        self.tr(wd.name_en.as_str(), wd.name_ja.as_str())
                    ),
                    r[0] + r[2] * 0.5,
                    r[1] + r[3] * 0.5 - 7.0 * s,
                    12.0 * s,
                    [245, 248, 240, 255],
                )
                .aligned(TextAlign::Center),
            );
            list.texts.push(
                TextQuad::new(
                    &format!("{}", self.ammo[i]),
                    r[0] + r[2] * 0.5,
                    r[1] + r[3] * 0.5 + 8.0 * s,
                    11.0 * s,
                    [200, 208, 200, 255],
                )
                .aligned(TextAlign::Center),
            );
        }
        // The down / clear beats.
        if self.phase == Phase::Down {
            self.hud_panel(
                &mut list,
                w,
                h,
                s,
                "DOWN",
                self.tr("TAP TO RETRY", "タップで リトライ"),
            );
        } else if self.phase == Phase::Clear {
            let mins = (self.run_t / 60.0) as u32;
            let secs = (self.run_t % 60.0) as u32;
            self.hud_panel(
                &mut list,
                w,
                h,
                s,
                self.tr("ALL HUBS CLEAR", "ぜん きょてん せいあつ"),
                &format!(
                    "{} {mins}:{secs:02}  /  {} {}",
                    self.tr("TIME", "タイム"),
                    self.tr("CLEARS", "クリア"),
                    self.clears
                ),
            );
        }
        list
    }

    fn hud_panel(&self, list: &mut DrawList, w: f32, h: f32, s: f32, big: &str, small: &str) {
        list.quads
            .push(Quad::new(0.0, 0.0, w, h, [10, 14, 10, 150]));
        let pw = w * 0.84;
        let ph = 150.0 * s;
        let (x, y) = ((w - pw) * 0.5, (h - ph) * 0.5);
        let mut panel = Quad::new(x, y, pw, ph, [26, 34, 26, 240]);
        panel.radius = 14.0 * s;
        list.quads.push(panel);
        list.texts.push(
            TextQuad::new(big, w * 0.5, y + 48.0 * s, 30.0 * s, [255, 236, 190, 255])
                .aligned(TextAlign::Center),
        );
        list.texts.push(
            TextQuad::new(
                small,
                w * 0.5,
                y + 102.0 * s,
                16.0 * s,
                [220, 228, 220, 255],
            )
            .aligned(TextAlign::Center),
        );
    }

    fn hud_title(&self, list: &mut DrawList, w: f32, h: f32, s: f32) {
        let pw = w * 0.88;
        let ph = 210.0 * s;
        let (x, y) = ((w - pw) * 0.5, h * 0.16);
        let mut panel = Quad::new(x, y, pw, ph, [22, 30, 22, 215]);
        panel.radius = 14.0 * s;
        list.quads.push(panel);
        list.texts.push(
            TextQuad::new(
                &self.spec.title.to_uppercase(),
                w * 0.5,
                y + 52.0 * s,
                34.0 * s,
                [255, 236, 190, 255],
            )
            .aligned(TextAlign::Center),
        );
        list.texts.push(
            TextQuad::new(
                self.tr(
                    "Five hubs sleep in the forest. Wake them. Clear them.",
                    "もりに 5つの きょてん。おこして、せいあつ。",
                ),
                w * 0.5,
                y + 96.0 * s,
                14.0 * s,
                [220, 228, 220, 255],
            )
            .aligned(TextAlign::Center),
        );
        list.texts.push(
            TextQuad::new(
                self.tr(
                    "Tap a zombie to lock on. Hold FIRE to shoot.",
                    "ゾンビを タップで ロックオン。FIREを おしつづけて うつ。",
                ),
                w * 0.5,
                y + 122.0 * s,
                14.0 * s,
                [220, 228, 220, 255],
            )
            .aligned(TextAlign::Center),
        );
        list.texts.push(
            TextQuad::new(
                self.tr("TAP TO START", "タップで スタート"),
                w * 0.5,
                y + 168.0 * s,
                19.0 * s,
                [255, 210, 120, 255],
            )
            .aligned(TextAlign::Center),
        );
    }

    fn state_value(&self) -> Value {
        json!({
            // The flow's pause outranks the kit's own phase: the
            // page reads this string to decide whether a pause it
            // imposed on a tab hide may be lifted on return, and a
            // kit that keeps reporting "play" while its flow sits
            // in Pause is never resumed (the run freezes with a
            // normal-looking HUD — no firing, no walking).
            "phase": if self.flow.phase == FlowPhase::Pause {
                "pause"
            } else {
                match self.phase {
                    Phase::Title => "title",
                    Phase::Play => "play",
                    Phase::Down => "down",
                    Phase::Clear => "clear",
                }
            },
            "hp": self.hp,
            "pos": self.pos,
            "yaw": self.yaw,
            "weapon": self.weapon,
            "ammo": self.ammo,
            "lock": self.lock,
            "lock_blocked": self.lock_valid().map(|i| self.lock_blocked(i)),
            "hubs_captured": self.hub_captured.iter().filter(|c| **c).count(),
            "hub_active": self.hub_active,
            "kills": self.kills,
            "live": self.live_count(),
            "rockets": self.rockets.len(),
            "clears": self.clears,
            "run_t": self.run_t,
        })
    }
}

// ------------------------------------------------------------ traits ----

impl Kit for ForestFps {
    fn core(&self) -> &Core {
        &self.core
    }
    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }
    fn flow(&self) -> &GameFlow {
        &self.flow
    }
    fn flow_mut(&mut self) -> &mut GameFlow {
        &mut self.flow
    }
    fn step(&mut self, dt: f32) {
        match self.phase {
            Phase::Play => self.step_play(dt),
            Phase::Down | Phase::Clear => self.step_idle(dt),
            Phase::Title => {}
        }
    }
    fn attract(&mut self, dt: f32) {
        self.t += dt;
        for e in self.enemies.iter_mut() {
            e.mixer.update(dt);
        }
    }
    fn rebuild(&mut self) {
        self.build_doc();
    }
}

impl crate::kit_host::KitHost for ForestFps {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
    fn name(&self) -> &'static str {
        GAME_ID
    }
    fn phase_name(&self) -> &'static str {
        // As in state_value: the flow's pause is the page-visible
        // phase while it lasts.
        if self.flow.phase == FlowPhase::Pause {
            return "pause";
        }
        match self.phase {
            Phase::Title => "title",
            Phase::Clear => "result",
            _ => "play",
        }
    }
    fn playing(&self) -> bool {
        self.phase == Phase::Play
    }
    fn document(&self) -> &WorldDoc {
        &self.doc
    }
    fn dump_json(&self) -> String {
        crate::kit_host::dump_with_sim(&self.doc, &self.state_value())
    }
    fn state_json(&self) -> String {
        self.state_value().to_string()
    }
    fn confirm(&mut self) {
        ForestFps::confirm(self)
    }
    fn show_title(&mut self) {
        ForestFps::show_title(self)
    }
    fn pointer(&mut self, x: f32, y: f32, width: u32, height: u32) -> bool {
        self.pointer_tap(x, y, width, height)
    }
    fn on_key(&mut self, name: &str, down: bool) -> bool {
        match name {
            " " | "Space" | "j" | "J" => {
                self.host_fire = down;
                return true;
            }
            _ => {}
        }
        if !down {
            return false;
        }
        match name {
            "1" | "Digit1" => self.switch_weapon(0),
            "2" | "Digit2" => self.switch_weapon(1),
            "3" | "Digit3" => self.switch_weapon(2),
            "r" | "R" => self.start_reload(),
            "Enter" | "NumpadEnter" => {
                if self.phase != Phase::Play {
                    self.confirm();
                }
            }
            _ => return false,
        }
        true
    }
    fn tick(&mut self, dt: f32) {
        // tick_frame steps by the flow phase; this kit's own
        // phase rides along (title = attract, play = step).
        tick_frame(self, dt);
    }
    fn hud(&self, width: u32, height: u32, menu: bool) -> DrawList {
        ForestFps::hud(self, width, height, menu)
    }
    fn walk(&mut self, lx: f32, lz: f32, _jump: bool) {
        self.keys = (lx, -lz);
    }
    fn buttons(&mut self, attack: bool, _dodge: bool) {
        self.host_fire = attack;
    }
    fn touch(&mut self, ev: PointerEvent, w: u32, h: u32, t: f32) {
        self.touch_ev(ev, w as f32, h as f32, t);
    }
    fn uses_swipe(&self) -> bool {
        true
    }
    fn set_lang(&mut self, lang: &str) {
        self.lang_ja = lang.eq_ignore_ascii_case("ja");
    }
    fn pause_run(&mut self) {
        if self.phase == Phase::Play {
            self.flow.pause();
        }
    }
    fn resume_run(&mut self) {
        self.flow.resume();
    }
    fn save_json(&self) -> Option<String> {
        Some(self.save_json_inner())
    }
}

// ---------------------------------------------------------------- tests ----

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit_host::KitHost as _;

    fn game() -> ForestFps {
        ForestFps::new(ForestFpsSpec::default())
    }

    /// A game in Play, standing at spawn, HUD-sized.
    fn playing() -> ForestFps {
        let mut g = game();
        g.hud(390, 844, false);
        g.confirm();
        assert_eq!(g.phase, Phase::Play);
        g
    }

    fn steps(g: &mut ForestFps, n: u32) {
        for _ in 0..n {
            g.step(1.0 / 60.0);
        }
    }

    fn ev(id: u32, phase: PointerPhase, x: f32, y: f32) -> PointerEvent {
        PointerEvent {
            id,
            x,
            y,
            phase,
            pressure: 1.0,
        }
    }

    #[test]
    fn the_default_spec_validates() {
        let spec = ForestFpsSpec::default();
        spec.validate().unwrap();
        assert_eq!(spec.weapons.len(), 3);
        assert_eq!(spec.hubs.len(), 5);
        assert!(
            spec.scatter.len() >= 90,
            "forest too sparse: {}",
            spec.scatter.len()
        );
        // The layout is a pure function of the seed.
        let again = ForestFpsSpec::default();
        assert_eq!(spec.scatter, again.scatter);
        // Every hub clearing is really clear of grid scatter
        // (the arch over hub 3 is deliberate dressing, exempt).
        for h in &spec.hubs {
            for s in &spec.scatter {
                if s.glb == ARCHWAY_GLB {
                    continue;
                }
                let (dx, dz) = (s.pos[0] - h.pos[0], s.pos[1] - h.pos[1]);
                assert!(
                    dx * dx + dz * dz > 15.0 * 15.0,
                    "scatter inside the clearing of {}",
                    h.name_en
                );
            }
        }
    }

    #[test]
    fn bad_specs_are_rejected() {
        let mut spec = ForestFpsSpec::default();
        spec.weapons.pop();
        assert!(spec.validate().is_err());
        let mut spec = ForestFpsSpec::default();
        spec.hubs[0].wave = [0, 0, 0];
        assert!(spec.validate().is_err());
        let mut spec = ForestFpsSpec::default();
        spec.weapons[2].kind = "hitscan".into();
        assert!(spec.validate().is_err(), "the launcher must stay a rocket");
    }

    #[test]
    fn the_baked_fixture_matches_the_spec() {
        let g = game();
        let world = g.world_value();
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/forest_fps_world.json"
        );
        if std::env::var("KAGRA_BAKE").is_ok() {
            std::fs::write(path, serde_json::to_string_pretty(&world).unwrap()).unwrap();
        }
        let raw =
            std::fs::read_to_string(path).expect("fixture missing: bake it with KAGRA_BAKE=1");
        let baked: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(baked["game"], world["game"]);
        // And the fixture loads as this kit.
        let loaded = ForestFps::from_json(&raw).unwrap();
        assert_eq!(loaded.spec.hubs.len(), 5);
    }

    #[test]
    fn forward_walk_moves_the_player_toward_the_look() {
        let mut g = playing();
        let z0 = g.pos[1];
        g.walk(0.0, 1.0, false); // forward (spawn faces -Z)
        steps(&mut g, 30);
        assert!(g.pos[1] < z0 - 1.0, "moved {} -> {}", z0, g.pos[1]);
    }

    #[test]
    fn a_tap_on_an_enemy_locks_and_an_empty_tap_clears() {
        let mut g = playing();
        steps(&mut g, 2);
        // The first stray is on the road ahead; tap its chest.
        let chest = g.chest_of(0);
        let (px, py) = g
            .cam_view()
            .project(chest, 390.0, 844.0)
            .expect("the stray is on screen");
        g.touch_ev(ev(7, PointerPhase::Begin, px, py), 390.0, 844.0, 10.0);
        g.touch_ev(ev(7, PointerPhase::End, px, py), 390.0, 844.0, 10.1);
        assert_eq!(g.lock, Some(0), "the tap selected the stray");
        // A tap on empty sky (top corner, look region) clears it.
        g.touch_ev(ev(8, PointerPhase::Begin, 378.0, 12.0), 390.0, 844.0, 11.0);
        g.touch_ev(ev(8, PointerPhase::End, 378.0, 12.0), 390.0, 844.0, 11.1);
        assert_eq!(g.lock, None, "an empty tap clears the lock");
    }

    #[test]
    fn a_drag_is_look_not_a_tap() {
        let mut g = playing();
        let yaw0 = g.yaw;
        g.touch_ev(ev(7, PointerPhase::Begin, 300.0, 400.0), 390.0, 844.0, 10.0);
        g.touch_ev(ev(7, PointerPhase::Move, 340.0, 400.0), 390.0, 844.0, 10.05);
        g.touch_ev(ev(7, PointerPhase::Move, 380.0, 400.0), 390.0, 844.0, 10.1);
        g.touch_ev(ev(7, PointerPhase::End, 380.0, 400.0), 390.0, 844.0, 10.15);
        assert!(g.lock.is_none(), "a drag never selects");
        assert!((g.yaw - yaw0).abs() > 0.1, "the drag turned the eye");
    }

    #[test]
    fn a_blocked_lock_shows_blocked_and_the_shot_does_no_damage() {
        let mut g = playing();
        // Player north of the great tree, a brute due south of it:
        // the trunk (scatter[0], r 1.3 at (0,-5)) owns the line.
        g.pos = [0.0, 10.0];
        let bi = g
            .enemies
            .iter()
            .position(|e| e.role == 2)
            .expect("a brute exists");
        g.enemies[bi].state = EState::Live;
        g.enemies[bi].x = 0.0;
        g.enemies[bi].z = -20.0;
        let hp0 = g.enemies[bi].hp;
        assert!(g.shot_blocked(0.0, -20.0), "the great tree blocks the line");
        g.lock = Some(bi);
        assert!(g.lock_blocked(bi), "the lock reads blocked");
        g.buttons(true, false);
        steps(&mut g, 1);
        assert_eq!(g.enemies[bi].hp, hp0, "a blocked shot does no damage");
        // Move the brute to a spot the forest leaves open (the
        // layout is seeded; scan a few stands for a clear line):
        // the same lock now connects.
        let mut clear = None;
        for cand in [
            (8.0, -14.0),
            (-8.0, -14.0),
            (14.0, -6.0),
            (-14.0, -6.0),
            (6.0, -24.0),
            (-6.0, -24.0),
            (20.0, 4.0),
            (-20.0, 4.0),
        ] {
            if !g.shot_blocked(cand.0, cand.1) {
                clear = Some(cand);
                break;
            }
        }
        let (cx, cz) = clear.expect("some stand in the forest is open");
        g.enemies[bi].x = cx;
        g.enemies[bi].z = cz;
        assert!(!g.lock_blocked(bi), "clear of the trees now");
        g.fire_t = 0.0;
        steps(&mut g, 1);
        assert!(g.enemies[bi].hp < hp0, "the clear shot lands");
    }

    #[test]
    fn killing_the_locked_target_clears_the_lock() {
        let mut g = playing();
        g.lock = Some(0);
        let hp = g.spec.roles[0].hp;
        g.damage_enemy(0, hp + 1.0);
        assert_eq!(g.enemies[0].state, EState::Dead);
        assert_eq!(g.lock, None);
        assert_eq!(g.kills, 1);
    }

    #[test]
    fn free_aim_fire_uses_the_centre_ray() {
        let mut g = playing();
        // On the spawn apron (scatter-free, no hub wakes): a
        // stray stands 8 m ahead on the centre line.
        g.enemies[0].x = 0.0;
        g.enemies[0].z = 94.0;
        let hp0 = g.enemies[0].hp;
        g.buttons(true, false);
        steps(&mut g, 1);
        assert_eq!(g.enemies[0].hp, hp0 - 10.0, "one blaster hit");
        assert_eq!(g.ammo[0], 11);
    }

    #[test]
    fn the_rocket_flies_then_bursts() {
        let mut g = playing();
        g.enemies[0].x = 0.0;
        g.enemies[0].z = 92.0;
        g.switch_weapon(2);
        g.switch_t = 0.0;
        g.lock = Some(0);
        g.buttons(true, false);
        steps(&mut g, 1);
        assert_eq!(g.rockets.len(), 1, "the rocket is a traveller, not a ray");
        g.buttons(false, false);
        // 10 m at 38 m/s: gone well inside a second.
        steps(&mut g, 40);
        assert!(g.rockets.is_empty(), "the rocket ended its flight");
        assert_eq!(
            g.enemies[0].state,
            EState::Dead,
            "a direct burst kills a walker"
        );
        assert!(g.kills >= 1);
    }

    #[test]
    fn splash_falls_off_to_the_rim() {
        let mut g = playing();
        let w = g.spec.weapons[2].clone();
        assert_eq!(w.kind, "rocket");
        // Two brutes (160 HP: nobody dies) at the centre and the
        // rim; a stray stands outside the splash.
        let idx: Vec<usize> = g
            .enemies
            .iter()
            .enumerate()
            .filter(|(_, e)| e.role == 2)
            .map(|(i, _)| i)
            .collect();
        assert_eq!(idx.len(), 2, "hubs 4 and 5 carry one brute each");
        let spots = [(20.0, 40.0), (20.0 + w.splash_radius, 40.0)];
        for (k, &i) in idx.iter().enumerate() {
            g.enemies[i].state = EState::Live;
            g.enemies[i].x = spots[k].0;
            g.enemies[i].z = spots[k].1;
        }
        g.enemies[1].x = 40.0;
        g.enemies[1].z = 40.0;
        let hp: Vec<f32> = idx.iter().map(|&i| g.enemies[i].hp).collect();
        let stray_hp = g.enemies[1].hp;
        g.explode([20.0, 0.8, 40.0], &w);
        let after: Vec<f32> = idx.iter().map(|&i| g.enemies[i].hp).collect();
        let lost: Vec<f32> = hp.iter().zip(&after).map(|(a, b)| a - b).collect();
        assert!(
            (lost[0] - w.damage).abs() < 0.01,
            "centre takes it all: {lost:?}"
        );
        assert!(
            (lost[1] - w.damage * w.splash_min_frac).abs() < 0.5,
            "the rim takes the min fraction: {lost:?}"
        );
        assert_eq!(g.enemies[1].hp, stray_hp, "outside the splash is untouched");
    }

    #[test]
    fn weapon_switching_blocks_the_trigger_then_fires_the_new_gun() {
        let mut g = playing();
        g.switch_weapon(1);
        assert_eq!(g.weapon, 1);
        g.buttons(true, false);
        steps(&mut g, 1);
        assert_eq!(g.ammo[1], 30, "no shot during the switch");
        steps(&mut g, 24); // the switch window (0.35 s) passes
        assert_eq!(g.ammo[1], 29, "the rifle fires once its window ends");
        // The bottom-centre chips switch too.
        let rects = weapon_chip_rects(390.0, 844.0);
        let r = rects[2];
        g.handle_tap(r[0] + r[2] * 0.5, r[1] + r[3] * 0.5, 390.0, 844.0);
        assert_eq!(g.weapon, 2);
    }

    #[test]
    fn capturing_a_hub_persists_through_the_save() {
        let mut g = playing();
        // Walk into hub 1's activation radius and clear its wave.
        g.pos = [0.0, 60.0];
        steps(&mut g, 1);
        assert!(g.hub_active[0], "the hub woke");
        let wave: Vec<usize> = g
            .enemies
            .iter()
            .enumerate()
            .filter(|(_, e)| e.hub == Some(0))
            .map(|(i, _)| i)
            .collect();
        assert_eq!(wave.len(), 6);
        for i in wave {
            g.enemies[i].state = EState::Live;
            let hp = g.enemies[i].hp;
            g.damage_enemy(i, hp + 1.0);
        }
        steps(&mut g, 1);
        assert!(g.hub_captured[0], "the wave is down: the hub is ours");
        // Round-trip through the page's save slot.
        let save = g.save_json().expect("a save");
        let world = json!({
            "version": 1, "genre": GAME_ID,
            "game": g.world_value()["game"],
            "save": serde_json::from_str::<Value>(&save).unwrap(),
        });
        let g2 = ForestFps::from_json(&world.to_string()).unwrap();
        assert!(g2.hub_captured[0], "the capture survives a reload");
        assert_eq!(g2.state_value()["hubs_captured"], json!(1));
    }

    /// A kit built from a dump whose `save` slot holds `save`.
    fn with_save(save: Value) -> ForestFps {
        let world = json!({ "version": 1, "genre": GAME_ID, "save": save });
        ForestFps::from_json(&world.to_string()).unwrap()
    }

    // Regression (2026-11-25): a returning phone holds a save an
    // earlier build wrote (slice 1 / slice 2). Whatever shape it is
    // in — mid-run, cleared, half-dead, or outright corrupt — loading
    // it must never dead-end the title: confirm() opens a run.
    #[test]
    fn a_slice1_save_loads_and_starts() {
        // The exact shape a slice-1 build wrote mid-run.
        let mut g = with_save(json!({
            "v": 1, "captured": [true, false, false, false, false],
            "hp": 64, "weapon": 1, "ammo": [12, 18, 4],
            "pos": [-30.5, 40.2], "clears": 0, "best_secs": null,
        }));
        assert!(g.hub_captured[0]);
        assert_eq!(g.hp, 64.0);
        assert_eq!(g.weapon, 1);
        assert_eq!(g.pos, [-30.5, 40.2]);
        g.confirm();
        assert_eq!(g.phase, Phase::Play);
    }

    #[test]
    fn a_cleared_save_opens_a_fresh_run_and_starts() {
        let mut g = with_save(json!({
            "v": 1, "captured": [true, true, true, true, true],
            "hp": 100, "weapon": 0, "ammo": [12, 30, 4],
            "pos": [0, 102], "clears": 2, "best_secs": 512.5,
        }));
        assert!(g.hub_captured.iter().all(|c| !*c), "a fresh run opens");
        assert_eq!(g.clears, 2, "the record is kept");
        assert_eq!(g.best_secs, Some(512.5));
        g.confirm();
        assert_eq!(g.phase, Phase::Play);
    }

    #[test]
    fn an_out_of_range_save_is_sanitised_and_starts() {
        let mut g = with_save(json!({
            "v": 1, "captured": [true, true, false, false, false],
            "hp": 0, "weapon": 99, "ammo": [9999],
            "pos": [9999.0, -9999.0], "clears": 0, "best_secs": null,
        }));
        assert_eq!(g.hp, g.spec.balance.player_hp, "a dead save revives full");
        assert_eq!(g.weapon, 0, "an unknown weapon falls back");
        assert!(g.ammo[0] <= g.spec.weapons[0].mag, "ammo is clamped");
        let half = g.spec.balance.play_half;
        assert!(
            g.pos[0].abs() < half && g.pos[1].abs() < half,
            "pos is clamped into the forest"
        );
        g.confirm();
        assert_eq!(g.phase, Phase::Play);
    }

    #[test]
    fn corrupt_saves_are_ignored_and_still_start() {
        for save in [
            json!("junk"),
            json!({ "v": 2, "captured": [true, false, false, false, false] }),
            json!({ "v": 1, "captured": [true] }),
            json!({ "v": 1, "captured": [true, false, false, false, false], "hp": "abc" }),
            json!({ "v": 1, "captured": [true, false, false, false, false], "pos": [1.0] }),
        ] {
            let mut g = with_save(save);
            assert!(g.hub_captured.iter().all(|c| !*c), "a fresh forest");
            g.confirm();
            assert_eq!(g.phase, Phase::Play, "the title always starts");
        }
    }

    #[test]
    fn all_five_hubs_end_the_run() {
        let mut g = playing();
        for hi in 0..5 {
            let h = g.spec.hubs[hi].pos;
            g.pos = h;
            steps(&mut g, 1);
            assert!(g.hub_active[hi], "hub {hi} woke");
            let wave: Vec<usize> = g
                .enemies
                .iter()
                .enumerate()
                .filter(|(_, e)| e.hub == Some(hi))
                .map(|(i, _)| i)
                .collect();
            for i in wave {
                g.enemies[i].state = EState::Live;
                let hp = g.enemies[i].hp;
                g.damage_enemy(i, hp + 1.0);
            }
            steps(&mut g, 1);
            assert!(g.hub_captured[hi], "hub {hi} captured");
        }
        assert_eq!(g.phase, Phase::Clear);
        assert_eq!(g.clears, 1);
        // Confirm starts a fresh run in the same forest.
        g.confirm();
        assert_eq!(g.phase, Phase::Play);
        assert!(g.hub_captured.iter().all(|c| !c));
        assert_eq!(g.clears, 1, "the record is kept");
    }

    #[test]
    fn death_drops_to_the_down_beat_and_respawn_uses_the_checkpoint() {
        let mut g = playing();
        // Capture hub 1, then die: respawn stands at hub 1.
        g.hub_captured[0] = true;
        g.hp = 0.5;
        let bi = g.enemies.iter().position(|e| e.role == 2).unwrap();
        g.enemies[bi].state = EState::Live;
        g.enemies[bi].x = g.pos[0];
        g.enemies[bi].z = g.pos[1] - 1.0;
        g.enemies[bi].awake = true;
        g.enemies[bi].attack_cd = 0.0;
        steps(&mut g, 1);
        assert_eq!(g.phase, Phase::Down, "the grab finished the player");
        g.confirm();
        assert_eq!(g.phase, Phase::Play);
        assert_eq!(g.hp, g.spec.balance.player_hp);
        let hub = g.spec.hubs[0].pos;
        assert!(
            (g.pos[0] - hub[0]).abs() < 0.01 && (g.pos[1] - (hub[1] + 10.0)).abs() < 0.01,
            "respawn at the captured hub: {:?}",
            g.pos
        );
    }

    #[test]
    fn the_doc_declares_every_mounted_model_from_the_first_frame() {
        let g = game();
        let doc = &g.doc;
        // The first-occurrence wiring: every spec model that is
        // mounted (glb_ready) must appear as a hidden declared
        // prop / pinned walker in the very first doc — and no
        // declared walker may be a model the spec never shows.
        let declared: Vec<&str> = doc
            .props
            .iter()
            .filter(|p| !p.enabled && p.gltf.is_some())
            .map(|p| p.gltf.as_deref().unwrap())
            .collect();
        let mut spec_models: Vec<&str> = g.spec.scatter.iter().map(|s| s.glb.as_str()).collect();
        spec_models.extend(g.spec.weapons.iter().map(|w| w.glb.as_str()));
        spec_models.push(CRYSTAL_GLB);
        for m in &spec_models {
            if glb_ready(m) {
                assert!(declared.contains(m), "mounted model {m} is not declared");
            }
        }
        for w in &g.spec.roles {
            if glb_ready(&w.glb) {
                assert!(
                    doc.declared_walkers.iter().any(|d| d == &w.glb),
                    "body {} not pinned",
                    w.glb
                );
            }
        }
        assert!(doc
            .declared_walkers
            .iter()
            .all(|d| g.spec.roles.iter().any(|r| &r.glb == d)));
        assert_eq!(doc.cameras[0].name, "orbit", "the title orbits");
    }

    #[test]
    fn hud_lint_is_clean_in_both_languages_and_every_beat() {
        for ja in [false, true] {
            let mut g = game();
            g.lang_ja = ja;
            for (w, h) in [(360, 640), (390, 844)] {
                let issues = crate::hud_lint::check(&g.hud(w, h, false), w, h);
                assert!(issues.is_empty(), "title {w}x{h} ja={ja}: {issues:?}");
            }
            g.confirm();
            // A lock on screen, a rocket in flight, mid-fight.
            g.lock = Some(0);
            g.rockets.push(Rocket {
                pos: [0.0, 1.4, 90.0],
                vel: [0.0, 0.0, -38.0],
                alive: true,
            });
            for (w, h) in [(360, 640), (390, 844)] {
                let issues = crate::hud_lint::check(&g.hud(w, h, false), w, h);
                assert!(issues.is_empty(), "play {w}x{h} ja={ja}: {issues:?}");
            }
            g.phase = Phase::Down;
            let issues = crate::hud_lint::check(&g.hud(390, 844, false), 390, 844);
            assert!(issues.is_empty(), "down ja={ja}: {issues:?}");
            g.phase = Phase::Clear;
            let issues = crate::hud_lint::check(&g.hud(390, 844, false), 390, 844);
            assert!(issues.is_empty(), "clear ja={ja}: {issues:?}");
        }
    }

    /// The 2026-11-25 device freeze: a tab hide during play makes
    /// the page pause the kit's flow; on return the page lifts only
    /// the pause it can SEE. The kit must therefore report the flow
    /// pause in its page-facing phase, and while paused the sim
    /// must not step — no firing, no walking — until resumed.
    #[test]
    fn flow_pause_is_reported_and_blocks_the_sim_until_resumed() {
        let mut g = playing();
        let (w, h) = (390.0, 844.0);
        let ((fx, fy), _) = fire_layout(w, h);
        // Baseline: a held FIRE disc spends ammo.
        g.touch_ev(ev(1, PointerPhase::Begin, fx, fy), w, h, 0.0);
        for _ in 0..20 {
            g.tick(1.0 / 60.0);
        }
        let spent = g.ammo[0];
        assert!(spent < 12, "a held disc fires, ammo {spent}");
        g.touch_ev(ev(1, PointerPhase::End, fx, fy), w, h, 1.0);
        // The page's tab-hide path: pause_run, and the phase the
        // page reads back must say "pause" in both channels.
        g.pause_run();
        assert_eq!(g.phase_name(), "pause");
        let sj = g.state_json();
        assert!(sj.contains("\"phase\":\"pause\""), "{sj}");
        // Held fire and a pushed stick change nothing while paused.
        let pos0 = g.pos;
        g.touch_ev(ev(2, PointerPhase::Begin, fx, fy), w, h, 2.0);
        g.touch_ev(ev(3, PointerPhase::Begin, w * 0.25, h * 0.72), w, h, 2.0);
        g.touch_ev(
            ev(3, PointerPhase::Move, w * 0.25, h * 0.72 - 75.0),
            w,
            h,
            2.1,
        );
        for _ in 0..40 {
            g.tick(1.0 / 60.0);
        }
        assert_eq!(g.ammo[0], spent, "a paused kit must not fire");
        assert_eq!(g.pos, pos0, "a paused kit must not move");
        g.touch_ev(ev(2, PointerPhase::End, fx, fy), w, h, 3.0);
        g.touch_ev(
            ev(3, PointerPhase::End, w * 0.25, h * 0.72 - 75.0),
            w,
            h,
            3.0,
        );
        // Resume: the phase reports play and the trigger works.
        g.resume_run();
        assert_eq!(g.phase_name(), "play");
        g.touch_ev(ev(4, PointerPhase::Begin, fx, fy), w, h, 4.0);
        for _ in 0..20 {
            g.tick(1.0 / 60.0);
        }
        assert!(g.ammo[0] < spent, "after resume the hold fires again");
        g.touch_ev(ev(4, PointerPhase::End, fx, fy), w, h, 5.0);
    }

    /// The spawn view opens on the road to hub 1: none of hub 0's
    /// grey rock dressing (geodes, pebbles) may sit in the sector
    /// facing the spawn — the opening frame must not rest its
    /// crosshair on a rock pile.
    #[test]
    fn hub0_rock_dressing_stays_out_of_the_spawn_sightline() {
        let mut g = playing();
        g.tick(1.0 / 60.0);
        let hub = g.spec.hubs[0].pos;
        // The spawn stands at (0, 102); the sector is the direction
        // from the hub toward it, with a half-width of 0.55 rad.
        let toward_spawn = (102.0f32 - hub[1]).atan2(0.0 - hub[0]);
        let mut rocks = 0;
        for p in &g.document().props {
            let is_rock = p.id.contains("hub-geode-0-") || p.id.contains("hub-pebbles-0-");
            if !is_rock {
                continue;
            }
            rocks += 1;
            let ang = (p.position[2] - hub[1]).atan2(p.position[0] - hub[0]);
            let mut diff = (ang - toward_spawn).rem_euclid(std::f32::consts::TAU);
            if diff > std::f32::consts::PI {
                diff -= std::f32::consts::TAU;
            }
            assert!(
                diff.abs() > 0.55,
                "rock dressing {} at {:?} sits in the spawn sightline (off by {diff:.2} rad)",
                p.id,
                p.position
            );
        }
        // The count the dressing emits, gated exactly as the
        // placement gates it: two geodes when the geode bake is
        // mounted, and a pebbles pile on each of the three
        // dressing slots the moss does not take (the middle slot
        // always; the other two only when the moss bake is
        // absent). In a clean checkout none of the bakes are
        // mounted, and there is no rock dressing to misplace.
        let want = (if glb_ready(GEODE_GLB) { 2 } else { 0 })
            + (if glb_ready(PEBBLES_GLB) {
                if glb_ready(MOSS_GLB) {
                    1
                } else {
                    3
                }
            } else {
                0
            });
        assert_eq!(rocks, want, "both geodes and the pebbles are placed");
    }
}
