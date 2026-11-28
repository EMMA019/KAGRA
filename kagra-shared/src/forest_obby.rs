//! Forest Obby: a cute obby-style 3D platformer (game #6).
//!
//! Run, jump and ride moving platforms through a brightened
//! Enchanted Forest, with a selectable roster from the owned
//! Synty Fantasy Kingdom cast — the Fairy flutters, the Jester
//! jumps high, the Princess floats, the Peasant is the baseline
//! every chunk is measured against. No enemies.
//!
//! The design memo is `~/workspace/obby-game-design.md`; Saka's
//! decisions govern. 2026-11-26: obby over TD for engine
//! breadth, no new purchases, owned FK cast + Enchanted Forest,
//! character select with data-declared abilities. 2026-11-27:
//! the stage structure is replaced by an **endless course** —
//! chunks cut from the three test stages' vocabulary, joined
//! forever, three falls end the run, the score is distance —
//! and Fairy flight becomes a **flutter glide** (an early lift
//! decaying into a gradual sink) because hold-to-rise was too
//! strong. The movement, collision, camera and flight live in
//! the shared part [`crate::game_core::platform3d`]; this kit
//! owns the chunks, the assembly, the look and the flow. The
//! stage flow of slice 1 stays in the spec as the chunk sources
//! (and its geometry tests), behind the endless flow.
//!
//! The rich pass (2026-11-27, after the endless build): the
//! flat pastel void becomes a place — the shared physical sky
//! under a high daytime sun, a Synty tree-line backdrop that
//! follows the run, floating islets and pad accents the
//! assembler grows beside every chunk (provably off the
//! route, the crystal discipline), G2 clear water for the sea
//! below, and a seat in the graphics tiers: lower tiers thin
//! the dressing by the prefix rule, never the course.

use std::cell::Cell;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::anim_mixer::AnimMixer;
use crate::flow::{FlowPhase, GameFlow};
use crate::game_core::platform3d::{
    Ability, Balance, CameraRig, CharParams, FlyParams, Motion, Platform, Platformer, Stage,
};
use crate::game_core::progress::{Better, Progress};
use crate::game_core::stick;
use crate::game_core::swarm::Rng;
use crate::game_core::{declare_walkers, tick_frame, Core, Kit};
use crate::hop_beat::{glb_prop, glb_ready, light, prop};
use crate::input::{PointerEvent, PointerPhase};
use crate::scene::{DrawList, Quad, TextAlign, TextFace, TextQuad};
use crate::world_doc::{WorldCamera, WorldDoc, WorldWalker};

/// The `genre` of this kit's world file (and the `game.id` default).
pub const GAME_ID: &str = "forest_obby";

/// True for a world file whose `genre` is this kit's.
pub fn is_forest_obby_dump(json: &str) -> bool {
    serde_json::from_str::<Value>(json)
        .ok()
        .and_then(|v| {
            v.get("genre")
                .and_then(|g| g.as_str())
                .map(|s| s == GAME_ID)
        })
        .unwrap_or(false)
}

const CAST_DIR: &str = "assets/models/synty_cast";
const EF_DIR: &str = "assets/models/forest_fps";

fn body_glb(body: &str) -> String {
    format!("{CAST_DIR}/{body}.glb")
}

// ----------------------------------------------------------------- spec ----

/// One roster entry. The movement numbers and abilities are data
/// (memo section 2.3): a future character is a new row here,
/// never code.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CharacterDef {
    pub id: String,
    /// The FK cast body (a file stem under `assets/models/synty_cast`).
    pub body: String,
    pub name: String,
    /// One HUD line on the title screen.
    pub blurb: String,
    pub run_speed: f32,
    pub jump_speed: f32,
    pub gravity_scale: f32,
    pub abilities: Vec<Ability>,
}

impl Default for CharacterDef {
    fn default() -> Self {
        Self {
            id: String::new(),
            body: String::new(),
            name: String::new(),
            blurb: String::new(),
            run_speed: 4.8,
            jump_speed: 8.6,
            gravity_scale: 1.0,
            abilities: Vec::new(),
        }
    }
}

impl CharacterDef {
    pub fn params(&self) -> CharParams {
        CharParams {
            run_speed: self.run_speed,
            jump_speed: self.jump_speed,
            gravity_scale: self.gravity_scale,
        }
    }
    pub fn has_fly(&self) -> bool {
        self.abilities.iter().any(|a| a.fly().is_some())
    }
}

/// One platform in a stage file. `kind`: `"static"`, `"moving"`
/// (needs `path`) or `"one_way"`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PlatformDef {
    pub kind: String,
    pub center: [f32; 3],
    pub size: [f32; 3],
    /// Moving platforms: the centres the box visits, ping-pong.
    pub path: Vec<[f32; 3]>,
    pub speed: f32,
    pub wait: f32,
}

impl Default for PlatformDef {
    fn default() -> Self {
        Self {
            kind: "static".into(),
            center: [0.0; 3],
            size: [3.0, 0.5, 3.0],
            path: Vec::new(),
            speed: 2.0,
            wait: 0.5,
        }
    }
}

impl PlatformDef {
    fn to_platform(&self) -> Result<Platform, String> {
        let (one_way, motion) = match self.kind.as_str() {
            "static" => (false, None),
            "one_way" => (true, None),
            "moving" => (
                false,
                Some(Motion {
                    points: self.path.clone(),
                    speed: self.speed,
                    wait: self.wait,
                }),
            ),
            other => return Err(format!("forest_obby: unknown platform kind {other:?}")),
        };
        Ok(Platform {
            center: self.center,
            size: self.size,
            one_way,
            motion,
        })
    }
}

/// One piece of Enchanted Forest dressing on a stage. Mostly
/// visual — but a hard model standing on a platform earns
/// collider boxes in the collision stage (see `decor_solids`:
/// the fallen tree Saka strafed through, 2026-11-28).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DecorDef {
    pub glb: String,
    pub pos: [f32; 3],
    pub scale: f32,
    pub yaw: f32,
}

impl Default for DecorDef {
    fn default() -> Self {
        Self {
            glb: String::new(),
            pos: [0.0; 3],
            scale: 1.0,
            yaw: 0.0,
        }
    }
}

/// One stage: platforms, checkpoints, a goal, dressing, and the
/// `path` of waypoints the baseline-clearable test walks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StageDef {
    pub name: String,
    /// Platform colour / its lighter top slab colour (RGB).
    pub theme: [u32; 3],
    pub accent: [u32; 3],
    pub spawn: [f32; 3],
    pub spawn_yaw: f32,
    pub kill_y: f32,
    pub fly_ceiling: Option<f32>,
    pub platforms: Vec<PlatformDef>,
    pub checkpoints: Vec<[f32; 3]>,
    /// Where each checkpoint's crystal stands, relative to the
    /// checkpoint: `[dx, dz, scale]`, parallel to `checkpoints`.
    /// The crystal model is a 3.5 m wide, 4.1 m tall cluster —
    /// rendered on the checkpoint point it walls off the route
    /// (Saka, device pass 2026-11-27), so every checkpoint must
    /// declare a spot beside the route; `to_stage` enforces it.
    pub crystal_offsets: Vec<[f32; 3]>,
    pub goal: [f32; 3],
    pub decor: Vec<DecorDef>,
    pub path: Vec<[f32; 3]>,
}

impl Default for StageDef {
    fn default() -> Self {
        Self {
            name: String::new(),
            theme: [120, 220, 170],
            accent: [255, 170, 205],
            spawn: [0.0, 0.0, 8.0],
            spawn_yaw: std::f32::consts::PI,
            kill_y: -6.0,
            fly_ceiling: None,
            platforms: Vec::new(),
            checkpoints: Vec::new(),
            crystal_offsets: Vec::new(),
            goal: [0.0, 0.0, -20.0],
            decor: Vec::new(),
            path: Vec::new(),
        }
    }
}

impl StageDef {
    pub fn to_stage(&self) -> Result<Stage, String> {
        let mut platforms = self
            .platforms
            .iter()
            .map(|p| p.to_platform())
            .collect::<Result<Vec<_>, _>>()?;
        // Solid decor (see `decor_solids`): a hard prop
        // standing on a pad — the fallen tree above all — is
        // collision truth too, appended after the course
        // platforms. The clearability autopilot walks this
        // stage, so the iron rule is re-proven against the
        // colliders every run. A box that overhangs one of
        // the stage's own mover lanes yields to the lane
        // (`yield_solids_to_movers`).
        let mut solids: Vec<Platform> = self
            .decor
            .iter()
            .flat_map(|d| decor_solids(d, &self.platforms))
            .collect();
        solids = yield_solids_to_movers(solids, &platforms);
        platforms.extend(solids);
        let stage = Stage {
            platforms,
            checkpoints: self.checkpoints.clone(),
            touch_radius: 1.3,
            goal: self.goal,
            spawn: self.spawn,
            kill_y: self.kill_y,
            fly_ceiling: self.fly_ceiling,
        };
        stage.validate(&format!("forest_obby stage {:?}", self.name))?;
        self.validate_crystals()?;
        Ok(stage)
    }

    /// The checkpoint crystal is scenery, not a roadblock: its
    /// declared spot must sit at least 0.95 m off the checkpoint
    /// (the route runs through the checkpoint), on some platform
    /// of this stage, and clear of every test-path waypoint.
    fn validate_crystals(&self) -> Result<(), String> {
        for (i, cp) in self.checkpoints.iter().enumerate() {
            let off = self
                .crystal_offsets
                .get(i)
                .copied()
                .unwrap_or([0.0, 0.0, 0.45]);
            let (dx, dz, scale) = (off[0], off[1], off[2]);
            if !(0.2..=1.0).contains(&scale) {
                return Err(format!(
                    "forest_obby stage {:?}: crystal {i} scale {scale} outside 0.2..=1.0",
                    self.name
                ));
            }
            let dist = (dx * dx + dz * dz).sqrt();
            if dist < 0.95 {
                return Err(format!(
                    "forest_obby stage {:?}: crystal {i} stands {dist:.2} m from its checkpoint — on the route; move it beside the path",
                    self.name
                ));
            }
            let (cx, cz) = (cp[0] + dx, cp[2] + dz);
            let on_platform = self.platforms.iter().any(|p| {
                (cx - p.center[0]).abs() <= p.size[0] * 0.5 + 0.35
                    && (cz - p.center[2]).abs() <= p.size[2] * 0.5 + 0.35
            });
            if !on_platform {
                return Err(format!(
                    "forest_obby stage {:?}: crystal {i} at ({cx:.1}, {cz:.1}) floats off every platform",
                    self.name
                ));
            }
            for w in &self.path {
                let d = ((w[0] - cx).powi(2) + (w[2] - cz).powi(2)).sqrt();
                if d < 0.9 {
                    return Err(format!(
                        "forest_obby stage {:?}: crystal {i} crowds the test path at ({:.1}, {:.1})",
                        self.name, w[0], w[2]
                    ));
                }
            }
        }
        Ok(())
    }
}

/// The endless course's rules (Saka, 2026-11-27): no stages,
/// no clear — the course runs forever, three falls end the
/// run, and the score is the distance survived. Difficulty
/// drifts up gently with distance, inside these bounds.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EndlessSpec {
    /// Falls that end a run (shown on the HUD as lives).
    pub lives: u32,
    /// The joint gap (m) between one chunk's exit pad and the
    /// next chunk's entry pad at the start of a run.
    pub start_gap: f32,
    /// The joint gap once the ramp tops out. The baseline's
    /// full-run jump carries ≈3.2 m; this stays well under it,
    /// and the chunk tests pin clearability at exactly this gap.
    pub max_gap: f32,
    /// Metres of course over which the gap grows start → max.
    pub gap_ramp_m: f32,
    /// Moving-platform speed multiplier at the top of its ramp.
    pub speed_scale_max: f32,
    /// Metres of course over which the speed scale grows.
    pub speed_ramp_m: f32,
    /// Chunks per theme zone: the course changes character
    /// every `zone_chunks` chunks (boundaries only ever fall
    /// on chunk joints), cycling through `spec.zones`. A
    /// landmark stands at every zone boundary.
    pub zone_chunks: u32,
}

impl Default for EndlessSpec {
    fn default() -> Self {
        Self {
            lives: 3,
            start_gap: 1.0,
            max_gap: 2.4,
            gap_ramp_m: 600.0,
            speed_scale_max: 1.5,
            speed_ramp_m: 800.0,
            zone_chunks: 5,
        }
    }
}

impl EndlessSpec {
    pub fn validate(&self) -> Result<(), String> {
        if !(1..=9).contains(&self.lives) {
            return Err(format!(
                "forest_obby endless: lives must be 1..=9, got {}",
                self.lives
            ));
        }
        let range = |field: &str, v: f32, lo: f32, hi: f32| {
            if v.is_finite() && (lo..=hi).contains(&v) {
                Ok(())
            } else {
                Err(format!(
                    "forest_obby endless: {field} must be {lo}..={hi}, got {v}"
                ))
            }
        };
        range("start_gap", self.start_gap, 0.3, 3.0)?;
        range("max_gap", self.max_gap, self.start_gap, 3.0)?;
        range("gap_ramp_m", self.gap_ramp_m, 50.0, 10_000.0)?;
        range("speed_scale_max", self.speed_scale_max, 1.0, 2.5)?;
        range("speed_ramp_m", self.speed_ramp_m, 50.0, 10_000.0)?;
        if !(2..=16).contains(&self.zone_chunks) {
            return Err(format!(
                "forest_obby endless: zone_chunks must be 2..=16, got {}",
                self.zone_chunks
            ));
        }
        Ok(())
    }

    /// The joint gap at course distance `d` (before the
    /// assembler's ±15% jitter).
    pub fn gap_at(&self, d: f32) -> f32 {
        let f = (d / self.gap_ramp_m).clamp(0.0, 1.0);
        self.start_gap + (self.max_gap - self.start_gap) * f
    }

    /// The moving-platform speed multiplier at distance `d`.
    pub fn speed_scale_at(&self, d: f32) -> f32 {
        let f = (d / self.speed_ramp_m).clamp(0.0, 1.0);
        1.0 + (self.speed_scale_max - 1.0) * f
    }
}

/// One theme zone of the endless course (the anti-cheapness
/// pass, 2026-11-27): every `endless.zone_chunks` chunks the
/// course changes character — pad tints, dressing weights and
/// the whole sky grade — so distance reads as travel, not as
/// the same forest repeating. Zones cycle in table order.
/// Zone 1 is the shipped rich-pass look, byte for byte: its
/// grade is the values the kit used to hardcode, and its tint
/// overrides are `None` (chunks keep their source stages'
/// themes). The sky grade lerps into the next zone across the
/// zone's last chunk; tints and dressing switch at the joint.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ZoneDef {
    /// Shown on the boundary toast ("ZONE 2 — MUSHROOM VALLEY").
    pub name: String,
    /// Pad body tint override (RGB); `None` keeps each chunk's
    /// source-stage theme.
    pub theme: Option<[u32; 3]>,
    /// Mover / one-way tint override (RGB); `None` likewise.
    pub accent: Option<[u32; 3]>,
    /// Dressing accent weights by category: [grass, flower,
    /// mushroom, bush, rock]. A category's weight is shared
    /// evenly by its models, so all-ones reproduces the
    /// original uniform pick exactly.
    pub accent_weights: [f32; 5],
    /// Islet-tree weights by category: [leafy, cherry, pine].
    pub tree_weights: [f32; 3],
    /// Probability that an islet crown grows a crystal
    /// instead of nothing (the grass tuft keeps its own 0.35).
    pub crown_crystal: f32,
    /// Sky tint (RGB) for the physical atmosphere.
    pub sky: [u32; 3],
    pub hemi_sky: [f32; 3],
    pub hemi_ground: [f32; 3],
    /// Sun colour (linear RGB) and intensity.
    pub sun: [f32; 3],
    pub sun_intensity: f32,
    pub exposure: f32,
    pub fog_start: f32,
    pub fog_end: f32,
    /// The sea's colour below the course (RGB).
    pub sea: [u32; 3],
    /// The backdrop tree-line's tint (RGB).
    pub backdrop: [u32; 3],
}

impl Default for ZoneDef {
    fn default() -> Self {
        // Zone 1, "Forest": the rich pass's shipped grade.
        Self {
            name: "Forest".into(),
            theme: None,
            accent: None,
            accent_weights: [1.0; 5],
            tree_weights: [1.0; 3],
            crown_crystal: 0.25,
            sky: [168, 216, 250],
            hemi_sky: [0.62, 0.68, 0.82],
            hemi_ground: [0.42, 0.38, 0.30],
            sun: [1.0, 0.96, 0.86],
            sun_intensity: 1.35,
            exposure: 1.12,
            fog_start: 45.0,
            fog_end: 170.0,
            sea: [84, 186, 222],
            backdrop: [138, 186, 148],
        }
    }
}

impl ZoneDef {
    pub fn validate(&self, i: usize) -> Result<(), String> {
        let bad = |what: &str| format!("forest_obby zone {i} ({:?}): {what}", self.name);
        if self.name.is_empty() {
            return Err(bad("the name is empty"));
        }
        let rgb = |c: [u32; 3]| c.iter().all(|&v| v <= 255);
        if !rgb(self.sky) || !rgb(self.sea) || !rgb(self.backdrop) {
            return Err(bad("a colour channel exceeds 255"));
        }
        for t in [self.theme, self.accent].into_iter().flatten() {
            if !rgb(t) {
                return Err(bad("a tint channel exceeds 255"));
            }
        }
        let weights =
            |w: &[f32]| w.iter().all(|v| v.is_finite() && *v >= 0.0) && w.iter().sum::<f32>() > 0.0;
        if !weights(&self.accent_weights) || !weights(&self.tree_weights) {
            return Err(bad("weights must be non-negative with a positive sum"));
        }
        if !(0.0..=0.65).contains(&self.crown_crystal) {
            return Err(bad("crown_crystal must be 0..=0.65"));
        }
        if !(0.5..=2.5).contains(&self.sun_intensity) || !(0.7..=1.6).contains(&self.exposure) {
            return Err(bad("sun_intensity/exposure out of range"));
        }
        if !(0.0 < self.fog_start && self.fog_start < self.fog_end && self.fog_end <= 400.0) {
            return Err(bad("fog must satisfy 0 < start < end <= 400"));
        }
        Ok(())
    }
}

/// The four shipped zones: Forest (the rich look), Mushroom
/// Valley (warm, mushroom-heavy), Crystal Reach (cool, cyan,
/// crystal dressing), Sunset Grove (an evening grade) — then
/// the course cycles back to Forest, difficulty ramp running.
fn default_zones() -> Vec<ZoneDef> {
    vec![
        ZoneDef::default(),
        ZoneDef {
            name: "Mushroom Valley".into(),
            theme: Some([240, 168, 96]),
            accent: Some([255, 120, 110]),
            accent_weights: [0.7, 1.6, 3.0, 1.0, 0.6],
            tree_weights: [1.0, 1.8, 0.4],
            crown_crystal: 0.12,
            sky: [250, 216, 175],
            hemi_sky: [0.78, 0.66, 0.52],
            hemi_ground: [0.48, 0.37, 0.26],
            sun: [1.0, 0.84, 0.60],
            sun_intensity: 1.40,
            exposure: 1.10,
            fog_start: 42.0,
            fog_end: 155.0,
            sea: [80, 178, 196],
            backdrop: [190, 152, 108],
        },
        ZoneDef {
            name: "Crystal Reach".into(),
            theme: Some([148, 164, 238]),
            accent: Some([110, 235, 215]),
            accent_weights: [0.8, 0.6, 0.7, 0.7, 1.8],
            tree_weights: [0.7, 0.3, 1.7],
            crown_crystal: 0.55,
            sky: [148, 168, 224],
            hemi_sky: [0.54, 0.58, 0.80],
            hemi_ground: [0.34, 0.33, 0.44],
            sun: [0.86, 0.82, 1.0],
            sun_intensity: 1.18,
            exposure: 1.07,
            fog_start: 38.0,
            fog_end: 145.0,
            sea: [58, 146, 208],
            backdrop: [104, 128, 172],
        },
        ZoneDef {
            name: "Sunset Grove".into(),
            theme: Some([238, 150, 120]),
            accent: Some([255, 190, 90]),
            accent_weights: [1.0, 1.8, 0.8, 1.0, 0.8],
            tree_weights: [1.2, 1.6, 0.5],
            crown_crystal: 0.20,
            sky: [252, 186, 140],
            hemi_sky: [0.80, 0.60, 0.48],
            hemi_ground: [0.46, 0.34, 0.28],
            sun: [1.0, 0.72, 0.45],
            sun_intensity: 1.45,
            exposure: 1.08,
            fog_start: 40.0,
            fog_end: 150.0,
            sea: [96, 150, 180],
            backdrop: [196, 130, 96],
        },
    ]
}

/// A zone's sky grade with the colours widened to floats —
/// the shape the kit lerps between zones at a boundary.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grade {
    pub sky: [f32; 3],
    pub hemi_sky: [f32; 3],
    pub hemi_ground: [f32; 3],
    pub sun: [f32; 3],
    pub sun_intensity: f32,
    pub exposure: f32,
    pub fog_start: f32,
    pub fog_end: f32,
    pub sea: [f32; 3],
    pub backdrop: [f32; 3],
}

impl ZoneDef {
    pub fn grade(&self) -> Grade {
        let rgb = |c: [u32; 3]| [c[0] as f32, c[1] as f32, c[2] as f32];
        Grade {
            sky: rgb(self.sky),
            hemi_sky: self.hemi_sky,
            hemi_ground: self.hemi_ground,
            sun: self.sun,
            sun_intensity: self.sun_intensity,
            exposure: self.exposure,
            fog_start: self.fog_start,
            fog_end: self.fog_end,
            sea: rgb(self.sea),
            backdrop: rgb(self.backdrop),
        }
    }
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn lerp_grade(a: &Grade, b: &Grade, t: f32) -> Grade {
    let l = |x: f32, y: f32| x + (y - x) * t;
    Grade {
        sky: lerp3(a.sky, b.sky, t),
        hemi_sky: lerp3(a.hemi_sky, b.hemi_sky, t),
        hemi_ground: lerp3(a.hemi_ground, b.hemi_ground, t),
        sun: lerp3(a.sun, b.sun, t),
        sun_intensity: l(a.sun_intensity, b.sun_intensity),
        exposure: l(a.exposure, b.exposure),
        fog_start: l(a.fog_start, b.fog_start),
        fog_end: l(a.fog_end, b.fog_end),
        sea: lerp3(a.sea, b.sea, t),
        backdrop: lerp3(a.backdrop, b.backdrop, t),
    }
}

/// One landmark piece: a big stock model standing beside the
/// route at a zone boundary — the next goal the runner can
/// see coming. The shape numbers are the model's bounds at
/// scale 1 (XZ radius, top above the origin, skirt below it),
/// measured from the GLBs, so placement math is data.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LandmarkPiece {
    /// File stem under `assets/models/forest_fps`.
    pub glb: String,
    pub scale: f32,
    /// How far below the route line at the anchor the piece's
    /// origin sits (a giant tree stands in the depths; a
    /// mushroom sits almost on the running level).
    pub sink: f32,
    pub radius: f32,
    pub top: f32,
    pub below: f32,
}

impl Default for LandmarkPiece {
    fn default() -> Self {
        Self {
            glb: String::new(),
            scale: 1.0,
            sink: 0.0,
            radius: 1.0,
            top: 1.0,
            below: 0.0,
        }
    }
}

/// The landmark table: one piece per zone boundary, cycling
/// in order, under the dressing placement discipline (route
/// clearance, neighbour chunks included) plus a visibility
/// cap — a landmark must stand within `max_offset_m` of its
/// boundary's exit point, so it is in view for the whole
/// approach through the boundary chunk.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LandmarkSpec {
    pub pieces: Vec<LandmarkPiece>,
    pub max_offset_m: f32,
}

impl Default for LandmarkSpec {
    fn default() -> Self {
        Self {
            pieces: default_landmark_pieces(),
            max_offset_m: 34.0,
        }
    }
}

fn default_landmark_pieces() -> Vec<LandmarkPiece> {
    vec![
        // The giant tree: 54.6 m wide, 83.4 m tall at scale 1 —
        // at half scale, sunk into the depths beside the route.
        LandmarkPiece {
            glb: "tree_giant.glb".into(),
            scale: 0.5,
            sink: 6.0,
            radius: 29.0,
            top: 73.6,
            below: 9.9,
        },
        // The mushroom group, grown to a landmark: ~8 m across.
        LandmarkPiece {
            glb: "mushroom_group.glb".into(),
            scale: 4.0,
            sink: 0.8,
            radius: 1.03,
            top: 1.16,
            below: 0.08,
        },
        // A crystal pillar: the checkpoint crystal at 1.5x.
        LandmarkPiece {
            glb: "crystal.glb".into(),
            scale: 1.5,
            sink: 0.3,
            radius: 1.73,
            top: 4.07,
            below: 0.6,
        },
        // The stone archway, a gate standing beside the route.
        LandmarkPiece {
            glb: "archway.glb".into(),
            scale: 1.6,
            sink: 0.2,
            radius: 1.96,
            top: 4.45,
            below: 1.04,
        },
    ]
}

/// One endless-course chunk source: a stage from `stages`,
/// reused as a course segment. The stage's spawn is the chunk's
/// entry point, its goal the exit point; the entry/exit pads are
/// named so the assembler can join chunks pad-edge to pad-edge.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChunkSource {
    /// Index into `stages`.
    pub stage: usize,
    /// Index into that stage's platforms: the pad the spawn
    /// stands on (must be static).
    pub entry_platform: usize,
    /// Index into that stage's platforms: the pad the goal
    /// stands on (must be static).
    pub exit_platform: usize,
    /// Declared course length (m): what progressing through
    /// this chunk adds to the run's distance.
    pub length: f32,
}

