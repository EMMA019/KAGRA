//! Kyoto Garden: a PC-max-output showcase diorama for the KAGRA renderer.
//!
//! Not a game: a small Kyoto miniature garden — an arched wooden bridge
//! over a stream, two lit stone lanterns, a wooden house with glowing
//! shoji, a bamboo grove, mossy Poly Haven rocks and falling maple
//! leaves — built to field the renderer's existing top tier all at once
//! (renderer roadmap R0+R1, `~/workspace/kagra-renderer-roadmap.md`):
//! atmosphere sky at golden hour, cascaded PCSS sun shadows, SSAO, DOF,
//! ACES + warm LUT, TAA, an HDRI-style env strip for IBL, the water
//! material, and `game_core::fx` ambient emitters. The shipping kits
//! never ask for most of this together; this scene asks for all of it,
//! on purpose, and a slow cinematic camera orbits the garden so the
//! owner can watch it move.
//!
//! Assets: Poly Haven CC0 models re-converted with their normal / ORM
//! maps KEPT (the shipping pipeline strips them; gap (b) of the audit),
//! ambientCG CC0 ground sets, and small drawn textures (shoji, leaves,
//! sunset env, wood) generated for this demo. The bridge, house,
//! lanterns and bamboo are code-built from primitives — the reference
//! (a Godot "drawn in code alone" garden) was too.
//!
//! Built from the Starter template (`scripts/new_kit.py`): the flow,
//! the fixed-step driver ([`tick_frame`]) and the host plumbing are the
//! template's; the garden itself is this file's own part.

use std::cell::Cell;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::flow::{FlowPhase, GameFlow};
use crate::game_core::camera_rig::OrbitRig;
use crate::game_core::fx::{
    flicker_intensity, AmbientEmitter, AmbientEmitters, AtlasSpec, FlickerSpec, FxPool, FxSpec,
    KindSpec,
};
use crate::game_core::swarm::Rng;
use crate::game_core::{declare_models, tick_frame, Core, Kit};
use crate::hop_beat::{glb_prop, glb_ready, light, prop};
use crate::input::PointerEvent;
use crate::scene::{DrawList, TextAlign, TextFace, TextQuad};
use crate::strokes::PointBlend;
use crate::world_doc::{WorldCamera, WorldDoc, WorldProp};

/// The `genre` of this kit's world file (and the `game.id` default).
pub const GAME_ID: &str = "garden_demo";

/// True for a world file whose `genre` is this kit's.
pub fn is_garden_demo_dump(json: &str) -> bool {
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

const GROUND_GLB: &str = "assets/models/garden_demo/ground.glb";
const BED_GLB: &str = "assets/models/garden_demo/streambed_unit.glb";
const FIR_GLB: &str = "assets/models/garden_demo/fir_tree_01.glb";
const ISLAND_GLB: &str = "assets/models/garden_demo/island_tree_02.glb";
const SEARSIA_GLB: &str = "assets/models/garden_demo/searsia_lucida.glb";
const ROCK1_GLB: &str = "assets/models/garden_demo/rock_moss_set_01.glb";
const ROCK2_GLB: &str = "assets/models/garden_demo/rock_moss_set_02.glb";
const BOULDER_GLB: &str = "assets/models/garden_demo/boulder_01.glb";
const ROCKFACE_GLB: &str = "assets/models/garden_demo/rock_face_01.glb";
const FERN_GLB: &str = "assets/models/garden_demo/fern_02.glb";
const SHRUB_GLB: &str = "assets/models/garden_demo/shrub_01.glb";
const MOSS_GLB: &str = "assets/models/garden_demo/moss_01.glb";
const STUMP_GLB: &str = "assets/models/garden_demo/tree_stump_01.glb";
const TRUNK_GLB: &str = "assets/models/garden_demo/dead_tree_trunk.glb";
const GRASS_GLB: &str = "assets/models/garden_demo/grass_medium_01.glb";
const ROOTS_GLB: &str = "assets/models/garden_demo/pine_roots.glb";

/// Every GLB the scene may show, declared from the first frame
/// (first-occurrence rule: the GPU mesh set never changes mid-run).
const MODELS: &[&str] = &[
    GROUND_GLB,
    BED_GLB,
    FIR_GLB,
    ISLAND_GLB,
    SEARSIA_GLB,
    ROCK1_GLB,
    ROCK2_GLB,
    BOULDER_GLB,
    ROCKFACE_GLB,
    FERN_GLB,
    SHRUB_GLB,
    MOSS_GLB,
    STUMP_GLB,
    TRUNK_GLB,
    GRASS_GLB,
    ROOTS_GLB,
];

const SHOJI_TEX: &str = "assets/textures/garden_demo/shoji.png";
const WOOD_TEX: &str = "assets/textures/garden_demo/wood.png";
const LEAF_TEX: &str = "assets/textures/garden_demo/leaf_atlas.png";
const BAMBOO_LEAF_TEX: &str = "assets/textures/garden_demo/bamboo_leaf.png";
const ENV_TEX: &str = "assets/textures/garden_demo/env_sunset.png";
/// G7, PC profile only: a real HDRI (Poly Haven `sunny_vondelpark`,
/// CC0) folded into an equirect PNG — see REPORT-G7-GRASS2.md.
const ENV_PC_TEX: &str = "assets/textures/garden_demo/env_vondelpark.png";
// G4 weathering set: one drawn height/moss field, three maps that
// agree (generator: weathered_stone in make_textures.py). The image's
// bottom rows are the prop's bottom edge on box sides and the
// cylinder side alike, so the moss creeps up from the waterline.
const STONE_TEX: &str = "assets/textures/garden_demo/stone_weathered.png";
const STONE_ORM: &str = "assets/textures/garden_demo/stone_weathered_orm.png";
const STONE_NORMAL: &str = "assets/textures/garden_demo/stone_weathered_normal.png";

const LITTER_TEX: &str = "assets/textures/garden_demo/leaf_litter.png";

// ------------------------------------------------------------------ spec ----

fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GardenDemoSpec {
    pub id: String,
    pub title: String,
    /// Seed for the deterministic scatter (ferns, shrubs, bamboo jitter).
    pub seed: u32,
    /// PC output profile (G6): the same garden, declared for a
    /// desktop GPU (12 GB class) — meadow-class grass and a low
    /// in-grass camera pass. A data switch in the world file, not a
    /// fork of the kit: absent (the default) is the shipping garden,
    /// and the flag is never serialized back out, so `world_value()`
    /// — and with it the baked fixture and every phone build —
    /// stays byte-identical.
    #[serde(default, skip_serializing_if = "is_false")]
    pub pc: bool,
    /// Music and sound cues for the page. Passed through; the demo is silent.
    pub audio: Option<Value>,
}

impl Default for GardenDemoSpec {
    fn default() -> Self {
        Self {
            id: GAME_ID.into(),
            title: "Kyoto Garden".into(),
            seed: 20261126,
            pc: false,
            audio: Some(json!({"enabled": false})),
        }
    }
}

impl GardenDemoSpec {
    pub fn from_value(v: &Value) -> Result<Self, String> {
        let spec: Self =
            serde_json::from_value(v.clone()).map_err(|e| format!("garden_demo spec: {e}"))?;
        Ok(spec)
    }
}

// -------------------------------------------------------------------- fx ----

const LEAF_KIND: usize = 0;

fn leaf_fx_spec() -> FxSpec {
    let mut leaf = KindSpec {
        name: "maple_leaf".into(),
        drag: 0.55,
        gravity: 0.32,
        color: [255, 255, 255],
        sizes: [0.09, 0.102, 0.085],
        alphas: [235, 235, 110],
        atlas: Some(0),
        frame0: 0,
        frames: 4,
        looped: true,
        fps: 5.0,
        spin: 2.4,
        ..KindSpec::default()
    };
    leaf.blend = PointBlend::Alpha;
    leaf.floor = 0.03;
    leaf.bounce = 0.0;
    FxSpec {
        atlases: vec![AtlasSpec {
            texture: LEAF_TEX.into(),
            cols: 2,
            rows: 2,
        }],
        kinds: vec![leaf],
        cap: [64, 160, 420],
    }
}

fn leaf_emitters() -> Vec<AmbientEmitter> {
    vec![
        // The west island tree's canopy: a steady local rain of its
        // own leaves. (It used to hang over the east "maple"; that
        // tree was removed in G4, so the leaf rain moved with the
        // remaining broadleaf.)
        AmbientEmitter {
            kind: LEAF_KIND,
            area: [-3.2, -8.2, 2.6, 2.6],
            height: [3.2, 5.6],
            every: 0.45,
            batch: 2,
            drift: [0.30, 0.22],
            speed: 0.5,
            up: -0.25,
            life: 10.0,
        },
        // A sparse garden-wide drift so every camera angle has leaves.
        AmbientEmitter {
            kind: LEAF_KIND,
            area: [0.0, 0.0, 10.0, 7.0],
            height: [3.0, 5.5],
            every: 1.3,
            batch: 2,
            drift: [0.34, 0.20],
            speed: 0.45,
            up: -0.22,
            life: 11.0,
        },
    ]
}

/// The stone lanterns' flame wobble (gentler than the street lamps').
const LANTERN_FLICKER: FlickerSpec = FlickerSpec {
    depth: 0.18,
    rate: 0.7,
    sputter_depth: 0.4,
    sputter_secs: 3.1,
};

// ------------------------------------------------------------------- run ----

pub struct GardenDemo {
    spec: GardenDemoSpec,
    core: Core,
    flow: GameFlow,
    doc: WorldDoc,
    /// Seconds on the showcase clock (title and play share it).
    t: f32,
    fx: FxPool,
    emitters: AmbientEmitters,
    lang_ja: bool,
    /// Graphics-tier hint (`quality.rs`): the tier's `atmo` knob,
    /// 1.4 at max. The ground-cover scatter follows it (see
    /// [`GardenDemo::density`]). Defaults to the max tier's value so
    /// the un-hinted doc — tests, the fixture, the first frame — is
    /// the full garden this kit is tuned at.
    hint_atmo: f32,
    /// The canvas in pixels, from the last HUD call.
    size: Cell<(f32, f32)>,
}

impl std::fmt::Debug for GardenDemo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GardenDemo")
            .field("id", &self.spec.id)
            .field("t", &self.t)
            .field("phase", &self.flow.phase.name())
            .finish_non_exhaustive()
    }
}

