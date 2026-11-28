//! Sky Vista: a walkable vista stage in the MMO-like north-star
//! world — a lone traveller on a cliff path above a golden-hour
//! valley, built from Saka's concept key art (2026-11-26): the
//! cliff path and the figure, the warm-lit town in the green
//! valley, the stone arch bridge over the river, pine forests and
//! layered hazy mountains, floating islands with waterfalls
//! pouring off their edges, and a broken sky of rock shards.
//!
//! Not a game: one stage, no combat, no quests, no goal beyond
//! walking the view — spawn on the cliff, walk the stone stair
//! down, cross the town and the bridge, end on the vista terrace.
//! The movement, collision and camera are the shared part
//! [`crate::game_core::platform3d`] (the obby's part); the look
//! fields the garden demo fields (atmosphere sky, env-map IBL,
//! warm LUT, cascaded PCSS shadows) at golden hour. The stage's
//! `goal` sits out of reach on purpose: reaching the terrace is
//! the kit's own caption, never a finish — the walk never ends.
//!
//! Assets: the FK cast body (owned Synty stock, working-tree
//! only), Poly Haven CC0 models via the garden demo's set
//! (fir, rocks, moss, shrub), KayKit CC0 trees, and code-built
//! geometry (town, bridge, islands, shards). Everything is
//! declared from the first frame (first-occurrence rule).

use std::cell::Cell;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::anim_mixer::AnimMixer;
use crate::flow::{FlowPhase, GameFlow};
use crate::game_core::fx::{AmbientEmitter, AmbientEmitters, FxPool, FxSpec, KindSpec};
use crate::game_core::platform3d::{
    Balance, CameraRig, CharParams, Input as PlatformInput, Platform, Platformer, Stage,
};
use crate::game_core::stick;
use crate::game_core::swarm::Rng;
use crate::game_core::{declare_models, declare_walkers, tick_frame, Core, Kit};
use crate::hop_beat::{glb_prop, glb_ready, light, prop};
use crate::input::{PointerEvent, PointerPhase};
use crate::scene::{DrawList, TextAlign, TextFace, TextQuad};
use crate::strokes::PointBlend;
use crate::world_doc::{WorldCamera, WorldDoc, WorldProp, WorldWalker};

/// The `genre` of this kit's world file (and the `game.id` default).
pub const GAME_ID: &str = "sky_vista";

/// True for a world file whose `genre` is this kit's.
pub fn is_sky_vista_dump(json: &str) -> bool {
    serde_json::from_str::<Value>(json)
        .ok()
        .and_then(|v| {
            v.get("genre")
                .and_then(|g| g.as_str())
                .map(|s| s == GAME_ID)
        })
        .unwrap_or(false)
}

// ---------------------------------------------------------------- assets ----

const FIR_GLB: &str = "assets/models/garden_demo/fir_tree_01.glb";
const ISLAND_TREE_GLB: &str = "assets/models/garden_demo/island_tree_02.glb";
const SHRUB_GLB: &str = "assets/models/garden_demo/shrub_01.glb";
const MOSS_GLB: &str = "assets/models/garden_demo/moss_01.glb";
const ROCK1_GLB: &str = "assets/models/garden_demo/rock_moss_set_01.glb";
const ROCK2_GLB: &str = "assets/models/garden_demo/rock_moss_set_02.glb";
const BOULDER_GLB: &str = "assets/models/garden_demo/boulder_01.glb";
const ROCKFACE_GLB: &str = "assets/models/garden_demo/rock_face_01.glb";
const STUMP_GLB: &str = "assets/models/garden_demo/tree_stump_01.glb";

/// The garden demo's painted sunset equirect, reused as this
/// stage's env map (the same golden hour, the same strip).
const ENV_TEX: &str = "assets/textures/garden_demo/env_sunset.png";

/// Every GLB the scene may show, declared from the first frame.
const MODELS: &[&str] = &[
    FIR_GLB,
    ISLAND_TREE_GLB,
    SHRUB_GLB,
    MOSS_GLB,
    ROCK1_GLB,
    ROCK2_GLB,
    BOULDER_GLB,
    ROCKFACE_GLB,
    STUMP_GLB,
];

// ------------------------------------------------------------------ spec ----

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SkyVistaSpec {
    pub id: String,
    pub title: String,
    /// Seed for the deterministic scatter (pines, moss, shards).
    pub seed: u32,
    /// The platform3d feel table (the obby's, with a wider camera).
    pub balance: Balance,
    /// The FK cast body (a file stem under `assets/models/synty_cast`).
    pub body: String,
    pub run_speed: f32,
    pub jump_speed: f32,
    pub gravity_scale: f32,
    /// Music and sound cues for the page. Passed through; the stage is silent.
    pub audio: Option<Value>,
}

impl Default for SkyVistaSpec {
    fn default() -> Self {
        Self {
            id: GAME_ID.into(),
            title: "Sky Vista".into(),
            seed: 20261126,
            balance: Balance {
                cam_dist: 8.8,
                cam_height: 3.1,
                cam_look_height: 1.4,
                cam_look_ahead: 1.4,
                ..Balance::default()
            },
            body: "Peasant_M".into(),
            run_speed: 5.2,
            jump_speed: 8.8,
            gravity_scale: 1.0,
            audio: Some(json!({"enabled": false})),
        }
    }
}

impl SkyVistaSpec {
    pub fn from_value(v: &Value) -> Result<Self, String> {
        let spec: Self =
            serde_json::from_value(v.clone()).map_err(|e| format!("sky_vista spec: {e}"))?;
        spec.validate()?;
        Ok(spec)
    }

    pub fn validate(&self) -> Result<(), String> {
        self.balance.validate("sky_vista balance")?;
        if self.body.is_empty() {
            return Err("sky_vista: the cast body stem is empty".into());
        }
        self.params().validate("sky_vista traveller")?;
        Ok(())
    }

    pub fn params(&self) -> CharParams {
        CharParams {
            run_speed: self.run_speed,
            jump_speed: self.jump_speed,
            gravity_scale: self.gravity_scale,
        }
    }

    fn body_glb(&self) -> String {
        format!("assets/models/synty_cast/{}.glb", self.body)
    }
}

// ----------------------------------------------------------------- stage ----

/// The spawn: the cliff plateau's south edge, facing the valley
/// (-Z, yaw pi in the walkers' convention).
pub const SPAWN: [f32; 3] = [0.0, 25.5, 37.0];
pub const SPAWN_YAW: f32 = std::f32::consts::PI;
/// The vista terrace point: the walk's end (the kit's caption,
/// never the part's finish).
pub const VISTA: [f32; 3] = [0.0, 1.5, -134.0];

fn plat(cx: f32, cy: f32, cz: f32, sx: f32, sy: f32, sz: f32) -> Platform {
    Platform {
        center: [cx, cy, cz],
        size: [sx, sy, sz],
        one_way: false,
        motion: None,
    }
}

/// The stone stair's i-th step: (centre x, top height, centre z).
fn step(i: usize) -> (f32, f32, f32) {
    let top = 25.5 - 1.8 * (i as f32 + 1.0);
    let z = 25.0 - 4.8 * i as f32;
    let x = 3.2 * (0.5 * i as f32).sin();
    (x, top, z)
}

/// The one stage: plateau, stair, apron, valley floors, the river
/// bed, the bridge staircase, the terrace. Boxes touch but never
/// overlap, so the AABB resolution stays unambiguous.
pub fn vista_stage() -> Stage {
    let mut platforms = vec![
        // The cliff plateau.
        plat(0.0, 24.75, 34.0, 18.0, 1.5, 16.0),
    ];
    for i in 0..12 {
        let (x, top, z) = step(i);
        platforms.push(plat(x, top - 0.6, z, 11.0, 1.2, 5.4));
    }
    platforms.extend([
        // The apron at the stair's foot.
        plat(0.0, 0.95, -40.5, 34.0, 1.9, 23.0),
        // The valley floor, north of the river.
        plat(0.0, -0.5, -81.0, 200.0, 1.0, 58.0),
        // The river bed (a soft hazard: climb either bank to retry).
        plat(0.0, -1.4, -115.0, 200.0, 1.0, 10.0),
        // The bridge staircase, north side (rises of 0.8).
        plat(0.0, 0.05, -111.1, 6.0, 1.5, 2.2),
        plat(0.0, 0.85, -113.0, 6.0, 1.5, 1.6),
        // The bridge deck.
        plat(0.0, 2.15, -115.0, 6.0, 0.5, 2.4),
        // The bridge staircase, south side.
        plat(0.0, 0.85, -117.0, 6.0, 1.5, 1.6),
        plat(0.0, 0.05, -118.9, 6.0, 1.5, 2.2),
        // The valley floor, south of the river.
        plat(0.0, -0.5, -140.0, 200.0, 1.0, 40.0),
        // The vista terrace and its step.
        plat(0.0, 0.35, -126.0, 8.0, 0.7, 2.4),
        plat(0.0, 0.75, -133.1, 16.0, 1.5, 11.8),
    ]);
    let (x5, top5, z5) = step(5);
    Stage {
        platforms,
        checkpoints: vec![
            [x5, top5, z5],
            [0.0, 1.9, -44.0],
            [0.0, 0.0, -84.0],
            [0.0, 0.0, -123.0],
        ],
        touch_radius: 2.2,
        // Out of reach on purpose: the walk never finishes.
        goal: [0.0, 500.0, -134.0],
        spawn: SPAWN,
        kill_y: -6.0,
        fly_ceiling: None,
    }
}

/// The route the walkability test walks, waypoint by waypoint.
pub fn route_path() -> Vec<[f32; 3]> {
    let mut path = vec![SPAWN];
    for i in 0..12 {
        let (x, top, z) = step(i);
        path.push([x, top, z]);
    }
    path.extend([
        [0.0, 1.9, -42.0],
        [0.0, 0.0, -62.0],
        [0.0, 0.0, -84.0],
        [0.0, 0.0, -104.0],
        [0.0, 0.8, -111.1],
        [0.0, 1.6, -113.0],
        [0.0, 2.4, -115.0],
        [0.0, 1.6, -117.0],
        [0.0, 0.8, -118.9],
        [0.0, 0.0, -123.0],
        [0.0, 0.7, -126.0],
        VISTA,
    ]);
    path
}

// -------------------------------------------------------------------- fx ----

const FALL_KIND: usize = 0;
const MIST_KIND: usize = 1;

/// The floating islands: (centre, radius, cloud-bank height).
/// Shared by the picture and the fx emitters so the two never
/// drift apart.
pub const ISLANDS: [([f32; 3], f32, f32); 4] = [
    ([-52.0, 54.0, -98.0], 13.0, 26.0),
    ([40.0, 64.0, -124.0], 16.0, 34.0),
    ([-12.0, 78.0, -158.0], 11.0, 46.0),
    ([74.0, 50.0, -66.0], 9.0, 24.0),
];