fn default_chunks() -> Vec<ChunkSource> {
    vec![
        // First Steps: in on the spawn pad, out on the goal pad.
        ChunkSource {
            stage: 0,
            entry_platform: 0,
            exit_platform: 7,
            length: 37.0,
        },
        // Moving Meadows: out on the far landing past the mover.
        ChunkSource {
            stage: 1,
            entry_platform: 0,
            exit_platform: 7,
            length: 38.0,
        },
        // Fairy Tower: in at the base, out on the top platform.
        ChunkSource {
            stage: 2,
            entry_platform: 0,
            exit_platform: 1,
            length: 46.0,
        },
    ]
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ForestObbySpec {
    pub id: String,
    pub title: String,
    pub seed: u32,
    pub balance: Balance,
    pub characters: Vec<CharacterDef>,
    pub stages: Vec<StageDef>,
    /// The endless course: its rules and its chunk sources.
    /// The shipped flow is endless; `stages` remain as the
    /// chunk vocabulary (and their own geometry tests).
    pub endless: EndlessSpec,
    pub chunks: Vec<ChunkSource>,
    /// The theme zones the endless course cycles through,
    /// one per `endless.zone_chunks` chunks.
    pub zones: Vec<ZoneDef>,
    /// The landmarks standing at the zone boundaries.
    pub landmarks: LandmarkSpec,
    /// Music and sound cues for the page. Passed through; slice 1 is silent.
    pub audio: Option<Value>,
}

impl Default for ForestObbySpec {
    fn default() -> Self {
        Self {
            id: GAME_ID.into(),
            title: "Forest Obby".into(),
            seed: 7,
            balance: Balance {
                // Mario-grade response (Saka, 2026-11-27: the
                // obby should move as nimbly as Mario). The jump arc is
                // the slice-1 arc time-compressed by k = 1.3:
                // gravity ×k² here, jump/run ×k in the roster
                // below, so the apex and the full-speed jump
                // distance hold while rise and airtime shrink
                // by 1/k. The accelerations are near-instant
                // (full speed in ~4 steps, stop in ~3) and the
                // air gets the ground's full steering authority
                // (air_accel == ground_accel). The part defaults
                // keep the old feel: sky_vista inherits them and
                // tuned its own jump against them.
                gravity: 40.56,
                ground_accel: 120.0,
                air_accel: 120.0,
                ..Balance::default()
            },
            characters: default_characters(),
            stages: default_stages(),
            endless: EndlessSpec::default(),
            chunks: default_chunks(),
            zones: default_zones(),
            landmarks: LandmarkSpec::default(),
            audio: Some(json!({"enabled": false})),
        }
    }
}

impl ForestObbySpec {
    pub fn from_value(v: &Value) -> Result<Self, String> {
        let spec: Self =
            serde_json::from_value(v.clone()).map_err(|e| format!("forest_obby spec: {e}"))?;
        spec.validate()?;
        Ok(spec)
    }

    pub fn validate(&self) -> Result<(), String> {
        self.balance.validate("forest_obby balance")?;
        if self.characters.is_empty() || self.characters.len() > 12 {
            return Err("forest_obby: the roster needs 1..=12 characters".into());
        }
        let mut ids = Vec::new();
        for c in &self.characters {
            if c.id.is_empty() || c.body.is_empty() || ids.contains(&c.id) {
                return Err(format!(
                    "forest_obby: bad or duplicate character id {:?}",
                    c.id
                ));
            }
            ids.push(c.id.clone());
            c.params()
                .validate(&format!("forest_obby char {:?}", c.id))?;
            for a in &c.abilities {
                a.validate(&format!("forest_obby char {:?}", c.id))?;
            }
        }
        if self.stages.is_empty() || self.stages.len() > 64 {
            return Err("forest_obby: the game needs 1..=64 stages".into());
        }
        for s in &self.stages {
            s.to_stage()?;
            if s.path.len() < 2 {
                return Err(format!(
                    "forest_obby: stage {:?} needs a test path of 2+ waypoints",
                    s.name
                ));
            }
        }
        self.endless.validate()?;
        if self.chunks.is_empty() || self.chunks.len() > 16 {
            return Err("forest_obby: the endless course needs 1..=16 chunk sources".into());
        }
        for (i, c) in self.chunks.iter().enumerate() {
            let sdef = self.stages.get(c.stage).ok_or_else(|| {
                format!(
                    "forest_obby: chunk {i} names stage {} of {}",
                    c.stage,
                    self.stages.len()
                )
            })?;
            // The entry point is the stage's spawn, the exit
            // point its goal; each must stand on its named pad,
            // and the pads must be static (a moving pad has no
            // fixed edge to join against).
            for (what, idx, pt) in [
                ("entry", c.entry_platform, sdef.spawn),
                ("exit", c.exit_platform, sdef.goal),
            ] {
                let p = sdef.platforms.get(idx).ok_or_else(|| {
                    format!(
                        "forest_obby: chunk {i} {what} platform {idx} of {}",
                        sdef.platforms.len()
                    )
                })?;
                if p.kind != "static" {
                    return Err(format!(
                        "forest_obby: chunk {i} {what} platform {idx} is {:?}, not static",
                        p.kind
                    ));
                }
                let top = p.center[1] + p.size[1] * 0.5;
                if (pt[0] - p.center[0]).abs() > p.size[0] * 0.5 + 0.35
                    || (pt[2] - p.center[2]).abs() > p.size[2] * 0.5 + 0.35
                    || (pt[1] - top).abs() > 0.3
                {
                    return Err(format!(
                        "forest_obby: chunk {i} {what} point {pt:?} does not stand on platform {idx}"
                    ));
                }
            }
            if !(5.0..=200.0).contains(&c.length) {
                return Err(format!(
                    "forest_obby: chunk {i} length must be 5..=200, got {}",
                    c.length
                ));
            }
        }
        if self.zones.is_empty() || self.zones.len() > 8 {
            return Err("forest_obby: the course needs 1..=8 theme zones".into());
        }
        for (i, z) in self.zones.iter().enumerate() {
            z.validate(i)?;
        }
        if self.landmarks.pieces.len() > 8 {
            return Err("forest_obby: at most 8 landmark pieces".into());
        }
        for (i, p) in self.landmarks.pieces.iter().enumerate() {
            let ok = !p.glb.is_empty()
                && (0.2..=8.0).contains(&p.scale)
                && (0.0..=30.0).contains(&p.sink)
                && (0.3..=40.0).contains(&p.radius)
                && (0.3..=120.0).contains(&p.top)
                && (0.0..=30.0).contains(&p.below);
            if !ok {
                return Err(format!(
                    "forest_obby: landmark piece {i} ({:?}) has an empty model or an out-of-range shape",
                    p.glb
                ));
            }
        }
        if !(10.0..=80.0).contains(&self.landmarks.max_offset_m) {
            return Err(format!(
                "forest_obby: landmark max_offset_m must be 10..=80, got {}",
                self.landmarks.max_offset_m
            ));
        }
        Ok(())
    }

    /// The zone ordinal of a placed chunk (0-based, counting
    /// up forever): chunks `0..zone_chunks` are ordinal 0, the
    /// next `zone_chunks` ordinal 1, and so on. Zone boundaries
    /// only ever fall on chunk joints, so a placed chunk is
    /// wholly inside one zone and a rebase can never move it.
    pub fn zone_ordinal_of_chunk(&self, chunk: usize) -> usize {
        chunk / (self.endless.zone_chunks.max(1) as usize)
    }

    /// The zone table index of a placed chunk (the ordinal,
    /// cycled through the table).
    pub fn zone_index_of_chunk(&self, chunk: usize) -> usize {
        self.zone_ordinal_of_chunk(chunk) % self.zones.len().max(1)
    }

    /// The zone a placed chunk belongs to.
    pub fn zone_of_chunk(&self, chunk: usize) -> &ZoneDef {
        &self.zones[self.zone_index_of_chunk(chunk)]
    }
}

#[allow(clippy::too_many_arguments)] // one row of the roster table
fn character(
    id: &str,
    body: &str,
    name: &str,
    blurb: &str,
    run_speed: f32,
    jump_speed: f32,
    gravity_scale: f32,
    abilities: Vec<Ability>,
) -> CharacterDef {
    CharacterDef {
        id: id.into(),
        body: body.into(),
        name: name.into(),
        blurb: blurb.into(),
        run_speed,
        jump_speed,
        gravity_scale,
        abilities,
    }
}

/// The memo's v1 roster. The Peasant is the baseline: standard
/// numbers, no ability. Speeds are the slice-1 numbers ×1.3 —
/// the agility pass's time compression (see the balance note in
/// `ForestObbySpec::default`): with gravity ×1.3² the arc keeps
/// its height and reach in 1/1.3 of the time.
fn default_characters() -> Vec<CharacterDef> {
    vec![
        character(
            "fairy",
            "Fairy",
            "Fairy",
            "Hold FLY to flutter — she sinks as she goes",
            5.98,
            10.66,
            1.0,
            vec![Ability::Fly {
                stamina_secs: 3.0,
                climb_speed: 3.2,
                fly_speed_scale: 0.9,
                // The glide (2026-11-27): the lift is gone
                // after 1.6 s of flight (peak gain ≈1.9 m),
                // then a gentle 1.1 m/s sink until the stamina
                // budget ends.
                lift_decay_secs: 1.6,
                sink_speed: 1.1,
            }],
        ),
        character(
            "jester",
            "Jester",
            "Jester",
            "Fast feet, highest jump",
            6.5,
            12.22,
            1.05,
            vec![],
        ),
        character(
            "princess",
            "Princess",
            "Princess",
            "Low gravity, floats down",
            5.72,
            10.4,
            0.8,
            vec![],
        ),
        character(
            "peasant",
            "Peasant_F",
            "Peasant",
            "The standard runner",
            6.24,
            11.18,
            1.0,
            vec![],
        ),
    ]
}

// ------------------------------------------------------- stage data ----

fn plat(center: [f32; 3], size: [f32; 3]) -> PlatformDef {
    PlatformDef {
        center,
        size,
        ..PlatformDef::default()
    }
}

fn one_way(center: [f32; 3], size: [f32; 3]) -> PlatformDef {
    PlatformDef {
        kind: "one_way".into(),
        center,
        size,
        ..PlatformDef::default()
    }
}

fn moving(
    center: [f32; 3],
    size: [f32; 3],
    path: Vec<[f32; 3]>,
    speed: f32,
    wait: f32,
) -> PlatformDef {
    PlatformDef {
        kind: "moving".into(),
        center,
        size,
        path,
        speed,
        wait,
    }
}

fn decor(glb: &str, pos: [f32; 3], scale: f32, yaw: f32) -> DecorDef {
    DecorDef {
        glb: format!("{EF_DIR}/{glb}"),
        pos,
        scale,
        yaw,
    }
}

/// Stage 1: flat running and steps — the run/jump proof.
fn stage_one() -> StageDef {
    StageDef {
        name: "First Steps".into(),
        theme: [110, 215, 165],
        accent: [255, 170, 205],
        spawn: [0.0, 0.0, 8.0],
        kill_y: -6.0,
        fly_ceiling: Some(6.0),
        platforms: vec![
            plat([0.0, -0.25, 8.0], [9.0, 0.5, 9.0]),
            plat([0.0, -0.25, -1.0], [7.0, 0.5, 11.0]),
            plat([0.0, 0.05, -9.0], [4.0, 0.7, 3.0]),
            plat([0.0, 0.45, -12.0], [4.0, 0.7, 3.0]),
            plat([0.0, 0.85, -15.0], [4.0, 0.7, 3.0]),
            plat([0.0, 0.95, -19.5], [4.5, 0.5, 4.0]),
            one_way([0.0, 1.35, -24.0], [3.4, 0.18, 3.4]),
            plat([0.0, 0.95, -29.0], [6.0, 0.5, 5.0]),
            // Dressing islands (real platforms: landing there is fine).
            plat([-7.5, -0.25, 2.0], [4.0, 0.5, 4.0]),
            plat([7.5, -0.25, -6.0], [4.0, 0.5, 4.0]),
            plat([7.0, 0.95, -20.0], [3.6, 0.5, 3.6]),
        ],
        checkpoints: vec![[0.0, 1.2, -15.0]],
        // Crystal on the platform's left shoulder, route clear.
        crystal_offsets: vec![[-1.15, 0.55, 0.45]],
        goal: [0.0, 1.2, -29.0],
        decor: vec![
            decor("kk_tree1.glb", [-7.5, 0.0, 2.0], 1.6, 0.4),
            decor("kk_tree2.glb", [7.5, 0.0, -6.0], 1.5, 2.1),
            decor("mushroom_group.glb", [3.2, 0.0, 5.0], 1.2, 0.0),
            decor("mushroom.glb", [-2.8, 0.0, -3.0], 1.1, 1.2),
            decor("kk_tree3.glb", [7.0, 1.2, -20.0], 1.3, 0.9),
            decor("fern.glb", [-3.0, 0.0, 9.0], 1.4, 0.0),
            decor("log.glb", [5.6, 1.2, -28.0], 1.0, 0.7),
        ],
        path: vec![
            [0.0, 0.0, 8.0],
            [0.0, 0.0, -1.0],
            [0.0, 0.4, -9.0],
            [0.0, 0.8, -12.0],
            [0.0, 1.2, -15.0],
            [0.0, 1.2, -19.5],
            [0.0, 1.44, -24.0],
            [0.0, 1.2, -29.0],
        ],
        ..StageDef::default()
    }
}

/// Stage 2: two moving platforms and a one-way climb.
fn stage_two() -> StageDef {
    StageDef {
        name: "Moving Meadows".into(),
        theme: [120, 190, 240],
        accent: [255, 205, 110],
        spawn: [0.0, 0.0, 8.0],
        kill_y: -6.0,
        fly_ceiling: Some(7.0),
        platforms: vec![
            plat([0.0, -0.25, 5.0], [8.0, 0.5, 10.0]),
            moving(
                [0.0, -0.2, -0.6],
                [3.2, 0.4, 3.2],
                vec![[0.0, -0.2, -0.6], [0.0, -0.2, -11.4]],
                2.2,
                0.5,
            ),
            plat([0.0, -0.25, -14.5], [7.0, 0.5, 5.0]),
            one_way([2.5, 0.6, -19.0], [3.0, 0.18, 3.0]),
            one_way([-1.5, 1.3, -21.5], [3.0, 0.18, 3.0]),
            plat([0.0, 1.35, -25.0], [6.0, 0.5, 4.0]),
            moving(
                [0.0, 1.4, -29.0],
                [3.2, 0.4, 3.2],
                vec![[0.0, 1.4, -29.0], [7.6, 1.4, -29.0]],
                2.4,
                0.4,
            ),
            plat([10.5, 1.35, -29.0], [4.0, 0.5, 4.5]),
            plat([-7.5, -0.25, -8.0], [4.0, 0.5, 4.0]),
            plat([8.0, -0.25, 4.0], [4.0, 0.5, 4.0]),
        ],
        checkpoints: vec![[0.0, 0.0, -14.5]],
        // Crystal on the empty left shoulder of the landing
        // platform (the mushroom holds the right), route clear.
        crystal_offsets: vec![[-2.35, -0.85, 0.45]],
        goal: [10.5, 1.6, -29.0],
        decor: vec![
            decor("rb_round.glb", [-7.5, 0.0, -8.0], 1.5, 0.3),
            decor("rb_birch.glb", [8.0, 0.0, 4.0], 1.6, 1.8),
            decor("mushroom.glb", [2.6, 0.0, -13.4], 1.2, 0.0),
            decor("kk_tree2.glb", [-3.0, 0.0, 7.0], 1.4, 2.6),
            decor("fern.glb", [3.0, 1.6, -25.8], 1.3, 0.0),
        ],
        path: vec![
            [0.0, 0.0, 8.0],
            [0.0, 0.0, 1.0],
            [0.0, 0.0, -0.6],
            [0.0, 0.0, -11.4],
            [0.0, 0.0, -14.5],
            [2.5, 0.69, -19.0],
            [-1.5, 1.39, -21.5],
            [0.0, 1.6, -25.0],
            [0.0, 1.6, -29.0],
            [7.6, 1.6, -29.0],
            [10.5, 1.6, -29.0],
        ],
        ..StageDef::default()
    }
}

/// Stage 3: the Fairy Tower — a spiral climb the baseline walks
/// up step by step, with a flight shortcut between landings.
fn stage_three() -> StageDef {
    let mut platforms = vec![
        plat([0.0, -0.25, -16.0], [7.0, 0.5, 7.0]),
        plat([0.0, 10.95, -24.0], [5.0, 0.5, 5.0]),
        plat([-8.0, -0.25, -13.0], [4.0, 0.5, 4.0]),
        plat([8.0, -0.25, -20.0], [4.0, 0.5, 4.0]),
    ];
    let mut path = vec![[0.0, 0.0, -16.0]];
    let mut checkpoints = Vec::new();
    let mut crystal_offsets = Vec::new();
    for i in 0..12 {
        let a = (i as f32) * std::f32::consts::FRAC_PI_3;
        let cx = 3.9 * a.sin();
        let cz = -24.0 + 3.9 * a.cos();
        let top = 0.75 + i as f32 * 0.95;
        platforms.push(plat([cx, top - 0.2, cz], [3.0, 0.4, 3.0]));
        path.push([cx, top, cz]);
        if i == 5 {
            checkpoints.push([cx, top, cz]);
            // The step is only 3 m wide: a smaller crystal on
            // the tower-side edge, landing spot clear.
            crystal_offsets.push([0.87, -0.50, 0.35]);
        }
    }
    path.push([0.0, 11.2, -24.0]);
    StageDef {
        name: "Fairy Tower".into(),
        theme: [235, 160, 215],
        accent: [140, 220, 255],
        spawn: [0.0, 0.0, -16.0],
        kill_y: -6.0,
        fly_ceiling: Some(12.6),
        platforms,
        checkpoints,
        crystal_offsets,
        goal: [0.0, 11.2, -24.0],
        decor: vec![
            decor("log.glb", [-8.0, 0.0, -13.0], 1.2, 0.5),
            decor("kk_tree1.glb", [8.0, 0.0, -20.0], 1.7, 1.1),
            // The tower backdrop: tree_giant is a whole tree
            // tens of metres across — at the spiral's centre it
            // swallowed the follow camera whole (CDP, slice 1),
            // so it stands off-axis as scenery instead.
            decor("tree_giant.glb", [17.0, -1.0, -36.0], 1.2, 0.0),
            decor("mushroom_group.glb", [2.8, 0.0, -14.0], 1.2, 0.0),
            decor("mushroom.glb", [-2.6, 0.0, -18.6], 1.0, 2.2),
        ],
        path,
        ..StageDef::default()
    }
}

fn default_stages() -> Vec<StageDef> {
    vec![stage_one(), stage_two(), stage_three()]
}

// ------------------------------------------------------- assembler ----

fn add3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn dist3(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// One placed chunk of the endless course: a chunk source laid
/// at a world offset. Placement is a pure translation — every
/// chunk faces -Z, the course direction — so a placed chunk's
/// world geometry is its stage's geometry plus `origin`, and
/// rebuilding a window reproduces identical values (the body's
/// checkpoint/ground remap after a rebase relies on that).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlacedChunk {
    /// Index into `spec.chunks`.
    pub source: usize,
    pub origin: [f32; 3],
    /// The joint gap in front of this chunk's entry pad (0 for
    /// the first chunk).
    pub gap_before: f32,
    /// The mover speed multiplier this chunk's distance earned.
    pub speed_scale: f32,
}

impl PlacedChunk {
    fn source_def<'a>(&self, spec: &'a ForestObbySpec) -> &'a StageDef {
        &spec.stages[spec.chunks[self.source].stage]
    }
    /// The chunk's entry point in the world (its stage's spawn).
    pub fn entry_world(&self, spec: &ForestObbySpec) -> [f32; 3] {
        add3(self.source_def(spec).spawn, self.origin)
    }
    /// The chunk's exit point in the world (its stage's goal).
    pub fn exit_world(&self, spec: &ForestObbySpec) -> [f32; 3] {
        add3(self.source_def(spec).goal, self.origin)
    }
    /// The chunk's declared ceiling in world Y, when it sets one.
    fn ceiling_world(&self, spec: &ForestObbySpec) -> Option<f32> {
        self.source_def(spec)
            .fly_ceiling
            .map(|c| c + self.origin[1])
    }
}

/// Place the next chunk after `placed`'s last: its entry point
/// aligns (x, y) with the previous chunk's exit point, and its
/// entry pad's near edge sits `gap` metres past the previous
/// exit pad's far edge — the joint is a level jump of exactly
/// `gap` between pad edges, whatever the chunks climb inside.
/// The first chunk sits at the origin.
fn place_next(
    spec: &ForestObbySpec,
    placed: &[PlacedChunk],
    source: usize,
    gap: f32,
    speed_scale: f32,
) -> PlacedChunk {
    let src = spec.chunks[source];
    let sdef = &spec.stages[src.stage];
    let Some(prev) = placed.last() else {
        return PlacedChunk {
            source,
            origin: [0.0; 3],
            gap_before: 0.0,
            speed_scale: 1.0,
        };
    };
    let psrc = spec.chunks[prev.source];
    let pdef = &spec.stages[psrc.stage];
    let exit_pt = add3(pdef.goal, prev.origin);
    let exit_pad = &pdef.platforms[psrc.exit_platform];
    let exit_far_z = prev.origin[2] + exit_pad.center[2] - exit_pad.size[2] * 0.5;
    let entry_pad = &sdef.platforms[src.entry_platform];
    let entry_near_local = entry_pad.center[2] + entry_pad.size[2] * 0.5;
    PlacedChunk {
        source,
        origin: [
            exit_pt[0] - sdef.spawn[0],
            exit_pt[1] - sdef.spawn[1],
            exit_far_z - gap - entry_near_local,
        ],
        gap_before: gap,
        speed_scale,
    }
}

/// Total declared course length of the placed chunks.
fn placed_distance(spec: &ForestObbySpec, placed: &[PlacedChunk]) -> f32 {
    placed.iter().map(|pc| spec.chunks[pc.source].length).sum()
}

/// Append chunks until at least four sit ahead of `cur_chunk`
/// and the placed course runs ≥ 220 m. The next source is any
/// but the previous one (no immediate repeats); the joint gap
/// is the distance's ramp value with ±15% jitter, and movers
/// speed up along their own ramp.
fn extend_placed(
    spec: &ForestObbySpec,
    placed: &mut Vec<PlacedChunk>,
    rng: &mut Rng,
    cur_chunk: usize,
) {
    while (placed.len() - 1 - cur_chunk < 4 || placed_distance(spec, placed) < 220.0)
        && placed.len() < 500
    {
        let d = placed_distance(spec, placed);
        let prev = placed.last().unwrap().source;
        let mut source = prev;
        if spec.chunks.len() > 1 {
            while source == prev {
                source = (rng.next_u32() as usize) % spec.chunks.len();
            }
        }
        let gap = spec.endless.gap_at(d) * rng.range(0.85, 1.15);
        let scale = spec.endless.speed_scale_at(d);
        placed.push(place_next(spec, placed, source, gap, scale));
    }
}

/// A fresh course for a run: chunk source 0 first (the gentle
/// opener), then the seeded chain.
fn generate_course(spec: &ForestObbySpec, seed: u32) -> (Vec<PlacedChunk>, Rng) {
    let mut rng = Rng::new(seed);
    let mut placed = vec![place_next(spec, &[], 0, 0.0, 1.0)];
    extend_placed(spec, &mut placed, &mut rng, 0);
    (placed, rng)
}

/// A window of placed chunks assembled into one playable stage,
/// plus the kit-side parallels the renderer and the progress
/// tracker need.
#[derive(Debug)]
pub struct Assembled {
    pub stage: Stage,
    /// Crystal offset per assembled checkpoint (parallel to
    /// `stage.checkpoints`).
    pub crystal_offsets: Vec<[f32; 3]>,
    /// Placed-chunk index per assembled platform.
    pub platform_chunk: Vec<usize>,
    /// Source stage index per assembled platform (its theme).
    pub platform_source: Vec<usize>,
    /// Theme-zone index per assembled platform (its tint
    /// override, when the zone declares one).
    pub platform_zone: Vec<usize>,
    /// World-space decor: the def, offset, and its source
    /// stage index (its fallback colour).
    pub decor: Vec<(DecorDef, usize)>,
    /// Per `decor` item: whether it earned solid-decor
    /// colliders. A solid item is course furniture, not
    /// dressing — it draws at every tier (never thinned), so
    /// its collider never outlives its model.
    pub decor_solid: Vec<bool>,
    /// How many of `stage.platforms` are course platforms and
    /// draw as candy slabs. The rest are solid-decor colliders
    /// appended after them: collision truth, never drawn (the
    /// decor models themselves are the geometry).
    pub drawn_platforms: usize,
    /// World-space landmarks (zone-boundary pieces), same
    /// shape as `decor`. Kept out of the dressing stream:
    /// tiers thin dressing, never the landmarks.
    pub landmarks: Vec<(DecorDef, usize)>,
}

/// Assemble `placed[window]` into one stage. `spawn` is the
/// stage's spawn point — the course start normally, the body's
/// respawn anchor after a rebase (the body's None-checkpoint
/// fallback must stay where the body actually is). The
/// assembled goal is a sentinel far below: the endless course
/// has no goal, `finished` never fires. `kill_y` starts at
/// spawn − 7; the kit re-aims it at the body every step.
fn assemble(
    spec: &ForestObbySpec,
    placed: &[PlacedChunk],
    window: std::ops::Range<usize>,
    spawn: [f32; 3],
) -> Assembled {
    let mut out = Assembled {
        stage: Stage {
            spawn,
            kill_y: spawn[1] - 7.0,
            goal: [0.0, -9999.0, 0.0],
            touch_radius: 1.3,
            ..Stage::default()
        },
        crystal_offsets: Vec::new(),
        platform_chunk: Vec::new(),
        platform_source: Vec::new(),
        platform_zone: Vec::new(),
        decor: Vec::new(),
        decor_solid: Vec::new(),
        drawn_platforms: 0,
        landmarks: Vec::new(),
    };
    // Solid-decor colliders (see `decor_solids`), collected
    // across the window and appended after every chunk's
    // course platforms, so the course platforms' indices —
    // and the doc's `plat-{i}` ids — never move.
    let mut solids: Vec<(Platform, usize, usize, usize)> = Vec::new();
    // The previous chunk's landmark box (its local frame), so
    // the next chunk's dressing keeps off it too — a landmark
    // at a chunk's exit stands within islet range of the next
    // chunk's entry.
    let mut prev_landmark: Option<(usize, Aabb)> = None;
    for pi in window {
        let pc = &placed[pi];
        let src = spec.chunks[pc.source];
        let sdef = &spec.stages[src.stage];
        let zone = spec.zone_index_of_chunk(pi);
        for p in &sdef.platforms {
            let mut plat = p.to_platform().expect("a validated spec converts");
            plat.center = add3(plat.center, pc.origin);
            if let Some(m) = &mut plat.motion {
                m.points = m.points.iter().map(|pt| add3(*pt, pc.origin)).collect();
                m.speed *= pc.speed_scale;
            }
            out.stage.platforms.push(plat);
            out.platform_chunk.push(pi);
            out.platform_source.push(src.stage);
            out.platform_zone.push(zone);
        }
        for (j, cp) in sdef.checkpoints.iter().enumerate() {
            out.stage.checkpoints.push(add3(*cp, pc.origin));
            out.crystal_offsets.push(
                sdef.crystal_offsets
                    .get(j)
                    .copied()
                    .unwrap_or([0.0, 0.0, 0.45]),
            );
        }
        for d in &sdef.decor {
            let mut d2 = d.clone();
            d2.pos = add3(d.pos, pc.origin);
            let boxes = decor_solids(d, &sdef.platforms);
            out.decor_solid.push(!boxes.is_empty());
            for mut b in boxes {
                b.center = add3(b.center, pc.origin);
                solids.push((b, pi, src.stage, zone));
            }
            out.decor.push((d2, src.stage));
        }
        // The generated dressing (rich pass): grown per chunk
        // by the placement rules below, offset like the rest.
        // The neighbour chunks' platforms ride along as foreign
        // boxes — a chunk's exit islet must also clear the NEXT
        // chunk's entry pad, which its own stage never sees.
        let mut foreign = foreign_boxes(spec, placed, pi);
        if let Some((lpi, lbox)) = prev_landmark {
            if lpi + 1 == pi {
                // The stored box is in the landmark chunk's
                // local frame; carry it into this chunk's
                // (world = local + its origin; local here =
                // world − this origin).
                let shift = [
                    placed[lpi].origin[0] - pc.origin[0],
                    placed[lpi].origin[1] - pc.origin[1],
                    placed[lpi].origin[2] - pc.origin[2],
                ];
                foreign.push((add3(lbox.0, shift), add3(lbox.1, shift)));
            }
        }
        // A landmark at this chunk's exit when a zone boundary
        // falls here — placed before the dressing so the
        // dressing keeps off it as well.
        let zc = spec.endless.zone_chunks.max(1) as usize;
        if (pi + 1).is_multiple_of(zc) && !spec.landmarks.pieces.is_empty() {
            let ordinal = (pi + 1) / zc - 1;
            if let Some(lm) = chunk_landmark(spec, pc, ordinal, &foreign) {
                let piece = &spec.landmarks.pieces[ordinal % spec.landmarks.pieces.len()];
                let lbox = landmark_aabb(piece, lm.pos);
                foreign.push(lbox);
                prev_landmark = Some((pi, lbox));
                let mut d2 = lm;
                d2.pos = add3(d2.pos, pc.origin);
                out.landmarks.push((d2, src.stage));
            }
        }
        for (d, stage_idx) in chunk_dressing(spec, pc, &foreign, zone) {
            let boxes = decor_solids(&d, &sdef.platforms);
            out.decor_solid.push(!boxes.is_empty());
            for mut b in boxes {
                b.center = add3(b.center, pc.origin);
                solids.push((b, pi, stage_idx, zone));
            }
            let mut d2 = d;
            d2.pos = add3(d2.pos, pc.origin);
            out.decor.push((d2, stage_idx));
        }
    }
    out.drawn_platforms = out.stage.platforms.len();
    // A solid that overhangs a mover lane anywhere in the
    // window — including a NEIGHBOURING chunk's ferry, which
    // is the tower log flare's case — yields to the lane and
    // stays visual-only in this assembly (see
    // `mover_swept_volumes`). The item's `decor_solid` flag
    // stays set: it still belongs to the solid class, so it
    // keeps its tier-thinning exemption.
    let vols = mover_swept_volumes(&out.stage.platforms);
    for (b, pi, st, zn) in solids {
        if solid_yields(&b, &vols) {
            continue;
        }
        out.stage.platforms.push(b);
        out.platform_chunk.push(pi);
        out.platform_source.push(st);
        out.platform_zone.push(zn);
    }
    out
}