impl GardenDemo {
    pub fn new(spec: GardenDemoSpec) -> Self {
        let mut flow = GameFlow::new(spec.id.clone());
        flow.title = spec.title.clone();
        flow.tagline = String::new();
        let mut fx = FxPool::new(leaf_fx_spec(), spec.seed ^ 0x1eaf);
        fx.set_tier(2);
        let mut emitters = AmbientEmitters::new(leaf_emitters(), spec.seed ^ 0x5eed);
        // First-occurrence rule: the air is already full of leaves on
        // the first frame.
        emitters.prime(&mut fx, 14.0);
        let mut g = Self {
            spec,
            core: Core::default(),
            flow,
            doc: WorldDoc::default(),
            t: 0.0,
            fx,
            emitters,
            lang_ja: false,
            hint_atmo: 1.4,
            size: Cell::new((1920.0, 1080.0)),
        };
        g.core.stats.alive = true;
        g.build_doc();
        g
    }

    pub fn from_json(json: &str) -> Result<Self, String> {
        let value: Value =
            serde_json::from_str(json).map_err(|e| format!("garden_demo dump: {e}"))?;
        let spec = match value.get("game") {
            Some(g) => GardenDemoSpec::from_value(g)?,
            None => GardenDemoSpec::default(),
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
        json!({"version": 1, "genre": GAME_ID, "game": game})
    }

    /// The graphics-tier knobs only the kit can apply (`quality.rs`):
    /// the ground-cover scatter thins with the tier's `atmo` share.
    /// Picture only — the camera, the water and the light never read
    /// it. The doc rebuilds every frame, so a tier change lands on
    /// the next frame by itself.
    pub fn set_quality_hints(&mut self, atmo: f32, _particles: f32) {
        self.hint_atmo = atmo;
    }

    /// Scatter density for the active tier: the full set is the max
    /// tier's (`atmo` 1.4), and each scatter stream keeps a PREFIX of
    /// its full placements as the share drops, so a thinner garden is
    /// the same garden with pieces missing — never a different one.
    fn density(&self) -> f32 {
        (self.hint_atmo / 1.4).clamp(0.2, 1.0)
    }

    // ---- flow

    pub fn confirm(&mut self) {
        match self.flow.phase {
            FlowPhase::Title | FlowPhase::Result => self.flow.enter_play(),
            FlowPhase::Pause => self.flow.resume(),
            FlowPhase::Play => {}
        }
    }

    pub fn show_title(&mut self) {
        self.flow.show_title();
        self.core.stats.alive = true;
    }

    pub fn pause(&mut self) {
        if self.flow.phase == FlowPhase::Play {
            self.flow.pause();
        }
    }

    // ---- sim

    /// Title and play run the same show: the clock, the leaves, the camera.
    fn advance(&mut self, dt: f32) {
        self.t += dt;
        self.emitters.step(&mut self.fx, dt);
        self.fx.step(dt);
    }

    // ---- picture

    fn build_doc(&mut self) {
        let mut doc = WorldDoc {
            version: 1,
            genre: Some(GAME_ID.into()),
            half: 19.0,
            ground: Some(false),
            contact_blobs: Some(false),
            // Golden hour: atmosphere sky, dusky hemisphere, and fog
            // as aerial perspective (G1): the blend target is the
            // atmosphere colour along each view ray, the range is
            // tuned to this 36 m garden (the old 16..58 m barely
            // touched the far bank), and height fog melts the ground
            // plane faster than the canopy so the depth layers read.
            sky: Some([238, 176, 128, 255]),
            sky_atmosphere: Some(true),
            hemi_sky: Some([0.36, 0.32, 0.38]),
            hemi_ground: Some([0.28, 0.21, 0.13]),
            fog_start: Some(9.0),
            fog_end: Some(34.0),
            fog_atmosphere: Some(true),
            fog_height: Some(0.16),
            // G2 clear water: the stream renders in the blended pass
            // with a depth-faded alpha, so the streambed stones read
            // through the shallows and only the mid-stream deepens.
            // 0.5 m of water column to full opacity matches the
            // stream's ~0.3 m visual depth under a grazing camera.
            water_clear: Some(true),
            water_fade: Some(0.5),
            env_map: Some(ENV_TEX.into()),
            ibl: Some(0.42),
            // The full post chain, asked for explicitly (the page tier
            // is pinned separately; these fields win where they speak).
            // G7 grade: 1.06 blew the house's lit wall to paper white
            // in the G6 stills; 0.98 keeps the shoji lit but textured.
            // The recipe (both lines): warm key from the sun slot,
            // cool-warm hemisphere fill, ACES + warm LUT 0.75.
            exposure: Some(0.98),
            tonemap: Some(true),
            lut: Some("warm".into()),
            lut_strength: Some(0.75),
            bloom: Some(0.32),
            bloom_threshold: Some(0.72),
            vignette: Some(0.30),
            fxaa: Some(false),
            ssao: Some(4.0),
            taa: Some(true),
            // ONE cascade, deliberately (G3): receivers pick the
            // smallest cascade whose ortho box contains them, and a
            // caster outside that box never lands in the tile they
            // sample. With three cascades the tight 8 m first ring
            // covers the lawn but not the bamboo groves up-sun of it,
            // so the groves' leaf shadows fell in tiles the lawn
            // never reads. A single 24 m cascade over the full
            // 2048 map (2.3 cm/px) covers the whole 36 m garden —
            // casters and receivers in the same map at last.
            shadow_cascades: Some(1),
            shadow_pcss: Some(true),
            // 1.4, tightened from 2.0 for G3: the wider tent blurred
            // the leaf cards' dapple back into a uniform shade.
            shadow_softness: Some(1.4),
            motion_blur: Some(0.0),
            ..WorldDoc::default()
        };
        build_garden(&mut doc, self.spec.seed, self.density(), self.spec.pc);
        if self.spec.pc {
            // G7 Phase 2, PC profile only: real-HDRI IBL. The env
            // strip is baked from a Poly Haven HDRI (sunny_vondelpark,
            // CC0; sun rolled onto the garden sun's azimuth) instead
            // of the drawn sunset plate, and the hemisphere pair is
            // the HDRI's own measured means, scaled into the range
            // the ambient balance was tuned around (sky x0.09,
            // ground x0.9 — the generator prints them). IBL strength
            // rises a little because the strip now carries real
            // directional structure worth sampling, and exposure
            // eases to 0.95: the HDRI's sun-side bounce is brighter
            // than the plate's. The phone profile keeps the drawn
            // strip and the shared grade — one definition, tiered
            // output.
            doc.env_map = Some(ENV_PC_TEX.into());
            doc.hemi_sky = Some([0.48, 0.43, 0.25]);
            doc.hemi_ground = Some([0.21, 0.15, 0.02]);
            doc.ibl = Some(0.5);
            doc.exposure = Some(0.95);
        }
        // Leaves: declared + refilled every frame (write_doc does both).
        self.fx.write_doc(&mut doc);
        declare_models(&mut doc, MODELS);
        // Camera + depth of field focused on the garden heart. The
        // shot is the shared orbit rig's garden path (part #35); the
        // rig's literals pin the exact path this kit used to hand-roll.
        let (eye, target) = OrbitRig::garden().at(self.t);
        // PC profile only: once per cycle the orbit eases down into
        // the meadow for a low pass (see `pc_low_pass`). The phone
        // profile's path is the rig's, untouched.
        let (eye, target) = if self.spec.pc {
            pc_low_pass(self.t, eye, target)
        } else {
            (eye, target)
        };
        let focus = (eye[0] - target[0]).hypot(eye[2] - target[2]);
        doc.dof_focus = Some(focus);
        doc.dof_aperture = Some(0.32);
        doc.cameras.push(WorldCamera {
            id: "camera:main".into(),
            kind: "camera".into(),
            name: "cinematic".into(),
            position: eye,
            target,
            fov: 44.0,
            roll: 0.0,
        });
        // Slot 0 is the sun: a low warm spot in the west; its direction
        // also sets the directional light + shadow direction.
        doc.lights.push(light(
            0,
            "sun",
            [-16.0, 10.0, -6.0],
            [0.86, -0.27, 0.34],
            [1.0, 0.70, 0.42],
            1.6,
            70.0,
            true,
        ));
        // Slots 1-2: the stone lanterns' flames (flickering).
        for (slot, pos) in [(1u32, [1.8, 1.06, 4.9]), (2u32, [-4.9, 1.06, -0.6])] {
            let fl = flicker_intensity(&LANTERN_FLICKER, slot as usize, 2, self.t);
            doc.lights.push(light(
                slot,
                if slot == 1 { "lantern-a" } else { "lantern-b" },
                pos,
                [0.0, -1.0, 0.0],
                [1.0, 0.60, 0.28],
                2.3 * fl,
                6.5,
                false,
            ));
        }
        // Slot 3: the house's warm interior spilling from the shoji.
        doc.lights.push(light(
            3,
            "house",
            [-7.2, 1.5, -3.2],
            [0.0, -1.0, 0.0],
            [1.0, 0.68, 0.38],
            1.5,
            7.5,
            false,
        ));
        self.doc = doc;
    }

    /// The HUD: one discreet caption, bottom centre. Nothing else — the
    /// garden is the whole show.
    pub fn hud(&self, w: u32, h: u32, _menu: bool) -> DrawList {
        let (w, h) = (w as f32, h as f32);
        self.size.set((w.max(1.0), h.max(1.0)));
        let s = (w.min(h) / 800.0).clamp(0.8, 2.2);
        let mut list = DrawList::default();
        list.texts.push(
            TextQuad::new(
                "KYOTO GARDEN — KAGRA ENGINE DEMO",
                w * 0.5,
                h - 44.0 * s,
                17.0 * s,
                [255, 238, 214, 205],
            )
            .aligned(TextAlign::Center)
            .with_face(TextFace::Display),
        );
        let sub = if self.spec.pc {
            format!(
                "PC profile — meadow grass {:.0}/m2, master-weight assets, max tier forced",
                PC_GRASS_DENSITY
            )
        } else {
            "max tier: cascaded PCSS shadows / SSAO / ACES + warm LUT / TAA / IBL".to_string()
        };
        list.texts.push(
            TextQuad::new(&sub, w * 0.5, h - 22.0 * s, 11.5 * s, [232, 214, 188, 150])
                .aligned(TextAlign::Center),
        );
        list
    }

    // ---- what the page reads

    pub fn state_value(&self) -> Value {
        json!({
            "phase": self.flow.phase.name(),
            "secs": self.t,
            "leaves": self.fx.len(),
            "result": Value::Null,
        })
    }
}

// The cinematic camera is `OrbitRig::garden` (see build_doc): a slow
// sweep across the south front of the garden with a gentle dolly-in
// over the first minute — slow on purpose, since the page's start
// button appears only after the assets land (~40 s) and the same arc
// must still be mid-sweep then.

// ------------------------------------------------------------- the garden ----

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

#[allow(clippy::too_many_arguments)]
fn textured<'a>(
    doc: &'a mut WorldDoc,
    id: &str,
    pos: [f32; 3],
    scale: [f32; 3],
    color: [u32; 3],
    rough: f32,
    tex: &str,
    uv: [f32; 2],
) -> &'a mut WorldProp {
    let p = solid(doc, id, "box", pos, scale, color, rough);
    p.texture = Some(tex.into());
    p.uv_scale = Some(uv);
    p
}