/// Where an island's waterfall leaves its edge: the lip point and
/// the horizontal direction, aimed at the valley heart.
fn fall_lip(c: [f32; 3], r: f32) -> ([f32; 3], [f32; 2]) {
    let heart = [0.0, -90.0];
    let dx = heart[0] - c[0];
    let dz = heart[1] - c[2];
    let l = (dx * dx + dz * dz).sqrt().max(1.0);
    let dir = [dx / l, dz / l];
    (
        [c[0] + dir[0] * r * 0.8, c[1], c[2] + dir[1] * r * 0.8],
        dir,
    )
}

fn vista_fx_spec() -> FxSpec {
    let mut fall = KindSpec {
        name: "fall_spray".into(),
        drag: 0.05,
        gravity: 7.5,
        color: [225, 238, 244],
        sizes: [0.5, 0.8, 0.6],
        alphas: [150, 120, 30],
        ..KindSpec::default()
    };
    fall.blend = PointBlend::Alpha;
    fall.floor = -10.0;
    let mut mist = KindSpec {
        name: "cloud_mist".into(),
        drag: 0.3,
        gravity: -0.05,
        color: [240, 238, 234],
        sizes: [2.2, 3.6, 2.6],
        alphas: [36, 52, 20],
        ..KindSpec::default()
    };
    mist.blend = PointBlend::Alpha;
    mist.floor = -10.0;
    FxSpec {
        atlases: vec![],
        kinds: vec![fall, mist],
        cap: [220, 520, 980],
    }
}

fn vista_emitters() -> Vec<AmbientEmitter> {
    let mut v = Vec::new();
    for (c, r, cloud_y) in ISLANDS {
        let (lip, _dir) = fall_lip(c, r);
        v.push(AmbientEmitter {
            kind: FALL_KIND,
            area: [lip[0], lip[2], 0.4, 0.4],
            height: [c[1] - 0.3, c[1] + 0.3],
            every: 0.06,
            batch: 3,
            drift: [0.0, 0.0],
            speed: 0.1,
            up: -1.2,
            life: 2.6,
        });
        v.push(AmbientEmitter {
            kind: MIST_KIND,
            area: [lip[0], lip[2], 5.0, 3.0],
            height: [cloud_y, cloud_y + 1.5],
            every: 0.4,
            batch: 2,
            drift: [0.6, 0.1],
            speed: 0.4,
            up: 0.05,
            life: 6.0,
        });
    }
    v
}

// ------------------------------------------------------------------- run ----

pub struct SkyVista {
    spec: SkyVistaSpec,
    core: Core,
    flow: GameFlow,
    doc: WorldDoc,
    stage: Stage,
    body: Platformer,
    rig: CameraRig,
    mixer: AnimMixer,
    fx: FxPool,
    emitters: AmbientEmitters,
    cam_eye: [f32; 3],
    cam_target: [f32; 3],
    /// Title-screen clock (the vista camera's slow drift).
    t: f32,
    /// Seconds of "VISTA POINT" caption left.
    vista_t: f32,
    /// Standing on the terrace now (edge detection for the caption).
    at_vista: bool,
    /// Landing squash timer (seconds left).
    squash_t: f32,
    /// Landing one-shot timer + clip name ("land" / "hard_land").
    land_t: f32,
    land_clip: &'static str,
    // Controls: keys come screen-shaped (x right, y down).
    keys: (f32, f32),
    key_jump: bool,
    walk_jump: bool,
    /// A jump press edge waiting for the next step.
    jump_press: bool,
    finger_id: Option<u32>,
    finger: Option<(f32, f32)>,
    base: (f32, f32),
    jump_id: Option<u32>,
    jump_touch: bool,
    /// Camera-orbit drag (right half): the only in-play way the
    /// camera yaw moves — the rig never turns itself (the obby's
    /// slice-1.1 lesson: a self-turning rig bends every held
    /// stick into a spiral and makes the player sick).
    orbit_id: Option<u32>,
    orbit_last: (f32, f32),
    size: Cell<(f32, f32)>,
    lang_ja: bool,
    /// The active tier's sky-props knob (hakoniwa S3's opt-in,
    /// the S1 pattern): 1.4 is the max tier's full set, and the
    /// default before the page installs any tier.
    hint_atmo: f32,
}

impl std::fmt::Debug for SkyVista {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SkyVista")
            .field("id", &self.spec.id)
            .field("phase", &self.flow.phase.name())
            .field("pos", &self.body.pos)
            .finish_non_exhaustive()
    }
}

impl SkyVista {
    pub fn new(spec: SkyVistaSpec) -> Self {
        let stage = vista_stage();
        let mut flow = GameFlow::new(spec.id.clone());
        flow.title = spec.title.clone();
        flow.tagline = String::new();
        let mut fx = FxPool::new(vista_fx_spec(), spec.seed ^ 0xfa11);
        fx.set_tier(2);
        let mut emitters = AmbientEmitters::new(vista_emitters(), spec.seed ^ 0x5eed);
        // First-occurrence rule: the falls are already falling and
        // the cloud banks already breathing on the first frame.
        emitters.prime(&mut fx, 9.0);
        let body = Platformer::new(&stage, SPAWN_YAW);
        let rig = CameraRig::new(SPAWN_YAW);
        let mut g = Self {
            spec,
            core: Core::default(),
            flow,
            doc: WorldDoc::default(),
            stage,
            body,
            rig,
            mixer: AnimMixer::new(),
            fx,
            emitters,
            cam_eye: [7.5, 31.5, 50.5],
            cam_target: [-3.0, 27.0, -30.0],
            t: 0.0,
            vista_t: 0.0,
            at_vista: false,
            squash_t: 0.0,
            land_t: 0.0,
            land_clip: "land",
            keys: (0.0, 0.0),
            key_jump: false,
            walk_jump: false,
            jump_press: false,
            finger_id: None,
            finger: None,
            base: (0.0, 0.0),
            jump_id: None,
            jump_touch: false,
            orbit_id: None,
            orbit_last: (0.0, 0.0),
            size: Cell::new((390.0, 844.0)),
            lang_ja: false,
            hint_atmo: 1.4,
        };
        g.core.stats.alive = true;
        g.build_doc();
        g
    }

    pub fn from_json(json: &str) -> Result<Self, String> {
        let value: Value =
            serde_json::from_str(json).map_err(|e| format!("sky_vista dump: {e}"))?;
        let spec = match value.get("game") {
            Some(g) => SkyVistaSpec::from_value(g)?,
            None => SkyVistaSpec::default(),
        };
        let mut g = Self::new(spec);
        if let Some(best) = value.get("best").and_then(|v| v.as_u64()) {
            g.flow.best_score = best as u32;
        }
        Ok(g)
    }

    /// The world file this spec ships as (the baked fixture is exactly this).
    pub fn world_value(&self) -> Value {
        let game: Value =
            serde_json::from_str(&serde_json::to_string(&self.spec).unwrap_or_default())
                .unwrap_or_default();
        json!({"version": 1, "genre": GAME_ID, "game": game,
        // The tier override rides in the world value itself, not
        // just the baked file, so a rebake can never drop it (the
        // S1 pattern, hardened): because Tier::apply overwrites
        // unconditionally, safe's bloom_scale is pinned to 1.0 —
        // the builtin 0.0 there would switch the authored
        // golden-hour bloom off entirely. Max needs no pin: the
        // builtin max IS the picture this stage authors by hand
        // (SSAO, TAA, 3 cascades, PCSS, softness 2.0), and the
        // lower tiers are the way down the stage never had.
        "quality_tiers": {"tiers": {
            "safe": {"bloom_scale": 1.0}
        }}})
    }

    pub fn set_quality_hints(&mut self, atmo: f32, particles: f32) {
        self.hint_atmo = atmo;
        self.fx.set_scale(particles);
    }

    /// Scatter density for the active tier: the full set is the
    /// max tier's (`atmo` 1.4), and lower tiers keep a prefix of
    /// the dressing stream under a fixed hash order
    /// (`dress_rank`), so a thinner valley is the same valley
    /// with pieces missing — never a different one (the garden's
    /// rule). The set itself — path, town, bridge, islands,
    /// mountains — is the stage and never thins.
    fn density(&self) -> f32 {
        (self.hint_atmo / 1.4).clamp(0.2, 1.0)
    }

    // ---- flow

    pub fn confirm(&mut self) {
        match self.flow.phase {
            FlowPhase::Title => {
                self.body = Platformer::new(&self.stage, SPAWN_YAW);
                self.rig = CameraRig::new(SPAWN_YAW);
                self.rig.snap(&self.body);
                self.release_controls();
                self.core = Core::default();
                self.core.stats.alive = true;
                self.flow.enter_play();
            }
            FlowPhase::Pause => self.flow.resume(),
            FlowPhase::Play | FlowPhase::Result => {}
        }
    }

    pub fn show_title(&mut self) {
        self.flow.show_title();
        self.core.stats.alive = true;
        self.release_controls();
    }

    pub fn pause(&mut self) {
        if self.flow.phase == FlowPhase::Play {
            self.flow.pause();
            self.release_controls();
        }
    }

    fn release_controls(&mut self) {
        self.finger_id = None;
        self.finger = None;
        self.jump_id = None;
        self.jump_touch = false;
        self.orbit_id = None;
        self.jump_press = false;
    }

    // ---- sim

    fn current_input(&mut self) -> PlatformInput {
        let (w, h) = self.size.get();
        let s = hud_scale(w, h);
        let (sx, sy) = match self.finger {
            Some(f) => stick::analog(self.base, f, 56.0 * s, 0.12),
            None => {
                let (x, y) = self.keys;
                let l = x.hypot(y);
                if l > 1.0 {
                    (x / l, y / l)
                } else {
                    (x, y)
                }
            }
        };
        // Camera-relative: screen up is the camera's forward.
        let yaw = self.rig.yaw;
        let (sin, cos) = (yaw.sin(), yaw.cos());
        let (rx, fz) = (sx, -sy);
        let wish = [rx * -cos + fz * sin, rx * sin + fz * cos];
        let input = PlatformInput {
            wish,
            jump_pressed: self.jump_press,
            jump_held: self.jump_touch || self.key_jump || self.walk_jump,
            action_held: false,
        };
        self.jump_press = false;
        input
    }