// ------------------------------------------------- generated dressing ----
//
// The rich pass: every chunk also grows dressing its stage
// file never declared — grass and flower accents on its pads,
// floating islets beside the route, a rock or stump hanging
// below. Placement is a pure function of the placed chunk
// (seeded by its source and origin, both bit-stable across
// window rebuilds, so a rebase redraws the identical set), and
// every item is placed under the discipline the checkpoint
// crystals follow: the route stays clear, provably. The
// generator checks each candidate against the stage's test
// path and platform boxes; `generated_dressing_stays_off_the_route`
// re-checks its output. Dressing is visual only — with one
// exception: a hard item standing on a pad (a pad-accent
// rock) earns a collider via `decor_solids`, appended to the
// assembled stage after the course platforms. The assembler's
// joint guarantees are untouched either way.

/// Every model a chunk can grow. The palette is fixed so
/// `build_doc` can declare all of it from frame 1 (the
/// first-occurrence rule), whatever the course deals next.
const DRESSING_MODELS: &[&str] = &[
    "kk_grass1.glb",
    "kk_grass2.glb",
    "ur_grass.glb",
    "ur_flowers_red.glb",
    "ur_flowers_yellow.glb",
    "kk_bush1.glb",
    "kk_bush2.glb",
    "ur_mushroom.glb",
    "kk_rock1.glb",
    "kk_rock3.glb",
    "cliff.glb",
    "crystal2.glb",
    "ur_stump.glb",
    "kk_tree1.glb",
    "kk_tree3.glb",
    "rb_round.glb",
    "rb_cherry.glb",
    "rb_pine.glb",
    "rb_spruce.glb",
    "rb_oak.glb",
];

/// A dressing model's placement shape at scale 1, from its
/// GLB bounds: (XZ radius, top above the origin, skirt below
/// the origin) in metres.
fn dress_dims(glb: &str) -> (f32, f32, f32) {
    match glb {
        "kk_grass1.glb" => (0.19, 0.56, 0.02),
        "kk_grass2.glb" => (0.15, 0.92, 0.03),
        "ur_grass.glb" => (0.18, 0.42, 0.0),
        "ur_flowers_red.glb" => (0.15, 0.46, 0.0),
        "ur_flowers_yellow.glb" => (0.12, 0.47, 0.0),
        "kk_bush1.glb" => (0.18, 0.22, 0.0),
        "kk_bush2.glb" => (0.37, 0.53, 0.0),
        "ur_mushroom.glb" => (0.23, 0.27, 0.0),
        "kk_rock1.glb" => (0.42, 0.54, 0.0),
        "kk_rock3.glb" => (0.67, 0.39, 0.47),
        "cliff.glb" => (8.3, 7.95, 1.21),
        "crystal2.glb" => (0.92, 1.62, 0.25),
        "ur_stump.glb" => (0.74, 0.44, 0.0),
        "kk_tree1.glb" => (2.25, 3.9, 0.26),
        "kk_tree3.glb" => (2.19, 3.25, 0.26),
        "rb_round.glb" => (2.4, 6.0, 0.0),
        "rb_cherry.glb" => (2.9, 5.5, 0.0),
        "rb_pine.glb" => (5.5, 12.0, 0.0),
        "rb_spruce.glb" => (4.2, 11.0, 0.0),
        "rb_oak.glb" => (4.1, 7.5, 0.0),
        _ => (0.5, 0.5, 0.0),
    }
}

/// The box a dressing item occupies at `pos`/`scale`.
/// An axis-aligned box: (min, max) corners.
type Aabb = ([f32; 3], [f32; 3]);

fn dress_aabb(glb: &str, pos: [f32; 3], scale: f32) -> ([f32; 3], [f32; 3]) {
    let (r, top, below) = dress_dims(glb);
    (
        [
            pos[0] - r * scale,
            pos[1] - below * scale,
            pos[2] - r * scale,
        ],
        [pos[0] + r * scale, pos[1] + top * scale, pos[2] + r * scale],
    )
}

// ------------------------------------------------------- solid decor ----
//
// Saka's device pass on the confusion build (2026-11-28):
// strafing sideways on a pad, he walked straight through the
// fallen tree lying on it (「横移動のときに倒れた木をすり
// 抜けてた」). Root cause: decor — authored and generated
// alike — was visual only; the collision stage is built from
// the platform list alone, so nothing a stage dresses itself
// with could stop the body. (Not a lateral-tunnelling bug:
// the part's side pass was never given a box to push against.)
//
// The fix is the class, not the one tree: a decor item whose
// model is a hard object (the table below) AND whose
// footprint stands on a static platform's top — where the
// player can stand, so the player can reach it — earns real
// collider boxes in the collision stage. Everything else
// stays pass-through, deliberately:
// - soft growth (grass, flowers, ferns, bushes, mushrooms)
//   is meant to be brushed through;
// - the floating islets' trees, the under-hangers and the
//   landmarks stand off every platform by their placement
//   rules, so the rests-on gate never fires for them — a
//   flyer crossing an islet crown mid-air is the dressing
//   convention, not this bug;
// - a mover's deck never qualifies: its dressing would need
//   a moving collider, and no stage dresses a mover.

/// One collider part of a solid decor item, in the item's
/// local frame (before scale and yaw): centre offset (dx, dz)
/// from the item's origin, half extents (hx, hz), and the
/// box's height above the item's base. Long parts (the fallen
/// trunk) come in segments, so each segment's yaw-rotated
/// AABB hugs the wood instead of ballooning at the corners.
struct SolidPart {
    d: [f32; 2],
    half: [f32; 2],
    height: f32,
}

/// The hard decor models and their parts, from the GLBs'
/// measured bounds (the `dress_dims` method). Standing trees
/// earn a trunk disc only — the canopy stays soft; the disc
/// is tall enough that a jump cannot step over it, low
/// enough that a flight tops it and lands on the trunk.
fn solid_parts(name: &str) -> Option<&'static [SolidPart]> {
    Some(match name {
        // The fallen trunk (SM_Env_Log_01, measured
        // 2026-11-28): ~2.5 m thick, lying along local Z —
        // the trunk run from -5.1 to 2.0 in three segments,
        // then the root flare at the +Z end (5.3 m wide,
        // 3.4 m at its peak).
        "log.glb" => &[
            SolidPart {
                d: [-0.05, -3.9],
                half: [1.30, 1.20],
                height: 2.4,
            },
            SolidPart {
                d: [-0.05, -1.55],
                half: [1.30, 1.20],
                height: 2.4,
            },
            SolidPart {
                d: [-0.05, 0.8],
                half: [1.30, 1.20],
                height: 2.4,
            },
            SolidPart {
                d: [-0.25, 2.9],
                half: [2.60, 0.95],
                height: 2.6,
            },
        ],
        "kk_tree1.glb" | "kk_tree2.glb" | "kk_tree3.glb" => &[SolidPart {
            d: [0.0, 0.0],
            half: [0.30, 0.30],
            height: 1.6,
        }],
        "rb_round.glb" | "rb_birch.glb" | "rb_cherry.glb" | "rb_oak.glb" | "rb_pine.glb"
        | "rb_spruce.glb" => &[SolidPart {
            d: [0.0, 0.0],
            half: [0.28, 0.28],
            height: 1.6,
        }],
        // The pad-accent rock: its whole squat body (bounds
        // 0.58 x 0.54 x 0.61 at scale 1).
        "kk_rock1.glb" => &[SolidPart {
            d: [0.0, 0.0],
            half: [0.32, 0.32],
            height: 0.54,
        }],
        _ => return None,
    })
}

/// The collider boxes a decor item earns (possibly none), in
/// the same frame as `platforms` — the item's stage-local
/// frame; the assembler offsets the result like everything
/// else. The rests-on gate: some part's yaw-rotated footprint
/// must overlap a STATIC platform whose top sits within
/// 0.35 m of the item's base height — the item stands where
/// the player can stand.
fn decor_solids(d: &DecorDef, platforms: &[PlatformDef]) -> Vec<Platform> {
    let name = d.glb.rsplit('/').next().unwrap_or(&d.glb);
    let Some(parts) = solid_parts(name) else {
        return Vec::new();
    };
    let (sin, cos) = (d.yaw.sin(), d.yaw.cos());
    // A part's placed box (centre xz, half xz), under the
    // renderer's yaw (a Y rotation: x' = x cos + z sin,
    // z' = -x sin + z cos — `Quat::from_rotation_y`).
    let part_box = |p: &SolidPart| {
        let (dx, dz) = (p.d[0] * d.scale, p.d[1] * d.scale);
        let c = (
            d.pos[0] + dx * cos + dz * sin,
            d.pos[2] - dx * sin + dz * cos,
        );
        let (hx, hz) = (p.half[0] * d.scale, p.half[1] * d.scale);
        let half = (
            hx * cos.abs() + hz * sin.abs(),
            hx * sin.abs() + hz * cos.abs(),
        );
        (c, half)
    };
    let stands = platforms.iter().any(|p| {
        if p.kind != "static" {
            return false;
        }
        let top = p.center[1] + p.size[1] * 0.5;
        if (d.pos[1] - top).abs() > 0.35 {
            return false;
        }
        parts.iter().any(|part| {
            let (c, half) = part_box(part);
            (c.0 - p.center[0]).abs() < half.0 + p.size[0] * 0.5
                && (c.1 - p.center[2]).abs() < half.1 + p.size[2] * 0.5
        })
    });
    if !stands {
        return Vec::new();
    }
    parts
        .iter()
        .map(|part| {
            let (c, half) = part_box(part);
            let height = part.height * d.scale;
            Platform {
                center: [c.0, d.pos[1] + height * 0.5, c.1],
                size: [half.0 * 2.0, height, half.1 * 2.0],
                one_way: false,
                motion: None,
            }
        })
        .collect()
}

/// A platform's swept box: its resting box grown over every
/// centre its motion visits, so dressing checks respect the
/// movers' whole travel, not one instant of it.
/// The swept volumes of every mover in a platform list, as
/// AABBs ([min], [max]) expanded by the rider's body (radius
/// around the deck, full height above it). A decor solid may
/// never intersect one: a rider carried through the lane has
/// no way around a wall over the deck, so a solid that
/// overhangs a mover lane yields to the lane and stays
/// visual-only in that assembly. This is not hypothetical —
/// the tower's fallen tree stands on an island beside the
/// joint, and its root flare reaches over the PREVIOUS
/// chunk's ferry lane when the chunks join that way; with
/// the flare solid, the side pass pinned the rider against
/// it, the deck slid out from under them, and the joint
/// turned impassable (the clearability tests caught it).
/// The yield is per-box: only the offending box is dropped,
/// and in an assembly without that mover the same prop is
/// fully solid.
fn mover_swept_volumes(platforms: &[Platform]) -> Vec<([f32; 3], [f32; 3])> {
    let mut vols = Vec::new();
    for p in platforms {
        let Some(m) = &p.motion else { continue };
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for pt in &m.points {
            for a in 0..3 {
                lo[a] = lo[a].min(pt[a] - p.size[a] * 0.5);
                hi[a] = hi[a].max(pt[a] + p.size[a] * 0.5);
            }
        }
        lo[0] -= 0.4;
        lo[2] -= 0.4;
        hi[0] += 0.4;
        hi[2] += 0.4;
        hi[1] += 1.5;
        vols.push((lo, hi));
    }
    vols
}

/// True when a solid box intersects any of the mover swept
/// volumes (see `mover_swept_volumes`).
fn solid_yields(b: &Platform, vols: &[([f32; 3], [f32; 3])]) -> bool {
    vols.iter().any(|(lo, hi)| {
        (0..3)
            .all(|a| b.center[a] - b.size[a] * 0.5 < hi[a] && b.center[a] + b.size[a] * 0.5 > lo[a])
    })
}

/// Drop every solid box that intersects a mover's swept
/// volume (see `mover_swept_volumes`).
fn yield_solids_to_movers(solids: Vec<Platform>, platforms: &[Platform]) -> Vec<Platform> {
    let vols = mover_swept_volumes(platforms);
    if vols.is_empty() {
        return solids;
    }
    solids
        .into_iter()
        .filter(|b| !solid_yields(b, &vols))
        .collect()
}

fn plat_swept_aabb(p: &PlatformDef) -> ([f32; 3], [f32; 3]) {
    let mut lo = p.center;
    let mut hi = p.center;
    let grow = |c: [f32; 3], lo: &mut [f32; 3], hi: &mut [f32; 3]| {
        for i in 0..3 {
            lo[i] = lo[i].min(c[i] - p.size[i] * 0.5);
            hi[i] = hi[i].max(c[i] + p.size[i] * 0.5);
        }
    };
    grow(p.center, &mut lo, &mut hi);
    for pt in &p.path {
        grow(*pt, &mut lo, &mut hi);
    }
    (lo, hi)
}

fn aabb_overlap(a: ([f32; 3], [f32; 3]), b: ([f32; 3], [f32; 3]), pad: f32) -> bool {
    (0..3).all(|i| a.0[i] - pad <= b.1[i] && b.0[i] - pad <= a.1[i])
}

/// XZ distance from a point to the stage's test path (the
/// route the baseline walks — the corridor dressing must
/// never crowd).
fn path_dist_xz(path: &[[f32; 3]], x: f32, z: f32) -> f32 {
    let mut best = f32::INFINITY;
    for w in path.windows(2) {
        let (ax, az) = (w[0][0], w[0][2]);
        let (bx, bz) = (w[1][0], w[1][2]);
        let (dx, dz) = (bx - ax, bz - az);
        let l2 = dx * dx + dz * dz;
        let t = if l2 > 1e-9 {
            (((x - ax) * dx + (z - az) * dz) / l2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (px, pz) = (ax + dx * t, az + dz * t);
        best = best.min(((x - px).powi(2) + (z - pz).powi(2)).sqrt());
    }
    if path.len() == 1 {
        best = ((x - path[0][0]).powi(2) + (z - path[0][2]).powi(2)).sqrt();
    }
    best
}

/// A dressing item's fixed rank in the tier-thinning order
/// (the hash order FPS dark's scatter uses): an item draws
/// when its rank is under the active density, so the kept set
/// only ever shrinks as tiers drop, and prop ids keep their
/// stream index at every tier.
fn dress_rank(i: usize) -> f32 {
    let r = (i as u32).wrapping_mul(0x9E37_79B1);
    ((r >> 9) & 0x7FFF) as f32 / 32768.0
}

fn chunk_seed(pc: &PlacedChunk) -> u32 {
    let mut h = 0x9e37_79b9u32 ^ (pc.source as u32).wrapping_mul(0x85eb_ca6b);
    for c in pc.origin {
        h ^= c.to_bits().wrapping_mul(0x27d4_eb2d);
        h = h.wrapping_mul(0x1656_6171);
    }
    h | 1
}

/// Pad accents: (model, scale range). Small, low, cheerful —
/// they dress a pad's shoulders without touching the read of
/// the route (none stands taller than ~1.3 m, and the path
/// clearance below keeps them out of the running line).
const DRESS_ACCENTS: &[(&str, f32, f32)] = &[
    ("kk_grass1.glb", 1.5, 2.3),
    ("kk_grass2.glb", 1.1, 1.6),
    ("ur_grass.glb", 1.8, 2.6),
    ("ur_flowers_red.glb", 1.4, 2.0),
    ("ur_flowers_yellow.glb", 1.4, 2.0),
    ("kk_bush1.glb", 2.2, 3.0),
    ("kk_bush2.glb", 1.4, 2.0),
    ("ur_mushroom.glb", 1.2, 1.8),
    ("kk_rock1.glb", 1.2, 1.8),
];

/// Islet trees: (model, scale range).
const DRESS_TREES: &[(&str, f32, f32)] = &[
    ("kk_tree1.glb", 1.2, 1.7),
    ("kk_tree3.glb", 1.2, 1.7),
    ("rb_round.glb", 1.0, 1.4),
    ("rb_cherry.glb", 1.0, 1.4),
    ("rb_oak.glb", 0.9, 1.2),
    ("rb_pine.glb", 0.8, 1.1),
    ("rb_spruce.glb", 0.8, 1.1),
];

/// Grow one placed chunk's dressing, in chunk-local space
/// (the assembler adds the origin). Pure: the same placed
/// chunk grows the identical set on every rebuild.
/// The swept platform boxes of the chunks either side of
/// `placed[pi]`, translated into `placed[pi]`'s local frame.
/// Chunk-local placement that ignores them grows dressing
/// onto the neighbour's entry pad (measured on the first
/// rich build: a spruce 1.3 m in front of a chunk entry,
/// 5.4 m clear of every pad its own chunk knew about).
fn foreign_boxes(
    spec: &ForestObbySpec,
    placed: &[PlacedChunk],
    pi: usize,
) -> Vec<([f32; 3], [f32; 3])> {
    let origin = placed[pi].origin;
    let mut out = Vec::new();
    for ni in [pi.wrapping_sub(1), pi + 1] {
        let Some(npc) = placed.get(ni) else { continue };
        let nsdef = &spec.stages[spec.chunks[npc.source].stage];
        let shift = [
            npc.origin[0] - origin[0],
            npc.origin[1] - origin[1],
            npc.origin[2] - origin[2],
        ];
        for p in &nsdef.platforms {
            let (mn, mx) = plat_swept_aabb(p);
            out.push((add3(mn, shift), add3(mx, shift)));
        }
    }
    out
}

/// Dressing categories for the zone weight tables, parallel
/// to `DRESS_ACCENTS` / `DRESS_TREES`. Accent categories:
/// 0 grass, 1 flower, 2 mushroom, 3 bush, 4 rock. Tree
/// categories: 0 leafy, 1 cherry, 2 pine.
const ACCENT_CATS: [usize; 9] = [0, 0, 0, 1, 1, 3, 3, 2, 4];
const TREE_CATS: [usize; 7] = [0, 0, 0, 1, 0, 2, 2];

/// A weighted pick over a dressing palette: an entry's weight
/// is its category's zone weight shared evenly by the
/// category's entries, so an all-ones zone reproduces the
/// original uniform pick.
fn pick_weighted<'a, T>(rng: &mut Rng, items: &'a [T], cats: &[usize], weights: &[f32]) -> &'a T {
    let mut counts = [0usize; 8];
    for c in cats {
        counts[*c] += 1;
    }
    let w = |i: usize| weights[cats[i]] / counts[cats[i]].max(1) as f32;
    let total: f32 = (0..items.len()).map(&w).sum();
    let mut roll = rng.unit() * total.max(1e-6);
    for (i, item) in items.iter().enumerate() {
        let wi = w(i);
        if wi <= 0.0 {
            continue; // a zero-weight category never wins
        }
        roll -= wi;
        if roll <= 0.0 {
            return item;
        }
    }
    items
        .iter()
        .enumerate()
        .find(|(i, _)| w(*i) > 0.0)
        .map(|(_, item)| item)
        .expect("a palette with a positive weight")
}

/// The landmark models, declared from frame 1 like the
/// dressing palette (the first-occurrence rule): a zone
/// boundary must never pay a first-appearance hitch.
const LANDMARK_MODELS: [&str; 4] = [
    "tree_giant.glb",
    "mushroom_group.glb",
    "crystal.glb",
    "archway.glb",
];

/// A landmark piece's world box at a placement (chunk-local).
fn landmark_aabb(piece: &LandmarkPiece, pos: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let r = piece.radius * piece.scale;
    (
        [pos[0] - r, pos[1] - piece.below * piece.scale, pos[2] - r],
        [pos[0] + r, pos[1] + piece.top * piece.scale, pos[2] + r],
    )
}

/// The landmark for a zone boundary ending at chunk `pc`
/// (chunk-local frame, like `chunk_dressing`): one piece from
/// the table, cycling by boundary `ordinal`, standing beside
/// the route near the chunk's exit under the dressing
/// discipline — its box clears every platform of its own and
/// the neighbour chunks by the camera-corridor pad (1.5 m),
/// it keeps the route-distance rule, and it stands within
/// the data's visibility cap of the exit point so the runner
/// sees it coming for the whole boundary chunk. The side
/// alternates by ordinal; when a slot is blocked the piece
/// tries the other side, then both sides further out, and
/// only then gives up (the course never waits for decor).
fn chunk_landmark(
    spec: &ForestObbySpec,
    pc: &PlacedChunk,
    ordinal: usize,
    foreign: &[([f32; 3], [f32; 3])],
) -> Option<DecorDef> {
    let pieces = &spec.landmarks.pieces;
    if pieces.is_empty() {
        return None;
    }
    let piece = &pieces[ordinal % pieces.len()];
    let src = spec.chunks[pc.source];
    let sdef = &spec.stages[src.stage];
    let wp = *sdef.path.last()?;
    let boxes: Vec<([f32; 3], [f32; 3])> = sdef.platforms.iter().map(plat_swept_aabb).collect();
    let blocked = |b: ([f32; 3], [f32; 3])| {
        boxes.iter().any(|p| aabb_overlap(b, *p, 1.5))
            || foreign.iter().any(|p| aabb_overlap(b, *p, 1.5))
    };
    let mut rng = Rng::new(chunk_seed(pc) ^ 0x4C4D_4B21);
    let r_eff = piece.radius * piece.scale;
    let first_side = if ordinal.is_multiple_of(2) { 1.0 } else { -1.0 };
    for (side, extra) in [
        (first_side, 0.0),
        (-first_side, 0.0),
        (first_side, 8.0),
        (-first_side, 8.0),
    ] {
        let off = r_eff + 2.2 + rng.range(0.0, 3.0) + extra;
        let pos = [
            wp[0] + side * off,
            wp[1] - piece.sink,
            wp[2] + rng.range(-2.0, 2.0),
        ];
        let d_exit = ((pos[0] - sdef.goal[0]).powi(2) + (pos[2] - sdef.goal[2]).powi(2)).sqrt();
        if d_exit > spec.landmarks.max_offset_m {
            continue;
        }
        if path_dist_xz(&sdef.path, pos[0], pos[2]) < r_eff + 1.5 {
            continue;
        }
        if blocked(landmark_aabb(piece, pos)) {
            continue;
        }
        let yaw = if piece.glb == "archway.glb" {
            0.0 // the gate reads face-on from the course
        } else {
            rng.range(0.0, std::f32::consts::TAU)
        };
        return Some(DecorDef {
            glb: format!("{EF_DIR}/{}", piece.glb),
            pos,
            scale: piece.scale,
            yaw,
        });
    }
    None
}

fn chunk_dressing(
    spec: &ForestObbySpec,
    pc: &PlacedChunk,
    foreign: &[([f32; 3], [f32; 3])],
    zone: usize,
) -> Vec<(DecorDef, usize)> {
    let src = spec.chunks[pc.source];
    let sdef = &spec.stages[src.stage];
    let zone_def = &spec.zones[zone % spec.zones.len().max(1)];
    let mut rng = Rng::new(chunk_seed(pc));
    let mut out: Vec<(DecorDef, usize)> = Vec::new();
    let boxes: Vec<([f32; 3], [f32; 3])> = sdef.platforms.iter().map(plat_swept_aabb).collect();
    let blocked = |b: ([f32; 3], [f32; 3]), pad: f32| {
        boxes.iter().any(|p| aabb_overlap(b, *p, pad))
            || foreign.iter().any(|p| aabb_overlap(b, *p, pad))
    };
    let mk = |glb: &str, pos: [f32; 3], scale: f32, yaw: f32| DecorDef {
        glb: format!("{EF_DIR}/{glb}"),
        pos,
        scale,
        yaw,
    };

    // -- Pad accents: on static pads only (a mover's deck and
    // the one-way slats stay bare), set into the pad's top,
    // clear of the route, the checkpoints and their crystals.
    let mut accent_pts: Vec<(f32, f32)> = Vec::new();
    let crystal_spots: Vec<(f32, f32)> = sdef
        .checkpoints
        .iter()
        .enumerate()
        .map(|(i, cp)| {
            let off = sdef
                .crystal_offsets
                .get(i)
                .copied()
                .unwrap_or([0.0, 0.0, 0.45]);
            (cp[0] + off[0], cp[2] + off[1])
        })
        .collect();
    for p in &sdef.platforms {
        if accent_pts.len() >= 12 {
            break;
        }
        if p.kind != "static" {
            continue;
        }
        let top = p.center[1] + p.size[1] * 0.5;
        let tries = ((p.size[0] * p.size[2] / 7.0) as usize).clamp(1, 5);
        for _ in 0..tries {
            if accent_pts.len() >= 12 {
                break;
            }
            let (glb, lo, hi) = *pick_weighted(
                &mut rng,
                DRESS_ACCENTS,
                &ACCENT_CATS,
                &zone_def.accent_weights,
            );
            let scale = rng.range(lo, hi);
            let (r, _, _) = dress_dims(glb);
            let margin = 0.35 + r * scale;
            let x = p.center[0] + rng.range(-0.5, 0.5) * (p.size[0] - 2.0 * margin).max(0.0);
            let z = p.center[2] + rng.range(-0.5, 0.5) * (p.size[2] - 2.0 * margin).max(0.0);
            if path_dist_xz(&sdef.path, x, z) < 1.25 {
                continue;
            }
            let near = |q: [f32; 3]| ((x - q[0]).powi(2) + (z - q[2]).powi(2)).sqrt() < 1.6;
            if sdef.checkpoints.iter().any(|c| near(*c)) || near(sdef.spawn) || near(sdef.goal) {
                continue;
            }
            if crystal_spots
                .iter()
                .any(|c| ((x - c.0).powi(2) + (z - c.1).powi(2)).sqrt() < 1.2)
            {
                continue;
            }
            if accent_pts
                .iter()
                .any(|q| ((x - q.0).powi(2) + (z - q.1).powi(2)).sqrt() < 0.9)
            {
                continue;
            }
            accent_pts.push((x, z));
            let yaw = rng.range(0.0, std::f32::consts::TAU);
            out.push((mk(glb, [x, top, z], scale, yaw), src.stage));
        }
    }

    // -- Floating islets: a rock adrift beside the route with
    // a tree or two on top, its crown a little below the
    // running line. Two attempts per chunk; an attempt that
    // would touch a platform (or the other islet) is dropped.
    let centroid = {
        let n = sdef.platforms.len().max(1) as f32;
        let (mut sx, mut sz) = (0.0f32, 0.0f32);
        for p in &sdef.platforms {
            sx += p.center[0];
            sz += p.center[2];
        }
        (sx / n, sz / n)
    };
    let mut islet_boxes: Vec<([f32; 3], [f32; 3])> = Vec::new();
    for attempt in 0..2 {
        if sdef.path.len() < 2 {
            break;
        }
        let wi = 1 + (rng.next_u32() as usize) % (sdef.path.len() - 1);
        let wp = sdef.path[wi.min(sdef.path.len() - 1)];
        let (mut dx, mut dz) = (wp[0] - centroid.0, wp[2] - centroid.1);
        let dl = (dx * dx + dz * dz).sqrt();
        if dl < 0.5 {
            dx = if attempt == 0 { 1.0 } else { -1.0 };
            dz = 0.0;
        } else {
            dx /= dl;
            dz /= dl;
        }
        let (rock, rscale) = if rng.unit() < 0.5 {
            ("cliff.glb", rng.range(1.05, 1.35))
        } else {
            ("kk_rock3.glb", rng.range(5.0, 7.0))
        };
        let (rr, rtop, _) = dress_dims(rock);
        let dist = rr * rscale + 5.5 + rng.range(0.0, 5.0);
        let (cx, cz) = (wp[0] + dx * dist, wp[2] + dz * dist);
        if path_dist_xz(&sdef.path, cx, cz) < rr * rscale + 2.5 {
            continue;
        }
        let top_y = wp[1] - rng.range(0.6, 2.6);
        let cy = top_y - rtop * rscale;
        let rock_box = dress_aabb(rock, [cx, cy, cz], rscale);
        if blocked(rock_box, 0.4) || islet_boxes.iter().any(|b| aabb_overlap(rock_box, *b, 1.0)) {
            continue;
        }
        islet_boxes.push(rock_box);
        let yaw = rng.range(0.0, std::f32::consts::TAU);
        out.push((mk(rock, [cx, cy, cz], rscale, yaw), src.stage));
        // Trees on the crown, each checked against the course.
        let ntree = 1 + (rng.next_u32() % 2) as usize;
        for _ in 0..ntree {
            let (tree, tlo, thi) =
                *pick_weighted(&mut rng, DRESS_TREES, &TREE_CATS, &zone_def.tree_weights);
            let ts = rng.range(tlo, thi);
            let tx = cx + rng.range(-0.3, 0.3) * rr * rscale;
            let tz = cz + rng.range(-0.3, 0.3) * rr * rscale;
            let tpos = [tx, top_y - 0.15, tz];
            // A crown tree keeps a wide berth: its AABB must
            // clear every platform by 1.5 m, not the small
            // items' 0.25 — the follow camera trails ~8 m
            // behind the runner, and a crown hugging the pads
            // fills the frame and hides the next platform
            // (seen on the first rich build's drive shots).
            if blocked(dress_aabb(tree, tpos, ts), 1.5) {
                continue;
            }
            let yaw = rng.range(0.0, std::f32::consts::TAU);
            out.push((mk(tree, tpos, ts, yaw), src.stage));
        }
        // A sparkle or a tuft on the crown.
        let roll = rng.unit();
        if roll < 0.35 {
            let gpos = [
                cx + rng.range(-0.4, 0.4) * rr * rscale,
                top_y - 0.05,
                cz + rng.range(-0.4, 0.4) * rr * rscale,
            ];
            let gs = rng.range(1.8, 2.4);
            if !blocked(dress_aabb("kk_grass1.glb", gpos, gs), 0.25) {
                out.push((mk("kk_grass1.glb", gpos, gs, 0.0), src.stage));
            }
        } else if roll < 0.35 + zone_def.crown_crystal {
            let cpos = [
                cx + rng.range(-0.35, 0.35) * rr * rscale,
                top_y - 0.1,
                cz + rng.range(-0.35, 0.35) * rr * rscale,
            ];
            let cs = rng.range(0.45, 0.7);
            if !blocked(dress_aabb("crystal2.glb", cpos, cs), 0.25) {
                out.push((mk("crystal2.glb", cpos, cs, 0.0), src.stage));
            }
        }
    }

    // -- An under-hanger: a rock or stump adrift below the
    // route, for the look down during a fall.
    if rng.unit() < 0.85 && sdef.path.len() >= 2 {
        let wi = 1 + (rng.next_u32() as usize) % (sdef.path.len() - 1);
        let wp = sdef.path[wi.min(sdef.path.len() - 1)];
        let (kind, ks) = if rng.unit() < 0.5 {
            ("kk_rock3.glb", rng.range(3.0, 4.2))
        } else {
            ("ur_stump.glb", rng.range(1.6, 2.3))
        };
        let hpos = [
            wp[0] + rng.range(-3.0, 3.0),
            wp[1] - rng.range(4.5, 7.0),
            wp[2] + rng.range(-3.0, 3.0),
        ];
        if !blocked(dress_aabb(kind, hpos, ks), 0.5)
            && !islet_boxes
                .iter()
                .any(|b| aabb_overlap(dress_aabb(kind, hpos, ks), *b, 0.5))
        {
            let yaw = rng.range(0.0, std::f32::consts::TAU);
            out.push((mk(kind, hpos, ks, yaw), src.stage));
        }
    }
    out
}