/// A stone primitive wearing the G4 weathering set: the drawn
/// stone/moss albedo, its ORM (roughness from the same field — moss
/// rough, the waterline band damp-smooth) and its normal map, so a
/// code-built box or cylinder stops reading as a clean CAD solid.
/// The tint lands the textured stone on the flat tone the abutments
/// and stepping stones wore before they had maps.
fn weathered<'a>(
    doc: &'a mut WorldDoc,
    id: &str,
    model: &str,
    pos: [f32; 3],
    scale: [f32; 3],
) -> &'a mut WorldProp {
    let p = solid(doc, id, model, pos, scale, [168, 164, 152], 1.0);
    p.texture = Some(STONE_TEX.into());
    p.roughness_map = Some(STONE_ORM.into());
    p.normal_map = Some(STONE_NORMAL.into());
    p
}

/// A GLB prop when the file is mounted; a quiet primitive stand-in of
/// the same footprint when it is not (CI, clean checkouts), so the
/// scene's shape — and its prop count — never depends on the machine.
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
        p.roughness = 0.85;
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

/// One stone lantern (tooro) at (x, z), ~1.4 m tall; `lit` fireboxes
/// glow (the lit pair also gets a local light in the doc header).
fn lantern(doc: &mut WorldDoc, id: &str, x: f32, z: f32, lit: bool) {
    let stone = [128, 124, 114];
    let stone_d = [104, 100, 92];
    solid(
        doc,
        &format!("{id}-base"),
        "box",
        [x, 0.09, z],
        [0.56, 0.18, 0.56],
        stone_d,
        0.97,
    );
    solid(
        doc,
        &format!("{id}-pillar"),
        "cylinder",
        [x, 0.42, z],
        [0.20, 0.48, 0.20],
        stone,
        0.97,
    );
    solid(
        doc,
        &format!("{id}-sill"),
        "box",
        [x, 0.70, z],
        [0.38, 0.09, 0.38],
        stone_d,
        0.97,
    );
    solid(
        doc,
        &format!("{id}-box"),
        "box",
        [x, 0.90, z],
        [0.42, 0.32, 0.42],
        stone,
        0.97,
    );
    let core = solid(
        doc,
        &format!("{id}-core"),
        "box",
        [x, 0.90, z],
        [0.30, 0.20, 0.30],
        [255, 196, 120],
        0.6,
    );
    if lit {
        core.emissive = Some(0.9);
        core.emissive_color = Some([1.0, 0.62, 0.26]);
    }
    solid(
        doc,
        &format!("{id}-roof"),
        "box",
        [x, 1.13, z],
        [0.66, 0.10, 0.66],
        stone_d,
        0.97,
    );
    let cap = solid(
        doc,
        &format!("{id}-cap"),
        "box",
        [x, 1.24, z],
        [0.30, 0.12, 0.30],
        stone,
        0.97,
    );
    cap.yaw = std::f32::consts::FRAC_PI_4;
    solid(
        doc,
        &format!("{id}-jewel"),
        "box",
        [x, 1.36, z],
        [0.13, 0.13, 0.13],
        stone_d,
        0.97,
    );
}

/// The arched bridge over the stream, centred at x = -2, spanning
/// z = -0.5 .. 4.9. Deck segments follow a parabola; rails ride it.
fn bridge(doc: &mut WorldDoc) {
    let bx = -2.0;
    let wood = [228, 216, 198];
    let wood_d = [196, 178, 152];
    // Stone abutments at both banks (G4: weathered — moss creeping
    // from the ground line, grime and a normal map on the sides).
    weathered(
        doc,
        "bridge-abut-n",
        "box",
        [bx, 0.22, -0.75],
        [2.3, 0.44, 0.9],
    );
    weathered(
        doc,
        "bridge-abut-s",
        "box",
        [bx, 0.22, 5.15],
        [2.3, 0.44, 0.9],
    );
    let arc = |z: f32| 0.34 + 0.95 * (1.0 - ((z - 2.2) / 2.9).powi(2));
    let slope = |z: f32| -0.95 * 2.0 * (z - 2.2) / 2.9_f32.powi(2);
    for i in 0..9 {
        let z = -0.2 + (i as f32 + 0.5) * 0.6;
        let y = arc(z);
        let pitch = slope(z).atan();
        let deck = textured(
            doc,
            &format!("bridge-deck-{i}"),
            [bx, y, z],
            [1.7, 0.09, 0.64],
            wood,
            0.78,
            WOOD_TEX,
            [1.0, 1.0],
        );
        deck.pitch = pitch;
        for side in [-0.79_f32, 0.79] {
            let tag = if side < 0.0 { "w" } else { "e" };
            for (dy, thick, name) in [(0.60, 0.075, "rail"), (0.33, 0.05, "midrail")] {
                let rail = textured(
                    doc,
                    &format!("bridge-{name}-{i}-{tag}"),
                    [bx + side, y + dy, z],
                    [thick, thick, 0.64],
                    wood_d,
                    0.78,
                    WOOD_TEX,
                    [1.0, 1.0],
                );
                rail.pitch = pitch;
            }
            textured(
                doc,
                &format!("bridge-post-{i}-{tag}"),
                [bx + side, y + 0.28, z - 0.28],
                [0.075, 0.58, 0.075],
                wood_d,
                0.78,
                WOOD_TEX,
                [1.0, 1.0],
            );
        }
    }
}

/// The wooden house at the garden's north-west, facing the stream.
/// Shoji fronts glow (emissive map + colour) and a local light spills.
fn house(doc: &mut WorldDoc) {
    let (hx, hz) = (-7.2, -4.8);
    let plaster = [228, 218, 198];
    let beam = [88, 66, 46];
    solid(
        doc,
        "house-base",
        "box",
        [hx, 0.18, hz],
        [5.9, 0.36, 4.9],
        [146, 142, 132],
        0.97,
    );
    solid(
        doc,
        "house-walls",
        "box",
        [hx, 1.48, hz],
        [5.2, 2.25, 4.2],
        plaster,
        0.95,
    );
    // Shoji screens: two lit panels on the stream-facing (south) wall.
    for (i, dx) in [-1.35_f32, 1.35].iter().enumerate() {
        let s = textured(
            doc,
            &format!("house-shoji-{i}"),
            [hx + dx, 1.45, hz + 2.13],
            [2.2, 1.75, 0.07],
            [255, 244, 220],
            0.9,
            SHOJI_TEX,
            [1.0, 1.0],
        );
        s.emissive = Some(0.55);
        s.emissive_color = Some([1.0, 0.72, 0.40]);
        s.emissive_map = Some(SHOJI_TEX.into());
    }
    // Corner posts + eave beam (dark wood).
    for dx in [-2.58_f32, 2.58] {
        for dz in [-2.08_f32, 2.08] {
            solid(
                doc,
                &format!("house-post-{dx}-{dz}"),
                "box",
                [hx + dx, 1.48, hz + dz],
                [0.17, 2.3, 0.17],
                beam,
                0.85,
            );
        }
    }
    solid(
        doc,
        "house-eave",
        "box",
        [hx, 2.66, hz],
        [5.6, 0.16, 4.6],
        beam,
        0.85,
    );
    // Roof: two sloped slabs + a ridge, dark blue-grey tile colour.
    let roof = [52, 58, 72];
    let r1 = solid(
        doc,
        "house-roof-s",
        "box",
        [hx, 3.42, hz + 1.18],
        [6.1, 0.13, 3.0],
        roof,
        0.92,
    );
    r1.pitch = 0.60;
    let r2 = solid(
        doc,
        "house-roof-n",
        "box",
        [hx, 3.42, hz - 1.18],
        [6.1, 0.13, 3.0],
        roof,
        0.92,
    );
    r2.pitch = -0.60;
    solid(
        doc,
        "house-ridge",
        "box",
        [hx, 3.86, hz],
        [6.2, 0.14, 0.34],
        [60, 66, 78],
        0.92,
    );
}