    fn step_sim(&mut self, dt: f32) {
        self.advance_fx(dt);
        let input = self.current_input();
        let params = self.spec.params();
        let ev = self
            .body
            .step(&self.stage, &params, &[], &self.spec.balance, &input, dt);
        if ev.fell_out {
            // The body teleported to the checkpoint: cut the
            // camera with it instead of gliding across the stage.
            self.rig.snap(&self.body);
        }
        if ev.landed && ev.land_speed > 5.0 {
            self.squash_t = 0.18;
        }
        if ev.landed {
            if ev.land_speed > 11.0 {
                self.land_clip = "hard_land";
                self.land_t = 0.55;
            } else if ev.land_speed > 3.5 {
                self.land_clip = "land";
                self.land_t = 0.35;
            }
        }
        self.squash_t = (self.squash_t - dt).max(0.0);
        self.land_t = (self.land_t - dt).max(0.0);
        // The terrace: the walk's end. A caption, never a finish.
        let dx = self.body.pos[0] - VISTA[0];
        let dz = self.body.pos[2] - VISTA[2];
        let here = dx.hypot(dz) < 3.0 && (self.body.pos[1] - VISTA[1]).abs() < 1.6;
        if here && !self.at_vista {
            self.vista_t = 4.5;
        }
        self.at_vista = here;
        self.vista_t = (self.vista_t - dt).max(0.0);
        // Animation: the clip follows the body (cast v4 names).
        let speed = (self.body.vel[0].powi(2) + self.body.vel[2].powi(2)).sqrt();
        let clip = if !self.body.grounded {
            if self.body.vel[1] < -1.0 {
                "fall"
            } else {
                "jump"
            }
        } else if self.land_t > 0.0 {
            self.land_clip
        } else if speed > 3.2 {
            "run"
        } else if speed > 0.3 {
            "walk"
        } else {
            "idle"
        };
        self.mixer.cross_fade_to(clip, 0.12);
        self.mixer.update(dt);
    }

    fn advance_fx(&mut self, dt: f32) {
        self.emitters.step(&mut self.fx, dt);
        self.fx.step(dt);
    }

    fn attract_sim(&mut self, dt: f32) {
        self.t += dt;
        self.advance_fx(dt);
        self.mixer.cross_fade_to("idle", 0.2);
        self.mixer.update(dt);
        // The concept shot, held: behind and above the traveller,
        // looking over the shoulder down the valley — town centre
        // frame, islands above, shards in the sky. A slow vertical
        // sweep (a ~90 s breath) rolls the frame between the
        // valley framing and the sky framing, so a title screen
        // shows both halves of the concept in turn.
        let drift = (self.t * 0.05).sin() * 1.4;
        let sweep = (self.t * 0.07).sin() * 11.0;
        self.cam_eye = [7.5 + drift, 31.5, 50.5];
        self.cam_target = [-3.0, 23.5 + sweep, -30.0];
    }

    fn follow_sim(&mut self, dt: f32) {
        if self.flow.phase == FlowPhase::Play {
            let (eye, target) = self.rig.update(&self.body, dt, &self.spec.balance);
            self.cam_eye = eye;
            self.cam_target = target;
        }
    }

    // ---- input

    fn stick_radius(&self, w: f32, h: f32) -> f32 {
        56.0 * hud_scale(w, h)
    }

    pub fn touch_ev(&mut self, ev: PointerEvent, w: u32, h: u32) {
        let (w, h) = (w.max(1) as f32, h.max(1) as f32);
        self.size.set((w, h));
        let s = hud_scale(w, h);
        match ev.phase {
            PointerPhase::Begin => {
                if self.flow.phase != FlowPhase::Play {
                    return;
                }
                let (jc, jr) = jump_layout(w, h);
                if (ev.x - jc.0).hypot(ev.y - jc.1) <= jr + 14.0 * s && self.jump_id.is_none() {
                    self.jump_id = Some(ev.id);
                    self.jump_touch = true;
                    self.jump_press = true;
                    return;
                }
                // Any other right-half press is a camera-orbit
                // drag: the player re-aims by hand.
                if ev.x >= w * 0.5 && self.orbit_id.is_none() {
                    self.orbit_id = Some(ev.id);
                    self.orbit_last = (ev.x, ev.y);
                    return;
                }
                if ev.x < w * 0.5 && self.finger_id.is_none() {
                    self.finger_id = Some(ev.id);
                    self.finger = Some((ev.x, ev.y));
                    let rad = self.stick_radius(w, h);
                    self.base = stick::land(ev.x, ev.y, rad, 4.0 * s, w, h);
                }
            }
            PointerPhase::Move => {
                if self.finger_id == Some(ev.id) {
                    self.finger = Some((ev.x, ev.y));
                    let rad = self.stick_radius(w, h);
                    self.base = stick::follow(self.base, (ev.x, ev.y), rad);
                }
                if self.orbit_id == Some(ev.id) {
                    // Drag right = look right (the dark FPS camera
                    // stick's direction).
                    let dx = ev.x - self.orbit_last.0;
                    self.orbit_last = (ev.x, ev.y);
                    self.rig.orbit(-dx * self.spec.balance.cam_orbit_rate);
                }
            }
            PointerPhase::End | PointerPhase::Cancel => {
                if self.finger_id == Some(ev.id) {
                    self.finger_id = None;
                    self.finger = None;
                }
                if self.jump_id == Some(ev.id) {
                    self.jump_id = None;
                    self.jump_touch = false;
                }
                if self.orbit_id == Some(ev.id) {
                    self.orbit_id = None;
                }
            }
        }
    }
}

impl SkyVista {
    // ---- picture

    fn build_doc(&mut self) {
        let mut doc = WorldDoc {
            version: 1,
            genre: Some(GAME_ID.into()),
            half: 300.0,
            ground: Some(false),
            contact_blobs: Some(false),
            // Golden hour, the garden demo's fielding carried to a
            // walking stage: atmosphere sky, the sunset env strip
            // for IBL, warm LUT, and fog as aerial perspective —
            // the range is tuned to the vista (the layered
            // mountains sit 200-330 m out), not to a garden.
            // Hakoniwa S3: G1's atmosphere-blend fog is on (the
            // blend runs toward the sky's own atmosphere colour,
            // with the height weight pooling the haze in the low
            // valley), retuned a touch tighter than the legacy
            // 60-420 m line it replaces, and the river runs clear
            // (G2) over its gravel bed.
            sky: Some([246, 188, 134, 255]),
            sky_atmosphere: Some(true),
            hemi_sky: Some([0.46, 0.35, 0.42]),
            hemi_ground: Some([0.30, 0.24, 0.16]),
            fog_start: Some(80.0),
            fog_end: Some(380.0),
            fog_atmosphere: Some(true),
            fog_height: Some(0.16),
            water_clear: Some(true),
            water_fade: Some(0.5),
            env_map: Some(ENV_TEX.into()),
            ibl: Some(0.40),
            exposure: Some(1.12),
            tonemap: Some(true),
            lut: Some("warm".into()),
            lut_strength: Some(0.70),
            bloom: Some(0.34),
            bloom_threshold: Some(0.72),
            vignette: Some(0.28),
            fxaa: Some(false),
            ssao: Some(3.0),
            taa: Some(true),
            shadow_cascades: Some(3),
            shadow_pcss: Some(true),
            shadow_softness: Some(2.0),
            motion_blur: Some(0.0),
            ..WorldDoc::default()
        };
        build_scene(&mut doc, self.spec.seed, self.density());
        // Falls + mist: declared + refilled every frame.
        self.fx.write_doc(&mut doc);
        // The traveller: one walker, every frame (constant mesh key).
        let path = self.spec.body_glb();
        let sq = if self.squash_t > 0.0 {
            let f = self.squash_t / 0.18;
            [1.0 + 0.13 * f, 1.0 - 0.22 * f, 1.0 + 0.13 * f]
        } else {
            [1.0, 1.0, 1.0]
        };
        let mut w = WorldWalker {
            id: "walker:hero".into(),
            name: self.spec.body.clone(),
            position: self.body.pos,
            yaw: self.body.facing,
            gltf: glb_ready(&path).then(|| path.clone()),
            scale: Some(sq),
            ..WorldWalker::default()
        };
        self.mixer.apply(&mut w);
        w.anim_blend = 1.0;
        doc.walkers.push(w);
        declare_walkers(&mut doc, &[path.as_str()]);
        declare_models(&mut doc, MODELS);
        doc.cameras.push(WorldCamera {
            id: "camera:main".into(),
            kind: "camera".into(),
            name: "vista".into(),
            position: self.cam_eye,
            target: self.cam_target,
            fov: 55.0,
            roll: 0.0,
        });
        // Slot 0 is the sun: low in the west ahead, so the vista
        // view looks into the light (the concept's god-ray side).
        doc.lights.push(light(
            0,
            "sun",
            [-55.0, 34.0, -95.0],
            [0.48, -0.29, 0.83],
            [1.0, 0.68, 0.40],
            1.7,
            500.0,
            true,
        ));
        // Slot 1: the town's warm heart. Slot 2: the bridge
        // lanterns. Slot 3: the vista terrace lanterns.
        doc.lights.push(light(
            1,
            "town",
            [0.0, 3.6, -84.0],
            [0.0, -1.0, 0.0],
            [1.0, 0.62, 0.30],
            1.8,
            30.0,
            false,
        ));
        doc.lights.push(light(
            2,
            "bridge",
            [0.0, 4.4, -115.0],
            [0.0, -1.0, 0.0],
            [1.0, 0.66, 0.34],
            1.6,
            13.0,
            false,
        ));
        doc.lights.push(light(
            3,
            "terrace",
            [0.0, 3.8, -132.0],
            [0.0, -1.0, 0.0],
            [1.0, 0.66, 0.34],
            1.5,
            12.0,
            false,
        ));
        self.doc = doc;
    }

    // ---- what the page reads

    pub fn state_value(&self) -> Value {
        json!({
            "phase": self.flow.phase.name(),
            "pos": self.body.pos,
            "cam_yaw": self.rig.yaw,
            "cam_eye": self.cam_eye,
            "falls": self.body.falls,
            "time": self.body.time,
            "checkpoint": self.body.checkpoint,
            "at_vista": self.at_vista,
            "sparks": self.fx.len(),
            "result": Value::Null,
        })
    }
}

// ------------------------------------------------------------- the scene ----

#[allow(clippy::too_many_arguments)]
fn solid<'a>(
    doc: &'a mut WorldDoc,
    id: &str,
    model: &str,
    pos: [f32; 3],
    scale: [f32; 3],
    color: [u32; 3],
    rough: f32,
) -> &'a mut WorldProp {
    doc.props
        .push(prop(id, model, id, pos, scale, color, 0.0, rough, 0.0));
    doc.props.last_mut().unwrap()
}

