//! Forest FPS — DARK: the rich & dark variant of game #5.
//!
//! A spike (2026-11-25) proving what the forest FPS looks like OFF
//! the portal route: the CrazyGames web pack is a zip of
//! extractable raw GLBs under a 500-file / 80 MB census and an
//! 8,192 px per-model texture-atlas cap, which forbids whole
//! classes of free photoreal stock. This variant ignores those
//! caps — photoreal CC0 scans (Poly Haven, ambientCG-class
//! sources) at full accepted resolution, a blue-hour night grade,
//! dense fog, fireflies — on the exact gameplay skeleton of
//! `forest_fps` (same scatter layout, hubs, weapons, lock-on,
//! save shape), cloned so the shipped build never moves. In a
//! real app/binary build the same slots take Megascans-class
//! assets baked into the binary.
//!
//! One wide forest map (240 m x 240 m), five capture hubs, three
//! weapons — a hitscan blaster, a hitscan rifle and a rocket
//! launcher — and tap-to-select lock-on aiming. The design memo
//! is `~/workspace/fps-game-design.md`; Saka's decisions of
//! 2026-11-24 (forest setting, standalone title, several weapons
//! with a rocket launcher, tap-to-select targeting) override its
//! body where they differ.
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
pub const GAME_ID: &str = "forest_fps_dark";

/// True for a world file whose `genre` is this kit's.
pub fn is_forest_fps_dark_dump(json: &str) -> bool {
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

fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norm3(a: [f32; 3]) -> [f32; 3] {
    let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt().max(1e-6);
    [a[0] / l, a[1] / l, a[2] / l]
}

/// Wrap an angle to (-pi, pi], the shortest-arc form.
fn wrap_angle(a: f32) -> f32 {
    let mut a = a % std::f32::consts::TAU;
    if a > std::f32::consts::PI {
        a -= std::f32::consts::TAU;
    }
    if a < -std::f32::consts::PI {
        a += std::f32::consts::TAU;
    }
    a
}

/// The bearing of an attacker at `(ax, az)`, relative to a
/// player at `(px, pz)` facing `yaw`: 0 = dead ahead, ±π =
/// dead behind, negative = the screen-right side, positive =
/// the screen-left side. (The kit's angle convention is
/// `atan2(x, z)`, matching `look_dir`.)
fn hurt_rel_angle(yaw: f32, px: f32, pz: f32, ax: f32, az: f32) -> f32 {
    wrap_angle((ax - px).atan2(az - pz) - yaw)
}

/// Where the damage-direction marker for a relative angle
/// sits: on an ellipse around the screen centre, so "ahead"
/// reads at the top edge and "behind" at the bottom edge.
fn hurt_marker_pos(rel: f32, w: f32, h: f32, s: f32) -> (f32, f32) {
    let rx = w * 0.5 - 34.0 * s;
    let ry = h * 0.5 - 34.0 * s;
    (w * 0.5 - rel.sin() * rx, h * 0.5 - rel.cos() * ry)
}

/// Where the objective guide's edge chevron sits for a
/// relative bearing: on an ellipse around the screen centre,
/// pinched vertically so the bottom point clears the control
/// band (the FIRE disc and the sticks own the bottom ~200
/// points) and the top point clears the status texts.
fn guide_edge_pos(rel: f32, w: f32, h: f32, s: f32) -> (f32, f32) {
    let rx = w * 0.5 - 44.0 * s;
    let ry = h * 0.5 - 200.0 * s;
    (w * 0.5 - rel.sin() * rx, h * 0.5 - rel.cos() * ry)
}

/// Auto-turn tuning (the menu slice): the stick must be pushed
/// past this magnitude before the view starts following it, so
/// a resting thumb never wanders the camera.
const TURN_MIN_MAG: f32 = 0.25;
/// How long the damage-direction marker stays on screen
/// (seconds): long enough to read "behind you!" and turn,
/// short enough not to linger into the next fight.
const HURT_DIR_SECS: f32 = 0.8;
/// While the stick's angle relative to the view stays within
/// this cone of the anchored push, the push counts as the same
/// push — the player runs the anchored line while the yaw
/// catches up, instead of the target sliding with the view
/// (which would spin the camera forever).
const TURN_CONE: f32 = 0.9;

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
    /// Walking this close to a dropped weapon picks it up.
    pub pickup_radius: f32,
    /// The "a weapon lies here" prompt shows within this range.
    pub pickup_prompt_radius: f32,
    /// Auto-turn speed (radians per second): while the stick is
    /// held, the yaw swings toward the travel direction at this
    /// rate — fast enough to feel responsive, never instant.
    /// Only used while `auto_turn` is on.
    pub turn_rate: f32,
    /// The auto-turn itself (the menu slice's "real 3D" camera).
    /// OFF by default since the twin-stick layout rework (Saka,
    /// 2026-11-26): on the phone the self-turning view fought
    /// the thumbs, and the layout now gives the right thumb a
    /// dedicated camera stick instead. The code path stays
    /// behind this flag in case he asks for it back.
    pub auto_turn: bool,
    /// HP one healing item restores when used from the menu.
    pub heal_amount: f32,
    /// Chance a killed enemy drops a healing item where it fell.
    pub heal_drop_chance: f32,
    /// How many healing items the inventory holds at most.
    pub heal_max: u32,
    /// Radius of the protected zone around each respawn point
    /// (the spawn apron, and the checkpoint of every captured
    /// hub): enemies never enter it, and while the player stands
    /// inside one, nothing wakes to hunt them. A hub is a
    /// respawn point only once captured, so its own wave —
    /// fought before that — never sees a zone.
    pub protect_radius: f32,
    /// Seconds after a respawn in which a grab cannot hurt the
    /// player: the zone rule's second layer, covering the first
    /// steps out of the checkpoint.
    pub respawn_grace_secs: f32,
    /// Seconds a hunter may be held by the zone rule — aggroed
    /// and wanting in, but the player stands inside a zone it
    /// may not enter — before it gives the hunt up and falls
    /// back to its post (the hub-farming fix, Saka 2026-11-28:
    /// a body pinned where it froze was a free kill shot from
    /// inside, 「なぶり殺し」).
    pub stall_retreat_secs: f32,
    /// How far a road body mills around its anchor while no
    /// hunt is on (the wasa-wasa pass): wander targets are
    /// picked inside this radius of the anchor.
    pub wander_radius: f32,
    /// The milling speed in metres per second: a shamble, well
    /// under every role's hunt speed.
    pub wander_speed: f32,
    /// A roaming pack's anchor circles its home at this radius
    /// and period (seconds), so the pack itself drifts along
    /// the road instead of waiting on it.
    pub pack_drift_radius: f32,
    pub pack_drift_period: f32,
    /// The crowd HP multiplier laid over the role table (the
    /// combat-strengthening pass, Saka 2026-11-27: 「敵弱すぎる」).
    /// The precedent is game #3's own channels: its stage ladder
    /// tops out at x1.5 crowd HP (DOWNTOWN) and its arena HARD
    /// row runs x1.3 — this kit takes the stage ladder's top,
    /// x1.5, flat. Boss HP is its own table and does not ride
    /// this channel.
    pub enemy_hp_mult: f32,
    /// A hit landing at or above this fraction of a body's
    /// height is a headshot (the FPS's reward for a steady aim).
    pub head_frac: f32,
    /// The headshot's damage multiplier.
    pub headshot_mult: f32,
    /// How much faster a hunter closes while it is still
    /// outside grab range (the pressure pass, Saka 2026-11-27:
    /// with the guns' long reach the horde must come to the
    /// player, not wait to be sniped). At grab range the role's
    /// own speed rules again.
    pub press_speed_mult: f32,
    /// Seconds a damaged body keeps hunting regardless of the
    /// wake/sleep radii: a sniped enemy presses in instead of
    /// standing at its post taking fire.
    pub aggro_secs: f32,
    /// A hit also wakes live bodies within this radius of the
    /// victim (the alarm): sniping one of a hub's wave brings
    /// its neighbours.
    pub alarm_radius: f32,
    /// Each later hub's boss carries this much more HP than
    /// the one before (hub i's boss: table HP x (1 + step*i)).
    pub boss_hp_step: f32,
    /// The dodge roll: a lateral dash in the move direction
    /// (the facing, when the stick is neutral). `roll_secs` is
    /// the dash's whole life, `roll_speed` its pace, and the
    /// first `roll_iframe_secs` of it cannot be grabbed —
    /// game #3's DODGE window semantics (invulnerable from the
    /// press, not from mid-dash). Then `roll_cooldown` runs
    /// before the next roll.
    pub roll_secs: f32,
    pub roll_speed: f32,
    pub roll_iframe_secs: f32,
    pub roll_cooldown: f32,
    /// The camera's roll (radians) at the dash's midpoint, and
    /// how far the eye dips (metres) as it passes.
    pub roll_cam_tilt: f32,
    pub roll_dip: f32,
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
            active_cap: 36,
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
            pickup_radius: 1.7,
            pickup_prompt_radius: 7.0,
            turn_rate: 3.2,
            auto_turn: false,
            heal_amount: 35.0,
            heal_drop_chance: 0.10,
            heal_max: 9,
            protect_radius: 10.0,
            respawn_grace_secs: 3.0,
            stall_retreat_secs: 2.5,
            wander_radius: 6.0,
            wander_speed: 0.7,
            pack_drift_radius: 6.0,
            pack_drift_period: 90.0,
            enemy_hp_mult: 1.5,
            head_frac: 0.75,
            headshot_mult: 2.0,
            press_speed_mult: 1.6,
            aggro_secs: 10.0,
            alarm_radius: 12.0,
            boss_hp_step: 0.25,
            roll_secs: 0.38,
            roll_speed: 8.5,
            roll_iframe_secs: 0.30,
            roll_cooldown: 0.9,
            roll_cam_tilt: 0.15,
            roll_dip: 0.22,
        }
    }
}

/// One weapon. `kind` is `"hitscan"` or `"rocket"`; the rocket's
/// extra fields ride along unused for the hitscan pair.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WeaponDef {
    pub id: String,
    /// Display name (English only: this title ships to overseas
    /// portals, and an English name never needs a font bake).
    pub name: String,
    pub glb: String,
    pub kind: String,
    /// Damage of one hit (a rocket's direct hit).
    pub damage: f32,
    /// Seconds between shots (the refire floor; a semi-auto
    /// weapon also needs a fresh press for each shot).
    pub interval: f32,
    /// Full-auto fire while the trigger is held. `false` =
    /// semi-auto: one shot per press.
    pub auto: bool,
    pub mag: u32,
    pub reload_secs: f32,
    /// Hitscan reach / lock usefulness, metres.
    pub range: f32,
    /// The range band (Saka, 2026-11-27: 「距離感も入れたいね」):
    /// a hit pays full damage out to `falloff_start` metres,
    /// then fades linearly to `falloff_min_frac` of itself at
    /// `falloff_end`. `falloff_end <= falloff_start` means no
    /// fade at all (the rifle holds its damage to its whole
    /// reach). The band adjusts the base damage FIRST — the
    /// headshot and a boss's weakness multiply what the band
    /// leaves (see `hitscan_ray` / `weapon_damage`).
    pub falloff_start: f32,
    pub falloff_end: f32,
    pub falloff_min_frac: f32,
    /// Pellets per shot (the shotgun's shell; 1 for every
    /// other gun — the single-ray path). A shell's pellets
    /// share the aim and spray inside `spread`.
    pub pellets: u32,
    /// Pellet cone half-angle, radians (0 unless pellets > 1).
    pub spread: f32,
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
            name: String::new(),
            glb: String::new(),
            kind: "hitscan".into(),
            damage: 10.0,
            interval: 0.14,
            auto: true,
            mag: 12,
            reload_secs: 0.9,
            range: 60.0,
            falloff_start: 0.0,
            falloff_end: 0.0,
            falloff_min_frac: 1.0,
            pellets: 1,
            spread: 0.0,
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

impl WeaponDef {
    /// The range band's pay factor at `dist` metres: 1.0
    /// inside the band, `falloff_min_frac` beyond its end,
    /// linear between. Every other multiplier (headshot, a
    /// boss's weakness) rides on top of what this leaves.
    pub fn band_factor(&self, dist: f32) -> f32 {
        if self.falloff_end <= self.falloff_start || dist <= self.falloff_start {
            return 1.0;
        }
        if dist >= self.falloff_end {
            return self.falloff_min_frac;
        }
        let u = (dist - self.falloff_start) / (self.falloff_end - self.falloff_start);
        1.0 - (1.0 - self.falloff_min_frac) * u
    }
}

#[allow(clippy::too_many_arguments)]
fn weapon(
    id: &str,
    name: &str,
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
        name: name.into(),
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

/// The shipped four. All four are CC0 (3dassets.dev Mega
/// Weapon Pack, merged to a single primitive with baked vertex
/// colours, gunmetal-graded for the night). Only the first is
/// owned at the start (Saka's 2026-11-25 decision: weapons begin
/// at one, the rest are world pickups — see `default_pickups`).
/// The menu slice rebalanced the pair (Saka, 2026-11-25): the
/// magazines were reversed — the SMG now carries the big 30
/// magazine and the rifle the small 12 — and the rifle went
/// semi-auto with a heavier shot, so the two no longer feel
/// like the same machine gun.
///
/// The weapons slice (Saka, 2026-11-27) added the fourth gun
/// and the range bands (「距離感も入れたいね」): every gun owns a
/// distance and the bands barely overlap — the shotgun is
/// decisive inside ~8 m and fades to nothing, the SMG holds
/// full damage to 18 m then fades, the rifle never fades, and
/// the rocket stays the scarcity-limited special. The rifle
/// also changed bodies the same day: on Saka's phone the old
/// Standard Assault Rifle and the SMG read as the same long
/// dark tube, so the rifle is now the pack's Wood Stock Rifle
/// (33322) — walnut furniture and a classic long profile
/// against the SMG's black suppressed tube.
fn default_weapons() -> Vec<WeaponDef> {
    let mut blaster = weapon(
        "blaster",
        "SMG",
        "assets/models/forest_fps_dark/smg.glb",
        "hitscan",
        10.0,
        0.14,
        30,
        0.9,
        60.0,
    );
    blaster.vm_scale = 0.6;
    blaster.vm_dist = 0.55;
    // The band: full-auto's price is reach — full damage to
    // 18 m, fading to 45% at 45 m.
    blaster.falloff_start = 18.0;
    blaster.falloff_end = 45.0;
    blaster.falloff_min_frac = 0.45;
    let mut rifle = weapon(
        "rifle",
        "RIFLE",
        "assets/models/forest_fps_dark/rifle.glb",
        "hitscan",
        26.0,
        0.28,
        12,
        1.4,
        95.0,
    );
    rifle.auto = false;
    rifle.vm_scale = 0.6;
    rifle.vm_dist = 0.55;
    rifle.vm_drop = 0.16;
    // The band: none — holding full damage to its whole reach
    // is the rifle's identity (start == end disables the fade).
    rifle.falloff_start = 95.0;
    rifle.falloff_end = 95.0;
    // The launcher's `mag` is its cartridge: 3 shots, no
    // reload, then the tube is discarded (the disposable
    // special item — see `discard_rocket`).
    let mut launcher = weapon(
        "launcher",
        "ROCKET",
        "assets/models/forest_fps_dark/launcher.glb",
        "rocket",
        70.0,
        0.8,
        3,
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
    // The shotgun (Saka's pick over an LMG, 2026-11-27): the
    // close-range broom. The first cut sprayed 8 pellets of 9
    // in a ~5° cone — a 0.55 m pattern at 3 m, which reads as
    // a slug, not a shotgun (Saka, 2026-11-28: 「球筋がショッ
    // トガンっぽくない」). Bundle ④ reworks the shell: 14
    // pellets of 6 in a ~12.6° half-angle cone — a ~1.35 m
    // pattern at 3 m, ~2.7 m at 6 m — so a group in the cone
    // genuinely shares the spray and one body eats only the
    // pellets whose lines it crosses. The full 84 (14 × 6)
    // lands only inside ~2 m where the pattern is still
    // body-sized; at the 3 m group range the centre walker
    // takes the core of the pattern and drops, the neighbours
    // take the fringe; past the band the pellets have spread
    // too wide and faded to 15%, so it never becomes the
    // answer at range (Saka's caveat stands: too strong would
    // make it too easy — the shell's total grew 72 → 84 but
    // only a point-blank target can collect it all). The pump
    // is the cadence: 0.85 s between shells, one press per
    // shell, six in the tube.
    // Appended LAST on purpose: weapon indices are save data,
    // and 0/1/2 must keep meaning SMG/rifle/launcher.
    let mut shotgun = weapon(
        "shotgun",
        "SHOTGUN",
        "assets/models/forest_fps_dark/shotgun.glb",
        "hitscan",
        6.0,
        0.85,
        6,
        2.2,
        26.0,
    );
    shotgun.auto = false;
    shotgun.pellets = 14;
    shotgun.spread = 0.22;
    shotgun.falloff_start = 4.0;
    shotgun.falloff_end = 12.0;
    shotgun.falloff_min_frac = 0.15;
    shotgun.vm_scale = 0.6;
    shotgun.vm_dist = 0.55;
    shotgun.vm_drop = 0.17;
    vec![blaster, rifle, launcher, shotgun]
}

/// One dropped weapon in the world: walk over it and it is
/// granted (Saka's 2026-11-25 pickup rule). A permanent weapon
/// is yours for good; the launcher is held until spent — the
/// disposable special item (2026-11-27). `weapon` indexes
/// `spec.weapons`; weapon 0 is the starting gun and never drops.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PickupDef {
    pub weapon: usize,
    pub pos: [f32; 2],
}

impl Default for PickupDef {
    fn default() -> Self {
        Self {
            weapon: 0,
            pos: [0.0, 0.0],
        }
    }
}

/// The drops. The rifle lies on the first hub's approach,
/// inside its clearing's edge where the road from spawn arrives.
/// The launcher — a disposable now, so the world stocks several —
/// waits at the mid-map crossroads south of the first hub, and on
/// the approach roads to the West Hollow and the two deep hubs:
/// the Pumpkin Hulk (hubs 1 and 4) is rocket-weak, and spending
/// a tube on it is the intended play. The shotgun lies on the
/// road south out of the first hub toward the crossroads — the
/// broom arrives just as the roads start carrying packs.
/// Appended last, like its weapon: pickup indices are save data.
fn default_pickups() -> Vec<PickupDef> {
    vec![
        PickupDef {
            weapon: 1,
            pos: [6.0, 68.0],
        },
        PickupDef {
            weapon: 2,
            pos: [5.0, -13.0],
        },
        PickupDef {
            weapon: 2,
            pos: [-38.0, 32.0],
        },
        PickupDef {
            weapon: 2,
            pos: [-24.0, -44.0],
        },
        PickupDef {
            weapon: 2,
            pos: [30.0, -50.0],
        },
        PickupDef {
            weapon: 3,
            pos: [-6.0, 22.0],
        },
    ]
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
    /// Motion variety (bundle ④, Saka 2026-11-28: bosses and
    /// trash moved identically and everyone swung the same slow
    /// overhead): every body in the forest carries the SAME six
    /// Mixamo clips, so a kind's motion identity is its playback
    /// rates — how fast its walk/run cycle turns over, how fast
    /// it swings, flinches and falls. The rates below are that
    /// table; 1.0 is the authored pace.
    /// Playback rate of the walk clip while closing / wandering.
    pub walk_rate: f32,
    /// Playback rate of the run clip while closing.
    pub run_rate: f32,
    /// Playback rate of the attack clip (the crowd's grabs
    /// restart the clip, so the rate also sets how much of the
    /// swing each grab shows).
    pub attack_rate: f32,
    /// Playback rate of the hit (flinch) clip.
    pub hit_rate: f32,
    /// Playback rate of the die clip.
    pub die_rate: f32,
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
            walk_rate: 1.0,
            run_rate: 1.0,
            attack_rate: 1.0,
            hit_rate: 1.0,
            die_rate: 1.0,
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
            // Dark re-grade: where slice 2 lifted the tints toward
            // white for a noon forest, the night variant crushes
            // them to corpse tones (moss-grey walker, pale runner,
            // deep-moss brute) that the moonlight then shades.
            tint: [118, 136, 112],
            // The shamble: a hair under the authored pace, a
            // plain swing, a plain fall — the baseline corpse.
            walk_rate: 0.9,
            attack_rate: 1.15,
            hit_rate: 1.1,
            ..RoleDef::default()
        },
        RoleDef {
            id: "runner".into(),
            glb: "assets/models/forest_fps/survivor_zombie.glb".into(),
            hp: 20.0,
            speed: 2.4,
            damage: 6.0,
            scale: 0.98,
            tint: [140, 130, 112],
            // Everything quickens: the run cycle spins up, the
            // swipe is a slash, the flinch snaps, it drops fast.
            run_rate: 1.2,
            attack_rate: 1.5,
            hit_rate: 1.35,
            die_rate: 1.15,
            ..RoleDef::default()
        },
        RoleDef {
            id: "brute".into(),
            glb: "assets/models/forest_fps/brute.glb".into(),
            hp: 160.0,
            speed: 0.9,
            damage: 20.0,
            scale: 1.25,
            tint: [102, 120, 98],
            hurt_radius: 0.62,
            height: 2.2,
            // The heavy: the walk lumbers at three-fifths pace
            // and the swing is THE slow overhead — the one Saka
            // named — kept as this kind's signature instead of
            // everyone's. It shrugs off hits and falls slowly.
            walk_rate: 0.62,
            attack_rate: 0.8,
            hit_rate: 0.85,
            die_rate: 0.8,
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
    /// Display name (English only, like the weapons).
    pub name: String,
    pub pos: [f32; 2],
    pub wave: [u32; 3],
}

impl Default for HubDef {
    fn default() -> Self {
        Self {
            name: String::new(),
            pos: [0.0, 0.0],
            wave: [0, 0, 0],
        }
    }
}

fn hub(name: &str, pos: [f32; 2], wave: [u32; 3]) -> HubDef {
    HubDef {
        name: name.into(),
        pos,
        wave,
    }
}

fn default_hubs() -> Vec<HubDef> {
    // Wave counts grew by half in the menu slice (Saka,
    // 2026-11-25: 「敵をもっとたくさん」): 85 bodies across the
    // five hub waves where 57 shipped before (+49%).
    vec![
        hub("South Glade", [0.0, 55.0], [9, 0, 0]),
        hub("West Hollow", [-70.0, 10.0], [12, 2, 0]),
        hub("Old Arch", [65.0, 25.0], [15, 3, 0]),
        hub("Northwest Deep", [-45.0, -70.0], [15, 4, 1]),
        hub("Great Tree Root", [55.0, -75.0], [18, 5, 1]),
    ]
}

/// One hub boss: game #3's three anchored bosses, adapted to
/// the forest (Saka, 2026-11-27: 「きょてんのボスを3作目の流用しよう
/// — あれだと強すぎるけど」). The designs ride over on the
/// brute's body, re-scaled and re-tinted per design; what makes
/// each itself is its attack shape and its weapon weakness —
/// city_action's element affinity, re-read as the FPS's three
/// guns. The numbers are re-tuned to this kit's DPS (the SMG
/// sustains ~59/shot-second through its reloads, the rifle and
/// the launcher more in bursts): the table HP below is tens of
/// seconds of focused fire, and each hub past the first scales
/// its boss by Balance `boss_hp_step`. Hub i fields design
/// i % 3, standing on the hub's crystal from the wave's start —
/// the anchor its wave defends.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BossDef {
    /// Display name (English only, game #3's own rule for its
    /// bosses: a new name never needs a font bake).
    pub name: String,
    /// Table HP, before the per-hub step.
    pub hp: f32,
    /// One strike's damage (a slam pays it to everyone in its
    /// radius at once).
    pub damage: f32,
    /// Stalk speed (m/s), before the pressure multiplier.
    pub speed: f32,
    /// Seconds between attack cycles (the windup rides inside
    /// the cycle's front, see `windup_secs`).
    pub attack_secs: f32,
    /// The strike's telegraph: the boss commits, then the hit
    /// lands this much later — the window the roll is for.
    pub windup_secs: f32,
    /// Walker scale over the brute body (its 2.2 m at x1.0).
    pub scale: f32,
    /// Albedo multiply: the design's corpse tone.
    pub tint: [u32; 3],
    /// Hurt radius at scale 1 (the sites multiply by `scale`,
    /// like a role's).
    pub hurt_radius: f32,
    /// The weapon (an index into `spec.weapons`) this boss is
    /// weak to, and the multiplier its hits pay.
    pub weak_weapon: usize,
    pub weak_mult: f32,
    /// Strikes per attack cycle (the Mutant's flurry: 3).
    pub grabs: u32,
    /// Above zero, the strike is a ground slam paying `damage`
    /// to the player anywhere inside this radius of the boss
    /// (the Hulk's smash, the Warrok's quake) instead of a
    /// single-target grab.
    pub slam_radius: f32,
    /// Above zero, the boss dashes at the player when the gap
    /// is inside this distance (the Warrok's charge), at
    /// `charge_speed`, once per `charge_cooldown`.
    pub charge_range: f32,
    pub charge_speed: f32,
    pub charge_cooldown: f32,
    /// The dash's telegraph (s): the boss holds its ground
    /// facing the player — legs churning, a warning disc
    /// burning under it — before it runs. The direction
    /// locks when the dash starts, at the player's position
    /// at that moment (city_action's charge rule).
    pub charge_windup: f32,
    /// The dash's near edge (m): inside this gap the boss
    /// walks and strikes instead — no point-blank dashes.
    pub charge_min_range: f32,
    /// The dash's longest run (s): the run ends by then even
    /// if the gap has not closed (it covers `charge_speed`
    /// times this much ground); ending inside strike reach
    /// flows straight into a strike cycle.
    pub charge_secs: f32,
    /// Seconds between the strikes of one attack cycle: the
    /// chain's tempo. The cycle's long recovery is what
    /// `attack_secs` leaves after the last strike lands.
    pub chain_gap: f32,
    /// The attack clip's playback rate per strike of the
    /// chain (the mixer's time scale): strike k plays at
    /// entry k, the last entry repeating; an empty table
    /// reads as all 1.0. Chains quicken as they go.
    pub chain_rates: Vec<f32>,
    /// Speed multiplier once the boss is under 40% HP (the
    /// late phase of game #3's tables).
    pub late_speed_mult: f32,
    /// Motion variety (bundle ④): a boss closes on the RUN
    /// clip, not the crowd brute's walk — the stalk is part of
    /// what makes a boss not a big trash mob — and this is its
    /// playback rate. The dash keeps its own tempos (the
    /// telegraph churn and the run's spin-up are untouched).
    pub stalk_rate: f32,
}

impl Default for BossDef {
    fn default() -> Self {
        Self {
            name: String::new(),
            hp: 900.0,
            damage: 14.0,
            speed: 1.4,
            attack_secs: 1.1,
            windup_secs: 0.5,
            scale: 1.35,
            tint: [255, 255, 255],
            hurt_radius: 0.55,
            weak_weapon: 0,
            weak_mult: 1.5,
            grabs: 1,
            slam_radius: 0.0,
            charge_range: 0.0,
            charge_speed: 7.0,
            charge_cooldown: 6.0,
            charge_windup: 0.55,
            charge_min_range: 0.0,
            charge_secs: 0.6,
            chain_gap: 0.35,
            chain_rates: Vec::new(),
            late_speed_mult: 1.2,
            stalk_rate: 1.0,
        }
    }
}

impl BossDef {
    /// The playback rate of strike `k` of the chain: the
    /// table's k-th entry, its last entry repeating, 1.0
    /// for an empty table.
    fn chain_rate(&self, k: u32) -> f32 {
        if self.chain_rates.is_empty() {
            1.0
        } else {
            self.chain_rates[(k as usize).min(self.chain_rates.len() - 1)]
        }
    }
}

fn default_bosses() -> Vec<BossDef> {
    vec![
        // The Mutant (city hp 720): the fast one. A three-
        // swipe flurry a cycle — the chain quickens strike by
        // strike and the cycle's rest is the recovery — plus
        // the longest, fastest dash of the three, quicker
        // again when bloodied; weak to the rifle — precision
        // pays against the flurry.
        BossDef {
            name: "MUTANT".into(),
            hp: 900.0,
            damage: 14.0,
            speed: 1.7,
            attack_secs: 1.45,
            windup_secs: 0.45,
            scale: 1.35,
            tint: [168, 142, 128],
            hurt_radius: 0.55,
            weak_weapon: 1,
            grabs: 3,
            chain_gap: 0.30,
            chain_rates: vec![1.15, 1.35, 1.55],
            charge_range: 12.0,
            charge_min_range: 4.5,
            charge_speed: 8.5,
            charge_windup: 0.5,
            charge_secs: 1.1,
            charge_cooldown: 4.5,
            late_speed_mult: 1.3,
            // The fast one stalks at the run's full pace.
            stalk_rate: 1.0,
            ..BossDef::default()
        },
        // The Pumpkin Hulk (city hp 880): the heavy one. Its
        // grab is a ground slam with a real radius and the
        // longest windup — the roll's whole reason to exist —
        // and the slam comes twice a cycle, the second beat
        // quicker; its dash is the shortest and slowest of
        // the three but lands in a slam; weak to the rocket,
        // whose splash it cannot shrug off.
        BossDef {
            name: "PUMPKIN HULK".into(),
            hp: 1250.0,
            damage: 24.0,
            speed: 1.25,
            attack_secs: 1.7,
            windup_secs: 0.65,
            scale: 1.25,
            tint: [198, 132, 70],
            hurt_radius: 0.6,
            weak_weapon: 2,
            slam_radius: 3.2,
            grabs: 2,
            chain_gap: 0.55,
            chain_rates: vec![1.1, 1.3],
            charge_range: 10.0,
            charge_min_range: 5.0,
            charge_speed: 7.5,
            charge_windup: 0.65,
            charge_secs: 1.0,
            charge_cooldown: 6.0,
            late_speed_mult: 1.15,
            // The heavy one lumbers even on the run clip.
            stalk_rate: 0.7,
            ..BossDef::default()
        },
        // The Warrok (city hp 1280): the wall. A quake wider
        // than the Hulk's slam, struck twice a cycle, and a
        // charge that closes a sniper's gap in a breath — now
        // with a readable gather before it runs, and a run
        // sized to the gap instead of a fixed half-second;
        // weak to the SMG — sustained fire is what cracks it.
        BossDef {
            name: "WARROK".into(),
            hp: 1700.0,
            damage: 30.0,
            speed: 1.1,
            attack_secs: 1.9,
            windup_secs: 0.6,
            scale: 1.6,
            tint: [122, 112, 152],
            hurt_radius: 0.7,
            weak_weapon: 0,
            slam_radius: 4.2,
            grabs: 2,
            chain_gap: 0.5,
            chain_rates: vec![1.0, 1.3],
            charge_range: 11.0,
            charge_min_range: 5.0,
            charge_speed: 8.0,
            charge_windup: 0.6,
            charge_secs: 1.15,
            charge_cooldown: 5.0,
            late_speed_mult: 1.25,
            // The wall advances like a siege engine.
            stalk_rate: 0.85,
            ..BossDef::default()
        },
    ]
}

/// One stray: a body shambling on a road between places, in no
/// hub's wave. The first two are the shipped pair on the spawn
/// road (the memo's kill-inside-15-seconds targets); the menu
/// slice added four more along the other approaches, so the
/// roads themselves are patrolled. Every home stands outside
/// every protected respawn radius there will ever be — the
/// spawn apron and each hub's checkpoint (a hub's zone only
/// switches on at its capture, but a stray must never make its
/// home where a zone can open); a test pins it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StrayDef {
    pub role: usize,
    pub pos: [f32; 2],
}

impl Default for StrayDef {
    fn default() -> Self {
        Self {
            role: 0,
            pos: [0.0, 0.0],
        }
    }
}

fn stray(role: usize, pos: [f32; 2]) -> StrayDef {
    StrayDef { role, pos }
}

fn default_strays() -> Vec<StrayDef> {
    vec![
        stray(0, [3.0, 84.0]),
        stray(0, [-9.0, 80.0]),
        stray(0, [12.0, 76.0]),
        stray(1, [-9.0, 90.0]),
        stray(0, [-32.0, 48.0]),
        stray(1, [30.0, 64.0]),
        // The wasa-wasa pass (Saka, 2026-11-26): eight more, so
        // every road and the mid-field between hubs is walked.
        stray(0, [40.0, 95.0]),
        stray(0, [-45.0, 88.0]),
        stray(0, [58.0, 62.0]),
        stray(0, [-38.0, 20.0]),
        stray(1, [25.0, -8.0]),
        stray(0, [-8.0, -38.0]),
        stray(1, [88.0, -28.0]),
        stray(0, [-85.0, -45.0]),
    ]
}

/// One roaming pack: `count` bodies of one role milling around
/// a road point. The pack's anchor itself slowly circles its
/// home (Balance `pack_drift_*`), so the whole pack drifts
/// along the road instead of waiting on it — game #3's
/// wasa-wasa, on feet. Homes stand far outside every protected
/// respawn radius: even a member's full milling reach (drift +
/// wander) cannot carry it into a zone; a test pins it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PackDef {
    pub role: usize,
    pub pos: [f32; 2],
    pub count: u32,
}

impl Default for PackDef {
    fn default() -> Self {
        Self {
            role: 0,
            pos: [0.0, 0.0],
            count: 3,
        }
    }
}

fn pack(role: usize, pos: [f32; 2], count: u32) -> PackDef {
    PackDef { role, pos, count }
}

fn default_packs() -> Vec<PackDef> {
    vec![
        pack(0, [18.0, 30.0], 3),
        pack(0, [-52.0, -22.0], 4),
        pack(1, [42.0, -38.0], 3),
    ]
}

/// Where pack member `k` of pack `pi` spawns: ringed around
/// the pack point at ~2 m, golden-angle spread (the hub-wave
/// rule, at body distance). Shared by the roster build and
/// the protection test, so the two can never drift apart.
fn pack_member_home(p: &PackDef, pi: usize, k: u32) -> [f32; 2] {
    let ang = (k as f32) * 2.39996 + (pi as f32) * 1.1;
    let dist = 2.0 + ((k % 2) as f32) * 0.9;
    [p.pos[0] + ang.sin() * dist, p.pos[1] + ang.cos() * dist]
}