/// A bamboo grove: jittered thin cylinders, two greens.
#[allow(clippy::too_many_arguments)]
fn bamboo(
    doc: &mut WorldDoc,
    id: &str,
    cx: f32,
    cz: f32,
    hx: f32,
    hz: f32,
    count: usize,
    rng: &mut Rng,
) {
    for i in 0..count {
        let x = cx + rng.range(-hx, hx);
        let z = cz + rng.range(-hz, hz);
        let h = rng.range(3.8, 5.8);
        let r = rng.range(0.10, 0.17);
        let g = rng.range(0.0, 1.0);
        // Deep grove green: bright albedo reads neon under the
        // hemisphere + IBL wash (seen in the first capture).
        let color = [
            (44.0 + 18.0 * g) as u32,
            (76.0 + 24.0 * g) as u32,
            (34.0 + 14.0 * g) as u32,
        ];
        let stalk = solid(
            doc,
            &format!("{id}-{i}"),
            "cylinder",
            [x, h / 2.0, z],
            [r, h, r],
            color,
            0.62,
        );
        stalk.pitch = rng.range(-0.02, 0.02);
        stalk.roll = rng.range(-0.02, 0.02);
    }
}

/// Bamboo foliage (G3): crossed leaf cards scattered through a
/// grove's upper volume. Each cluster is two quads at right angles
/// wearing the drawn bamboo-leaf sprite, and the prop opts into
/// alpha-tested shadow casting — so the low sun throws the grove's
/// dappled light onto the ground east-south-east of it instead of a
/// solid slab shadow. Placement runs on its own seeded stream, so
/// the garden's proven scatter (which shares the caller's `rng`)
/// never moves.
#[allow(clippy::too_many_arguments)]
fn bamboo_leaves(
    doc: &mut WorldDoc,
    id: &str,
    cx: f32,
    cz: f32,
    hx: f32,
    hz: f32,
    count: usize,
    seed: u32,
) {
    let mut rng = Rng::new(seed);
    for i in 0..count {
        let x = cx + rng.range(-hx, hx);
        let z = cz + rng.range(-hz, hz);
        // Foliage lives in the stalks' upper half, denser at the top.
        let y = 2.4 + 2.4 * rng.range(0.0, 1.0).powf(0.6);
        let w = rng.range(2.6, 3.4);
        let h = w * rng.range(0.62, 0.78);
        let yaw = rng.range(0.0, std::f32::consts::TAU);
        let g = rng.range(0.0, 1.0);
        // The sprite's greens are mid-toned; the tint stays near
        // white so the drawn leaf colour survives, varied a whisper.
        let tint = [
            (196.0 + 30.0 * g) as u32,
            (204.0 + 28.0 * g) as u32,
            (178.0 + 24.0 * g) as u32,
        ];
        for (j, dyaw) in [0.0, std::f32::consts::FRAC_PI_2].iter().enumerate() {
            let p = solid(
                doc,
                &format!("{id}-{i}-{j}"),
                "quad",
                [x, y, z],
                [w, h, 1.0],
                tint,
                0.9,
            );
            p.yaw = yaw + dyaw;
            p.pitch = rng.range(-0.16, 0.16);
            p.roll = rng.range(-0.12, 0.12);
            p.texture = Some(BAMBOO_LEAF_TEX.into());
            p.shadow_alpha = true;
        }
    }
}