/// The borrowed garden foliage whose cards carry real alpha (the
/// fir, the island tree, the shrub): these opt into alpha-tested
/// shadows, the garden's own treatment for its leaf cards, so a
/// pine throws a leaf-shaped shadow instead of a card-shaped one
/// (the S6 wire carries the flag to the compiled GLB mesh).
fn foliage_shadow_alpha(path: &str) -> bool {
    matches!(path, FIR_GLB | ISLAND_TREE_GLB | SHRUB_GLB)
}

/// A GLB prop when the file is mounted; a quiet primitive stand-in
/// of the same footprint when it is not (CI, clean checkouts), so
/// the scene's shape — and its prop count — never depends on the
/// machine.
fn glb_or(
    doc: &mut WorldDoc,
    id: &str,
    path: &str,
    pos: [f32; 3],
    scale: [f32; 3],
    tint: [u32; 3],
    fallback: [f32; 3],
) {
    if glb_ready(path) {
        let mut p = glb_prop(id, path, id, pos, scale, tint, 0.0, None);
        p.roughness = 0.9;
        p.shadow_alpha = foliage_shadow_alpha(path);
        doc.props.push(p);
    } else {
        solid(doc, id, "box", pos, fallback, tint, 0.95);
    }
}

fn yaw_last(doc: &mut WorldDoc, yaw: f32) {
    if let Some(p) = doc.props.last_mut() {
        p.yaw = yaw;
    }
}

fn build_scene(doc: &mut WorldDoc, seed: u32, density: f32) {
    let stage = vista_stage();
    build_path(doc, &stage);
    build_cliff(doc);
    build_town(doc);
    build_bridge(doc);
    let mut rng = Rng::new(seed);
    build_forest(doc, &mut rng, density);
    build_islands(doc, &mut rng);
    build_shards(doc, &mut rng);
    build_mountains(doc);
}

/// The collision boxes, drawn: stone slabs for the path, meadow
/// and gravel for the wide floors.
fn build_path(doc: &mut WorldDoc, stage: &Stage) {
    let stone = [148, 140, 128];
    let stone_top = [174, 164, 148];
    for (i, p) in stage.platforms.iter().enumerate() {
        let c = p.center;
        let top = p.top(c);
        match i {
            // The wide floors: one meadow / gravel sheet each.
            14 | 21 => {
                solid(
                    doc,
                    &format!("floor-{i}"),
                    "box",
                    [c[0], top - 0.07, c[2]],
                    [p.size[0], 0.14, p.size[2]],
                    [108, 156, 86],
                    1.0,
                );
            }
            15 => {
                solid(
                    doc,
                    "riverbed",
                    "box",
                    [c[0], top - 0.07, c[2]],
                    [p.size[0], 0.14, p.size[2] + 0.4],
                    [118, 114, 106],
                    1.0,
                );
            }
            // Path slabs: a stone body with a lighter top plate.
            _ => {
                let body_color = if i == 0 { [128, 118, 104] } else { stone };
                solid(
                    doc,
                    &format!("slab-{i}"),
                    "box",
                    c,
                    [p.size[0] + 0.5, p.size[1], p.size[2] + 0.5],
                    body_color,
                    0.97,
                );
                let top_color = if i == 0 { [104, 150, 84] } else { stone_top };
                solid(
                    doc,
                    &format!("slab-{i}-top"),
                    "box",
                    [c[0], top - 0.06, c[2]],
                    [p.size[0] + 0.66, 0.12, p.size[2] + 0.66],
                    top_color,
                    0.95,
                );
            }
        }
    }
    // The river itself: the water material on a long flat sheet.
    doc.props.push(prop(
        "river",
        "water",
        "river",
        [0.0, -0.45, -115.0],
        [200.0, 1.0, 9.6],
        [58, 102, 112],
        0.0,
        0.10,
        0.0,
    ));
    // Dirt path strips on the valley floor (the walked line).
    solid(
        doc,
        "dirt-n",
        "box",
        [0.0, 0.03, -78.0],
        [3.6, 0.06, 56.0],
        [176, 156, 118],
        1.0,
    );
    solid(
        doc,
        "dirt-s",
        "box",
        [0.0, 0.03, -123.0],
        [3.6, 0.06, 6.5],
        [176, 156, 118],
        1.0,
    );
    // The vista terrace's gold disc (the obby's goal language).
    let disc = solid(
        doc,
        "vista-disc",
        "cylinder",
        [VISTA[0], VISTA[1] + 0.05, VISTA[2]],
        [2.6, 0.09, 2.6],
        [255, 205, 110],
        0.4,
    );
    disc.emissive = Some(0.5);
    disc.emissive_color = Some([1.0, 0.75, 0.35]);
}

/// The rock mass the cliff path hangs on.
fn build_cliff(doc: &mut WorldDoc) {
    // Rock faces hug the plateau's flanks BELOW the rim (the
    // rock_face GLB is ~5 m wide native; scale ~2.5-3 makes a
    // 12-15 m face). Nothing may sit in the title sightline:
    // the camera looks north from behind the spawn.
    glb_or(
        doc,
        "cliff-main",
        ROCKFACE_GLB,
        [-9.0, 17.8, 24.0],
        [2.4, 2.4, 2.4],
        [148, 136, 124],
        [6.0, 9.0, 5.0],
    );
    yaw_last(doc, 0.4);
    glb_or(
        doc,
        "cliff-west",
        ROCKFACE_GLB,
        [-13.5, 15.8, 36.0],
        [3.0, 3.0, 3.0],
        [140, 129, 118],
        [7.0, 10.0, 6.0],
    );
    yaw_last(doc, 2.1);
    glb_or(
        doc,
        "cliff-east",
        ROCKFACE_GLB,
        [13.5, 16.0, 33.0],
        [2.6, 2.6, 2.6],
        [146, 134, 122],
        [6.5, 9.0, 5.5],
    );
    yaw_last(doc, 4.0);
    // A boulder on the plateau top, framing the spawn view's
    // right edge (kept small and off the walked line).
    glb_or(
        doc,
        "plateau-rock",
        BOULDER_GLB,
        [7.8, 25.5, 40.5],
        [2.2, 2.2, 2.2],
        [146, 134, 122],
        [2.8, 2.2, 2.8],
    );
    yaw_last(doc, 1.3);
    // The cliff base: big faces stacked under the slab so the
    // plateau reads as a cliff from the valley, not a raft.
    for (k, (x, y, z, s)) in [
        (0.0f32, 2.0f32, 30.0f32, 4.6f32),
        (-8.0, 0.0, 38.0, 4.0),
        (8.0, 1.0, 26.0, 3.6),
    ]
    .into_iter()
    .enumerate()
    {
        glb_or(
            doc,
            &format!("cliff-base-{k}"),
            ROCKFACE_GLB,
            [x, y, z],
            [s, s, s],
            [142, 131, 120],
            [9.0, 13.0, 8.0],
        );
        yaw_last(doc, 0.9 + k as f32 * 1.9);
    }
    // Buttress rocks under the stair's lower steps (the moss
    // sets are ~8 m wide native; near-native scale).
    for (k, i) in [3usize, 6, 9].iter().enumerate() {
        let (x, top, z) = step(*i);
        glb_or(
            doc,
            &format!("buttress-{k}"),
            if k % 2 == 0 { ROCK1_GLB } else { ROCK2_GLB },
            [x, top - 2.2, z + 1.0],
            [1.15, 1.15, 1.15],
            [138, 128, 116],
            [4.0, 6.0, 4.0],
        );
        yaw_last(doc, 0.7 + k as f32 * 1.3);
    }
    // Plateau dressing: two framing firs, a stump, a rock.
    glb_or(
        doc,
        "plateau-fir-w",
        FIR_GLB,
        [-7.5, 25.5, 40.5],
        [1.1, 1.1, 1.1],
        [126, 140, 120],
        [1.6, 8.5, 1.6],
    );
    glb_or(
        doc,
        "plateau-fir-e",
        FIR_GLB,
        [8.8, 25.5, 36.0],
        [0.8, 0.8, 0.8],
        [130, 144, 122],
        [1.6, 8.5, 1.6],
    );
    glb_or(
        doc,
        "plateau-stump",
        STUMP_GLB,
        [-4.5, 25.5, 31.0],
        [1.0, 1.0, 1.0],
        [170, 160, 148],
        [0.9, 0.7, 0.9],
    );
    glb_or(
        doc,
        "apron-rock",
        ROCK2_GLB,
        [10.0, 1.9, -48.0],
        [1.15, 1.15, 1.15],
        [140, 132, 120],
        [2.2, 1.6, 2.2],
    );
}

/// A stone lantern (the garden's pattern, ground-based at `y`).
fn lantern(doc: &mut WorldDoc, id: &str, x: f32, y: f32, z: f32, lit: bool) {
    let stone = [128, 124, 114];
    let stone_d = [104, 100, 92];
    solid(
        doc,
        &format!("{id}-post"),
        "cylinder",
        [x, y + 0.45, z],
        [0.16, 0.9, 0.16],
        stone,
        0.97,
    );
    solid(
        doc,
        &format!("{id}-box"),
        "box",
        [x, y + 1.0, z],
        [0.4, 0.3, 0.4],
        stone,
        0.97,
    );
    let core = solid(
        doc,
        &format!("{id}-core"),
        "box",
        [x, y + 1.0, z],
        [0.28, 0.19, 0.28],
        [255, 196, 120],
        0.6,
    );
    if lit {
        core.emissive = Some(0.95);
        core.emissive_color = Some([1.0, 0.62, 0.26]);
    }
    let cap = solid(
        doc,
        &format!("{id}-cap"),
        "box",
        [x, y + 1.24, z],
        [0.3, 0.13, 0.3],
        stone_d,
        0.97,
    );
    cap.yaw = std::f32::consts::FRAC_PI_4;
}