/// Where a healing item lies waiting in the world: one at the
/// edge of every hub's clearing, one at the great tree's plot
/// and one on the spawn road. Walking over one stocks it in
/// the inventory (the menu is where it is used).
fn default_heal_spots() -> Vec<[f32; 2]> {
    vec![
        [2.0, 88.0],
        [4.0, 47.0],
        [-62.0, 10.0],
        [57.0, 25.0],
        [-37.0, -70.0],
        [47.0, -75.0],
        [4.0, 1.0],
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
const FERN_TREE_GLB: &str = "assets/models/forest_fps/fern_tree.glb";
const CLIFF_GLB: &str = "assets/models/forest_fps/cliff.glb";
const LOG_GLB: &str = "assets/models/forest_fps/log.glb";
const TRUNK_GLB: &str = "assets/models/forest_fps/trunk.glb";
const CRYSTAL_GLB: &str = "assets/models/forest_fps/crystal.glb";
const ARCHWAY_GLB: &str = "assets/models/forest_fps/archway.glb";
// Kept from the shipped forest (shared dressing whose night read
// is already right): pebbles, the second log, the backdrop tree
// line, hub geodes and lantern stands. The stylised mushrooms (the
// single, the group and the undergrowth set) are GONE (Saka,
// 2026-11-27: 「キノコとか世界観と合わずシュール」) — their slots
// grow photoreal root clusters now (see PH_ROOT_CLUSTER_GLB
// below). They stay in forest_obby, whose candy world they fit.
// The stylised grass tufts (KayKit kk_grass1/2 and the
// undergrowth set's ur_grass) are likewise RETIRED from the dark
// forest (LOOKS slice, 2026-11-28): their flat vivid green read
// neon against the night grade, and the grass-2 meadow fields
// (see `meadow_fields`) plus the scanned PH_GRASS strips now do
// their job. Their old slots emit PH_GRASS_GLB below, consuming
// the same RNG draws, so no other placement moved.
const PEBBLES_GLB: &str = "assets/models/forest_fps/pebbles.glb";
const LOG2_GLB: &str = "assets/models/forest_fps/log2.glb";
const BG_TREES_GLB: &str = "assets/models/forest_fps/bg_trees.glb";
const GEODE_GLB: &str = "assets/models/forest_fps/geode.glb";
const LANTERN_GLB: &str = "assets/models/forest_fps/lantern_stand.glb";
// The dark variant's own stock: photoreal CC0 scans (Poly Haven,
// converted from their 1k glTF via tools/convert_model.py: a
// retained master plus this derived web form, normal/ORM chains
// kept, per-role texture caps, stepwise tri budgets — see
// assets/LEDGER.json). Native heights are the
// scans' measured bounds in metres; the scatter passes calibrate
// each swap by the ratio of native heights, exactly as slice 2
// did, so every slot keeps its predecessor's stature and the
// sim's cylinders never move.
const PH_FIR_GLB: &str = "assets/models/forest_fps_dark/ph_fir_tree.glb";
const PH_ISLAND_GLB: &str = "assets/models/forest_fps_dark/ph_island_tree.glb";
const PH_SEARSIA_GLB: &str = "assets/models/forest_fps_dark/ph_searsia.glb";
const PH_FIR_SAPLING_GLB: &str = "assets/models/forest_fps_dark/ph_fir_sapling.glb";
const PH_PINE_SAPLING_GLB: &str = "assets/models/forest_fps_dark/ph_pine_sapling.glb";
const PH_SHRUB_GLB: &str = "assets/models/forest_fps_dark/ph_shrub.glb";
const PH_ROCK_FACE_GLB: &str = "assets/models/forest_fps_dark/ph_rock_face.glb";
const PH_BOULDER_GLB: &str = "assets/models/forest_fps_dark/ph_boulder.glb";
const PH_ROCK_MOSS1_GLB: &str = "assets/models/forest_fps_dark/ph_rock_moss1.glb";
const PH_ROCK_MOSS2_GLB: &str = "assets/models/forest_fps_dark/ph_rock_moss2.glb";
const PH_DEAD_TRUNK_GLB: &str = "assets/models/forest_fps_dark/ph_dead_trunk.glb";
const PH_STUMP_GLB: &str = "assets/models/forest_fps_dark/ph_stump.glb";
const PH_FERN_GLB: &str = "assets/models/forest_fps_dark/ph_fern.glb";
const PH_MOSS_GLB: &str = "assets/models/forest_fps_dark/ph_moss.glb";
const PH_GRASS_GLB: &str = "assets/models/forest_fps_dark/ph_grass.glb";
const PH_ROOTS_GLB: &str = "assets/models/forest_fps_dark/ph_roots.glb";
// The mushroom slots' replacements (weapons/world-fit slice,
// 2026-11-27): Poly Haven root clusters from the same
// verdant_trail collection as the rest of the dark set —
// photogrammetry root tangles and bark debris, converted
// through the same standard route (see the ledger's
// polyhaven-forest-dark-models entry).
const PH_ROOT_CLUSTER_GLB: &str = "assets/models/forest_fps_dark/ph_root_cluster.glb";
const PH_ROOT_CLUSTER2_GLB: &str = "assets/models/forest_fps_dark/ph_root_cluster2.glb";
// S6 foliage companions: the leaf / needle cards of the mixed
// scans, split into their own GLB at conversion time so the cards
// carry their own alpha sentinel (a merged mesh keeps only one
// `alpha_cut`, and the opaque trunk part always won it). The
// companion rides at the parent scatter's exact transform and is
// the piece that opts into alpha-tested shadows; the parent GLB
// keeps the opaque parts only.
const PH_FIR_TREE_FOLIAGE_GLB: &str = "assets/models/forest_fps_dark/ph_fir_tree_foliage.glb";
const PH_ISLAND_FOLIAGE_GLB: &str = "assets/models/forest_fps_dark/ph_island_tree_foliage.glb";
const PH_SEARSIA_FOLIAGE_GLB: &str = "assets/models/forest_fps_dark/ph_searsia_foliage.glb";
const PH_PINE_SAPLING_FOLIAGE_GLB: &str =
    "assets/models/forest_fps_dark/ph_pine_sapling_foliage.glb";

/// The split companion GLB for a mixed opaque+foliage scan, if
/// the model has one.
fn foliage_companion(glb: &str) -> Option<&'static str> {
    match glb {
        PH_FIR_GLB => Some(PH_FIR_TREE_FOLIAGE_GLB),
        PH_ISLAND_GLB => Some(PH_ISLAND_FOLIAGE_GLB),
        PH_SEARSIA_GLB => Some(PH_SEARSIA_FOLIAGE_GLB),
        PH_PINE_SAPLING_GLB => Some(PH_PINE_SAPLING_FOLIAGE_GLB),
        _ => None,
    }
}

/// Single-mesh foliage whose own GLB is all alpha cards (fern,
/// shrub, grass, moss): the model itself opts into alpha-tested
/// shadows. The split parents above do NOT — their cards ride
/// the companion. (ph_fir_sapling is not here: its twigs are
/// OPAQUE in the shipped GLB, no alpha to test against.)
fn foliage_shadow_alpha(glb: &str) -> bool {
    matches!(glb, PH_FERN_GLB | PH_SHRUB_GLB | PH_GRASS_GLB | PH_MOSS_GLB)
}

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
    // run orients by. (The shipped forest's Synty giant is 83 m
    // tall native and stands ~46 m at 0.55; the dark variant's
    // photoreal fir is 18.9 m native, so 2.2 puts it at ~42 m —
    // grand, not absurd. All scales in this table are calibrated
    // against the models' measured bounds.)
    push(
        PH_FIR_GLB,
        "sphere",
        [64, 110, 58],
        [0.0, -5.0],
        2.2,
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
                    // The mushroom slot grows a photoreal
                    // root cluster now (the world-fit audit,
                    // 2026-11-27): the scan is 4.1 m wide
                    // natively, so ~half scale keeps the slot's
                    // old stature as a floor tangle.
                    let s = 0.45 + rng_f32(&mut st) * 0.2;
                    push(
                        PH_ROOT_CLUSTER_GLB,
                        "sphere",
                        [110, 88, 58],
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
    // Dark variety: the slice-2 re-skin pass, taken all the way.
    // EVERY canopy, cliff, trunk and log slot trades its stylised
    // body for a photoreal scan. Positions, radii and heights
    // (the sim's cylinders) do not move — only the model and its
    // visual scale change, the scale re-calibrated by the ratio
    // of native heights (measured: tree_large 44.32, tree_medium
    // 15.20, fern_tree 4.27, cliff 9.15, trunk 40.25, log 8.87
    // long; fir 18.94, island 3.41, searsia 2.34, saplings 1.30,
    // rock face 3.56, dead trunk 3.05 long) so each swap keeps
    // its predecessor's stature.
    let (mut n_large, mut n_medium, mut n_fern) = (0usize, 0usize, 0usize);
    for s in out.iter_mut() {
        let swap: Option<(&str, f32)> = if s.glb == TREE_LARGE_GLB {
            let k = n_large;
            n_large += 1;
            match k % 4 {
                0 => Some((PH_FIR_GLB, 44.32 / 18.94)),
                1 => Some((PH_ISLAND_GLB, 44.32 / 3.41)),
                2 => Some((PH_FIR_SAPLING_GLB, 44.32 / 1.30)),
                _ => Some((PH_SEARSIA_GLB, 44.32 / 2.34)),
            }
        } else if s.glb == TREE_MEDIUM_GLB {
            let k = n_medium;
            n_medium += 1;
            match k % 5 {
                0 => Some((PH_PINE_SAPLING_GLB, 15.20 / 1.30)),
                1 => Some((PH_FIR_SAPLING_GLB, 15.20 / 1.30)),
                // Diet pass: every fifth medium slot keeps its
                // cheap Synty body (7k tris, moonlight-tinted like
                // everything else) — at fog range it reads as one
                // more dark canopy and costs a fifth of a scan.
                2 => None,
                3 => Some((PH_SEARSIA_GLB, 15.20 / 2.34)),
                _ => Some((PH_FIR_GLB, 15.20 / 18.94)),
            }
        } else if s.glb == FERN_TREE_GLB {
            let k = n_fern;
            n_fern += 1;
            match k % 5 {
                0 => Some((PH_FIR_SAPLING_GLB, 4.27 / 1.30)),
                1 => Some((PH_PINE_SAPLING_GLB, 4.27 / 1.30)),
                2 => Some((PH_SEARSIA_GLB, 4.27 / 2.34)),
                // Diet pass: every fifth fern slot likewise keeps
                // its 1.6k-tri Synty body.
                4 => None,
                _ => Some((PH_ISLAND_GLB, 4.27 / 3.41)),
            }
        } else if s.glb == CLIFF_GLB {
            // Every cliff slot takes the rock face: the mossy
            // rock sets are too low for the slot's 8 m occlusion
            // cylinder, so they work the non-occluding passes
            // (feature, ring) instead.
            Some((PH_ROCK_FACE_GLB, 9.15 / 3.56))
        } else if s.glb == TRUNK_GLB {
            Some((PH_FIR_SAPLING_GLB, 40.25 / 1.30))
        } else if s.glb == LOG_GLB {
            // The fallen photogrammetry trunk, length-matched.
            Some((PH_DEAD_TRUNK_GLB, 8.87 / 3.05))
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
    // root clusters, pebbles, moss) so the floor reads as a forest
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
                        // The bush slots grow the photoreal fern
                        // (width-matched: Synty fern 2.42 m wide,
                        // the scan 1.97 m).
                        let s = 0.68 + rng_f32(&mut st) * 0.37;
                        push2(PH_FERN_GLB, [80, 130, 66], [x, z], s, yaw);
                    } else if pick < 0.30 {
                        // Leaf litter becomes a moss scan patch
                        // (0.22 m native, width-matched).
                        let s = 6.5 + rng_f32(&mut st) * 2.6;
                        push2(PH_MOSS_GLB, [84, 126, 62], [x, z], s, yaw);
                    } else if pick < 0.48 {
                        // The retired KayKit tuft slots grow the
                        // scanned grass strip instead (same draws).
                        if rng_f32(&mut st) < 0.5 {
                            let s = 0.55 + rng_f32(&mut st) * 0.25;
                            push2(PH_GRASS_GLB, [96, 128, 70], [x, z], s, yaw);
                        } else {
                            let s = 0.45 + rng_f32(&mut st) * 0.2;
                            push2(PH_GRASS_GLB, [96, 128, 70], [x, z], s, yaw);
                        }
                    } else if pick < 0.60 {
                        let s = 1.1 + rng_f32(&mut st) * 0.5;
                        push2(PH_FERN_GLB, [80, 130, 66], [x, z], s, yaw);
                    } else if pick < 0.70 {
                        let s = 7.7 + rng_f32(&mut st) * 2.8;
                        push2(PH_MOSS_GLB, [84, 126, 62], [x, z], s, yaw);
                    } else if pick < 0.78 {
                        // No cheerful flowers in the dark forest:
                        // the flower slots grow a low photoreal
                        // shrub strip instead.
                        let s = 0.55 + rng_f32(&mut st) * 0.2;
                        push2(PH_SHRUB_GLB, [120, 130, 100], [x, z], s, yaw);
                    } else if pick < 0.86 {
                        // The detail pass's mushroom slots grow
                        // root clusters too: the flat root mat,
                        // or the tangle small (the world-fit
                        // audit, 2026-11-27).
                        if rng_f32(&mut st) < 0.5 {
                            let s = 0.8 + rng_f32(&mut st) * 0.5;
                            push2(PH_ROOT_CLUSTER2_GLB, [110, 88, 58], [x, z], s, yaw);
                        } else {
                            let s = 0.3 + rng_f32(&mut st) * 0.15;
                            push2(PH_ROOT_CLUSTER_GLB, [110, 88, 58], [x, z], s, yaw);
                        }
                    } else if pick < 0.93 {
                        let s = 2.4 + rng_f32(&mut st) * 1.0;
                        push2(PEBBLES_GLB, [140, 134, 120], [x, z], s, yaw);
                    } else {
                        // The moss slots take the scanned grass
                        // strip (5.6 m of tufts, width-matched to
                        // the Synty moss patch's 5.15 m).
                        let s = 0.55 + rng_f32(&mut st) * 0.32;
                        push2(PH_GRASS_GLB, [96, 128, 70], [x, z], s, yaw);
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
                            let s = 2.2 + rng_f32(&mut st) * 0.7;
                            push2(PH_ROOTS_GLB, [110, 88, 58], [x, z], s, yaw);
                        }
                        1 => {
                            let s = 0.75 + rng_f32(&mut st) * 0.25;
                            push2(LOG2_GLB, [120, 96, 62], [x, z], s, yaw);
                        }
                        2 => {
                            let s = 0.72 + rng_f32(&mut st) * 0.22;
                            push2(PH_STUMP_GLB, [116, 94, 62], [x, z], s, yaw);
                        }
                        3 => {
                            let s = 1.7 + rng_f32(&mut st) * 0.6;
                            push2(PH_BOULDER_GLB, [128, 122, 110], [x, z], s, yaw);
                        }
                        _ => {
                            let s = 0.3 + rng_f32(&mut st) * 0.1;
                            push2(PH_ROCK_FACE_GLB, [132, 126, 114], [x, z], s, yaw);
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
                    let s = 0.85 + rng_f32(&mut st) * 0.25;
                    push2(PH_FIR_GLB, [52, 96, 50], pos, s, yaw);
                }
                1 => {
                    let s = 4.5 + rng_f32(&mut st) * 1.7;
                    push2(PH_ISLAND_GLB, [58, 104, 52], pos, s, yaw);
                }
                2 => {
                    let s = 6.4 + rng_f32(&mut st) * 2.5;
                    push2(PH_SEARSIA_GLB, [62, 108, 54], pos, s, yaw);
                }
                3 => {
                    let s = 11.8 + rng_f32(&mut st) * 3.4;
                    push2(PH_PINE_SAPLING_GLB, [54, 100, 52], pos, s, yaw);
                }
                4 => {
                    let s = 0.8 + rng_f32(&mut st) * 0.25;
                    push2(PH_FIR_GLB, [66, 116, 56], pos, s, yaw);
                }
                _ => {
                    let s = 4.4 + rng_f32(&mut st) * 1.5;
                    push2(PH_ISLAND_GLB, [60, 106, 54], pos, s, yaw);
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
        // The ring's rocky outcrops become wide, low banks of
        // mossy photogrammetry rock (the sets are 8 m wide
        // clusters natively).
        let s = 2.7 + rng_f32(&mut st) * 1.1;
        if k % 2 == 0 {
            push2(PH_ROCK_MOSS1_GLB, [128, 118, 104], pos, s, yaw);
        } else {
            push2(PH_ROCK_MOSS2_GLB, [128, 118, 104], pos, s, yaw);
        }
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
                let s = 0.6 + rng_f32(st) * 0.4;
                emit(PH_FERN_GLB, [80, 130, 66], s);
            } else if pick < 0.44 {
                // The retired KayKit tuft slots grow the scanned
                // grass strip instead (same draws).
                if rng_f32(st) < 0.5 {
                    let s = 0.55 + rng_f32(st) * 0.25;
                    emit(PH_GRASS_GLB, [96, 128, 70], s);
                } else {
                    let s = 0.45 + rng_f32(st) * 0.2;
                    emit(PH_GRASS_GLB, [96, 128, 70], s);
                }
            } else if pick < 0.60 {
                let s = 6.0 + rng_f32(st) * 2.7;
                emit(PH_MOSS_GLB, [84, 126, 62], s);
            } else if pick < 0.72 {
                // The retired undergrowth tuft slot, likewise.
                let s = 0.55 + rng_f32(st) * 0.2;
                emit(PH_GRASS_GLB, [96, 128, 70], s);
            } else if pick < 0.82 {
                let s = 0.55 + rng_f32(st) * 0.2;
                emit(PH_SHRUB_GLB, [120, 130, 100], s);
            } else if pick < 0.91 {
                let s = 1.8 + rng_f32(st) * 0.8;
                emit(PEBBLES_GLB, [140, 134, 120], s);
            } else {
                let s = 0.85 + rng_f32(st) * 0.45;
                emit(PH_BOULDER_GLB, [128, 122, 110], s);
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

/// Distance from a point to the segment a→c in the XZ plane
/// (the ground-tile pass's helper, shared with the meadow table).
fn dist_point_segment(px: f32, pz: f32, a: [f32; 2], c: [f32; 2]) -> f32 {
    let (abx, abz) = (c[0] - a[0], c[1] - a[1]);
    let t = (((px - a[0]) * abx + (pz - a[1]) * abz) / (abx * abx + abz * abz).max(1.0))
        .clamp(0.0, 1.0);
    let (qx, qz) = (a[0] + abx * t, a[1] + abz * t);
    ((px - qx) * (px - qx) + (pz - qz) * (pz - qz)).sqrt()
}

/// The LOOKS slice's meadow (2026-11-28): grass-2 fields tiled
/// over the whole play square in 10 m cells, zoned by distance to
/// the nearest hub and to the spawn→hub paths (the routes the
/// ground tiles already paint as dirt). The night grade's two
/// tints: a deep green and a moonlit pale, mixed 70/30 — NOT the
/// garden's daytime straw. Zone table (density at the max tier,
/// before the tier's `density_scale`):
///
/// - hub core (< 12 m) and path core (< 5 m): NO field — the
///   clearings and the dirt routes stay bare and readable.
/// - hub fringe (12–20 m): 8/m² at 0.34–0.62 m — the wave rings
///   stand here (13–21 m); knee-high cover silhouettes a 1.8 m
///   walker without ever hiding it.
/// - path shoulder (5–9 m): 6.5/m² at 0.45–0.82 m — the meadow
///   feel along every route, off the walkable dirt itself.
/// - forest near (path < 18 m or hub < 27 m): 3.6/m² at
///   0.55–1.05 m — the full waist-high firefly class where the
///   player actually looks.
/// - deep forest (everything else): 0.85/m² at 0.50–0.98 m — a
///   sparse understorey over the ground scans; past the fog band
///   density buys nothing.
///
/// Total at the max tier ≈ 120k blades; lower tiers scale the
/// rate by the same atmo share that thins the scatter, so a thin
/// tier is the same meadow, sparser (the garden's rule).
fn meadow_fields(hubs: &[HubDef], density_scale: f32) -> Vec<crate::world_doc::GrassField> {
    let spawn = [0.0f32, 102.0];
    let mut fields = Vec::new();
    let mut seed = 9100u32;
    for ix in 0..24 {
        for iz in 0..24 {
            let cx = -115.0 + ix as f32 * 10.0;
            let cz = -115.0 + iz as f32 * 10.0;
            let d_hub = hubs
                .iter()
                .map(|h| (cx - h.pos[0]).hypot(cz - h.pos[1]))
                .fold(f32::INFINITY, f32::min);
            let d_path = hubs
                .iter()
                .map(|h| dist_point_segment(cx, cz, spawn, h.pos))
                .fold(f32::INFINITY, f32::min);
            if d_hub < 12.0 || d_path < 5.0 {
                continue;
            }
            let (density, height, width, sway) = if d_hub < 20.0 {
                (8.0, [0.34, 0.62], 0.060, 0.040)
            } else if d_path < 9.0 {
                (6.5, [0.45, 0.82], 0.075, 0.055)
            } else if d_path < 18.0 || d_hub < 27.0 {
                (3.6, [0.55, 1.05], 0.085, 0.065)
            } else {
                (0.85, [0.50, 0.98], 0.090, 0.060)
            };
            seed += 1;
            fields.push(crate::world_doc::GrassField {
                center: [cx, 0.0, cz],
                size: [10.0, 10.0],
                density: density * density_scale,
                height,
                width,
                color: [70, 116, 56],
                color2: [148, 168, 128],
                mix: 0.30,
                sway,
                seed,
                avoid: Vec::new(),
            });
        }
    }
    fields
}

// GAME: the whole spec. Every field has a default, unknown keys are an error.

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ForestFpsDarkSpec {
    pub id: String,
    pub title: String,
    pub seed: u32,
    pub balance: Balance,
    pub weapons: Vec<WeaponDef>,
    /// Dropped weapons waiting in the world (the pickup rule).
    #[serde(default = "default_pickups")]
    pub pickups: Vec<PickupDef>,
    pub roles: Vec<RoleDef>,
    /// The hub bosses: game #3's three designs (see `BossDef`).
    /// Hub i fields design i % 3 at table HP x (1 + step x i).
    #[serde(default = "default_bosses")]
    pub bosses: Vec<BossDef>,
    pub hubs: Vec<HubDef>,
    /// Bodies on the roads, in no hub's wave.
    #[serde(default = "default_strays")]
    pub strays: Vec<StrayDef>,
    /// Roaming packs on the roads: small groups that mill
    /// around a drifting anchor (the wasa-wasa pass).
    #[serde(default = "default_packs")]
    pub packs: Vec<PackDef>,
    /// Placed healing items (one stock each, per run).
    #[serde(default = "default_heal_spots")]
    pub heal_spots: Vec<[f32; 2]>,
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

impl Default for ForestFpsDarkSpec {
    fn default() -> Self {
        let hubs = default_hubs();
        Self {
            id: GAME_ID.into(),
            title: "Forest FPS: DARK".into(),
            seed: 7,
            balance: Balance::default(),
            weapons: default_weapons(),
            pickups: default_pickups(),
            roles: default_roles(),
            bosses: default_bosses(),
            scatter: default_scatter(7, &hubs),
            hubs,
            strays: default_strays(),
            packs: default_packs(),
            heal_spots: default_heal_spots(),
            audio: Some(json!({"enabled": false})),
        }
    }
}

impl ForestFpsDarkSpec {
    pub fn from_value(v: &Value) -> Result<Self, String> {
        let spec: Self =
            serde_json::from_value(v.clone()).map_err(|e| format!("forest_fps_dark spec: {e}"))?;
        spec.validate()?;
        Ok(spec)
    }

    pub fn validate(&self) -> Result<(), String> {
        let b = &self.balance;
        if b.play_half < 60.0 || b.player_hp <= 0.0 {
            return Err("forest_fps_dark: bad balance (play_half / player_hp)".into());
        }
        if self.weapons.len() != 4 {
            return Err(format!(
                "forest_fps_dark: ships exactly 4 weapons, got {}",
                self.weapons.len()
            ));
        }
        let rockets = self.weapons.iter().filter(|w| w.kind == "rocket").count();
        if rockets != 1 {
            return Err("forest_fps_dark: exactly one weapon must be the rocket launcher".into());
        }
        for (i, p) in self.pickups.iter().enumerate() {
            if p.weapon == 0 || p.weapon >= self.weapons.len() {
                return Err(format!(
                    "forest_fps_dark: pickups[{i}] must drop a non-starting weapon"
                ));
            }
            if p.pos[0].abs() > b.play_half || p.pos[1].abs() > b.play_half {
                return Err(format!(
                    "forest_fps_dark: pickups[{i}] sits outside the map"
                ));
            }
        }
        for (i, w) in self.weapons.iter().enumerate() {
            if w.glb.is_empty() || w.mag == 0 || w.damage <= 0.0 || w.interval <= 0.0 {
                return Err(format!("forest_fps_dark: weapons[{i}] is incomplete"));
            }
            if w.kind != "hitscan" && w.kind != "rocket" {
                return Err(format!("forest_fps_dark: weapons[{i}] kind {:?}", w.kind));
            }
            if w.falloff_start < 0.0
                || w.falloff_end < w.falloff_start
                || !(0.0..=1.0).contains(&w.falloff_min_frac)
                || w.falloff_min_frac <= 0.0
            {
                return Err(format!(
                    "forest_fps_dark: weapons[{i}] has a bad range band"
                ));
            }
            if w.pellets == 0 || w.pellets > 32 || (w.pellets > 1 && w.spread <= 0.0) {
                return Err(format!(
                    "forest_fps_dark: weapons[{i}] has a bad pellet count"
                ));
            }
        }
        if self.roles.len() != 3 {
            return Err(format!(
                "forest_fps_dark: exactly 3 enemy roles, got {}",
                self.roles.len()
            ));
        }
        for (i, r) in self.roles.iter().enumerate() {
            if r.glb.is_empty() || r.hp <= 0.0 || r.speed <= 0.0 {
                return Err(format!("forest_fps_dark: roles[{i}] is incomplete"));
            }
            if !(r.walk_rate > 0.0
                && r.run_rate > 0.0
                && r.attack_rate > 0.0
                && r.hit_rate > 0.0
                && r.die_rate > 0.0)
            {
                return Err(format!("forest_fps_dark: roles[{i}] has a bad clip rate"));
            }
        }
        if self.bosses.len() != 3 {
            return Err(format!(
                "forest_fps_dark: exactly 3 boss designs, got {}",
                self.bosses.len()
            ));
        }
        for (i, bd) in self.bosses.iter().enumerate() {
            if bd.name.is_empty() || bd.hp <= 0.0 || bd.speed <= 0.0 || bd.damage <= 0.0 {
                return Err(format!("forest_fps_dark: bosses[{i}] is incomplete"));
            }
            if bd.weak_weapon >= self.weapons.len() || bd.weak_mult < 1.0 {
                return Err(format!("forest_fps_dark: bosses[{i}] has a bad weakness"));
            }
            if bd.grabs == 0
                || bd.attack_secs <= 0.0
                || bd.windup_secs < 0.0
                || bd.chain_gap <= 0.0
                || bd.chain_rates.iter().any(|r| *r <= 0.0)
                || bd.stalk_rate <= 0.0
            {
                return Err(format!("forest_fps_dark: bosses[{i}] has a bad attack"));
            }
            if bd.charge_range > 0.0
                && (bd.charge_min_range < 0.0
                    || bd.charge_min_range >= bd.charge_range
                    || bd.charge_speed <= 0.0
                    || bd.charge_windup < 0.0
                    || bd.charge_secs <= 0.0
                    || bd.charge_cooldown < 0.0)
            {
                return Err(format!("forest_fps_dark: bosses[{i}] has a bad charge"));
            }
        }
        if b.enemy_hp_mult < 1.0 || b.headshot_mult < 1.0 || !(0.0..1.0).contains(&b.head_frac) {
            return Err("forest_fps_dark: bad combat multipliers".into());
        }
        if b.press_speed_mult < 1.0 || b.aggro_secs <= 0.0 || b.alarm_radius < 0.0 {
            return Err("forest_fps_dark: bad pressure numbers".into());
        }
        if b.roll_secs <= 0.0
            || b.roll_speed <= 0.0
            || b.roll_iframe_secs < 0.0
            || b.roll_iframe_secs > b.roll_secs
            || b.roll_cooldown < 0.0
        {
            return Err("forest_fps_dark: bad roll numbers".into());
        }
        if self.hubs.len() != 5 {
            return Err(format!(
                "forest_fps_dark: exactly 5 hubs, got {}",
                self.hubs.len()
            ));
        }
        for (i, h) in self.hubs.iter().enumerate() {
            if h.pos[0].abs() > b.play_half || h.pos[1].abs() > b.play_half {
                return Err(format!("forest_fps_dark: hubs[{i}] sits outside the map"));
            }
            if h.wave.iter().sum::<u32>() == 0 {
                return Err(format!("forest_fps_dark: hubs[{i}] has an empty wave"));
            }
        }
        for (i, s) in self.strays.iter().enumerate() {
            if s.role >= self.roles.len() {
                return Err(format!("forest_fps_dark: strays[{i}] has no such role"));
            }
            if s.pos[0].abs() > b.play_half || s.pos[1].abs() > b.play_half {
                return Err(format!("forest_fps_dark: strays[{i}] sits outside the map"));
            }
        }
        for (i, p) in self.packs.iter().enumerate() {
            if p.role >= self.roles.len() {
                return Err(format!("forest_fps_dark: packs[{i}] has no such role"));
            }
            if p.pos[0].abs() > b.play_half || p.pos[1].abs() > b.play_half {
                return Err(format!("forest_fps_dark: packs[{i}] sits outside the map"));
            }
            if p.count == 0 || p.count > 6 {
                return Err(format!("forest_fps_dark: packs[{i}] has a bad count"));
            }
        }
        if b.wander_radius <= 0.0 || b.wander_speed <= 0.0 || b.pack_drift_period <= 0.0 {
            return Err("forest_fps_dark: bad wander numbers".into());
        }
        for (i, p) in self.heal_spots.iter().enumerate() {
            if p[0].abs() > b.play_half || p[1].abs() > b.play_half {
                return Err(format!(
                    "forest_fps_dark: heal_spots[{i}] sits outside the map"
                ));
            }
        }
        if !(0.0..=1.0).contains(&b.heal_drop_chance) || b.heal_amount <= 0.0 || b.turn_rate <= 0.0
        {
            return Err("forest_fps_dark: bad heal / turn numbers".into());
        }
        if b.protect_radius <= 0.0 || b.respawn_grace_secs < 0.0 || b.stall_retreat_secs <= 0.0 {
            return Err("forest_fps_dark: bad protection numbers".into());
        }
        if self.scatter.len() < 40 {
            return Err(format!(
                "forest_fps_dark: the forest is too sparse ({} pieces)",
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
    /// Owned weapons (the pickup rule). Absent in older saves:
    /// the struct-level default leaves it empty, which the loader
    /// reads as "only the starting gun". For the rocket the flag
    /// reads HELD (the disposable special item); a v1 save that
    /// owns it converts once to held with a full cartridge.
    /// Weapons only ever APPEND to the spec (indices are save
    /// data), so a shorter vector from an older build pads with
    /// "not owned" — the v3 migration when the shotgun landed.
    owned: Vec<bool>,
    /// Taken world drops, parallel to `spec.pickups` (v2;
    /// absent in v1 saves, which read as nothing taken). The
    /// same append-only padding applies on load.
    pickups_taken: Vec<bool>,
    pos: [f32; 2],
    clears: u32,
    best_secs: Option<f32>,
    /// Healing items in the inventory. The menu slice's field;
    /// saves written before it default to none.
    heals: u32,
}

impl Default for Save {
    fn default() -> Self {
        Self {
            v: 1,
            captured: Vec::new(),
            hp: 0.0,
            weapon: 0,
            ammo: Vec::new(),
            owned: Vec::new(),
            pickups_taken: Vec::new(),
            pos: [0.0, 102.0],
            clears: 0,
            best_secs: None,
            heals: 0,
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
    /// The HP this body entered the field with (the bar's top,
    /// and what a respawn restores): role HP x the crowd
    /// multiplier, or the boss table x the hub step.
    hp_max: f32,
    /// The boss design this body carries (an index into
    /// `spec.bosses`), for the hub anchors; None for the crowd.
    /// The body underneath is the brute role's.
    boss: Option<usize>,
    /// Seconds of aggro left: while it runs the body hunts
    /// regardless of the wake/sleep radii (it was shot, or a
    /// neighbour was — see `damage_enemy`).
    aggro_t: f32,
    /// Seconds this body has spent held by the zone rule:
    /// aggroed and wanting in, but the player stands inside a
    /// protected zone it may not enter. Past the Balance stall
    /// limit the body gives up and falls back (see
    /// `retreating`) — a body pinned where it froze was a free
    /// kill (the hub-farming fix, Saka 2026-11-28).
    stall_t: f32,
    /// True while the body is falling back to its post after
    /// the zone rule held it past the stall limit: it does not
    /// re-approach while the player stays inside the zone, and
    /// reaching the post ends the hunt for good.
    retreating: bool,
    /// The closest this body has yet come to its rally point
    /// on the current fall-back: the retreat branch reads it
    /// to tell a long road home (steady progress, take as
    /// long as it takes) from an unreachable post (no
    /// progress at all — the direct line crosses a zone).
    retreat_best: f32,
    /// A pass into the protected zones, earned by the player:
    /// a body the player shot while standing inside a zone —
    /// and the live neighbours that heard that shot's alarm —
    /// may enter and hunt there. Protection is a respawn
    /// shield, not a firing bunker. The pass lasts while the
    /// body's aggro lasts, and the respawn grace overrides it:
    /// while the grace runs no body enters, pass or not.
    zone_pass: bool,
    /// A boss strike in its windup: seconds until it lands,
    /// and how many strikes the cycle still owes after it
    /// (the Mutant's second swipe). Zero/empty for the crowd,
    /// whose grabs land the moment they are in range.
    strike_t: f32,
    strikes_left: u32,
    /// Which strike of the cycle is winding up (0-based):
    /// picks the strike's playback rate from the boss's
    /// chain table.
    strike_idx: u32,
    /// A boss dash in its telegraph: seconds until the boss
    /// runs. While it runs down the boss holds its ground.
    charge_windup_t: f32,
    /// A boss's charge: seconds of dash left, the locked
    /// direction it runs, and the cooldown before the next.
    charge_t: f32,
    charge_dir: [f32; 2],
    charge_cd: f32,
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
    /// Where this body belongs when it is not hunting: its
    /// spawn point. A pack member's effective anchor is its
    /// pack's (drifting) anchor instead — see `pack_anchor`.
    home: [f32; 2],
    /// The roaming pack this body belongs to, if any.
    pack: Option<usize>,
    /// Per-body xorshift stream for the wander picks: seeded
    /// by roster slot, so a run's milling replays exactly.
    seed: u32,
    /// The wander clock: seconds until the pause between
    /// picks ends (or a walk gives up and pauses instead).
    wander_t: f32,
    /// The point the body is currently milling toward.
    wander_target: [f32; 2],
    /// True while walking to `wander_target`; false while
    /// paused between picks.
    wandering: bool,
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
            hp_max: hp,
            boss: None,
            aggro_t: 0.0,
            stall_t: 0.0,
            retreating: false,
            retreat_best: f32::MAX,
            zone_pass: false,
            strike_t: 0.0,
            strikes_left: 0,
            strike_idx: 0,
            charge_windup_t: 0.0,
            charge_t: 0.0,
            charge_dir: [0.0, 1.0],
            charge_cd: 0.0,
            state: EState::Pending,
            awake: false,
            phase: 0.0,
            attack_cd: 0.0,
            anim_lock: 0.0,
            death_t: 0.0,
            clip: "idle".into(),
            mixer,
            home: [x, z],
            pack: None,
            seed: 1,
            wander_t: 0.0,
            wander_target: [x, z],
            wandering: false,
        }
    }

    fn set_clip(&mut self, name: &str, fade: f32) {
        if self.clip != name {
            self.clip = name.into();
            self.mixer.cross_fade_to(name, fade);
        }
    }

    /// Restart the current clip's clock: a chained strike
    /// swings fresh at its own rate instead of riding the
    /// first swing's tail.
    fn restart_clip(&mut self) {
        if let Some(c) = self.mixer.current.as_mut() {
            c.time = 0.0;
        }
        self.mixer.previous = None;
    }
}

/// The boss numbers the crowd does not have, copied out of
/// the design table for the per-enemy pass (the pass holds
/// the body mutably, so the table cannot ride along).
#[derive(Clone, Copy)]
struct BossNums {
    windup: f32,
    grabs: u32,
    slam: f32,
    late: f32,
    chain_gap: f32,
    /// Playback rate per strike of the chain, resolved from
    /// the design's table (last entry repeating).
    chain_rates: [f32; 8],
    charge_range: f32,
    charge_speed: f32,
    charge_cooldown: f32,
    charge_windup: f32,
    charge_min_range: f32,
    charge_secs: f32,
    /// Playback rate of the boss's closing (run) clip.
    stalk_rate: f32,
}

impl BossNums {
    fn of(bd: &BossDef) -> Self {
        let mut chain_rates = [1.0; 8];
        for (k, r) in chain_rates.iter_mut().enumerate() {
            *r = bd.chain_rate(k as u32);
        }
        Self {
            windup: bd.windup_secs,
            grabs: bd.grabs,
            slam: bd.slam_radius,
            late: bd.late_speed_mult,
            chain_gap: bd.chain_gap,
            chain_rates,
            charge_range: bd.charge_range,
            charge_speed: bd.charge_speed,
            charge_cooldown: bd.charge_cooldown,
            charge_windup: bd.charge_windup,
            charge_min_range: bd.charge_min_range,
            charge_secs: bd.charge_secs,
            stalk_rate: bd.stalk_rate,
        }
    }

    /// The playback rate of strike `k` of the chain.
    fn rate(&self, k: u32) -> f32 {
        self.chain_rates[(k as usize).min(self.chain_rates.len() - 1)]
    }
}

/// Start a boss's dash: the direction locks at the player
/// as they stand now, the run is sized to the gap (capped
/// by the design's longest dash), the cooldown is paid,
/// and the run clip spins up.
fn begin_charge(e: &mut Enemy, px: f32, pz: f32, t: &BossNums) {
    let (dx, dz) = (px - e.x, pz - e.z);
    let dist = (dx * dx + dz * dz).sqrt().max(1e-4);
    e.charge_dir = [dx / dist, dz / dist];
    e.charge_t = (dist / t.charge_speed.max(0.1)).clamp(0.2, t.charge_secs);
    e.charge_cd = t.charge_cooldown;
    e.mixer.time_scale = 1.6;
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
pub struct ForestFpsDark {
    spec: ForestFpsDarkSpec,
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
    /// The camera stick's finger (the twin-stick layout: the
    /// right thumb's stick, where the FIRE disc used to sit).
    cam_id: Option<u32>,
    /// Where the camera stick's base landed for this press.
    cam_base: (f32, f32),
    /// The camera finger's current position (the knob's draw).
    cam_finger: Option<(f32, f32)>,
    /// The camera finger's last position: drag deltas turn the
    /// eye from here.
    cam_last: (f32, f32),
    /// A press on the camera stick that may still become a tap
    /// (lock-on) if it ends quickly and near its start.
    cam_tap: Option<(u32, f32, f32, f32)>, // id, x, y, t
    /// A press outside both sticks and the FIRE button: it can
    /// only ever be a tap — dragging there turns nothing.
    tap_cand: Option<(u32, f32, f32, f32)>, // id, x, y, t
    fire_id: Option<u32>,
    host_fire: bool,
    /// The trigger state last step: a semi-auto weapon fires on
    /// the rising edge only.
    fire_prev: bool,
    live_pointers: Vec<u32>,
    // weapons
    weapon: usize,
    ammo: Vec<u32>,
    /// Which weapons are owned (the pickup rule: only the first
    /// at the start; the rest are picked up in the world and kept
    /// for good, across runs and reloads). The rocket is the one
    /// exception: its flag reads HELD, not owned — the launcher
    /// is a disposable special item (see `discard_rocket`), and
    /// the flag falls when its last shot leaves.
    owned: Vec<bool>,
    /// Which world drops have been taken, parallel to
    /// `spec.pickups`. A taken drop leaves the world for the
    /// rest of the run (and rides the save, so a reload cannot
    /// restock it).
    pickups_taken: Vec<bool>,
    /// The last non-rocket weapon readied: where the hands go
    /// back to when the launcher is spent.
    last_gun: usize,
    /// The pickup banner's clock and its text, set on a grant.
    pickup_t: f32,
    pickup_msg: String,
    /// The management menu is open: the run is paused through
    /// the GameFlow and the HUD is the menu screen alone.
    menu_open: bool,
    /// A press in flight on the menu screen: (id, x, y, t).
    menu_tap: Option<(u32, f32, f32, f32)>,
    /// A press in flight on the stick: if it ends quickly and
    /// close to where it began it was a tap, not a push — the
    /// stick claims the left half of the screen first, and taps
    /// there (an enemy, a weapon chip) must not be dropped.
    stick_tap: Option<(u32, f32, f32, f32)>,
    /// Auto-turn anchor: the world direction (yaw convention)
    /// the player committed to with the current stick push,
    /// while the yaw swings to face it. `None` = stick centred.
    turn_anchor: Option<f32>,
    /// The stick's angle relative to the yaw at anchor time;
    /// the push counts as the same push while it stays within
    /// a cone of this.
    anchor_beta: f32,
    /// Healing items in the inventory (the menu uses them).
    heals: u32,
    /// Placed healing spots already collected this run.
    heal_taken: Vec<bool>,
    /// Healing items dropped by kills, lying where they fell.
    heal_drops: Vec<[f32; 2]>,
    /// Drop-roll stream, seeded from the spec seed and advanced
    /// only on kills, so a run's drops are deterministic.
    rng: u32,
    fire_t: f32,
    /// Shots fired this session: rotates the shotgun's pellet
    /// pattern a step per shell, so the spray is never twice
    /// the same (and never touches the drop-roll stream).
    shots: u32,
    reload_t: f32,
    switch_t: f32,
    flash_t: f32,
    hitmark_t: f32,
    hurt_t: f32,
    /// The last grab's direction, relative to the view at the
    /// moment it landed (see `hurt_rel_angle`), and how long
    /// its on-screen marker still has to live. The marker is
    /// how a phone player knows something is behind them.
    hurt_dir: f32,
    hurt_dir_t: f32,
    /// The quick-turn button's finger, while it is down. The
    /// turn itself fires on the press; the field only keeps
    /// the press from falling through to the camera stick.
    turn_id: Option<u32>,
    /// Respawn grace left (seconds): while it runs, a grab
    /// cannot hurt the player. Set by `respawn`, ticked down
    /// in `step_play`. No visual of its own — the zone rule
    /// already keeps the checkpoint visibly clear; the grace
    /// only covers the first steps out of it.
    grace_t: f32,
    /// The dodge roll's clocks: dash time left, cooldown left,
    /// and the i-frame window left (set to Balance
    /// `roll_iframe_secs` at the press and ticked on its own
    /// clock, game #3's dodge semantics). `roll_dir` is the
    /// dash's locked world direction.
    roll_t: f32,
    roll_cd: f32,
    roll_safe_t: f32,
    roll_dir: [f32; 2],
    /// The ROLL chip's finger, while it is down: the roll fires
    /// on the press; the field only keeps the press from
    /// falling through to the move stick under it.
    roll_id: Option<u32>,
    /// The headshot marker's clock: while it runs, the
    /// hitmarker draws in the accent instead of plain ink.
    headmark_t: f32,
    /// The boss entrance beat (the shared part): started when
    /// a hub's boss first takes the field, stepped on real
    /// time in `step_play`. This kit takes the banner only —
    /// no slow motion: an FPS's trigger finger is not a
    /// turn-based beat's to borrow.
    boss_beat: crate::game_core::boss::EntranceBeat,
    /// The roster slot whose entrance the beat has played.
    boss_seen: Option<usize>,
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
    size: Cell<(f32, f32)>,
    /// Graphics-tier knobs (`quality.rs`), fed by
    /// `KitHost::quality_hints`. They default to the max tier's
    /// values so a doc built before the page installs a tier (and
    /// every native test) is the full scene; the session only ever
    /// moves them when the tier changes. Picture only: the sim
    /// (collision, occlusion, spawns) never reads either knob —
    /// it walks the spec's scatter, not the doc's.
    hint_atmo: f32,
    hint_particles: f32,
}

impl ForestFpsDark {
    pub fn new(spec: ForestFpsDarkSpec) -> Self {
        let mut flow = GameFlow::new(spec.id.clone());
        flow.title = spec.title.clone();
        flow.tagline = String::new();
        let ammo = spec.weapons.iter().map(|w| w.mag).collect();
        let owned = {
            let mut o = vec![false; spec.weapons.len()];
            if !o.is_empty() {
                o[0] = true;
            }
            o
        };
        let pickups_taken = vec![false; spec.pickups.len()];
        let rng_seed = spec.seed ^ 0x9E37_79B9;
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
            cam_id: None,
            cam_base: (0.0, 0.0),
            cam_finger: None,
            cam_last: (0.0, 0.0),
            cam_tap: None,
            tap_cand: None,
            fire_id: None,
            host_fire: false,
            fire_prev: false,
            live_pointers: Vec::new(),
            weapon: 0,
            ammo,
            owned,
            pickups_taken,
            last_gun: 0,
            pickup_t: 0.0,
            pickup_msg: String::new(),
            menu_open: false,
            menu_tap: None,
            stick_tap: None,
            turn_anchor: None,
            anchor_beta: 0.0,
            heals: 0,
            heal_taken: Vec::new(),
            heal_drops: Vec::new(),
            rng: rng_seed,
            fire_t: 0.0,
            shots: 0,
            reload_t: 0.0,
            switch_t: 0.0,
            flash_t: 0.0,
            hitmark_t: 0.0,
            hurt_t: 0.0,
            hurt_dir: 0.0,
            hurt_dir_t: 0.0,
            turn_id: None,
            grace_t: 0.0,
            roll_t: 0.0,
            roll_cd: 0.0,
            roll_safe_t: 0.0,
            roll_dir: [0.0, -1.0],
            roll_id: None,
            headmark_t: 0.0,
            boss_beat: crate::game_core::boss::EntranceBeat::new(),
            boss_seen: None,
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
            size: Cell::new((390.0, 844.0)),
            hint_atmo: 1.4,
            hint_particles: 1.0,
        };
        g.reset_world();
        g.hp = g.spec.balance.player_hp;
        g.build_doc();
        g
    }

    pub fn from_json(json: &str) -> Result<Self, String> {
        let value: Value =
            serde_json::from_str(json).map_err(|e| format!("forest_fps_dark dump: {e}"))?;
        let spec = match value.get("game") {
            Some(g) => ForestFpsDarkSpec::from_value(g)?,
            None => ForestFpsDarkSpec::default(),
        };
        let mut g = Self::new(spec);
        if let Some(best) = value.get("best").and_then(|v| v.as_u64()) {
            g.flow.best_score = best as u32;
        }
        // The kept save, handed in as `world.save` by a page with
        // `page.save`. A corrupt blob just starts a fresh forest.
        if let Some(save) = value.get("save") {
            if let Ok(parsed) = serde_json::from_value::<Save>(save.clone()) {
                if (1..=3).contains(&parsed.v) && parsed.captured.len() == g.spec.hubs.len() {
                    g.hub_captured = parsed.captured;
                    g.clears = parsed.clears;
                    g.best_secs = parsed.best_secs;
                    g.heals = parsed.heals.min(g.spec.balance.heal_max);
                    if parsed.hp > 0.0 {
                        g.hp = parsed.hp.min(g.spec.balance.player_hp);
                    }
                    if !parsed.owned.is_empty() {
                        // Append-only migration (v3): a save
                        // from a build with fewer weapons pads
                        // the new slots "not owned" instead of
                        // losing the guns it does record.
                        let mut o = vec![false; g.spec.weapons.len()];
                        for (i, v) in parsed.owned.iter().enumerate() {
                            if i < o.len() {
                                o[i] = *v;
                            }
                        }
                        g.owned = o;
                    }
                    if !g.owned.is_empty() {
                        g.owned[0] = true;
                    }
                    if parsed.weapon < g.spec.weapons.len() && g.owned[parsed.weapon] {
                        g.weapon = parsed.weapon;
                    }
                    // The restored gun in hand is the fallback
                    // for a spent special item (a restored
                    // session never passed through switch_weapon,
                    // so last_gun would keep its default).
                    let ri0 = g.rocket_index();
                    g.last_gun = if g.weapon == ri0 { 0 } else { g.weapon };
                    for (i, a) in parsed.ammo.iter().enumerate() {
                        if i < g.ammo.len() {
                            g.ammo[i] = (*a).min(g.spec.weapons[i].mag);
                        }
                    }
                    if !parsed.pickups_taken.is_empty() {
                        // The same append-only padding: drops
                        // added by a later build lie out again,
                        // the taken ones stay taken.
                        let mut t = vec![false; g.spec.pickups.len()];
                        for (i, v) in parsed.pickups_taken.iter().enumerate() {
                            if i < t.len() {
                                t[i] = *v;
                            }
                        }
                        g.pickups_taken = t;
                    }
                    // The v1 conversion: a save from when the
                    // launcher was a permanent weapon owns it —
                    // it becomes the special item, HELD with a
                    // full cartridge of shots, whatever the old
                    // magazine said.
                    if parsed.v == 1 {
                        let ri = g.rocket_index();
                        if g.owned.get(ri).copied().unwrap_or(false) {
                            g.ammo[ri] = g.spec.weapons[ri].mag;
                        }
                    }
                    let half = g.spec.balance.play_half - 2.0;
                    g.pos = [
                        parsed.pos[0].clamp(-half, half),
                        parsed.pos[1].clamp(-half, half),
                    ];
                    // A save that already cleared the forest opens
                    // a fresh run (the record is kept): the world
                    // drops lie out again too.
                    if g.hub_captured.iter().all(|c| *c) {
                        g.hub_captured = vec![false; g.spec.hubs.len()];
                        g.hp = g.spec.balance.player_hp;
                        g.pos = [0.0, 102.0];
                        g.pickups_taken = vec![false; g.spec.pickups.len()];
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

    fn save_json_inner(&self) -> String {
        let save = Save {
            v: 3,
            captured: self.hub_captured.clone(),
            hp: self.hp,
            weapon: self.weapon,
            ammo: self.ammo.clone(),
            owned: self.owned.clone(),
            pickups_taken: self.pickups_taken.clone(),
            pos: self.pos,
            clears: self.clears,
            best_secs: self.best_secs,
            heals: self.heals,
        };
        serde_json::to_string(&save).unwrap_or_default()
    }

    // ------------------------------------------------------------ world ----

    /// (Re)build the enemy roster: the strays on the roads plus
    /// every hub's wave, all pending. Captured hubs' waves are
    /// simply never dripped. The whole roster exists from frame
    /// 1 (the constant-roster rule — see build_doc).
    fn reset_world(&mut self) {
        let mut enemies = Vec::new();
        // The strays: the first frames' targets, shambling on
        // the roads between places (memo: a kill inside 15 s).
        for s in self.spec.strays.clone() {
            enemies.push(Enemy::new(
                s.role,
                None,
                s.pos[0],
                s.pos[1],
                self.spec.roles[s.role].hp * self.spec.balance.enemy_hp_mult,
            ));
        }
        // The roaming packs: ringed around their road point,
        // milling around its drifting anchor from frame 1.
        for (pi, p) in self.spec.packs.clone().iter().enumerate() {
            for k in 0..p.count {
                let home = pack_member_home(p, pi, k);
                let mut e = Enemy::new(
                    p.role,
                    None,
                    home[0],
                    home[1],
                    self.spec.roles[p.role].hp * self.spec.balance.enemy_hp_mult,
                );
                e.pack = Some(pi);
                enemies.push(e);
            }
        }
        // Wander streams: one deterministic seed per roster
        // slot, so the milling replays run over run.
        for (i, e) in enemies.iter_mut().enumerate() {
            e.seed = 0x2545_F491u32.wrapping_mul(i as u32 + 1) | 1;
        }
        for (hi, h) in self.spec.hubs.iter().enumerate() {
            for (role, &count) in h.wave.iter().enumerate() {
                for k in 0..count {
                    // Ring the hub at 13-21 m, golden-angle spread:
                    // in the trees' shadow, never in the face.
                    let ang = (k as f32) * 2.39996 + (hi as f32) * 0.7;
                    let dist = 13.0 + ((k % 3) as f32) * 4.0;
                    let x = h.pos[0] + ang.sin() * dist;
                    let z = h.pos[1] + ang.cos() * dist;
                    enemies.push(Enemy::new(
                        role,
                        Some(hi),
                        x,
                        z,
                        self.spec.roles[role].hp * self.spec.balance.enemy_hp_mult,
                    ));
                }
            }
            // The hub's boss: game #3's design for this hub
            // (i % 3), standing on the crystal it anchors. It
            // rides the roster from frame 1 like every body —
            // parked at zero scale while pending — and drips in
            // with priority when its hub wakes (see drip_spawns).
            // Its body is the brute role's; its numbers are the
            // boss table's, stepped up per hub.
            let bi = hi % self.spec.bosses.len().max(1);
            if let Some(bd) = self.spec.bosses.get(bi) {
                let brute = self
                    .spec
                    .roles
                    .iter()
                    .position(|r| r.id == "brute")
                    .unwrap_or(0);
                let hp = bd.hp * (1.0 + self.spec.balance.boss_hp_step * hi as f32);
                let mut boss = Enemy::new(brute, Some(hi), h.pos[0], h.pos[1], hp);
                boss.boss = Some(bi);
                enemies.push(boss);
            }
        }
        // The shipped pair of strays is on the field from the
        // start; the rest drip in under the cap like a wave.
        for e in enemies.iter_mut().take(2) {
            e.state = EState::Live;
        }
        self.enemies = enemies;
        // Healing spots restock each run; kill drops do not
        // carry over.
        self.heal_taken = vec![false; self.spec.heal_spots.len()];
        self.heal_drops.clear();
        self.rockets.clear();
        self.hub_active = vec![false; self.spec.hubs.len()];
        if self.hub_captured.len() != self.spec.hubs.len() {
            self.hub_captured = vec![false; self.spec.hubs.len()];
        }
        self.lock = None;
        self.kills = 0;
        self.run_t = 0.0;
    }

    /// Where one hub's checkpoint stands (its respawn point
    /// once captured): 10 m south of its crystal.
    fn hub_checkpoint(h: &HubDef) -> [f32; 2] {
        [h.pos[0], h.pos[1] + 10.0]
    }

    /// Where a respawn stands: the last captured hub, or spawn.
    fn checkpoint_pos(&self) -> [f32; 2] {
        for (i, h) in self.spec.hubs.iter().enumerate().rev() {
            if self.hub_captured[i] {
                return Self::hub_checkpoint(h);
            }
        }
        [0.0, 102.0]
    }

    /// The protected respawn zones in force: the spawn apron,
    /// always, plus the checkpoint of every captured hub.
    fn protection_zones(&self) -> Vec<[f32; 2]> {
        let mut zones = vec![[0.0, 102.0]];
        for (i, h) in self.spec.hubs.iter().enumerate() {
            if self.hub_captured[i] {
                zones.push(Self::hub_checkpoint(h));
            }
        }
        zones
    }

    /// Is the player standing inside one of the zones?
    fn player_protected(&self, zones: &[[f32; 2]]) -> bool {
        let r = self.spec.balance.protect_radius;
        zones.iter().any(|c| {
            let (dx, dz) = (self.pos[0] - c[0], self.pos[1] - c[1]);
            dx * dx + dz * dz <= r * r
        })
    }

    /// Push a point out of every protected respawn zone (the
    /// horde's counterpart to `push_out`): a hunter stops at a
    /// zone's edge instead of following the player in.
    fn push_out_of_zones(zones: &[[f32; 2]], radius: f32, x: &mut f32, z: &mut f32) {
        for c in zones {
            let (dx, dz) = (*x - c[0], *z - c[1]);
            let d2 = dx * dx + dz * dz;
            if d2 < radius * radius {
                if d2 > 1e-6 {
                    let d = d2.sqrt();
                    *x = c[0] + dx / d * radius;
                    *z = c[1] + dz / d * radius;
                } else {
                    *z = c[1] + radius;
                }
            }
        }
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
        // The grace: the first seconds back cannot be a second
        // death (the strays learned to camp the checkpoint once
        // there were six of them — Saka, 2026-11-25).
        self.grace_t = self.spec.balance.respawn_grace_secs;
        // The failed attempt's kill drops are gone with it.
        self.heal_drops.clear();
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
                e.hp = e.hp_max;
                e.aggro_t = 0.0;
                e.stall_t = 0.0;
                e.retreating = false;
                e.retreat_best = f32::MAX;
                e.zone_pass = false;
                e.strike_t = 0.0;
                e.strikes_left = 0;
                e.charge_t = 0.0;
                e.death_t = 0.0;
                e.mixer.time_scale = 1.0;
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
            Some(f) => stick::analog(
                self.base,
                f,
                self.stick_radius(w, h),
                stick::layout::STICK_DEAD,
            ),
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
        // The cross-title standard (`game_core::stick::layout`,
        // docs/CONTROLS.md): this kit's twin-stick layout IS the
        // canonical one, so it reads the shared numbers.
        stick::layout::STICK_RADIUS * hud_scale(w, h)
    }

    fn stick_rest(&self, w: f32, h: f32) -> (f32, f32) {
        stick::layout::move_rest(w, h)
    }

    /// Push a point out of every solid scatter circle (trees,
    /// rocks, the arch, the great tree). Shared by the player and
    /// the horde, so nothing walks through a trunk. An associated
    /// function (not a method) so callers can pass points borrowed
    /// from other fields of the kit.
    fn push_out(spec: &ForestFpsDarkSpec, x: &mut f32, z: &mut f32, r: f32) {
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
    /// the live budget lasts. Hub bosses drip first: the anchor
    /// is on the field from its wave's start, not whenever the
    /// crowd leaves it room.
    fn drip_spawns(&mut self) {
        let cap = self.spec.balance.active_cap;
        let mut live = self.live_count();
        for pass in 0..2 {
            for i in 0..self.enemies.len() {
                if live >= cap {
                    break;
                }
                if self.enemies[i].state != EState::Pending {
                    continue;
                }
                if (pass == 0) != self.enemies[i].boss.is_some() {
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

    /// The hub the objective guide serves: the active hub
    /// whose wave is running (the nearest, if two woke), else
    /// the nearest hub still standing. None once every hub is
    /// captured. As hubs fall the target walks to the next
    /// nearest on its own.
    fn guide_hub(&self) -> Option<usize> {
        let mut active: Option<(usize, f32)> = None;
        let mut open: Option<(usize, f32)> = None;
        for (i, h) in self.spec.hubs.iter().enumerate() {
            if self.hub_captured[i] {
                continue;
            }
            let (dx, dz) = (h.pos[0] - self.pos[0], h.pos[1] - self.pos[1]);
            let d2 = dx * dx + dz * dz;
            let slot = if self.hub_active[i] {
                &mut active
            } else {
                &mut open
            };
            if slot.is_none_or(|(_, old)| d2 < old) {
                *slot = Some((i, d2));
            }
        }
        active.or(open).map(|(i, _)| i)
    }

    /// The guide's reading for one hub: (relative bearing,
    /// distance in metres). The bearing uses the damage
    /// marker's convention — 0 dead ahead, ±π dead behind,
    /// negative to the screen right.
    fn guide_reading(&self, hi: usize) -> (f32, f32) {
        let h = &self.spec.hubs[hi];
        let rel = hurt_rel_angle(self.yaw, self.pos[0], self.pos[1], h.pos[0], h.pos[1]);
        let (dx, dz) = (h.pos[0] - self.pos[0], h.pos[1] - self.pos[1]);
        (rel, (dx * dx + dz * dz).sqrt())
    }

    /// One body's numbers as the sites read them: (speed,
    /// damage, attack_secs, hurt_radius, height, scale, tint)
    /// — the role's row for the crowd, the boss table's for a
    /// hub anchor (riding the brute role's height). Every site
    /// multiplies radius and height by scale exactly as it did
    /// when only roles existed.
    fn body(&self, e: &Enemy) -> (f32, f32, f32, f32, f32, f32, [u32; 3]) {
        let role = &self.spec.roles[e.role];
        match e.boss {
            Some(bi) => {
                let bd = &self.spec.bosses[bi];
                (
                    bd.speed,
                    bd.damage,
                    bd.attack_secs,
                    bd.hurt_radius,
                    role.height,
                    bd.scale,
                    bd.tint,
                )
            }
            None => (
                role.speed,
                role.damage,
                role.attack_secs,
                role.hurt_radius,
                role.height,
                role.scale,
                role.tint,
            ),
        }
    }

    /// Is the player untouchable right now — the respawn
    /// grace, or the roll's i-frame window? Every enemy strike
    /// (grab, slam, charge) asks this one question.
    fn player_safe(&self) -> bool {
        self.grace_t > 0.0 || self.roll_safe_t > 0.0
    }

    /// A weapon's hit, dressed before it lands: the headshot
    /// multiplier for a high hit, and a boss's weapon weakness
    /// (game #3's affinity, re-read as guns). The order is
    /// fixed: the range band adjusts the base damage first
    /// (in `hitscan_ray`), then the headshot, then the
    /// weakness — so a boss weak to the rifle pays ×1.5 of the
    /// band-adjusted damage, never of the raw table number.
    /// Splash calls it with `head` false — a blast has no aim
    /// to reward (and no band: the splash falloff is its own).
    fn weapon_damage(&mut self, idx: usize, base: f32, weapon: usize, head: bool) {
        let b = self.spec.balance;
        let mut dmg = base;
        if head {
            dmg *= b.headshot_mult;
            self.headmark_t = 0.16;
        }
        if let Some(bi) = self.enemies.get(idx).and_then(|e| e.boss) {
            let bd = &self.spec.bosses[bi];
            if weapon == bd.weak_weapon {
                dmg *= bd.weak_mult;
            }
        }
        self.damage_enemy(idx, dmg);
    }

    /// Damage one enemy; death clears the lock and counts the kill.
    fn damage_enemy(&mut self, idx: usize, dmg: f32) {
        if idx >= self.enemies.len() {
            return;
        }
        // A shot fired from inside a protected zone hands the
        // victim — and the neighbours that hear the alarm — a
        // pass into the zone (see `Enemy::zone_pass`): the
        // zones shield a respawn, they are not a firing bunker.
        let zones = self.protection_zones();
        let from_inside = self.player_protected(&zones);
        let e = &mut self.enemies[idx];
        if e.state != EState::Live {
            return;
        }
        e.hp -= dmg;
        // Being shot is an alarm: the victim hunts regardless
        // of distance for a while, and so do its live
        // neighbours — the pressure pass's answer to sniping a
        // wave from beyond the wake radius.
        e.aggro_t = self.spec.balance.aggro_secs;
        if from_inside {
            e.zone_pass = true;
        }
        let (vx, vz) = (e.x, e.z);
        let alarm = self.spec.balance.alarm_radius;
        let aggro = self.spec.balance.aggro_secs;
        for o in self.enemies.iter_mut() {
            if o.state == EState::Live {
                let (dx, dz) = (o.x - vx, o.z - vz);
                if dx * dx + dz * dz <= alarm * alarm {
                    if o.aggro_t < aggro {
                        o.aggro_t = aggro;
                    }
                    if from_inside {
                        o.zone_pass = true;
                    }
                }
            }
        }
        self.hitmark_t = 0.09;
        let e = &mut self.enemies[idx];
        if e.hp <= 0.0 {
            e.state = EState::Dead;
            e.death_t = 0.0;
            // The fall plays at the kind's own rate (a runner
            // drops fast, a brute goes down slowly).
            e.mixer.time_scale = self.spec.roles[e.role].die_rate;
            e.set_clip("die", 0.08);
            self.kills += 1;
            if self.lock == Some(idx) {
                self.lock = None;
            }
            // A kill can drop a healing item where the body fell
            // (the roll stream advances only here, so a run's
            // drops are deterministic). The item itself is all
            // primitives in the doc — nothing loads mid-run.
            let (fx, fz) = (e.x, e.z);
            self.rng ^= self.rng << 13;
            self.rng ^= self.rng >> 17;
            self.rng ^= self.rng << 5;
            let roll = (self.rng % 10_000) as f32 / 10_000.0;
            if roll < self.spec.balance.heal_drop_chance && self.heal_drops.len() < 16 {
                self.heal_drops.push([fx, fz]);
            }
        } else if e.boss.is_none() {
            // The flinch plays at the kind's own rate (a runner
            // snaps, a brute shrugs it off slowly).
            e.mixer.time_scale = self.spec.roles[e.role].hit_rate;
            e.set_clip("hit", 0.05);
            e.anim_lock = 0.18;
        }
        // A boss never takes the flinch (full poise, Saka's
        // playtest call 2026-11-27): the SMG's 0.14 s cadence
        // outruns the 0.18 s flinch lock, so a boss under
        // sustained fire never left its hit pose — its walk
        // cycle and, worse, its attack clip (the slam's only
        // telegraph) never played, and it read as frozen in
        // place, jittering. The hitmark flash above still
        // lands; the boss's motion and attack schedule are
        // simply never the hit's business.
    }

    /// The boss the HUD presents: the nearest live hub boss.
    fn boss_on_field(&self) -> Option<usize> {
        let mut best: Option<(usize, f32)> = None;
        for (i, e) in self.enemies.iter().enumerate() {
            if e.boss.is_some() && e.state == EState::Live {
                let (dx, dz) = (e.x - self.pos[0], e.z - self.pos[1]);
                let d2 = dx * dx + dz * dz;
                if best.is_none_or(|(_, old)| d2 < old) {
                    best = Some((i, d2));
                }
            }
        }
        best.map(|(i, _)| i)
    }

    /// The locked target's chest point (the aim the lock sells).
    fn chest_of(&self, idx: usize) -> [f32; 3] {
        let e = &self.enemies[idx];
        let (_, _, _, _, height, scale, _) = self.body(e);
        [e.x, height * scale * 0.62, e.z]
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

impl ForestFpsDark {
    /// One fixed step while playing (the `Kit` step).
    fn step_play(&mut self, dt: f32) {
        let b = self.spec.balance;
        self.run_t += dt;
        self.flash_t = (self.flash_t - dt).max(0.0);
        self.fire_t = (self.fire_t - dt).max(0.0);
        self.hitmark_t = (self.hitmark_t - dt).max(0.0);
        self.headmark_t = (self.headmark_t - dt).max(0.0);
        self.roll_t = (self.roll_t - dt).max(0.0);
        self.roll_cd = (self.roll_cd - dt).max(0.0);
        self.roll_safe_t = (self.roll_safe_t - dt).max(0.0);
        self.hurt_t = (self.hurt_t - dt).max(0.0);
        self.hurt_dir_t = (self.hurt_dir_t - dt).max(0.0);
        self.grace_t = (self.grace_t - dt).max(0.0);
        self.switch_t = (self.switch_t - dt).max(0.0);
        self.pickup_t = (self.pickup_t - dt).max(0.0);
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
        // Movement. With `auto_turn` OFF (the default since
        // the twin-stick layout rework, Saka 2026-11-26) the
        // wish direction is the plain camera-relative one: the
        // stick strafes and backpedals as pushed, and the eye
        // turns only on the camera stick. The anchored auto-
        // turn below stays behind the flag: while it is on,
        // pushing the stick anchors the world direction of the
        // push; while the stick's angle relative to the view
        // stays in a cone around that push, the player runs the
        // anchored line while the yaw swings to face it at
        // `turn_rate`. A fresh push outside the cone re-
        // anchors, a camera drag rotates the anchor with the
        // view, and the turn SUSPENDS while a lock-on target is
        // live or the trigger is held (there the anchor free-
        // follows and movement stays camera-relative).
        let dir = self.input_dir();
        let mag = (dir.0 * dir.0 + dir.1 * dir.1).sqrt();
        let (sy, cy) = (self.yaw.sin(), self.yaw.cos());
        let wish = (-cy * dir.0 - sy * dir.1, sy * dir.0 - cy * dir.1);
        if b.auto_turn && mag > TURN_MIN_MAG {
            let phi = wish.0.atan2(wish.1);
            let suspended = self.fire_id.is_some() || self.host_fire || self.lock_valid().is_some();
            if suspended {
                self.turn_anchor = Some(phi);
                self.anchor_beta = wrap_angle(phi - self.yaw);
            } else {
                let beta = wrap_angle(phi - self.yaw);
                let same_push = self.turn_anchor.is_some()
                    && wrap_angle(beta - self.anchor_beta).abs() <= TURN_CONE;
                if !same_push {
                    self.turn_anchor = Some(phi);
                    self.anchor_beta = beta;
                }
                let target = self.turn_anchor.unwrap_or(phi);
                let arc = wrap_angle(target - self.yaw);
                let step = b.turn_rate * dt;
                self.yaw = wrap_angle(self.yaw + arc.clamp(-step, step));
            }
        } else {
            self.turn_anchor = None;
        }
        let (mvx, mvz) = match self.turn_anchor {
            Some(a) if mag > TURN_MIN_MAG => (a.sin(), a.cos()),
            _ => {
                let wl = (wish.0 * wish.0 + wish.1 * wish.1).sqrt();
                if wl > 1e-4 {
                    (wish.0 / wl, wish.1 / wl)
                } else {
                    (0.0, 0.0)
                }
            }
        };
        if self.roll_t > 0.0 {
            // The roll: a locked line at dash pace — the stick
            // is dead until it ends, and the auto-turn anchor
            // with it.
            self.turn_anchor = None;
            self.pos[0] += self.roll_dir[0] * b.roll_speed * dt;
            self.pos[1] += self.roll_dir[1] * b.roll_speed * dt;
        } else if mag > 1e-4 {
            let speed = if mag > b.dash_threshold {
                b.dash_speed
            } else {
                b.walk_speed
            };
            self.pos[0] += mvx * mag * speed * dt;
            self.pos[1] += mvz * mag * speed * dt;
        }
        let m = b.play_half - b.player_radius;
        let (mut nx, mut nz) = (self.pos[0].clamp(-m, m), self.pos[1].clamp(-m, m));
        Self::push_out(&self.spec, &mut nx, &mut nz, b.player_radius);
        self.pos = [nx, nz];
        // A dropped weapon underfoot is picked up for good.
        self.check_pickups();
        self.check_heal_pickups();
        // Hubs wake as the player closes in; their waves drip out
        // under the live cap.
        self.activate_hubs();
        self.drip_spawns();
        // A hub boss taking the field gets its entrance: the
        // shared beat's banner names it and its weakness. The
        // beat steps on the sim's clock here (this kit takes no
        // slow motion from it).
        for i in 0..self.enemies.len() {
            if self.enemies[i].boss.is_some()
                && self.enemies[i].state == EState::Live
                && self.boss_seen != Some(i)
                && !self.boss_beat.active()
            {
                self.boss_seen = Some(i);
                self.boss_beat.start();
            }
        }
        self.boss_beat.step(dt);
        // Fire. The SMG is full-auto: it shoots while the
        // trigger is held. The rifle is SEMI-auto (Saka,
        // 2026-11-25: the two guns felt identical, both like
        // machine guns) — one shot per press, on the press edge
        // only; holding the trigger does nothing after the first
        // shot. Semi was picked over a 3-round burst because the
        // FIRE control is a hold-style disc: an edge trigger maps
        // cleanly onto its Begin/End, while a burst would keep
        // firing after the thumb lifts. The launcher keeps the
        // auto flag; its 0.8 s interval is its whole cadence.
        let held = self.fire_id.is_some() || self.host_fire;
        let auto = self.spec.weapons[self.weapon].auto;
        let trigger = held && (auto || !self.fire_prev);
        self.fire_prev = held;
        if trigger && self.fire_t <= 0.0 && self.reload_t <= 0.0 && self.switch_t <= 0.0 {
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

    /// The rocket launcher's index into `spec.weapons` (spec
    /// validation guarantees exactly one). The launcher is the
    /// disposable special item: several rules key off it.
    fn rocket_index(&self) -> usize {
        self.spec
            .weapons
            .iter()
            .position(|w| w.kind == "rocket")
            .unwrap_or(usize::MAX)
    }

    /// Can the drop at `pickups[i]` be taken right now? A drop
    /// already taken is gone; a permanent weapon already owned
    /// needs no second grant; the launcher is one-at-a-time —
    /// while one is held, its other drops stay on the ground
    /// for later.
    fn pickup_available(&self, i: usize) -> bool {
        let Some(p) = self.spec.pickups.get(i) else {
            return false;
        };
        if self.pickups_taken.get(i).copied().unwrap_or(false) {
            return false;
        }
        // The weapon's flag: owned, for the permanent guns;
        // HELD, for the launcher — either way, carrying it
        // already leaves this drop on the ground.
        !self.owned.get(p.weapon).copied().unwrap_or(false)
    }

    /// Grant any dropped weapon the player is standing on.
    /// A permanent weapon becomes owned for good and is
    /// readied at once; the launcher is HELD instead — the
    /// special item, with a full cartridge of shots (its
    /// `mag`), spent for good when the last one leaves (see
    /// `discard_rocket`). The banner names the grant either
    /// way, and it all rides the save like the other progress.
    fn check_pickups(&mut self) {
        let r = self.spec.balance.pickup_radius;
        for (i, p) in self.spec.pickups.clone().iter().enumerate() {
            if !self.pickup_available(i) {
                continue;
            }
            let (dx, dz) = (self.pos[0] - p.pos[0], self.pos[1] - p.pos[1]);
            if dx * dx + dz * dz <= r * r {
                if let Some(t) = self.pickups_taken.get_mut(i) {
                    *t = true;
                }
                if let Some(o) = self.owned.get_mut(p.weapon) {
                    *o = true;
                }
                if p.weapon == self.rocket_index() {
                    self.ammo[p.weapon] = self.spec.weapons[p.weapon].mag;
                }
                let wd = &self.spec.weapons[p.weapon];
                self.pickup_msg = format!("PICKED UP: {}", wd.name);
                self.pickup_t = 2.2;
                self.save_dirty = true;
                self.switch_weapon(p.weapon);
            }
        }
    }

    /// Collect a healing item underfoot — a placed spot (once
    /// per run) or a kill drop (where it fell). Stocking is all
    /// that happens here; the menu is where an item is used. At
    /// the inventory cap the item stays in the world.
    fn check_heal_pickups(&mut self) {
        let r = self.spec.balance.pickup_radius;
        let max = self.spec.balance.heal_max;
        for i in 0..self.spec.heal_spots.len() {
            if self.heals >= max || self.heal_taken.get(i).copied().unwrap_or(false) {
                continue;
            }
            let p = self.spec.heal_spots[i];
            let (dx, dz) = (self.pos[0] - p[0], self.pos[1] - p[1]);
            if dx * dx + dz * dz <= r * r {
                self.heal_taken[i] = true;
                self.grant_heal();
            }
        }
        let mut i = 0;
        while i < self.heal_drops.len() {
            if self.heals < max {
                let p = self.heal_drops[i];
                let (dx, dz) = (self.pos[0] - p[0], self.pos[1] - p[1]);
                if dx * dx + dz * dz <= r * r {
                    self.heal_drops.remove(i);
                    self.grant_heal();
                    continue;
                }
            }
            i += 1;
        }
    }

    /// One healing item's three primitives in the doc: a green
    /// glow disc on the ground, a bobbing orb, and a white cross
    /// floating in it — readable as medicine at a glance, at
    /// night, with no model behind it.
    fn heal_prop(&self, doc: &mut WorldDoc, id: &str, pos: &[f32; 2], ft: f32) {
        let pulse = 1.4 + 0.6 * (ft * 2.0).sin();
        doc.props.push(prop(
            &format!("{id}-glow"),
            "sphere",
            "heal_glow",
            [pos[0], 0.1, pos[1]],
            [1.3, 0.12, 1.3],
            [110, 255, 150],
            pulse.max(0.4),
            0.4,
            0.0,
        ));
        let bob = 0.07 * (ft * 1.6).sin();
        doc.props.push(prop(
            &format!("{id}-orb"),
            "sphere",
            "heal_orb",
            [pos[0], 0.95 + bob, pos[1]],
            [0.2, 0.2, 0.2],
            [140, 255, 165],
            1.1,
            0.4,
            0.0,
        ));
        for (suffix, scale) in [
            ("cross-a", [0.3, 0.09, 0.09]),
            ("cross-b", [0.09, 0.3, 0.09]),
        ] {
            doc.props.push(prop(
                &format!("{id}-{suffix}"),
                "box",
                "heal_cross",
                [pos[0], 0.95 + bob, pos[1]],
                scale,
                [245, 255, 245],
                0.7,
                0.4,
                0.0,
            ));
        }
    }

    fn grant_heal(&mut self) {
        self.heals += 1;
        self.pickup_msg = "PICKED UP: MEDICINE".into();
        self.pickup_t = 2.2;
        self.save_dirty = true;
    }

    /// Open the management menu: the run pauses through the
    /// GameFlow (the kit's phase reporting follows the flow, the
    /// 2a530bfb rule) and every in-flight control is dropped, so
    /// nothing fires or drifts behind the screen.
    fn open_menu(&mut self) {
        if self.phase != Phase::Play || self.flow.phase != FlowPhase::Play {
            return;
        }
        self.menu_open = true;
        self.flow.pause();
        self.clear_inputs();
        self.build_doc();
    }

    /// Close the menu and resume the run where it paused.
    fn close_menu(&mut self) {
        if !self.menu_open {
            return;
        }
        self.menu_open = false;
        self.menu_tap = None;
        self.clear_inputs();
        self.flow.resume();
    }

    /// Drop every in-flight control state (the sticks, the
    /// trigger, tap candidates): a finger held across a pause
    /// boundary must not resume as a phantom input.
    fn clear_inputs(&mut self) {
        self.finger = None;
        self.finger_id = None;
        self.fire_id = None;
        self.host_fire = false;
        self.fire_prev = false;
        self.cam_id = None;
        self.cam_finger = None;
        self.cam_tap = None;
        self.tap_cand = None;
        self.stick_tap = None;
        self.turn_anchor = None;
        self.roll_id = None;
    }

    /// Use one healing item from the inventory (the menu's USE
    /// button). A full bar or an empty bag makes it a no-op.
    fn use_heal(&mut self) {
        let b = self.spec.balance;
        if self.heals > 0 && self.hp < b.player_hp {
            self.heals -= 1;
            self.hp = (self.hp + b.heal_amount).min(b.player_hp);
            self.save_dirty = true;
        }
    }

    /// The weapon order the player SEES (bundle ④, Saka
    /// 2026-11-28: 「ロケランは最後、ショットガンと逆」):
    /// the permanent guns in their index order, the disposable
    /// rocket LAST — a special in the hand, not a standing
    /// member of the arsenal. DISPLAY ONLY: the save's weapon
    /// indices never move (0 SMG / 1 RIFLE / 2 ROCKET /
    /// 3 SHOTGUN forever); the chips and the menu rows both
    /// read the order from here.
    fn display_order(&self) -> Vec<usize> {
        let ri = self.rocket_index();
        let mut v: Vec<usize> = (0..self.spec.weapons.len()).filter(|&i| i != ri).collect();
        if ri < self.spec.weapons.len() {
            v.push(ri);
        }
        v
    }

    /// The menu's weapon rows, in display order: every
    /// permanent weapon (found or not — the NOT FOUND rows are
    /// the map's promises), plus the launcher ONLY while it is
    /// held: the special item has no standing row in the
    /// arsenal; it is a thing in your hands or it is nothing.
    fn menu_rows(&self) -> Vec<usize> {
        let ri = self.rocket_index();
        self.display_order()
            .into_iter()
            .filter(|&i| i != ri || self.owned.get(i).copied().unwrap_or(false))
            .collect()
    }

    /// A tap on the menu screen: a weapon row readies that
    /// weapon (owned only — switch_weapon refuses the rest and
    /// the menu stays open either way), the heal row's button
    /// uses an item, CLOSE resumes the run.
    fn handle_menu_tap(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let lay = menu_layout(w, h);
        if in_rect(x, y, lay.close) {
            self.close_menu();
            return;
        }
        for (row, &wi) in self.menu_rows().iter().enumerate() {
            if in_rect(x, y, lay.weapons[row]) {
                self.switch_weapon(wi);
                return;
            }
        }
        if in_rect(x, y, lay.heal_use) {
            self.use_heal();
        }
    }

    fn start_reload(&mut self) {
        let w = &self.spec.weapons[self.weapon];
        // The launcher never reloads: its cartridge is all it
        // carries, and the last shot discards it instead.
        if w.kind == "rocket" {
            return;
        }
        if self.ammo[self.weapon] < w.mag && self.reload_t <= 0.0 {
            self.reload_t = w.reload_secs;
        }
    }

    /// Whether the contextual reload chip shows: a reload in
    /// progress, or one available (the mag is not full — the
    /// kit carries no finite reserve, so a part-spent mag can
    /// always be topped up). At a full mag the chip is gone
    /// and its spot is ordinary tap space again. The launcher
    /// never shows it (no reload exists to offer).
    fn reload_chip_visible(&self) -> bool {
        if self.spec.weapons[self.weapon].kind == "rocket" {
            return false;
        }
        self.reload_t > 0.0 || self.ammo[self.weapon] < self.spec.weapons[self.weapon].mag
    }

    fn switch_weapon(&mut self, idx: usize) {
        if idx >= self.spec.weapons.len() || idx == self.weapon {
            return;
        }
        // The pickup rule: an un-owned weapon cannot be readied.
        if !self.owned.get(idx).copied().unwrap_or(false) {
            return;
        }
        // The hands remember the last real gun: when the
        // special item is spent, this is where they return.
        if idx != self.rocket_index() {
            self.last_gun = idx;
        }
        self.weapon = idx;
        self.switch_t = self.spec.balance.switch_secs;
        self.reload_t = 0.0;
        self.save_dirty = true;
    }

    /// The launcher's last shot has left: the special item is
    /// spent (Saka's call, 2026-11-27 — as a permanent weapon
    /// it was too strong; as a disposable it is a boss-cracker
    /// you choose your moment for). The tube leaves the hands
    /// and the last real gun comes back up. Other drops still
    /// on the ground can be taken again later — one at a time.
    fn discard_rocket(&mut self) {
        let ri = self.rocket_index();
        if let Some(o) = self.owned.get_mut(ri) {
            *o = false;
        }
        if let Some(a) = self.ammo.get_mut(ri) {
            *a = 0;
        }
        self.reload_t = 0.0;
        let back = if self.last_gun != ri && self.owned.get(self.last_gun).copied().unwrap_or(false)
        {
            self.last_gun
        } else {
            0
        };
        self.weapon = back;
        self.switch_t = self.spec.balance.switch_secs;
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
        } else if w.pellets > 1 {
            self.fire_shotgun(wi, &w, eye, dir);
        } else {
            self.hitscan_ray(wi, &w, eye, dir);
        }
        if self.ammo[wi] == 0 {
            if w.kind == "rocket" {
                // The cartridge is spent: the tube is
                // discarded, not reloaded.
                self.discard_rocket();
            } else {
                self.start_reload();
            }
        }
    }

    /// The shotgun's shell: `pellets` rays inside the spread
    /// cone around the aim, each paying its own band-adjusted
    /// damage — one shell can sweep a group, which is the
    /// broom Saka asked for, and the cone is also its brake:
    /// past a few metres the pattern is wider than one body,
    /// so a lone target eats only part of the shell. The
    /// pattern is a golden-angle spiral rotated a step per
    /// shot — even, deterministic, never twice the same.
    fn fire_shotgun(&mut self, wi: usize, w: &WeaponDef, eye: [f32; 3], dir: [f32; 3]) {
        self.shots += 1;
        let rot = self.shots as f32 * 1.93;
        let up = if dir[1].abs() > 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let u = norm3(cross3(dir, up));
        let v = cross3(dir, u);
        for k in 0..w.pellets {
            let f = (k as f32 + 0.5) / w.pellets as f32;
            let off = (w.spread * f.sqrt()).tan();
            let th = k as f32 * 2.399_963 + rot;
            let (c, s) = (th.cos(), th.sin());
            let d = norm3([
                dir[0] + (u[0] * c + v[0] * s) * off,
                dir[1] + (u[1] * c + v[1] * s) * off,
                dir[2] + (u[2] * c + v[2] * s) * off,
            ]);
            self.hitscan_ray(wi, w, eye, d);
        }
    }

    /// The spike's shot, with the forest's round occluders: the
    /// nearest capsule on the ray takes the hit unless wood or
    /// stone is nearer — then the tree eats it. The damage is
    /// band-adjusted by the hit's distance before it lands
    /// (headshot and weakness multiply on top, in
    /// `weapon_damage`).
    fn hitscan_ray(&mut self, wi: usize, w: &WeaponDef, eye: [f32; 3], dir: [f32; 3]) {
        let mut best: Option<(usize, f32)> = None;
        for (i, e) in self.enemies.iter().enumerate() {
            if e.state != EState::Live {
                continue;
            }
            let (_, _, _, hurt_radius, height, scale, _) = self.body(e);
            let center = [e.x, height * scale * 0.5, e.z];
            if let Some(t) = ray_hit_t(
                eye,
                dir,
                center,
                hurt_radius * scale,
                height * scale * 0.5,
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
                // The headshot: the ray's height where it met
                // the body, against the body's own height. The
                // lock aims at the chest (0.62 of height, under
                // the line) — the bonus is free aim's alone.
                let e = &self.enemies[i];
                let (_, _, _, _, height, scale, _) = self.body(e);
                let hit_y = eye[1] + dir[1] * t;
                let head = hit_y >= height * scale * self.spec.balance.head_frac;
                self.weapon_damage(i, w.damage * w.band_factor(t), wi, head);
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
                    // Field-precise (the rockets borrow is live):
                    // a boss rides the brute's height at its own
                    // radius and scale.
                    let role = &self.spec.roles[e.role];
                    let (hurt_radius, height, scale) = match e.boss {
                        Some(bi) => {
                            let bd = &self.spec.bosses[bi];
                            (bd.hurt_radius, role.height, bd.scale)
                        }
                        None => (role.hurt_radius, role.height, role.scale),
                    };
                    let (dx, dz) = (r.pos[0] - e.x, r.pos[2] - e.z);
                    let rr = hurt_radius * scale + 0.3;
                    if dx * dx + dz * dz < rr * rr && r.pos[1] < height * scale + 0.3 {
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
        let wi = self
            .spec
            .weapons
            .iter()
            .position(|x| x.kind == "rocket")
            .unwrap_or(self.weapon);
        let mut hits: Vec<(usize, f32)> = Vec::new();
        for (i, e) in self.enemies.iter().enumerate() {
            if e.state != EState::Live {
                continue;
            }
            let (_, _, _, hurt_radius, _, _, _) = self.body(e);
            let (dx, dz) = (e.x - at[0], e.z - at[2]);
            let d = (dx * dx + dz * dz).sqrt();
            if d <= radius + hurt_radius {
                let frac = 1.0 - (1.0 - w.splash_min_frac) * (d / radius).min(1.0);
                hits.push((i, w.damage * frac));
            }
        }
        for (i, dmg) in hits {
            self.weapon_damage(i, dmg, wi, false);
        }
    }

    /// Where a pack's anchor stands right now: its home plus a
    /// slow circle (Balance `pack_drift_*`), so the whole pack
    /// drifts along the road over a minute and a half.
    fn pack_anchor(&self, pi: usize) -> [f32; 2] {
        let b = self.spec.balance;
        let p = &self.spec.packs[pi];
        let a = self.run_t / b.pack_drift_period * std::f32::consts::TAU + (pi as f32) * 2.1;
        [
            p.pos[0] + a.sin() * b.pack_drift_radius,
            p.pos[1] + a.cos() * b.pack_drift_radius,
        ]
    }

    /// One milling step for an unhunting road body: walk to the
    /// picked point at the Balance shamble, pause, pick another.
    /// Picks stay inside `wander_radius` of the anchor, inside
    /// the map, and out of every protection zone — a body must
    /// never mill into a respawn apron. Returns the collision
    /// payload like a hunter's step, or None while paused.
    fn wander_step(
        e: &mut Enemy,
        anchor: [f32; 2],
        zones: &[[f32; 2]],
        b: &Balance,
        hurt_r: f32,
        walk_rate: f32,
        dt: f32,
    ) -> Option<(f32, f32, f32)> {
        e.wander_t -= dt;
        if e.wandering {
            let (dx, dz) = (e.wander_target[0] - e.x, e.wander_target[1] - e.z);
            let d = (dx * dx + dz * dz).sqrt();
            if d < 0.35 || e.wander_t <= 0.0 {
                e.wandering = false;
                e.wander_t = 1.2 + rng_f32(&mut e.seed) * 3.0;
                e.mixer.time_scale = 1.0;
                e.set_clip("idle", 0.2);
                e.mixer.update(dt);
                return None;
            }
            let step = b.wander_speed * dt;
            e.x += dx / d * step;
            e.z += dz / d * step;
            e.facing = dx.atan2(dz);
            e.phase += dt * b.wander_speed * 2.6;
            if e.anim_lock <= 0.0 {
                e.mixer.time_scale = walk_rate;
                e.set_clip("walk", 0.15);
            }
            e.mixer.update(dt);
            return Some((e.x, e.z, hurt_r));
        }
        e.mixer.time_scale = 1.0;
        e.set_clip("idle", 0.2);
        e.mixer.update(dt);
        if e.wander_t <= 0.0 {
            let ang = rng_f32(&mut e.seed) * std::f32::consts::TAU;
            let dist = (0.3 + 0.7 * rng_f32(&mut e.seed)) * b.wander_radius;
            let mut tx = anchor[0] + ang.sin() * dist;
            let mut tz = anchor[1] + ang.cos() * dist;
            let lim = b.play_half - 2.0;
            tx = tx.clamp(-lim, lim);
            tz = tz.clamp(-lim, lim);
            Self::push_out_of_zones(zones, b.protect_radius + 0.5, &mut tx, &mut tz);
            e.wander_target = [tx, tz];
            e.wandering = true;
            e.wander_t = 20.0; // a walk gives up by then; arrival ends it sooner
        }
        None
    }

    fn step_enemies(&mut self, dt: f32) {
        let b = self.spec.balance;
        let (px, pz) = (self.pos[0], self.pos[1]);
        // The respawn protection in force this step: the zones
        // and whether the player stands inside one of them.
        let zones = self.protection_zones();
        let protected = self.player_protected(&zones);
        // Untouchable this step (respawn grace or the roll's
        // i-frames): computed once, before the per-enemy pass
        // starts borrowing bodies.
        let safe = self.player_safe();
        // The respawn grace on its own: while it runs the zone
        // rule is absolute — a zone pass (see `damage_enemy`)
        // opens nothing until it lapses.
        let grace = self.grace_t;
        // The packs' anchors right now (their slow circle), for
        // the milling in the per-enemy pass below.
        let anchors: Vec<[f32; 2]> = (0..self.spec.packs.len())
            .map(|pi| self.pack_anchor(pi))
            .collect();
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
                        // A corpse plays at its kind's death
                        // rate, never at a chain's or a dash's
                        // tempo (the rate set when it fell).
                        e.mixer.time_scale = self.spec.roles[e.role].die_rate;
                        e.mixer.update(dt);
                        if e.death_t > 4.0 {
                            e.state = EState::Gone;
                        }
                        None
                    }
                    EState::Live => {
                        let (speed, damage, attack_secs, hurt_r) = {
                            let r = &self.spec.roles[e.role];
                            match e.boss {
                                Some(bi) => {
                                    let bd = &self.spec.bosses[bi];
                                    (bd.speed, bd.damage, bd.attack_secs, bd.hurt_radius)
                                }
                                None => (r.speed, r.damage, r.attack_secs, r.hurt_radius),
                            }
                        };
                        // The boss numbers the crowd does not
                        // have, copied out of the design table.
                        let bn = e.boss.map(|bi| BossNums::of(&self.spec.bosses[bi]));
                        // The closing motion (bundle ④): the
                        // clip this body closes with and the rate
                        // it plays at. A boss stalks on the run
                        // clip at its design's stalk rate — never
                        // the crowd brute's walk; a runner runs;
                        // the rest walk, each at its role's own
                        // rate, so the kinds close visibly
                        // differently on the shared clip set.
                        let (loco_clip, loco_rate) = {
                            let r = &self.spec.roles[e.role];
                            match bn {
                                Some(t) => ("run", t.stalk_rate),
                                None if r.id == "runner" => ("run", r.run_rate),
                                None => ("walk", r.walk_rate),
                            }
                        };
                        let (dx, dz) = (px - e.x, pz - e.z);
                        let dist = (dx * dx + dz * dz).sqrt();
                        // Wake / sleep hysteresis (the memo's
                        // budget): inside 60 m they hunt; beyond
                        // 90 m they freeze mid-pose. Aggro breaks
                        // the budget: a body that was shot (or
                        // alarmed) hunts at any range until its
                        // aggro clock runs out. A player standing
                        // in a protected respawn zone is not prey
                        // at all: nothing wakes, and a hunter that
                        // followed them in loses the scent at the
                        // edge — unless the player handed it a
                        // pass by shooting from inside (the pass
                        // is read below, and the grace overrides
                        // even that).
                        e.aggro_t = (e.aggro_t - dt).max(0.0);
                        // The pass lasts while the aggro does:
                        // when the hunt cools, the door closes.
                        if e.aggro_t <= 0.0 {
                            e.zone_pass = false;
                        }
                        let pass = e.zone_pass && grace <= 0.0;
                        e.awake = if protected && !pass {
                            false
                        } else if e.aggro_t > 0.0 {
                            true
                        } else if e.awake {
                            dist <= b.sleep_radius
                        } else {
                            dist < b.wake_radius
                        };
                        // Held by the zone rule: aggroed and
                        // wanting in, but the player stands
                        // inside a zone this body may not enter.
                        // The stall clock runs while that lasts;
                        // past the limit the body gives the hunt
                        // up and falls back (the retreat branch
                        // below) instead of standing pinned as a
                        // free target. Once the fall-back is
                        // under way the retreat branch owns the
                        // clock (as its no-progress meter), so
                        // neither arm here touches it.
                        if protected && !pass && e.aggro_t > 0.0 && !e.retreating {
                            e.stall_t += dt;
                            if e.stall_t >= b.stall_retreat_secs {
                                e.retreating = true;
                                e.stall_t = 0.0;
                                e.retreat_best = f32::MAX;
                            }
                        } else if !e.retreating {
                            e.stall_t = 0.0;
                        }
                        // The fall-back ends the moment the
                        // player steps out of the zone: normal
                        // rules resume, aggro included.
                        if !protected {
                            e.retreating = false;
                        }
                        e.attack_cd = (e.attack_cd - dt).max(0.0);
                        e.anim_lock = (e.anim_lock - dt).max(0.0);
                        e.charge_cd = (e.charge_cd - dt).max(0.0);
                        if e.retreating {
                            // Falling back to the post after the
                            // zone rule held this body too long:
                            // a brisk, direct walk home, blind to
                            // the player while they stay inside
                            // the zone. The rally point is the
                            // anchor pushed out of every zone, so
                            // a post that stands where a zone
                            // later opened still has a reachable
                            // edge to fall back to. Arriving ends
                            // the hunt for good: the body does
                            // not re-approach while the player
                            // stays inside. A post across a zone
                            // can be unreachable — the direct
                            // line crosses ground the body may
                            // not enter — so the fall-back also
                            // ends on a full stall limit of NO
                            // PROGRESS toward the post (the
                            // stall clock is this branch's own
                            // while retreating): a body still
                            // closing on its post, however far,
                            // never times out, and one pressed
                            // against the zone's edge has
                            // demonstrably disengaged and idles
                            // where it stands.
                            let anchor = e.pack.map_or(e.home, |pi| anchors[pi]);
                            let (mut rx, mut rz) = (anchor[0], anchor[1]);
                            Self::push_out_of_zones(
                                &zones,
                                b.protect_radius + 0.5,
                                &mut rx,
                                &mut rz,
                            );
                            let (adx, adz) = (rx - e.x, rz - e.z);
                            let ad = (adx * adx + adz * adz).sqrt();
                            let arrived = ad <= 1.5;
                            let stuck = if ad < e.retreat_best - 0.25 {
                                e.retreat_best = ad;
                                e.stall_t = 0.0;
                                false
                            } else {
                                e.stall_t += dt;
                                e.stall_t >= b.stall_retreat_secs
                            };
                            if arrived || stuck {
                                e.retreating = false;
                                e.stall_t = 0.0;
                                e.aggro_t = 0.0;
                                e.zone_pass = false;
                                e.mixer.time_scale = 1.0;
                                e.set_clip("idle", 0.2);
                                e.mixer.update(dt);
                                None
                            } else {
                                let press = speed * b.press_speed_mult;
                                e.x += adx / ad * press * dt;
                                e.z += adz / ad * press * dt;
                                e.facing = adx.atan2(adz);
                                e.phase += dt * press * 2.6;
                                if e.anim_lock <= 0.0 {
                                    e.mixer.time_scale = loco_rate;
                                    e.set_clip(loco_clip, 0.12);
                                }
                                e.mixer.update(dt);
                                Some((e.x, e.z, hurt_r))
                            }
                        } else if !e.awake {
                            // Road bodies (strays and pack
                            // members) mill about their anchor
                            // while no hunt is on: the forest
                            // reads lived-in from a distance
                            // instead of frozen mid-pose. Wave
                            // bodies keep their posts and idle.
                            if e.hub.is_none() {
                                let anchor = e.pack.map_or(e.home, |pi| anchors[pi]);
                                Self::wander_step(
                                    e,
                                    anchor,
                                    &zones,
                                    &b,
                                    hurt_r,
                                    self.spec.roles[e.role].walk_rate,
                                    dt,
                                )
                            } else {
                                // Off the hunt a body idles at the
                                // authored rate, whatever tempo its
                                // last motion ran at (a boss's chain,
                                // a runner's quickened walk cycle).
                                e.mixer.time_scale = 1.0;
                                e.set_clip("idle", 0.2);
                                e.mixer.update(dt);
                                None
                            }
                        } else {
                            e.facing = dx.atan2(dz);
                            // How far this body's strike reaches:
                            // a slamming boss connects across its
                            // whole slam radius, the crowd only at
                            // grab range.
                            let reach = match bn {
                                Some(t) if t.slam > 0.0 => t.slam.max(b.grab_range),
                                _ => b.grab_range,
                            };
                            // A bloodied boss hastens (game #3's
                            // late phase).
                            let mut spd = speed;
                            if let Some(t) = bn {
                                if e.hp < e.hp_max * 0.4 {
                                    spd *= t.late;
                                }
                            }
                            if e.strike_t > 0.0 {
                                // A boss strike in its windup:
                                // the boss holds its ground while
                                // the clock runs, then the hit
                                // lands against wherever the
                                // player stands THEN — step out
                                // of the reach, or roll through
                                // it, and it whiffs. A cycle's
                                // later strikes ride the chain:
                                // a short gap, a fresh swing, a
                                // quicker rate each time.
                                e.strike_t -= dt;
                                if e.strike_t <= 0.0 {
                                    if dist <= reach * 1.15 && !safe {
                                        self.hp -= damage;
                                        self.hurt_t = 0.35;
                                        self.hurt_dir = hurt_rel_angle(self.yaw, px, pz, e.x, e.z);
                                        self.hurt_dir_t = HURT_DIR_SECS;
                                    }
                                    if e.strikes_left > 0 {
                                        e.strikes_left -= 1;
                                        e.strike_idx += 1;
                                        if let Some(t) = bn {
                                            e.strike_t = t.chain_gap;
                                            e.mixer.time_scale = t.rate(e.strike_idx);
                                            e.restart_clip();
                                        } else {
                                            e.strike_t = 0.35;
                                        }
                                    } else if bn.is_some() {
                                        // The chain is spent: back
                                        // to the authored rate for
                                        // whatever comes next.
                                        e.mixer.time_scale = 1.0;
                                    }
                                }
                                e.mixer.update(dt);
                                Some((e.x, e.z, hurt_r))
                            } else if e.charge_windup_t > 0.0 {
                                // A boss dash in its telegraph:
                                // the boss holds its ground facing
                                // the player, legs churning in
                                // place, the warning disc burning
                                // under it (see build_doc). When
                                // the clock runs out the dash
                                // starts — its direction locks at
                                // the player's position then.
                                e.charge_windup_t -= dt;
                                e.mixer.time_scale = 1.8;
                                if e.anim_lock <= 0.0 {
                                    e.set_clip("run", 0.12);
                                }
                                if e.charge_windup_t <= 0.0 {
                                    e.charge_windup_t = 0.0;
                                    if let Some(t) = bn {
                                        begin_charge(e, px, pz, &t);
                                    }
                                }
                                e.mixer.update(dt);
                                Some((e.x, e.z, hurt_r))
                            } else if e.charge_t > 0.0 {
                                // A boss's charge: a locked line
                                // at dash speed, one hit if it
                                // connects, then it is spent.
                                e.charge_t -= dt;
                                let cs = bn.map_or(speed, |t| t.charge_speed);
                                e.x += e.charge_dir[0] * cs * dt;
                                e.z += e.charge_dir[1] * cs * dt;
                                e.phase += dt * cs * 2.6;
                                if e.anim_lock <= 0.0 {
                                    e.set_clip("run", 0.12);
                                }
                                if dist <= b.grab_range + 0.5 {
                                    e.charge_t = 0.0;
                                    e.mixer.time_scale = 1.0;
                                    if !safe {
                                        self.hp -= damage;
                                        self.hurt_t = 0.35;
                                        self.hurt_dir = hurt_rel_angle(self.yaw, px, pz, e.x, e.z);
                                        self.hurt_dir_t = HURT_DIR_SECS;
                                    }
                                } else if e.charge_t <= 0.0 {
                                    // The run spent itself short
                                    // of the player: if it arrived
                                    // inside strike reach, the
                                    // swing follows at once — the
                                    // dash ends in a strike.
                                    e.mixer.time_scale = 1.0;
                                    if dist <= reach {
                                        e.attack_cd = 0.0;
                                    }
                                }
                                e.mixer.update(dt);
                                Some((e.x, e.z, hurt_r))
                            } else if dist > reach {
                                // Closing: the pressure pace —
                                // faster than the stalk, so a
                                // retreating sniper is run down
                                // instead of kited forever.
                                if let Some(t) = bn {
                                    // The dash's band (city's
                                    // charge rule): only inside
                                    // [min, max] of the design's
                                    // charge range, never point-
                                    // blank, never across the map,
                                    // and only off cooldown. What
                                    // starts here is the telegraph;
                                    // the run itself begins when it
                                    // ends (see the windup branch).
                                    if t.charge_range > 0.0
                                        && e.charge_cd <= 0.0
                                        && dist <= t.charge_range
                                        && dist >= t.charge_min_range.max(b.grab_range * 1.5)
                                    {
                                        if t.charge_windup > 0.0 {
                                            e.charge_windup_t = t.charge_windup;
                                        } else {
                                            begin_charge(e, px, pz, &t);
                                        }
                                    }
                                }
                                let press = spd * b.press_speed_mult;
                                e.x += dx / dist.max(1e-4) * press * dt;
                                e.z += dz / dist.max(1e-4) * press * dt;
                                e.phase += dt * press * 2.6;
                                if e.anim_lock <= 0.0 {
                                    e.mixer.time_scale = loco_rate;
                                    e.set_clip(loco_clip, 0.12);
                                }
                                e.mixer.update(dt);
                                Some((e.x, e.z, hurt_r))
                            } else {
                                if bn.is_none() {
                                    // The crowd swings at its
                                    // kind's own rate while it is
                                    // in reach (a boss's tempo is
                                    // its chain's business, below).
                                    e.mixer.time_scale = self.spec.roles[e.role].attack_rate;
                                }
                                if e.anim_lock <= 0.0 {
                                    e.set_clip("attack", 0.1);
                                }
                                if e.attack_cd <= 0.0 {
                                    e.attack_cd = attack_secs;
                                    match bn {
                                        Some(t) => {
                                            // A boss commits: the
                                            // strike lands after
                                            // its windup, and the
                                            // cycle owes `grabs`
                                            // strikes in all — the
                                            // first at the chain's
                                            // opening rate.
                                            e.anim_lock = t.windup + 0.25;
                                            e.strike_t = t.windup;
                                            e.strikes_left = t.grabs.saturating_sub(1);
                                            e.strike_idx = 0;
                                            e.mixer.time_scale = t.rate(0);
                                        }
                                        None => {
                                            e.anim_lock = 0.45;
                                            // A fresh swing for
                                            // every grab: the
                                            // attack clip used to
                                            // free-run and wrap, so
                                            // most grabs landed in
                                            // its dead tail and the
                                            // swing the player saw
                                            // was unsynced drift.
                                            if e.clip == "attack" {
                                                e.restart_clip();
                                            }
                                            // The grab lands —
                                            // unless the grace or
                                            // a roll's i-frames
                                            // cover the player.
                                            if !safe {
                                                self.hp -= damage;
                                                self.hurt_t = 0.35;
                                                // Remember where it
                                                // came from: the
                                                // marker points the
                                                // player's thumb at
                                                // the attacker,
                                                // behind included.
                                                self.hurt_dir =
                                                    hurt_rel_angle(self.yaw, px, pz, e.x, e.z);
                                                self.hurt_dir_t = HURT_DIR_SECS;
                                            }
                                        }
                                    }
                                }
                                e.mixer.update(dt);
                                Some((e.x, e.z, hurt_r))
                            }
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
        // No live body stands inside a protected zone, however
        // it got there: a chase that crossed the edge, the
        // separation shove, or a zone opening around it the
        // moment a hub fell. The one exception is a body holding
        // a pass (the player shot it from inside) — and even a
        // pass opens nothing while the respawn grace runs.
        for e in self.enemies.iter_mut() {
            if e.state == EState::Live && !(e.zone_pass && grace <= 0.0) {
                Self::push_out_of_zones(&zones, b.protect_radius, &mut e.x, &mut e.z);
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
        let mut eye = self.eye();
        // The roll's dip: the eye drops through the dash's
        // middle and is back at height by its end.
        if self.roll_t > 0.0 && self.spec.balance.roll_secs > 0.0 {
            let p = 1.0 - self.roll_t / self.spec.balance.roll_secs;
            eye[1] -= self.spec.balance.roll_dip * (p * std::f32::consts::PI).sin();
        }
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

    /// The tap that ended quickly and near its start — from
    /// either stick's tap path or from tap-only space: the
    /// MENU chip first, then the weapon chips and the reload
    /// chip, then lock-on selection, then empty space (which
    /// clears the lock).
    /// The quick-turn: the yaw flips by exactly π, the pitch
    /// untouched. The auto-turn anchor (while its flag is on)
    /// turns with the view, like a camera-stick drag does.
    fn quick_turn(&mut self) {
        self.yaw = wrap_angle(self.yaw + std::f32::consts::PI);
        if let Some(a) = &mut self.turn_anchor {
            *a = wrap_angle(*a + std::f32::consts::PI);
        }
    }

    /// The dodge roll: a dash in the move stick's direction
    /// (the facing, while the stick is neutral), i-frames from
    /// the press for Balance `roll_iframe_secs`. Every caller —
    /// the ROLL chip, the host's dodge button, a key — asks
    /// this one function; the cooldown answers the repeats.
    fn start_roll(&mut self) {
        if self.phase != Phase::Play || self.menu_open {
            return;
        }
        let b = self.spec.balance;
        if self.roll_t > 0.0 || self.roll_cd > 0.0 {
            return;
        }
        let dir = self.input_dir();
        let mag = (dir.0 * dir.0 + dir.1 * dir.1).sqrt();
        let (sy, cy) = (self.yaw.sin(), self.yaw.cos());
        let wish = (-cy * dir.0 - sy * dir.1, sy * dir.0 - cy * dir.1);
        let wl = (wish.0 * wish.0 + wish.1 * wish.1).sqrt();
        self.roll_dir = if mag > 0.2 && wl > 1e-4 {
            [wish.0 / wl, wish.1 / wl]
        } else {
            [sy, cy]
        };
        self.roll_t = b.roll_secs;
        self.roll_safe_t = b.roll_iframe_secs;
        self.roll_cd = b.roll_cooldown;
    }

    /// The camera's roll while a dodge roll runs: tilted into
    /// the dash, peaking mid-dash, gone at both ends. A forward
    /// roll (dash along the facing) reads as a pure dip — the
    /// eye drop in `cam_view` — with no tilt.
    fn cam_roll(&self) -> f32 {
        let b = self.spec.balance;
        if self.roll_t <= 0.0 || b.roll_secs <= 0.0 {
            return 0.0;
        }
        let p = 1.0 - self.roll_t / b.roll_secs;
        let arc = (p * std::f32::consts::PI).sin();
        // The dash's sideways component, signed: +1 running to
        // the view's right (the gun_props right vector is
        // (-cos yaw, sin yaw) in xz; the cross product's y of
        // facing x dash is -1 for a rightward dash).
        let side = -(self.yaw.cos() * self.roll_dir[0] - self.yaw.sin() * self.roll_dir[1]);
        -side * b.roll_cam_tilt * arc
    }

    fn handle_tap(&mut self, x: f32, y: f32, w: f32, h: f32) {
        if self.phase != Phase::Play {
            return;
        }
        // The MENU chip (top right, under the ammo block) opens
        // the management screen and pauses the run.
        if in_rect(x, y, menu_button_rect(w, h)) {
            self.open_menu();
            return;
        }
        // Weapon chips (bottom centre): chip slot k is the
        // k-th weapon in DISPLAY order, not the k-th save index.
        let order = self.display_order();
        for (slot, r) in weapon_chip_rects(w, h, self.spec.weapons.len())
            .iter()
            .enumerate()
        {
            if in_rect(x, y, *r) {
                self.switch_weapon(order[slot]);
                return;
            }
        }
        // The reload chip (right of centre on the chip row)
        // — only while it is on screen; a hidden chip's spot
        // falls through to the lock pick like any other tap.
        if self.reload_chip_visible() && in_rect(x, y, reload_chip_rect(w, h)) {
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
        // While the menu is open the run is paused and the
        // screen belongs to the menu alone: presses are tracked
        // as menu tap candidates, and the play controls (stick,
        // FIRE, look) see nothing.
        if self.menu_open {
            match ev.phase {
                PointerPhase::Begin => {
                    if !self.live_pointers.contains(&ev.id) {
                        self.live_pointers.push(ev.id);
                        self.menu_tap = Some((ev.id, ev.x, ev.y, t));
                    }
                }
                PointerPhase::Move => {
                    if let Some((id, sx, sy, _)) = self.menu_tap {
                        if id == ev.id {
                            let d = ((ev.x - sx).powi(2) + (ev.y - sy).powi(2)).sqrt();
                            if d > b.tap_slop_px {
                                self.menu_tap = None;
                            }
                        }
                    }
                }
                PointerPhase::End | PointerPhase::Cancel => {
                    self.live_pointers.retain(|&p| p != ev.id);
                    if let Some((id, sx, sy, t0)) = self.menu_tap.take() {
                        let d = ((ev.x - sx).powi(2) + (ev.y - sy).powi(2)).sqrt();
                        if id == ev.id
                            && ev.phase == PointerPhase::End
                            && t - t0 <= b.tap_secs
                            && d <= b.tap_slop_px
                        {
                            self.handle_menu_tap(ev.x, ev.y, w, h);
                        }
                    }
                }
            }
            return;
        }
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
                if in_rect(ev.x, ev.y, roll_rect(w, h)) && self.roll_id.is_none() {
                    // The ROLL chip above the FIRE button: a
                    // button, not a tap — the roll fires on the
                    // press itself, and the press is claimed so
                    // it never becomes a stick push or a lock
                    // pick. It is checked FIRST, before the
                    // FIRE disc below: the chip sits one gap
                    // over the disc's rim, inside the disc's
                    // generous claim circle, and the visible
                    // control wins over the invisible padding.
                    self.roll_id = Some(ev.id);
                    self.start_roll();
                } else if d_fire <= fr * 1.35 {
                    if self.fire_id.is_none() {
                        self.fire_id = Some(ev.id);
                    }
                } else if ev.x < w * 0.5 && self.finger_id.is_none() {
                    self.finger_id = Some(ev.id);
                    self.finger = Some((ev.x, ev.y));
                    // The stick claims this half first — but a
                    // press that ends quickly, near its start,
                    // was a tap (on an enemy there, or a weapon
                    // chip), and the tap must not be dropped:
                    // remember it and let the End decide. (The
                    // lock-switch audit, 2026-11-25: taps in this
                    // half never reached handle_tap before.)
                    self.stick_tap = Some((ev.id, ev.x, ev.y, t));
                    // The base is pinned at the MOVE slot's rest
                    // centre (the anchored standard, 「土台固定」):
                    // the thumb may fall anywhere in this half —
                    // the stick it gets is the one waiting there,
                    // and it never relocates for the whole touch.
                    self.base = stick::layout::move_base(w, h);
                } else if in_rect(ev.x, ev.y, quick_turn_rect(w, h)) && self.turn_id.is_none() {
                    // The quick-turn chip above the camera
                    // stick: a button, not a tap — the turn
                    // fires on the press itself, and the press
                    // is claimed so it never becomes a camera
                    // drag or a lock pick.
                    self.turn_id = Some(ev.id);
                    self.quick_turn();
                } else if ev.x >= w * 0.5 && ev.y >= h * 0.5 && self.cam_id.is_none() {
                    // The camera stick claims the bottom-right
                    // (the twin-stick layout): its base is pinned
                    // at the CAMERA slot's rest centre, like the
                    // move stick opposite (「土台固定」). A press
                    // that ends quickly, near its start, was a
                    // tap, not a turn — remember it and let the
                    // End decide, like the move stick's own tap
                    // path.
                    self.cam_id = Some(ev.id);
                    self.cam_finger = Some((ev.x, ev.y));
                    self.cam_last = (ev.x, ev.y);
                    self.cam_tap = Some((ev.id, ev.x, ev.y, t));
                    self.cam_base = stick::layout::cam_base(w, h);
                } else if self.tap_cand.is_none() {
                    // Anywhere else is tap-only space: a drag
                    // here turns nothing (the anywhere-drag look
                    // is gone with the layout rework), while a
                    // quick tap still picks a lock or a chip.
                    self.tap_cand = Some((ev.id, ev.x, ev.y, t));
                }
            }
            PointerPhase::Move => {
                if Some(ev.id) == self.finger_id {
                    self.finger = Some((ev.x, ev.y));
                    // The base does not follow: it is pinned at
                    // the MOVE slot (「土台固定」); only the knob
                    // travels, clamped at the rim by the draw.
                    // A real push cancels the tap reading.
                    if let Some((id, sx, sy, _)) = self.stick_tap {
                        if id == ev.id {
                            let d = ((ev.x - sx).powi(2) + (ev.y - sy).powi(2)).sqrt();
                            if d > b.tap_slop_px {
                                self.stick_tap = None;
                            }
                        }
                    }
                } else if Some(ev.id) == self.cam_id {
                    self.cam_finger = Some((ev.x, ev.y));
                    // The camera base is pinned too (「土台固定」):
                    // the drawn stick stays on the CAMERA slot
                    // while the finger's travel turns the view.
                    // A press that strays past the slop is a
                    // turn, not a tap: it joins the look from
                    // here (anchored at the press point, so the
                    // first delta is not lost).
                    if let Some((_, sx, sy, _)) = self.cam_tap {
                        let d = ((ev.x - sx).powi(2) + (ev.y - sy).powi(2)).sqrt();
                        if d > b.tap_slop_px {
                            self.cam_tap = None;
                            self.cam_last = (sx, sy);
                        }
                    }
                    if self.cam_tap.is_none() {
                        let dx = ev.x - self.cam_last.0;
                        let dy = ev.y - self.cam_last.1;
                        self.cam_last = (ev.x, ev.y);
                        let dyaw = -dx * b.look_sens;
                        self.yaw += dyaw;
                        // The auto-turn anchor (while the flag
                        // is on) turns with the view, so steering
                        // by the camera stick never fights it.
                        if let Some(a) = &mut self.turn_anchor {
                            *a = wrap_angle(*a + dyaw);
                        }
                        self.pitch =
                            (self.pitch - dy * b.look_sens).clamp(b.pitch_min, b.pitch_max);
                    }
                } else if let Some((id, sx, sy, _)) = self.tap_cand {
                    // A tap-only press that wanders past the
                    // slop is neither a tap nor a turn: it dies.
                    if id == ev.id {
                        let d = ((ev.x - sx).powi(2) + (ev.y - sy).powi(2)).sqrt();
                        if d > b.tap_slop_px {
                            self.tap_cand = None;
                        }
                    }
                }
            }
            PointerPhase::End | PointerPhase::Cancel => {
                self.live_pointers.retain(|&p| p != ev.id);
                if Some(ev.id) == self.finger_id {
                    self.finger = None;
                    self.finger_id = None;
                    // The stick press that never became a push
                    // was a tap after all: route it like any
                    // other tap (lock pick, chips, MENU).
                    if let Some((id, sx, sy, t0)) = self.stick_tap.take() {
                        let d = ((ev.x - sx).powi(2) + (ev.y - sy).powi(2)).sqrt();
                        if id == ev.id
                            && ev.phase == PointerPhase::End
                            && t - t0 <= b.tap_secs
                            && d <= b.tap_slop_px
                        {
                            self.handle_tap(ev.x, ev.y, w, h);
                        }
                    }
                }
                if Some(ev.id) == self.fire_id {
                    self.fire_id = None;
                }
                if Some(ev.id) == self.turn_id {
                    self.turn_id = None;
                }
                if Some(ev.id) == self.roll_id {
                    self.roll_id = None;
                }
                if Some(ev.id) == self.cam_id {
                    self.cam_id = None;
                    self.cam_finger = None;
                    // The camera press that never became a
                    // turn was a tap after all.
                    if let Some((_, sx, sy, t0)) = self.cam_tap.take() {
                        let d = ((ev.x - sx).powi(2) + (ev.y - sy).powi(2)).sqrt();
                        if ev.phase == PointerPhase::End
                            && t - t0 <= b.tap_secs
                            && d <= b.tap_slop_px
                        {
                            self.handle_tap(ev.x, ev.y, w, h);
                        }
                    }
                }
                if let Some((id, sx, sy, t0)) = self.tap_cand {
                    if id == ev.id {
                        self.tap_cand = None;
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
// ------------------------------------------------------- UI style ----
//
// The play-screen control language (the polish pass, after
// the big mobile FPS HUDs — COD Mobile / PUBG Mobile):
// translucent smoke fills, one hairline pale edge, off-white
// ink, a single warm accent, icons over captions. Every
// control on the play screen speaks it — the sticks, the
// FIRE disc, every chip — so nothing reads as a debug button.
const UI_FILL: [u8; 4] = [15, 18, 23, 168];
const UI_FILL_HI: [u8; 4] = [34, 40, 48, 210];
const UI_EDGE: [u8; 4] = [228, 234, 240, 115];
const UI_INK: [u8; 4] = [238, 242, 246, 255];
const UI_DIM: [u8; 4] = [176, 186, 196, 255];
const UI_ACCENT: [u8; 4] = [255, 178, 92, 255];

/// One chip in the shared style: a smoke fill with a hairline
/// pale edge (the stroke band), and — while `active` — an
/// accent underline instead of a louder fill.
fn ui_chip(list: &mut DrawList, r: [f32; 4], s: f32, active: bool) {
    let mut fill = Quad::new(
        r[0],
        r[1],
        r[2],
        r[3],
        if active { UI_FILL_HI } else { UI_FILL },
    );
    fill.radius = 9.0 * s;
    list.quads.push(fill);
    let mut edge = Quad::new(r[0], r[1], r[2], r[3], UI_EDGE);
    edge.radius = 9.0 * s;
    edge.stroke = 1.6 * s;
    list.quads.push(edge);
    if active {
        list.quads.push(Quad::new(
            r[0] + 10.0 * s,
            r[1] + r[3] - 5.2 * s,
            r[2] - 20.0 * s,
            2.4 * s,
            UI_ACCENT,
        ));
    }
}

/// One round control in the shared style: a smoke face with
/// a hairline pale ring (accent while the caller says so).
/// Glyphs are the caller's job.
fn ui_disc(list: &mut DrawList, c: (f32, f32), r: f32, s: f32, face: [u8; 4], ring: [u8; 4]) {
    let mut disc = Quad::new(c.0 - r, c.1 - r, r * 2.0, r * 2.0, face);
    disc.radius = r;
    list.quads.push(disc);
    let mut edge = Quad::new(c.0 - r, c.1 - r, r * 2.0, r * 2.0, ring);
    edge.radius = r;
    edge.stroke = 1.8 * s;
    list.quads.push(edge);
}

/// The sticks in the shared style: smoke base, hairline rim,
/// a soft off-white knob — the stock look's lavender is the
/// kit's own "homemade" tell, and it goes here.
fn ui_stick_look() -> stick::StickLook {
    stick::StickLook {
        base: [13, 16, 21, 128],
        rim: [228, 234, 240, 115],
        neck: [120, 129, 140, 84],
        knob: [206, 213, 221, 198],
        glint: [255, 255, 255, 84],
        rest: [[13, 16, 21, 66], [228, 234, 240, 58], [228, 234, 240, 42]],
    }
}

fn hud_scale(w: f32, h: f32) -> f32 {
    (w.min(h) / 400.0).max(0.8)
}

/// The FIRE button: centre-bottom (the twin-stick layout
/// rework, Saka 2026-11-26 — it sits where the old reload chip
/// was, between the two sticks, under the firing thumb's rest).
/// The ACTION slot of the cross-title standard
/// (`game_core::stick::layout`, docs/CONTROLS.md).
fn fire_layout(w: f32, h: f32) -> ((f32, f32), f32) {
    stick::layout::action(w, h)
}

/// The camera stick's rest position: bottom right, where the
/// FIRE disc used to sit — the right thumb's home now turns
/// the eye instead. The CAMERA slot of the cross-title standard.
fn cam_stick_rest(w: f32, h: f32) -> (f32, f32) {
    stick::layout::cam_rest(w, h)
}

/// The auxiliary chips' shared baseline: ONE row for ROLL,
/// RELOAD and BACK (Saka's playtest call, 2026-11-27: the
/// chips used to sit on three different lines — ROLL over the
/// move stick, BACK over the camera stick, RELOAD over FIRE —
/// 「BACKともズレててダサい」). The row's bottom edge floats
/// one standard gap (`stick::layout::ABOVE_ACTION_GAP`) above
/// the FIRE disc's rim; every chip bottoms out on it, so the
/// three read as one ruled line across the screen.
fn chip_row_bottom(w: f32, h: f32) -> f32 {
    let s = hud_scale(w, h);
    let (fc, fr) = fire_layout(w, h);
    fc.1 - fr - stick::layout::ABOVE_ACTION_GAP * s
}

/// The quick-turn button: a small chip above the camera
/// stick's rest home, on the shared chip row. A press flips
/// the yaw by π — the genre's answer to "something is behind
/// me" on a phone, where swinging the stick around is slow.
fn quick_turn_rect(w: f32, h: f32) -> [f32; 4] {
    let s = hud_scale(w, h);
    let (bw, bh) = (64.0 * s, 30.0 * s);
    let c = cam_stick_rest(w, h);
    let bottom = chip_row_bottom(w, h);
    [c.0 - bw * 0.5, bottom - bh, bw, bh]
}

/// The ROLL chip: directly above the FIRE button — the
/// layout's SUB-ACTION slot, on the shared chip row. It used
/// to float above the move stick, where the left thumb (busy
/// holding the stick) could not reach it (Saka's playtest,
/// 2026-11-27); above FIRE the right thumb's travel to the
/// trigger passes over it. A press fires the dodge roll
/// itself.
fn roll_rect(w: f32, h: f32) -> [f32; 4] {
    let s = hud_scale(w, h);
    let (bw, bh) = (64.0 * s, 30.0 * s);
    let (fc, _) = fire_layout(w, h);
    let bottom = chip_row_bottom(w, h);
    [fc.0 - bw * 0.5, bottom - bh, bw, bh]
}

/// The reload chip: right of centre on the shared chip row,
/// between ROLL and BACK (the row is crowded — the chip runs
/// slimmer than its siblings to fit the band). It is
/// CONTEXTUAL — drawn (and tappable) only while a reload is
/// available or in progress; see `reload_chip_visible`.
fn reload_chip_rect(w: f32, h: f32) -> [f32; 4] {
    let s = hud_scale(w, h);
    let (cw, ch) = (44.0 * s, 30.0 * s);
    let (fc, _) = fire_layout(w, h);
    let cc = cam_stick_rest(w, h);
    let cx = (fc.0 + cc.0) * 0.5;
    let bottom = chip_row_bottom(w, h);
    [cx - cw * 0.5, bottom - ch, cw, ch]
}

/// The MENU chip on the play HUD: top right, under the ammo
/// block. Tapping it opens the management menu.
fn menu_button_rect(w: f32, h: f32) -> [f32; 4] {
    let s = hud_scale(w, h);
    [w - 80.0 * s, 58.0 * s, 66.0 * s, 30.0 * s]
}

/// The menu screen's tap targets, shared by the drawing and
/// the tap routing so the two can never drift apart.
struct MenuLayout {
    panel: [f32; 4],
    weapons: Vec<[f32; 4]>,
    heal_use: [f32; 4],
    close: [f32; 4],
}

fn menu_layout(w: f32, h: f32) -> MenuLayout {
    let s = hud_scale(w, h);
    let pw = w * 0.88;
    let ph = 480.0 * s;
    let x = (w - pw) * 0.5;
    let y = (h - ph) * 0.5;
    let inner_x = x + 18.0 * s;
    let inner_w = pw - 36.0 * s;
    let mut weapons = Vec::new();
    let mut ry = y + 106.0 * s;
    for _ in 0..4 {
        weapons.push([inner_x, ry, inner_w, 44.0 * s]);
        ry += 50.0 * s;
    }
    let heal_use = [
        inner_x + inner_w - 92.0 * s,
        y + 340.0 * s,
        92.0 * s,
        36.0 * s,
    ];
    let close = [
        x + pw * 0.5 - 60.0 * s,
        y + ph - 58.0 * s,
        120.0 * s,
        40.0 * s,
    ];
    MenuLayout {
        panel: [x, y, pw, ph],
        weapons,
        heal_use,
        close,
    }
}

/// The weapon chips along the bottom centre, one slot per
/// weapon in the spec (slot k is the k-th weapon in DISPLAY
/// order — see `display_order`; un-owned ones simply do not
/// draw). The classic width holds while the row fits;
/// a fourth chip narrows them all instead of pushing the
/// row off the screen's edges.
fn weapon_chip_rects(w: f32, h: f32, n: usize) -> Vec<[f32; 4]> {
    let s = hud_scale(w, h);
    let n = n.max(1);
    let gap = 8.0 * s;
    let cw = (92.0 * s).min((w - 16.0 * s - gap * (n - 1) as f32) / n as f32);
    let ch = 40.0 * s;
    let total = cw * n as f32 + gap * (n - 1) as f32;
    let x0 = (w - total) * 0.5;
    let y = h - ch - 10.0 * s;
    (0..n)
        .map(|i| [x0 + (cw + gap) * i as f32, y, cw, ch])
        .collect()
}

impl ForestFpsDark {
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

    /// The graphics-tier knobs only the kit can apply (`quality.rs`):
    /// the non-solid scatter thins with the tier's `atmo` share and
    /// the fireflies with its `particles` share. The doc rebuilds
    /// every frame, so a tier change lands on the next frame by
    /// itself. Gameplay numbers never read either knob.
    pub fn set_quality_hints(&mut self, atmo: f32, particles: f32) {
        self.hint_atmo = atmo;
        self.hint_particles = particles;
    }

    /// Scatter density for the active tier: the full set is the max
    /// tier's (`atmo` 1.4), and the dressing stream keeps a prefix
    /// of its placements (under the fixed hash order `build_doc`
    /// applies) as the share drops, so a thinner forest is the
    /// same forest with pieces missing — never a different one
    /// (the garden's rule). Solid and occluding scatter is the
    /// sim's geometry (collision cylinders, sight blockers) and is
    /// never thinned; only the non-solid detail / feature / ring
    /// dressing scales.
    fn density(&self) -> f32 {
        (self.hint_atmo / 1.4).clamp(0.2, 1.0)
    }

    fn build_doc(&mut self) {
        let b = self.spec.balance;
        let mut doc = WorldDoc {
            version: 1,
            genre: Some(GAME_ID.into()),
            half: b.play_half + 6.0,
            ground: Some(false),
            // Dark palette: blue-hour night. The sky doubles as
            // the fog colour in the lowering, so a deep blue sky
            // makes the whole distance read as night at once; the
            // hemisphere drops to moonlit blue over near-black
            // ground bounce, and the fog band closes in hard —
            // the forest ends in dark, not in a horizon. Bloom
            // and vignette rise so the lanterns, crystals and
            // fireflies carry the warm accents.
            sky: Some([24, 36, 68, 255]),
            hemi_sky: Some([0.30, 0.38, 0.58]),
            hemi_ground: Some([0.05, 0.06, 0.09]),
            bloom: Some(0.55),
            vignette: Some(0.5),
            fxaa: Some(true),
            tonemap: Some(true),
            ..WorldDoc::default()
        };
        doc.fog_start = Some(13.0);
        doc.fog_end = Some(92.0);
        // The forest floor: a near-black underlay slab past the
        // walls, then a 20 m tile grid of photoreal ground scans
        // (Poly Haven, CC0, 2K diffuse) over the play square. Tiles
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
            [7, 10, 16],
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
                    ("assets/textures/forest_fps_dark/ground_dirt.png", 2.0)
                } else if path_edge || h % 10 >= 7 {
                    ("assets/textures/forest_fps_dark/ground_forest.png", 2.0)
                } else if h % 10 == 6 {
                    ("assets/textures/forest_fps_dark/ground_leaves.png", 3.0)
                } else {
                    ("assets/textures/forest_fps_dark/ground_leaves.png", 2.0)
                };
                let patch =
                    0.84 + 0.13 * (0.5 + 0.5 * (x * 0.045 + 1.7).sin() * (z * 0.038 - 0.6).cos());
                // Moonlight multiply: the scans are daylight
                // photographs, so the tile tint crushes them to
                // blue-night values (and keeps the patchiness).
                let tint = [
                    (148.0 * patch) as u32,
                    (168.0 * patch) as u32,
                    (208.0 * patch) as u32,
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
                    [22, 32, 50],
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
                [46, 84, 44]
            } else if active {
                [92, 72, 38]
            } else {
                [44, 40, 32]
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
                    // Dark variant: the lanterns actually light
                    // their clearing — a warm point light at each
                    // stand, the night scene's warm accents
                    // against the moonlight key.
                    let lname = format!("hub-lantern-{hi}-{k}");
                    doc.lights.push(light(
                        (1 + hi * 2 + k) as u32,
                        &lname,
                        [lx, 1.35, lz],
                        [0.0, 0.0, 0.0],
                        [1.0, 0.6, 0.26],
                        1.6,
                        13.0,
                        false,
                    ));
                }
            }
            for k in 0..3 {
                let ang = rot + 1.7 + k as f32 * 2.1;
                let r = 8.6 + (k % 2) as f32 * 1.8;
                let (mx, mz) = (h.pos[0] + ang.cos() * r, h.pos[1] + ang.sin() * r);
                if k % 2 == 0 && glb_ready(PH_MOSS_GLB) {
                    let mut p = glb_prop(
                        &format!("hub-moss-{hi}-{k}"),
                        PH_MOSS_GLB,
                        "hub_moss",
                        [mx, 0.0, mz],
                        [12.0, 12.0, 12.0],
                        [255, 255, 255],
                        0.0,
                        None,
                    );
                    p.shadow_alpha = true;
                    doc.props.push(p);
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
        // The forest itself. Dark variant: every scatter body is
        // multiplied by a cool moonlight tint — the albedo
        // re-grade that turns noon stock into night growth.
        // Tier density: the dressing stream (non-solid,
        // non-occluding — the detail / feature / ring passes)
        // thins with the tier; solids always draw, so the visible
        // forest and the sim's forest never disagree. The kept set
        // is a prefix of the stream under a fixed hash order (the
        // garden's prefix rule): the spec list itself is a grid
        // sweep, so a literal prefix would strip one corner of
        // the map bare and leave the rest dressed — the hash order
        // is spatially uniform, and a lower tier's set stays a
        // subset of every higher tier's. Prop ids keep the spec
        // index, and every scatter model stays declared below, so
        // a tier change moves no mesh key.
        let density = self.density();
        // The meadow (LOOKS slice): grass-2 fields over the play
        // square, thinned by the same tier share as the dressing.
        doc.grass = meadow_fields(&self.spec.hubs, density);
        for (i, s) in self.spec.scatter.iter().enumerate() {
            if !s.solid && !s.occludes {
                let rank = (i as u32).wrapping_mul(0x9E37_79B1);
                let rank = ((rank >> 9) & 0x7FFF) as f32 / 32768.0;
                if rank >= density {
                    continue;
                }
            }
            if glb_ready(&s.glb) {
                let mut p = glb_prop(
                    &format!("scatter-{i}"),
                    &s.glb,
                    "scatter",
                    [s.pos[0], 0.0, s.pos[1]],
                    [s.scale; 3],
                    [168, 186, 214],
                    0.0,
                    None,
                );
                p.yaw = s.yaw;
                p.shadow_alpha = foliage_shadow_alpha(&s.glb);
                doc.props.push(p);
                // The split foliage companion rides the same
                // transform (the two GLBs recompose the source
                // scan) and carries the alpha-tested shadow flag
                // for the pair. It is emitted inside this same
                // loop iteration, so the tier density thinning
                // above keeps or drops the pair together.
                if let Some(comp) = foliage_companion(&s.glb) {
                    if glb_ready(comp) {
                        let mut c = glb_prop(
                            &format!("scatter-{i}-foliage"),
                            comp,
                            "scatter_foliage",
                            [s.pos[0], 0.0, s.pos[1]],
                            [s.scale; 3],
                            [168, 186, 214],
                            0.0,
                            None,
                        );
                        c.yaw = s.yaw;
                        c.shadow_alpha = true;
                        doc.props.push(c);
                    }
                }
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
        // Fireflies: two dozen drifting points of light, pure
        // dressing. Anchors are a pure function of the index (an
        // integer hash spread over the play square) and the
        // drift a function of the kit clock, so they cost no
        // state; primitive spheres ride the doc from the first
        // frame, so nothing appears mid-run (first-occurrence).
        // The count is the tier's `particles` share of the full
        // 26 (a prefix of the same index stream).
        let ft = self.t + self.run_t;
        let flies = ((26.0 * self.hint_particles.clamp(0.0, 1.0)).round() as u32).clamp(1, 26);
        for i in 0..flies {
            let h1 = i.wrapping_mul(0x9E37_79B1);
            let ax = ((h1 >> 8) % 2000) as f32 / 2000.0 * 220.0 - 110.0;
            let az = ((h1 >> 18) % 2000) as f32 / 2000.0 * 220.0 - 110.0;
            let ph = (h1 % 628) as f32 / 100.0;
            let x = ax + (ft * 0.23 + ph).sin() * 2.6;
            let z = az + (ft * 0.19 + ph * 1.7).cos() * 2.6;
            let y = 1.1 + 0.55 * (ft * 0.6 + ph * 2.3).sin();
            let pulse = 1.1 + 0.9 * (ft * 1.3 + ph * 3.1).sin();
            doc.props.push(prop(
                &format!("firefly-{i}"),
                "sphere",
                "firefly",
                [x, y, z],
                [0.055, 0.055, 0.055],
                [206, 255, 150],
                pulse.max(0.15),
                0.4,
                0.0,
            ));
        }
        // Dropped weapons (the pickup rule): a drop still in
        // the world floats over a pulsing glow disc, turning
        // slowly, until the player walks over it. The models
        // are named in the first-frame declaration like every
        // other weapon, so a drop never loads mid-run. Props
        // are keyed by the drop's own index — several drops
        // now share the launcher.
        let ri = self.rocket_index();
        for (i, p) in self.spec.pickups.iter().enumerate() {
            let taken = self.pickups_taken.get(i).copied().unwrap_or(false);
            let carried = self.owned.get(p.weapon).copied().unwrap_or(false);
            // Gone once taken. A permanent weapon's drop is
            // its ownership made visible, so an owned gun's
            // drop is gone even on a save too old to know the
            // taken flags; the launcher's untaken drops stay
            // out while one is held — the next tube, waiting.
            if taken || (carried && p.weapon != ri) {
                continue;
            }
            let wd = &self.spec.weapons[p.weapon];
            let pulse = 1.5 + 0.7 * (ft * 2.0 + i as f32).sin();
            doc.props.push(prop(
                &format!("pickup-glow-{i}"),
                "sphere",
                "pickup_glow",
                [p.pos[0], 0.1, p.pos[1]],
                [1.6, 0.12, 1.6],
                [255, 186, 92],
                pulse.max(0.4),
                0.4,
                0.0,
            ));
            if glb_ready(&wd.glb) {
                let bob = 0.08 * (ft * 1.4 + i as f32 * 2.0).sin();
                let mut gun = glb_prop(
                    &format!("pickup-{i}"),
                    &wd.glb,
                    "pickup",
                    [p.pos[0], 1.0 + bob, p.pos[1]],
                    [1.0, 1.0, 1.0],
                    [255, 255, 255],
                    0.0,
                    None,
                );
                gun.yaw = ft * 0.9 + i as f32 * 1.7;
                doc.props.push(gun);
            }
        }
        // Healing items: the placed spots (until collected) and
        // the kill drops (while they lie there). All primitives
        // — a green glow disc, a bobbing orb and a white cross —
        // so a drop appearing mid-run loads nothing and declares
        // nothing; the prop set's model multiset never changes.
        for (i, p) in self.spec.heal_spots.iter().enumerate() {
            if self.heal_taken.get(i).copied().unwrap_or(false) {
                continue;
            }
            self.heal_prop(&mut doc, &format!("heal-spot-{i}"), p, ft);
        }
        for (i, p) in self.heal_drops.iter().enumerate() {
            self.heal_prop(&mut doc, &format!("heal-drop-{i}"), p, ft + i as f32);
        }
        // The horde. EVERY enemy rides the doc from the first
        // frame, in roster order — the pending and the gone are
        // parked at zero scale. This is load-bearing, not
        // tidiness: the renderer's mesh table is keyed by the
        // doc's slot multiset (`gpu_mesh_key` counts one skinned
        // slot group per walker in the doc), so a walker entering
        // the doc (a wave dripping in as the player closes on a
        // hub) or leaving it (a corpse expiring) changes the key
        // and the renderer drops and re-uploads EVERY mesh — the
        // whole photoreal set, a freeze of seconds on a phone,
        // mid-move. With the multiset constant the key never
        // moves after boot and no re-upload can fire mid-run.
        for (i, e) in self.enemies.iter().enumerate() {
            let role = &self.spec.roles[e.role];
            let (_, _, _, _, _, body_scale, body_tint) = self.body(e);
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
            w.scale = Some(if matches!(e.state, EState::Live | EState::Dead) {
                [body_scale; 3]
            } else {
                [0.0; 3]
            });
            w.color = Some(body_tint);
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
        // A dashing boss's telegraph: while its charge winds
        // up, a warning disc burns under it and swells as the
        // run nears (the lock ring's primitive in the slam's
        // warning colour) — the ground read for the dash, the
        // way the strike's read is its attack clip.
        for (i, e) in self.enemies.iter().enumerate() {
            if e.boss.is_none() || e.state != EState::Live || e.charge_windup_t <= 0.0 {
                continue;
            }
            let bd = &self.spec.bosses[e.boss.unwrap()];
            let p = 1.0 - e.charge_windup_t / bd.charge_windup.max(1e-4);
            let r = 1.1 + 0.5 * p.clamp(0.0, 1.0);
            doc.props.push(prop(
                &format!("boss-tell-{i}"),
                "cylinder",
                "lock_ring",
                [e.x, 0.06, e.z],
                [r, 0.05, r],
                [255, 70, 40],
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
        models.extend([
            PH_FIR_TREE_FOLIAGE_GLB,
            PH_ISLAND_FOLIAGE_GLB,
            PH_SEARSIA_FOLIAGE_GLB,
            PH_PINE_SAPLING_FOLIAGE_GLB,
        ]);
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
            roll: self.cam_roll(),
        });
        // The key light is the moon: high, cool blue, dimmer
        // than the shipped forest's warm sun, still wide enough
        // to wash the whole map.
        doc.lights.push(light(
            0,
            "key",
            [-40.0, 110.0, 20.0],
            [0.0, 0.0, 0.0],
            [0.52, 0.66, 1.05],
            0.95,
            280.0,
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
        // The menu is a standalone screen (the renderer's text
        // pass draws every text after every quad, so a menu
        // layered over the play HUD would scramble).
        if self.menu_open {
            self.hud_menu(&mut list, w, h, s);
            return list;
        }
        // Hurt vignette.
        if self.hurt_t > 0.0 {
            let a = (self.hurt_t / 0.35 * 90.0) as u8;
            list.quads.push(Quad::new(0.0, 0.0, w, h, [255, 40, 30, a]));
        }
        // Damage-direction marker: a short red arc segment on
        // the screen edge the last grab came from — behind
        // reads at the bottom edge. It fades over HURT_DIR_SECS.
        if self.hurt_dir_t > 0.0 {
            let a = (self.hurt_dir_t / HURT_DIR_SECS * 220.0) as u8;
            for k in -2..=2 {
                let ang = self.hurt_dir + k as f32 * 0.15;
                let (mx, my) = hurt_marker_pos(ang, w, h, s);
                let sz = if k == 0 { 13.0 * s } else { 9.0 * s };
                let mut seg = Quad::new(mx - sz * 0.5, my - sz * 0.5, sz, sz, [255, 60, 40, a]);
                seg.radius = sz * 0.5;
                list.quads.push(seg);
            }
        }
        // The hub boss, while one is on the field: the shared
        // boss part presents it — the entrance banner while its
        // beat runs, the named bar with its weapon weakness
        // after. (The part's own rule: the bar hides while the
        // banner is posted; the banner is already saying it.)
        if let Some(bi) = self.boss_on_field() {
            let e = &self.enemies[bi];
            let bd = &self.spec.bosses[e.boss.unwrap_or(0)];
            let weak_name = self.spec.weapons[bd.weak_weapon].name.as_str();
            let weak_tint = [
                [140, 220, 255, 255],
                [255, 205, 90, 255],
                [255, 130, 80, 255],
            ][bd.weak_weapon.min(2)];
            if self.boss_beat.active() && self.boss_seen == Some(bi) {
                crate::game_core::boss::draw_entrance_banner(
                    &mut list,
                    &bd.name,
                    Some((weak_name, weak_tint)),
                    w,
                    h,
                    s,
                );
            } else {
                crate::game_core::boss::draw_boss_bar(
                    &mut list,
                    &crate::game_core::boss::BossMeter {
                        name: &bd.name,
                        hp: e.hp,
                        hp_max: e.hp_max,
                        weak: Some((weak_name, weak_tint)),
                    },
                    w,
                    s,
                    104.0 * s,
                );
            }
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
            // A headshot's marker burns the accent instead of
            // the plain gold: the aim bonus announces itself.
            let hk = if self.headmark_t > 0.0 {
                UI_ACCENT
            } else {
                [255, 210, 90, 255]
            };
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
                &format!("{} {}/{}", "HUB", captured, self.spec.hubs.len()),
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
            "ALL HUBS CLEAR"
        } else if any_active {
            "CLEAR THE HUB"
        } else {
            "FIND A HUB"
        };
        list.texts.push(
            TextQuad::new(objective, cx, 16.0 * s, 15.0 * s, [255, 226, 160, 255])
                .aligned(TextAlign::Center),
        );
        // Ammo + weapon name, top right.
        let wdef = &self.spec.weapons[self.weapon];
        let ammo_line = if self.reload_t > 0.0 {
            "RELOADING".to_string()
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
                wdef.name.as_str(),
                w - 14.0 * s,
                40.0 * s,
                13.0 * s,
                [200, 208, 200, 255],
            )
            .aligned(TextAlign::Right),
        );
        // The MENU chip under the ammo block, and the item count
        // under the HP bar — the management screen's two doors.
        if self.phase == Phase::Play {
            let mr = menu_button_rect(w, h);
            ui_chip(&mut list, mr, s, false);
            list.texts.push(
                TextQuad::new(
                    "MENU",
                    mr[0] + mr[2] * 0.5,
                    mr[1] + 7.0 * s,
                    15.0 * s,
                    UI_INK,
                )
                .aligned(TextAlign::Center),
            );
            list.texts.push(
                TextQuad::new(
                    &format!("{} x{}", "MEDICINE", self.heals),
                    14.0 * s,
                    56.0 * s,
                    13.0 * s,
                    [160, 240, 170, 255],
                )
                .aligned(TextAlign::Left),
            );
        }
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
                    // The label is centred on the bracket, so a
                    // target at the screen's edge would push it
                    // off-screen: clamp the centre into the
                    // screen (the bracket still marks the body).
                    let label = if blocked { "BLOCKED" } else { "LOCK" };
                    let label_size = 12.0 * s;
                    let half_text = crate::font::measure_text(label, label_size) * 0.5;
                    let lx = px.clamp(half_text, (w - half_text).max(half_text));
                    let ly = (py - half - label_size).max(0.0);
                    list.texts.push(
                        TextQuad::new(label, lx, ly, label_size, col).aligned(TextAlign::Center),
                    );
                }
            }
        }
        // The objective guide (the polish pass, after
        // city_action's boss marker): the way over is always on
        // the glass. While the hub is on screen, a small gold
        // diamond floats over its crystal with the range under
        // it; off screen, a chevron on an ellipse around the
        // centre points the way, the range riding inside it.
        if self.phase == Phase::Play {
            if let Some(hi) = self.guide_hub() {
                let (rel, dist) = self.guide_reading(hi);
                let hpos = self.spec.hubs[hi].pos;
                let pulse = (self.t * 4.5).sin();
                let ga = (205.0 + 45.0 * pulse).clamp(0.0, 255.0) as u8;
                let gcol = [255, 205, 110, ga];
                let on_screen = self
                    .cam_view()
                    .project([hpos[0], 4.2, hpos[1]], w, h)
                    .filter(|(px, py)| {
                        *px > 36.0 * s
                            && *px < w - 36.0 * s
                            && *py > 90.0 * s
                            && *py < h - 215.0 * s
                    });
                match on_screen {
                    Some((px, py)) => {
                        // The floating diamond: four dots and a
                        // heart, bobbing gently over the crystal.
                        let py = py + (self.t * 2.2).sin() * 3.0 * s;
                        let r = 8.0 * s;
                        for (ox, oy) in [(0.0, -r), (r, 0.0), (0.0, r), (-r, 0.0)] {
                            let sz = 4.6 * s;
                            let mut dot =
                                Quad::new(px + ox - sz * 0.5, py + oy - sz * 0.5, sz, sz, gcol);
                            dot.radius = sz * 0.5;
                            list.quads.push(dot);
                        }
                        let csz = 5.6 * s;
                        let mut heart = Quad::new(px - csz * 0.5, py - csz * 0.5, csz, csz, gcol);
                        heart.radius = csz * 0.5;
                        list.quads.push(heart);
                        list.texts.push(
                            TextQuad::new(
                                &format!("{dist:.0}m"),
                                px,
                                py + 20.0 * s,
                                12.5 * s,
                                [255, 226, 170, 240],
                            )
                            .aligned(TextAlign::Center),
                        );
                    }
                    None => {
                        let (mx, my) = guide_edge_pos(rel, w, h, s);
                        let (mut ux, mut uy) = (mx - w * 0.5, my - h * 0.5);
                        let l = (ux * ux + uy * uy).sqrt().max(1e-4);
                        ux /= l;
                        uy /= l;
                        // The chevron: two dot arms running
                        // back from a tip on the outward ray.
                        let tip = (mx + ux * 10.0 * s, my + uy * 10.0 * s);
                        for arm in [-1.0f32, 1.0] {
                            let (qx, qy) = (-uy * arm, ux * arm);
                            for k in 0..=3 {
                                let tt = k as f32 / 3.0;
                                let bx = tip.0 + (-ux * 13.0 * s + qx * 9.0 * s) * tt;
                                let by = tip.1 + (-uy * 13.0 * s + qy * 9.0 * s) * tt;
                                let sz = 4.6 * s;
                                let mut dot = Quad::new(bx - sz * 0.5, by - sz * 0.5, sz, sz, gcol);
                                dot.radius = sz * 0.5;
                                list.quads.push(dot);
                            }
                        }
                        list.texts.push(
                            TextQuad::new(
                                &format!("{dist:.0}m"),
                                mx - ux * 32.0 * s,
                                my - uy * 32.0 * s,
                                12.5 * s,
                                [255, 226, 170, 240],
                            )
                            .aligned(TextAlign::Center),
                        );
                    }
                }
            }
        }
        // The stick.
        let rad = self.stick_radius(w, h);
        let look = ui_stick_look();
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
        // The camera stick (bottom right, where the FIRE disc
        // used to sit): the right thumb turns the eye with it.
        match self.cam_finger {
            Some(f) => stick::draw(
                &mut list,
                self.cam_base,
                stick::knob(self.cam_base, f, rad),
                rad,
                s,
                true,
                &look,
            ),
            None => {
                let c = cam_stick_rest(w, h);
                stick::draw(&mut list, c, c, rad, s, false, &look);
            }
        }
        // The quick-turn chip, floating above the camera
        // stick: one press flips the view around.
        {
            let qr = quick_turn_rect(w, h);
            ui_chip(&mut list, qr, s, false);
            list.texts.push(
                TextQuad::new(
                    "BACK",
                    qr[0] + qr[2] * 0.5,
                    qr[1] + qr[3] * 0.5,
                    11.0 * s,
                    UI_INK,
                )
                .aligned(TextAlign::Center),
            );
        }
        // The ROLL chip, above the FIRE button on the shared
        // chip row: one press fires the dodge roll. It reads
        // active while the roll runs, dim while the cooldown
        // still has most of itself to run.
        {
            let rr = roll_rect(w, h);
            ui_chip(&mut list, rr, s, self.roll_t > 0.0);
            let ink = if self.roll_cd > self.spec.balance.roll_cooldown * 0.5 {
                UI_DIM
            } else {
                UI_INK
            };
            list.texts.push(
                TextQuad::new(
                    "ROLL",
                    rr[0] + rr[2] * 0.5,
                    rr[1] + rr[3] * 0.5,
                    11.0 * s,
                    ink,
                )
                .aligned(TextAlign::Center),
            );
        }
        // The FIRE button (centre-bottom, between the sticks):
        // an icon-led disc in the shared style — a drawn
        // crosshair for a face, no caption — that warms while
        // held and cools while a reload runs.
        let (fc, fr) = fire_layout(w, h);
        let held = self.fire_id.is_some() || self.host_fire;
        let face = if self.reload_t > 0.0 {
            [26, 30, 36, 190]
        } else if held {
            [150, 52, 34, 215]
        } else {
            UI_FILL_HI
        };
        let ring = if held { UI_ACCENT } else { UI_EDGE };
        ui_disc(&mut list, fc, fr, s, face, ring);
        let gcol = if held { [255, 226, 190, 255] } else { UI_INK };
        let (ggap, glen, gth) = (6.0 * s, 12.0 * s, 2.4 * s);
        list.quads.push(Quad::new(
            fc.0 - gth * 0.5,
            fc.1 - gth * 0.5,
            gth,
            gth,
            gcol,
        ));
        for (qx, qy, qw, qh) in [
            (fc.0 - ggap - glen, fc.1 - gth * 0.5, glen, gth),
            (fc.0 + ggap, fc.1 - gth * 0.5, glen, gth),
            (fc.0 - gth * 0.5, fc.1 - ggap - glen, gth, glen),
            (fc.0 - gth * 0.5, fc.1 + ggap, gth, glen),
        ] {
            list.quads.push(Quad::new(qx, qy, qw, qh, gcol));
        }
        // The reload chip: contextual — it exists only while
        // a reload is available or in progress, right of
        // centre on the shared chip row. The slim chip carries
        // its word alone (the ring-of-dots glyph went with the
        // wide chip); while a reload runs, a progress line
        // fills along its foot.
        if self.reload_chip_visible() {
            let rr = reload_chip_rect(w, h);
            ui_chip(&mut list, rr, s, false);
            if self.reload_t > 0.0 {
                let total = self.spec.weapons[self.weapon].reload_secs.max(1e-3);
                let frac = (1.0 - self.reload_t / total).clamp(0.0, 1.0);
                list.quads.push(Quad::new(
                    rr[0] + 6.0 * s,
                    rr[1] + rr[3] - 5.2 * s,
                    (rr[2] - 12.0 * s) * frac,
                    2.4 * s,
                    UI_ACCENT,
                ));
            }
            list.texts.push(
                TextQuad::new(
                    "RELOAD",
                    rr[0] + rr[2] * 0.5,
                    rr[1] + rr[3] * 0.5,
                    10.0 * s,
                    UI_INK,
                )
                .aligned(TextAlign::Center),
            );
        }
        // Weapon chips (owned only: the pickup rule), in
        // DISPLAY order — slot k shows the k-th display weapon
        // and carries its display number, so the shotgun reads
        // 3 and the rocket, while held, reads last. In the
        // shared style: the equipped one carries the accent
        // underline and the brighter ink, not a green fill.
        for (slot, (&wi, r)) in self
            .display_order()
            .iter()
            .zip(weapon_chip_rects(w, h, self.spec.weapons.len()).iter())
            .enumerate()
        {
            if !self.owned.get(wi).copied().unwrap_or(false) {
                continue;
            }
            let active = wi == self.weapon;
            ui_chip(&mut list, *r, s, active);
            let wd = &self.spec.weapons[wi];
            list.texts.push(
                TextQuad::new(
                    &format!("{} {}", slot + 1, wd.name.as_str()),
                    r[0] + r[2] * 0.5,
                    r[1] + r[3] * 0.5 - 8.5 * s,
                    12.0 * s,
                    if active { UI_INK } else { UI_DIM },
                )
                .aligned(TextAlign::Center),
            );
            list.texts.push(
                TextQuad::new(
                    &format!("{}", self.ammo[wi]),
                    r[0] + r[2] * 0.5,
                    r[1] + r[3] * 0.5 + 4.5 * s,
                    10.0 * s,
                    UI_DIM,
                )
                .aligned(TextAlign::Center),
            );
        }
        // The pickup prompt and banner (play beat only).
        if self.phase == Phase::Play {
            let pr = self.spec.balance.pickup_prompt_radius;
            let near = self.spec.pickups.iter().enumerate().find(|(i, p)| {
                self.pickup_available(*i) && {
                    let (dx, dz) = (self.pos[0] - p.pos[0], self.pos[1] - p.pos[1]);
                    dx * dx + dz * dz <= pr * pr
                }
            });
            let near = near.map(|(_, p)| p);
            if let Some(p) = near {
                let wd = &self.spec.weapons[p.weapon];
                list.texts.push(
                    TextQuad::new(
                        &format!("{} ON THE GROUND", wd.name),
                        w * 0.5,
                        h * 0.60,
                        15.0 * s,
                        [255, 214, 130, 255],
                    )
                    .aligned(TextAlign::Center),
                );
            }
            if self.pickup_t > 0.0 && !self.pickup_msg.is_empty() {
                list.texts.push(
                    TextQuad::new(
                        &self.pickup_msg.clone(),
                        w * 0.5,
                        h * 0.30,
                        20.0 * s,
                        [255, 226, 150, 255],
                    )
                    .aligned(TextAlign::Center),
                );
            }
        }
        // The down / clear beats.
        if self.phase == Phase::Down {
            self.hud_panel(&mut list, w, h, s, "DOWN", "TAP TO RETRY");
        } else if self.phase == Phase::Clear {
            let mins = (self.run_t / 60.0) as u32;
            let secs = (self.run_t % 60.0) as u32;
            self.hud_panel(
                &mut list,
                w,
                h,
                s,
                "ALL HUBS CLEAR",
                &format!(
                    "{} {mins}:{secs:02}  /  {} {}",
                    "TIME", "CLEARS", self.clears
                ),
            );
        }
        list
    }

    /// The management menu: a standalone screen (drawn instead
    /// of the play HUD, never over it). Weapons switch here
    /// among the owned ones, healing items are used here; the
    /// quick chips on the play HUD stay the fast path. Every tap
    /// target comes from `menu_layout`, the same rects the tap
    /// routing uses.
    fn hud_menu(&self, list: &mut DrawList, w: f32, h: f32, s: f32) {
        let lay = menu_layout(w, h);
        let b = self.spec.balance;
        let [px, py, pw, _ph] = lay.panel;
        list.quads
            .push(Quad::new(0.0, 0.0, w, h, [10, 14, 10, 170]));
        let mut panel = Quad::new(px, py, pw, lay.panel[3], [26, 34, 26, 245]);
        panel.radius = 14.0 * s;
        list.quads.push(panel);
        let ink = [240, 244, 248, 255];
        let dim = [170, 180, 170, 255];
        let gold = [255, 226, 160, 255];
        list.texts.push(
            TextQuad::new(
                "MENU",
                w * 0.5,
                py + 16.0 * s,
                24.0 * s,
                [255, 236, 190, 255],
            )
            .aligned(TextAlign::Center),
        );
        // The run's state at a glance.
        list.texts.push(
            TextQuad::new(
                &format!("HP {:.0} / {:.0}", self.hp, b.player_hp),
                px + 18.0 * s,
                py + 56.0 * s,
                14.0 * s,
                ink,
            )
            .aligned(TextAlign::Left),
        );
        let captured = self.hub_captured.iter().filter(|c| **c).count();
        list.texts.push(
            TextQuad::new(
                &format!("{} {}/{}", "HUB", captured, self.spec.hubs.len()),
                px + pw - 18.0 * s,
                py + 56.0 * s,
                14.0 * s,
                ink,
            )
            .aligned(TextAlign::Right),
        );
        list.texts.push(
            TextQuad::new("WEAPONS", px + 18.0 * s, py + 82.0 * s, 13.0 * s, gold)
                .aligned(TextAlign::Left),
        );
        for (row, &i) in self.menu_rows().iter().enumerate() {
            let r = lay.weapons[row];
            let owned = self.owned.get(i).copied().unwrap_or(false);
            let current = i == self.weapon;
            let bg = if current {
                [86, 110, 70, 235]
            } else if owned {
                [40, 46, 40, 225]
            } else {
                [30, 32, 30, 170]
            };
            let mut q = Quad::new(r[0], r[1], r[2], r[3], bg);
            q.radius = 8.0 * s;
            list.quads.push(q);
            let wd = &self.spec.weapons[i];
            let name_col = if owned { ink } else { [120, 126, 120, 255] };
            list.texts.push(
                TextQuad::new(
                    &format!("{} {}", i + 1, wd.name.as_str()),
                    r[0] + 10.0 * s,
                    r[1] + 5.0 * s,
                    15.0 * s,
                    name_col,
                )
                .aligned(TextAlign::Left),
            );
            let state = if current {
                "IN HAND"
            } else if wd.kind == "rocket" {
                // The row exists only while the tube is held:
                // a special item, not an arsenal entry.
                "SPECIAL"
            } else if owned {
                "READY"
            } else {
                "NOT FOUND"
            };
            list.texts.push(
                TextQuad::new(
                    state,
                    r[0] + r[2] - 10.0 * s,
                    r[1] + 5.0 * s,
                    12.0 * s,
                    if current { gold } else { dim },
                )
                .aligned(TextAlign::Right),
            );
            let mode = if wd.kind == "rocket" {
                "ROCKET"
            } else if wd.pellets > 1 {
                "PUMP"
            } else if wd.auto {
                "AUTO"
            } else {
                "SEMI"
            };
            list.texts.push(
                TextQuad::new(
                    &format!("{}   {} / {}", mode, self.ammo[i], wd.mag),
                    r[0] + 10.0 * s,
                    r[1] + 25.0 * s,
                    11.0 * s,
                    dim,
                )
                .aligned(TextAlign::Left),
            );
        }
        // The item row: count, what it does, and the USE button.
        list.texts.push(
            TextQuad::new("ITEMS", px + 18.0 * s, py + 312.0 * s, 13.0 * s, gold)
                .aligned(TextAlign::Left),
        );
        let heal_row = [px + 18.0 * s, py + 332.0 * s, pw - 36.0 * s, 52.0 * s];
        let mut hq = Quad::new(
            heal_row[0],
            heal_row[1],
            heal_row[2],
            heal_row[3],
            [40, 46, 40, 225],
        );
        hq.radius = 8.0 * s;
        list.quads.push(hq);
        list.texts.push(
            TextQuad::new(
                &format!("{} x{}", "MEDICINE", self.heals),
                heal_row[0] + 10.0 * s,
                heal_row[1] + 6.0 * s,
                15.0 * s,
                [160, 240, 170, 255],
            )
            .aligned(TextAlign::Left),
        );
        list.texts.push(
            TextQuad::new(
                &format!("USE: +{:.0} HP", b.heal_amount),
                heal_row[0] + 10.0 * s,
                heal_row[1] + 28.0 * s,
                11.0 * s,
                dim,
            )
            .aligned(TextAlign::Left),
        );
        let usable = self.heals > 0 && self.hp < b.player_hp;
        let ur = lay.heal_use;
        let mut uq = Quad::new(
            ur[0],
            ur[1],
            ur[2],
            ur[3],
            if usable {
                [86, 110, 70, 240]
            } else {
                [40, 44, 40, 200]
            },
        );
        uq.radius = 8.0 * s;
        list.quads.push(uq);
        list.texts.push(
            TextQuad::new(
                "USE",
                ur[0] + ur[2] * 0.5,
                ur[1] + 9.0 * s,
                15.0 * s,
                if usable { ink } else { dim },
            )
            .aligned(TextAlign::Center),
        );
        list.texts.push(
            TextQuad::new(
                "TAP A ROW TO READY IT",
                w * 0.5,
                py + 348.0 * s,
                11.0 * s,
                dim,
            )
            .aligned(TextAlign::Center),
        );
        let cr = lay.close;
        let mut cq = Quad::new(cr[0], cr[1], cr[2], cr[3], [52, 60, 66, 240]);
        cq.radius = 8.0 * s;
        list.quads.push(cq);
        list.texts.push(
            TextQuad::new(
                "CLOSE",
                cr[0] + cr[2] * 0.5,
                cr[1] + 10.0 * s,
                16.0 * s,
                ink,
            )
            .aligned(TextAlign::Center),
        );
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
                "Five hubs sleep in the forest. Wake them. Clear them.",
                w * 0.5,
                y + 96.0 * s,
                14.0 * s,
                [220, 228, 220, 255],
            )
            .aligned(TextAlign::Center),
        );
        list.texts.push(
            TextQuad::new(
                "Tap a zombie to lock on. Hold FIRE to shoot.",
                w * 0.5,
                y + 122.0 * s,
                14.0 * s,
                [220, 228, 220, 255],
            )
            .aligned(TextAlign::Center),
        );
        list.texts.push(
            TextQuad::new(
                "TAP TO START",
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
            "pitch": self.pitch,
            "weapon": self.weapon,
            "ammo": self.ammo,
            "owned": self.owned,
            "lock": self.lock,
            "lock_blocked": self.lock_valid().map(|i| self.lock_blocked(i)),
            "hubs_captured": self.hub_captured.iter().filter(|c| **c).count(),
            "hub_active": self.hub_active,
            "kills": self.kills,
            "live": self.live_count(),
            // Debug/drive surface: how far the nearest live body
            // stands (the spawn-protection drives assert on it).
            "nearest_live": self.enemies.iter()
                .filter(|e| e.state == EState::Live)
                .map(|e| {
                    let (dx, dz) = (e.x - self.pos[0], e.z - self.pos[1]);
                    (dx * dx + dz * dz).sqrt()
                })
                .fold(None::<f32>, |acc, d| Some(acc.map_or(d, |a: f32| a.min(d)))),
            "menu": self.menu_open,
            // Debug/drive surface: the objective guide's target
            // and reading (the polish drives assert on them).
            "guide_hub": self.guide_hub(),
            "guide_rel": self.guide_hub().map(|i| self.guide_reading(i).0),
            "guide_dist": self.guide_hub().map(|i| self.guide_reading(i).1),
            "hurt_dir": self.hurt_dir,
            "hurt_dir_t": self.hurt_dir_t,
            "heals": self.heals,
            "heal_drops": self.heal_drops.len(),
            "rockets": self.rockets.len(),
            "clears": self.clears,
            "run_t": self.run_t,
        })
    }
}

// ------------------------------------------------------------ traits ----

impl Kit for ForestFpsDark {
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

impl crate::kit_host::KitHost for ForestFpsDark {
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
        ForestFpsDark::confirm(self)
    }
    fn show_title(&mut self) {
        ForestFpsDark::show_title(self)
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
            "Shift" | "ShiftLeft" | "ShiftRight" => {
                if down {
                    self.start_roll();
                }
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
            "m" | "M" => {
                if self.menu_open {
                    self.close_menu();
                } else {
                    self.open_menu();
                }
            }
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
        ForestFpsDark::hud(self, width, height, menu)
    }
    fn walk(&mut self, lx: f32, lz: f32, _jump: bool) {
        self.keys = (lx, -lz);
    }
    fn buttons(&mut self, attack: bool, dodge: bool) {
        self.host_fire = attack;
        if dodge {
            self.start_roll();
        }
    }
    fn touch(&mut self, ev: PointerEvent, w: u32, h: u32, t: f32) {
        self.touch_ev(ev, w as f32, h as f32, t);
    }
    fn uses_swipe(&self) -> bool {
        true
    }
    fn set_lang(&mut self, _lang: &str) {
        // English only: this title ships to overseas portals, so
        // every player-visible string is English whatever the
        // page's language is (Saka, 2026-11-27).
    }
    fn pause_run(&mut self) {
        if self.phase == Phase::Play {
            self.flow.pause();
        }
    }
    fn resume_run(&mut self) {
        // A host-driven resume (the page lifting its own pause)
        // also closes the menu: the two pauses are one flow
        // state, and a stale menu flag over a resumed run would
        // swallow every touch.
        self.menu_open = false;
        self.menu_tap = None;
        self.flow.resume();
    }
    fn save_json(&self) -> Option<String> {
        Some(self.save_json_inner())
    }
    fn supports_quality_tiers(&self) -> bool {
        true
    }
    fn quality_hints(&mut self, atmo: f32, particles: f32) {
        self.set_quality_hints(atmo, particles);
    }
}

// ---------------------------------------------------------------- tests ----

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit_host::KitHost as _;

    fn game() -> ForestFpsDark {
        ForestFpsDark::new(ForestFpsDarkSpec::default())
    }

    /// The doc's scatter prop ids, for the tier-density tests.
    fn scatter_ids(g: &ForestFpsDark) -> std::collections::BTreeSet<String> {
        g.doc
            .props
            .iter()
            .filter(|p| p.name == "scatter")
            .map(|p| p.id.clone())
            .collect()
    }

    #[test]
    fn foliage_props_carry_the_alpha_shadow_flag_and_their_companions() {
        // S6: the foliage set whose textures carry real alpha
        // opts into alpha-tested shadows — the single-mesh cards
        // on their own GLB, the split scans on their foliage
        // companion — and nothing else in the forest does. In a
        // clean checkout the scans are not mounted, the scatter
        // falls back to primitives, and there is nothing to flag.
        let mut g = playing();
        g.build_doc();
        let flagged: std::collections::BTreeSet<&str> = g
            .doc
            .props
            .iter()
            .filter(|p| p.shadow_alpha)
            .filter_map(|p| p.gltf.as_deref())
            .collect();
        if !glb_ready(PH_FERN_GLB) {
            assert!(flagged.is_empty(), "no scans mounted, nothing to flag");
            return;
        }
        let want: std::collections::BTreeSet<&str> = [
            PH_FERN_GLB,
            PH_SHRUB_GLB,
            PH_GRASS_GLB,
            PH_MOSS_GLB,
            PH_FIR_TREE_FOLIAGE_GLB,
            PH_ISLAND_FOLIAGE_GLB,
            PH_SEARSIA_FOLIAGE_GLB,
            PH_PINE_SAPLING_FOLIAGE_GLB,
        ]
        .into_iter()
        .collect();
        assert_eq!(flagged, want, "exactly the alpha foliage set is flagged");
        // The opaque split parents are never flagged themselves.
        for parent in [
            PH_FIR_GLB,
            PH_ISLAND_GLB,
            PH_SEARSIA_GLB,
            PH_PINE_SAPLING_GLB,
        ] {
            assert!(
                g.doc
                    .props
                    .iter()
                    .filter(|p| p.gltf.as_deref() == Some(parent))
                    .all(|p| !p.shadow_alpha),
                "{parent} keeps a solid shadow; its companion carries the flag"
            );
        }
        // Every companion prop recomposes its parent: same spot,
        // same scale, same yaw, flagged.
        let by_id: std::collections::HashMap<&str, &crate::world_doc::WorldProp> =
            g.doc.props.iter().map(|p| (p.id.as_str(), p)).collect();
        let mut companions = 0;
        for p in g.doc.props.iter().filter(|p| p.id.ends_with("-foliage")) {
            let parent_id = p.id.strip_suffix("-foliage").unwrap();
            let parent = by_id[parent_id];
            assert_eq!(p.position, parent.position, "{} recomposes", p.id);
            assert_eq!(p.scale, parent.scale, "{} recomposes", p.id);
            assert_eq!(p.yaw, parent.yaw, "{} recomposes", p.id);
            assert!(p.shadow_alpha, "{} carries the flag", p.id);
            companions += 1;
        }
        assert!(companions > 0, "the forest fields split foliage companions");
    }

    #[test]
    fn quality_hints_thin_the_dressing_and_never_the_solids() {
        let mut g = game();
        assert!(g.supports_quality_tiers());
        let solids = g
            .spec
            .scatter
            .iter()
            .filter(|s| s.solid || s.occludes)
            .count();
        let dressing = g.spec.scatter.len() - solids;
        assert!(dressing > 100, "the forest has a dressing stream");
        let full = scatter_ids(&g);
        assert_eq!(full.len(), g.spec.scatter.len(), "max draws it all");
        // The safe tier's atmo (0.3): the dressing thins to about
        // a fifth, the solids all stay, and the kept set nests
        // inside the mid tier's, which nests inside the full set —
        // a thinner forest is the same forest with pieces missing.
        g.set_quality_hints(0.3, 1.0);
        g.build_doc();
        let safe = scatter_ids(&g);
        assert!(safe.len() >= solids, "solids are never thinned");
        assert!(safe.len() < full.len(), "safe thins the dressing");
        let safe_dressing = safe.len() - solids;
        assert!(
            safe_dressing < dressing / 2,
            "safe keeps a fifth-ish of the dressing: {safe_dressing}/{dressing}"
        );
        g.set_quality_hints(0.75, 1.0); // the mid tier's atmo
        g.build_doc();
        let mid = scatter_ids(&g);
        assert!(safe.is_subset(&mid) && mid.is_subset(&full));
        assert!(mid.len() > safe.len() && mid.len() < full.len());
        // The sim's forest never moved: the spec is untouched and
        // going back to max restores the identical doc set.
        g.set_quality_hints(1.4, 1.0);
        g.build_doc();
        assert_eq!(scatter_ids(&g), full);
    }

    #[test]
    fn quality_hints_scale_the_fireflies() {
        let mut g = game();
        let flies = |g: &ForestFpsDark| g.doc.props.iter().filter(|p| p.name == "firefly").count();
        assert_eq!(flies(&g), 26, "the full set before any hint");
        g.set_quality_hints(1.4, 0.4); // the safe tier's particles
        g.build_doc();
        assert_eq!(flies(&g), 10, "26 * 0.4 rounds to 10");
        g.set_quality_hints(1.4, 1.0);
        g.build_doc();
        assert_eq!(flies(&g), 26);
    }

    #[test]
    fn the_world_fixture_pins_the_night_tiers() {
        let raw = include_str!("../tests/fixtures/forest_fps_dark_world.json");
        let v: serde_json::Value = serde_json::from_str(raw).unwrap();
        let over = v
            .get("quality_tiers")
            .expect("the fixture carries the tier override");
        let spec = crate::quality::QualitySpec::with_overrides(over).unwrap();
        // The one field the kit authors inside the tier's reach is
        // bloom (0.55, the night grade's warm accents): no tier
        // scales it away, not even safe (the builtin's 0.0 there
        // would silently stomp the authored picture).
        for n in crate::quality::TIER_NAMES {
            assert_eq!(spec.tiers[n].bloom_scale, 1.0, "tier {n}");
        }
        // Mid is exactly the picture that shipped before tiers
        // (the Legacy defaults), so the page's auto probe starts
        // from today's frame and only steps up on headroom.
        let mid = &spec.tiers["mid"];
        assert_eq!(mid.picture, "legacy");
        assert_eq!(mid.ssao, 0.0);
        assert!(!mid.taa && !mid.shadow_pcss && mid.shadow_cascades == 1);
        // Max is the full treatment (the garden bar): SSAO, TAA,
        // PCSS, three cascades, the garden's tightened softness.
        let max = &spec.tiers["max"];
        assert_eq!(max.ssao, 4.0);
        assert!(max.taa && max.shadow_pcss);
        assert_eq!(max.shadow_cascades, 3);
        assert_eq!(max.shadow_softness, 1.4);
    }

    /// A game in Play, standing at spawn, HUD-sized.
    fn playing() -> ForestFpsDark {
        let mut g = game();
        g.hud(390, 844, false);
        g.confirm();
        assert_eq!(g.phase, Phase::Play);
        g
    }

    /// A game in Play with the auto-turn flag ON (it defaults
    /// off since the twin-stick layout rework; the turn tests
    /// exercise the kept code path).
    fn playing_turn() -> ForestFpsDark {
        let mut spec = ForestFpsDarkSpec::default();
        spec.balance.auto_turn = true;
        let mut g = ForestFpsDark::new(spec);
        g.hud(390, 844, false);
        g.confirm();
        assert_eq!(g.phase, Phase::Play);
        g
    }

    fn steps(g: &mut ForestFpsDark, n: u32) {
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

    /// A full touch tap (press + release) at (x, y) on the
    /// 390x844 stage.
    fn tap_at(g: &mut ForestFpsDark, id: u32, x: f32, y: f32, t: f32) {
        g.touch_ev(ev(id, PointerPhase::Begin, x, y), 390.0, 844.0, t);
        g.touch_ev(ev(id, PointerPhase::End, x, y), 390.0, 844.0, t + 0.08);
    }

    #[test]
    fn the_default_spec_validates() {
        let spec = ForestFpsDarkSpec::default();
        spec.validate().unwrap();
        assert_eq!(spec.weapons.len(), 4);
        assert_eq!(spec.hubs.len(), 5);
        assert!(
            spec.scatter.len() >= 90,
            "forest too sparse: {}",
            spec.scatter.len()
        );
        // The layout is a pure function of the seed.
        let again = ForestFpsDarkSpec::default();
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
                    h.name
                );
            }
        }
    }

    #[test]
    fn bad_specs_are_rejected() {
        let mut spec = ForestFpsDarkSpec::default();
        spec.weapons.pop();
        assert!(spec.validate().is_err());
        let mut spec = ForestFpsDarkSpec::default();
        spec.hubs[0].wave = [0, 0, 0];
        assert!(spec.validate().is_err());
        let mut spec = ForestFpsDarkSpec::default();
        spec.weapons[2].kind = "hitscan".into();
        assert!(spec.validate().is_err(), "the launcher must stay a rocket");
    }

    #[test]
    fn the_baked_fixture_matches_the_spec() {
        let g = game();
        let world = g.world_value();
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/forest_fps_dark_world.json"
        );
        if std::env::var("KAGRA_BAKE").is_ok() {
            std::fs::write(path, serde_json::to_string_pretty(&world).unwrap()).unwrap();
        }
        let raw =
            std::fs::read_to_string(path).expect("fixture missing: bake it with KAGRA_BAKE=1");
        let baked: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(baked["game"], world["game"]);
        // And the fixture loads as this kit.
        let loaded = ForestFpsDark::from_json(&raw).unwrap();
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

    /// Audit (Saka, 2026-11-25: 「切り替えられんかも」): lock
    /// enemy A by tapping it, then tap enemy B — the lock must
    /// switch to B wherever on the screen B stands. B here is in
    /// the LEFT half of the screen, the half the stick claims.
    #[test]
    fn tapping_a_second_enemy_switches_the_lock_wherever_it_stands() {
        let mut g = playing();
        steps(&mut g, 2);
        g.enemies[0].x = 5.0;
        g.enemies[0].z = 90.0;
        g.enemies[1].x = -5.0;
        g.enemies[1].z = 90.0;
        let chest_px = |g: &ForestFpsDark, i: usize| {
            g.cam_view()
                .project(g.chest_of(i), 390.0, 844.0)
                .expect("the stray is on screen")
        };
        let (ax, ay) = chest_px(&g, 0);
        let (bx, by) = chest_px(&g, 1);
        assert!(ax > 195.0, "enemy A projects to the right half: {ax}");
        assert!(bx < 195.0, "enemy B projects to the left half: {bx}");
        // Tap A: the lock takes it.
        g.touch_ev(ev(7, PointerPhase::Begin, ax, ay), 390.0, 844.0, 10.0);
        g.touch_ev(ev(7, PointerPhase::End, ax, ay), 390.0, 844.0, 10.1);
        assert_eq!(g.lock, Some(0), "the tap selected A");
        // Tap B, in the stick's half: the lock must switch.
        g.touch_ev(ev(8, PointerPhase::Begin, bx, by), 390.0, 844.0, 11.0);
        g.touch_ev(ev(8, PointerPhase::End, bx, by), 390.0, 844.0, 11.1);
        assert_eq!(g.lock, Some(1), "the tap on B switched the lock");
    }

    /// The same dropped-tap path, on the weapon chips: chip 0
    /// sits in the left half of the screen, so a touch tap there
    /// must still reach the chip.
    #[test]
    fn a_chip_tap_on_the_left_half_switches_weapons() {
        let mut g = playing();
        g.owned = vec![true, true, false, false];
        g.switch_weapon(1);
        assert_eq!(g.weapon, 1, "the rifle is readied");
        let rects = weapon_chip_rects(390.0, 844.0, 4);
        let r = rects[0];
        let (cx, cy) = (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5);
        assert!(cx < 195.0, "chip 0 sits in the stick half: {cx}");
        g.touch_ev(ev(7, PointerPhase::Begin, cx, cy), 390.0, 844.0, 20.0);
        g.touch_ev(ev(7, PointerPhase::End, cx, cy), 390.0, 844.0, 20.1);
        assert_eq!(g.weapon, 0, "the chip tap switched back to the SMG");
    }

    /// The menu slice (Saka, 2026-11-25): the MENU chip opens a
    /// management screen that pauses the run through the flow;
    /// weapon rows ready owned weapons, USE spends a healing
    /// item, CLOSE resumes.
    #[test]
    fn the_menu_pauses_switches_heals_and_resumes() {
        let mut g = playing();
        g.owned = vec![true, true, false, false];
        g.hp = 40.0;
        g.heals = 2;
        let (w, h) = (390.0, 844.0);
        let mr = menu_button_rect(w, h);
        tap_at(&mut g, 5, mr[0] + mr[2] * 0.5, mr[1] + mr[3] * 0.5, 10.0);
        assert!(g.menu_open, "the chip opened the menu");
        assert_eq!(g.phase_name(), "pause", "the run pauses behind the menu");
        let rt = g.run_t;
        for _ in 0..30 {
            g.tick(1.0 / 60.0);
        }
        assert_eq!(g.run_t, rt, "no stepping behind the menu");
        let lay = menu_layout(w, h);
        let r = lay.weapons[1];
        tap_at(&mut g, 6, r[0] + r[2] * 0.5, r[1] + r[3] * 0.5, 11.0);
        assert_eq!(g.weapon, 1, "the row readied the rifle");
        assert!(g.menu_open, "switching keeps the menu open");
        let r2 = lay.weapons[2];
        tap_at(&mut g, 7, r2[0] + r2[2] * 0.5, r2[1] + r2[3] * 0.5, 12.0);
        assert_eq!(g.weapon, 1, "the launcher is not owned yet");
        let u = lay.heal_use;
        tap_at(&mut g, 8, u[0] + u[2] * 0.5, u[1] + u[3] * 0.5, 13.0);
        assert_eq!(g.heals, 1, "one item spent");
        assert_eq!(g.hp, 75.0, "40 + the 35 heal");
        let c = lay.close;
        tap_at(&mut g, 9, c[0] + c[2] * 0.5, c[1] + c[3] * 0.5, 14.0);
        assert!(!g.menu_open, "CLOSE closed the menu");
        assert_eq!(g.phase_name(), "play", "and the run resumed");
    }

    #[test]
    fn menu_hud_lint_is_clean() {
        let mut g = playing();
        g.owned = vec![true, true, false, false];
        g.heals = 3;
        g.hp = 55.0;
        g.open_menu();
        for (w, h) in [(360, 640), (390, 844)] {
            let issues = crate::hud_lint::check(&g.hud(w, h, false), w, h);
            assert!(issues.is_empty(), "menu {w}x{h}: {issues:?}");
        }
    }

    #[test]
    fn using_a_heal_needs_a_wound_and_an_item() {
        let mut g = playing();
        g.heals = 1;
        g.use_heal();
        assert_eq!(g.heals, 1, "a full bar wastes nothing");
        g.hp = 90.0;
        g.use_heal();
        assert_eq!(g.heals, 0);
        assert_eq!(g.hp, 100.0, "the heal clamps at the bar");
        g.hp = 50.0;
        g.use_heal();
        assert_eq!(g.hp, 50.0, "an empty bag heals nothing");
    }

    #[test]
    fn heal_spots_and_drops_stock_the_inventory() {
        // A placed spot stocks one item when walked over, once.
        let mut g = playing();
        let spot = g.spec.heal_spots[0];
        g.pos = spot;
        steps(&mut g, 2);
        assert_eq!(g.heals, 1, "the spot stocked an item");
        assert!(g.heal_taken[0]);
        steps(&mut g, 2);
        assert_eq!(g.heals, 1, "a taken spot gives nothing more");
        // The count rides the save.
        let save = g.save_json().expect("a save");
        let world = json!({
            "version": 1, "genre": GAME_ID,
            "game": g.world_value()["game"],
            "save": serde_json::from_str::<Value>(&save).unwrap(),
        });
        let g2 = ForestFpsDark::from_json(&world.to_string()).unwrap();
        assert_eq!(g2.heals, 1, "the inventory survives a reload");

        // Kills drop at the Balance chance: at 1.0 always, at
        // 0.0 never; the drop is collected by walking over it.
        let mut spec = ForestFpsDarkSpec::default();
        spec.balance.heal_drop_chance = 1.0;
        let mut g = ForestFpsDark::new(spec);
        g.hud(390, 844, false);
        g.confirm();
        let hp = g.enemies[0].hp;
        g.damage_enemy(0, hp + 1.0);
        assert_eq!(g.heal_drops.len(), 1, "the kill dropped an item");
        let drop = g.heal_drops[0];
        g.pos = drop;
        steps(&mut g, 2);
        assert_eq!(g.heals, 1, "the drop stocked an item");
        assert!(g.heal_drops.is_empty());

        let mut spec = ForestFpsDarkSpec::default();
        spec.balance.heal_drop_chance = 0.0;
        let mut g = ForestFpsDark::new(spec);
        g.hud(390, 844, false);
        g.confirm();
        let hp = g.enemies[0].hp;
        g.damage_enemy(0, hp + 1.0);
        assert!(g.heal_drops.is_empty(), "no drop at chance 0");
    }

    #[test]
    fn the_forest_is_busier_now() {
        let spec = ForestFpsDarkSpec::default();
        let wave_total: u32 = spec.hubs.iter().map(|h| h.wave.iter().sum::<u32>()).sum();
        assert_eq!(wave_total, 85, "the waves grew by half (57 -> 85)");
        assert_eq!(spec.strays.len(), 14, "more strays on the roads");
        let pack_bodies: u32 = spec.packs.iter().map(|p| p.count).sum();
        assert_eq!(spec.packs.len(), 3, "roaming packs on the roads");
        assert_eq!(pack_bodies, 10, "three packs, three-four bodies each");
        assert_eq!(spec.balance.active_cap, 36);
        let g = game();
        assert_eq!(
            g.enemies.len(),
            114,
            "the whole roster exists from frame 1 (85 wave + 14 strays + 10 pack + 5 hub bosses)"
        );
    }

    /// The objective guide (the polish pass): at spawn the
    /// nearest open hub is dead ahead; turning walks the
    /// bearing around; capturing it hands the guide to the
    /// next nearest; an active hub outranks a nearer open one.
    #[test]
    fn the_guide_walks_the_hubs_in_order() {
        let mut g = playing();
        // Spawn (0, 102), yaw pi (facing -Z): hub 0 at (0, 55)
        // is 47 m dead ahead.
        let hi = g.guide_hub().expect("a guide target at spawn");
        assert_eq!(hi, 0, "the nearest open hub");
        let (rel, dist) = g.guide_reading(hi);
        assert!(rel.abs() < 0.01, "dead ahead: {rel}");
        assert!((dist - 47.0).abs() < 0.5, "the range reads {dist}");
        // Turn around: the same hub reads dead behind.
        g.yaw = 0.0;
        let (rel, _) = g.guide_reading(hi);
        assert!(
            (rel.abs() - std::f32::consts::PI).abs() < 0.01,
            "dead behind: {rel}"
        );
        // Face +X (yaw pi/2): the hub (up-screen, -Z) reads to
        // the left — positive in the kit's convention.
        g.yaw = std::f32::consts::FRAC_PI_2;
        let (rel, _) = g.guide_reading(hi);
        assert!(
            (rel - std::f32::consts::FRAC_PI_2).abs() < 0.01,
            "to the left: {rel}"
        );
        // An active hub outranks the nearer open one.
        g.hub_active[3] = true;
        assert_eq!(g.guide_hub(), Some(3), "the running wave is the objective");
        g.hub_active[3] = false;
        // Capture hub 0: the guide hands over to the next
        // nearest open hub (hub 2, ~101 m from spawn).
        g.hub_captured[0] = true;
        assert_eq!(g.guide_hub(), Some(2), "the next nearest takes over");
    }

    /// Wasa-wasa: an unhunted road body mills about its anchor
    /// — it moves, it stays near home, and it never wakes
    /// while the player stands protected at spawn.
    #[test]
    fn road_bodies_mill_about_their_anchor_while_unhunted() {
        let mut g = playing();
        // Stray 10 (roster slot 10) homes at (25, -8), far
        // across the map; a pack member (slot 14) rides pack
        // 0's drifting anchor at (18, 30).
        let stray_home = [g.enemies[10].home[0], g.enemies[10].home[1]];
        let pack_home = g.spec.packs[0].pos;
        let (mut stray_last, mut stray_moved) = (stray_home, 0.0f32);
        let (mut pack_last, mut pack_moved) = ([g.enemies[14].x, g.enemies[14].z], 0.0f32);
        for _ in 0..30 {
            steps(&mut g, 60); // one sim second per lap, 30 s total
            let sp = [g.enemies[10].x, g.enemies[10].z];
            stray_moved +=
                ((sp[0] - stray_last[0]).powi(2) + (sp[1] - stray_last[1]).powi(2)).sqrt();
            stray_last = sp;
            let pp = [g.enemies[14].x, g.enemies[14].z];
            pack_moved += ((pp[0] - pack_last[0]).powi(2) + (pp[1] - pack_last[1]).powi(2)).sqrt();
            pack_last = pp;
        }
        assert!(stray_moved > 3.0, "the stray milled: {stray_moved:.1} m");
        let d = ((stray_last[0] - stray_home[0]).powi(2) + (stray_last[1] - stray_home[1]).powi(2))
            .sqrt();
        assert!(
            d <= g.spec.balance.wander_radius + 1.0,
            "it stays by its anchor: {d:.1} m"
        );
        assert!(
            !g.enemies[10].awake,
            "no hunt while the player is protected"
        );
        assert!(
            pack_moved > 3.0,
            "the pack member milled: {pack_moved:.1} m"
        );
        let pd =
            ((pack_last[0] - pack_home[0]).powi(2) + (pack_last[1] - pack_home[1]).powi(2)).sqrt();
        let reach = g.spec.balance.pack_drift_radius + g.spec.balance.wander_radius + 1.0;
        assert!(pd <= reach, "the pack stays on its road: {pd:.1} m");
    }

    /// The polish restyle: the play HUD no longer carries the
    /// old flat-red FIRE disc or the lavender stick look — the
    /// shared style's hairline edge is what shows instead.
    #[test]
    fn the_play_controls_speak_the_new_style() {
        let g = playing();
        let list = g.hud(412, 915, false);
        assert!(
            list.quads.iter().all(|q| q.color != [196, 52, 40, 205]),
            "the old flat-red FIRE disc is gone"
        );
        assert!(
            list.quads.iter().all(|q| q.color != [160, 125, 255, 150]),
            "the lavender stick rim is gone"
        );
        assert!(
            list.quads
                .iter()
                .any(|q| q.color == UI_EDGE && q.stroke > 0.0),
            "hairline edges draw on the controls"
        );
        assert!(
            list.texts.iter().all(|t| t.text != "FIRE"),
            "the FIRE disc is icon-led now, no caption"
        );
    }

    /// Auto-turn: a back push turns the view around smoothly at
    /// the Balance turn rate instead of backpedalling blind, and
    /// the player runs the way they pushed.
    #[test]
    fn a_back_push_turns_the_view_around() {
        let mut g = playing_turn();
        g.walk(0.0, -1.0, false); // the back push (screen down)
        steps(&mut g, 12); // 0.2 s of turning
        let turned = wrap_angle(g.yaw - std::f32::consts::PI).abs();
        assert!(
            (0.3..1.1).contains(&turned),
            "the turn is smooth, not instant: {turned}"
        );
        steps(&mut g, 78); // ~1.5 s in total
        assert!(
            wrap_angle(g.yaw).abs() < 0.2,
            "the view now faces the run: yaw {}",
            g.yaw
        );
        assert!(g.pos[1] > 104.0, "and the player ran that way: {:?}", g.pos);
    }

    #[test]
    fn a_right_push_turns_the_view_with_the_run() {
        let mut g = playing_turn();
        g.walk(1.0, 0.0, false); // screen right: +X at spawn
        steps(&mut g, 90);
        assert!(
            (g.yaw - std::f32::consts::FRAC_PI_2).abs() < 0.2,
            "the view faced east: yaw {}",
            g.yaw
        );
        assert!(g.pos[0] > 2.0, "and the player ran east: {:?}", g.pos);
    }

    #[test]
    fn the_turn_suspends_while_a_lock_holds() {
        let mut g = playing_turn();
        g.enemies[0].x = 0.0;
        g.enemies[0].z = 94.0;
        g.lock = Some(0);
        g.walk(0.0, -1.0, false);
        steps(&mut g, 60);
        assert!(
            (g.yaw - std::f32::consts::PI).abs() < 0.01,
            "no turn under a lock: {}",
            g.yaw
        );
        assert!(
            g.pos[1] > 103.0,
            "the player backpedals instead: {:?}",
            g.pos
        );
    }

    #[test]
    fn the_turn_suspends_while_the_trigger_is_held() {
        let mut g = playing_turn();
        g.buttons(true, false);
        g.walk(0.0, -1.0, false);
        steps(&mut g, 60);
        assert!(
            (g.yaw - std::f32::consts::PI).abs() < 0.01,
            "no turn while firing: {}",
            g.yaw
        );
        assert!(g.ammo[0] < 30, "the SMG fired through the hold");
        g.buttons(false, false);
    }

    /// Fire modes (Saka, 2026-11-25): the rifle is semi-auto —
    /// one shot per press however long the hold — while the SMG
    /// keeps spraying; and the magazines are swapped (SMG 30,
    /// rifle 12) with the rifle hitting harder per shot.
    #[test]
    fn the_rifle_is_semi_and_the_smg_is_not() {
        let mut g = playing();
        g.owned = vec![true, true, false, false];
        g.switch_weapon(1);
        g.switch_t = 0.0;
        g.buttons(true, false);
        steps(&mut g, 60);
        assert_eq!(g.ammo[1], 11, "one press, one shot, however long the hold");
        g.buttons(false, false);

        let mut g = playing();
        g.buttons(true, false);
        steps(&mut g, 60);
        assert!(
            g.ammo[0] <= 25,
            "the SMG keeps firing while held: {}",
            g.ammo[0]
        );
        g.buttons(false, false);
    }

    #[test]
    fn the_magazines_are_swapped_and_the_rifle_hits_harder() {
        let spec = ForestFpsDarkSpec::default();
        assert_eq!(spec.weapons[0].mag, 30, "the SMG carries the big magazine");
        assert_eq!(spec.weapons[1].mag, 12, "the rifle the small one");
        assert!(spec.weapons[0].auto, "the SMG is full-auto");
        assert!(!spec.weapons[1].auto, "the rifle is semi-auto");
        assert!(
            spec.weapons[1].damage > spec.weapons[0].damage * 2.0,
            "the rifle's single shot is the heavy one"
        );
    }

    /// The camera stick (twin-stick layout rework, Saka
    /// 2026-11-26): a drag on it — bottom right, where the
    /// FIRE disc used to sit — turns the eye, yaw and pitch,
    /// and never selects a lock.
    #[test]
    fn a_camera_stick_drag_turns_the_eye_not_a_tap() {
        let mut g = playing();
        let (yaw0, pitch0) = (g.yaw, g.pitch);
        g.touch_ev(ev(7, PointerPhase::Begin, 300.0, 700.0), 390.0, 844.0, 10.0);
        g.touch_ev(ev(7, PointerPhase::Move, 340.0, 700.0), 390.0, 844.0, 10.05);
        g.touch_ev(ev(7, PointerPhase::Move, 380.0, 700.0), 390.0, 844.0, 10.1);
        g.touch_ev(ev(7, PointerPhase::End, 380.0, 700.0), 390.0, 844.0, 10.15);
        assert!(g.lock.is_none(), "a drag never selects");
        assert!(
            g.yaw < yaw0 - 0.1,
            "the drag turned the eye: {yaw0} -> {}",
            g.yaw
        );
        assert!(
            (g.pitch - pitch0).abs() < 1e-6,
            "a flat drag keeps the pitch"
        );
        // A vertical drag pitches, clamped at the Balance cap.
        g.touch_ev(ev(8, PointerPhase::Begin, 300.0, 700.0), 390.0, 844.0, 11.0);
        g.touch_ev(ev(8, PointerPhase::Move, 300.0, 500.0), 390.0, 844.0, 11.05);
        g.touch_ev(ev(8, PointerPhase::End, 300.0, 500.0), 390.0, 844.0, 11.1);
        assert!(g.pitch > 0.5, "an up drag raises the eye: {}", g.pitch);
        assert!(
            g.pitch <= g.spec.balance.pitch_max,
            "and the pitch clamps at the cap"
        );
    }

    /// The anchored bases (Saka's amendment, 2026-11-27:
    /// 「土台固定」): a press that falls OFF the rest centre
    /// still gets the stick on the slot — the base is the
    /// layout's pinned base at Begin, and a drag far past the
    /// rim never relocates it, for either stick.
    #[test]
    fn the_stick_bases_stay_pinned_under_off_centre_presses() {
        let mut g = playing();
        let (w, h) = (390.0, 844.0);
        // MOVE: the press falls well off the anchor, in the
        // stick's half; the drag runs far past the rim.
        g.touch_ev(ev(7, PointerPhase::Begin, 150.0, 620.0), w, h, 10.0);
        assert_eq!(g.finger_id, Some(7), "the press claimed the move stick");
        assert_eq!(
            g.base,
            stick::layout::move_base(w, h),
            "the base is the pinned slot, not the landing point"
        );
        g.touch_ev(ev(7, PointerPhase::Move, 170.0, 600.0), w, h, 10.05);
        assert_eq!(
            g.base,
            stick::layout::move_base(w, h),
            "and a drag past the rim never relocates it"
        );
        // The push is read from the pinned base: the finger is
        // up-right of the anchor, so the kit walks up-right.
        let (ax, ay) = g.input_dir();
        assert!(
            ax > 0.3 && ay < -0.3,
            "push read from the pin: ({ax}, {ay})"
        );
        g.touch_ev(ev(7, PointerPhase::End, 170.0, 600.0), w, h, 10.1);
        // CAMERA: the same pinning on the other side.
        g.touch_ev(ev(8, PointerPhase::Begin, 230.0, 560.0), w, h, 11.0);
        assert_eq!(g.cam_id, Some(8), "the press claimed the camera stick");
        assert_eq!(
            g.cam_base,
            stick::layout::cam_base(w, h),
            "the camera base is the pinned slot"
        );
        g.touch_ev(ev(8, PointerPhase::Move, 330.0, 480.0), w, h, 11.05);
        assert_eq!(
            g.cam_base,
            stick::layout::cam_base(w, h),
            "and it stays pinned through the drag"
        );
        g.touch_ev(ev(8, PointerPhase::End, 330.0, 480.0), w, h, 11.1);
    }

    /// Outside the two sticks a drag is nothing at all: no
    /// turn, no pitch, no selection (the anywhere-drag look
    /// is gone with the layout rework).
    #[test]
    fn a_drag_outside_the_sticks_turns_nothing() {
        let mut g = playing();
        let yaw0 = g.yaw;
        g.touch_ev(ev(7, PointerPhase::Begin, 300.0, 300.0), 390.0, 844.0, 10.0);
        g.touch_ev(ev(7, PointerPhase::Move, 360.0, 260.0), 390.0, 844.0, 10.05);
        g.touch_ev(ev(7, PointerPhase::Move, 380.0, 200.0), 390.0, 844.0, 10.1);
        g.touch_ev(ev(7, PointerPhase::End, 380.0, 200.0), 390.0, 844.0, 10.15);
        assert_eq!(g.yaw, yaw0, "no turn from tap-only space");
        assert_eq!(g.pitch, 0.0, "no pitch either");
        assert!(g.lock.is_none(), "and no selection");
    }

    /// With the auto-turn flag off (the shipped default), a
    /// back push is a plain backpedal: the player moves, the
    /// yaw does not drift.
    #[test]
    fn with_auto_turn_off_a_back_push_backpedals() {
        let mut g = playing();
        assert!(!g.spec.balance.auto_turn, "the flag defaults off");
        g.walk(0.0, -1.0, false);
        steps(&mut g, 60);
        assert!(
            (g.yaw - std::f32::consts::PI).abs() < 0.01,
            "no yaw drift while moving: {}",
            g.yaw
        );
        assert!(g.pos[1] > 103.0, "the player backpedalled: {:?}", g.pos);
    }

    /// FIRE sits at the centre-bottom now, and holding it
    /// spends the magazine like the old disc did.
    #[test]
    fn the_centre_fire_button_drains_the_mag() {
        let mut g = playing();
        let (w, h) = (390.0, 844.0);
        let ((fx, fy), _) = fire_layout(w, h);
        assert!((fx - w * 0.5).abs() < 0.01, "FIRE sits at the centre: {fx}");
        g.touch_ev(ev(1, PointerPhase::Begin, fx, fy), w, h, 0.0);
        steps(&mut g, 20);
        assert!(g.ammo[0] < 30, "a held centre FIRE fires: {}", g.ammo[0]);
        g.touch_ev(ev(1, PointerPhase::End, fx, fy), w, h, 1.0);
    }

    /// The reload chip is contextual: absent at a full mag
    /// (in state and on screen), present on the chip row
    /// while a reload is available or running, and tapping
    /// it starts the reload.
    #[test]
    fn the_reload_chip_is_contextual() {
        let mut g = playing();
        let (w, h) = (390.0, 844.0);
        let reload_texts = |g: &ForestFpsDark| {
            g.hud(390, 844, false)
                .texts
                .iter()
                .filter(|t| t.text == "RELOAD")
                .count()
        };
        assert!(!g.reload_chip_visible(), "a full mag needs no chip");
        assert_eq!(reload_texts(&g), 0, "and none is drawn");
        g.ammo[0] = 20;
        assert!(g.reload_chip_visible(), "a part-spent mag shows it");
        assert_eq!(reload_texts(&g), 1, "drawn exactly once");
        let rr = reload_chip_rect(w, h);
        let ((fx, _), _) = fire_layout(w, h);
        let cc = cam_stick_rest(w, h);
        assert!(
            (rr[0] + rr[2] * 0.5 - (fx + cc.0) * 0.5).abs() < 0.01
                && (rr[1] + rr[3] - chip_row_bottom(w, h)).abs() < 0.01,
            "the chip sits right of centre, on the shared row"
        );
        tap_at(&mut g, 5, rr[0] + rr[2] * 0.5, rr[1] + rr[3] * 0.5, 10.0);
        assert!(g.reload_t > 0.0, "the chip tap started the reload");
        assert!(g.reload_chip_visible(), "still there while it runs");
        steps(&mut g, 120);
        assert_eq!(g.ammo[0], 30, "the reload refilled the mag");
        assert!(!g.reload_chip_visible(), "and the chip is gone again");
        assert_eq!(reload_texts(&g), 0);
    }

    /// The tuned drop rate (Saka, 2026-11-26: 「薬落ちすぎ」):
    /// a kill drops a healing item one time in ten, not one
    /// in four. The placed spots and the carry cap are the
    /// generous half of the economy; the drops are not.
    #[test]
    fn heal_drops_fall_at_the_tuned_rate_by_default() {
        let g = playing();
        assert!(
            (g.spec.balance.heal_drop_chance - 0.10).abs() < 1e-6,
            "the shipped drop chance: {}",
            g.spec.balance.heal_drop_chance
        );
    }

    /// The quick-turn chip above the camera stick: one press
    /// flips the yaw by exactly π, the pitch untouched, and
    /// the press is the button's alone — no camera drag, no
    /// lock pick.
    #[test]
    fn the_quick_turn_button_flips_the_yaw_by_pi() {
        let mut g = playing();
        let (w, h) = (390.0, 844.0);
        let qr = quick_turn_rect(w, h);
        let (cx, cy) = (qr[0] + qr[2] * 0.5, qr[1] + qr[3] * 0.5);
        // The chip floats above the camera stick's rest home.
        let rest = cam_stick_rest(w, h);
        assert!(
            (cx - rest.0).abs() < 0.01 && cy < rest.1,
            "the chip sits above the camera stick: {qr:?} vs {rest:?}"
        );
        assert_eq!(
            g.hud(390, 844, false)
                .texts
                .iter()
                .filter(|t| t.text == "BACK")
                .count(),
            1,
            "the chip is drawn, labelled BACK"
        );
        let yaw0 = g.yaw; // π at spawn
        g.touch_ev(ev(9, PointerPhase::Begin, cx, cy), w, h, 20.0);
        assert!(
            (g.yaw - (yaw0 - std::f32::consts::PI)).abs() < 1e-4,
            "one press, half a turn: {yaw0} -> {}",
            g.yaw
        );
        assert_eq!(g.pitch, 0.0, "the pitch is untouched");
        assert!(g.cam_id.is_none(), "the press is not a camera drag");
        assert!(g.lock.is_none(), "and not a lock pick");
        g.touch_ev(ev(9, PointerPhase::End, cx, cy), w, h, 20.1);
        // A second press turns back.
        g.touch_ev(ev(9, PointerPhase::Begin, cx, cy), w, h, 21.0);
        assert!(
            (wrap_angle(g.yaw - yaw0)).abs() < 1e-4,
            "the second press turns back: {}",
            g.yaw
        );
        g.touch_ev(ev(9, PointerPhase::End, cx, cy), w, h, 21.1);
    }

    /// The damage-direction math: ahead reads 0 and lands at
    /// the top edge, behind reads π and lands at the bottom
    /// edge, and the two sides split left/right correctly.
    #[test]
    fn the_hurt_indicator_reads_the_attackers_side() {
        let (w, h) = (390.0_f32, 844.0_f32);
        let s = hud_scale(w, h);
        // Facing +Z (yaw 0): ahead is +Z, screen right is -X
        // (the kit looks along +Z, so +X is screen left).
        let ahead = hurt_rel_angle(0.0, 0.0, 0.0, 0.0, 5.0);
        let behind = hurt_rel_angle(0.0, 0.0, 0.0, 0.0, -5.0);
        let right = hurt_rel_angle(0.0, 0.0, 0.0, -5.0, 0.0);
        let left = hurt_rel_angle(0.0, 0.0, 0.0, 5.0, 0.0);
        assert!(ahead.abs() < 1e-6, "ahead reads 0: {ahead}");
        assert!(
            (behind.abs() - std::f32::consts::PI).abs() < 1e-4,
            "behind reads π: {behind}"
        );
        assert!(right < 0.0 && left > 0.0, "the sides split: {right} {left}");
        let (_, ay) = hurt_marker_pos(ahead, w, h, s);
        let (_, by) = hurt_marker_pos(behind, w, h, s);
        let (rx, _) = hurt_marker_pos(right, w, h, s);
        let (lx, _) = hurt_marker_pos(left, w, h, s);
        assert!(ay < h * 0.5, "ahead marks the top edge: {ay}");
        assert!(by > h * 0.5, "behind marks the bottom edge: {by}");
        assert!(rx > w * 0.5 && lx < w * 0.5, "the sides: {rx} {lx}");
    }

    /// A grab from behind sets the marker to "behind" and it
    /// expires on its clock; a grab from ahead reads "ahead".
    #[test]
    fn a_grab_from_behind_points_the_marker_behind() {
        let mut g = playing();
        g.pos = [30.0, 0.0]; // open ground, outside every zone
        g.yaw = std::f32::consts::PI; // facing -Z: behind is +Z
        for e in g.enemies.iter_mut().skip(1) {
            e.state = EState::Gone;
        }
        g.enemies[0].state = EState::Live;
        g.enemies[0].x = g.pos[0];
        g.enemies[0].z = g.pos[1] + 1.0; // on the player's back
        g.enemies[0].awake = true;
        g.enemies[0].attack_cd = 0.0;
        steps(&mut g, 3);
        assert!(g.hp < g.spec.balance.player_hp, "the grab landed");
        assert!(
            (g.hurt_dir.abs() - std::f32::consts::PI).abs() < 0.01,
            "the marker reads behind: {}",
            g.hurt_dir
        );
        assert!(
            g.hurt_dir_t > HURT_DIR_SECS - 0.1,
            "the marker starts near full life: {}",
            g.hurt_dir_t
        );
        // It expires: with the attacker gone, the clock runs out.
        g.enemies[0].state = EState::Gone;
        steps(&mut g, 60);
        assert_eq!(g.hurt_dir_t, 0.0, "the marker expired");
        // From ahead, the same grab reads ahead.
        g.enemies[0].state = EState::Live;
        g.enemies[0].z = g.pos[1] - 1.0; // in the player's face
        g.enemies[0].awake = true;
        g.enemies[0].attack_cd = 0.0;
        let hp = g.hp;
        steps(&mut g, 3);
        assert!(g.hp < hp, "the second grab landed");
        assert!(
            g.hurt_dir.abs() < 0.01,
            "the marker reads ahead: {}",
            g.hurt_dir
        );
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
        let hp = g.enemies[0].hp;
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
        // Aim at the chest (0.62 of the walker's 1.8 m): a
        // level shot at eye height would land in the head
        // zone and pay the headshot multiplier instead.
        g.pitch = -0.0605;
        g.buttons(true, false);
        steps(&mut g, 1);
        assert_eq!(g.enemies[0].hp, hp0 - 10.0, "one blaster hit");
        assert_eq!(g.ammo[0], 29, "the SMG's magazine is 30 now");
    }

    #[test]
    fn the_rocket_flies_then_bursts() {
        let mut g = playing();
        g.owned = vec![true, true, true, true];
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
        // Two wave brutes (nobody dies) at the centre and the
        // rim; a stray stands outside the splash. The hub
        // bosses ride the brute's body too — they are not
        // this test's subjects.
        let idx: Vec<usize> = g
            .enemies
            .iter()
            .enumerate()
            .filter(|(_, e)| e.role == 2 && e.boss.is_none())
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
        g.owned = vec![true, true, true, true];
        g.switch_weapon(1);
        assert_eq!(g.weapon, 1);
        g.buttons(true, false);
        steps(&mut g, 1);
        assert_eq!(g.ammo[1], 12, "no shot during the switch");
        steps(&mut g, 24); // the switch window (0.35 s) passes
                           // The rifle is semi-auto: a trigger held since before the
                           // window does not fire it — that press edge is long past.
        assert_eq!(g.ammo[1], 12, "a held trigger does not fire the semi rifle");
        g.buttons(false, false);
        steps(&mut g, 1);
        g.buttons(true, false);
        steps(&mut g, 1);
        assert_eq!(g.ammo[1], 11, "a fresh press fires one shot");
        g.buttons(false, false);
        // The bottom-centre chips switch too — in DISPLAY
        // order (bundle ④): the third chip is the SHOTGUN
        // (save index 3) and the rocket's chip is the last
        // one, though its save index stays 2.
        let rects = weapon_chip_rects(390.0, 844.0, 4);
        let r = rects[2];
        g.handle_tap(r[0] + r[2] * 0.5, r[1] + r[3] * 0.5, 390.0, 844.0);
        assert_eq!(g.weapon, 3, "the third chip readies the shotgun");
        let r = rects[3];
        g.handle_tap(r[0] + r[2] * 0.5, r[1] + r[3] * 0.5, 390.0, 844.0);
        assert_eq!(g.weapon, 2, "the last chip readies the rocket");
    }

    #[test]
    fn a_run_starts_with_only_the_first_weapon() {
        // The pickup rule (Saka, 2026-11-25): one gun at the
        // start; the rest lie in the world.
        let mut g = playing();
        assert_eq!(g.owned, vec![true, false, false, false]);
        assert_eq!(g.state_value()["owned"], json!([true, false, false, false]));
        g.switch_weapon(1);
        assert_eq!(g.weapon, 0, "an un-owned rifle cannot be readied");
        g.switch_weapon(2);
        assert_eq!(g.weapon, 0, "an un-owned launcher cannot be readied");
        // The chips agree: only the owned gun's chip is drawn
        // (chip labels are "<n> <NAME>"; the bare current-weapon
        // name at the top right is not a chip).
        let list = g.hud(390, 844, false);
        let names: Vec<&str> = list
            .texts
            .iter()
            .map(|t| t.text.as_str())
            .filter(|t| {
                t.len() > 2
                    && t.as_bytes()[0].is_ascii_digit()
                    && t.as_bytes()[1] == b' '
                    && (t.contains("SMG") || t.contains("RIFLE") || t.contains("ROCKET"))
            })
            .collect();
        assert_eq!(names, vec!["1 SMG"], "one chip for one gun");
    }

    #[test]
    fn walking_over_a_drop_grants_the_weapon_for_good() {
        let mut g = playing();
        let drop = g.spec.pickups[0].clone();
        assert_eq!(drop.weapon, 1, "the first drop is the rifle");
        g.pos = drop.pos;
        steps(&mut g, 2);
        assert!(g.owned[1], "the rifle is ours");
        assert_eq!(g.weapon, 1, "and it is readied at once");
        assert!(g.pickup_t > 0.0, "the banner shows");
        // The drop is gone from the world doc (props are keyed
        // by the drop's index: the rifle is drop 0).
        assert!(
            !g.document()
                .props
                .iter()
                .any(|p| p.id == "pickup-0" || p.id == "pickup-glow-0"),
            "a taken drop leaves the world"
        );
        // Ownership rides the save like the other progress.
        let save = g.save_json().expect("a save");
        let world = json!({
            "version": 1, "genre": GAME_ID,
            "game": g.world_value()["game"],
            "save": serde_json::from_str::<Value>(&save).unwrap(),
        });
        let g2 = ForestFpsDark::from_json(&world.to_string()).unwrap();
        assert_eq!(g2.owned, vec![true, true, false, false]);
        assert_eq!(g2.weapon, 1, "the readied gun survives a reload");
    }

    #[test]
    fn an_old_save_without_ownership_starts_with_the_first_weapon() {
        // Saves written before the pickup rule have no `owned`
        // field at all: they load as "only the starting gun", and
        // a saved current weapon the player no longer owns falls
        // back to the first gun.
        let g = with_save(json!({
            "v": 1, "captured": [false, false, false, false, false],
            "hp": 80, "weapon": 2, "ammo": [12, 30, 4],
            "pos": [0, 90], "clears": 0, "best_secs": null,
        }));
        assert_eq!(g.owned, vec![true, false, false, false]);
        assert_eq!(g.weapon, 0);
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
        assert_eq!(
            wave.len(),
            10,
            "hub 0's wave (9, grown by half) plus its boss"
        );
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
        let g2 = ForestFpsDark::from_json(&world.to_string()).unwrap();
        assert!(g2.hub_captured[0], "the capture survives a reload");
        assert_eq!(g2.state_value()["hubs_captured"], json!(1));
    }

    /// A kit built from a dump whose `save` slot holds `save`.
    fn with_save(save: Value) -> ForestFpsDark {
        let world = json!({ "version": 1, "genre": GAME_ID, "save": save });
        ForestFpsDark::from_json(&world.to_string()).unwrap()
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
        // The save predates the pickup rule (no `owned` field):
        // its readied rifle is not owned yet, so the run opens
        // on the starting gun.
        assert_eq!(g.weapon, 0);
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
            json!({ "v": 4, "captured": [true, false, false, false, false] }),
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
        // (The kill happens on open ground: at spawn the player
        // would now be under the respawn protection.)
        g.hub_captured[0] = true;
        g.pos = [30.0, 0.0];
        g.hp = 0.5;
        let bi = g
            .enemies
            .iter()
            .position(|e| e.role == 2 && e.boss.is_none())
            .unwrap();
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

    /// Spawn protection (Saka, 2026-11-25): with six strays on
    /// the roads, the pack camped the spawn/respawn point and a
    /// death could loop into another death. Every stray home
    /// must stand outside every protection radius there will
    /// ever be — the spawn apron plus each hub's checkpoint (a
    /// hub's zone switches on only at capture, but no home may
    /// sit where a zone can open).
    #[test]
    fn stray_homes_sit_outside_every_protection_radius() {
        let spec = ForestFpsDarkSpec::default();
        let r = spec.balance.protect_radius;
        let mut centres = vec![[0.0, 102.0]];
        for h in &spec.hubs {
            centres.push(ForestFpsDark::hub_checkpoint(h));
        }
        for s in &spec.strays {
            for c in &centres {
                let (dx, dz) = (s.pos[0] - c[0], s.pos[1] - c[1]);
                assert!(
                    dx * dx + dz * dz > r * r,
                    "stray at {:?} homes inside the zone at {c:?}",
                    s.pos
                );
            }
        }
        // The roaming packs (the wasa-wasa pass): every
        // member's spawn point stands outside every zone, and
        // the pack point itself keeps a full milling reach
        // (anchor drift + wander) of clearance, so no member
        // can ever mill into a zone that opens later.
        let reach = r + spec.balance.pack_drift_radius + spec.balance.wander_radius;
        for (pi, p) in spec.packs.iter().enumerate() {
            for c in &centres {
                let (dx, dz) = (p.pos[0] - c[0], p.pos[1] - c[1]);
                assert!(
                    dx * dx + dz * dz > reach * reach,
                    "pack {pi} at {:?} can mill into the zone at {c:?}",
                    p.pos
                );
                for k in 0..p.count {
                    let home = pack_member_home(p, pi, k);
                    let (hx, hz) = (home[0] - c[0], home[1] - c[1]);
                    assert!(
                        hx * hx + hz * hz > r * r,
                        "pack {pi} member {k} homes inside the zone at {c:?}"
                    );
                }
            }
        }
    }

    /// While the player stands inside a zone, nothing wakes —
    /// even a hunter placed awake at grabbing distance loses
    /// the scent, lands no grab, and is pushed out of the zone.
    #[test]
    fn nothing_wakes_or_grabs_while_the_player_stands_in_a_zone() {
        // At spawn, inside the spawn zone. The nearest stray
        // is ~18 m off — well inside the 60 m wake radius — and
        // already on the field.
        let mut g = playing();
        assert_eq!(g.enemies[0].state, EState::Live);
        steps(&mut g, 120);
        assert!(!g.enemies[0].awake, "no waking inside the zone");
        assert_eq!(g.hp, g.spec.balance.player_hp);
        // A hunter teleported in, awake and in grab range.
        g.enemies[0].x = g.pos[0];
        g.enemies[0].z = g.pos[1] - 1.0;
        g.enemies[0].awake = true;
        g.enemies[0].attack_cd = 0.0;
        steps(&mut g, 30);
        assert!(!g.enemies[0].awake, "the scent is lost in the zone");
        assert_eq!(g.hp, g.spec.balance.player_hp, "no grab inside the zone");
        let (dx, dz) = (g.enemies[0].x, g.enemies[0].z - 102.0);
        assert!(
            dx * dx + dz * dz >= 99.0,
            "pushed out of the zone: {:?}",
            (g.enemies[0].x, g.enemies[0].z)
        );
    }

    /// A hunter chasing a player who stands just OUTSIDE a zone
    /// stops at the zone's edge: the road in runs through the
    /// zone, and the zone is never entered.
    #[test]
    fn a_hunter_stops_at_the_protection_radius_edge() {
        let mut g = playing();
        // 11 m north of the spawn centre: outside the zone, fair
        // game — but the hunter's road in crosses the zone.
        g.pos = [0.0, 113.0];
        // Only the one hunter plays this scene.
        for e in g.enemies.iter_mut().skip(1) {
            e.state = EState::Gone;
        }
        g.enemies[0].x = 0.0;
        g.enemies[0].z = 80.0;
        g.enemies[0].awake = true;
        steps(&mut g, 60 * 14);
        let (dx, dz) = (g.enemies[0].x, g.enemies[0].z - 102.0);
        let d = (dx * dx + dz * dz).sqrt();
        assert!(d >= 9.99, "the hunter never enters: dist {d}");
        assert!(d < 11.0, "and it waits at the edge: dist {d}");
        assert_eq!(
            g.hp, g.spec.balance.player_hp,
            "the far edge is out of grab reach"
        );
    }

    /// The hub-farming fix, part 1 (Saka, 2026-11-28): a
    /// hunter held by the zone rule — aggroed, but the player
    /// stands inside a captured hub's zone — does not stand
    /// pinned where it froze. Past the stall limit it gives
    /// the hunt up, falls back to its post, and does not
    /// re-approach while the player stays inside.
    #[test]
    fn a_hunter_held_at_the_zone_gives_up_and_falls_back() {
        let mut g = playing();
        // Hub 0 captured: its checkpoint zone is live.
        g.hub_captured[0] = true;
        let c = ForestFpsDark::hub_checkpoint(&g.spec.hubs[0]);
        let r = g.spec.balance.protect_radius;
        // The hub-0 crowd body whose post stands outside the
        // zone (so the post itself is the rally point) and
        // farthest from the lure point, so the fall-back has
        // ground to cover.
        let idx = g
            .enemies
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                e.hub == Some(0)
                    && e.boss.is_none()
                    && (e.home[0] - c[0]).powi(2) + (e.home[1] - c[1]).powi(2) > (r + 1.0).powi(2)
            })
            .max_by(|(_, a), (_, b)| {
                let da = a.home[0].powi(2) + (a.home[1] - 40.0).powi(2);
                let db = b.home[0].powi(2) + (b.home[1] - 40.0).powi(2);
                da.partial_cmp(&db).unwrap()
            })
            .map(|(i, _)| i)
            .expect("a hub-0 body posts outside the zone");
        // Only the one lured hunter plays this scene.
        for (i, e) in g.enemies.iter_mut().enumerate() {
            if i != idx {
                e.state = EState::Gone;
            }
        }
        let e = &mut g.enemies[idx];
        e.state = EState::Live;
        e.x = c[0];
        e.z = c[1] - 25.0;
        e.aggro_t = 10.0;
        e.awake = true;
        let post = e.home;
        // Phase 1: just outside the zone, the hunter closes in.
        g.pos = [c[0], c[1] - 12.0];
        steps(&mut g, 60);
        let (fx, fz) = (g.enemies[idx].x, g.enemies[idx].z);
        assert!(fz > 40.5, "the hunter closed in: ({fx:.1},{fz:.1})");
        // Phase 2: the player steps inside. Before the stall
        // limit the body still stands where it froze...
        g.pos = c;
        steps(&mut g, 60 * 2);
        let e = &g.enemies[idx];
        assert!(!e.retreating, "no fall-back before the stall limit");
        assert!(
            (e.x - fx).abs() < 0.01 && (e.z - fz).abs() < 0.01,
            "still pinned at the freeze point: ({:.1},{:.1}) vs ({fx:.1},{fz:.1})",
            e.x,
            e.z
        );
        // ...past it, the fall-back is under way...
        steps(&mut g, 60 * 2);
        assert!(
            g.enemies[idx].retreating,
            "the stall limit starts the fall-back"
        );
        // ...and it ends at the post, the hunt given up.
        let mut arrived = false;
        for _ in 0..60 {
            steps(&mut g, 60);
            let e = &g.enemies[idx];
            let d = ((e.x - post[0]).powi(2) + (e.z - post[1]).powi(2)).sqrt();
            if d <= 2.0 && !e.retreating {
                arrived = true;
                break;
            }
        }
        let e = &g.enemies[idx];
        assert!(
            arrived,
            "the body fell back to its post at {post:?}, stands at ({:.1},{:.1})",
            e.x, e.z
        );
        assert_eq!(e.aggro_t, 0.0, "arriving ends the hunt");
        // While the player stays inside, it does not re-approach.
        steps(&mut g, 60 * 5);
        let e = &g.enemies[idx];
        let d = ((e.x - post[0]).powi(2) + (e.z - post[1]).powi(2)).sqrt();
        assert!(
            d <= 3.0,
            "no re-approach while the player stays inside: {d:.1} from post"
        );
        assert_eq!(g.hp, g.spec.balance.player_hp, "and no grab ever landed");
    }

    /// The hub-farming fix, part 2 (Saka, 2026-11-28): a shot
    /// fired from inside a zone hands the victim — and the
    /// neighbours that hear the alarm — a pass. They enter the
    /// zone and their grabs land: protection is a respawn
    /// shield, not a firing bunker. A body outside the alarm
    /// gets no pass and never enters.
    #[test]
    fn a_shot_from_inside_the_zone_lets_the_victim_and_its_alarm_in() {
        let mut g = playing();
        g.hub_captured[0] = true;
        let c = ForestFpsDark::hub_checkpoint(&g.spec.hubs[0]);
        let crowd: Vec<usize> = g
            .enemies
            .iter()
            .enumerate()
            .filter(|(_, e)| e.hub == Some(0) && e.boss.is_none())
            .map(|(i, _)| i)
            .take(3)
            .collect();
        assert_eq!(crowd.len(), 3, "the scene needs three crowd bodies");
        let (victim, neighbour, bystander) = (crowd[0], crowd[1], crowd[2]);
        for (i, e) in g.enemies.iter_mut().enumerate() {
            if !crowd.contains(&i) {
                e.state = EState::Gone;
            }
        }
        // The victim ~15 m out, a neighbour inside the alarm
        // radius of it, a bystander well beyond the alarm.
        // The approaches run at an angle on purpose: a body
        // walking the exact line through the hub crystal pins
        // on its collision disc (the kit's ground-plane
        // navigation, unchanged by this slice), which is not
        // what is on trial here.
        let place = [
            (victim, [c[0] - 6.0, c[1] - 14.0]),
            (neighbour, [c[0] - 13.0, c[1] - 11.0]),
            (bystander, [c[0], c[1] - 40.0]),
        ];
        for (i, p) in place {
            let e = &mut g.enemies[i];
            e.state = EState::Live;
            e.x = p[0];
            e.z = p[1];
        }
        // The player stands at the zone's heart and shoots.
        g.pos = c;
        g.damage_enemy(victim, 5.0);
        assert!(g.enemies[victim].zone_pass, "the victim holds a pass");
        assert!(
            g.enemies[neighbour].zone_pass,
            "the alarm group holds a pass"
        );
        assert!(!g.enemies[bystander].zone_pass, "beyond the alarm, no pass");
        // The pass holders come in and land their grabs; the
        // bystander never crosses the edge. A second shot at
        // 5 s keeps the hunt hot, as a farming player would.
        let hp_max = g.spec.balance.player_hp;
        let mut victim_in = false;
        let mut neighbour_in = false;
        let mut bystander_min = f32::MAX;
        let mut reshotted = false;
        for s in 0..20 * 4 {
            steps(&mut g, 15);
            if s == 20 && !reshotted {
                g.damage_enemy(victim, 5.0);
                reshotted = true;
            }
            let dc = |e: &Enemy| ((e.x - c[0]).powi(2) + (e.z - c[1]).powi(2)).sqrt();
            victim_in |= dc(&g.enemies[victim]) < 10.0;
            neighbour_in |= dc(&g.enemies[neighbour]) < 10.0;
            bystander_min = bystander_min.min(dc(&g.enemies[bystander]));
            if g.hp < hp_max {
                break;
            }
        }
        assert!(victim_in, "the victim entered the zone");
        assert!(neighbour_in, "the alarm neighbour entered the zone");
        assert!(
            bystander_min >= 9.99,
            "the bystander never entered: closest {bystander_min:.2}"
        );
        assert!(g.hp < hp_max, "a pass holder's grab landed: hp {}", g.hp);
    }

    /// The hub-farming fix, part 3 (Saka, 2026-11-28): the
    /// respawn grace stays absolute. Even a body holding a
    /// pass — shot from inside a moment ago — may not enter
    /// while the grace runs; the moment it lapses, the pass
    /// works as usual.
    #[test]
    fn the_grace_stays_absolute_even_for_a_pass_holder() {
        let mut g = playing();
        // The player stands at spawn, inside the spawn zone,
        // fresh from a respawn (grace running).
        let c = g.pos;
        assert!(
            g.player_protected(&g.protection_zones()),
            "the scene starts inside the spawn zone"
        );
        let idx = g
            .enemies
            .iter()
            .position(|e| e.hub == Some(0) && e.boss.is_none())
            .unwrap();
        for (i, e) in g.enemies.iter_mut().enumerate() {
            if i != idx {
                e.state = EState::Gone;
            }
        }
        let e = &mut g.enemies[idx];
        e.state = EState::Live;
        e.x = c[0];
        e.z = c[1] - 15.0;
        e.zone_pass = true;
        e.aggro_t = 20.0;
        e.awake = true;
        g.grace_t = g.spec.balance.respawn_grace_secs;
        // Inside the grace: no entry, no waking, no grab —
        // the pass opens nothing yet.
        steps(&mut g, 60);
        let e = &g.enemies[idx];
        let d = ((e.x - c[0]).powi(2) + (e.z - c[1]).powi(2)).sqrt();
        assert!(d >= 9.99, "no entry during the grace: dist {d:.2}");
        assert!(!e.awake, "the pass does not wake during the grace");
        assert_eq!(g.hp, g.spec.balance.player_hp, "no grab during the grace");
        // The grace lapses: the pass works, the body comes in
        // and its grab lands.
        g.grace_t = 0.0;
        let hp_max = g.spec.balance.player_hp;
        let mut entered = false;
        for _ in 0..15 * 4 {
            steps(&mut g, 15);
            let e = &g.enemies[idx];
            let d = ((e.x - c[0]).powi(2) + (e.z - c[1]).powi(2)).sqrt();
            entered |= d < 10.0;
            if g.hp < hp_max {
                break;
            }
        }
        assert!(entered, "after the grace the pass holder enters");
        assert!(g.hp < hp_max, "and its grab lands: hp {}", g.hp);
    }

    /// The respawn grace: for `respawn_grace_secs` after a
    /// respawn, grabs cannot hurt the player — even outside the
    /// zone. Once it runs out, the next grab lands as usual.
    #[test]
    fn the_respawn_grace_blocks_grabs_until_it_runs_out() {
        let mut g = playing();
        // Die on open ground (a brute's grab at point blank).
        g.pos = [30.0, 0.0];
        g.hp = 0.5;
        let bi = g
            .enemies
            .iter()
            .position(|e| e.role == 2 && e.boss.is_none())
            .unwrap();
        g.enemies[bi].state = EState::Live;
        g.enemies[bi].x = g.pos[0];
        g.enemies[bi].z = g.pos[1] - 1.0;
        g.enemies[bi].awake = true;
        g.enemies[bi].attack_cd = 0.0;
        steps(&mut g, 1);
        assert_eq!(g.phase, Phase::Down, "the grab finished the player");
        g.confirm(); // respawn at spawn (nothing captured)
        assert_eq!(g.phase, Phase::Play);
        assert!(
            (g.grace_t - g.spec.balance.respawn_grace_secs).abs() < 1e-6,
            "the grace starts full: {}",
            g.grace_t
        );
        // Step back out of the zone with the same brute on top
        // of the player: inside the grace its grabs cannot land.
        g.pos = [30.0, 0.0];
        g.enemies[bi].x = g.pos[0];
        g.enemies[bi].z = g.pos[1] - 1.0;
        g.enemies[bi].awake = true;
        g.enemies[bi].attack_cd = 0.0;
        steps(&mut g, 60); // 1 s, inside the 3 s grace
        assert_eq!(g.hp, g.spec.balance.player_hp, "grace: no damage");
        assert!(g.grace_t > 0.0, "grace still running: {}", g.grace_t);
        // Once it runs out, the next grab lands as usual.
        g.grace_t = 0.0;
        g.enemies[bi].attack_cd = 0.0;
        steps(&mut g, 30);
        assert!(
            g.hp < g.spec.balance.player_hp,
            "after the grace, the grab lands: hp {}",
            g.hp
        );
    }

    /// A hub is a respawn point only AFTER capture: while its
    /// own wave is being fought there is no zone at the hub, and
    /// its defenders wake, hunt and land their grabs.
    #[test]
    fn hub0s_own_wave_still_engages_before_capture() {
        let mut g = playing();
        // At hub 0's doorstep: inside its activation radius, far
        // from the spawn zone, and hub 0 is not captured yet.
        let hub = g.spec.hubs[0].pos;
        g.pos = [hub[0], hub[1] + 20.0];
        steps(&mut g, 60);
        assert!(g.hub_active[0], "the wave woke");
        steps(&mut g, 60 * 20);
        assert!(
            g.enemies
                .iter()
                .any(|e| e.hub == Some(0) && e.state == EState::Live && e.awake),
            "hub 0's wave hunts before capture"
        );
        assert!(
            g.hp < g.spec.balance.player_hp,
            "and its grabs land: hp {}",
            g.hp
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
    fn hud_lint_is_clean_in_every_beat() {
        let mut g = game();
        for (w, h) in [(360, 640), (390, 844)] {
            let issues = crate::hud_lint::check(&g.hud(w, h, false), w, h);
            assert!(issues.is_empty(), "title {w}x{h}: {issues:?}");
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
            assert!(issues.is_empty(), "play {w}x{h}: {issues:?}");
        }
        g.phase = Phase::Down;
        let issues = crate::hud_lint::check(&g.hud(390, 844, false), 390, 844);
        assert!(issues.is_empty(), "down: {issues:?}");
        g.phase = Phase::Clear;
        let issues = crate::hud_lint::check(&g.hud(390, 844, false), 390, 844);
        assert!(issues.is_empty(), "clear: {issues:?}");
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
        assert!(spent < 30, "a held disc fires, ammo {spent}");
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
        // absent). In a clean checkout the geode and pebbles
        // bakes are not mounted, and there is no rock dressing
        // to misplace.
        let want = (if glb_ready(GEODE_GLB) { 2 } else { 0 })
            + (if glb_ready(PEBBLES_GLB) {
                if glb_ready(PH_MOSS_GLB) {
                    1
                } else {
                    3
                }
            } else {
                0
            });
        assert_eq!(rocks, want, "both geodes and the pebbles are placed");
    }

    #[test]
    fn the_mesh_key_never_moves_while_the_roster_plays() {
        // Regression (2026-11-25, "freezes while moving" on a
        // Pixel 10): the renderer's mesh table is keyed by the
        // doc's slot multiset, one skinned slot group per walker
        // IN the doc. When pending enemies only entered the doc
        // as their wave dripped in — and corpses left it on
        // expiry — every such transition changed `gpu_mesh_key`
        // and the renderer dropped and re-uploaded every mesh
        // (the whole photoreal set) mid-run: a freeze of seconds
        // on a phone, exactly while moving between hubs. The kit
        // now parks the pending and the gone in the doc at zero
        // scale, so the multiset — and the key — is constant.
        let mut g = playing();
        g.build_doc();
        let key = g.doc.gpu_mesh_key();
        assert_eq!(
            g.doc.walkers.len(),
            g.enemies.len(),
            "every enemy rides the doc from the first frame"
        );
        let pi = g
            .enemies
            .iter()
            .position(|e| e.state == EState::Pending)
            .expect("a pending enemy exists");
        assert_eq!(
            g.doc.walkers[pi].scale,
            Some([0.0; 3]),
            "a pending enemy is parked at zero scale"
        );
        for state in [EState::Live, EState::Dead, EState::Gone] {
            g.enemies[pi].state = state;
            g.build_doc();
            assert_eq!(
                g.doc.gpu_mesh_key(),
                key,
                "the key must not move when an enemy becomes {state:?}"
            );
            assert_eq!(g.doc.walkers.len(), g.enemies.len());
        }
        // A second drip, of another role, and a whole wave at once.
        let pj = g
            .enemies
            .iter()
            .position(|e| e.state == EState::Pending && e.role != g.enemies[pi].role)
            .expect("a pending enemy of another role exists");
        g.enemies[pj].state = EState::Live;
        for e in g.enemies.iter_mut() {
            if e.state == EState::Pending {
                e.state = EState::Live;
            }
        }
        g.build_doc();
        assert_eq!(
            g.doc.gpu_mesh_key(),
            key,
            "the key must not move when the whole roster is live"
        );
        assert!(
            g.enemies.iter().zip(g.doc.walkers.iter()).all(|(e, w)| {
                w.scale.map(|s| s[0] > 0.0).unwrap_or(false)
                    == matches!(e.state, EState::Live | EState::Dead)
            }),
            "exactly the live and the dead draw at full scale; the rest stay parked"
        );
    }

    // ---------------------------------------------------------------
    // The combat-strengthening pass (Saka, 2026-11-27): crowd HP
    // up, hub bosses from game #3, headshots, mob pressure, and
    // the dodge roll.
    // ---------------------------------------------------------------

    /// The crowd HP multiplier is game #3's own top channel:
    /// its stage ladder tops out at x1.5 (DOWNTOWN) and this
    /// kit takes that flat. Every body that spawns — stray,
    /// pack, wave — carries role HP x 1.5; a boss's HP is its
    /// own table and does not ride the channel.
    #[test]
    fn the_crowd_hp_carry_game3s_multiplier() {
        let spec = ForestFpsDarkSpec::default();
        assert_eq!(spec.balance.enemy_hp_mult, 1.5);
        let g = game();
        assert_eq!(g.enemies[0].hp_max, 45.0, "a stray walker: 30 x 1.5");
        let brute = g
            .enemies
            .iter()
            .find(|e| e.role == 2 && e.boss.is_none())
            .expect("a wave brute exists");
        assert_eq!(brute.hp_max, 240.0, "a wave brute: 160 x 1.5");
        let boss = g
            .enemies
            .iter()
            .find(|e| e.boss.is_some())
            .expect("a hub boss exists");
        assert_eq!(boss.hp_max, 900.0, "hub 0's Mutant: the table, unstepped");
    }

    /// The headshot: the same enemy, the same gun — a hit in
    /// the head zone (the top quarter of the body) pays
    /// exactly the Balance multiplier over a chest hit. The
    /// lock's chest aim stays a body shot by construction.
    #[test]
    fn a_headshot_pays_exactly_the_multiplier() {
        let mut g = playing();
        g.enemies[0].x = 0.0;
        g.enemies[0].z = 94.0;
        let full = g.enemies[0].hp_max;
        // Chest: 0.62 of the walker's 1.8 m, from the 1.6 m eye.
        g.pitch = ((1.8f32 * 0.62 - 1.6) / 8.0).asin();
        g.buttons(true, false);
        steps(&mut g, 1);
        g.buttons(false, false);
        let body_loss = full - g.enemies[0].hp;
        assert_eq!(body_loss, 10.0, "a chest hit pays the plain damage");
        // Head: 0.9 of the body, well inside the head zone.
        g.enemies[0].hp = full;
        g.enemies[0].x = 0.0;
        g.enemies[0].z = 94.0;
        g.fire_t = 0.0;
        g.pitch = ((1.8f32 * 0.9 - 1.6) / 8.0).asin();
        g.buttons(true, false);
        steps(&mut g, 1);
        let head_loss = full - g.enemies[0].hp;
        assert_eq!(
            head_loss,
            body_loss * g.spec.balance.headshot_mult,
            "a head hit pays exactly the multiplier"
        );
        assert!(g.headmark_t > 0.0, "the headshot marker is lit");
    }

    /// Every hub fields its boss from the wave's start: design
    /// i % 3, table HP stepped by the hub's order, on the field
    /// (not pending) once its hub wakes — and the capture gate
    /// counts it like any body of the wave.
    #[test]
    fn every_hub_fields_its_boss_from_the_wave_start() {
        for hi in 0..5 {
            let mut g = playing();
            let h = g.spec.hubs[hi].clone();
            g.pos = [h.pos[0], h.pos[1] + 15.0];
            steps(&mut g, 3);
            assert!(g.hub_active[hi], "hub {hi} woke");
            let boss = g
                .enemies
                .iter()
                .find(|e| e.boss.is_some() && e.hub == Some(hi))
                .unwrap_or_else(|| panic!("hub {hi} has a boss in its roster"));
            assert_eq!(boss.boss, Some(hi % 3), "hub {hi} fields design {}", hi % 3);
            assert_eq!(
                boss.state,
                EState::Live,
                "hub {hi}'s boss drips in first, with the wave"
            );
            let want = g.spec.bosses[hi % 3].hp * (1.0 + 0.25 * hi as f32);
            assert_eq!(boss.hp_max, want, "hub {hi}'s boss HP is stepped");
        }
    }

    /// The boss's weapon weakness (game #3's affinity, as
    /// guns): hub 0's Mutant is weak to the rifle — a rifle hit
    /// pays half again, an SMG hit pays plain.
    #[test]
    fn the_weak_weapon_pays_half_again_on_a_boss() {
        let mut g = playing();
        let bi = g
            .enemies
            .iter()
            .position(|e| e.boss == Some(0))
            .expect("hub 0's Mutant exists");
        g.enemies[bi].state = EState::Live;
        g.enemies[bi].x = 0.0;
        g.enemies[bi].z = 94.0;
        let full = g.enemies[bi].hp_max;
        // The boss's chest: 0.62 of its 2.2 x 1.35 m.
        let chest = 2.2 * 1.35 * 0.62;
        g.pitch = ((chest - 1.6f32) / 8.0).asin();
        g.buttons(true, false);
        steps(&mut g, 1);
        g.buttons(false, false);
        assert_eq!(full - g.enemies[bi].hp, 10.0, "the SMG pays plain");
        g.enemies[bi].hp = full;
        g.enemies[bi].x = 0.0;
        g.enemies[bi].z = 94.0;
        g.owned = vec![true, true, true, true];
        g.switch_weapon(1);
        g.switch_t = 0.0;
        g.fire_t = 0.0;
        g.fire_prev = false; // the semi-auto reads a fresh press
        g.buttons(true, false);
        steps(&mut g, 1);
        assert_eq!(
            full - g.enemies[bi].hp,
            26.0 * 1.5,
            "the rifle pays its damage x the weakness"
        );
    }

    /// The boss presents through the shared part: the entrance
    /// banner (then the bar) names it and its weakness.
    #[test]
    fn the_boss_presents_its_name_and_weakness() {
        let mut g = playing();
        let bi = g
            .enemies
            .iter()
            .position(|e| e.boss == Some(0))
            .expect("hub 0's Mutant exists");
        g.enemies[bi].state = EState::Live;
        steps(&mut g, 2);
        let list = g.hud(390, 844, false);
        let texts: Vec<&str> = list.texts.iter().map(|t| t.text.as_str()).collect();
        assert!(texts.contains(&"MUTANT"), "the boss is named: {texts:?}");
        assert!(
            texts.contains(&"WEAK: RIFLE"),
            "its weakness is named: {texts:?}"
        );
    }

    /// Mob pressure: a walker sniped from beyond the wake
    /// radius does not stand at its post — the hit aggros it
    /// and it presses in at the pressure pace (faster than its
    /// stalk), and its neighbours hear the alarm.
    #[test]
    fn a_sniped_walker_presses_in() {
        let mut g = playing();
        g.pos = [0.0, 88.0]; // outside the spawn apron
        g.enemies[0].x = 0.0;
        g.enemies[0].z = 20.0; // 68 m out: beyond the 60 m wake radius
        g.enemies[1].x = 5.0;
        g.enemies[1].z = 20.0; // a neighbour inside the alarm radius
        let d0 = g.pos[1] - g.enemies[0].z;
        g.damage_enemy(0, 5.0);
        assert!(g.enemies[0].aggro_t > 0.0, "the victim is aggroed");
        assert!(g.enemies[1].aggro_t > 0.0, "the neighbour heard the alarm");
        steps(&mut g, 60);
        assert!(g.enemies[0].awake, "aggro hunts at any range");
        let closed = d0 - (g.pos[1] - g.enemies[0].z);
        assert!(
            closed > 1.8,
            "it pressed in at the pressure pace (1.2 x 1.6 = 1.92 m/s): closed {closed:.2} m"
        );
    }

    /// The roll: a press dashes the player and the i-frame
    /// window swallows the grab that would have landed; the
    /// cooldown then refuses an immediate second roll.
    #[test]
    fn a_roll_dodges_a_grab_and_moves_the_player() {
        // Baseline: the same walker, no roll — the grab lands.
        let mut g = playing();
        g.pos = [0.0, 88.0];
        g.enemies[0].x = 0.0;
        g.enemies[0].z = 89.4;
        steps(&mut g, 1);
        assert_eq!(g.hp, 100.0 - 8.0, "the grab lands without a roll");
        // With the roll: no damage, real distance covered.
        let mut g = playing();
        g.pos = [0.0, 88.0];
        g.enemies[0].x = 0.0;
        g.enemies[0].z = 89.4;
        g.buttons(false, true);
        assert!(g.roll_t > 0.0, "the dodge button starts the roll");
        steps(&mut g, 30);
        assert_eq!(g.hp, 100.0, "the i-frames swallowed the grab");
        assert!(
            g.pos[1] < 88.0 - 2.5,
            "the dash carried the player forward: {} -> {}",
            88.0,
            g.pos[1]
        );
        assert_eq!(g.roll_t, 0.0, "the roll is spent");
        g.start_roll();
        assert_eq!(g.roll_t, 0.0, "the cooldown refuses a second roll");
        steps(&mut g, 60);
        g.start_roll();
        assert!(g.roll_t > 0.0, "the cooldown lifts and it rolls again");
    }

    /// The shared chip row (Saka's playtest call, 2026-11-27):
    /// ROLL, RELOAD and BACK bottom out on ONE baseline, ROLL
    /// sits in the SUB-ACTION slot directly above FIRE, and
    /// the three never overlap.
    #[test]
    fn the_aux_chips_share_one_baseline_row() {
        for (w, h) in [(390.0, 844.0), (360.0, 640.0), (430.0, 932.0)] {
            let s = hud_scale(w, h);
            let roll = roll_rect(w, h);
            let reload = reload_chip_rect(w, h);
            let back = quick_turn_rect(w, h);
            let bottom = chip_row_bottom(w, h);
            for (name, r) in [("ROLL", roll), ("RELOAD", reload), ("BACK", back)] {
                assert!(
                    (r[1] + r[3] - bottom).abs() < 0.01,
                    "{name} leaves the shared row at {w}x{h}: bottom {} vs {bottom}",
                    r[1] + r[3]
                );
            }
            // ROLL is the SUB-ACTION slot: centred on FIRE,
            // one standard gap over its rim.
            let ((fx, fy), fr) = fire_layout(w, h);
            assert!(
                (roll[0] + roll[2] * 0.5 - fx).abs() < 0.01,
                "ROLL is centred on FIRE at {w}x{h}"
            );
            assert!(
                (fy - fr - (roll[1] + roll[3]) - stick::layout::ABOVE_ACTION_GAP * s).abs() < 0.01,
                "ROLL floats one gap over the FIRE rim at {w}x{h}"
            );
            // The row never collides with itself.
            assert!(
                roll[0] + roll[2] <= reload[0] + 0.01,
                "ROLL and RELOAD overlap at {w}x{h}"
            );
            assert!(
                reload[0] + reload[2] <= back[0] + 0.01,
                "RELOAD and BACK overlap at {w}x{h}"
            );
        }
    }

    /// Boss poise (Saka's playtest, 2026-11-27): under
    /// sustained SMG-cadence fire the Warrok used to live in
    /// its hit pose — the 0.18 s flinch lock outlasts the
    /// 0.14 s shot interval, so its walk and attack clips
    /// never played and it read as frozen, jittering in
    /// place. A boss now never flinches: it closes, charges
    /// and slams on schedule while the bullets land.
    #[test]
    fn a_boss_under_sustained_fire_keeps_its_poise() {
        let mut g = playing();
        g.pos = [0.0, 88.0]; // outside the spawn apron
        g.hp = 1000.0; // outlast the observation window
        let bi = g
            .enemies
            .iter()
            .position(|e| e.boss == Some(2))
            .expect("hub 2's Warrok exists");
        // A clean duel: nothing else on the field can touch
        // the player or the boss.
        for (i, e) in g.enemies.iter_mut().enumerate() {
            if i != bi {
                e.state = EState::Gone;
            }
        }
        g.enemies[bi].state = EState::Live;
        g.enemies[bi].x = 0.0;
        g.enemies[bi].z = 76.0; // 12 m out
        let mut next_hit = 0.0f32;
        let mut saw_attack_clip = false;
        let mut saw_windup = false;
        for tick in 0..(6 * 60) {
            let t = tick as f32 / 60.0;
            if t >= next_hit {
                g.damage_enemy(bi, 10.0);
                next_hit = t + 0.14;
            }
            g.step(1.0 / 60.0);
            let e = &g.enemies[bi];
            // The flinch's signature is the hit clip: under
            // the old path the 0.14 s cadence kept it there
            // permanently. (The boss's own strike commit also
            // uses anim_lock — windup + 0.25 — so the lock
            // itself is not the tell; the clip is.)
            assert_ne!(e.clip, "hit", "the boss flinched at t={t:.2}");
            saw_attack_clip |= e.clip == "attack";
            saw_windup |= e.strike_t > 0.0;
        }
        assert!(saw_windup, "the strike cycle ran under fire");
        let e = &g.enemies[bi];
        let dist = ((e.x - g.pos[0]).powi(2) + (e.z - g.pos[1]).powi(2)).sqrt();
        assert!(
            dist <= 4.35,
            "it closed to its slam reach under fire: {dist:.2} m"
        );
        assert!(
            g.hp <= 1000.0 - 60.0,
            "its attacks landed on schedule (charge + slams): hp {:.0}",
            g.hp
        );
        assert!(
            saw_attack_clip,
            "the attack clip — the slam's telegraph — played"
        );
    }

    /// A clean one-boss duel for the boss-variety tests: the
    /// player stands at [0, 88] (outside the spawn apron)
    /// with HP to outlast the observation, every other body
    /// gone, and design `design`'s boss live `dist` metres
    /// due south of the player. Returns the game and the
    /// boss's roster index.
    fn boss_duel(design: usize, dist: f32) -> (ForestFpsDark, usize) {
        let mut g = playing();
        g.pos = [0.0, 88.0];
        g.hp = 10000.0;
        let bi = g
            .enemies
            .iter()
            .position(|e| e.boss == Some(design))
            .expect("the design's boss exists");
        for (i, e) in g.enemies.iter_mut().enumerate() {
            if i != bi {
                e.state = EState::Gone;
            }
        }
        g.enemies[bi].state = EState::Live;
        g.enemies[bi].x = 0.0;
        g.enemies[bi].z = 88.0 - dist;
        (g, bi)
    }

    /// Boss dashes (Saka, 2026-11-27: 「ボスもっとダッシュ
    /// したり」): every design dashes, but only inside its
    /// band — a readable windup that holds its ground, then
    /// a run at dash speed. Below the band it walks and
    /// strikes; above it, it closes on foot first.
    #[test]
    fn every_boss_dashes_inside_its_band_and_only_there() {
        for design in 0..3 {
            let bd = ForestFpsDarkSpec::default().bosses[design].clone();
            assert!(bd.charge_range > 0.0, "{} has a dash", bd.name);
            // Mid-band: the windup fires, the boss holds its
            // ground through it, then the run covers ground
            // at dash speed (well over the pressure pace).
            let mid = (bd.charge_min_range + bd.charge_range) * 0.5;
            let (mut g, bi) = boss_duel(design, mid);
            let mut windup_at: Option<(f32, f32)> = None;
            let mut dash_from: Option<(f32, f32)> = None;
            let mut dash_steps = 0usize;
            let mut dashed = 0.0f32;
            for _ in 0..(3 * 60) {
                g.step(1.0 / 60.0);
                let e = &g.enemies[bi];
                if windup_at.is_none() && e.charge_windup_t > 0.0 {
                    windup_at = Some((e.x, e.z));
                }
                if dash_from.is_none() && e.charge_t > 0.0 {
                    dash_from = Some((e.x, e.z));
                } else if let Some((fx, fz)) = dash_from {
                    dash_steps += 1;
                    if dash_steps == 15 {
                        dashed = ((e.x - fx).powi(2) + (e.z - fz).powi(2)).sqrt();
                        break;
                    }
                }
            }
            let (wx, wz) = windup_at.expect("the dash telegraph fired mid-band");
            let (fx, fz) = dash_from.expect("the dash ran after its telegraph");
            let held = ((fx - wx).powi(2) + (fz - wz).powi(2)).sqrt();
            assert!(
                held < 0.05,
                "{} held its ground through the windup (moved {held:.2} m)",
                bd.name
            );
            assert!(
                dashed > bd.charge_speed * 0.2,
                "{} covered ground at dash speed ({dashed:.2} m in 0.25 s)",
                bd.name
            );
            // Below the band: no dash, ever — it walks in and
            // strikes instead.
            let (mut g, bi) = boss_duel(design, bd.charge_min_range - 1.0);
            let mut struck = false;
            for _ in 0..(3 * 60) {
                g.step(1.0 / 60.0);
                let e = &g.enemies[bi];
                assert_eq!(
                    e.charge_windup_t, 0.0,
                    "{} wound up below its band",
                    bd.name
                );
                assert_eq!(e.charge_t, 0.0, "{} dashed below its band", bd.name);
                struck |= e.strike_t > 0.0;
            }
            assert!(
                struck,
                "{} struck instead of dashing below its band",
                bd.name
            );
            // Above the band: it closes on foot; the telegraph
            // waits until the gap is inside the range.
            let (mut g, bi) = boss_duel(design, bd.charge_range + 6.0);
            for _ in 0..90 {
                g.step(1.0 / 60.0);
                let e = &g.enemies[bi];
                assert_eq!(
                    e.charge_windup_t, 0.0,
                    "{} wound up from across the map",
                    bd.name
                );
            }
        }
    }

    /// The dash's cooldown is real: back in the band the
    /// moment one dash ends, the boss still may not run
    /// again until the cooldown has passed.
    #[test]
    fn a_dash_cools_down_before_the_next_one() {
        let bd = ForestFpsDarkSpec::default().bosses[0].clone(); // the Mutant
        let (mut g, bi) = boss_duel(0, 8.0);
        // Run the first dash out.
        let mut dashed = false;
        for _ in 0..(4 * 60) {
            g.step(1.0 / 60.0);
            let e = &g.enemies[bi];
            if e.charge_t > 0.0 {
                dashed = true;
            } else if dashed && e.charge_windup_t == 0.0 {
                break;
            }
        }
        assert!(dashed, "the first dash ran");
        // Hold the boss mid-band (teleport it back out every
        // half second) for the rest of the cooldown: no new
        // telegraph may fire.
        let hold_steps = ((bd.charge_cooldown - 1.6) * 60.0) as usize;
        for s in 0..hold_steps {
            if s % 30 == 0 {
                let e = &mut g.enemies[bi];
                e.x = g.pos[0];
                e.z = g.pos[1] - 8.0;
            }
            g.step(1.0 / 60.0);
            assert_eq!(
                g.enemies[bi].charge_windup_t, 0.0,
                "a second telegraph fired inside the cooldown"
            );
        }
        // Past the cooldown, still mid-band: it runs again.
        let mut again = false;
        for _ in 0..(2 * 60) {
            g.step(1.0 / 60.0);
            if g.enemies[bi].charge_windup_t > 0.0 {
                again = true;
                break;
            }
        }
        assert!(again, "the dash came back off cooldown");
    }

    /// Boss chains (Saka, 2026-11-27: 「速い攻撃モーション
    /// あると楽しいかも」): the Mutant strikes three times a
    /// cycle — the first after its windup, the next two on
    /// the chain's short gap, each at a quicker playback
    /// rate — and the cycle's rest is the long recovery.
    #[test]
    fn the_mutant_chains_three_strikes_faster_then_rests() {
        let bd = ForestFpsDarkSpec::default().bosses[0].clone();
        let (mut g, bi) = boss_duel(0, 1.5);
        let mut drops: Vec<f32> = Vec::new();
        let mut hp = g.hp;
        let mut fast_rate = false;
        for tick in 0..(3 * 60) {
            g.step(1.0 / 60.0);
            let t = tick as f32 / 60.0;
            if g.hp < hp {
                drops.push(t);
                hp = g.hp;
            }
            let e = &g.enemies[bi];
            if e.strike_idx == 2 && e.strike_t > 0.0 {
                fast_rate |= e.mixer.time_scale > 1.4;
            }
        }
        assert!(drops.len() >= 4, "two cycles of strikes landed: {drops:?}");
        let gap = |i: usize| drops[i + 1] - drops[i];
        assert!(
            (drops[0] - bd.windup_secs).abs() < 0.1,
            "the first strike lands a windup after the commit: {drops:?}"
        );
        assert!(
            (gap(0) - bd.chain_gap).abs() < 0.08,
            "the second strike rides the chain gap: {drops:?}"
        );
        assert!(
            (gap(1) - bd.chain_gap).abs() < 0.08,
            "the third strike rides the chain gap: {drops:?}"
        );
        assert!(
            gap(2) > bd.chain_gap * 2.0,
            "the cycle's rest is the long recovery: {drops:?}"
        );
        assert!(
            fast_rate,
            "the chain's last strike played at its quick rate"
        );
    }

    /// The heavy two strike twice a cycle on the same rule:
    /// windup, chain gap, then the cycle's rest.
    #[test]
    fn the_hulk_and_warrok_strike_twice_a_cycle() {
        for (design, at) in [(1usize, 2.9f32), (2, 3.9)] {
            let bd = ForestFpsDarkSpec::default().bosses[design].clone();
            assert_eq!(bd.grabs, 2, "{} strikes twice", bd.name);
            let (mut g, _bi) = boss_duel(design, at);
            let mut drops: Vec<f32> = Vec::new();
            let mut hp = g.hp;
            for tick in 0..(4 * 60) {
                g.step(1.0 / 60.0);
                if g.hp < hp {
                    drops.push(tick as f32 / 60.0);
                    hp = g.hp;
                }
                if drops.len() >= 3 {
                    break;
                }
            }
            assert!(drops.len() >= 3, "{} cycled: {drops:?}", bd.name);
            assert!(
                (drops[1] - drops[0] - bd.chain_gap).abs() < 0.08,
                "{} chained on its gap: {drops:?}",
                bd.name
            );
            assert!(
                drops[2] - drops[1] > bd.chain_gap * 1.5,
                "{} rested after the chain: {drops:?}",
                bd.name
            );
        }
    }

    /// The rocket's lifecycle as a disposable special item
    /// (Saka, 2026-11-27): no arsenal row and no chip before
    /// the pickup; a drop grants it HELD with a 3-shot
    /// cartridge; it never reloads; a second drop waits while
    /// one is held; the last shot discards it back to the
    /// previous gun; and all of it rides the save.
    #[test]
    fn the_rocket_is_a_disposable_special_item() {
        let mut g = playing();
        assert!(!g.menu_rows().contains(&2), "no menu row before the pickup");
        let list = g.hud(390, 844, false);
        assert!(
            !list.texts.iter().any(|t| t.text.contains("ROCKET")),
            "no rocket on the HUD before the pickup"
        );
        // The rifle first: the hands will remember it.
        let rifle = g.spec.pickups[0].clone();
        g.pos = rifle.pos;
        steps(&mut g, 2);
        assert_eq!(g.weapon, 1, "the rifle is readied");
        // Onto the mid-map launcher drop.
        let drop = g.spec.pickups[1].clone();
        assert_eq!(drop.weapon, 2, "the second drop is the launcher");
        g.pos = drop.pos;
        steps(&mut g, 2);
        assert!(g.owned[2], "the launcher is held");
        assert_eq!(g.weapon, 2, "and readied at once");
        assert_eq!(g.ammo[2], 3, "with a full 3-shot cartridge");
        assert!(g.pickups_taken[1], "the drop is spent");
        assert!(g.menu_rows().contains(&2), "the menu lists it while held");
        // No reload exists for it, at any charge.
        g.start_reload();
        assert_eq!(g.reload_t, 0.0, "the tube never reloads");
        assert!(!g.reload_chip_visible(), "and no chip offers one");
        // A second drop waits, untaken, while one is held.
        let drop2 = g.spec.pickups[2].clone();
        assert_eq!(drop2.weapon, 2, "the world stocks more tubes");
        g.pos = drop2.pos;
        steps(&mut g, 2);
        assert!(!g.pickups_taken[2], "one at a time: it stays on the ground");
        // Spend the cartridge.
        g.fire_weapon();
        assert_eq!(g.ammo[2], 2);
        assert!(g.owned[2], "still held with shots left");
        g.fire_weapon();
        g.fire_weapon();
        assert!(!g.owned[2], "the last shot discards the tube");
        assert_eq!(g.ammo[2], 0);
        assert_eq!(g.weapon, 1, "the hands return to the rifle");
        assert!(!g.menu_rows().contains(&2), "and the menu row is gone");
        // The waiting drop grants a fresh tube.
        g.pos = drop2.pos;
        steps(&mut g, 2);
        assert!(g.owned[2], "held again");
        assert_eq!(g.ammo[2], 3, "a full cartridge again");
        // Spend it too, then check the whole state rides the
        // save: nothing held, both drops spent.
        g.fire_weapon();
        g.fire_weapon();
        g.fire_weapon();
        assert!(!g.owned[2]);
        let save = g.save_json().expect("a save");
        let world = json!({
            "version": 1, "genre": GAME_ID,
            "game": g.world_value()["game"],
            "save": serde_json::from_str::<Value>(&save).unwrap(),
        });
        let g2 = ForestFpsDark::from_json(&world.to_string()).unwrap();
        assert_eq!(
            g2.owned,
            vec![true, true, false, false],
            "nothing held after a reload"
        );
        assert!(
            g2.pickups_taken[1] && g2.pickups_taken[2],
            "the spent drops stay spent"
        );
    }

    /// A session restored with the rifle in hand: the grant
    /// never passes through switch_weapon, yet spending the
    /// tube must still return the hands to the rifle — the
    /// restore seeds last_gun from the saved weapon.
    #[test]
    fn a_restored_rifle_is_the_fallback_when_the_special_is_spent() {
        let mut g = with_save(json!({
            "v": 2, "captured": [false, false, false, false, false],
            "hp": 100, "weapon": 1, "ammo": [30, 12, 0],
            "owned": [true, true, false],
            "pickups_taken": [false, false, false, false, false],
            "pos": [-38.0, 33.6], "clears": 0, "best_secs": null,
        }));
        g.hud(390, 844, false);
        g.confirm();
        assert_eq!(g.phase, Phase::Play);
        assert_eq!(g.weapon, 1, "restored with the rifle readied");
        steps(&mut g, 2);
        assert!(g.owned[2], "the drop beside the restore point grants");
        assert_eq!(g.ammo[2], 3);
        g.fire_weapon();
        g.fire_weapon();
        g.fire_weapon();
        assert!(!g.owned[2], "spent");
        assert_eq!(g.weapon, 1, "the hands return to the restored rifle");
    }

    /// A v1 save — written when the launcher was a permanent
    /// weapon — converts once: owned becomes HELD, with a
    /// full 3-shot cartridge whatever the old magazine held.
    #[test]
    fn a_v1_save_owning_the_launcher_converts_to_held_with_three_shots() {
        let g = with_save(json!({
            "v": 1, "captured": [false, false, false, false, false],
            "hp": 80, "weapon": 2, "ammo": [30, 12, 1],
            "owned": [true, true, true],
            "pos": [0, 90], "clears": 0, "best_secs": null,
        }));
        assert!(g.owned[2], "the launcher is still in hand — as held, now");
        assert_eq!(g.ammo[2], 3, "converted to a full cartridge of 3 shots");
        assert_eq!(g.weapon, 2, "and still readied");
    }

    /// The range bands, pinned as a table (Saka, 2026-11-27:
    /// 「距離感も入れたいね」): each gun owns a distance, the
    /// fades are linear between the declared points, and the
    /// rifle's identity is that it never fades.
    #[test]
    fn the_range_bands_pay_what_the_table_says() {
        let spec = ForestFpsDarkSpec::default();
        let (smg, rifle, rocket, shotgun) = (
            &spec.weapons[0],
            &spec.weapons[1],
            &spec.weapons[2],
            &spec.weapons[3],
        );
        // The SMG: full to 18 m, 45% at 45 m and beyond.
        assert_eq!(smg.band_factor(0.0), 1.0);
        assert_eq!(smg.band_factor(18.0), 1.0);
        assert_eq!(smg.band_factor(45.0), 0.45);
        assert_eq!(smg.band_factor(60.0), 0.45);
        assert!((smg.band_factor(31.5) - 0.725).abs() < 1e-5);
        // The rifle: full damage to its whole reach.
        assert_eq!(rifle.band_factor(0.0), 1.0);
        assert_eq!(rifle.band_factor(60.0), 1.0);
        assert_eq!(rifle.band_factor(95.0), 1.0);
        // The rocket: no band (scarcity is its limit).
        assert_eq!(rocket.band_factor(80.0), 1.0);
        // The shotgun: full to 4 m, 15% at 12 m and beyond.
        assert_eq!(shotgun.band_factor(4.0), 1.0);
        assert_eq!(shotgun.band_factor(12.0), 0.15);
        assert_eq!(shotgun.band_factor(26.0), 0.15);
        assert!((shotgun.band_factor(8.0) - 0.575).abs() < 1e-5);
        // The shotgun's character, in data (bundle ④): 14
        // pellets of 6 in a wide cone — a shotgun's spray, not
        // the old 8 × 9 slug — a pump's pause, a tube of 6.
        assert_eq!(shotgun.pellets, 14);
        assert_eq!(shotgun.damage, 6.0);
        assert!((shotgun.spread - 0.22).abs() < 1e-6);
        assert_eq!(shotgun.interval, 0.85);
        assert_eq!(shotgun.mag, 6);
        assert!(!shotgun.auto, "one press per shell");
    }

    /// A band that runs backwards, or a spread-less shell,
    /// is a spec error — validation says so.
    #[test]
    fn a_bad_range_band_fails_validation() {
        let mut spec = ForestFpsDarkSpec::default();
        spec.weapons[0].falloff_start = 9.0;
        spec.weapons[0].falloff_end = 3.0;
        assert!(spec.validate().is_err(), "an inverted band is rejected");
        let mut spec = ForestFpsDarkSpec::default();
        spec.weapons[3].spread = 0.0;
        assert!(
            spec.validate().is_err(),
            "a multi-pellet gun needs a spread"
        );
    }

    /// The broom at work: one shell into a tight group at
    /// 3 m drops the centre walker and sweeps its neighbours;
    /// the same walker alone at 10 m — past the band — survives
    /// with a scratch by comparison.
    #[test]
    fn the_shotgun_sweeps_a_close_group_and_fades_with_range() {
        let mut g = playing();
        g.owned = vec![true, false, false, true];
        g.switch_weapon(3);
        g.switch_t = 0.0;
        let full = g.enemies[0].hp_max;
        for (i, dx) in [-0.35f32, 0.0, 0.35].iter().enumerate() {
            g.enemies[i].state = EState::Live;
            g.enemies[i].x = *dx;
            g.enemies[i].z = 99.0;
            g.enemies[i].hp = full;
        }
        g.pitch = ((1.8f32 * 0.62 - 1.6) / 3.0).asin();
        g.buttons(true, false);
        steps(&mut g, 1);
        g.buttons(false, false);
        let hurt = (0..3).filter(|&i| g.enemies[i].hp < full).count();
        assert!(hurt >= 2, "one shell sweeps the group ({hurt} hurt)");
        assert!(
            g.enemies[1].hp <= 0.0,
            "the centre walker takes the shell point-blank and drops"
        );
        // Alone at 10 m the same body survives: the pellets
        // have spread and the band has faded.
        g.enemies[0].state = EState::Live;
        g.enemies[0].x = 0.0;
        g.enemies[0].z = 92.0;
        g.enemies[0].hp = full;
        g.fire_t = 0.0;
        g.fire_prev = false;
        g.pitch = ((1.8f32 * 0.62 - 1.6) / 10.0).asin();
        g.buttons(true, false);
        steps(&mut g, 1);
        g.buttons(false, false);
        let far_loss = full - g.enemies[0].hp;
        assert!(g.enemies[0].hp > 0.0, "at 10 m the walker survives");
        assert!(
            far_loss < full * 0.5,
            "and loses less than half its health ({far_loss})"
        );
    }

    /// Bundle ④, part A: on the shared clip set, each kind's
    /// motion identity is its rate table — the walker shambles
    /// on the walk clip under the authored pace, the runner
    /// runs quickened, the brute lumbers at three-fifths, and
    /// a boss stalks on the RUN clip, never the crowd walk. A
    /// crowd grab restarts its swing (the attack clock stays
    /// inside the swing instead of free-running into the
    /// clip's dead tail), and a brute falls at its slow rate.
    #[test]
    fn each_kind_moves_and_swings_at_its_own_rate() {
        // Closing, per crowd kind. The player stands off the
        // spawn apron so the protection rule cannot hold the
        // hunter at the edge (the boss_duel precedent).
        for (role, clip, rate) in [(0usize, "walk", 0.9f32), (1, "run", 1.2), (2, "walk", 0.62)] {
            let mut g = playing();
            g.pos = [0.0, 88.0];
            g.hp = 10000.0;
            let idx = g
                .enemies
                .iter()
                .position(|e| e.role == role && e.boss.is_none())
                .expect("the kind exists");
            for (i, e) in g.enemies.iter_mut().enumerate() {
                if i != idx {
                    e.state = EState::Gone;
                }
            }
            g.enemies[idx].state = EState::Live;
            g.enemies[idx].x = 0.0;
            g.enemies[idx].z = 80.0;
            steps(&mut g, 30);
            let e = &g.enemies[idx];
            assert_eq!(e.clip, clip, "role {role} closes on its own clip");
            assert!(
                (e.mixer.time_scale - rate).abs() < 1e-4,
                "role {role} closes at its own rate ({})",
                e.mixer.time_scale
            );
        }
        // A boss stalks on the run clip at its stalk rate
        // (the Hulk at 14 m: outside its dash band, closing
        // on foot the whole sample).
        let (mut g, bi) = boss_duel(1, 14.0);
        steps(&mut g, 20);
        let e = &g.enemies[bi];
        assert_eq!(e.clip, "run", "the Hulk stalks on the run clip");
        assert!(
            (e.mixer.time_scale - 0.7).abs() < 1e-4,
            "at its stalk rate ({})",
            e.mixer.time_scale
        );
        // A walker's grabs restart the swing: over three
        // seconds in reach, the attack clock never runs away
        // into the clip's dead tail.
        let mut g = playing();
        g.pos = [0.0, 88.0];
        g.hp = 10000.0;
        let idx = g
            .enemies
            .iter()
            .position(|e| e.role == 0 && e.boss.is_none())
            .unwrap();
        for (i, e) in g.enemies.iter_mut().enumerate() {
            if i != idx {
                e.state = EState::Gone;
            }
        }
        g.enemies[idx].state = EState::Live;
        g.enemies[idx].x = 0.0;
        g.enemies[idx].z = 86.8;
        let mut max_t = 0.0f32;
        let mut saw_rate = false;
        for _ in 0..180 {
            g.step(1.0 / 60.0);
            let e = &g.enemies[idx];
            if e.clip == "attack" {
                saw_rate |= (e.mixer.time_scale - 1.15).abs() < 1e-4;
                if let Some(c) = &e.mixer.current {
                    max_t = max_t.max(c.time);
                }
            }
        }
        assert!(saw_rate, "the walker swings at its attack rate");
        assert!(
            max_t < 1.6,
            "the swing restarts per grab (the clock peaked at {max_t:.2})"
        );
        // A brute falls at its slow rate.
        let mut g = playing();
        let idx = g
            .enemies
            .iter()
            .position(|e| e.role == 2 && e.boss.is_none())
            .unwrap();
        g.enemies[idx].state = EState::Live;
        g.weapon_damage(idx, 99999.0, 0, false);
        let e = &g.enemies[idx];
        assert_eq!(e.clip, "die");
        assert!(
            (e.mixer.time_scale - 0.8).abs() < 1e-4,
            "the brute falls at its die rate ({})",
            e.mixer.time_scale
        );
    }

    /// Bundle ④, part B: the display order is SMG, RIFLE,
    /// SHOTGUN, ROCKET — the rocket displays last while held
    /// and keeps save index 2; the menu rows follow the same
    /// order and list the rocket only while held.
    #[test]
    fn the_rocket_displays_last_and_the_shotgun_before_it() {
        let mut g = playing();
        assert_eq!(g.display_order(), vec![0, 1, 3, 2]);
        assert_eq!(
            g.menu_rows(),
            vec![0, 1, 3],
            "no rocket row before the pickup"
        );
        g.owned = vec![true, true, true, true];
        assert_eq!(
            g.menu_rows(),
            vec![0, 1, 3, 2],
            "while held, the rocket lists last"
        );
        // The save's indices never moved.
        assert_eq!(g.spec.weapons[2].kind, "rocket");
        assert_eq!(g.spec.weapons[3].id, "shotgun");
    }

    /// The v3 migration: a v2 save (three weapons, five
    /// drops) keeps its rifle and its taken flags when the
    /// shotgun appends a fourth weapon and a sixth drop —
    /// the new slots pad as unowned / lying out.
    #[test]
    fn a_v2_save_keeps_its_rifle_when_the_shotgun_lands() {
        let g = with_save(json!({
            "v": 2, "captured": [true, false, false, false, false],
            "hp": 90, "weapon": 1, "ammo": [30, 7, 0],
            "owned": [true, true, false],
            "pickups_taken": [true, false, false, false, false],
            "pos": [0, 90], "clears": 0, "best_secs": null,
        }));
        assert_eq!(
            g.owned,
            vec![true, true, false, false],
            "the rifle survives; the shotgun starts unowned"
        );
        assert_eq!(g.weapon, 1, "still holding the rifle");
        assert_eq!(g.ammo[1], 7, "with its magazine intact");
        assert_eq!(g.pickups_taken.len(), 6);
        assert!(g.pickups_taken[0], "the taken rifle drop stays taken");
        assert!(
            !g.pickups_taken[5],
            "the shotgun drop lies out in the world"
        );
        let save = g.save_json().expect("a save");
        let v: Value = serde_json::from_str(&save).unwrap();
        assert_eq!(v["v"], json!(3), "and what it writes now is v3");
    }

    /// The world-fit audit, pinned: no mushroom of any of the
    /// three stylised sets stands in the dark forest any more,
    /// and the photoreal root clusters took their slots.
    #[test]
    fn the_dark_forest_has_no_mushrooms_left() {
        let spec = ForestFpsDarkSpec::default();
        for s in &spec.scatter {
            assert!(
                !s.glb.contains("mushroom"),
                "a mushroom survived the audit: {}",
                s.glb
            );
        }
        let roots = spec
            .scatter
            .iter()
            .filter(|s| s.glb == PH_ROOT_CLUSTER_GLB || s.glb == PH_ROOT_CLUSTER2_GLB)
            .count();
        assert!(roots >= 30, "the root clusters took the slots ({roots})");
    }

    /// The LOOKS audit, pinned: the stylised grass tufts
    /// (KayKit kk_grass1/2, the undergrowth set's ur_grass) are
    /// retired from the dark forest — the scanned PH_GRASS strip
    /// and the grass-2 meadow do their job now.

    #[test]
    fn the_dark_forest_has_no_stylised_grass_tufts_left() {
        let spec = ForestFpsDarkSpec::default();
        for s in &spec.scatter {
            assert!(
                !s.glb.contains("kk_grass") && !s.glb.contains("ur_grass"),
                "a stylised tuft survived the audit: {}",
                s.glb
            );
        }
    }

    /// The meadow table, pinned: fields tile the play square,
    /// hub cores and path cores stay bare, the hub fringe stays
    /// knee-high (a walker is silhouetted, never hidden), the
    /// forest-near band carries the waist-high class, and the
    /// max-tier total stays in the measured budget band.
    #[test]
    fn the_meadow_covers_the_map_and_keeps_the_routes_readable() {
        let hubs = default_hubs();
        let fields = meadow_fields(&hubs, 1.0);
        assert!(fields.len() > 300, "the map is tiled ({})", fields.len());
        let spawn = [0.0f32, 102.0];
        let mut total = 0.0f32;
        for f in &fields {
            total += f.density * f.size[0] * f.size[1];
            let (cx, cz) = (f.center[0], f.center[2]);
            let d_hub = hubs
                .iter()
                .map(|h| (cx - h.pos[0]).hypot(cz - h.pos[1]))
                .fold(f32::INFINITY, f32::min);
            let d_path = hubs
                .iter()
                .map(|h| dist_point_segment(cx, cz, spawn, h.pos))
                .fold(f32::INFINITY, f32::min);
            assert!(d_hub >= 12.0, "no roots in a hub clearing ({cx},{cz})");
            assert!(d_path >= 5.0, "no roots on a dirt route ({cx},{cz})");
            if d_hub < 20.0 {
                assert!(
                    f.height[1] <= 0.62,
                    "hub fringe stays knee-high ({cx},{cz})"
                );
            }
            assert_eq!(f.mix, 0.30, "the night two-tint mix is declared");
        }
        assert!(
            (50_000.0..=200_000.0).contains(&total),
            "max-tier meadow total in budget: {total:.0} blades"
        );
        // The waist-high class exists in the forest-near band.
        assert!(
            fields.iter().any(|f| f.height[1] >= 1.0),
            "some field carries the 0.55–1.05 m class"
        );
        // A built doc carries the fields, thinned by the tier.
        let mut g = game();
        g.build_doc();
        assert_eq!(g.doc.grass.len(), fields.len());
        g.set_quality_hints(0.3, 1.0);
        g.build_doc();
        let thin: f32 = g.doc.grass.iter().map(|f| f.density * 100.0).sum();
        assert!(thin < total * 0.3, "the safe tier thins the meadow");
    }

    /// The ROLL chip: drawn above the FIRE button in the
    /// shared style, and a press on it (not a tap — the press
    /// itself) fires the roll without claiming the stick
    /// under it.
    #[test]
    fn the_roll_chip_is_drawn_and_pressable() {
        let mut g = playing();
        let list = g.hud(390, 844, false);
        assert!(
            list.texts.iter().any(|t| t.text == "ROLL"),
            "the chip is drawn, labelled ROLL"
        );
        let rr = roll_rect(390.0, 844.0);
        let (cx, cy) = (rr[0] + rr[2] * 0.5, rr[1] + rr[3] * 0.5);
        g.touch_ev(ev(9, PointerPhase::Begin, cx, cy), 390.0, 844.0, 1.0);
        assert!(g.roll_t > 0.0, "the press fires the roll");
        assert!(g.finger_id.is_none(), "the press never became the stick");
        g.touch_ev(ev(9, PointerPhase::End, cx, cy), 390.0, 844.0, 1.1);
    }
}