/// One tree-line entry: (model, x, z, scale, tint, fallback size).
type TreeLineEntry = (&'static str, f32, f32, f32, [u32; 3], [f32; 3]);

/// The PC profile's grass rate (blades/m² at the full set), probed
/// on the RTX 2060. G6 landed 65/m²: per-frame blade regeneration
/// was the wall (REPORT-G6-PC.md has that curve). G7's static supply
/// (generated once, cached at compile + conversion) removed the
/// regeneration term; the re-probe holds the 60 Hz median in BOTH
/// drive segments at 120/m², while 200/m² holds the orbit but drops
/// the in-grass low pass to a locked 30 fps (fragment overdraw, the
/// new wall) — so 120 lands. REPORT-G7-GRASS2.md has the curve.
const PC_GRASS_DENSITY: f32 = 120.0;

/// The PC profile's low pass (G6): once per 120 s cycle the orbit
/// eases down into the south-bank meadow — eye at 0.85 m, inside
/// the tall grass — drifts slowly along the bank, and eases back
/// up. Outside the window the standard orbit is returned untouched,
/// so the hero, bridge and water angles stay the shipped ones.
fn pc_low_pass(t: f32, eye: [f32; 3], target: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    const CYCLE: f32 = 120.0;
    let lt = t.rem_euclid(CYCLE);
    let w = smooth_window(lt, 78.0, 84.0, 104.0, 110.0);
    if w <= 0.0 {
        return (eye, target);
    }
    // Drift along the bank while low: x −4.2 → −1.6 across the pass.
    let u = ((lt - 78.0) / 32.0).clamp(0.0, 1.0);
    let low_eye = [-4.2 + 2.6 * u, 0.85, 7.35];
    let low_target = [2.6, 0.7, 5.0];
    let mix = |a: [f32; 3], b: [f32; 3]| {
        [
            a[0] + (b[0] - a[0]) * w,
            a[1] + (b[1] - a[1]) * w,
            a[2] + (b[2] - a[2]) * w,
        ]
    };
    (mix(eye, low_eye), mix(target, low_target))
}

/// Smoothstep in at `in0..in1`, hold, smoothstep out at `out0..out1`.
fn smooth_window(t: f32, in0: f32, in1: f32, out0: f32, out1: f32) -> f32 {
    let s = |x: f32| {
        let x = x.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    s((t - in0) / (in1 - in0)) * (1.0 - s((t - out0) / (out1 - out0)))
}

fn build_garden(doc: &mut WorldDoc, seed: u32, density: f32, pc: bool) {
    let mut rng = Rng::new(seed);
    // Ground + streambed (full-PBR GLBs) and the water itself.
    glb_or(
        doc,
        "ground",
        GROUND_GLB,
        [0.0, -0.02, 0.0],
        [1.0, 1.0, 1.0],
        [102, 116, 82],
        [36.0, 0.04, 36.0],
    );
    glb_or(
        doc,
        "streambed",
        BED_GLB,
        [0.0, 0.015, 2.2],
        [30.0, 1.0, 4.6],
        [96, 92, 84],
        [30.0, 0.03, 4.6],
    );
    doc.props.push(prop(
        "stream",
        "water",
        "water",
        [0.0, 0.055, 2.2],
        [30.0, 1.0, 4.4],
        [64, 104, 110],
        0.0,
        0.12,
        0.0,
    ));
    bridge(doc);
    house(doc);
    lantern(doc, "lantern-a", 1.8, 4.9, true);
    lantern(doc, "lantern-b", -4.9, -0.6, true);
    lantern(doc, "lantern-c", -5.4, -2.6, false);
    // Bamboo: a dense grove in the east + a smaller stand west.
    bamboo(doc, "bamboo-e", 9.2, -6.4, 3.0, 1.8, 40, &mut rng);
    bamboo(doc, "bamboo-w", -11.2, -5.2, 1.5, 1.7, 12, &mut rng);
    // G3 leaf cards in both groves. The west stand matters most for
    // the light: its cards sit up-sun of the central lawn, so their
    // dapple lands beside the bridge where the camera looks.
    bamboo_leaves(
        doc,
        "leaf-e",
        9.2,
        -6.4,
        3.0,
        1.8,
        30,
        seed.wrapping_add(101),
    );
    bamboo_leaves(
        doc,
        "leaf-w",
        -11.2,
        -5.2,
        1.5,
        1.7,
        20,
        seed.wrapping_add(202),
    );

    // Leafy caps over the east grove: bare stalks against the sky
    // read as hanging strips (seen in the first captures), so the
    // grove gets foliage blobs at stalk-top height. The blobs are
    // searsia crowns: shrub_01 turned out to be a flat ground-cover
    // card (2.6 m x 0.4 m), whose pale-tinted instances read as
    // floating slabs at distance (G1 captures).
    for (i, (x, y, z)) in [
        (7.6, 4.1, -6.8),
        (9.3, 4.5, -6.0),
        (10.8, 4.0, -6.9),
        (8.6, 4.8, -7.3),
    ]
    .iter()
    .enumerate()
    {
        glb_or(
            doc,
            &format!("bamboo-top-{i}"),
            SEARSIA_GLB,
            [*x, *y, *z],
            [3.4, 3.0, 3.4],
            [126, 150, 100],
            [1.6, 1.2, 1.6],
        );
        yaw_last(doc, 0.8 + i as f32 * 1.1);
    }
    // Hand-planted far-bank greenery: the north bank washed out to
    // sand in the first captures; a row of shrubs and ferns breaks
    // the field up. Searsia crowns at backdrop scale (the old
    // shrub_01 cards read as pale boxes against the haze, G1).
    for (i, (x, z, s)) in [
        (-6.2, -6.4, 1.5),
        (-1.4, -7.4, 1.8),
        (3.4, -6.8, 1.4),
        (8.8, -4.6, 1.6),
        (-9.6, -4.2, 1.3),
        (0.8, -5.2, 1.2),
    ]
    .iter()
    .enumerate()
    {
        let sc = *s * 2.2;
        glb_or(
            doc,
            &format!("farbank-{i}"),
            SEARSIA_GLB,
            [*x, 0.0, *z],
            [sc, sc, sc],
            [128, 146, 108],
            [1.4, 2.2, 1.4],
        );
        yaw_last(doc, 0.5 + i as f32 * 0.9);
    }
    // G1 backdrop: the north tree line. A broken row of firs and
    // broadleaf crowns planted past the garden's own planting
    // (z ≈ -12..-14, inside the ground plane's -18 edge) at backdrop
    // scale with darker tints. Against the atmosphere sky they read
    // as the forest the garden sits in — the reference composition
    // is enclosed on every side — and they close the pale bare
    // ground strip the first captures showed beyond the shrubs.
    // Same GLBs as the in-garden trees, so the declared model set
    // does not grow; only the instance list does. All conifers
    // here: at backdrop scale the island tree's 2.4 m bark trunk
    // becomes a pale monolith whose leaf cards dissolve into the
    // haze (G1 capture pass 2) — broadleaf mass lives in the hedge
    // row in front instead.
    let treeline: [TreeLineEntry; 13] = [
        (
            FIR_GLB,
            -15.0,
            -13.6,
            1.45,
            [106, 120, 100],
            [1.6, 8.5, 1.6],
        ),
        (
            FIR_GLB,
            -12.4,
            -14.1,
            1.70,
            [114, 128, 106],
            [1.6, 8.5, 1.6],
        ),
        (FIR_GLB, -9.9, -13.3, 1.30, [102, 116, 98], [1.6, 8.5, 1.6]),
        (FIR_GLB, -7.4, -14.0, 1.60, [110, 124, 104], [1.6, 8.5, 1.6]),
        (FIR_GLB, -4.9, -13.5, 1.40, [104, 118, 100], [1.6, 8.5, 1.6]),
        (FIR_GLB, -2.4, -14.2, 1.75, [116, 130, 108], [1.6, 8.5, 1.6]),
        (FIR_GLB, 0.2, -13.4, 1.35, [103, 117, 99], [1.6, 8.5, 1.6]),
        (FIR_GLB, 2.7, -14.0, 1.55, [108, 122, 102], [1.6, 8.5, 1.6]),
        (FIR_GLB, 5.2, -13.6, 1.45, [105, 119, 101], [1.6, 8.5, 1.6]),
        (FIR_GLB, 7.7, -14.1, 1.65, [112, 126, 105], [1.6, 8.5, 1.6]),
        (FIR_GLB, 10.2, -13.3, 1.30, [101, 115, 97], [1.6, 8.5, 1.6]),
        (FIR_GLB, 12.7, -14.0, 1.60, [109, 123, 103], [1.6, 8.5, 1.6]),
        (FIR_GLB, 15.1, -13.5, 1.45, [106, 120, 100], [1.6, 8.5, 1.6]),
    ];
    for (i, (path, x, z, s, tint, fb)) in treeline.iter().enumerate() {
        glb_or(
            doc,
            &format!("treeline-{i}"),
            path,
            [*x, 0.0, *z],
            [*s, *s, *s],
            *tint,
            *fb,
        );
        yaw_last(doc, 0.6 + i as f32 * 0.83);
    }
    // The hedge: a dense row of searsia crowns at farbank-proven
    // scale in front of the firs. At 26 m a backdrop prop reads as
    // its average colour in its silhouette, so the row is kept low,
    // dark and overlapping — a hedge band whose top edge the fir
    // cones break. (Two G1 capture passes stand behind this: island
    // trunks at backdrop scale read as pale monoliths, and searsia
    // at 5x reads as one flat wall; at 2.3-3.0x in a merged row it
    // holds as foliage mass, as the farbank row already proved.)
    for (i, (x, z, s)) in [
        (-14.3, -11.5, 2.6),
        (-11.9, -11.9, 2.9),
        (-9.5, -11.3, 2.4),
        (-7.1, -11.8, 2.8),
        (-4.7, -11.4, 2.5),
        (-2.3, -11.9, 3.0),
        (0.1, -11.3, 2.4),
        (2.5, -11.8, 2.7),
        (4.9, -11.4, 2.9),
        (7.3, -11.9, 2.5),
        (9.7, -11.3, 2.8),
        (12.1, -11.8, 2.4),
        (14.5, -11.4, 2.7),
    ]
    .iter()
    .enumerate()
    {
        glb_or(
            doc,
            &format!("hedge-{i}"),
            SEARSIA_GLB,
            [*x, 0.0, *z],
            [*s, *s, *s],
            [92, 112, 84],
            [1.4, 2.2, 1.4],
        );
        yaw_last(doc, 0.7 + i as f32 * 1.05);
    }
    // Flank sentries: two firs on each side edge, so the composition
    // stays enclosed when the orbit swings wide.
    for (i, (x, z, s)) in [
        (-15.4, -3.0, 1.30),
        (-15.8, 2.5, 1.50),
        (15.4, -3.4, 1.40),
        (15.8, 2.0, 1.25),
    ]
    .iter()
    .enumerate()
    {
        glb_or(
            doc,
            &format!("flank-{i}"),
            FIR_GLB,
            [*x, 0.0, *z],
            [*s, *s, *s],
            [108, 122, 102],
            [1.6, 8.5, 1.6],
        );
        yaw_last(doc, 1.1 + i as f32 * 1.3);
    }
    // The east bamboo grove reaches north-east, with leafy caps like
    // the main grove so the stalks do not hang against the sky.
    bamboo(doc, "bamboo-n", 13.4, -10.6, 1.7, 1.5, 20, &mut rng);
    bamboo_leaves(
        doc,
        "leaf-n",
        13.4,
        -10.6,
        1.7,
        1.5,
        18,
        seed.wrapping_add(303),
    );
    for (i, (x, y, z)) in [(12.4, 4.2, -11.2), (13.9, 4.6, -10.2), (14.8, 4.1, -11.4)]
        .iter()
        .enumerate()
    {
        glb_or(
            doc,
            &format!("bamboo-n-top-{i}"),
            SEARSIA_GLB,
            [*x, *y, *z],
            [3.4, 3.0, 3.4],
            [118, 140, 96],
            [1.6, 1.2, 1.6],
        );
        yaw_last(doc, 0.9 + i as f32 * 1.2);
    }
    // Dark moss carpet along the tree line's feet: the ground strip
    // under the silhouettes stops reading as bare sand. moss_01 is
    // a 0.22 m patch natively, so the carpet scale is ~16x (a 3.4 m
    // patch), not the 6-7x of the first G1 pass.
    for (i, (x, z, s)) in [
        (-12.6, -10.8, 16.0),
        (-7.8, -11.6, 18.0),
        (-3.0, -10.6, 15.0),
        (2.2, -11.4, 17.0),
        (7.0, -10.7, 15.5),
        (11.6, -11.2, 17.5),
    ]
    .iter()
    .enumerate()
    {
        glb_or(
            doc,
            &format!("farcover-{i}"),
            MOSS_GLB,
            [*x, 0.02, *z],
            [*s, *s, *s],
            [122, 144, 106],
            [3.0, 0.1, 3.0],
        );
        yaw_last(doc, 0.9 + i as f32 * 1.2);
    }
    // Trees: firs as dark backdrop silhouettes, a leafy searsia by
    // the house, and the west island tree. (The east island tree —
    // the old "maple" at (5.2, -1.6) — stood centre-frame in front
    // of the east bamboo grove from the hero angle and hid it;
    // removed in G4 at the owner's word. Low crowns hold its spot.)
    glb_or(
        doc,
        "fir-w",
        FIR_GLB,
        [-11.5, 0.0, -8.0],
        [0.85, 0.85, 0.85],
        [210, 220, 205],
        [1.2, 7.0, 1.2],
    );
    glb_or(
        doc,
        "fir-e",
        FIR_GLB,
        [11.8, 0.0, -9.2],
        [1.0, 1.0, 1.0],
        [210, 220, 205],
        [1.2, 7.0, 1.2],
    );
    glb_or(
        doc,
        "fir-ne",
        FIR_GLB,
        [12.2, 0.0, -5.5],
        [0.85, 0.85, 0.85],
        [205, 215, 200],
        [1.2, 7.0, 1.2],
    );
    // The removed maple's spot: two low searsia crowns at ground
    // cover height, so the east lawn keeps a green mass there
    // without anything tall enough to stand in front of the grove.
    for (i, (x, z, s)) in [(4.3, -2.2, 1.9), (6.1, -1.1, 1.6)].iter().enumerate() {
        glb_or(
            doc,
            &format!("maple-spot-{i}"),
            SEARSIA_GLB,
            [*x, 0.0, *z],
            [*s, *s, *s],
            [128, 146, 108],
            [1.4, 2.2, 1.4],
        );
        yaw_last(doc, 0.8 + i as f32 * 1.3);
    }
    glb_or(
        doc,
        "island-w",
        ISLAND_GLB,
        [-3.2, 0.0, -8.2],
        [1.45, 1.45, 1.45],
        [222, 224, 214],
        [1.4, 4.5, 1.4],
    );
    yaw_last(doc, 2.4);
    glb_or(
        doc,
        "searsia",
        SEARSIA_GLB,
        [-10.9, 0.0, -1.2],
        [3.0, 3.0, 3.0],
        [220, 228, 205],
        [1.0, 3.0, 1.0],
    );
    // Rocks: mossy sets along both stream banks, boulders at the edges,
    // one rock face closing the west backdrop.
    // The moss sets are wide clusters natively (8-12 m across), so
    // their garden scale is a third to a half; boulders are ~1.5 m
    // stones and take near-native scale.
    let rock_spots: [(&str, &str, [f32; 3], f32, f32); 9] = [
        ("rock-a", ROCK1_GLB, [-6.4, 0.0, 4.3], 0.42, 0.4),
        ("rock-b", ROCK2_GLB, [4.2, 0.0, 4.5], 0.38, 2.2),
        ("rock-c", ROCK1_GLB, [8.2, 0.0, 0.2], 0.40, 4.0),
        ("rock-d", ROCK2_GLB, [-8.8, 0.0, 0.6], 0.45, 1.1),
        ("rock-e", ROCK1_GLB, [-1.6, 0.0, -0.9], 0.30, 5.3),
        ("rock-f", BOULDER_GLB, [-12.2, 0.0, 1.8], 1.4, 0.9),
        ("rock-g", BOULDER_GLB, [12.6, 0.0, 3.4], 1.2, 2.8),
        ("rock-h", BOULDER_GLB, [9.6, 0.0, -3.2], 0.9, 4.4),
        ("rock-i", ROCK2_GLB, [-2.2, 0.0, -3.6], 0.36, 3.3),
    ];
    for (id, path, pos, s, yaw) in rock_spots {
        glb_or(
            doc,
            id,
            path,
            pos,
            [s, s, s],
            [168, 170, 160],
            [1.4, 0.8, 1.4],
        );
        yaw_last(doc, yaw);
    }
    glb_or(
        doc,
        "rockface",
        ROCKFACE_GLB,
        [-13.4, 0.0, -6.4],
        [1.5, 1.5, 1.5],
        [160, 162, 152],
        [3.0, 2.6, 1.0],
    );
    yaw_last(doc, 1.2);
    glb_or(
        doc,
        "roots",
        ROOTS_GLB,
        [-11.0, 0.0, -6.8],
        [1.2, 1.2, 1.2],
        [170, 160, 145],
        [1.6, 0.5, 1.6],
    );
    glb_or(
        doc,
        "stump",
        STUMP_GLB,
        [3.1, 0.0, -4.4],
        [1.1, 1.1, 1.1],
        [170, 158, 140],
        [0.7, 0.6, 0.7],
    );
    glb_or(
        doc,
        "trunk",
        TRUNK_GLB,
        [8.8, 0.35, 5.6],
        [1.0, 1.0, 1.0],
        [168, 156, 138],
        [2.2, 0.5, 0.5],
    );
    {
        let p = doc.props.last_mut().unwrap();
        p.roll = std::f32::consts::FRAC_PI_2 * 0.92;
        p.yaw = 0.5;
    }
    // Stepping stones across the stream, east of the bridge (G4:
    // weathered like the abutments — the cylinder side wears the
    // moss at its waterline; the cap samples the texture's clean
    // corner, so the tread stays plain stone).
    for (i, (x, z)) in [(3.6, 1.5), (4.5, 2.5), (5.4, 1.6), (6.3, 2.6)]
        .iter()
        .enumerate()
    {
        weathered(
            doc,
            &format!("stepstone-{i}"),
            "cylinder",
            [*x, 0.075, *z],
            [0.86, 0.11, 0.86],
        );
    }
    // Undergrowth scatter: ferns, shrubs, moss patches, grass tufts —
    // kept out of the stream, the bridge span and the house footprint.
    fn clear(x: f32, z: f32) -> bool {
        (z - 2.2).abs() > 2.9
            && !(-4.4 < x && x < 0.4 && -1.2 < z && z < 5.6)
            && !(x < -3.6 && z < -1.6)
    }
    #[allow(clippy::too_many_arguments)]
    fn scatter(
        doc: &mut WorldDoc,
        rng: &mut Rng,
        id: &str,
        path: &str,
        n: usize,
        s0: f32,
        s1: f32,
        tint: [u32; 3],
        fb: [f32; 3],
    ) {
        for i in 0..n {
            let (mut x, mut z) = (rng.range(-13.5, 13.5), rng.range(-9.5, 8.5));
            for _ in 0..8 {
                if clear(x, z) {
                    break;
                }
                x = rng.range(-13.5, 13.5);
                z = rng.range(-9.5, 8.5);
            }
            let s = rng.range(s0, s1);
            glb_or(
                doc,
                &format!("{id}-{i}"),
                path,
                [x, 0.0, z],
                [s, s, s],
                tint,
                fb,
            );
            yaw_last(doc, rng.range(0.0, std::f32::consts::TAU));
        }
    }
    // G4 density: the counts below are the MAX tier's full set. A
    // lower tier keeps a prefix of every stream (the draw pattern
    // per instance never changes), so thinning removes pieces of
    // the same garden instead of re-rolling it.
    let n = |full: usize| ((full as f32 * density).round() as usize).max(1);
    scatter(
        doc,
        &mut rng,
        "fern",
        FERN_GLB,
        n(40),
        0.8,
        1.5,
        [196, 216, 188],
        [0.5, 0.4, 0.5],
    );
    scatter(
        doc,
        &mut rng,
        "shrub",
        SHRUB_GLB,
        n(19),
        0.8,
        1.4,
        [204, 220, 192],
        [0.7, 0.6, 0.7],
    );
    scatter(
        doc,
        &mut rng,
        "moss",
        MOSS_GLB,
        n(30),
        3.5,
        6.5,
        [188, 206, 172],
        [1.2, 0.06, 1.2],
    );
    scatter(
        doc,
        &mut rng,
        "grass",
        GRASS_GLB,
        n(84),
        2.2,
        3.4,
        [200, 218, 180],
        [0.4, 0.35, 0.4],
    );
    // Near-field pass (G4): the orbiting camera reads the garden's
    // rim first — the ground between camera and centre is the
    // foreground of every frame. Grass and fallen-leaf litter
    // concentrate in that annulus, on their own streams so the
    // proven scatter above never moves.
    let mut rim = Rng::new(seed.wrapping_add(404));
    for i in 0..n(56) {
        let (mut x, mut z) = annulus(&mut rim);
        for _ in 0..8 {
            if clear(x, z) {
                break;
            }
            (x, z) = annulus(&mut rim);
        }
        let s = rim.range(2.2, 3.4);
        glb_or(
            doc,
            &format!("grass-rim-{i}"),
            GRASS_GLB,
            [x, 0.0, z],
            [s, s, s],
            [200, 218, 180],
            [0.4, 0.35, 0.4],
        );
        yaw_last(doc, rim.range(0.0, std::f32::consts::TAU));
    }
    let mut lit = Rng::new(seed.wrapping_add(505));
    for i in 0..n(48) {
        let (mut x, mut z) = annulus(&mut lit);
        for _ in 0..8 {
            if clear(x, z) {
                break;
            }
            (x, z) = annulus(&mut lit);
        }
        let s = lit.range(0.8, 1.3);
        let g = lit.range(0.0, 1.0);
        let p = solid(
            doc,
            &format!("litter-{i}"),
            "plane",
            [x, 0.045 + 0.02 * g, z],
            [s, 1.0, s],
            [
                (188.0 + 22.0 * g) as u32,
                (160.0 + 20.0 * g) as u32,
                (128.0 + 18.0 * g) as u32,
            ],
            0.95,
        );
        p.yaw = lit.range(0.0, std::f32::consts::TAU);
        p.texture = Some(LITTER_TEX.into());
    }
    // Contact moss (G4): a moss patch tucked against the foot of
    // every rock, abutment, lantern and tree trunk, so vertical
    // stone and wood stop meeting the ground on a clean line. Not
    // density-scaled — the blending is needed at every tier, and a
    // patch is 204 triangles.
    let mut cm = Rng::new(seed.wrapping_add(606));
    let mut anchors: Vec<(f32, f32)> = rock_spots
        .iter()
        .map(|(_, _, pos, _, _)| (pos[0], pos[2]))
        .collect();
    anchors.extend([
        (-2.0, -0.75), // north abutment
        (-2.0, 5.15),  // south abutment
        (1.8, 4.9),    // lantern-a
        (-4.9, -0.6),  // lantern-b
        (-5.4, -2.6),  // lantern-c
        (5.2, -1.6),   // the maple's old spot (low crowns since G4)
        (-3.2, -8.2),  // island-w
        (3.1, -4.4),   // stump
    ]);
    for (i, (ax, az)) in anchors.iter().enumerate() {
        let x = ax + cm.range(-0.7, 0.7);
        let z = az + cm.range(-0.7, 0.7);
        let s = cm.range(4.0, 6.0);
        glb_or(
            doc,
            &format!("contact-moss-{i}"),
            MOSS_GLB,
            [x, 0.025, z],
            [s, s, s],
            [186, 204, 170],
            [1.2, 0.06, 1.2],
        );
        yaw_last(doc, cm.range(0.0, std::f32::consts::TAU));
    }
    // G5 wind grass: real blade fields over the lawn, complementing
    // the grass TUFTS (the GLB tufts stay — they are the taller
    // accent clumps; the field is the meadow between them). Two
    // fields cover the scatter's lawn: north of the stream band and
    // south of it (the band itself, the bridge footprint and the
    // house corner stay bare, exactly as the scatter's `clear`
    // keeps them; the house corner is the north field's avoid
    // rect). Density is the MAX tier's rate — 60 blades/m² ≈ 18.5k
    // blades over the two fields, the count the PC max tier holds
    // at vsync (120/m² measured a locked 30 fps; REPORT-G5-GRASS.md
    // has the curve) — scaled by the same tier factor as every
    // scatter stream, so a thin tier is the same meadow, sparser.
    // Sway 0.055 m at the tip: visible in motion, short of
    // theatrical.
    //
    // G6 PC profile: the same two fields at meadow class — blades
    // 0.5–1.1 m with the full spread between them (an uneven
    // silhouette, no ground showing through), a dry-straw second
    // tint on 30 % of the blades, a wider blade and a stronger sway
    // for the taller stand, and `PC_GRASS_DENSITY` for the rate.
    let (gd, height, width, sway, mix) = if pc {
        (PC_GRASS_DENSITY * density, [0.5, 1.1], 0.07, 0.08, 0.30)
    } else {
        (60.0 * density, [0.26, 0.48], 0.055, 0.055, 0.0)
    };
    let field = |center: [f32; 3], size: [f32; 2], avoid: Vec<[f32; 4]>, i: u32| {
        crate::world_doc::GrassField {
            center,
            size,
            density: gd,
            height,
            width,
            color: [104, 152, 74],
            color2: [172, 154, 94],
            mix,
            sway,
            seed: seed.wrapping_add(700 + i),
            avoid,
        }
    };
    doc.grass.push(field(
        [0.0, 0.0, -5.0],
        [27.0, 8.0],
        vec![[-13.5, -9.0, -3.6, -1.6]],
        0,
    ));
    doc.grass
        .push(field([0.0, 0.0, 6.8], [27.0, 3.4], Vec::new(), 1));
}

/// One point in the camera's foreground annulus: radius 5.5–13 m
/// from the garden centre, inside the scatter box.
fn annulus(rng: &mut Rng) -> (f32, f32) {
    let a = rng.range(0.0, std::f32::consts::TAU);
    let r = 5.5 + 7.5 * rng.range(0.0, 1.0);
    (r * a.cos(), r * a.sin())
}

// -------------------------------------------------------------- the host ----

impl Kit for GardenDemo {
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
        self.advance(dt);
    }
    fn attract(&mut self, dt: f32) {
        self.advance(dt);
    }
    fn rebuild(&mut self) {
        self.build_doc();
    }
}

impl crate::kit_host::KitHost for GardenDemo {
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
        GardenDemo::confirm(self)
    }
    fn show_title(&mut self) {
        GardenDemo::show_title(self)
    }
    fn pointer(&mut self, _x: f32, _y: f32, _width: u32, _height: u32) -> bool {
        false
    }
    fn on_key(&mut self, _name: &str, _down: bool) -> bool {
        false
    }
    fn tick(&mut self, dt: f32) {
        tick_frame(self, dt);
    }
    fn hud(&self, width: u32, height: u32, menu: bool) -> DrawList {
        GardenDemo::hud(self, width, height, menu)
    }
    fn walk(&mut self, _lx: f32, _lz: f32, _jump: bool) {}
    fn touch(&mut self, _ev: PointerEvent, _w: u32, _h: u32, _t: f32) {}
    fn uses_swipe(&self) -> bool {
        true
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
    fn supports_quality_tiers(&self) -> bool {
        true
    }
    fn quality_hints(&mut self, atmo: f32, particles: f32) {
        self.set_quality_hints(atmo, particles);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit_host::KitHost;

    const DT: f32 = 1.0 / 60.0;

    #[test]
    fn the_default_spec_is_valid_and_strict() {
        let mut v = GardenDemo::new(GardenDemoSpec::default()).world_value()["game"].clone();
        assert!(GardenDemoSpec::from_value(&v).is_ok());
        v["bogus"] = json!(1);
        assert!(
            GardenDemoSpec::from_value(&v).is_err(),
            "unknown keys are an error"
        );
    }

    #[test]
    fn title_and_play_both_advance_the_show() {
        let mut g = GardenDemo::new(GardenDemoSpec::default());
        assert_eq!(g.phase_name(), "title");
        for _ in 0..30 {
            g.tick(DT);
        }
        assert!(g.t > 0.4, "the title attract moves the clock: {}", g.t);
        g.confirm();
        assert_eq!(g.phase_name(), "play");
        let t = g.t;
        for _ in 0..30 {
            g.tick(DT);
        }
        assert!(g.t > t + 0.4);
    }

    #[test]
    fn the_doc_asks_for_the_whole_top_tier() {
        let g = GardenDemo::new(GardenDemoSpec::default());
        let d = &g.doc;
        assert_eq!(d.sky_atmosphere, Some(true));
        assert_eq!(
            d.shadow_cascades,
            Some(1),
            "one 24 m cascade: see build_doc"
        );
        assert_eq!(d.shadow_pcss, Some(true));
        assert_eq!(d.ssao, Some(4.0));
        assert_eq!(d.taa, Some(true));
        assert_eq!(d.lut.as_deref(), Some("warm"));
        assert_eq!(d.fog_atmosphere, Some(true), "aerial-perspective fog");
        assert_eq!(d.fog_height, Some(0.16), "height fog layers the depth");
        assert_eq!(d.water_clear, Some(true), "clear-water stream (G2)");
        assert_eq!(d.water_fade, Some(0.5), "half a metre to full depth");
        assert!(d.env_map.is_some(), "the sunset env strip feeds the IBL");
        assert_eq!(d.lights.len(), 4, "sun + 2 lanterns + house = the 4 slots");
        assert!(
            d.props.iter().any(|p| p.name == "water"),
            "the stream is a water prop"
        );
    }

    #[test]
    fn the_prop_set_never_changes_between_frames() {
        // Constant mesh-key rule: the same ids in the same order at any
        // clock reading, or the renderer re-uploads the whole set.
        let mut g = GardenDemo::new(GardenDemoSpec::default());
        let ids = |g: &GardenDemo| g.doc.props.iter().map(|p| p.id.clone()).collect::<Vec<_>>();
        let first = ids(&g);
        for _ in 0..120 {
            g.tick(DT);
        }
        g.rebuild();
        assert_eq!(first, ids(&g));
        assert!(first.len() > 250, "a dense garden: {}", first.len());
    }

    #[test]
    fn the_north_edge_wears_a_tree_line() {
        // G1: the backdrop row that closes the composition — every
        // treeline / flank / far-cover prop present from frame one,
        // all of it north of the garden's own planting.
        let g = GardenDemo::new(GardenDemoSpec::default());
        let count = |pre: &str| {
            g.doc
                .props
                .iter()
                .filter(|p| p.name.starts_with(pre))
                .count()
        };
        assert_eq!(count("treeline-"), 13, "the north row");
        assert_eq!(count("hedge-"), 13, "the hedge band");
        assert_eq!(count("flank-"), 4, "the side sentries");
        assert_eq!(count("farcover-"), 6, "the moss carpet");
        for p in g
            .doc
            .props
            .iter()
            .filter(|p| p.name.starts_with("treeline-"))
        {
            assert!(
                p.position[2] < -11.0 && p.position[2] > -15.0,
                "treeline sits past the planting: {}",
                p.position[2]
            );
        }
    }

    #[test]
    fn the_bamboo_wears_alpha_shadowed_leaf_cards() {
        // G3: every grove's foliage is crossed quad cards wearing the
        // drawn leaf sprite, all opted into alpha-tested shadows —
        // the dapple mechanism. 30 + 20 + 18 clusters, two quads each.
        let g = GardenDemo::new(GardenDemoSpec::default());
        let cards: Vec<_> = g
            .doc
            .props
            .iter()
            .filter(|p| p.name.starts_with("leaf-"))
            .collect();
        assert_eq!(cards.len(), 136, "crossed cards in three groves");
        for p in cards {
            assert!(p.shadow_alpha, "{} opts into alpha shadows", p.name);
            assert_eq!(
                p.texture.as_deref(),
                Some(BAMBOO_LEAF_TEX),
                "{} wears the leaf sprite",
                p.name
            );
            assert!(
                p.position[1] > 2.4 && p.position[1] < 5.4,
                "{} hangs in the canopy band: {}",
                p.name,
                p.position[1]
            );
        }
    }

    #[test]
    fn the_stonework_wears_its_weathering() {
        // G4: abutments and stepping stones carry the drawn stone
        // set — albedo, ORM and normal map from one field — instead
        // of flat-shaded primitive tones.
        let g = GardenDemo::new(GardenDemoSpec::default());
        for pre in ["bridge-abut-", "stepstone-"] {
            let props: Vec<_> = g
                .doc
                .props
                .iter()
                .filter(|p| p.name.starts_with(pre))
                .collect();
            assert!(!props.is_empty(), "{pre} props exist");
            for p in props {
                assert_eq!(p.texture.as_deref(), Some(STONE_TEX), "{}", p.name);
                assert_eq!(p.roughness_map.as_deref(), Some(STONE_ORM), "{}", p.name);
                assert_eq!(p.normal_map.as_deref(), Some(STONE_NORMAL), "{}", p.name);
            }
        }
        // Contact moss collars the verticals' feet.
        assert_eq!(
            g.doc
                .props
                .iter()
                .filter(|p| p.name.starts_with("contact-moss-"))
                .count(),
            17,
            "9 rocks + 2 abutments + 3 lanterns + maple + island + stump"
        );
    }

    #[test]
    fn the_east_bamboo_grove_stands_unobstructed() {
        // G4 (owner's word): the island tree that stood in front of
        // the east grove from the hero angle is gone; only low
        // crowns hold its spot.
        let g = GardenDemo::new(GardenDemoSpec::default());
        assert!(
            g.doc.props.iter().all(|p| p.name != "maple"),
            "the obstructing tree is removed"
        );
        assert_eq!(
            g.doc
                .props
                .iter()
                .filter(|p| p.name.starts_with("maple-spot-"))
                .count(),
            2,
            "two low crowns hold the spot"
        );
    }

    #[test]
    fn the_scatter_follows_the_tier_hint() {
        // G4: the default (un-hinted) doc is the max tier's full
        // set; the safe tier's atmo share keeps a prefix of it.
        let scatter = |g: &GardenDemo| {
            g.doc
                .props
                .iter()
                .filter(|p| {
                    ["fern-", "shrub-", "moss-", "grass-", "litter-"]
                        .iter()
                        .any(|pre| p.name.starts_with(pre))
                })
                .count()
        };
        let mut g = GardenDemo::new(GardenDemoSpec::default());
        let full = scatter(&g);
        assert_eq!(full, 40 + 19 + 30 + 84 + 56 + 48, "the full set");
        g.set_quality_hints(0.3, 0.4); // the safe tier's atmo
        g.rebuild();
        let thin = scatter(&g);
        assert!(thin < full / 3, "safe tier thins hard: {thin} of {full}");
        // Prefix property: every thinned prop id exists in the full
        // set, in the same order — a subset, never a re-roll.
        let thin_ids: Vec<String> = g.doc.props.iter().map(|p| p.name.clone()).collect();
        g.set_quality_hints(1.4, 1.0); // back to max
        g.rebuild();
        assert_eq!(scatter(&g), full, "max restores the full set");
        let mut it = g.doc.props.iter().map(|p| p.name.as_str());
        assert!(
            thin_ids
                .iter()
                .all(|id| it.by_ref().any(|f| f == id.as_str())),
            "the thinned ids are an in-order subset of the full set"
        );
    }

    #[test]
    fn wind_grass_covers_the_lawn_and_thins_with_the_tier() {
        // G5: two declared fields (north + south lawn). The max tier
        // is a meadow; the safe tier's atmo share thins the rate, so
        // the same fields stand sparser — never different fields.
        let mut g = GardenDemo::new(GardenDemoSpec::default());
        assert_eq!(g.doc.grass.len(), 2, "north + south lawn fields");
        let blades = |g: &GardenDemo| {
            g.doc
                .compile_scene(1.0)
                .batches
                .iter()
                .filter(|b| {
                    b.instances
                        .first()
                        .is_some_and(|i| i.material == crate::scene3d::Material::GrassBlade)
                })
                .map(|b| b.instances.len())
                .sum::<usize>()
        };
        let full = blades(&g);
        assert!(full > 15_000, "max tier is a meadow: {full} blades");
        assert_eq!(g.doc.compile_scene(1.0).grass_sway, 0.055);
        g.set_quality_hints(0.3, 0.4); // the safe tier's atmo
        g.rebuild();
        let thin = blades(&g);
        assert!(
            thin < full / 3,
            "safe tier thins the field: {thin} of {full}"
        );
        assert_eq!(g.doc.grass.len(), 2, "fields never appear or vanish");
    }

    #[test]
    fn pc_profile_declares_a_meadow_not_a_lawn() {
        // G6: the pc flag (world-file data) swaps the grass table to
        // meadow class and nothing else about the declaration: same
        // two fields, taller blades, a straw mix, the probed rate.
        let spec = GardenDemoSpec {
            pc: true,
            ..GardenDemoSpec::default()
        };
        let g = GardenDemo::new(spec);
        assert_eq!(g.doc.grass.len(), 2, "the same two fields");
        for f in &g.doc.grass {
            assert_eq!(f.height, [0.5, 1.1], "waist-high, wide spread");
            assert_eq!(f.color2, [172, 154, 94]);
            assert_eq!(f.mix, 0.30, "30% dry straw in the green");
            assert_eq!(f.density, PC_GRASS_DENSITY, "full set at the max hint");
        }
        // Straw actually grows: compiled tints separate r > g (straw)
        // from g > r (green), as in world_doc's mix test.
        let scene = g.doc.compile_scene(1.0);
        let (mut straw, mut total) = (0usize, 0usize);
        for b in &scene.batches {
            for i in &b.instances {
                if i.material == crate::scene3d::Material::GrassBlade {
                    total += 1;
                    if i.color[0] > i.color[1] {
                        straw += 1;
                    }
                }
            }
        }
        assert!(
            total > (PC_GRASS_DENSITY * 250.0) as usize,
            "pc meadow blade count: {total}"
        );
        let share = straw as f32 / total as f32;
        assert!((0.24..=0.36).contains(&share), "straw share {share}");
        // G7 Phase 2: the PC profile's light comes from the real
        // HDRI; the phone profile keeps the drawn strip and the
        // shared grade.
        assert_eq!(g.doc.env_map.as_deref(), Some(ENV_PC_TEX));
        assert_eq!(g.doc.hemi_sky, Some([0.48, 0.43, 0.25]));
        assert_eq!(g.doc.hemi_ground, Some([0.21, 0.15, 0.02]));
        assert_eq!(g.doc.ibl, Some(0.5));
        assert_eq!(g.doc.exposure, Some(0.95));
        // The flag is a one-way switch: a default spec's world file
        // carries no trace of it, so the baked fixture (and every
        // phone build) stays byte-identical, lawn included.
        let plain = GardenDemo::new(GardenDemoSpec::default());
        assert_eq!(plain.doc.env_map.as_deref(), Some(ENV_TEX));
        assert_eq!(plain.doc.exposure, Some(0.98), "G7 grade, both lines");
        assert!(
            plain.world_value()["game"].get("pc").is_none(),
            "no pc key in the shipping world file"
        );
        assert_eq!(
            plain.doc.grass[0].height,
            [0.26, 0.48],
            "phone lawn unchanged"
        );
        assert_eq!(plain.doc.grass[0].mix, 0.0);
        assert_eq!(plain.doc.grass[0].density, 60.0);
    }

    #[test]
    fn pc_low_pass_only_dips_inside_its_window() {
        let rig = OrbitRig::garden();
        for t in [0.0, 30.0, 77.9, 110.1, 150.0] {
            let (eye, target) = rig.at(t);
            assert_eq!(
                pc_low_pass(t, eye, target),
                (eye, target),
                "t={t} stays on the orbit"
            );
        }
        let (eye, target) = rig.at(95.0);
        let (low_eye, low_target) = pc_low_pass(95.0, eye, target);
        assert!(low_eye[1] < 1.0, "eye inside the grass: {}", low_eye[1]);
        assert!(low_target[1] < 1.0, "looking along the meadow");
    }

    #[test]
    fn leaves_are_in_the_air_from_the_first_frame() {
        let g = GardenDemo::new(GardenDemoSpec::default());
        assert!(
            g.fx.len() > 40,
            "primed emitters fill the air at t=0: {}",
            g.fx.len()
        );
        assert_eq!(g.doc.points.len(), 1, "one leaf cloud, declared up front");
        assert!(!g.doc.points[0].positions.is_empty());
    }

    #[test]
    fn the_camera_stays_outside_the_garden_looking_in() {
        for i in 0..=60 {
            let (eye, target) = OrbitRig::garden().at(i as f32);
            let d = (eye[0] - target[0]).hypot(eye[2] - target[2]);
            assert!(d > 6.0 && d < 20.0, "t={i}: dolly distance {d}");
            assert!(eye[1] > 2.0 && eye[1] < 5.0, "t={i}: height {}", eye[1]);
        }
    }

    #[test]
    fn hud_carries_only_the_caption() {
        let g = GardenDemo::new(GardenDemoSpec::default());
        let hud = g.hud(1920, 1080, false);
        assert_eq!(hud.texts.len(), 2);
        assert!(hud.texts[0].text.contains("KYOTO GARDEN"));
    }

    #[test]
    fn the_baked_fixture_is_the_default_world() {
        let want = GardenDemo::new(GardenDemoSpec::default()).world_value();
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/garden_demo_world.json"
        );
        if std::env::var("KAGRA_BAKE").is_ok() {
            std::fs::write(path, serde_json::to_string_pretty(&want).unwrap() + "\n").unwrap();
        }
        let got: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap_or_default())
            .unwrap_or(Value::Null);
        assert_eq!(
            got, want,
            "run `KAGRA_BAKE=1 cargo test -p kagra-shared --lib garden_demo::` to refresh it"
        );
        assert!(is_garden_demo_dump(&got.to_string()));
        let loaded = crate::kit_host::load(&got.to_string()).unwrap().unwrap();
        assert_eq!(loaded.name(), GAME_ID, "the session finds this kit");
    }
}