/// One town house: plaster walls, a pitched roof, warm windows.
/// `quarter` turns the house 90 degrees (the ridge runs along x).
#[allow(clippy::too_many_arguments)]
fn house(
    doc: &mut WorldDoc,
    id: &str,
    x: f32,
    z: f32,
    w: f32,
    d: f32,
    wall_h: f32,
    wall: [u32; 3],
    roof: [u32; 3],
    quarter: bool,
) {
    let yaw = if quarter {
        std::f32::consts::FRAC_PI_2
    } else {
        0.0
    };
    // Local (lx, lz) -> world offset under the house yaw.
    let rot = |lx: f32, lz: f32| -> [f32; 2] {
        if quarter {
            [lz, -lx]
        } else {
            [lx, lz]
        }
    };
    macro_rules! put {
        ($pid:expr, $model:expr, $lx:expr, $ly:expr, $lz:expr, $scale:expr, $color:expr, $rough:expr, $pitch:expr $(,)?) => {{
            let [ox, oz] = rot($lx, $lz);
            let p = solid(
                doc,
                $pid,
                $model,
                [x + ox, $ly, z + oz],
                $scale,
                $color,
                $rough,
            );
            p.yaw = yaw;
            p.pitch = $pitch;
            p
        }};
    }
    put!(
        &format!("{id}-walls"),
        "box",
        0.0,
        wall_h / 2.0,
        0.0,
        [w, wall_h, d],
        wall,
        0.95,
        0.0,
    );
    put!(
        &format!("{id}-base"),
        "box",
        0.0,
        0.15,
        0.0,
        [w + 0.3, 0.3, d + 0.3],
        [146, 140, 130],
        0.97,
        0.0,
    );
    // Roof: two sloped slabs + a ridge (the garden house's shape).
    let roof_y = wall_h + 0.55;
    put!(
        &format!("{id}-roof-s"),
        "box",
        0.0,
        roof_y,
        d * 0.26,
        [w + 0.7, 0.12, d * 0.62],
        roof,
        0.92,
        0.60,
    );
    put!(
        &format!("{id}-roof-n"),
        "box",
        0.0,
        roof_y,
        -d * 0.26,
        [w + 0.7, 0.12, d * 0.62],
        roof,
        0.92,
        -0.60,
    );
    put!(
        &format!("{id}-ridge"),
        "box",
        0.0,
        wall_h + 1.02,
        0.0,
        [w + 0.75, 0.13, 0.3],
        roof,
        0.92,
        0.0,
    );
    // The door (dark) and the warm windows (emissive): the town's
    // golden-hour signature.
    put!(
        &format!("{id}-door"),
        "box",
        0.0,
        0.75,
        d / 2.0 + 0.04,
        [0.8, 1.5, 0.07],
        [74, 58, 44],
        0.9,
        0.0,
    );
    for (k, lx) in [-w * 0.27, w * 0.27].iter().enumerate() {
        for (j, side) in [1.0f32, -1.0].iter().enumerate() {
            let win = put!(
                &format!("{id}-win-{k}-{j}"),
                "box",
                *lx,
                1.45,
                side * (d / 2.0 + 0.04),
                [0.62, 0.8, 0.07],
                [255, 196, 120],
                0.6,
                0.0,
            );
            win.emissive = Some(0.9);
            win.emissive_color = Some([1.0, 0.66, 0.30]);
        }
    }
    // Chimney.
    put!(
        &format!("{id}-chimney"),
        "box",
        w * 0.28,
        wall_h + 1.15,
        0.0,
        [0.42, 0.9, 0.42],
        [150, 142, 132],
        0.97,
        0.0,
    );
}

/// The town: a dozen houses around the square the path crosses,
/// a stone tower, the plaza, lanterns.
fn build_town(doc: &mut WorldDoc) {
    let plaster = [232, 222, 200];
    let timber = [214, 196, 168];
    let cream = [226, 206, 178];
    let roof_red = [122, 76, 58];
    let roof_slate = [70, 76, 88];
    let roof_brown = [96, 74, 58];
    // (x, z, w, d, wall_h, wall, roof, quarter)
    type HouseRow = (f32, f32, f32, f32, f32, [u32; 3], [u32; 3], bool);
    let houses: [HouseRow; 12] = [
        (-12.0, -76.0, 4.6, 3.8, 2.5, plaster, roof_red, false),
        (12.0, -78.0, 5.2, 4.2, 2.8, timber, roof_slate, false),
        (-16.0, -88.0, 4.2, 3.6, 2.4, cream, roof_brown, true),
        (15.0, -90.0, 4.8, 4.0, 2.6, plaster, roof_brown, true),
        (-11.0, -97.0, 5.0, 4.0, 2.7, timber, roof_red, false),
        (11.0, -100.0, 4.4, 3.8, 2.5, cream, roof_slate, false),
        (-24.0, -82.0, 5.4, 4.4, 2.9, plaster, roof_slate, true),
        (27.0, -82.0, 4.6, 3.8, 2.5, timber, roof_brown, true),
        (-26.0, -95.0, 4.8, 4.0, 2.6, cream, roof_red, false),
        (26.0, -97.0, 5.2, 4.2, 2.8, plaster, roof_red, false),
        (-20.0, -70.0, 4.2, 3.6, 2.4, timber, roof_slate, false),
        (21.0, -71.0, 4.4, 3.8, 2.5, cream, roof_brown, false),
    ];
    for (i, (x, z, w, d, h, wall, roof, q)) in houses.iter().enumerate() {
        house(
            doc,
            &format!("house-{i}"),
            *x,
            *z,
            *w,
            *d,
            *h,
            *wall,
            *roof,
            *q,
        );
    }
    // The watch tower at the square's south-east corner.
    let (tx, tz) = (23.0, -93.0);
    solid(
        doc,
        "tower-shaft",
        "box",
        [tx, 3.5, tz],
        [3.0, 7.0, 3.0],
        [150, 144, 134],
        0.97,
    );
    let twin = solid(
        doc,
        "tower-window",
        "box",
        [tx, 5.6, tz + 1.53],
        [0.7, 1.0, 0.07],
        [255, 196, 120],
        0.6,
    );
    twin.emissive = Some(0.95);
    twin.emissive_color = Some([1.0, 0.66, 0.30]);
    let tcap = solid(
        doc,
        "tower-cap",
        "box",
        [tx, 7.35, tz],
        [3.9, 0.5, 3.9],
        [70, 76, 88],
        0.92,
    );
    tcap.yaw = std::f32::consts::FRAC_PI_4;
    solid(
        doc,
        "tower-spire",
        "box",
        [tx, 8.1, tz],
        [1.1, 1.1, 1.1],
        [70, 76, 88],
        0.92,
    );
    // The plaza: a stone disc + the well.
    solid(
        doc,
        "plaza",
        "cylinder",
        [0.0, 0.05, -84.0],
        [7.0, 0.1, 7.0],
        [158, 150, 138],
        0.97,
    );
    solid(
        doc,
        "well",
        "cylinder",
        [2.6, 0.45, -82.0],
        [1.1, 0.9, 1.1],
        [140, 134, 124],
        0.97,
    );
    lantern(doc, "lantern-plaza-w", -3.4, 0.0, -84.0, true);
    lantern(doc, "lantern-plaza-e", 3.4, 0.0, -84.0, true);
    lantern(doc, "lantern-spawn", 2.8, 25.5, 34.0, true);
}

/// The stone arch bridge over the river. The walked surface is
/// the collision staircase (its slabs are drawn by `build_path`);
/// this adds what makes it read as a bridge: stepped parapets,
/// side beams, piers and a dark arch mouth so the opening reads
/// from the town and the terrace.
fn build_bridge(doc: &mut WorldDoc) {
    let stone_d = [116, 110, 100];
    solid(
        doc,
        "bridge-abut-n",
        "box",
        [0.0, 0.1, -109.1],
        [5.6, 1.1, 1.4],
        stone_d,
        0.97,
    );
    solid(
        doc,
        "bridge-abut-s",
        "box",
        [0.0, 0.1, -120.9],
        [5.6, 1.1, 1.4],
        stone_d,
        0.97,
    );
    // Stepped parapets riding the staircase: (top, centre z, span).
    for (k, (top, z, span)) in [
        (0.8f32, -111.1f32, 2.2f32),
        (1.6, -113.0, 1.6),
        (2.4, -115.0, 2.4),
        (1.6, -117.0, 1.6),
        (0.8, -118.9, 2.2),
    ]
    .into_iter()
    .enumerate()
    {
        for side in [-2.95_f32, 2.95] {
            let tag = if side < 0.0 { "w" } else { "e" };
            solid(
                doc,
                &format!("bridge-parapet-{k}-{tag}"),
                "box",
                [side, top + 0.3, z],
                [0.3, 0.6, span + 0.3],
                stone_d,
                0.97,
            );
        }
    }
    // End posts where the parapets meet the banks.
    for (k, z) in [(0usize, -109.9f32), (1, -120.1)] {
        for side in [-2.95_f32, 2.95] {
            let tag = if side < 0.0 { "w" } else { "e" };
            solid(
                doc,
                &format!("bridge-endpost-{k}-{tag}"),
                "box",
                [side, 0.55, z],
                [0.36, 1.1, 0.36],
                stone_d,
                0.97,
            );
        }
    }
    // The arch facade: side beams under the deck line, piers, and
    // the dark mouth between them (the river runs through it).
    for side in [-2.95_f32, 2.95] {
        let tag = if side < 0.0 { "w" } else { "e" };
        solid(
            doc,
            &format!("bridge-beam-{tag}"),
            "box",
            [side, 1.05, -115.0],
            [0.35, 1.5, 11.4],
            stone_d,
            0.97,
        );
        solid(
            doc,
            &format!("bridge-pier-{tag}"),
            "box",
            [side * 0.64, 0.6, -115.0],
            [0.9, 3.0, 1.4],
            stone_d,
            0.97,
        );
    }
    solid(
        doc,
        "bridge-arch-mouth",
        "box",
        [0.0, 0.5, -115.0],
        [3.0, 2.6, 0.5],
        [42, 40, 38],
        1.0,
    );
    lantern(doc, "lantern-bridge-n", 2.9, 0.8, -110.6, true);
    lantern(doc, "lantern-bridge-s", -2.9, 0.8, -119.4, true);
    lantern(doc, "lantern-vista-w", -3.2, 1.5, -131.0, true);
    lantern(doc, "lantern-vista-e", 3.2, 1.5, -131.0, true);
}

/// Stable rank of the `i`-th dressing item (the garden's rule):
/// tier thinning keeps a prefix under this fixed hash order, so
/// a thinner forest is the same forest with pieces missing —
/// never a different one. The RNG stream is drawn in full
/// either way, so placements never move with the tier.
fn dress_rank(i: usize) -> f32 {
    let r = (i as u32).wrapping_mul(0x9E37_79B1);
    ((r >> 9) & 0x7FFF) as f32 / 32768.0
}