// ---------------------------------------------------------------- kit ----

use crate::game_core::declare_models;
use crate::game_core::platform3d::Input as PlatformInput;
use crate::game_core::progress::clock;

/// Course-follow camera (2026-11-28): the fastest the assist
/// may turn the view, rad/s — a deliberate pan, far under the
/// player's own drag rate, so convergence reads as the course
/// gently straightening, never as the camera taking over.
const CAM_ALIGN_RATE: f32 = 0.30;
/// Seconds after the last camera input (drag / camera stick)
/// during which the assist stays suspended: a manual aim is
/// the player's for a while, not just while the finger is down.
const CAM_ALIGN_GRACE: f32 = 2.5;
/// Horizontal speed (m/s) the body must be making before the
/// assist engages at all: standing still to look around is
/// never overridden.
const CAM_ALIGN_MIN_SPEED: f32 = 1.2;
/// Metres past a chunk joint over which the course target
/// blends from the previous chunk's direction to the current
/// one's — about one entry pad's depth, so the turn happens
/// on the wide entry ground, after the crossing.
const CAM_ALIGN_BLEND_M: f32 = 8.0;

/// The running kit: the roster and chunk vocabulary from the
/// spec, the body and camera from the part, the flow from
/// `GameFlow`. The endless course lives in `placed` (every chunk
/// placed this run, append-only) with a sliding `window`
/// assembled into `live`; the best distance is kept on the
/// device by the page's save. (`progress` is still carried for
/// save compatibility with the stage-flow builds; the endless
/// flow does not read it.)
#[derive(Debug)]
pub struct ForestObby {
    spec: ForestObbySpec,
    core: Core,
    flow: GameFlow,
    doc: WorldDoc,
    progress: Progress,
    /// Every chunk placed this run, in course order.
    placed: Vec<PlacedChunk>,
    /// The window of `placed` currently assembled into `live`.
    window: std::ops::Range<usize>,
    live: Assembled,
    /// Chunk-picker state (seeded per run).
    rng: Rng,
    /// The assembled stage's spawn: the course start, or the
    /// body's respawn anchor after a window rebase.
    spawn_anchor: [f32; 3],
    /// Placed-chunk index the body is in (last grounded read).
    cur_chunk: usize,
    /// Best in-chunk progress fraction seen (distance scoring).
    chunk_frac: f32,
    /// Metres from the run's start (the score; max-held).
    distance: f32,
    /// Chunks exited (max-held).
    segments: u32,
    /// Best endless distance kept on the device (metres).
    best_endless: u32,
    /// Runs started (varies the course seed per run).
    runs: u32,
    char_idx: usize,
    body: Platformer,
    rig: CameraRig,
    mixers: Vec<AnimMixer>,
    cam_eye: [f32; 3],
    cam_target: [f32; 3],
    /// Title-screen clock (attract orbit, moving platforms on show).
    t: f32,
    /// Seconds of game-over beat left before the result card.
    end_pending: Option<f32>,
    new_record: bool,
    /// Landing squash timer (seconds left).
    squash_t: f32,
    /// Landing one-shot timer + clip name ("land" / "hard_land").
    /// The clips arrive with the cast v4 bakes; until then the
    /// names resolve to the renderer's fallback pose, and the
    /// squash below carries the landing feel.
    land_t: f32,
    land_clip: &'static str,
    // Controls: keys come screen-shaped (x right, y down).
    keys: (f32, f32),
    key_jump: bool,
    key_action: bool,
    walk_jump: bool,
    /// A jump press edge waiting for the next step.
    jump_press: bool,
    finger_id: Option<u32>,
    finger: Option<(f32, f32)>,
    base: (f32, f32),
    jump_id: Option<u32>,
    jump_touch: bool,
    action_id: Option<u32>,
    action_touch: bool,
    /// Camera-orbit drag (right half, off the discs): the
    /// player's own road into the camera yaw. (Slice 1.1 pinned
    /// "the rig never turns itself" after the trailing rig
    /// curved every run and made the player sick; the
    /// course-follow assist below is the one deliberate
    /// exception — it turns toward the *course*, never toward
    /// the body's velocity, and only while the player runs
    /// forward with no camera input live.)
    orbit_id: Option<u32>,
    orbit_last: (f32, f32),
    /// The camera stick (bottom-right quadrant, the cross-title
    /// CAMERA slot — docs/CONTROLS.md): the right thumb's other
    /// road into the same orbit channel. Its base is pinned at
    /// the slot's rest centre (the base-pinning rule); the
    /// finger's travel turns the rig exactly as a drag does.
    cam_id: Option<u32>,
    cam_finger: Option<(f32, f32)>,
    cam_base: (f32, f32),
    cam_last: (f32, f32),
    /// Course-follow suspension: seconds left during which the
    /// camera assist (see `step_sim`) stays out of the player's
    /// way. Refreshed by every camera input (drag / camera
    /// stick, press through release), so a manual aim always
    /// wins while it is made and for a grace period after.
    cam_align_hold: f32,
    size: Cell<(f32, f32)>,
    lang_ja: bool,
    /// The graphics tier's `atmo` knob (`quality.rs`), fed by
    /// `KitHost::quality_hints`. Defaults to the max tier's
    /// value so a doc built before the page installs a tier
    /// (and every native test) is the full scene. Picture only:
    /// it thins the dressing stream in `build_doc`; the sim
    /// never reads it — collision walks the stage, not the doc.
    hint_atmo: f32,
    /// The zone ordinal the runner is currently in (announced
    /// by the boundary toast). Tracked against `cur_chunk` in
    /// the step; purely presentational.
    zone_ordinal: usize,
    /// Seconds left on the zone toast.
    zone_toast_t: f32,
}

impl ForestObby {
    pub fn new(spec: ForestObbySpec) -> Self {
        let mut flow = GameFlow::new(spec.id.clone());
        flow.title = spec.title.clone();
        flow.tagline = String::new();
        let n_chars = spec.characters.len();
        let (placed, rng) = generate_course(&spec, spec.seed);
        let window = 0..placed.len().min(8);
        let spawn_anchor = placed[0].entry_world(&spec);
        let live = assemble(&spec, &placed, window.clone(), spawn_anchor);
        let first_stage = spec.chunks[0].stage;
        let body = Platformer::new(&live.stage, spec.stages[first_stage].spawn_yaw);
        let rig = CameraRig::new(spec.stages[first_stage].spawn_yaw);
        let mut g = Self {
            progress: Progress::new(spec.stages.len(), "best_secs", Better::Lower),
            spec,
            core: Core::default(),
            flow,
            doc: WorldDoc::default(),
            placed,
            window,
            live,
            rng,
            spawn_anchor,
            cur_chunk: 0,
            chunk_frac: 0.0,
            distance: 0.0,
            segments: 0,
            best_endless: 0,
            runs: 0,
            char_idx: 0,
            body,
            rig,
            mixers: (0..n_chars).map(|_| AnimMixer::new()).collect(),
            cam_eye: [0.0, 3.0, 10.0],
            cam_target: [0.0, 1.0, 0.0],
            t: 0.0,
            end_pending: None,
            new_record: false,
            squash_t: 0.0,
            land_t: 0.0,
            land_clip: "land",
            keys: (0.0, 0.0),
            key_jump: false,
            key_action: false,
            walk_jump: false,
            jump_press: false,
            finger_id: None,
            finger: None,
            base: (0.0, 0.0),
            jump_id: None,
            jump_touch: false,
            action_id: None,
            action_touch: false,
            orbit_id: None,
            orbit_last: (0.0, 0.0),
            cam_id: None,
            cam_finger: None,
            cam_base: (0.0, 0.0),
            cam_last: (0.0, 0.0),
            cam_align_hold: 0.0,
            size: Cell::new((390.0, 844.0)),
            lang_ja: false,
            hint_atmo: 1.4,
            zone_ordinal: 0,
            zone_toast_t: 0.0,
        };
        g.build_doc();
        g
    }

    pub fn from_json(json: &str) -> Result<Self, String> {
        let value: Value =
            serde_json::from_str(json).map_err(|e| format!("forest_obby dump: {e}"))?;
        let spec = match value.get("game") {
            Some(g) => ForestObbySpec::from_value(g)?,
            None => ForestObbySpec::default(),
        };
        let mut g = Self::new(spec);
        if let Some(best) = value.get("best").and_then(|v| v.as_u64()) {
            g.flow.best_score = best as u32;
        }
        // The kept save, handed in as `world.save` by a page with
        // `page.save`: the endless best distance and the
        // last-played character (plus the legacy stage progress,
        // carried but no longer read by the flow). Anything odd
        // just starts fresh. Saves from the stage-flow builds
        // load harmlessly: their keys are a subset of these.
        if let Some(save) = value.get("save") {
            if let Some(p) = save.get("progress") {
                g.progress.load(p);
            }
            if let Some(b) = save.get("endless_best").and_then(|v| v.as_u64()) {
                g.best_endless = b as u32;
            }
            if let Some(id) = save.get("char").and_then(|c| c.as_str()) {
                if let Some(i) = g.spec.characters.iter().position(|c| c.id == id) {
                    g.char_idx = i;
                }
            }
            g.build_doc();
        }
        Ok(g)
    }

    /// The world file this spec ships as (the baked fixture is exactly this).
    pub fn world_value(&self) -> Value {
        let game: Value =
            serde_json::from_str(&serde_json::to_string(&self.spec).unwrap_or_default())
                .unwrap_or_default();
        json!({"version": 1, "genre": GAME_ID, "game": game,
        // The tier override rides in the world value itself,
        // not just the baked file, so a rebake can never
        // drop it (the S1 pattern, hardened): because
        // Tier::apply overwrites unconditionally, max takes
        // the garden's tightened shadow softness (the
        // builtin 2.0 blurs the leaf dapple back flat), and
        // safe's bloom_scale is pinned to 1.0 — the builtin
        // 0.0 there would switch the authored candy bloom
        // off entirely. Mid stays exactly the pre-tier
        // Legacy picture, so the page's auto probe starts
        // from the shipped frame.
        "quality_tiers": {"tiers": {
            "max": {"shadow_softness": 1.4},
            "safe": {"bloom_scale": 1.0}
        }}})
    }

    fn save_json_inner(&self) -> String {
        json!({
            "progress": self.progress.to_value(),
            "endless_best": self.best_endless,
            "char": self.spec.characters[self.char_idx].id,
        })
        .to_string()
    }

    fn stage(&self) -> &Stage {
        &self.live.stage
    }

    fn char(&self) -> &CharacterDef {
        &self.spec.characters[self.char_idx]
    }

    // ---- flow

    /// Rebuild the assembled window. When the body is mid-run
    /// its checkpoint index and ground platform are re-found in
    /// the new assembly — positions are bit-identical (same
    /// placed chunks, same arithmetic), so an exact position
    /// match is the checkpoint and a full-platform match is the
    /// ground. Appending chunks at the far end never shifts
    /// existing indices, so only a rebase needs the remap.
    fn rebuild_live(&mut self, remap_body: bool) {
        let cp_pos = remap_body.then(|| self.body.respawn_point(&self.live.stage));
        let ground = remap_body
            .then(|| {
                self.body
                    .ground
                    .and_then(|g| self.live.stage.platforms.get(g))
            })
            .flatten()
            .cloned();
        self.live = assemble(
            &self.spec,
            &self.placed,
            self.window.clone(),
            self.spawn_anchor,
        );
        if let Some(cp) = cp_pos {
            if let Some(i) = self
                .live
                .stage
                .checkpoints
                .iter()
                .position(|c| dist3(*c, cp) < 0.05)
            {
                self.body.checkpoint = Some(i);
            }
        }
        if let Some(g) = ground {
            self.body.ground = self.live.stage.platforms.iter().position(|p| *p == g);
            if self.body.ground.is_none() {
                self.body.grounded = false;
            }
        }
    }

    /// Keep the course alive around the body: extend the chain
    /// ahead (appending never disturbs the live window), and
    /// rebase the window once the body is deep enough that the
    /// trailing chunks can be dropped.
    fn maintain_course(&mut self) {
        if self.cur_chunk >= self.window.start + 4 {
            let anchor = self.body.respawn_point(&self.live.stage);
            self.spawn_anchor = anchor;
            self.window.start = self.cur_chunk - 1;
            self.rebuild_live(true);
        }
        if self.placed.len() - 1 - self.cur_chunk < 4 {
            extend_placed(&self.spec, &mut self.placed, &mut self.rng, self.cur_chunk);
            self.window.end = self.placed.len();
            self.rebuild_live(false);
        }
    }