/// The pine forest: seeded fir scatter over the valley floor,
/// kept clear of the walked corridor, the town, the river and
/// the terrace; KayKit trees dress the near ground. The scatter
/// (pines, shrubs, moss) is the stage's dressing: the quality
/// tier thins it by `density`, and nothing else in the scene
/// ever scales.
fn build_forest(doc: &mut WorldDoc, rng: &mut Rng, density: f32) {
    // The dressing stream: one index per placed item across the
    // three scatters, in placement order.
    let mut stream = 0usize;
    let clear = |x: f32, z: f32| {
        // The walked corridor.
        if x.abs() < 9.0 && (-56.0..42.0).contains(&z) {
            return false;
        }
        // The town + plaza.
        if (-32.0..32.0).contains(&x) && (-106.0..-66.0).contains(&z) {
            return false;
        }
        // The river + bridge corridor.
        if (-122.0..-108.0).contains(&z) {
            return false;
        }
        // The terrace.
        if x.abs() < 11.0 && (-141.0..-123.0).contains(&z) {
            return false;
        }
        true
    };
    let mut placed = 0usize;
    let mut guard = 0usize;
    while placed < 70 && guard < 900 {
        guard += 1;
        let x = rng.range(-96.0, 96.0);
        let z = rng.range(-158.0, -48.0);
        if !clear(x, z) {
            continue;
        }
        let s = rng.range(0.9, 1.5);
        let g = rng.range(0.0, 1.0);
        let tint = [
            (116.0 + 30.0 * g) as u32,
            (134.0 + 26.0 * g) as u32,
            (108.0 + 22.0 * g) as u32,
        ];
        let yaw = rng.range(0.0, std::f32::consts::TAU);
        if dress_rank(stream) < density {
            glb_or(
                doc,
                &format!("pine-{placed}"),
                FIR_GLB,
                [x, 0.0, z],
                [s, s, s],
                tint,
                [1.6, 8.5, 1.6],
            );
            yaw_last(doc, yaw);
        }
        stream += 1;
        placed += 1;
    }
    // Shrubs + moss patches in the near field.
    for i in 0..10 {
        let x = rng.range(-60.0, 60.0);
        let z = rng.range(-140.0, -52.0);
        if !clear(x, z) {
            continue;
        }
        let s = rng.range(1.0, 1.8);
        let yaw = rng.range(0.0, std::f32::consts::TAU);
        if dress_rank(stream) < density {
            glb_or(
                doc,
                &format!("shrub-{i}"),
                SHRUB_GLB,
                [x, 0.0, z],
                [s, s, s],
                [170, 190, 140],
                [2.6, 1.0, 2.6],
            );
            yaw_last(doc, yaw);
        }
        stream += 1;
    }
    for i in 0..12 {
        let x = rng.range(-80.0, 80.0);
        let z = rng.range(-155.0, -50.0);
        if !clear(x, z) {
            continue;
        }
        let s = rng.range(3.0, 6.5);
        let yaw = rng.range(0.0, std::f32::consts::TAU);
        if dress_rank(stream) < density {
            glb_or(
                doc,
                &format!("moss-{i}"),
                MOSS_GLB,
                [x, 0.03, z],
                [s, s, s],
                [150, 172, 126],
                [3.0, 0.1, 3.0],
            );
            yaw_last(doc, yaw);
        }
        stream += 1;
    }
}

/// The floating islands: grass top, rock underside, pines, and a
/// waterfall sheet pouring off the valley-facing edge into a
/// cloud bank (the fx emitters in `vista_emitters` add the spray
/// and the breathing mist at the same lip points).
fn build_islands(doc: &mut WorldDoc, rng: &mut Rng) {
    for (idx, (c, r, cloud_y)) in ISLANDS.iter().enumerate() {
        let (c, r, cloud_y) = (*c, *r, *cloud_y);
        let id = format!("island-{idx}");
        solid(
            doc,
            &format!("{id}-top"),
            "cylinder",
            c,
            [r * 2.0, 1.4, r * 2.0],
            [92, 138, 72],
            1.0,
        );
        solid(
            doc,
            &format!("{id}-rim"),
            "cylinder",
            [c[0], c[1] - 1.2, c[2]],
            [r * 1.84, 2.0, r * 1.84],
            [110, 100, 88],
            0.97,
        );
        // The tapered rock underside: four shrinking slabs.
        for (k, (w, h)) in [(1.5f32, 3.0f32), (1.05, 4.0), (0.5, 5.0), (0.28, 4.0)]
            .into_iter()
            .enumerate()
        {
            let y = c[1] - 2.2 - h / 2.0 - [0.0, 3.0, 7.0, 10.5][k];
            let slab = solid(
                doc,
                &format!("{id}-under-{k}"),
                "box",
                [c[0], y, c[2]],
                [r * w, h, r * w],
                [104 - k as u32 * 7, 95 - k as u32 * 6, 84 - k as u32 * 5],
                0.97,
            );
            slab.yaw = 0.5 + (idx + k) as f32 * 0.7;
        }
        glb_or(
            doc,
            &format!("{id}-rock"),
            ROCKFACE_GLB,
            [c[0] + r * 0.3, c[1] - 3.5, c[2]],
            [r * 0.13, r * 0.13, r * 0.13],
            [136, 126, 114],
            [r * 0.5, r * 0.6, r * 0.5],
        );
        yaw_last(doc, 1.1 + idx as f32);
        // Pines on top.
        let n = 3 + (idx % 3);
        for k in 0..n {
            let a = rng.range(0.0, std::f32::consts::TAU);
            let d = rng.range(0.15, 0.55) * r;
            let s = rng.range(0.6, 0.95);
            glb_or(
                doc,
                &format!("{id}-pine-{k}"),
                if idx == 1 && k == 0 {
                    ISLAND_TREE_GLB
                } else {
                    FIR_GLB
                },
                [c[0] + a.cos() * d, c[1] + 0.7, c[2] + a.sin() * d],
                [s, s, s],
                [128, 142, 120],
                [1.6, 8.5, 1.6],
            );
            yaw_last(doc, rng.range(0.0, std::f32::consts::TAU));
        }
        // The waterfall: two pale sheets off the lip.
        let (lip, dir) = fall_lip(c, r);
        let top = c[1] + 0.3;
        let h = top - cloud_y;
        let yaw = dir[0].atan2(dir[1]);
        let sheet = solid(
            doc,
            &format!("{id}-fall"),
            "box",
            [lip[0], (top + cloud_y) / 2.0, lip[2]],
            [2.4, h, 0.12],
            [208, 228, 238],
            0.15,
        );
        sheet.yaw = yaw;
        sheet.emissive = Some(0.10);
        sheet.emissive_color = Some([0.85, 0.92, 1.0]);
        let sheet2 = solid(
            doc,
            &format!("{id}-fall-b"),
            "box",
            [
                lip[0] + dir[0] * 0.4,
                (top + cloud_y) / 2.0,
                lip[2] + dir[1] * 0.4,
            ],
            [1.5, h, 0.12],
            [224, 240, 246],
            0.12,
        );
        sheet2.yaw = yaw;
        sheet2.emissive = Some(0.16);
        sheet2.emissive_color = Some([0.88, 0.94, 1.0]);
        // The cloud bank the fall pours into.
        let bx = lip[0] + dir[0] * 2.5;
        let bz = lip[2] + dir[1] * 2.5;
        for (k, (ox, oy, oz, sx, sy, sz)) in [
            (0.0f32, 0.0f32, 0.0f32, 10.0f32, 1.6f32, 5.5f32),
            (-3.0, 0.3, 1.5, 6.5, 1.2, 4.0),
            (2.0, -0.3, -2.0, 13.0, 1.9, 7.5),
        ]
        .into_iter()
        .enumerate()
        {
            solid(
                doc,
                &format!("{id}-cloud-{k}"),
                "sphere",
                [bx + ox, cloud_y + oy, bz + oz],
                [sx, sy, sz],
                [243, 238, 232],
                1.0,
            );
        }
    }
}

/// The broken sky: a cluster of rock shards hanging overhead,
/// backlit by the low sun.
fn build_shards(doc: &mut WorldDoc, rng: &mut Rng) {
    // Scales are in rock_face units (~5 m native): the far
    // cluster reads 12-22 m across, the near trio 6-9 m.
    let shards: [([f32; 3], f32); 15] = [
        ([-90.0, 118.0, -190.0], 3.4),
        ([-40.0, 128.0, -210.0], 4.2),
        ([15.0, 122.0, -180.0], 3.0),
        ([60.0, 132.0, -205.0], 3.8),
        ([105.0, 112.0, -175.0], 2.7),
        ([-120.0, 105.0, -150.0], 3.0),
        ([130.0, 124.0, -150.0], 3.4),
        ([-70.0, 138.0, -230.0], 4.2),
        ([35.0, 142.0, -240.0], 3.8),
        ([90.0, 100.0, -120.0], 2.3),
        ([-15.0, 108.0, -165.0], 2.7),
        ([-135.0, 126.0, -205.0], 3.4),
        ([-28.0, 74.0, -96.0], 1.4),
        ([24.0, 82.0, -120.0], 1.7),
        ([52.0, 68.0, -88.0], 1.2),
    ];
    for (i, (pos, s)) in shards.iter().enumerate() {
        let path = if i % 3 == 2 {
            BOULDER_GLB
        } else {
            ROCKFACE_GLB
        };
        glb_or(
            doc,
            &format!("shard-{i}"),
            path,
            *pos,
            [*s, *s, *s],
            [168, 160, 152],
            [*s, *s * 0.8, *s],
        );
        if let Some(p) = doc.props.last_mut() {
            p.yaw = rng.range(0.0, std::f32::consts::TAU);
            p.pitch = rng.range(-0.5, 0.5);
            p.roll = rng.range(-0.6, 0.6);
        }
    }
}

/// The layered far mountains: three arcs of craggy silhouettes,
/// paler with distance — the fog does the layering.
fn build_mountains(doc: &mut WorldDoc) {
    // Distant land first: flat shore aprons under everything
    // beyond the walked valley, so the ridges sit on land and
    // never hang over the sky void. Their tops (-0.2) stay
    // below every walked floor (0) and clear of the river gap.
    let shore = [108, 122, 102];
    for (id, c, s) in [
        ("shore-n", [0.0, -1.2, -212.0], [620.0, 2.0, 150.0]),
        ("shore-e", [190.0, -1.2, -60.0], [220.0, 2.0, 300.0]),
        ("shore-w", [-190.0, -1.2, -60.0], [220.0, 2.0, 300.0]),
        ("shore-s", [0.0, -1.2, 130.0], [620.0, 2.0, 130.0]),
    ] {
        solid(doc, id, "box", c, s, shore, 1.0);
    }
    // The peaks are matte cones, not rock models: a textured
    // rock face reads as a floating plate at 200 m, while a
    // desaturated cone + fog + a paler tint per arc reads as a
    // hazy ridge — the concept's layered mountains. Each row:
    // (x or z, radius, height); cones are sunk 6 m into the
    // shore so their bases never float.
    type ConeArc = (&'static str, f32, &'static [(f32, f32, f32)], [u32; 3]);
    let arcs: [ConeArc; 4] = [
        (
            "near",
            -215.0,
            &[
                (-190.0, 34.0, 24.0),
                (-140.0, 40.0, 29.0),
                (-95.0, 30.0, 21.0),
                (-45.0, 38.0, 27.0),
                (0.0, 33.0, 23.0),
                (50.0, 41.0, 30.0),
                (100.0, 31.0, 22.0),
                (145.0, 39.0, 28.0),
                (195.0, 35.0, 25.0),
            ],
            [124, 134, 156],
        ),
        (
            "far",
            -285.0,
            &[
                (-170.0, 44.0, 34.0),
                (-105.0, 48.0, 38.0),
                (-40.0, 38.0, 29.0),
                (30.0, 46.0, 36.0),
                (95.0, 40.0, 31.0),
                (165.0, 45.0, 35.0),
            ],
            [163, 173, 196],
        ),
        (
            "back",
            150.0,
            &[
                (-150.0, 36.0, 25.0),
                (-60.0, 40.0, 29.0),
                (40.0, 33.0, 23.0),
                (140.0, 38.0, 27.0),
            ],
            [138, 148, 170],
        ),
        (
            "side",
            -80.0,
            &[
                (-245.0, 38.0, 27.0),
                (245.0, 40.0, 29.0),
                (-245.0, 34.0, 24.0),
                (245.0, 36.0, 26.0),
            ],
            [140, 150, 172],
        ),
    ];
    for (name, line, peaks, tint) in arcs {
        for (i, (v, r, h)) in peaks.iter().enumerate() {
            // For the side arc the pair value is an x; the
            // peaks march down -z in pairs.
            let (x, zz) = if name == "side" {
                (*v, line - (i / 2) as f32 * 70.0)
            } else {
                (*v, line)
            };
            solid(
                doc,
                &format!("mount-{name}-{i}"),
                "cone",
                [x, h / 2.0 - 6.0, zz],
                [r * 2.0, *h, r * 2.0],
                tint,
                1.0,
            );
        }
    }
}

// ------------------------------------------------------------------ HUD ----

impl SkyVista {
    pub fn hud(&self, w: u32, h: u32, _menu: bool) -> DrawList {
        let (w, h) = (w.max(1) as f32, h.max(1) as f32);
        self.size.set((w, h));
        let s = hud_scale(w, h);
        let mut list = DrawList::default();
        match self.flow.phase {
            FlowPhase::Title => {
                list.texts.push(
                    TextQuad::new("SKY VISTA", w * 0.5, h * 0.16, 44.0 * s, UI_INK)
                        .aligned(TextAlign::Center)
                        .with_face(TextFace::Display),
                );
                list.texts.push(
                    TextQuad::new(
                        "A WALK IN THE BROKEN SKY",
                        w * 0.5,
                        h * 0.16 + 52.0 * s,
                        16.0 * s,
                        UI_ACCENT,
                    )
                    .aligned(TextAlign::Center)
                    .with_face(TextFace::Display),
                );
                list.texts.push(
                    TextQuad::new(
                        "TAP OR PRESS ENTER",
                        w * 0.5,
                        h - 120.0 * s,
                        15.0 * s,
                        UI_DIM,
                    )
                    .aligned(TextAlign::Center),
                );
            }
            FlowPhase::Play => {
                // The movement stick (the shared control language).
                let look = ui_stick_look();
                let rad = self.stick_radius(w, h);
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
                        let c = stick_rest(w, h);
                        stick::draw(&mut list, c, c, rad, s, false, &look);
                    }
                }
                // JUMP: the big disc, bottom right.
                let (jc, jr) = jump_layout(w, h);
                ui_disc(
                    &mut list,
                    jc,
                    jr,
                    s,
                    if self.jump_touch || self.key_jump {
                        UI_FILL_HI
                    } else {
                        UI_FILL
                    },
                    if self.jump_touch || self.key_jump {
                        UI_ACCENT
                    } else {
                        UI_EDGE
                    },
                );
                list.texts.push(
                    TextQuad::new("JUMP", jc.0, jc.1 - 10.0 * s, 19.0 * s, UI_INK)
                        .aligned(TextAlign::Center)
                        .with_face(TextFace::Display),
                );
                // The vista caption, on reaching the terrace.
                if self.vista_t > 0.0 {
                    list.texts.push(
                        TextQuad::new("VISTA POINT", w * 0.5, h * 0.2, 34.0 * s, UI_INK)
                            .aligned(TextAlign::Center)
                            .with_face(TextFace::Display),
                    );
                    list.texts.push(
                        TextQuad::new(
                            "THE VALLEY OF THE BROKEN SKY",
                            w * 0.5,
                            h * 0.2 + 42.0 * s,
                            14.0 * s,
                            UI_ACCENT,
                        )
                        .aligned(TextAlign::Center)
                        .with_face(TextFace::Display),
                    );
                }
                // One discreet caption, bottom centre (the garden's).
                list.texts.push(
                    TextQuad::new(
                        "SKY VISTA — KAGRA ENGINE DEMO",
                        w * 0.5,
                        h - 24.0 * s,
                        11.5 * s,
                        [232, 214, 188, 150],
                    )
                    .aligned(TextAlign::Center),
                );
            }
            FlowPhase::Pause => {
                list.texts.push(
                    TextQuad::new("PAUSED", w * 0.5, h * 0.4, 30.0 * s, UI_INK)
                        .aligned(TextAlign::Center)
                        .with_face(TextFace::Display),
                );
            }
            FlowPhase::Result => {}
        }
        list
    }
}

// ------------------------------------------------------------ UI kit ----

// The shared control language (the dark FPS / obby polish): translucent
// smoke fills, one hairline pale edge, off-white ink, one warm accent.
const UI_FILL: [u8; 4] = [15, 18, 23, 168];
const UI_FILL_HI: [u8; 4] = [34, 40, 48, 210];
const UI_EDGE: [u8; 4] = [228, 234, 240, 115];
const UI_INK: [u8; 4] = [238, 242, 246, 255];
const UI_DIM: [u8; 4] = [176, 186, 196, 255];
const UI_ACCENT: [u8; 4] = [255, 178, 92, 255];

fn ui_disc(list: &mut DrawList, c: (f32, f32), r: f32, s: f32, face: [u8; 4], ring: [u8; 4]) {
    stick::smooth_disc(list, c.0, c.1, r, face);
    stick::smooth_ring(list, c.0, c.1, r, 2.0 * s, ring);
}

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

/// The JUMP disc: bottom right, under the right thumb.
fn jump_layout(w: f32, h: f32) -> ((f32, f32), f32) {
    let s = hud_scale(w, h);
    ((w - 84.0 * s, h - 104.0 * s), 50.0 * s)
}

fn stick_rest(w: f32, h: f32) -> (f32, f32) {
    let s = hud_scale(w, h);
    (92.0 * s, h - 104.0 * s)
}

// ------------------------------------------------------------ the host ----

impl Kit for SkyVista {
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
    fn substeps(&self, _dt: f32) -> u32 {
        2
    }
    fn step(&mut self, dt: f32) {
        self.step_sim(dt);
    }
    fn attract(&mut self, dt: f32) {
        self.attract_sim(dt);
    }
    fn follow(&mut self, dt: f32) {
        self.follow_sim(dt);
    }
    fn rebuild(&mut self) {
        self.build_doc();
    }
}

impl crate::kit_host::KitHost for SkyVista {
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
        // The page-pause rule: while the flow sits in Pause the
        // kit reports "pause", whatever its own mode says.
        self.flow.phase.name()
    }
    fn playing(&self) -> bool {
        self.flow.phase == FlowPhase::Play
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
        SkyVista::confirm(self)
    }
    fn show_title(&mut self) {
        SkyVista::show_title(self)
    }
    fn pointer(&mut self, _x: f32, _y: f32, _width: u32, _height: u32) -> bool {
        false
    }
    fn on_key(&mut self, name: &str, down: bool) -> bool {
        match name {
            " " | "Space" => {
                if down && !self.key_jump {
                    self.jump_press = true;
                }
                self.key_jump = down;
                true
            }
            "Enter" | "NumpadEnter" if down => {
                self.confirm();
                true
            }
            _ => false,
        }
    }
    fn tick(&mut self, dt: f32) {
        tick_frame(self, dt);
    }
    fn hud(&self, width: u32, height: u32, menu: bool) -> DrawList {
        SkyVista::hud(self, width, height, menu)
    }
    fn walk(&mut self, lx: f32, lz: f32, jump: bool) {
        // Keys and the gamepad: +lz is up the screen.
        self.keys = (lx, -lz);
        if jump && !self.walk_jump {
            self.jump_press = true;
        }
        self.walk_jump = jump;
    }
    fn touch(&mut self, ev: PointerEvent, w: u32, h: u32, _t: f32) {
        self.touch_ev(ev, w, h);
    }
    fn uses_swipe(&self) -> bool {
        // The kit reads the pointer itself (stick + disc).
        true
    }
    fn save_json(&self) -> Option<String> {
        None
    }
    fn supports_quality_tiers(&self) -> bool {
        true
    }
    fn quality_hints(&mut self, atmo: f32, particles: f32) {
        self.set_quality_hints(atmo, particles);
    }
    fn set_lang(&mut self, lang: &str) {
        self.lang_ja = lang.eq_ignore_ascii_case("ja");
    }
    fn pause_run(&mut self) {
        self.pause();
    }
    fn resume_run(&mut self) {
        self.flow.resume();
    }
}