    /// Distance/segments from the body's grounded platform and
    /// its progress through the current chunk. Max-held: running
    /// back never shrinks the score.
    fn update_progress(&mut self) {
        if let Some(g) = self.body.ground {
            if let Some(&pc) = self.live.platform_chunk.get(g) {
                self.cur_chunk = pc;
            }
        }
        let entry = self.placed[self.cur_chunk].entry_world(&self.spec);
        let exit = self.placed[self.cur_chunk].exit_world(&self.spec);
        let extent = entry[2] - exit[2];
        let frac = if extent > 0.5 {
            ((entry[2] - self.body.pos[2]) / extent).clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.chunk_frac = self.chunk_frac.max(frac);
        let before: f32 = self.placed[..self.cur_chunk]
            .iter()
            .map(|pc| self.spec.chunks[pc.source].length)
            .sum();
        let cur_len = self.spec.chunks[self.placed[self.cur_chunk].source].length;
        self.distance = self.distance.max(before + self.chunk_frac * cur_len);
        self.segments = self.segments.max(self.cur_chunk as u32);
    }

    /// The course's forward yaw at the body: the direction of
    /// the chunk the body is *on*, adopted gradually over the
    /// first metres after each joint (a smoothstep blend from
    /// the previous chunk's direction). The blend deliberately
    /// lives just past the joint, not across the whole chunk:
    /// pre-turning across a full chunk steered a held-forward
    /// drive off the current chunk's narrow pads before the
    /// joint was ever reached (measured in the convergence
    /// drive test) — the assist must never fight the ground
    /// the player is still standing on. A function of the
    /// course geometry and the body's *position* only — never
    /// of its velocity (that was the slice-1.1 sickness bug:
    /// a velocity target under camera-relative movement is a
    /// positive-feedback spiral; a course target settles).
    fn course_target_yaw(&self) -> f32 {
        fn dir_yaw(spec: &ForestObbySpec, pc: &PlacedChunk) -> f32 {
            let e = pc.entry_world(spec);
            let x = pc.exit_world(spec);
            let (dx, dz) = (x[0] - e[0], x[2] - e[2]);
            if dx.hypot(dz) < 0.5 {
                std::f32::consts::PI
            } else {
                dx.atan2(dz)
            }
        }
        let cur = &self.placed[self.cur_chunk];
        let here = dir_yaw(&self.spec, cur);
        if self.cur_chunk == 0 {
            return here;
        }
        let prev = dir_yaw(&self.spec, &self.placed[self.cur_chunk - 1]);
        let e = cur.entry_world(&self.spec);
        let into = (e[2] - self.body.pos[2]).max(0.0);
        let t0 = (into / CAM_ALIGN_BLEND_M).clamp(0.0, 1.0);
        let t = t0 * t0 * (3.0 - 2.0 * t0);
        prev + crate::game_core::platform3d::wrap_angle(here - prev) * t
    }

    /// Start (or restart) an endless run: a fresh course, seeded
    /// per run so retries are not the same course twice.
    fn start_run(&mut self) {
        self.runs += 1;
        let seed = self
            .spec
            .seed
            .wrapping_add(self.runs.wrapping_mul(0x9e37_79b9));
        let (placed, rng) = generate_course(&self.spec, seed);
        self.placed = placed;
        self.rng = rng;
        self.window = 0..self.placed.len().min(8);
        self.spawn_anchor = self.placed[0].entry_world(&self.spec);
        self.rebuild_live(false);
        self.cur_chunk = 0;
        self.chunk_frac = 0.0;
        self.distance = 0.0;
        self.segments = 0;
        let stage = self.stage().clone();
        let first_stage = self.spec.chunks[0].stage;
        self.body = Platformer::new(&stage, self.spec.stages[first_stage].spawn_yaw);
        self.rig = CameraRig::new(self.spec.stages[first_stage].spawn_yaw);
        self.end_pending = None;
        self.new_record = false;
        self.squash_t = 0.0;
        self.land_t = 0.0;
        // The run starts in zone 1, and says so.
        self.zone_ordinal = 0;
        self.zone_toast_t = 2.6;
        self.release_controls();
        self.core = Core::default();
        self.core.stats.alive = true;
        self.flow.enter_play();
    }

    pub fn confirm(&mut self) {
        match self.flow.phase {
            FlowPhase::Title => self.start_run(),
            FlowPhase::Result => self.start_run(),
            FlowPhase::Pause => self.flow.resume(),
            FlowPhase::Play => {}
        }
    }

    pub fn show_title(&mut self) {
        self.flow.show_title();
        self.core.stats.alive = true;
        self.release_controls();
        // The title view shows the course head again.
        self.window.start = 0;
        self.window.end = self.placed.len().min(8);
        self.spawn_anchor = self.placed[0].entry_world(&self.spec);
        self.rebuild_live(false);
        self.cur_chunk = 0;
        self.zone_ordinal = 0;
        self.zone_toast_t = 0.0;
        self.build_doc();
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
        self.action_id = None;
        self.action_touch = false;
        self.orbit_id = None;
        self.cam_id = None;
        self.cam_finger = None;
        self.cam_align_hold = 0.0;
        self.jump_press = false;
    }

    /// The run ends: the score is the distance survived, kept
    /// as the device best when it beats the old one.
    fn finish_run(&mut self) {
        let score = self.distance as u32;
        self.new_record = score > self.best_endless;
        if self.new_record {
            self.best_endless = score;
        }
        self.flow.finish(score, self.segments, "GAME OVER");
    }

    // ---- sim

    fn current_input(&mut self) -> PlatformInput {
        let (w, h) = self.size.get();
        let (sx, sy) = match self.finger {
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
            action_held: self.action_touch || self.key_action,
        };
        self.jump_press = false;
        input
    }

    fn step_sim(&mut self, dt: f32) {
        if let Some(left) = &mut self.end_pending {
            *left -= dt;
            if *left <= 0.0 {
                self.end_pending = None;
                self.finish_run();
                return;
            }
        }
        let ending = self.end_pending.is_some();
        let mut input = self.current_input();
        if ending {
            input = PlatformInput::default();
        }
        let mut stage = self.stage().clone();
        // The kill plane and the fly ceiling follow the body
        // through the course: a fall is measured from the last
        // ground touched, and the ceiling is the current chunk's
        // declared one (in world Y), when it sets one.
        stage.kill_y = self.body.respawn_point(&stage)[1] - 7.0;
        stage.fly_ceiling = self.placed[self.cur_chunk].ceiling_world(&self.spec);
        let ch = self.char();
        let params = ch.params();
        let abilities = ch.abilities.clone();
        let ev = self
            .body
            .step(&stage, &params, &abilities, &self.spec.balance, &input, dt);
        if ev.fell_out {
            // The body teleported to the checkpoint: cut the
            // camera with it instead of gliding across the course.
            self.rig.snap(&self.body);
            if self.body.falls >= self.spec.endless.lives && self.end_pending.is_none() {
                // The last life is gone: a short beat, then the
                // result card. Falls still respawn the body (the
                // part does that itself); input is frozen above.
                self.end_pending = Some(1.2);
            }
        }
        // The landing-speed thresholds track the agility
        // pass's heavier gravity: landing speeds at a given
        // drop height scale with √gravity (×1.3), so the
        // classification — an ordinary jump lands soft, a
        // real fall lands hard — keeps its meaning. The hard
        // line sits at 15.0 rather than a flat ×1.3 of 11.0
        // (14.3): the Jester's higher arc lands a plain jump
        // at 14.5, and 15.0 is still the speed of a ~2 m
        // fall, so genuine drops keep the hard clip.
        if ev.landed && ev.land_speed > 6.5 {
            self.squash_t = 0.18;
        }
        if ev.landed {
            // One-shot landing clips (cast v4 names): a soft
            // touchdown vs a hard one from a real fall.
            if ev.land_speed > 15.0 {
                self.land_clip = "hard_land";
                self.land_t = 0.55;
            } else if ev.land_speed > 4.6 {
                self.land_clip = "land";
                self.land_t = 0.35;
            }
        }
        self.squash_t = (self.squash_t - dt).max(0.0);
        self.land_t = (self.land_t - dt).max(0.0);
        self.maintain_course();
        self.update_progress();
        // Course-follow camera (Saka's pick, 2026-11-28: the
        // camera key and the JUMP disc were being confused, so
        // the right thumb should rarely need the camera stick
        // at all): while the player runs forward and no camera
        // input is live — and for a grace period after the last
        // one — ease the yaw toward the course's forward at a
        // capped, gentle rate. The target is the course (see
        // `course_target_yaw`), never the velocity, so a held
        // stick settles parallel to the course instead of
        // spiralling; a player running *against* the course is
        // left alone, and so is one standing still to look
        // around. Manual orbit always wins: any drag or stick
        // input suspends this outright.
        self.cam_align_hold = (self.cam_align_hold - dt).max(0.0);
        if self.flow.phase == FlowPhase::Play
            && !ending
            && self.cam_id.is_none()
            && self.orbit_id.is_none()
            && self.cam_align_hold <= 0.0
        {
            let (vx, vz) = (self.body.vel[0], self.body.vel[2]);
            if vx.hypot(vz) >= CAM_ALIGN_MIN_SPEED {
                let target = self.course_target_yaw();
                let fwd = [target.sin(), target.cos()];
                if vx * fwd[0] + vz * fwd[1] > 0.0 {
                    let dyaw = crate::game_core::platform3d::wrap_angle(target - self.rig.yaw);
                    let step = dyaw.clamp(-CAM_ALIGN_RATE * dt, CAM_ALIGN_RATE * dt);
                    if step != 0.0 {
                        self.rig.orbit(step);
                    }
                }
            }
        }
        // Zone tracking: crossing into a new zone ordinal
        // raises the boundary toast (a silent colour swap is
        // not a theme change a human can notice).
        let ord = self.spec.zone_ordinal_of_chunk(self.cur_chunk);
        if ord != self.zone_ordinal {
            self.zone_ordinal = ord;
            self.zone_toast_t = 2.6;
        }
        self.zone_toast_t = (self.zone_toast_t - dt).max(0.0);
        // Animation: the hero's clip follows the body; the rest idle.
        // Airborne clips use the cast v4 names — "fly" (looping
        // pose) while flying, "fall" (loop) while dropping, the
        // v3 "jump" on the way up; until the v4 GLBs land, the
        // missing names fall back inside the renderer and the
        // jump clip + landing squash carry the feel.
        let speed = (self.body.vel[0].powi(2) + self.body.vel[2].powi(2)).sqrt();
        let clip = if self.body.flying {
            "fly"
        } else if !self.body.grounded {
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
        for (i, m) in self.mixers.iter_mut().enumerate() {
            if i == self.char_idx {
                m.cross_fade_to(clip, 0.12);
            } else {
                m.cross_fade_to("idle", 0.12);
            }
            m.update(dt);
        }
    }

    fn attract_sim(&mut self, dt: f32) {
        self.t += dt;
        for m in self.mixers.iter_mut() {
            m.cross_fade_to("idle", 0.2);
            m.update(dt);
        }
        // A slow orbit around the course start, where the
        // roster stands in a row.
        let spawn = self.live.stage.spawn;
        let a = self.t * 0.12;
        self.cam_eye = [
            spawn[0] + a.sin() * 8.5,
            spawn[1] + 3.4,
            spawn[2] + a.cos() * 8.5,
        ];
        self.cam_target = [spawn[0], spawn[1] + 1.1, spawn[2]];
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
        // The cross-title standard (`game_core::stick::layout`,
        // docs/CONTROLS.md): both sticks, every title, one size.
        stick::layout::STICK_RADIUS * hud_scale(w, h)
    }

    pub fn touch_ev(&mut self, ev: PointerEvent, w: u32, h: u32) {
        let (w, h) = (w.max(1) as f32, h.max(1) as f32);
        self.size.set((w, h));
        let s = hud_scale(w, h);
        match ev.phase {
            PointerPhase::Begin => {
                if self.flow.phase == FlowPhase::Title {
                    self.title_tap(ev.x, ev.y, w, h);
                    return;
                }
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
                if self.char().has_fly() {
                    let (ac, ar) = fly_layout(w, h);
                    if (ev.x - ac.0).hypot(ev.y - ac.1) <= ar + 14.0 * s && self.action_id.is_none()
                    {
                        self.action_id = Some(ev.id);
                        self.action_touch = true;
                        return;
                    }
                }
                let r = retry_rect(w, h);
                if ev.x >= r[0] && ev.x <= r[0] + r[2] && ev.y >= r[1] && ev.y <= r[1] + r[3] {
                    let stage = self.stage().clone();
                    self.body.reset_to_checkpoint(&stage, false);
                    self.rig.snap(&self.body);
                    return;
                }
                // The camera stick claims the bottom-right
                // quadrant (the CAMERA slot): its base is
                // pinned at the slot's rest centre (the
                // anchored standard, 「土台固定」) — the thumb
                // may fall anywhere in the quadrant and the
                // stick it gets is the one waiting there; its
                // travel feeds the same orbit channel the drag
                // below uses.
                if ev.x >= w * 0.5 && ev.y >= h * 0.5 && self.cam_id.is_none() {
                    self.cam_id = Some(ev.id);
                    self.cam_finger = Some((ev.x, ev.y));
                    self.cam_last = (ev.x, ev.y);
                    self.cam_base = stick::layout::cam_base(w, h);
                    return;
                }
                // Any other right-half press is a camera-orbit
                // drag: the player re-aims by hand, the rig
                // never turns itself.
                if ev.x >= w * 0.5 && self.orbit_id.is_none() {
                    self.orbit_id = Some(ev.id);
                    self.orbit_last = (ev.x, ev.y);
                    return;
                }
                if ev.x < w * 0.5 && self.finger_id.is_none() {
                    self.finger_id = Some(ev.id);
                    self.finger = Some((ev.x, ev.y));
                    // The base is pinned at the MOVE slot's
                    // rest centre (「土台固定」), like the
                    // camera stick opposite.
                    self.base = stick::layout::move_base(w, h);
                }
            }
            PointerPhase::Move => {
                if self.finger_id == Some(ev.id) {
                    self.finger = Some((ev.x, ev.y));
                    // The base does not follow: it is pinned
                    // at the MOVE slot (「土台固定」); only the
                    // knob travels, clamped at the rim by the
                    // draw.
                }
                if self.orbit_id == Some(ev.id) {
                    // Drag right = look right (the dark FPS
                    // camera stick's direction): the view yaw
                    // turns with the finger.
                    let dx = ev.x - self.orbit_last.0;
                    self.orbit_last = (ev.x, ev.y);
                    self.rig.orbit(-dx * self.spec.balance.cam_orbit_rate);
                    self.cam_align_hold = CAM_ALIGN_GRACE;
                }
                if self.cam_id == Some(ev.id) {
                    // The camera stick: the base is pinned at
                    // the CAMERA slot (「土台固定」) while the
                    // finger's travel turns the rig through
                    // the same orbit call the drag makes — one
                    // channel, two roads in.
                    self.cam_finger = Some((ev.x, ev.y));
                    let dx = ev.x - self.cam_last.0;
                    self.cam_last = (ev.x, ev.y);
                    self.rig.orbit(-dx * self.spec.balance.cam_orbit_rate);
                    self.cam_align_hold = CAM_ALIGN_GRACE;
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
                if self.action_id == Some(ev.id) {
                    self.action_id = None;
                    self.action_touch = false;
                }
                if self.orbit_id == Some(ev.id) {
                    self.orbit_id = None;
                    // The grace runs from the release, not from
                    // the last move: the aim stays the player's
                    // for a beat after the finger lifts.
                    self.cam_align_hold = CAM_ALIGN_GRACE;
                }
                if self.cam_id == Some(ev.id) {
                    self.cam_id = None;
                    self.cam_finger = None;
                    self.cam_align_hold = CAM_ALIGN_GRACE;
                }
            }
        }
    }

    /// Title-screen taps: the character chip cycles the roster
    /// (left half back, right half forward). (The endless course
    /// has no stage chip.)
    fn title_tap(&mut self, x: f32, y: f32, w: f32, h: f32) -> bool {
        let r = char_chip_rect(w, h);
        if x >= r[0] && x <= r[0] + r[2] && y >= r[1] && y <= r[1] + r[3] {
            let n = self.spec.characters.len() as i32;
            let dir = if x < r[0] + r[2] * 0.5 { -1 } else { 1 };
            self.char_idx = (self.char_idx as i32 + dir).rem_euclid(n) as usize;
            return true;
        }
        false
    }

    // ---- picture

    /// The graphics-tier knob only the kit can apply
    /// (`quality.rs`): the dressing thins with the tier's
    /// `atmo` share. The doc rebuilds every frame, so a tier
    /// change lands on the next frame by itself. (The tier's
    /// `particles` share has no consumer in this kit yet —
    /// there are no particle systems here to thin.)
    pub fn set_quality_hints(&mut self, atmo: f32, _particles: f32) {
        self.hint_atmo = atmo;
    }

    /// Dressing density for the active tier: the full set is
    /// the max tier's (`atmo` 1.4), and lower tiers keep a
    /// prefix of the dressing stream under a fixed hash order
    /// (the garden's rule, via `dress_rank`), so a thinner
    /// course is the same course with pieces missing — never a
    /// different one. Platforms, checkpoints, the sea and the
    /// backdrop always draw: the course and its depth cue are
    /// not dressing.
    fn density(&self) -> f32 {
        (self.hint_atmo / 1.4).clamp(0.2, 1.0)
    }

    /// The active sky grade: the current chunk's zone, and —
    /// while the body crosses the zone's last chunk — lerped
    /// toward the next zone with a smoothstep of the body's
    /// progress through that chunk, so the sky itself never
    /// hard-cuts at a boundary. (Pad tints and dressing switch
    /// at the joint instead: they belong to chunks, and a chunk
    /// is wholly inside one zone.) Outside Play — title,
    /// result — the grade is the current chunk's zone, plain.
    fn current_grade(&self) -> Grade {
        let zones = &self.spec.zones;
        let ord = self.spec.zone_ordinal_of_chunk(self.cur_chunk);
        let g0 = zones[ord % zones.len().max(1)].grade();
        let zc = self.spec.endless.zone_chunks.max(1) as usize;
        if self.flow.phase != FlowPhase::Play || !(self.cur_chunk + 1).is_multiple_of(zc) {
            return g0;
        }
        let pc = &self.placed[self.cur_chunk];
        let (e, x) = (pc.entry_world(&self.spec), pc.exit_world(&self.spec));
        let extent = e[2] - x[2];
        if extent <= 0.5 {
            return g0;
        }
        let f = ((e[2] - self.body.pos[2]) / extent).clamp(0.0, 1.0);
        let t = f * f * (3.0 - 2.0 * f);
        let g1 = zones[(ord + 1) % zones.len().max(1)].grade();
        lerp_grade(&g0, &g1, t)
    }

    fn build_doc(&mut self) {
        let stage = self.stage().clone();
        let clock = if self.flow.phase == FlowPhase::Title {
            self.t
        } else {
            self.body.time
        };
        let centers = stage.centers_at(clock);
        // The zone grade: zone 1's row IS the rich pass's
        // shipped picture (the values this doc used to
        // hardcode); later zones move the sky, sun and water
        // as the course travels, lerped at the boundaries by
        // `current_grade`.
        let grade = self.current_grade();
        let rgb8 = |c: [f32; 3]| [c[0].round() as u8, c[1].round() as u8, c[2].round() as u8];
        let rgb32 = |c: [f32; 3]| {
            [
                c[0].round() as u32,
                c[1].round() as u32,
                c[2].round() as u32,
            ]
        };
        let mut doc = WorldDoc {
            version: 1,
            genre: Some(GAME_ID.into()),
            half: 90.0,
            ground: Some(false),
            // Candy grade (memo section 6): a bright pastel sky,
            // warm sun, gentle bloom — the dark line's grade
            // inverted for the obby's cheerful register. The
            // rich pass gives the sky the shared physical
            // atmosphere (the sun below sits high: a cheerful
            // midday, not the garden's golden hour) and an
            // image-based sheen baked from these same hemisphere
            // colours (`preset:studio`), so the flat Synty
            // bodies sit in the light instead of on it.
            sky: Some([
                rgb8(grade.sky)[0],
                rgb8(grade.sky)[1],
                rgb8(grade.sky)[2],
                255,
            ]),
            sky_atmosphere: Some(true),
            env_map: Some("preset:studio".into()),
            ibl: Some(0.35),
            hemi_sky: Some(grade.hemi_sky),
            hemi_ground: Some(grade.hemi_ground),
            bloom: Some(0.30),
            vignette: Some(0.22),
            fxaa: Some(true),
            tonemap: Some(true),
            exposure: Some(grade.exposure),
            // G2 clear water for the sea below (set here, the
            // prop itself is pushed next): the fall moment is
            // this game's most-seen water frame.
            water_clear: Some(true),
            water_fade: Some(0.5),
            ..WorldDoc::default()
        };
        doc.fog_start = Some(grade.fog_start);
        doc.fog_end = Some(grade.fog_end);
        // The sea far below: falling reads as a splash-down
        // toward it before the checkpoint reset lands. It
        // follows the body's respawn anchor so the endless
        // course never outruns it. The rich pass swaps the
        // flat slab for the water material (G2's clear-water
        // pass) at the same spot and size — the kill plane
        // above it does not move.
        let anchor = if self.flow.phase == FlowPhase::Title {
            stage.spawn
        } else {
            self.body.respawn_point(&stage)
        };
        let mid = [anchor[0], anchor[1] - 7.4, anchor[2] - 14.0];
        doc.props.push(prop(
            "sea",
            "water",
            "sea",
            mid,
            [320.0, 1.0, 320.0],
            rgb32(grade.sea),
            0.0,
            0.12,
            0.0,
        ));
        // The backdrop: four merged tree-line strips (Synty
        // Background Trees, the bright FPS's bowl) standing
        // around the same anchor at silhouette distance, the
        // legacy fog hazing them into depth layers. They
        // follow the anchor like the sea does, so the endless
        // course never runs out of horizon; at 120 m through
        // the fog, the step when the anchor moves is a drift,
        // not a pop. Pure scenery — nothing here collides.
        let bg_trees = format!("{EF_DIR}/bg_trees.glb");
        if glb_ready(&bg_trees) {
            for (k, (off, yaw)) in [
                ([0.0, -120.0], 0.0),
                ([0.0, 120.0], std::f32::consts::PI),
                ([-120.0, 0.0], std::f32::consts::FRAC_PI_2),
                ([120.0, 0.0], -std::f32::consts::FRAC_PI_2),
            ]
            .iter()
            .enumerate()
            {
                let mut p = glb_prop(
                    &format!("backdrop-{k}"),
                    &bg_trees,
                    "backdrop",
                    [anchor[0] + off[0], anchor[1] - 5.0, anchor[2] + off[1]],
                    [0.55, 0.55, 0.55],
                    rgb32(grade.backdrop),
                    0.0,
                    None,
                );
                p.yaw = *yaw;
                doc.props.push(p);
            }
        }
        // Platforms: the collision boxes, drawn as candy slabs —
        // a theme body with a lighter top; movers wear the
        // accent, one-ways are thin accent slats. Each platform
        // wears its SOURCE stage's theme — unless its zone
        // declares a tint override, in which case the whole
        // zone wears the zone's colours (the theme-band read:
        // the ground itself changes as the course travels).
        // Zone 1 declares no override, so the first zone is
        // the rich picture unchanged. Only the course
        // platforms draw as slabs: the solid-decor colliders
        // appended after them are collision truth, not
        // geometry (their decor models draw below).
        for (i, p) in stage
            .platforms
            .iter()
            .enumerate()
            .take(self.live.drawn_platforms)
        {
            let c = centers[i];
            let src = &self.spec.stages[self.live.platform_source[i]];
            let zone = &self.spec.zones[self.live.platform_zone[i]];
            let theme = zone.theme.unwrap_or(src.theme);
            let accent = zone.accent.unwrap_or(src.accent);
            let (color, top_color) = if p.motion.is_some() {
                (accent, mix3(accent, [255, 255, 255], 0.35))
            } else if p.one_way {
                (
                    mix3(accent, theme, 0.35),
                    mix3(accent, [255, 255, 255], 0.3),
                )
            } else {
                (theme, mix3(theme, [255, 255, 255], 0.38))
            };
            doc.props.push(prop(
                &format!("plat-{i}"),
                "box",
                "platform",
                c,
                p.size,
                color,
                0.0,
                0.55,
                0.0,
            ));
            doc.props.push(prop(
                &format!("plat-{i}-top"),
                "box",
                "platform top",
                [c[0], p.top(c) - 0.05, c[2]],
                [p.size[0] + 0.16, 0.1, p.size[2] + 0.16],
                top_color,
                0.0,
                0.5,
                0.0,
            ));
        }
        // Checkpoints: a crystal that lights up once reached.
        for (i, cp) in stage.checkpoints.iter().enumerate() {
            let reached =
                self.body.checkpoint.is_some_and(|c| c >= i) && self.flow.phase != FlowPhase::Title;
            let glow = if reached { 1.1 } else { 0.25 };
            let crystal = format!("{EF_DIR}/crystal.glb");
            if glb_ready(&crystal) {
                // Beside the route, not on it: the offset the
                // assembler carried over from the source stage
                // (validated there in to_stage).
                let off = self.live.crystal_offsets[i];
                doc.props.push(glb_prop(
                    &format!("cp-{i}"),
                    &crystal,
                    "checkpoint",
                    [cp[0] + off[0], cp[1] + 0.15, cp[2] + off[1]],
                    [off[2]; 3],
                    [255, 255, 255],
                    glow,
                    None,
                ));
            } else {
                doc.props.push(prop(
                    &format!("cp-{i}"),
                    "sphere",
                    "checkpoint",
                    [cp[0], cp[1] + 0.5, cp[2]],
                    [0.6, 0.6, 0.6],
                    [150, 220, 255],
                    glow,
                    0.4,
                    0.0,
                ));
            }
            doc.props.push(prop(
                &format!("cp-{i}-ring"),
                "cylinder",
                "checkpoint ring",
                [cp[0], cp[1] + 0.04, cp[2]],
                [2.0, 0.07, 2.0],
                if reached {
                    [255, 205, 110]
                } else {
                    [210, 225, 235]
                },
                if reached { 0.5 } else { 0.1 },
                0.5,
                0.0,
            ));
        }
        // (No goal arch: the endless course has no goal — the
        // assembled stage's goal is a far-below sentinel.)
        // Enchanted Forest dressing (visual only), offset into
        // world space by the assembler; the fallback box wears
        // its source stage's theme. Tier thinning (S5): the
        // stream keeps a hash-ranked prefix as the tier's atmo
        // share drops — ids keep the stream index, and every
        // model stays declared below, so a tier change moves
        // no mesh key and loads nothing new.
        let density = self.density();
        for (i, (d, src_idx)) in self.live.decor.iter().enumerate() {
            // Solid decor never thins: its collider is in the
            // stage at every tier, so its model must be too —
            // a thinned solid would leave an invisible wall.
            if dress_rank(i) >= density && !self.live.decor_solid.get(i).copied().unwrap_or(false) {
                continue;
            }
            if glb_ready(&d.glb) {
                let mut p = glb_prop(
                    &format!("decor-{i}"),
                    &d.glb,
                    "decor",
                    d.pos,
                    [d.scale; 3],
                    [255, 255, 255],
                    0.0,
                    None,
                );
                p.yaw = d.yaw;
                // Alpha-tested shadows (G3's mechanism): the
                // foliage cards cast leaf-shaped shadows, not
                // card-shaped ones. Crystals keep their solid
                // shadow — their cards are the gem's facets.
                if !d.glb.ends_with("crystal.glb") && !d.glb.ends_with("crystal2.glb") {
                    p.shadow_alpha = true;
                }
                doc.props.push(p);
            } else {
                doc.props.push(prop(
                    &format!("decor-{i}"),
                    "box",
                    "decor",
                    [d.pos[0], d.pos[1] + d.scale * 0.5, d.pos[2]],
                    [d.scale * 0.7, d.scale, d.scale * 0.7],
                    self.spec.stages[*src_idx].theme,
                    0.0,
                    0.8,
                    0.0,
                ));
            }
        }
        // Landmarks: the zone-boundary pieces the assembler
        // placed. They are NOT dressing — tiers never thin
        // them (the next goal must survive on a weak phone
        // too), and they follow the dressing's shadow rule.
        for (i, (d, src_idx)) in self.live.landmarks.iter().enumerate() {
            if glb_ready(&d.glb) {
                let mut p = glb_prop(
                    &format!("landmark-{i}"),
                    &d.glb,
                    "landmark",
                    d.pos,
                    [d.scale; 3],
                    [255, 255, 255],
                    0.0,
                    None,
                );
                p.yaw = d.yaw;
                if !d.glb.ends_with("crystal.glb") && !d.glb.ends_with("crystal2.glb") {
                    p.shadow_alpha = true;
                }
                doc.props.push(p);
            } else {
                doc.props.push(prop(
                    &format!("landmark-{i}"),
                    "box",
                    "landmark",
                    [d.pos[0], d.pos[1] + d.scale * 0.5, d.pos[2]],
                    [d.scale * 0.7, d.scale, d.scale * 0.7],
                    self.spec.stages[*src_idx].theme,
                    0.0,
                    0.8,
                    0.0,
                ));
            }
        }
        // The roster: every body, every frame, in roster order
        // (the constant mesh-key rule). Off-stage bodies park at
        // zero scale; on the title they stand in a row.
        let on_title = self.flow.phase == FlowPhase::Title;
        for (i, c) in self.spec.characters.iter().enumerate() {
            let path = body_glb(&c.body);
            let (pos, yaw, scale) = if on_title {
                let p = [
                    stage.spawn[0] + (i as f32 - 1.5) * 1.7,
                    stage.spawn[1],
                    stage.spawn[2] + 2.4,
                ];
                (p, 0.0, [1.0, 1.0, 1.0])
            } else if i == self.char_idx {
                let sq = if self.squash_t > 0.0 {
                    let f = self.squash_t / 0.18;
                    [1.0 + 0.13 * f, 1.0 - 0.22 * f, 1.0 + 0.13 * f]
                } else {
                    [1.0, 1.0, 1.0]
                };
                (self.body.pos, self.body.facing, sq)
            } else {
                (stage.spawn, 0.0, [0.0, 0.0, 0.0])
            };
            let mut w = WorldWalker {
                id: format!("walker:{}", c.id),
                name: c.body.clone(),
                position: pos,
                yaw,
                gltf: glb_ready(&path).then(|| path.clone()),
                scale: Some(scale),
                ..WorldWalker::default()
            };
            self.mixers[i].apply(&mut w);
            w.anim_blend = 1.0;
            doc.walkers.push(w);
        }
        // First-occurrence rule: declare every model from frame 1.
        let bodies: Vec<String> = self
            .spec
            .characters
            .iter()
            .map(|c| body_glb(&c.body))
            .collect();
        let body_refs: Vec<&str> = bodies.iter().map(|s| s.as_str()).collect();
        declare_walkers(&mut doc, &body_refs);
        let mut models: Vec<String> = self.live.decor.iter().map(|(d, _)| d.glb.clone()).collect();
        models.push(format!("{EF_DIR}/crystal.glb"));
        models.push(format!("{EF_DIR}/bg_trees.glb"));
        // The whole dressing palette, declared whether or not
        // the current window grows it yet: a chunk entering the
        // window mid-run must find its models already resident.
        for m in DRESSING_MODELS {
            let p = format!("{EF_DIR}/{m}");
            if !models.contains(&p) {
                models.push(p);
            }
        }
        // The landmark pieces too: a boundary 200 m in must
        // find its giant tree already resident.
        for m in LANDMARK_MODELS {
            let p = format!("{EF_DIR}/{m}");
            if !models.contains(&p) {
                models.push(p);
            }
        }
        let model_refs: Vec<&str> = models.iter().map(|s| s.as_str()).collect();
        declare_models(&mut doc, &model_refs);
        doc.cameras.push(WorldCamera {
            id: "camera:main".into(),
            kind: "camera".into(),
            name: "obby".into(),
            position: self.cam_eye,
            target: self.cam_target,
            fov: 55.0,
            roll: 0.0,
        });
        doc.lights.push(light(
            0,
            "sun",
            [
                self.cam_target[0] + 6.0,
                self.cam_target[1] + 14.0,
                self.cam_target[2] + 4.0,
            ],
            // An explicit direction (the garden's pattern):
            // with a zero direction the renderer derives the
            // sun from the light's position, which follows the
            // camera — the "sun" would swing toward the
            // horizon as the course runs on, and the physical
            // sky with it. This fixed vector is the spawn
            // frame's own sun (high, warm, over the shoulder),
            // held for the whole run.
            [-0.33, -0.83, -0.33],
            grade.sun,
            grade.sun_intensity,
            80.0,
            false,
        ));
        self.doc = doc;
    }

    // ---- HUD

    pub fn hud(&self, w: u32, h: u32, menu: bool) -> DrawList {
        let (w, h) = (w.max(1) as f32, h.max(1) as f32);
        self.size.set((w, h));
        let s = hud_scale(w, h);
        let mut list = DrawList::default();
        if menu {
            if self.flow.phase == FlowPhase::Result {
                list.quads.push(Quad::new(0.0, 0.0, w, h, [8, 0, 16, 150]));
            }
            self.flow.paint(&mut list, w as u32, h as u32);
            return list;
        }
        match self.flow.phase {
            FlowPhase::Title => {
                let c = self.char();
                let r = char_chip_rect(w, h);
                ui_chip(&mut list, r, s, false);
                list.texts.push(
                    TextQuad::new(
                        &format!("< {} >", c.name),
                        w * 0.5,
                        r[1] + 8.0 * s,
                        24.0 * s,
                        UI_INK,
                    )
                    .aligned(TextAlign::Center)
                    .with_face(TextFace::Display),
                );
                list.texts.push(
                    TextQuad::new(&c.blurb, w * 0.5, r[1] + r[3] + 8.0 * s, 14.0 * s, UI_INK)
                        .aligned(TextAlign::Center),
                );
                list.texts.push(
                    TextQuad::new(
                        &format!("ENDLESS — {} FALLS END THE RUN", self.spec.endless.lives),
                        w * 0.5,
                        r[1] + r[3] + 34.0 * s,
                        13.0 * s,
                        UI_DIM,
                    )
                    .aligned(TextAlign::Center),
                );
                if self.best_endless > 0 {
                    list.texts.push(
                        TextQuad::new(
                            &format!("BEST {} m", self.best_endless),
                            w * 0.5,
                            r[1] + r[3] + 58.0 * s,
                            15.0 * s,
                            UI_INK,
                        )
                        .aligned(TextAlign::Center),
                    );
                }
            }
            FlowPhase::Play | FlowPhase::Pause => {
                list.texts.push(TextQuad::new(
                    &format!("DIST {} m", self.distance as u32),
                    12.0 * s,
                    12.0 * s,
                    18.0 * s,
                    UI_INK,
                ));
                list.texts.push(TextQuad::new(
                    &format!(
                        "{}   FALLS {}   SEG {}",
                        clock(self.body.time),
                        self.body.falls,
                        self.segments
                    ),
                    12.0 * s,
                    36.0 * s,
                    16.0 * s,
                    UI_DIM,
                ));
                if self.best_endless > 0 {
                    list.texts.push(TextQuad::new(
                        &format!("BEST {} m", self.best_endless),
                        12.0 * s,
                        58.0 * s,
                        14.0 * s,
                        UI_DIM,
                    ));
                }
                // Lives: one disc per life, top centre — filled
                // while the life remains, dim once lost.
                let lives = self.spec.endless.lives;
                let left = lives.saturating_sub(self.body.falls);
                list.texts.push(
                    TextQuad::new("LIVES", w * 0.5, 10.0 * s, 12.0 * s, UI_DIM)
                        .aligned(TextAlign::Center),
                );
                let step = 22.0 * s;
                let x0 = w * 0.5 - (lives as f32 - 1.0) * step * 0.5;
                for i in 0..lives {
                    let mut dot = Quad::new(
                        x0 + i as f32 * step - 7.0 * s,
                        28.0 * s,
                        14.0 * s,
                        14.0 * s,
                        if i < left { UI_ACCENT } else { UI_DIM },
                    );
                    dot.radius = 7.0 * s;
                    list.quads.push(dot);
                }
                // The zone toast: crossing a boundary names the
                // new zone — the theme change is announced, not
                // slipped in under a silent colour swap.
                if self.zone_toast_t > 0.0 {
                    let zones = &self.spec.zones;
                    let name = zones[self.zone_ordinal % zones.len().max(1)]
                        .name
                        .to_uppercase();
                    let label = format!("ZONE {} — {}", self.zone_ordinal + 1, name);
                    let tw = (label.len() as f32 * 11.5 + 40.0) * s;
                    let r = [w * 0.5 - tw * 0.5, 92.0 * s, tw, 36.0 * s];
                    ui_chip(&mut list, r, s, true);
                    list.texts.push(
                        TextQuad::new(&label, w * 0.5, r[1] + 8.0 * s, 17.0 * s, UI_INK)
                            .aligned(TextAlign::Center)
                            .with_face(TextFace::Display),
                    );
                }
                let r = retry_rect(w, h);
                ui_chip(&mut list, r, s, false);
                list.texts.push(
                    TextQuad::new("RETRY", r[0] + r[2] * 0.5, r[1] + 6.0 * s, 16.0 * s, UI_INK)
                        .aligned(TextAlign::Center),
                );
                // The move stick: base pinned at the MOVE
                // slot while the thumb works it, resting at
                // the same home otherwise.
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
                        let c = stick_rest(w, h);
                        stick::draw(&mut list, c, c, rad, s, false, &look);
                    }
                }
                // The camera stick: its base pinned at the
                // CAMERA slot while the right thumb works it,
                // resting at the same home otherwise — cool
                // smoke, no glyph, deliberately unlike the
                // warm JUMP button in the centre slot.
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
                // JUMP: the raised BUTTON in the ACTION
                // slot — warm amber face, accent ring at rest
                // (not only while held), an up-chevron over
                // the label. Nothing else on the bottom of the
                // screen looks like it: the sticks stay cool
                // smoke (2026-11-28, the camera/JUMP confusion
                // fix; lowered and shrunk into the slot the
                // same day on Saka's second verdict).
                let (jc, jr) = jump_layout(w, h);
                let jump_held = self.jump_touch || self.key_jump;
                ui_disc(
                    &mut list,
                    jc,
                    jr,
                    s,
                    if jump_held {
                        UI_BUTTON_FILL_HI
                    } else {
                        UI_BUTTON_FILL
                    },
                    UI_ACCENT,
                );
                ui_chevron(
                    &mut list,
                    jc.0,
                    jc.1 - 27.0 * s,
                    13.0 * s,
                    11.0 * s,
                    s,
                    UI_INK,
                );
                list.texts.push(
                    TextQuad::new("JUMP", jc.0, jc.1, 19.0 * s, UI_INK)
                        .aligned(TextAlign::Center)
                        .with_face(TextFace::Display),
                );
                // FLY: above JUMP, only for a flying character,
                // ringed by the stamina left. JUMP's sibling:
                // the same warm button treatment, so the two
                // action discs read as one family apart from
                // the sticks.
                if self.char().has_fly() {
                    let (ac, ar) = fly_layout(w, h);
                    let held = self.action_touch || self.key_action;
                    ui_disc(
                        &mut list,
                        ac,
                        ar,
                        s,
                        if held {
                            UI_BUTTON_FILL_HI
                        } else {
                            UI_BUTTON_FILL
                        },
                        UI_ACCENT,
                    );
                    list.texts.push(
                        TextQuad::new("FLY", ac.0, ac.1 - 8.0 * s, 15.0 * s, UI_INK)
                            .aligned(TextAlign::Center)
                            .with_face(TextFace::Display),
                    );
                    let max = self
                        .char()
                        .abilities
                        .iter()
                        .find_map(|a| a.fly())
                        .map_or(3.0, |p: FlyParams| p.stamina_secs);
                    let frac = (self.body.stamina / max).clamp(0.0, 1.0);
                    let dots = 10;
                    for i in 0..dots {
                        let a = (i as f32 / dots as f32) * std::f32::consts::TAU
                            - std::f32::consts::FRAC_PI_2;
                        let (dx, dy) = (a.cos(), a.sin());
                        let lit = (i as f32) < frac * dots as f32;
                        let mut dot = Quad::new(
                            ac.0 + dx * (ar + 9.0 * s) - 2.6 * s,
                            ac.1 + dy * (ar + 9.0 * s) - 2.6 * s,
                            5.2 * s,
                            5.2 * s,
                            if lit { UI_ACCENT } else { UI_DIM },
                        );
                        dot.radius = 2.6 * s;
                        list.quads.push(dot);
                    }
                }
                if self.flow.phase == FlowPhase::Pause {
                    list.texts.push(
                        TextQuad::new(
                            if self.lang_ja {
                                "一時停止"
                            } else {
                                "PAUSED"
                            },
                            w * 0.5,
                            h * 0.4,
                            30.0 * s,
                            UI_INK,
                        )
                        .aligned(TextAlign::Center)
                        .with_face(TextFace::Display),
                    );
                }
            }
            FlowPhase::Result => {}
        }
        list
    }

    // ---- what the page reads

    pub fn state_value(&self) -> Value {
        json!({
            "phase": self.flow.phase.name(),
            "stage_name": "Endless",
            "char": self.char().id,
            "char_name": self.char().name,
            "time": self.body.time,
            "falls": self.body.falls,
            "lives": self.spec.endless.lives.saturating_sub(self.body.falls),
            "lives_max": self.spec.endless.lives,
            "distance": self.distance as u32,
            "segments": self.segments,
            "best_endless": self.best_endless,
            "chunk": self.cur_chunk,
            "zone": self.zone_ordinal + 1,
            "zone_name": self.spec.zones[self.zone_ordinal % self.spec.zones.len().max(1)].name.clone(),
            "checkpoint": self.body.checkpoint,
            "flying": self.body.flying,
            "stamina": self.body.stamina,
            "result": if self.flow.phase == FlowPhase::Result {
                json!({
                    "key": format!("{}:endless", self.spec.id),
                    "title": self.spec.title,
                    "enabled": true,
                    "top_n": 5,
                    "columns": ["falls", "score"],
                    "sort": "score",
                    "run": {
                        "score": self.distance as u32,
                        "falls": self.body.falls,
                        "win": 0,
                    },
                    "can_revive": false,
                    "new_best": self.new_record,
                })
            } else {
                Value::Null
            },
            "pos": self.body.pos,
            "cam_yaw": self.rig.yaw,
            "cam_eye": self.cam_eye,
        })
    }
}

// ------------------------------------------------------------ UI kit ----

// The shared control language (from the forest_fps_dark polish
// pass, after the big mobile FPS HUDs): translucent smoke
// fills, one hairline pale edge, off-white ink, a single warm
// accent. The obby's controls speak the same language.
const UI_FILL: [u8; 4] = [15, 18, 23, 168];
const UI_FILL_HI: [u8; 4] = [34, 40, 48, 210];
const UI_EDGE: [u8; 4] = [228, 234, 240, 115];
const UI_INK: [u8; 4] = [238, 242, 246, 255];
const UI_DIM: [u8; 4] = [176, 186, 196, 255];
const UI_ACCENT: [u8; 4] = [255, 178, 92, 255];
/// The action buttons' warm face (JUMP, and FLY as its
/// sibling): amber-tinted smoke under an accent ring, so the
/// buttons read as *buttons* — the one warm control family —
/// against the sticks' cool smoke (2026-11-28).
const UI_BUTTON_FILL: [u8; 4] = [82, 57, 24, 190];
const UI_BUTTON_FILL_HI: [u8; 4] = [133, 92, 35, 220];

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

fn ui_disc(list: &mut DrawList, c: (f32, f32), r: f32, s: f32, face: [u8; 4], ring: [u8; 4]) {
    let mut disc = Quad::new(c.0 - r, c.1 - r, r * 2.0, r * 2.0, face);
    disc.radius = r;
    list.quads.push(disc);
    let mut edge = Quad::new(c.0 - r, c.1 - r, r * 2.0, r * 2.0, ring);
    edge.radius = r;
    edge.stroke = 1.8 * s;
    list.quads.push(edge);
}

/// An up-chevron (∧) stroked with square dots, centred on
/// `cx`, apex at `top`: the JUMP disc's glyph. (Quads do not
/// rotate in this HUD, so the arms are dotted rows — at HUD
/// sizes it reads as one clean chevron.)
fn ui_chevron(
    list: &mut DrawList,
    cx: f32,
    top: f32,
    half_w: f32,
    height: f32,
    s: f32,
    color: [u8; 4],
) {
    let th = 3.6 * s;
    let step = (th * 0.7).max(1.0);
    let rows = (height / step).ceil() as i32;
    for i in 0..=rows {
        let t = ((i as f32 * step) / height).min(1.0);
        let y = top + t * height;
        let off = t * half_w;
        list.quads
            .push(Quad::new(cx - off - th * 0.5, y, th, th, color));
        if off > 0.5 {
            list.quads
                .push(Quad::new(cx + off - th * 0.5, y, th, th, color));
        }
    }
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

fn mix3(a: [u32; 3], b: [u32; 3], t: f32) -> [u32; 3] {
    let t = t.clamp(0.0, 1.0);
    [0, 1, 2].map(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t) as u32)
}

/// The JUMP disc: a raised BUTTON, not a third stick — and,
/// since Saka's second device verdict (2026-11-28), a lower,
/// smaller one. The confusion fix floated it a row above the
/// sticks at 58 units, big and unmistakable; played, that read
/// as clutter in the middle of the screen (「ボタンが中央に
/// ありすぎて邪魔。やっぱもうちょっと小さく真ん中の下めに
/// しよ」). So JUMP comes DOWN into the cross-title ACTION
/// slot itself, at the slot's standard size (50 units): still
/// centre-bottom, but in the bottom row's band, under the
/// character instead of over the course. What tells it apart
/// from the sticks now is species, not size or altitude — the
/// one warm amber button (accent ring, chevron, label) among
/// the cool smoke sticks, and it keeps the claim priority in
/// `touch_ev`, so a press near it is JUMP's first. (It lived
/// bottom-right until the 2026-11-27 unification, on the
/// ACTION row until the confusion fix, and floated on the
/// SUB-ACTION row until this pass.)
fn jump_layout(w: f32, h: f32) -> ((f32, f32), f32) {
    stick::layout::action(w, h)
}

/// The FLY disc: JUMP's sibling — the SUB-ACTION disc,
/// directly above JUMP (which owns the ACTION slot now),
/// centred on its x, one standard gap above its rim, in the
/// same button treatment.
fn fly_layout(w: f32, h: f32) -> ((f32, f32), f32) {
    let s = hud_scale(w, h);
    let r = 38.0 * s;
    (stick::layout::sub_action_disc(w, h, r), r)
}

/// The move stick's rest home: the MOVE slot of the standard.
fn stick_rest(w: f32, h: f32) -> (f32, f32) {
    stick::layout::move_rest(w, h)
}

/// The camera stick's rest home: the CAMERA slot of the
/// standard, bottom-right.
fn cam_stick_rest(w: f32, h: f32) -> (f32, f32) {
    stick::layout::cam_rest(w, h)
}

fn retry_rect(w: f32, h: f32) -> [f32; 4] {
    let s = hud_scale(w, h);
    [w - 98.0 * s, 10.0 * s, 88.0 * s, 34.0 * s]
}

fn char_chip_rect(w: f32, h: f32) -> [f32; 4] {
    let s = hud_scale(w, h);
    [w * 0.5 - 120.0 * s, h - 176.0 * s, 240.0 * s, 44.0 * s]
}

// ------------------------------------------------------------ the host ----

impl Kit for ForestObby {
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
        // Thin one-way slats and a fast fall: two substeps keep
        // the landing checks honest on a hitched frame.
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

impl crate::kit_host::KitHost for ForestObby {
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
        ForestObby::confirm(self)
    }
    fn show_title(&mut self) {
        ForestObby::show_title(self)
    }
    fn pointer(&mut self, x: f32, y: f32, width: u32, height: u32) -> bool {
        let (w, h) = (width.max(1) as f32, height.max(1) as f32);
        self.size.set((w, h));
        match self.flow.phase {
            FlowPhase::Title => self.title_tap(x, y, w, h),
            FlowPhase::Play => {
                let r = retry_rect(w, h);
                if x >= r[0] && x <= r[0] + r[2] && y >= r[1] && y <= r[1] + r[3] {
                    let stage = self.stage().clone();
                    self.body.reset_to_checkpoint(&stage, false);
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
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
            "ShiftLeft" | "ShiftRight" | "KeyF" | "f" | "F" => {
                self.key_action = down;
                true
            }
            "KeyR" | "r" | "R" if down && self.flow.phase == FlowPhase::Play => {
                let stage = self.stage().clone();
                self.body.reset_to_checkpoint(&stage, false);
                true
            }
            "KeyC" | "c" | "C" if down && self.flow.phase == FlowPhase::Title => {
                let n = self.spec.characters.len();
                self.char_idx = (self.char_idx + 1) % n;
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
        ForestObby::hud(self, width, height, menu)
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
        // The kit reads the pointer itself (stick + discs): the
        // page hides its own pads.
        true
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit_host::KitHost;

    const DT: f32 = 1.0 / 60.0;

    fn kit() -> ForestObby {
        ForestObby::new(ForestObbySpec::default())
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
    fn the_default_spec_is_valid_and_strict() {
        ForestObbySpec::default().validate().unwrap();
        let mut v = kit().world_value()["game"].clone();
        v["bogus"] = json!(1);
        assert!(ForestObbySpec::from_value(&v).is_err(), "unknown keys fail");
        // A typo'd ability kind fails the load, never ships silently.
        let mut v = kit().world_value()["game"].clone();
        v["characters"][0]["abilities"] = json!([{"kind": "teleport"}]);
        assert!(ForestObbySpec::from_value(&v).is_err());
        // The fly ability parses with its declared numbers —
        // the glide model (2026-11-27): lift decays over 1.6 s
        // to a 1.1 m/s sink, so a held flutter tops out under
        // two metres of gain.
        let spec = ForestObbySpec::default();
        let fairy = &spec.characters[0];
        assert_eq!(fairy.id, "fairy");
        let fp = fairy.abilities[0].fly().unwrap();
        assert_eq!(
            fp,
            FlyParams {
                stamina_secs: 3.0,
                climb_speed: 3.2,
                fly_speed_scale: 0.9,
                lift_decay_secs: 1.6,
                sink_speed: 1.1,
            }
        );
        assert!((1.7..2.1).contains(&fp.max_gain()));
        // The baseline is the yardstick: standard numbers, no ability.
        let base = &spec.characters[3];
        assert_eq!(base.id, "peasant");
        assert!(base.abilities.is_empty());
        // The kit's tuned baseline, not the part's
        // CharParams::default: the agility pass (2026-11-27)
        // moved the obby's feel into the kit's own data (the
        // part defaults stay the sky_vista-compatible set).
        // This assertion previously pinned the part default —
        // flagged in REPORT-AGILITY.md.
        assert_eq!(
            base.params(),
            CharParams {
                run_speed: 6.24,
                jump_speed: 11.18,
                gravity_scale: 1.0,
            }
        );
        // The endless course: three lives, three chunk sources.
        assert_eq!(spec.endless.lives, 3);
        assert_eq!(spec.chunks.len(), 3);
        spec.endless.validate().unwrap();
    }

    #[test]
    fn the_baked_fixture_is_the_default_world() {
        let want = kit().world_value();
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/forest_obby_world.json"
        );
        if std::env::var("KAGRA_BAKE").is_ok() {
            std::fs::write(path, serde_json::to_string_pretty(&want).unwrap() + "\n").unwrap();
        }
        let got: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap_or_default())
            .unwrap_or(Value::Null);
        assert_eq!(
            got, want,
            "run `KAGRA_BAKE=1 cargo test -p kagra-shared --lib forest_obby::` to refresh it"
        );
        assert!(is_forest_obby_dump(&got.to_string()));
        let loaded = crate::kit_host::load(&got.to_string()).unwrap().unwrap();
        assert_eq!(loaded.name(), GAME_ID, "the session finds this kit");
    }

    #[test]
    fn title_confirm_starts_an_endless_run_and_the_roster_stays_whole() {
        let mut g = kit();
        assert_eq!(g.flow.phase, FlowPhase::Title);
        // All four bodies are in the document from the first frame.
        assert_eq!(g.doc.walkers.len(), 4);
        g.confirm();
        assert_eq!(g.flow.phase, FlowPhase::Play);
        assert_eq!(g.cur_chunk, 0);
        assert_eq!(g.body.falls, 0);
        for _ in 0..30 {
            g.tick(DT);
        }
        // ...and stay there mid-run (the constant mesh-key rule):
        // the unselected three park at zero scale, never vanish.
        assert_eq!(g.doc.walkers.len(), 4);
        let parked = g
            .doc
            .walkers
            .iter()
            .filter(|w| w.scale == Some([0.0, 0.0, 0.0]))
            .count();
        assert_eq!(parked, 3);
        // Declared walker slots exist only for mounted bodies (CI may
        // not have the Synty GLBs). When they are present, they stay
        // pinned through the title → run transition.
        for c in &g.spec.characters {
            let path = body_glb(&c.body);
            if glb_ready(&path) {
                assert!(
                    g.doc.declared_walkers.iter().any(|d| d == &path),
                    "body {path} not pinned"
                );
            }
        }
    }

    #[test]
    fn the_title_chip_cycles_the_character() {
        let mut g = kit();
        let r = char_chip_rect(390.0, 844.0);
        let (cx, cy) = (r[0] + r[2] * 0.75, r[1] + r[3] * 0.5);
        assert!(g.pointer(cx, cy, 390, 844));
        assert_eq!(g.char().id, "jester");
        let (cx, cy) = (r[0] + r[2] * 0.25, r[1] + r[3] * 0.5);
        assert!(g.pointer(cx, cy, 390, 844));
        assert_eq!(g.char().id, "fairy");
    }

    #[test]
    fn a_touch_jump_makes_the_hero_leave_the_ground() {
        let mut g = kit();
        g.confirm();
        for _ in 0..20 {
            g.tick(DT);
        }
        assert!(g.body.grounded);
        let (jc, _) = jump_layout(390.0, 844.0);
        g.touch_ev(ev(7, PointerPhase::Begin, jc.0, jc.1), 390, 844);
        let mut left = false;
        for _ in 0..20 {
            g.tick(DT);
            if !g.body.grounded && g.body.vel[1] > 1.0 {
                left = true;
            }
        }
        assert!(left, "the JUMP disc press jumps");
    }

    #[test]
    fn a_held_stick_runs_straight_and_the_camera_never_turns_itself() {
        // Saka's device verdict on slice 1: the trailing camera
        // rotated under a held stick, so he could not run
        // straight and the swing made him sick. Pin both halves:
        // the yaw is bit-exact across a long held run, and the
        // run itself is a straight world line. The course here
        // is the straight spec, where course forward is π
        // throughout — under the course-follow assist
        // (2026-11-28) the yaw may ease toward the *course* on
        // a bending course (that behaviour is pinned by
        // `the_camera_eases_to_course_forward_across_a_chunk_turn`
        // and `a_held_run_under_convergence_ends_parallel_to_the_course`),
        // but on a straight course the assist is a no-op, and
        // the yaw still never chases the velocity.
        let mut g = ForestObby::new(straight_course_spec());
        g.confirm();
        for _ in 0..20 {
            g.tick(DT);
        }
        let yaw0 = g.rig.yaw;
        let start = g.body.pos;
        let fwd = [yaw0.sin(), yaw0.cos()];
        let right = [-fwd[1], fwd[0]];
        g.keys = (0.0, -1.0); // stick held full up
        let mut cross_max = 0.0f32;
        let mut ran = 0.0f32;
        for i in 0..240 {
            // Hop the steps the way a thumb would; the stick
            // itself never moves.
            if i % 50 == 0 {
                g.jump_press = true;
            }
            g.key_jump = i % 50 < 14;
            g.tick(DT);
            assert_eq!(g.rig.yaw, yaw0, "tick {i}: the camera turned on its own");
            let d = [g.body.pos[0] - start[0], g.body.pos[2] - start[2]];
            cross_max = cross_max.max((d[0] * right[0] + d[1] * right[1]).abs());
            ran = ran.max(d[0] * fwd[0] + d[1] * fwd[1]);
        }
        assert!(ran > 3.0, "the run went somewhere: {ran}");
        assert!(
            cross_max < 0.05,
            "the run curved: cross-track {cross_max} m over {ran} m"
        );
    }

    #[test]
    fn a_right_half_drag_orbits_the_camera_and_nothing_else_does() {
        let mut g = kit();
        g.confirm();
        for _ in 0..20 {
            g.tick(DT);
        }
        let yaw0 = g.rig.yaw;
        // Press mid-right (off both discs and the retry chip),
        // drag 100 px left: drag left looks left.
        g.touch_ev(ev(9, PointerPhase::Begin, 300.0, 400.0), 390, 844);
        g.touch_ev(ev(9, PointerPhase::Move, 200.0, 400.0), 390, 844);
        let want =
            crate::game_core::platform3d::wrap_angle(yaw0 + 100.0 * g.spec.balance.cam_orbit_rate);
        assert!(
            (crate::game_core::platform3d::wrap_angle(g.rig.yaw - want)).abs() < 1e-5,
            "drag orbit: yaw {} want {want}",
            g.rig.yaw
        );
        // After release the same finger is inert, and plain
        // ticking never turns the rig either.
        g.touch_ev(ev(9, PointerPhase::End, 200.0, 400.0), 390, 844);
        g.touch_ev(ev(9, PointerPhase::Move, 100.0, 400.0), 390, 844);
        for _ in 0..30 {
            g.tick(DT);
        }
        assert_eq!(g.rig.yaw, want);
    }

    #[test]
    fn the_controls_sit_in_the_cross_title_slots() {
        // The layout standard (docs/CONTROLS.md): this kit reads
        // the shared slots, so its controls land exactly where
        // forest_fps_dark puts them.
        use crate::game_core::stick::layout;
        let (w, h) = (390.0, 844.0);
        assert_eq!(stick_rest(w, h), layout::move_rest(w, h));
        assert_eq!(cam_stick_rest(w, h), layout::cam_rest(w, h));
        let (fc, fr) = fly_layout(w, h);
        let ((jc, jy), jr) = jump_layout(w, h);
        assert_eq!(fc.0, jc, "FLY centres on JUMP's x");
        assert!(
            (jy - jr - (fc.1 + fr) - layout::ABOVE_ACTION_GAP * hud_scale(w, h)).abs() < 1e-4,
            "FLY floats one standard gap above JUMP's rim"
        );
        let g = kit();
        assert_eq!(
            g.stick_radius(w, h),
            layout::STICK_RADIUS * hud_scale(w, h),
            "both sticks share the standard radius"
        );
    }

    #[test]
    fn the_jump_button_sits_low_in_the_action_slot() {
        // Saka's second verdict on the buttons (2026-11-28):
        // the confusion fix's JUMP — a 58-unit disc floated a
        // row above the sticks — sat in the middle of the
        // screen and got in the way (「ボタンが中央にありすぎて
        // 邪魔」); smaller, and lower (「真ん中の下め」). Pin
        // the new geometry at phone sizes in both
        // orientations: JUMP is exactly the cross-title ACTION
        // slot (centre AND the standard 50-unit radius, down
        // from the floated 58), FLY rides the SUB-ACTION row
        // one standard gap above it, and the two right-thumb
        // targets — JUMP and the CAMERA stick — keep real air
        // between their rims. Species tells them apart now
        // (amber button vs smoke sticks, drawn in `hud`), not
        // size or altitude.
        use crate::game_core::stick::layout;
        for &(w, h) in &[(390.0, 844.0), (844.0, 390.0), (500.0, 764.0)] {
            let s = hud_scale(w, h);
            let (jc, jr) = jump_layout(w, h);
            assert_eq!(
                (jc, jr),
                layout::action(w, h),
                "{w}x{h}: JUMP is the ACTION slot itself"
            );
            let (fc, fr) = fly_layout(w, h);
            assert_eq!(fc.0, jc.0, "{w}x{h}: FLY centres on JUMP's x");
            assert!(
                (jc.1 - jr - (fc.1 + fr) - layout::ABOVE_ACTION_GAP * s).abs() < 1e-4,
                "{w}x{h}: FLY floats one standard gap above JUMP's rim"
            );
            let (cx, cy) = layout::cam_rest(w, h);
            let cr = layout::STICK_RADIUS * s;
            let rim = (cx - jc.0).hypot(cy - jc.1) - jr - cr;
            assert!(rim > 12.0 * s, "{w}x{h}: JUMP/CAMERA rim air is {rim}");
            // In portrait (the phone case Saka called out)
            // the whole cluster stays in the screen's lower
            // band: even FLY's top rim sits below the middle,
            // clear of the character's stage. (Landscape's
            // short side compresses the stack by construction
            // of the shared scale; the slot geometry above is
            // the pin there.)
            if h > w {
                assert!(
                    fc.1 - fr > h * 0.55,
                    "{w}x{h}: FLY's top rim at {} crowds the middle",
                    fc.1 - fr
                );
            }
        }
    }

    #[test]
    fn the_camera_stick_orbits_through_the_drag_channel() {
        let mut g = kit();
        g.confirm();
        for _ in 0..20 {
            g.tick(DT);
        }
        let yaw0 = g.rig.yaw;
        // A press where JUMP used to live (bottom right) is the
        // camera stick now: it must not jump, and its travel
        // turns the rig by exactly the drag's amount.
        let cc = cam_stick_rest(390.0, 844.0);
        g.touch_ev(ev(11, PointerPhase::Begin, cc.0, cc.1), 390, 844);
        assert!(
            g.cam_id.is_some(),
            "the bottom-right press is the camera stick"
        );
        assert!(!g.jump_touch, "and it is not a jump");
        g.touch_ev(ev(11, PointerPhase::Move, cc.0 - 100.0, cc.1), 390, 844);
        let want =
            crate::game_core::platform3d::wrap_angle(yaw0 + 100.0 * g.spec.balance.cam_orbit_rate);
        assert!(
            (crate::game_core::platform3d::wrap_angle(g.rig.yaw - want)).abs() < 1e-5,
            "camera stick orbit: yaw {} want {want}",
            g.rig.yaw
        );
        // Held still, the stick turns nothing further; after
        // release the finger is inert.
        for _ in 0..30 {
            g.tick(DT);
        }
        assert_eq!(g.rig.yaw, want);
        g.touch_ev(ev(11, PointerPhase::End, cc.0 - 100.0, cc.1), 390, 844);
        g.touch_ev(ev(11, PointerPhase::Move, cc.0 - 200.0, cc.1), 390, 844);
        assert_eq!(g.rig.yaw, want);
    }

    /// A spec whose course is one endless straight: two chunk
    /// sources over the same stage (the assembler alternates
    /// sources, never stages), joint gap pinned near-seamless
    /// so a plain held run crosses it. Course forward is π
    /// everywhere — the control case for the camera assist.
    fn straight_course_spec() -> ForestObbySpec {
        ForestObbySpec {
            chunks: vec![
                ChunkSource {
                    stage: 0,
                    entry_platform: 0,
                    exit_platform: 7,
                    length: 37.0,
                },
                ChunkSource {
                    stage: 0,
                    entry_platform: 0,
                    exit_platform: 7,
                    length: 37.0,
                },
            ],
            endless: EndlessSpec {
                start_gap: 0.3,
                max_gap: 0.3,
                ..EndlessSpec::default()
            },
            ..ForestObbySpec::default()
        }
    }

    /// A spec whose course bends gently at every joint: the
    /// chunk sources are the first two shipped ones — First
    /// Steps (entry→exit straight down -Z) and Moving Meadows
    /// (its route travels +10.5 m in x inside the chunk, so
    /// its entry→exit direction sits ~0.276 rad off π) — and
    /// the assembler alternates them. (A whole-stage x shift
    /// would NOT bend anything: the assembler aligns each
    /// entry to the previous exit, absorbing the shift; the
    /// bend has to live inside the chunk.) Same near-seamless
    /// joint as the straight spec.
    fn bent_course_spec() -> ForestObbySpec {
        let mut chunks = ForestObbySpec::default().chunks;
        chunks.truncate(2);
        ForestObbySpec {
            chunks,
            endless: EndlessSpec {
                start_gap: 0.3,
                max_gap: 0.3,
                ..EndlessSpec::default()
            },
            ..ForestObbySpec::default()
        }
    }

    #[test]
    fn the_camera_eases_to_course_forward_across_a_chunk_turn() {
        // Measure B (2026-11-28): with NO camera input at all,
        // a held run across the joint into the bent chunk sees
        // the yaw converge onto the course's new direction —
        // the player never touches the camera stick.
        let mut g = ForestObby::new(bent_course_spec());
        g.confirm();
        for _ in 0..20 {
            g.tick(DT);
        }
        let pi = std::f32::consts::PI;
        let wrap = crate::game_core::platform3d::wrap_angle;
        assert!(
            wrap(g.course_target_yaw() - pi).abs() < 1e-4,
            "the course opens straight"
        );
        // The second chunk's own direction, from its placed
        // entry→exit: the bend the yaw has to follow.
        let e1 = g.placed[1].entry_world(&g.spec);
        let x1 = g.placed[1].exit_world(&g.spec);
        let bend = wrap((x1[0] - e1[0]).atan2(x1[2] - e1[2]) - pi);
        assert!(bend.abs() > 0.15, "the second chunk really bends: {bend}");
        g.keys = (0.0, -1.0);
        let mut crossed = false;
        let mut saw_turn = false;
        let mut settled = false;
        for i in 0..2400 {
            if g.flow.phase == FlowPhase::Result {
                // Three falls spent the run: start the next
                // one and keep driving (the bent course's
                // structure is seed-independent).
                g.confirm();
                g.keys = (0.0, -1.0);
            }
            if i % 50 == 0 {
                g.jump_press = true;
            }
            g.key_jump = i % 50 < 14;
            g.tick(DT);
            if g.cur_chunk >= 1 {
                crossed = true;
                // The bend is a dip and a return (the chunk
                // after next bends back), so record the turn
                // and the convergence separately, whenever in
                // the chunk each happens.
                if wrap(g.rig.yaw - pi) * bend.signum() > 0.10 {
                    saw_turn = true;
                }
                if wrap(g.rig.yaw - g.course_target_yaw()).abs() < 0.04 {
                    settled = true;
                }
                if saw_turn && settled {
                    break;
                }
            }
        }
        assert!(crossed, "the drive never crossed the joint");
        assert!(saw_turn, "the yaw never followed the bend");
        assert!(settled, "the yaw never converged after the turn");
    }

    #[test]
    fn a_held_run_under_convergence_ends_parallel_to_the_course() {
        // The slice-1.1 disease, re-pinned under the assist:
        // start aimed 0.45 rad off the course and hold the
        // stick up. The old trailing rig chased the velocity
        // and spiralled (the error fed itself); the course
        // target is fixed, so the yaw settles onto it, the
        // run's late displacement runs parallel to the course,
        // and the cross-track stays bounded at the veer the
        // initial offset bought — it does not keep growing.
        let mut g = ForestObby::new(straight_course_spec());
        g.confirm();
        for _ in 0..20 {
            g.tick(DT);
        }
        g.rig.orbit(-0.35);
        let start = g.body.pos;
        g.keys = (0.0, -1.0);
        let wrap = crate::game_core::platform3d::wrap_angle;
        let mut cross_max = 0.0f32;
        let mut late = [0.0f32; 2];
        for i in 0..270 {
            if i % 50 == 0 {
                g.jump_press = true;
            }
            g.key_jump = i % 50 < 14;
            g.tick(DT);
            cross_max = cross_max.max((g.body.pos[0] - start[0]).abs());
            if i >= 240 {
                // The late heading, from velocity (a respawn
                // teleport would poison a displacement read).
                late[0] += g.body.vel[0];
                late[1] += g.body.vel[2];
            }
        }
        assert_eq!(g.body.falls, 0, "the drive stayed on the course");
        let pi = std::f32::consts::PI;
        let yaw_err = wrap(g.rig.yaw - pi).abs();
        assert!(yaw_err < 0.03, "the yaw settled on the course: {yaw_err}");
        let late_yaw = late[0].atan2(late[1]);
        let late_err = wrap(late_yaw - pi).abs();
        assert!(
            late_err < 0.08,
            "the run ends parallel to the course: {late_err}"
        );
        assert!(cross_max < 3.2, "cross-track stayed bounded: {cross_max} m");
    }

    #[test]
    fn a_camera_drag_suspends_the_course_follow() {
        // Manual orbit always wins: while the camera stick is
        // held the assist does nothing, and for the grace
        // period after release it still does nothing — only
        // then does the yaw start easing back to the course.
        let mut g = kit();
        g.confirm();
        for _ in 0..20 {
            g.tick(DT);
        }
        let pi = std::f32::consts::PI;
        let wrap = crate::game_core::platform3d::wrap_angle;
        // Aim off the course with the camera stick.
        let cc = cam_stick_rest(390.0, 844.0);
        g.touch_ev(ev(11, PointerPhase::Begin, cc.0, cc.1), 390, 844);
        g.touch_ev(ev(11, PointerPhase::Move, cc.0 - 60.0, cc.1), 390, 844);
        let aimed = g.rig.yaw;
        assert!(wrap(aimed - pi).abs() > 0.4, "the drag aimed off-course");
        // Run forward with the stick still held: no assist.
        // (The hop pattern keeps the body moving over the
        // course's steps, the way a thumb would.)
        g.keys = (0.0, -1.0);
        for i in 0..60 {
            if i % 50 == 0 {
                g.jump_press = true;
            }
            g.key_jump = i % 50 < 14;
            g.tick(DT);
        }
        assert_eq!(g.rig.yaw, aimed, "held camera input suspends the assist");
        // Release: the grace period (2.5 s) still suspends it.
        g.touch_ev(ev(11, PointerPhase::End, cc.0 - 60.0, cc.1), 390, 844);
        for i in 0..120 {
            if i % 50 == 0 {
                g.jump_press = true;
            }
            g.key_jump = i % 50 < 14;
            g.tick(DT);
        }
        assert_eq!(g.rig.yaw, aimed, "the grace period suspends the assist");
        // Past the grace, the yaw eases back toward π.
        for i in 0..180 {
            if i % 50 == 0 {
                g.jump_press = true;
            }
            g.key_jump = i % 50 < 14;
            g.tick(DT);
        }
        assert!(
            wrap(g.rig.yaw - pi).abs() < wrap(aimed - pi).abs() - 0.25,
            "after the grace the assist resumes: yaw {} from {aimed}",
            g.rig.yaw
        );
    }

    #[test]
    fn the_stick_bases_stay_pinned_under_off_centre_presses() {
        // The anchored bases (Saka's amendment, 2026-11-27:
        // 「土台固定」): a press that falls OFF the rest centre
        // still gets the stick on the slot — the base is the
        // layout's pinned base at Begin, and a drag far past
        // the rim never relocates it, for either stick. (The
        // press points are picked clear of the JUMP and FLY
        // discs, which claim their presses first.)
        use crate::game_core::stick::layout;
        let mut g = kit();
        g.confirm();
        for _ in 0..20 {
            g.tick(DT);
        }
        let (w, h) = (390.0, 844.0);
        // MOVE: the press falls well off the anchor, in the
        // stick's half; the drag runs far past the rim.
        g.touch_ev(ev(7, PointerPhase::Begin, 110.0, 560.0), 390, 844);
        assert_eq!(g.finger_id, Some(7), "the press claimed the move stick");
        assert_eq!(
            g.base,
            layout::move_base(w, h),
            "the base is the pinned slot, not the landing point"
        );
        g.touch_ev(ev(7, PointerPhase::Move, 170.0, 600.0), 390, 844);
        assert_eq!(
            g.base,
            layout::move_base(w, h),
            "and a drag past the rim never relocates it"
        );
        // The push is read from the pinned base: the finger
        // sits a full stick-radius and more from the anchor,
        // so the wish is a full push. (Read from a base landed
        // under the press it would barely clear the dead zone.)
        let input = g.current_input();
        let wish_len = input.wish[0].hypot(input.wish[1]);
        assert!(wish_len > 0.9, "push read from the pin: {wish_len}");
        g.touch_ev(ev(7, PointerPhase::End, 170.0, 600.0), 390, 844);
        // CAMERA: the same pinning on the other side. (The
        // press point moved up-right in the confusion-fix
        // pass: the raised JUMP/FLY claim discs now cover the
        // old (230, 560) spot.)
        g.touch_ev(ev(8, PointerPhase::Begin, 270.0, 520.0), 390, 844);
        assert_eq!(g.cam_id, Some(8), "the press claimed the camera stick");
        assert_eq!(
            g.cam_base,
            layout::cam_base(w, h),
            "the camera base is the pinned slot"
        );
        g.touch_ev(ev(8, PointerPhase::Move, 330.0, 480.0), 390, 844);
        assert_eq!(
            g.cam_base,
            layout::cam_base(w, h),
            "and it stays pinned through the drag"
        );
        g.touch_ev(ev(8, PointerPhase::End, 330.0, 480.0), 390, 844);
    }

    /// The autopilot: walk a course's `path`, jumping when the
    /// next waypoint sits above the feet or progress stalls,
    /// riding movers instead of fighting them, and (for the
    /// Fairy) holding ACTION to glide at a rise a jump cannot
    /// make but the flutter can. It plays by the part's rules —
    /// the same inputs a thumb makes. Success is reaching the
    /// goal (`finished`) or passing every waypoint.
    fn autopilot(spec: &ForestObbySpec, stage_idx: usize, char_idx: usize) -> (bool, u32) {
        let sdef = &spec.stages[stage_idx];
        let stage = sdef.to_stage().unwrap();
        autopilot_course(spec, &stage, &sdef.path, char_idx, sdef.spawn_yaw)
    }

    /// The autopilot over an arbitrary assembled course (a stage,
    /// or two chunks joined by the endless assembler).
    fn autopilot_course(
        spec: &ForestObbySpec,
        stage: &Stage,
        path: &[[f32; 3]],
        char_idx: usize,
        spawn_yaw: f32,
    ) -> (bool, u32) {
        let ch = &spec.characters[char_idx];
        let params = ch.params();
        let mut body = Platformer::new(stage, spawn_yaw);
        let mut wp = 1usize;
        let mut stall = 0u32;
        let mut last = body.pos;
        // A latched flight-shortcut target: once picked it is
        // kept until reached — re-scanning every step drops it
        // mid-climb, because the rise shrinks as the flyer
        // climbs toward it.
        let mut latch: Option<[f32; 3]> = None;
        for _step_i in 0..60 * 240 {
            if body.finished {
                return (true, body.falls);
            }
            // A waypoint counts as passed when reached — or,
            // for a flyer who skipped it, when it is clearly
            // below and near (a vertical climb past its level
            // counts: the tower's radius keeps her within 5 m).
            while wp < path.len() {
                let t = path[wp];
                let d = (t[0] - body.pos[0]).hypot(t[2] - body.pos[2]);
                if (d < 0.9 && (t[1] - body.pos[1]).abs() < 1.3)
                    || (t[1] < body.pos[1] - 1.3 && d < 5.0)
                {
                    wp += 1;
                    stall = 0;
                } else {
                    break;
                }
            }
            let target = path[wp.min(path.len() - 1)];
            // The flight shortcut: a flyer aims at a waypoint
            // further along when it sits well above jump reach —
            // take off, rise to its level, land on it. The pick
            // latches (see above); it clears when reached, when
            // the flyer lands at its level, or after a fall.
            if let Some(lt) = latch {
                let d = (lt[0] - body.pos[0]).hypot(lt[2] - body.pos[2]);
                if (d < 0.9 && (lt[1] - body.pos[1]).abs() < 1.3)
                    || (body.grounded && (lt[1] - body.pos[1]).abs() < 0.6 && d < 2.2)
                    || body.pos[1] < lt[1] - 6.0
                {
                    latch = None;
                }
            }
            if latch.is_none() && ch.has_fly() && body.grounded {
                // The glide caps the shortcut: only latch a rise
                // the flutter can actually gain (with margin) —
                // under the old constant-climb model anything up
                // to the stamina ceiling qualified. It also needs
                // runway: the decaying lift takes ~0.8 s to gain
                // the tallest latchable rise, so a target closer
                // than ~3.5 m is met face-first, below its top —
                // those are jumped, not glided.
                let cap = ch
                    .abilities
                    .iter()
                    .find_map(|a| a.fly())
                    .map_or(0.0, |p| p.max_gain() * 0.9);
                for cand in path.iter().skip(wp + 1) {
                    let r = cand[1] - body.pos[1];
                    let d = (cand[0] - body.pos[0]).hypot(cand[2] - body.pos[2]);
                    if r > 1.05 && r < cap && (3.5..6.5).contains(&d) {
                        latch = Some(*cand);
                        break;
                    }
                }
            }
            let shortcut = latch.is_some();
            let target = latch.unwrap_or(target);
            let dx = target[0] - body.pos[0];
            let dz = target[2] - body.pos[2];
            let dist = dx.hypot(dz);
            let mut wish = if dist > 0.05 {
                [dx / dist, dz / dist]
            } else {
                [0.0, 0.0]
            };
            // Riding a mover: stand still and let it carry,
            // unless the waypoint is right there.
            let riding = body.grounded
                && body
                    .ground
                    .is_some_and(|gi| stage.platforms[gi].motion.is_some());
            // At the TARGET-side route endpoint the ride is
            // over: walk off, even when the next waypoint is a
            // platform away. (At the near endpoint the mover is
            // still boarding — walking off there drops the
            // rider into the gap.)
            let at_end = riding
                && body.ground.is_some_and(|gi| {
                    let c = stage.centers_at(body.time)[gi];
                    stage.platforms[gi].motion.as_ref().is_some_and(|m| {
                        let near = m.points.iter().min_by(|a, b| {
                            let da = (a[0] - target[0]).hypot(a[2] - target[2]);
                            let db = (b[0] - target[0]).hypot(b[2] - target[2]);
                            da.total_cmp(&db)
                        });
                        near.is_some_and(|pt| (pt[0] - c[0]).hypot(pt[2] - c[2]) < 0.35)
                    })
                });
            if riding && dist > 0.9 && !at_end {
                wish = [0.0, 0.0];
            }
            let moved = (body.pos[0] - last[0]).hypot(body.pos[2] - last[2]);
            // A stall is trying to move and getting nowhere.
            // Standing still on purpose (a zero wish — waiting
            // for a mover) resets it: waiting is not stalling.
            if wish == [0.0, 0.0] || moved >= 0.004 {
                stall = 0;
            } else if body.grounded {
                stall += 1;
            }
            last = body.pos;
            let rise = target[1] - body.pos[1];
            // Glide discipline: hold ACTION until she is ABOVE
            // the target's level (she must clear its top edge to
            // land on it — cutting at its height strands her
            // against the face) but let go while it is still
            // ahead, because the flutter cannot hover or brake:
            // holding on into the target overshoots the pad.
            let fly = shortcut && body.pos[1] < target[1] + 0.25 && dist > 1.0;
            // Is there floor a stride ahead, near the feet's level?
            // At a platform edge facing a gap or a climb, there is
            // not — that is when a runner jumps.
            let ahead = if wish == [0.0, 0.0] {
                true
            } else {
                let probe = [body.pos[0] + wish[0] * 0.95, body.pos[2] + wish[1] * 0.95];
                let centers = stage.centers_at(body.time);
                stage.platforms.iter().enumerate().any(|(i, p)| {
                    let c = centers[i];
                    (probe[0] - c[0]).abs() < p.size[0] * 0.5 + 0.1
                        && (probe[1] - c[2]).abs() < p.size[2] * 0.5 + 0.1
                        && (p.top(c) - body.pos[1]).abs() < 0.7
                })
            };
            // Movers serving this leg: the target lies at one of
            // their route points. `mover_edge` is the closest
            // footprint-edge distance among them.
            let mut mover_edge = f32::INFINITY;
            {
                let centers = stage.centers_at(body.time);
                for (i, p) in stage.platforms.iter().enumerate() {
                    if let Some(m) = &p.motion {
                        let serves = m
                            .points
                            .iter()
                            .any(|pt| (pt[0] - target[0]).hypot(pt[2] - target[2]) < 2.5);
                        if serves {
                            let c = centers[i];
                            let ex = ((body.pos[0] - c[0]).abs() - p.size[0] * 0.5).max(0.0);
                            let ez = ((body.pos[2] - c[2]).abs() - p.size[2] * 0.5).max(0.0);
                            mover_edge = mover_edge.min(ex.hypot(ez));
                        }
                    }
                }
            }
            // Waiting for a mover: at a bank edge (no floor
            // ahead) with the crossing mover not yet step-on
            // close — stand still instead of walking off. The
            // release distance is 1.2, not the probe's reach:
            // the body stops ~0.95 m short of the edge (the
            // probe's length) plus whatever its deceleration
            // coast leaves, so a mover standing AT the crossing
            // can sit ~1.1 m of edge distance away from the
            // waiting body — a 0.7 release deadlocked the wait
            // once the agility pass (2026-11-27) cut the coast
            // from 0.25 m to 0.16 m. 1.2 still holds the wait
            // while the mover is genuinely away: from the edge
            // itself its footprint must close to step-on reach
            // before the probe lets the body walk on.
            if body.grounded && !riding && !ahead && mover_edge.is_finite() && mover_edge > 1.2 {
                wish = [0.0, 0.0];
                stall = 0; // waiting for the mover is not stalling
            }
            let jump = body.grounded
                && !riding
                && !shortcut
                && wish != [0.0, 0.0]
                && ((rise > 0.35 && dist < 3.0)
                    || (!ahead && dist > 1.2 && mover_edge > 1.6)
                    || stall > 25);
            let input = PlatformInput {
                wish,
                jump_pressed: jump,
                // Hold through the rise: a one-step tap would
                // trigger the variable-height cut and halve it.
                jump_held: jump || body.vel[1] > 0.5,
                action_held: fly,
            };
            body.step(stage, &params, &ch.abilities, &spec.balance, &input, DT);
        }
        (body.finished || wp >= path.len(), body.falls)
    }

    // The agility envelope (2026-11-27): the Mario pass
    // time-compressed the jump arc by k = 1.3, so the course
    // numbers — apex and full-speed jump distance — must stay
    // where the slice-1 feel put them (the windows below are
    // the measured slice-1 values ±~3%), while the response
    // numbers — steps to full speed, to a stop, to full air
    // authority, and the rise time — stay at the new, snappier
    // ceilings. A future feel change that moves the envelope
    // breaks the courses' clearing margin and fails here
    // before it fails on a device.
    #[test]
    fn the_agility_envelope_holds_the_course_numbers() {
        let spec = ForestObbySpec::default();
        let b = &spec.balance;
        let stage = Stage {
            platforms: vec![Platform {
                center: [0.0, -0.25, 0.0],
                size: [400.0, 0.5, 40.0],
                ..Platform::default()
            }],
            spawn: [-20.0, 0.0, 0.0],
            goal: [0.0, 0.0, -12.0],
            kill_y: -8.0,
            ..Stage::default()
        };
        for ch in &spec.characters {
            let params = ch.params();
            let mut p = Platformer::new(&stage, 0.0);
            let idle = PlatformInput::default();
            for _ in 0..10 {
                p.step(&stage, &params, &ch.abilities, b, &idle, DT);
            }
            assert!(p.grounded);
            let run = PlatformInput {
                wish: [1.0, 0.0],
                ..Default::default()
            };
            let mut accel_steps = 0;
            while p.vel[0] < 0.99 * params.run_speed {
                p.step(&stage, &params, &ch.abilities, b, &run, DT);
                accel_steps += 1;
                assert!(accel_steps < 600);
            }
            let mut stop_steps = 0;
            while p.vel[0] > 0.02 * params.run_speed {
                p.step(&stage, &params, &ch.abilities, b, &idle, DT);
                stop_steps += 1;
                assert!(stop_steps < 600);
            }
            while p.vel[0] < 0.99 * params.run_speed {
                p.step(&stage, &params, &ch.abilities, b, &run, DT);
            }
            let rev = PlatformInput {
                wish: [-1.0, 0.0],
                ..Default::default()
            };
            let mut rev_steps = 0;
            while p.vel[0] > -0.99 * params.run_speed {
                p.step(&stage, &params, &ch.abilities, b, &rev, DT);
                rev_steps += 1;
                assert!(rev_steps < 600);
            }
            while p.vel[0] < 0.99 * params.run_speed {
                p.step(&stage, &params, &ch.abilities, b, &run, DT);
            }
            let x0 = p.pos[0];
            let press = PlatformInput {
                wish: [1.0, 0.0],
                jump_pressed: true,
                jump_held: true,
                ..Default::default()
            };
            let held = PlatformInput {
                wish: [1.0, 0.0],
                jump_held: true,
                ..Default::default()
            };
            let ev = p.step(&stage, &params, &ch.abilities, b, &press, DT);
            assert!(ev.jumped);
            let mut rise_steps = if p.vel[1] > 0.0 { 1 } else { 0 };
            let mut apex = p.pos[1];
            let mut air_steps = 1;
            let mut land_speed = 0.0f32;
            while !p.grounded {
                let ev = p.step(&stage, &params, &ch.abilities, b, &held, DT);
                air_steps += 1;
                if p.vel[1] > 0.0 {
                    rise_steps += 1;
                }
                apex = apex.max(p.pos[1]);
                if ev.landed {
                    land_speed = ev.land_speed;
                }
                assert!(air_steps < 600);
            }
            let dist = p.pos[0] - x0;
            // Air authority: jump straight up from standstill with
            // the stick held from the jump step; steps to 99% speed.
            let mut q = Platformer::new(&stage, 0.0);
            for _ in 0..10 {
                q.step(&stage, &params, &ch.abilities, b, &idle, DT);
            }
            q.step(&stage, &params, &ch.abilities, b, &press, DT);
            let mut air_accel_steps = 1;
            while q.vel[0] < 0.99 * params.run_speed {
                q.step(&stage, &params, &ch.abilities, b, &held, DT);
                air_accel_steps += 1;
                assert!(air_accel_steps < 600);
            }
            // (apex window, distance window, rise ceiling in
            // steps) per character: the slice-1 measurements
            // were apex 1.333 / 1.676 / 1.600 / 1.470 and
            // distance 2.913 / 3.417 / 3.373 / 3.120.
            let (apex_lo, apex_hi, dist_lo, dist_hi, rise_max) = match ch.id.as_str() {
                "fairy" => (1.28, 1.37, 2.80, 3.00, 16),
                "jester" => (1.61, 1.73, 3.29, 3.55, 18),
                "princess" => (1.53, 1.66, 3.24, 3.49, 20),
                _ => (1.41, 1.52, 3.01, 3.23, 17), // peasant
            };
            assert!(
                (apex_lo..=apex_hi).contains(&apex),
                "{} apex {apex} left the envelope {apex_lo}..={apex_hi}",
                ch.id
            );
            assert!(
                (dist_lo..=dist_hi).contains(&dist),
                "{} jump distance {dist} left the envelope {dist_lo}..={dist_hi}",
                ch.id
            );
            assert!(
                accel_steps <= 5 && stop_steps <= 5 && air_accel_steps <= 5,
                "{} response dulled: accel {accel_steps} stop {stop_steps} air {air_accel_steps}",
                ch.id
            );
            assert!(
                rise_steps <= rise_max,
                "{} rise {rise_steps} steps exceeds the snappy ceiling {rise_max}",
                ch.id
            );
            assert!(
                land_speed < 15.0,
                "{} lands a plain jump at {land_speed} — the hard-land line",
                ch.id
            );
            assert!(
                rev_steps <= 9,
                "{} reversal takes {rev_steps} steps — the turn must stay tight",
                ch.id
            );
        }
    }

    #[test]
    fn every_stage_is_clearable_by_the_baseline() {
        // The memo's iron rule: the no-ability Peasant, on the
        // standard numbers, clears every stage on its declared
        // path. Falls on the way are allowed (they are free);
        // finishing is the bar.
        let spec = ForestObbySpec::default();
        let base = spec
            .characters
            .iter()
            .position(|c| c.id == "peasant")
            .unwrap();
        for i in 0..spec.stages.len() {
            let (done, falls) = autopilot(&spec, i, base);
            assert!(
                done,
                "stage {} ({}) must clear with the baseline ({} falls)",
                i + 1,
                spec.stages[i].name,
                falls
            );
        }
    }

    /// The solid-decor gates, unit-level: a hard model earns
    /// boxes only where the player can stand — on a static
    /// platform's top, at the item's own height.
    #[test]
    fn solid_decor_earns_colliders_only_where_the_player_can_stand() {
        let spec = ForestObbySpec::default();
        let tower = &spec.stages[2];
        let log = tower
            .decor
            .iter()
            .find(|d| d.glb.ends_with("log.glb"))
            .unwrap();
        let boxes = decor_solids(log, &tower.platforms);
        assert_eq!(
            boxes.len(),
            4,
            "the fallen tree: 3 trunk segments + the root flare"
        );
        // The middle trunk segment, placed: over the island,
        // ~2.9 m tall at the log's 1.2 scale.
        let seg = &boxes[1];
        assert!(
            (seg.center[0] - -8.94).abs() < 0.1,
            "seg x {}",
            seg.center[0]
        );
        assert!(
            (seg.center[2] - -14.60).abs() < 0.1,
            "seg z {}",
            seg.center[2]
        );
        assert!(
            (seg.size[1] - 2.88).abs() < 0.05,
            "seg height {}",
            seg.size[1]
        );
        // Floated three metres up: nothing to stand on, no
        // collider (scenery passing overhead).
        let mut floated = log.clone();
        floated.pos[1] += 3.0;
        assert!(decor_solids(&floated, &tower.platforms).is_empty());
        // Shifted off every platform: same.
        let mut aside = log.clone();
        aside.pos[0] += 30.0;
        assert!(decor_solids(&aside, &tower.platforms).is_empty());
        // A soft model on the same stage earns nothing.
        let mushroom = tower
            .decor
            .iter()
            .find(|d| d.glb.ends_with("mushroom_group.glb"))
            .unwrap();
        assert!(decor_solids(mushroom, &tower.platforms).is_empty());
        // A pad-accent rock on a pad top: one squat box.
        let rock = DecorDef {
            glb: format!("{EF_DIR}/kk_rock1.glb"),
            pos: [0.0, 0.0, -1.0],
            scale: 1.5,
            yaw: 0.0,
        };
        let boxes = decor_solids(&rock, &spec.stages[0].platforms);
        assert_eq!(boxes.len(), 1);
        assert!((boxes[0].size[1] - 0.54 * 1.5).abs() < 1e-4);
        // An islet tree (the generated dressing's crown spot:
        // beside the route, on no platform) earns nothing —
        // fly-through crowns are the dressing convention.
        let pine = DecorDef {
            glb: format!("{EF_DIR}/rb_pine.glb"),
            pos: [14.0, -1.0, -30.0],
            scale: 1.0,
            yaw: 0.0,
        };
        assert!(decor_solids(&pine, &tower.platforms).is_empty());
    }

    /// Saka's fallen tree, reproduced at the sim level: the
    /// baseline strafes sideways into the log lying across
    /// the Fairy Tower's side island. Before the fix the body
    /// crossed the trunk's centre line and left the island;
    /// now it stops at the wood's face and stays standing.
    #[test]
    fn a_solid_overhanging_a_mover_lane_yields_to_the_lane() {
        // Meadows -> Tower: the tower log's root flare reaches
        // over Meadows' ferry lane, so in THIS assembly the
        // flare box yields to the lane (the log keeps its 3
        // trunk boxes); the tower standalone, with no ferry to
        // protect, keeps all 4.
        let spec = ForestObbySpec::default();
        let (stage, _path) = two_chunk_course(
            &spec,
            1,
            2,
            spec.endless.max_gap,
            spec.endless.speed_scale_max,
        );
        // The flare box is the wide AND tall one (its AABB
        // spans ~6.6 x 3.1 m — the course pads are wide but
        // flat); the trunk boxes are the 4.1 m wide, 2.88 m
        // tall ones (nothing else in either stage has that
        // footprint: dressing rocks stay under 1.6 m wide,
        // tree trunks under 1.4 m).
        let flare = |p: &Platform| p.size[0] > 6.0 && p.size[1] > 3.0;
        let trunk = |p: &Platform| (p.size[1] - 2.88).abs() < 0.01 && p.size[0] > 4.0;
        assert!(
            !stage.platforms.iter().any(flare),
            "the flare yields to the ferry lane"
        );
        assert_eq!(
            stage.platforms.iter().filter(|p| trunk(p)).count(),
            3,
            "the trunk boxes stay solid"
        );
        let tower = spec.stages[2].to_stage().unwrap();
        assert!(
            tower.platforms.iter().any(flare),
            "standalone tower keeps the flare solid"
        );
        assert_eq!(
            tower.platforms.iter().filter(|p| trunk(p)).count(),
            3,
            "standalone tower keeps the trunk boxes too"
        );
    }

    #[test]
    fn a_strafe_into_the_fallen_tree_stops_at_the_wood() {
        let spec = ForestObbySpec::default();
        let base = spec
            .characters
            .iter()
            .position(|c| c.id == "peasant")
            .unwrap();
        let ch = &spec.characters[base];
        let run = |spec: &ForestObbySpec| {
            let stage = spec.stages[2].to_stage().unwrap();
            let mut body = Platformer::new(&stage, std::f32::consts::PI);
            // On the island, east of the log, at the middle
            // trunk segment's latitude.
            body.pos = [-6.3, 0.0, -14.6];
            body.grounded = true;
            let mut min_x = body.pos[0];
            for _ in 0..120 {
                let input = PlatformInput {
                    wish: [-1.0, 0.0],
                    ..Default::default()
                };
                body.step(
                    &stage,
                    &ch.params(),
                    &ch.abilities,
                    &spec.balance,
                    &input,
                    DT,
                );
                min_x = min_x.min(body.pos[0]);
            }
            (min_x, body.pos)
        };
        let (min_x, pos) = run(&spec);
        assert!(
            pos[1] == 0.0 && pos[0] > -6.9,
            "stopped at the wood, still on the island: {pos:?}"
        );
        assert!(min_x > -6.9, "never entered the trunk: min x {min_x}");
        // The contrast: the same island with the log struck
        // from its dressing — the strafe crosses the trunk's
        // line and runs off the island's west edge.
        let mut bare = spec.clone();
        bare.stages[2].decor.retain(|d| !d.glb.ends_with("log.glb"));
        let (bare_min, _) = run(&bare);
        assert!(
            bare_min < -8.5,
            "without the tree the strafe crosses: {bare_min}"
        );
    }

    /// The class, not just the tree: a standing tree on a
    /// dressing island stops a strafe at its trunk.
    #[test]
    fn a_strafe_into_a_pad_tree_stops_at_the_trunk() {
        let spec = ForestObbySpec::default();
        let base = spec
            .characters
            .iter()
            .position(|c| c.id == "peasant")
            .unwrap();
        let ch = &spec.characters[base];
        let stage = spec.stages[0].to_stage().unwrap();
        let mut body = Platformer::new(&stage, std::f32::consts::PI);
        // On First Steps' west island, east of its tree.
        body.pos = [-6.2, 0.0, 2.0];
        body.grounded = true;
        for _ in 0..120 {
            let input = PlatformInput {
                wish: [-1.0, 0.0],
                ..Default::default()
            };
            body.step(
                &stage,
                &ch.params(),
                &ch.abilities,
                &spec.balance,
                &input,
                DT,
            );
        }
        assert!(
            body.pos[1] == 0.0 && body.pos[0] > -6.9 && body.pos[0] < -6.4,
            "stopped at the trunk (face at -6.68): {:?}",
            body.pos
        );
    }

    /// The assembled course carries the colliders in its
    /// stage (with the parallel tables intact) but never
    /// draws them: the doc's slabs are the course platforms
    /// only, and the solid flags parallel the decor stream.
    #[test]
    fn assembled_solids_collide_but_never_draw() {
        let g = kit();
        let live = &g.live;
        assert_eq!(live.decor_solid.len(), live.decor.len());
        assert!(
            live.decor_solid.iter().any(|s| *s),
            "the first window carries solid decor (chunk 0 is First Steps)"
        );
        assert!(
            live.drawn_platforms < live.stage.platforms.len(),
            "colliders ride the stage: {} drawn of {}",
            live.drawn_platforms,
            live.stage.platforms.len()
        );
        assert_eq!(live.platform_chunk.len(), live.stage.platforms.len());
        assert_eq!(live.platform_source.len(), live.stage.platforms.len());
        assert_eq!(live.platform_zone.len(), live.stage.platforms.len());
        let slabs = g.doc.props.iter().filter(|p| p.name == "platform").count();
        assert_eq!(slabs, live.drawn_platforms, "no collider draws as a slab");
        let tops = g
            .doc
            .props
            .iter()
            .filter(|p| p.name == "platform top")
            .count();
        assert_eq!(tops, live.drawn_platforms);
    }

    #[test]
    fn the_fairy_clears_the_tower_under_the_glide_model() {
        // Under the glide the Fairy can no longer climb the
        // tower on held flight alone; she clears it the honest
        // way — jumps, the mover, and short flutters. (The
        // flight model itself is pinned in platform3d's tests.)
        let spec = ForestObbySpec::default();
        let (done, _falls) = autopilot(&spec, 2, 0);
        assert!(done, "the Fairy clears the tower with the glide");
    }

    #[test]
    fn three_falls_end_the_run_and_the_best_is_kept() {
        let mut g = kit();
        g.confirm();
        assert_eq!(g.flow.phase, FlowPhase::Play);
        g.distance = 42.0; // pretend the run went somewhere
                           // Drop the body far below its respawn point, three
                           // times: each fall respawns it and costs a life; the
                           // third starts the game-over beat, not the card itself.
        for fall in 1..=3u32 {
            let anchor = g.body.respawn_point(g.stage());
            g.body.pos = [anchor[0], anchor[1] - 30.0, anchor[2]];
            g.body.vel = [0.0, 0.0, 0.0];
            for _ in 0..30 {
                g.tick(DT);
            }
            assert_eq!(g.body.falls, fall, "fall {fall} is counted");
            assert_eq!(
                g.flow.phase,
                FlowPhase::Play,
                "falls 1-2 respawn in play; fall 3 runs its beat first"
            );
            let lives = g.state_value()["lives"].as_u64().unwrap();
            assert_eq!(lives, (3 - fall) as u64, "the HUD lives follow the falls");
        }
        for _ in 0..100 {
            g.tick(DT);
        }
        assert_eq!(g.flow.phase, FlowPhase::Result);
        assert_eq!(g.best_endless, 42, "the distance is the kept best");
        // The save round-trips through from_json.
        let save = g.save_json().unwrap();
        let world = json!({
            "version": 1, "genre": GAME_ID,
            "game": serde_json::from_str::<Value>(&serde_json::to_string(&g.spec).unwrap()).unwrap(),
            "save": serde_json::from_str::<Value>(&save).unwrap(),
        });
        let g2 = ForestObby::from_json(&world.to_string()).unwrap();
        assert_eq!(g2.best_endless, 42);
        assert_eq!(g2.char().id, g.char().id);
    }

    /// Two chunks joined by the assembler at the given joint
    /// difficulty, as one course: entry of the first to exit of
    /// the second, with the kill plane under the lowest platform.
    fn two_chunk_course(
        spec: &ForestObbySpec,
        a: usize,
        b: usize,
        gap: f32,
        speed_scale: f32,
    ) -> (Stage, Vec<[f32; 3]>) {
        let first = place_next(spec, &[], a, 0.0, 1.0);
        let second = place_next(spec, &[first], b, gap, speed_scale);
        let placed = vec![first, second];
        let asm = assemble(spec, &placed, 0..2, placed[0].entry_world(spec));
        let mut stage = asm.stage;
        stage.goal = placed[1].exit_world(spec);
        let low = stage
            .platforms
            .iter()
            .map(|p| p.center[1] - p.size[1] * 0.5)
            .fold(f32::INFINITY, f32::min);
        stage.kill_y = low - 7.0;
        // The route: each chunk's own declared stage path,
        // offset into the world — the joint is simply the step
        // from one chunk's last path point (its goal) to the
        // next chunk's first (its spawn).
        let mut path: Vec<[f32; 3]> = Vec::new();
        for pc in &placed {
            let sdef = &spec.stages[spec.chunks[pc.source].stage];
            for pt in &sdef.path {
                let w = add3(*pt, pc.origin);
                if path.last().is_some_and(|l| dist3(*l, w) < 0.01) {
                    continue;
                }
                path.push(w);
            }
        }
        (stage, path)
    }

    fn baseline_idx(spec: &ForestObbySpec) -> usize {
        spec.characters
            .iter()
            .position(|c| c.id == "peasant")
            .unwrap()
    }

    #[test]
    fn every_chunk_clears_with_the_baseline_at_max_difficulty() {
        // The chunk-level iron rule: each chunk TYPE, joined to
        // itself at the hardest joint the assembler can produce
        // (max gap, max mover speed), still clears with the
        // no-ability baseline character.
        let spec = ForestObbySpec::default();
        let base = baseline_idx(&spec);
        for src in 0..spec.chunks.len() {
            let (stage, path) = two_chunk_course(
                &spec,
                src,
                src,
                spec.endless.max_gap,
                spec.endless.speed_scale_max,
            );
            let yaw = spec.stages[spec.chunks[src].stage].spawn_yaw;
            let (done, falls) = autopilot_course(&spec, &stage, &path, base, yaw);
            assert!(
                done,
                "chunk {src} (stage {}) must clear at max difficulty ({} falls)",
                spec.chunks[src].stage + 1,
                falls
            );
        }
    }

    #[test]
    fn no_chunk_joint_is_impossible_at_max_difficulty() {
        // Every ordered pair of chunks, joined at max gap and
        // max mover speed: the baseline crosses the joint and
        // reaches the second chunk's exit.
        let spec = ForestObbySpec::default();
        let base = baseline_idx(&spec);
        for a in 0..spec.chunks.len() {
            for b in 0..spec.chunks.len() {
                let (stage, path) = two_chunk_course(
                    &spec,
                    a,
                    b,
                    spec.endless.max_gap,
                    spec.endless.speed_scale_max,
                );
                let yaw = spec.stages[spec.chunks[a].stage].spawn_yaw;
                let (done, falls) = autopilot_course(&spec, &stage, &path, base, yaw);
                assert!(
                    done,
                    "joint {a} -> {b} must be crossable at max difficulty ({falls} falls)"
                );
            }
        }
    }

    #[test]
    fn the_assembler_keeps_its_own_rules_over_a_long_course() {
        let spec = ForestObbySpec::default();
        spec.validate().unwrap();
        let (mut placed, mut rng) = generate_course(&spec, 1234);
        for _ in 0..40 {
            let cur = placed.len() - 1;
            extend_placed(&spec, &mut placed, &mut rng, cur);
        }
        assert!(placed.len() > 30, "the course grows: {}", placed.len());
        let mut d_before = 0.0f32;
        for i in 1..placed.len() {
            let (a, b) = (placed[i - 1], placed[i]);
            d_before += spec.chunks[a.source].length;
            assert_ne!(a.source, b.source, "no immediate repeats");
            // The joint is level: exit point and entry point
            // share x and y exactly (placement is a translation).
            let (ea, eb) = (a.exit_world(&spec), b.entry_world(&spec));
            assert!((ea[0] - eb[0]).abs() < 1e-4, "joint {i} x aligns");
            assert!((ea[1] - eb[1]).abs() < 1e-4, "joint {i} y aligns");
            // The gap is the distance ramp's value ±15%, never
            // past the (jittered) max.
            let want = spec.endless.gap_at(d_before);
            assert!(
                b.gap_before >= want * 0.84 && b.gap_before <= want * 1.16,
                "joint {i}: gap {} vs ramp {want}",
                b.gap_before
            );
            assert!(b.gap_before <= spec.endless.max_gap * 1.16);
            assert!(b.speed_scale <= spec.endless.speed_scale_max + 1e-6);
        }
        // Windows assemble with their parallel tables intact.
        for start in (0..placed.len()).step_by(7) {
            let end = (start + 8).min(placed.len());
            let spawn = placed[start].entry_world(&spec);
            let asm = assemble(&spec, &placed, start..end, spawn);
            assert_eq!(asm.crystal_offsets.len(), asm.stage.checkpoints.len());
            assert_eq!(asm.platform_chunk.len(), asm.stage.platforms.len());
            assert_eq!(asm.platform_source.len(), asm.stage.platforms.len());
            assert_eq!(asm.platform_zone.len(), asm.stage.platforms.len());
            assert_eq!(asm.stage.spawn, spawn);
        }
    }

    /// The rich pass's placement discipline, re-checked from
    /// outside the generator: for every chunk source at a few
    /// placements, pad accents stand on a static pad's top
    /// clear of the route, and everything else (islet rocks,
    /// their trees, under-hangers) keeps its box off every
    /// platform's swept box.
    #[test]
    fn generated_dressing_stays_off_the_route() {
        let spec = ForestObbySpec::default();
        let mut total = 0usize;
        for source in 0..spec.chunks.len() {
            let sdef = &spec.stages[spec.chunks[source].stage];
            let boxes: Vec<([f32; 3], [f32; 3])> =
                sdef.platforms.iter().map(plat_swept_aabb).collect();
            for origin in [[0.0, 0.0, 0.0], [13.7, 2.0, -51.3], [-7.25, 11.0, -123.9]] {
                let pc = PlacedChunk {
                    source,
                    origin,
                    gap_before: 0.0,
                    speed_scale: 1.0,
                };
                let items = chunk_dressing(&spec, &pc, &[], 0);
                total += items.len();
                for (d, _) in &items {
                    let name = d.glb.rsplit('/').next().unwrap();
                    // A pad accent stands on a static pad's top;
                    // anything else (islet rocks and crowns,
                    // hangers) answers to the box rule below. A
                    // misplaced accent fails the box rule too —
                    // its box sits inside its pad's swept box.
                    let on_pad = sdef.platforms.iter().any(|p| {
                        p.kind == "static"
                            && (d.pos[0] - p.center[0]).abs() <= p.size[0] * 0.5 - 0.15
                            && (d.pos[2] - p.center[2]).abs() <= p.size[2] * 0.5 - 0.15
                            && (d.pos[1] - (p.center[1] + p.size[1] * 0.5)).abs() < 0.05
                    });
                    if DRESS_ACCENTS.iter().any(|a| a.0 == name) && on_pad {
                        assert!(
                            path_dist_xz(&sdef.path, d.pos[0], d.pos[2]) >= 1.1,
                            "{name} at {:?} crowds the route",
                            d.pos
                        );
                    } else {
                        let b = dress_aabb(name, d.pos, d.scale);
                        assert!(
                            !boxes.iter().any(|p| aabb_overlap(b, *p, 0.15)),
                            "{name} at {:?} (scale {}) intersects a platform",
                            d.pos,
                            d.scale
                        );
                        // Crown trees keep the camera corridor:
                        // their AABB clears every platform by
                        // 1.25 m, so a crown can never sit on the
                        // runner's head or hide the next pad.
                        if DRESS_TREES.iter().any(|t| t.0 == name) {
                            assert!(
                                !boxes.iter().any(|p| aabb_overlap(b, *p, 1.25)),
                                "{name} at {:?} (scale {}) crowds the camera corridor",
                                d.pos,
                                d.scale
                            );
                        }
                        // Islet rocks keep horizontal clearance
                        // from the route; an under-hanger (the
                        // small rock3) clears it vertically
                        // instead — the box check above is its
                        // discipline.
                        if name == "cliff.glb" || (name == "kk_rock3.glb" && d.scale >= 4.5) {
                            let (r, _, _) = dress_dims(name);
                            assert!(
                                path_dist_xz(&sdef.path, d.pos[0], d.pos[2]) >= r * d.scale + 2.0,
                                "{name} at {:?} crowds the route",
                                d.pos
                            );
                        }
                    }
                }
            }
        }
        assert!(total >= 15, "the course actually grows dressing: {total}");
    }

    /// The joint rule: on a real generated course, dressing
    /// also clears the NEIGHBOUR chunks' platforms — the first
    /// rich build grew a spruce onto a chunk entry because the
    /// generator only knew its own chunk's pads.
    #[test]
    fn generated_dressing_clears_the_neighbour_chunks_too() {
        let spec = ForestObbySpec::default();
        for seed in [
            spec.seed,
            spec.seed.wrapping_add(0x9e37_79b9),
            spec.seed.wrapping_add(123_457),
        ] {
            let (placed, _rng) = generate_course(&spec, seed);
            for (pi, pc) in placed.iter().enumerate() {
                let sdef = &spec.stages[spec.chunks[pc.source].stage];
                let mut boxes: Vec<([f32; 3], [f32; 3])> =
                    sdef.platforms.iter().map(plat_swept_aabb).collect();
                let foreign = foreign_boxes(&spec, &placed, pi);
                boxes.extend(foreign.iter().copied());
                for (d, _) in chunk_dressing(&spec, pc, &foreign, 0) {
                    let name = d.glb.rsplit('/').next().unwrap();
                    let on_pad = sdef.platforms.iter().any(|p| {
                        p.kind == "static"
                            && (d.pos[0] - p.center[0]).abs() <= p.size[0] * 0.5 - 0.15
                            && (d.pos[2] - p.center[2]).abs() <= p.size[2] * 0.5 - 0.15
                            && (d.pos[1] - (p.center[1] + p.size[1] * 0.5)).abs() < 0.05
                    });
                    if DRESS_ACCENTS.iter().any(|a| a.0 == name) && on_pad {
                        continue; // a pad accent answers to its own pad only
                    }
                    let b = dress_aabb(name, d.pos, d.scale);
                    assert!(
                        !boxes.iter().any(|p| aabb_overlap(b, *p, 0.15)),
                        "{name} at {:?} (chunk {pi}, seed {seed}) intersects a platform \
                         of its own or a neighbour chunk",
                        d.pos
                    );
                    if DRESS_TREES.iter().any(|t| t.0 == name) {
                        assert!(
                            !boxes.iter().any(|p| aabb_overlap(b, *p, 1.25)),
                            "{name} at {:?} (chunk {pi}, seed {seed}) crowds the camera \
                             corridor of its own or a neighbour chunk",
                            d.pos
                        );
                    }
                }
            }
        }
    }

    /// S5's tier pin, mirroring S1: hints thin the dressing
    /// stream (nested prefixes under the hash order) and never
    /// touch a course prop — platforms, checkpoints, sea and
    /// backdrop are identical at every tier.
    #[test]
    fn quality_hints_thin_the_dressing_and_never_the_course() {
        let mut g = kit();
        assert!(g.supports_quality_tiers());
        let course_ids = |g: &ForestObby| {
            g.doc
                .props
                .iter()
                .filter(|p| p.name != "decor")
                .map(|p| p.id.clone())
                .collect::<std::collections::BTreeSet<_>>()
        };
        let decor_ids = |g: &ForestObby| {
            g.doc
                .props
                .iter()
                .filter(|p| p.name == "decor")
                .map(|p| p.id.clone())
                .collect::<std::collections::BTreeSet<_>>()
        };
        let full = decor_ids(&g);
        let course = course_ids(&g);
        assert_eq!(
            full.len(),
            g.live.decor.len(),
            "the max tier draws every dressing item"
        );
        g.set_quality_hints(0.3, 0.4); // the safe tier's knobs
        g.build_doc();
        let safe = decor_ids(&g);
        assert!(
            safe.len() < full.len() / 2,
            "safe keeps a fifth-ish of the dressing: {}/{}",
            safe.len(),
            full.len()
        );
        assert_eq!(course_ids(&g), course, "the course never thins");
        g.set_quality_hints(0.75, 0.75); // mid
        g.build_doc();
        let mid = decor_ids(&g);
        assert!(safe.is_subset(&mid) && mid.is_subset(&full));
        assert!(mid.len() > safe.len() && mid.len() < full.len());
        g.set_quality_hints(1.4, 1.0); // back to max: the identical set
        g.build_doc();
        assert_eq!(decor_ids(&g), full);
    }

    /// The world fixture pins the candy tiers (S1's shape):
    /// every tier keeps the authored bloom, mid is exactly the
    /// pre-tier Legacy picture, max is the full treatment with
    /// the garden's tightened softness.
    #[test]
    fn the_world_fixture_pins_the_candy_tiers() {
        let raw = include_str!("../tests/fixtures/forest_obby_world.json");
        let v: Value = serde_json::from_str(raw).unwrap();
        let over = v
            .get("quality_tiers")
            .expect("the fixture carries the tier override");
        let spec = crate::quality::QualitySpec::with_overrides(over).unwrap();
        for n in crate::quality::TIER_NAMES {
            assert_eq!(spec.tiers[n].bloom_scale, 1.0, "tier {n}");
        }
        let mid = &spec.tiers["mid"];
        assert_eq!(mid.picture, "legacy");
        assert_eq!(mid.ssao, 0.0);
        assert!(!mid.taa && !mid.shadow_pcss && mid.shadow_cascades == 1);
        let max = &spec.tiers["max"];
        assert_eq!(max.ssao, 4.0);
        assert!(max.taa && max.shadow_pcss);
        assert_eq!(max.shadow_cascades, 3);
        assert!(
            (max.shadow_softness - 1.4).abs() < 1e-6,
            "max softness {}",
            max.shadow_softness
        );
    }

    /// The session serves the tier spec for this kit — the
    /// page's probe and perf.js's Find-my-limit gate on exactly
    /// this — and a tier can be installed.
    #[test]
    fn the_session_serves_the_tier_spec() {
        let mut s = crate::session::SharedSession::default();
        s.load_game_json(include_str!("../tests/fixtures/forest_obby_world.json"))
            .unwrap();
        let q = s.quality_json();
        assert_ne!(q, "{}", "a tiered game serves its spec");
        assert!(s.set_quality_tier("max"));
        assert_eq!(s.quality_tier(), "max");
    }

    /// The rich picture, pinned at the doc level: the physical
    /// sky is on, the sea is the water material under the G2
    /// clear-water pass, the backdrop ring stands when its
    /// model is present, and the sun's direction is explicit
    /// (a zero direction would let it swing with the camera).
    #[test]
    fn the_doc_carries_the_rich_picture() {
        let g = kit();
        let d = &g.doc;
        assert_eq!(d.sky_atmosphere, Some(true));
        assert_eq!(d.water_clear, Some(true), "G2 clear water");
        assert_eq!(d.water_fade, Some(0.5));
        let sea = d
            .props
            .iter()
            .find(|p| p.name == "sea")
            .expect("the sea is drawn");
        assert_eq!(sea.model, "water", "the sea is the water material");
        if glb_ready("assets/models/forest_fps/bg_trees.glb") {
            assert_eq!(
                d.props.iter().filter(|p| p.name == "backdrop").count(),
                4,
                "the tree-line ring stands around the anchor"
            );
        }
        let dir = d.lights[0].direction.expect("the sun has a direction");
        assert!(
            dir[1] < -0.5,
            "the sun is explicit and high: {dir:?} (the spawn frame's sun, held)"
        );
        // Every dressing model is declared from frame 1 (as a
        // disabled "model" prop — declare_models' shape).
        for m in DRESSING_MODELS {
            let path = format!("{EF_DIR}/{m}");
            if glb_ready(&path) {
                assert!(
                    d.props
                        .iter()
                        .any(|p| { p.name == "model" && p.gltf.as_deref() == Some(path.as_str()) }),
                    "{m} is declared"
                );
            }
        }
        // The landmark pieces too: a boundary 200 m in must
        // find its model already resident.
        for m in LANDMARK_MODELS {
            let path = format!("{EF_DIR}/{m}");
            if glb_ready(&path) {
                assert!(
                    d.props
                        .iter()
                        .any(|p| { p.name == "model" && p.gltf.as_deref() == Some(path.as_str()) }),
                    "{m} is declared"
                );
            }
        }
    }

    /// The theme bands: zones resolve by chunk index (a
    /// boundary only ever falls on a chunk joint), cycle
    /// through the table, and zone 1 is the shipped rich look
    /// — no tint override, the rich grade byte for byte.
    #[test]
    fn zones_resolve_by_chunk_and_cycle() {
        let spec = ForestObbySpec::default();
        assert_eq!(spec.zones.len(), 4);
        assert_eq!(spec.zone_index_of_chunk(0), 0);
        assert_eq!(spec.zone_index_of_chunk(4), 0);
        assert_eq!(spec.zone_index_of_chunk(5), 1);
        assert_eq!(spec.zone_index_of_chunk(10), 2);
        assert_eq!(spec.zone_index_of_chunk(15), 3);
        assert_eq!(spec.zone_index_of_chunk(20), 0, "the zones cycle");
        assert_eq!(spec.zone_ordinal_of_chunk(23), 4);
        let z0 = &spec.zones[0];
        assert!(
            z0.theme.is_none() && z0.accent.is_none(),
            "zone 1 keeps source themes"
        );
        let g = z0.grade();
        assert_eq!(g.sky, [168.0, 216.0, 250.0]);
        assert_eq!(g.sea, [84.0, 186.0, 222.0]);
        assert_eq!(g.backdrop, [138.0, 186.0, 148.0]);
        assert_eq!(g.sun, [1.0, 0.96, 0.86]);
        assert_eq!(g.sun_intensity, 1.35);
        assert_eq!(g.exposure, 1.12);
        assert_eq!((g.fog_start, g.fog_end), (45.0, 170.0));
        assert_eq!(z0.crown_crystal, 0.25, "zone 1 keeps the rich crown odds");
        // A broken zone table is a spec error, not a look.
        let mut bad = ForestObbySpec::default();
        bad.zones[1].accent_weights = [0.0; 5];
        assert!(bad.validate().is_err(), "a zeroed weight table is rejected");
        let mut bad2 = ForestObbySpec::default();
        bad2.zones.clear();
        assert!(bad2.validate().is_err(), "an empty zone table is rejected");
    }

    /// The doc wears the zones: platforms of a zone-2 chunk
    /// take the zone's tint override while zone-1 platforms
    /// keep their source themes, and the sky grade lerps
    /// across the boundary chunk — zone 1's sky at its entry,
    /// zone 2's at its exit, never a hard cut in between.
    #[test]
    fn the_doc_wears_zone_tints_and_the_grade_lerps() {
        let mut g = kit();
        // Title: the plain zone-1 grade.
        assert_eq!(g.doc.sky, Some([168, 216, 250, 255]));
        // The initial window already spans the first boundary
        // (chunks 5..8 are zone 2): a static platform of chunk
        // 5 wears Mushroom Valley's tint; one of chunk 0 keeps
        // its source theme.
        let plat_color = |g: &ForestObby, chunk: usize| {
            g.live
                .platform_chunk
                .iter()
                .enumerate()
                .find(|(_, c)| **c == chunk)
                .map(|(i, _)| {
                    let id = format!("prop:plat-{i}");
                    g.doc
                        .props
                        .iter()
                        .find(|p| p.id == id)
                        .and_then(|p| p.color)
                        .expect("the platform prop carries a colour")
                })
                .expect("the chunk is in the window")
        };
        assert_eq!(plat_color(&g, 5), [240, 168, 96], "zone 2 tint override");
        let src_theme = g.spec.stages[g.live.platform_source[0]].theme;
        assert_eq!(
            plat_color(&g, 0),
            src_theme,
            "zone 1 keeps the source theme"
        );
        // The lerp: stand at the boundary chunk's entry and
        // exit during play and read the sky.
        g.start_run();
        g.cur_chunk = 4; // the last chunk of zone 1
        let pc = g.placed[4];
        let (e, x) = (pc.entry_world(&g.spec), pc.exit_world(&g.spec));
        g.body.pos = e;
        g.build_doc();
        assert_eq!(
            g.doc.sky,
            Some([168, 216, 250, 255]),
            "zone 1 sky at the entry"
        );
        g.body.pos = x;
        g.build_doc();
        assert_eq!(
            g.doc.sky,
            Some([250, 216, 175, 255]),
            "zone 2 sky at the exit"
        );
        g.body.pos = [e[0], e[1], (e[2] + x[2]) * 0.5];
        g.build_doc();
        let mid = g.doc.sky.expect("a sky");
        assert!(
            mid[0] > 190 && mid[0] < 240,
            "mid-crossing the sky is between the zones: {mid:?}"
        );
    }

    /// Zone weights steer the dressing picks: with only the
    /// flower category weighted, every pad accent is a flower;
    /// with only cherry weighted, every crown tree is a
    /// cherry. (The flower category is the clean probe: no
    /// other dressing path emits one — the crown tuft's grass
    /// is placed directly, not picked.)
    #[test]
    fn zone_weights_steer_the_dressing_picks() {
        let mut spec = ForestObbySpec::default();
        spec.zones[0].accent_weights = [0.0, 1.0, 0.0, 0.0, 0.0];
        spec.zones[0].tree_weights = [0.0, 1.0, 0.0];
        spec.validate().unwrap();
        let (placed, _rng) = generate_course(&spec, spec.seed);
        let mut accents = 0usize;
        let mut trees = 0usize;
        for pc in &placed {
            for (d, _) in chunk_dressing(&spec, pc, &[], 0) {
                let name = d.glb.rsplit('/').next().unwrap();
                if DRESS_ACCENTS.iter().any(|a| a.0 == name) && name != "kk_grass1.glb" {
                    accents += 1;
                    assert!(
                        name == "ur_flowers_red.glb" || name == "ur_flowers_yellow.glb",
                        "only flowers are weighted, got {name}"
                    );
                }
                if DRESS_TREES.iter().any(|t| t.0 == name) {
                    trees += 1;
                    assert_eq!(name, "rb_cherry.glb", "only cherries are weighted");
                }
            }
        }
        assert!(accents > 0, "the course grows accents: {accents}");
        assert!(trees > 0, "the course grows crown trees: {trees}");
    }

    /// Landmarks: at every zone boundary the generator stands
    /// a piece beside the route — cycling through the table —
    /// under the placement discipline re-checked from outside:
    /// its box clears every platform of its own and the
    /// neighbour chunks, it keeps the route-distance rule, and
    /// it stands within the visibility cap of the exit point.
    /// Most boundaries grow one; the course never waits for
    /// decor, so a fully blocked boundary may skip.
    #[test]
    fn landmarks_stand_beside_the_route_at_zone_boundaries() {
        let spec = ForestObbySpec::default();
        let zc = spec.endless.zone_chunks as usize;
        let mut boundaries = 0usize;
        let mut grown = 0usize;
        for seed in [
            spec.seed,
            spec.seed.wrapping_add(0x9e37_79b9),
            spec.seed.wrapping_add(123_457),
        ] {
            let (mut placed, mut rng) = generate_course(&spec, seed);
            for _ in 0..8 {
                let cur = placed.len() - 1;
                extend_placed(&spec, &mut placed, &mut rng, cur);
            }
            for (pi, pc) in placed.iter().enumerate() {
                if (pi + 1) % zc != 0 {
                    continue;
                }
                boundaries += 1;
                let ordinal = (pi + 1) / zc - 1;
                let foreign = foreign_boxes(&spec, &placed, pi);
                let Some(lm) = chunk_landmark(&spec, pc, ordinal, &foreign) else {
                    continue;
                };
                grown += 1;
                let piece = &spec.landmarks.pieces[ordinal % spec.landmarks.pieces.len()];
                assert_eq!(
                    lm.glb,
                    format!("{EF_DIR}/{}", piece.glb),
                    "the pieces cycle by boundary"
                );
                let sdef = &spec.stages[spec.chunks[pc.source].stage];
                let b = landmark_aabb(piece, lm.pos);
                let mut boxes: Vec<([f32; 3], [f32; 3])> =
                    sdef.platforms.iter().map(plat_swept_aabb).collect();
                boxes.extend(foreign.iter().copied());
                assert!(
                    !boxes.iter().any(|p| aabb_overlap(b, *p, 1.4)),
                    "{} at {:?} (chunk {pi}, seed {seed}) crowds a platform",
                    piece.glb,
                    lm.pos
                );
                assert!(
                    path_dist_xz(&sdef.path, lm.pos[0], lm.pos[2])
                        >= piece.radius * piece.scale + 1.4,
                    "{} at {:?} crowds the route",
                    piece.glb,
                    lm.pos
                );
                let d_exit = ((lm.pos[0] - sdef.goal[0]).powi(2)
                    + (lm.pos[2] - sdef.goal[2]).powi(2))
                .sqrt();
                assert!(
                    d_exit <= spec.landmarks.max_offset_m,
                    "{} stands {d_exit} m from its exit — past the visibility cap",
                    piece.glb
                );
            }
        }
        assert!(boundaries >= 6, "the seeds hold boundaries: {boundaries}");
        assert!(
            grown as f32 >= boundaries as f32 * 0.6,
            "most boundaries grow a landmark: {grown}/{boundaries}"
        );
        // The assembler surfaces them in a long window.
        let (placed, _rng) = generate_course(&spec, spec.seed);
        let spawn = placed[0].entry_world(&spec);
        let asm = assemble(&spec, &placed, 0..placed.len().min(12), spawn);
        assert!(
            !asm.landmarks.is_empty(),
            "a 12-chunk window holds a boundary landmark"
        );
    }
}