// ---------------------------------------------------------------- tests ----

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit_host::KitHost;

    const DT: f32 = 1.0 / 60.0;

    fn kit() -> SkyVista {
        SkyVista::new(SkyVistaSpec::default())
    }

    #[test]
    fn the_default_spec_is_valid_and_strict() {
        SkyVistaSpec::default().validate().unwrap();
        let mut v = kit().world_value()["game"].clone();
        v["bogus"] = json!(1);
        assert!(SkyVistaSpec::from_value(&v).is_err(), "unknown keys fail");
        let spec = SkyVistaSpec::default();
        assert_eq!(spec.body, "Peasant_M");
        let p = spec.params();
        assert_eq!(
            (p.run_speed, p.jump_speed, p.gravity_scale),
            (5.2, 8.8, 1.0)
        );
    }

    #[test]
    fn the_baked_fixture_is_the_default_world() {
        let want = kit().world_value();
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/sky_vista_world.json"
        );
        if std::env::var("KAGRA_BAKE").is_ok() {
            std::fs::write(path, serde_json::to_string_pretty(&want).unwrap() + "\n").unwrap();
        }
        let got: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap_or_default())
            .unwrap_or(Value::Null);
        assert_eq!(
            got, want,
            "run `KAGRA_BAKE=1 cargo test -p kagra-shared --lib sky_vista::` to refresh it"
        );
        assert!(is_sky_vista_dump(&got.to_string()));
        let loaded = crate::kit_host::load(&got.to_string()).unwrap().unwrap();
        assert_eq!(loaded.name(), GAME_ID, "the session finds this kit");
    }

    #[test]
    fn the_stage_is_sound_and_the_walk_never_finishes() {
        let stage = vista_stage();
        stage.validate("sky_vista stage").unwrap();
        assert_eq!(stage.spawn, SPAWN);
        assert!(
            stage.goal[1] > 100.0,
            "the goal sits out of reach: the walk never finishes"
        );
        // Boxes touch but never overlap (the AABB rule of the house).
        for (i, a) in stage.platforms.iter().enumerate() {
            for b in stage.platforms.iter().skip(i + 1) {
                let overlap = (0..3).all(|k| {
                    (a.center[k] - b.center[k]).abs() < (a.size[k] + b.size[k]) / 2.0 - 0.01
                });
                assert!(!overlap, "platforms {i} and a later one overlap");
            }
        }
    }

    #[test]
    fn title_confirm_starts_the_walk_and_the_scene_is_whole() {
        let mut g = kit();
        assert_eq!(g.flow.phase, FlowPhase::Title);
        // One walker, every frame (the constant mesh-key rule).
        assert_eq!(g.doc.walkers.len(), 1);
        // The concept's set pieces are all in the first frame.
        for needle in [
            "island-0-top",
            "island-3-fall",
            "shard-0",
            "mount-near-0",
            "house-0-walls",
            "bridge-beam-e",
            "river",
        ] {
            assert!(
                g.doc.props.iter().any(|p| p.name == needle),
                "the scene carries {needle} from frame one"
            );
        }
        assert!(g.doc.sky_atmosphere == Some(true));
        assert!(g.doc.env_map.is_some(), "the sunset strip feeds the IBL");
        // The falls are already falling (fx primed at boot).
        assert!(!g.fx.is_empty(), "fx primed: the falls fall from frame one");
        g.confirm();
        assert_eq!(g.flow.phase, FlowPhase::Play);
        for _ in 0..120 {
            g.tick(DT);
        }
        assert_eq!(g.doc.walkers.len(), 1);
        assert_eq!(g.phase_name(), "play");
    }

    #[test]
    fn the_pause_reports_pause() {
        let mut g = kit();
        g.confirm();
        g.pause_run();
        // The page-pause rule: the phase string follows the flow.
        assert_eq!(g.phase_name(), "pause");
        g.resume_run();
        assert_eq!(g.phase_name(), "play");
    }

    #[test]
    fn the_doc_fields_the_atmosphere_fog_and_the_clear_river() {
        // Hakoniwa S3: G1's atmosphere-blend fog (the garden's
        // height weight) retuned for the vista's 200-330 m
        // ridges, and G2's clear water over the gravel bed.
        let g = kit();
        let d = &g.doc;
        assert_eq!(d.fog_atmosphere, Some(true), "aerial-perspective fog");
        assert_eq!(d.fog_height, Some(0.16), "height fog layers the depth");
        assert_eq!(d.fog_start, Some(80.0));
        assert_eq!(d.fog_end, Some(380.0));
        assert_eq!(d.water_clear, Some(true), "clear-water river (G2)");
        assert_eq!(d.water_fade, Some(0.5), "half a metre to full depth");
    }

    #[test]
    fn foliage_props_carry_the_alpha_shadow_flag() {
        // The borrowed garden foliage opts into alpha-tested
        // shadows and nothing else in the scene does. In a clean
        // checkout the GLBs are not mounted, the scatter falls
        // back to primitives, and there is nothing to flag.
        let g = kit();
        let flagged: std::collections::BTreeSet<&str> = g
            .doc
            .props
            .iter()
            .filter(|p| p.shadow_alpha)
            .filter_map(|p| p.gltf.as_deref())
            .collect();
        if !glb_ready(FIR_GLB) {
            assert!(flagged.is_empty(), "no GLBs mounted, nothing to flag");
            return;
        }
        let want: std::collections::BTreeSet<&str> =
            [FIR_GLB, ISLAND_TREE_GLB, SHRUB_GLB].into_iter().collect();
        assert_eq!(flagged, want, "exactly the alpha foliage set is flagged");
        // Every flagged prop is one of those models, and every
        // placed prop of those models carries the flag. (The
        // disabled `prop:model-*` declaration slots are not
        // placements; the wire keys on enabled props.)
        for p in g.doc.props.iter().filter(|p| p.enabled && p.gltf.is_some()) {
            assert_eq!(
                p.shadow_alpha,
                foliage_shadow_alpha(p.gltf.as_deref().unwrap()),
                "{} flagged iff its model is foliage",
                p.id
            );
        }
    }

    /// The valley scatter's prop ids (the tier's dressing).
    /// (`prop()` prefixes every id with `prop:`.)
    fn dressing_ids(g: &SkyVista) -> std::collections::BTreeSet<String> {
        g.doc
            .props
            .iter()
            .filter(|p| {
                p.id.starts_with("prop:pine-")
                    || p.id.starts_with("prop:shrub-")
                    || p.id.starts_with("prop:moss-")
            })
            .map(|p| p.id.clone())
            .collect()
    }

    /// Everything that is not dressing and not an fx slot: the
    /// stage itself, which no tier may touch.
    fn set_ids(g: &SkyVista) -> std::collections::BTreeSet<String> {
        let dressing = dressing_ids(g);
        g.doc
            .props
            .iter()
            .map(|p| p.id.clone())
            .filter(|id| !dressing.contains(id) && !id.starts_with("prop:fx-"))
            .collect()
    }

    #[test]
    fn quality_hints_thin_the_dressing_and_never_the_set() {
        let mut g = kit();
        assert!(g.supports_quality_tiers());
        let full = dressing_ids(&g);
        let set = set_ids(&g);
        let pines = full
            .iter()
            .filter(|id| id.starts_with("prop:pine-"))
            .count();
        assert_eq!(pines, 70, "the full pine scatter at max");
        assert!(
            full.len() > 70,
            "shrubs and moss ride along: {}",
            full.len()
        );
        g.set_quality_hints(0.3, 0.4); // the safe tier's knobs
        g.build_doc();
        let safe = dressing_ids(&g);
        assert!(
            safe.len() < full.len() / 2,
            "safe keeps a fifth-ish of the dressing: {}/{}",
            safe.len(),
            full.len()
        );
        assert_eq!(set_ids(&g), set, "the set never thins");
        g.set_quality_hints(0.75, 0.75); // mid
        g.build_doc();
        let mid = dressing_ids(&g);
        assert!(safe.is_subset(&mid) && mid.is_subset(&full));
        assert!(mid.len() > safe.len() && mid.len() < full.len());
        assert_eq!(set_ids(&g), set, "the set never thins");
        g.set_quality_hints(1.4, 1.0); // back to max: the identical set
        g.build_doc();
        assert_eq!(dressing_ids(&g), full);
    }

    #[test]
    fn the_world_fixture_pins_the_vista_tiers() {
        let raw = include_str!("../tests/fixtures/sky_vista_world.json");
        let v: Value = serde_json::from_str(raw).unwrap();
        let over = v
            .get("quality_tiers")
            .expect("the fixture carries the tier override");
        let spec = crate::quality::QualitySpec::with_overrides(over).unwrap();
        // The one field the kit authors inside the tier's reach
        // is bloom (0.34, the golden-hour grade): no tier scales
        // it away, not even safe (the builtin's 0.0 there would
        // silently stomp the authored picture).
        for n in crate::quality::TIER_NAMES {
            assert_eq!(spec.tiers[n].bloom_scale, 1.0, "tier {n}");
        }
        // Max is the picture the stage authors by hand — the
        // full treatment — so the manual top tier changes
        // nothing the stage did not already ask for.
        let max = &spec.tiers["max"];
        assert_eq!(max.ssao, 4.0);
        assert!(max.taa && max.shadow_pcss);
        assert_eq!(max.shadow_cascades, 3);
        assert_eq!(max.shadow_softness, 2.0);
        // And the lower tiers are a real way down (the audit's
        // complaint was a ladder pinned at the top).
        let mid = &spec.tiers["mid"];
        assert_eq!(mid.ssao, 0.0);
        assert!(!mid.taa && !mid.shadow_pcss && mid.shadow_cascades == 1);
    }

    /// Walk the route at the part level: wish toward each
    /// waypoint, jump when the floor ahead runs out or the
    /// waypoint sits a step above. The stage must be walkable
    /// end to end by the baseline body with no ability.
    #[test]
    fn the_route_walks_from_the_cliff_to_the_terrace() {
        let spec = SkyVistaSpec::default();
        let stage = vista_stage();
        let params = spec.params();
        let path = route_path();
        let mut body = Platformer::new(&stage, SPAWN_YAW);
        let mut wp = 1usize;
        let mut steps = 0u32;
        let mut arrived = false;
        for _ in 0..60 * 300 {
            steps += 1;
            while wp < path.len() {
                let t = path[wp];
                let d = (t[0] - body.pos[0]).hypot(t[2] - body.pos[2]);
                if (d < 1.0 && (t[1] - body.pos[1]).abs() < 1.6)
                    || (t[1] < body.pos[1] - 1.6 && d < 4.0)
                {
                    wp += 1;
                } else {
                    break;
                }
            }
            if wp >= path.len() {
                arrived = true;
                break;
            }
            let target = path[wp];
            let dx = target[0] - body.pos[0];
            let dz = target[2] - body.pos[2];
            let dist = dx.hypot(dz);
            let wish = if dist > 0.05 {
                [dx / dist, dz / dist]
            } else {
                [0.0, 0.0]
            };
            // Is there floor a stride ahead, near the feet's level?
            let ahead = {
                let probe = [body.pos[0] + wish[0] * 0.95, body.pos[2] + wish[1] * 0.95];
                stage.platforms.iter().any(|p| {
                    (probe[0] - p.center[0]).abs() < p.size[0] * 0.5 + 0.1
                        && (probe[1] - p.center[2]).abs() < p.size[2] * 0.5 + 0.1
                        && (p.top(p.center) - body.pos[1]).abs() < 0.7
                })
            };
            let rise = target[1] - body.pos[1];
            let jump = body.grounded && (!ahead || (rise > 0.45 && dist < 2.6));
            let input = PlatformInput {
                wish,
                jump_pressed: jump,
                jump_held: jump,
                action_held: false,
            };
            body.step(&stage, &params, &[], &spec.balance, &input, DT);
        }
        assert!(
            arrived,
            "the route completes: wp {wp}/{} after {steps} steps, pos {:?}, falls {}",
            path.len(),
            body.pos,
            body.falls
        );
        assert!(
            body.falls <= 8,
            "the autopilot may slip, but not often (falls {})",
            body.falls
        );
    }
}
