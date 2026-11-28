//! Synty Cast: a showroom for the Synty POLYGON Fantasy Kingdom characters.
//!
//! All 24 `SK_Chr_*` files of the pack, animated by retargeting Mixamo
//! clips (idle/walk/run plus the combat core set: attack, cast and friends)
//! onto the shared Synty skeleton (the route proven in
//! `~/workspace/synty-anim-work/`, batch-baked in `~/workspace/synty-cast-work/`).
//! 22 of the files are bodies; `SK_Chr_King_Cape` and `SK_Chr_Mage_Cape` are
//! cape-only attachments (a 7-bone mini rig, no body) and ride on the King
//! and the Mage, and the Fairy's static wings are weighted to her spine —
//! so the stage holds 22 walkers, two of them caped, one of them winged.
//!
//! There is no game here: the cast stands in four labelled rows on a slow
//! turntable and cycles walk -> run -> attack -> cast -> idle on a timer
//! (staggered per character), so the owner can watch every model move in
//! the real renderer.
//! Names are HUD labels projected from the walkers' heads each frame.
//!
//! Built from the Starter template (`scripts/new_kit.py`): the flow, the
//! fixed-step driver ([`tick_frame`]) and the host plumbing are the
//! template's; the cast table, the clip cycling and the picture are the
//! game's own parts.

use std::cell::Cell;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::anim_mixer::AnimMixer;
use crate::flow::{FlowPhase, GameFlow};
use crate::game_core::view::View;
use crate::game_core::{declare_walkers, tick_frame, Core, Kit};
use crate::hop_beat::{glb_ready, light, prop};
use crate::input::PointerEvent;
use crate::scene::{DrawList, TextAlign, TextFace, TextQuad};
use crate::world_doc::{WorldCamera, WorldDoc, WorldWalker};

/// The `genre` of this kit's world file (and the `game.id` default).
pub const GAME_ID: &str = "synty_cast";

/// True for a world file whose `genre` is this kit's.
pub fn is_synty_cast_dump(json: &str) -> bool {
    serde_json::from_str::<Value>(json)
        .ok()
        .and_then(|v| {
            v.get("genre")
                .and_then(|g| g.as_str())
                .map(|s| s == GAME_ID)
        })
        .unwrap_or(false)
}

// ----------------------------------------------------------------- cast ----
// GAME: the cast table. `file` is the baked GLB under `assets/models/synty_cast/`
// (untracked, like every converted Synty model — see assets/LEDGER.json
// `private-synty`); `label` is what the HUD nameplate shows. Rows are the
// groups, in stage order (front row first).

struct CastMember {
    file: &'static str,
    label: &'static str,
}

struct CastRow {
    group: &'static str,
    members: &'static [CastMember],
}

const fn m(file: &'static str, label: &'static str) -> CastMember {
    CastMember { file, label }
}

const CAST: &[CastRow] = &[
    CastRow {
        group: "Villagers",
        members: &[
            m("Peasant_M", "Peasant M"),
            m("Peasant_F", "Peasant F"),
            m("Bartender", "Bartender"),
            m("Merchant", "Merchant"),
            m("Blacksmith_M", "Blacksmith M"),
            m("Blacksmith_F", "Blacksmith F"),
        ],
    },
    CastRow {
        group: "Royals & Knights",
        members: &[
            m("King", "King +Cape"),
            m("Queen", "Queen"),
            m("Prince", "Prince"),
            m("Princess", "Princess"),
            m("Soldier_M", "Soldier M"),
            m("Soldier_F", "Soldier F"),
        ],
    },
    CastRow {
        group: "Mages & Mystics",
        members: &[
            m("Mage", "Mage +Cape"),
            m("Priest", "Priest"),
            m("Monk", "Monk"),
            m("Nun", "Nun"),
            m("Hermit", "Hermit"),
            m("FortuneTeller", "Fortune Teller"),
        ],
    },
    CastRow {
        group: "Specials",
        members: &[
            m("Fairy", "Fairy +Wings"),
            m("Jester", "Jester"),
            m("Headsman", "Headsman"),
            m("Rider", "Rider"),
        ],
    },
];

/// The clip cycle every walker runs, in order. The baked GLBs carry
/// twenty-five clips (these seven plus attack_fast / spin / hit / die /
/// dodge / punch / kick and the v3 life set: wave / clapping / praying /
/// shield_attack / draw_arrow / mma_kick / throw / dying / get_up / jump /
/// block); the show rotates the readable full-body ones.
const CLIPS: [&str; 7] = [
    "walk", "run", "attack", "cast", "greeting", "cheering", "idle",
];
/// Authored clip lengths (s) of the baked GLBs: 35 / 23 / 107 / 66 / 154 /
/// 88 / 181 frames at 30 fps.
fn clip_secs(name: &str) -> f32 {
    match name {
        "walk" => 35.0 / 30.0,
        "run" => 23.0 / 30.0,
        "attack" => 107.0 / 30.0,
        "cast" => 66.0 / 30.0,
        "greeting" => 154.0 / 30.0,
        "cheering" => 88.0 / 30.0,
        _ => 181.0 / 30.0,
    }
}

fn cast_count() -> usize {
    CAST.iter().map(|r| r.members.len()).sum()
}

fn glb_path(file: &str) -> String {
    format!("assets/models/synty_cast/{file}.glb")
}

/// Stage slot of cast member `idx` (row-major): rows run along x, one row per
/// group, each row centred on x = 0. Returns (row, column, position).
fn cast_pos(idx: usize) -> (usize, usize, [f32; 3]) {
    let mut rest = idx;
    for (row, r) in CAST.iter().enumerate() {
        if rest < r.members.len() {
            let col = rest;
            let x = (col as f32 - (r.members.len() as f32 - 1.0) / 2.0) * 1.7;
            return (row, col, [x, 0.0, row as f32 * 2.3]);
        }
        rest -= r.members.len();
    }
    (0, 0, [0.0; 3])
}

fn cast_member(idx: usize) -> &'static CastMember {
    let (row, col, _) = cast_pos(idx);
    &CAST[row].members[col]
}

// ----------------------------------------------------------------- spec ----
// GAME: the tunables. Every field has a default, unknown keys are an error.

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SyntyCastSpec {
    pub id: String,
    pub title: String,
    /// Seconds each clip of the show cycle stays up.
    pub cycle_secs: f32,
    /// Turntable speed (radians per second).
    pub spin: f32,
    pub seed: u32,
    /// Music and sound cues for the page. Passed through; the demo is silent.
    pub audio: Option<Value>,
}

impl Default for SyntyCastSpec {
    fn default() -> Self {
        Self {
            id: GAME_ID.into(),
            title: "Synty Cast".into(),
            cycle_secs: 5.0,
            spin: 0.15,
            seed: 7,
            audio: Some(json!({"enabled": false})),
        }
    }
}

impl SyntyCastSpec {
    pub fn from_value(v: &Value) -> Result<Self, String> {
        let spec: Self =
            serde_json::from_value(v.clone()).map_err(|e| format!("synty_cast spec: {e}"))?;
        spec.validate()?;
        Ok(spec)
    }

    pub fn validate(&self) -> Result<(), String> {
        let range = |name: &str, v: f32, lo: f32, hi: f32| {
            if v.is_finite() && (lo..=hi).contains(&v) {
                Ok(())
            } else {
                Err(format!("synty_cast: {name} must be {lo}..={hi}, got {v}"))
            }
        };
        range("cycle_secs", self.cycle_secs, 1.0, 30.0)?;
        range("spin", self.spin, 0.0, 1.0)?;
        Ok(())
    }
}

// ------------------------------------------------------------------ run ----

#[derive(Debug)]
pub struct SyntyCast {
    spec: SyntyCastSpec,
    core: Core,
    flow: GameFlow,
    doc: WorldDoc,
    /// Seconds on the showroom clock (title and play share it).
    t: f32,
    /// One clip player per cast member.
    mixers: Vec<AnimMixer>,
    lang_ja: bool,
    /// The canvas in pixels, from the last HUD call (the camera fits it).
    size: Cell<(f32, f32)>,
}

impl SyntyCast {
    pub fn new(spec: SyntyCastSpec) -> Self {
        let mut flow = GameFlow::new(spec.id.clone());
        flow.title = spec.title.clone();
        flow.tagline = String::new();
        let mut mixers = Vec::new();
        for i in 0..cast_count() {
            let mut mx = AnimMixer::new();
            let clip = CLIPS[cycle_slot(&spec, 0.0, i)];
            mx.play(clip);
            // Start mid-clip at the staggered phase, not on frame zero.
            let phase = cycle_phase(&spec, 0.0, i);
            if let Some(c) = mx.current.as_mut() {
                c.time = phase * clip_secs(clip);
            }
            mixers.push(mx);
        }
        let mut g = Self {
            spec,
            core: Core::default(),
            flow,
            doc: WorldDoc::default(),
            t: 0.0,
            mixers,
            lang_ja: false,
            size: Cell::new((390.0, 844.0)),
        };
        g.core.stats.alive = true;
        g.build_doc();
        g
    }

    pub fn from_json(json: &str) -> Result<Self, String> {
        let value: Value =
            serde_json::from_str(json).map_err(|e| format!("synty_cast dump: {e}"))?;
        let spec = match value.get("game") {
            Some(g) => SyntyCastSpec::from_value(g)?,
            None => SyntyCastSpec::default(),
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

    fn tr<'a>(&self, en: &'a str, ja: &'a str) -> &'a str {
        if self.lang_ja {
            ja
        } else {
            en
        }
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

    /// Title and play run the same show: advance the clock and every mixer,
    /// crossfading each walker to the clip its cycle slot asks for.
    fn advance(&mut self, dt: f32) {
        self.t += dt;
        for i in 0..self.mixers.len() {
            let want = CLIPS[cycle_slot(&self.spec, self.t, i)];
            let cur = self.mixers[i]
                .current
                .as_ref()
                .map(|c| c.name.as_str())
                .unwrap_or("");
            if want != cur {
                self.mixers[i].cross_fade_to(want, 0.35);
            }
            self.mixers[i].update(dt);
        }
    }

    // ---- picture

    /// GAME: the 3D world. A floor, one low stand per row, and the cast as
    /// skinned walkers on a slow turntable.
    fn build_doc(&mut self) {
        let mut doc = WorldDoc {
            version: 1,
            genre: Some(GAME_ID.into()),
            half: 12.0,
            ground: Some(false),
            sky: Some([26, 32, 54, 255]),
            hemi_sky: Some([0.32, 0.36, 0.52]),
            hemi_ground: Some([0.14, 0.12, 0.18]),
            bloom: Some(0.35),
            vignette: Some(0.35),
            fxaa: Some(true),
            tonemap: Some(true),
            ..WorldDoc::default()
        };
        doc.props.push(prop(
            "floor",
            "box",
            "floor",
            [0.0, -0.1, 3.45],
            [13.5, 0.2, 11.5],
            [54, 64, 52],
            0.0,
            0.95,
            0.0,
        ));
        for (row, r) in CAST.iter().enumerate() {
            let w = r.members.len() as f32 * 1.7 + 0.9;
            doc.props.push(prop(
                &format!("stand-{row}"),
                "box",
                "stand",
                [0.0, -0.025, row as f32 * 2.3],
                [w, 0.07, 1.9],
                [72, 80, 68],
                0.0,
                0.9,
                0.0,
            ));
        }
        let yaw = std::f32::consts::PI + self.t * self.spec.spin;
        let owned: Vec<String> = (0..cast_count())
            .map(|i| glb_path(cast_member(i).file))
            .collect();
        for (i, path) in owned.iter().enumerate() {
            let member = cast_member(i);
            let (_, _, pos) = cast_pos(i);
            if glb_ready(path) {
                let mut w = WorldWalker {
                    id: format!("walker:{}", member.file),
                    name: member.file.into(),
                    position: pos,
                    yaw,
                    gltf: Some(path.clone()),
                    ..WorldWalker::default()
                };
                self.mixers[i].apply(&mut w);
                // The renderer blends from the rest pose by `anim_blend`;
                // a playing clip wants full weight (Animator::apply_walker
                // does the same). Without this the cast stands in T-pose.
                w.anim_blend = 1.0;
                doc.walkers.push(w);
            }
        }
        // First-occurrence rule: every cast model is declared from the first
        // frame, so a model entering or leaving never re-uploads the set.
        let paths: Vec<&str> = owned.iter().map(|s| s.as_str()).collect();
        declare_walkers(&mut doc, &paths);
        let view = self.view();
        doc.cameras.push(WorldCamera {
            id: "camera:main".into(),
            kind: "camera".into(),
            name: "showroom".into(),
            position: view.eye,
            target: view.target,
            fov: view.fov,
            roll: 0.0,
        });
        doc.lights.push(light(
            0,
            "key",
            [2.0, 9.0, -2.0],
            [0.0, 0.0, 3.45],
            [0.9, 0.92, 1.0],
            1.2,
            30.0,
            false,
        ));
        self.doc = doc;
    }

    /// GAME: the camera. It fits the whole stage on the canvas, portrait or
    /// landscape.
    fn view(&self) -> View {
        let (w, h) = self.size.get();
        View::frame(
            [0.0, 0.85, 3.45],
            [0.0, 0.60, 1.0],
            42.0,
            &View::ground_box(-6.2, 6.2, -1.3, 8.2, 0.0),
            w / h.max(1.0),
        )
    }

    /// GAME: the HUD — a nameplate over every walker's head, a group label at
    /// each row's left end, and a small header. Drawn in every phase: the
    /// title card sits over the middle, the rows stay readable around it.
    pub fn hud(&self, w: u32, h: u32, _menu: bool) -> DrawList {
        let (w, h) = (w as f32, h as f32);
        self.size.set((w.max(1.0), h.max(1.0)));
        let s = hud_scale(w, h);
        let view = self.view();
        let mut list = DrawList::default();
        list.texts.push(
            TextQuad::new(
                self.tr("SYNTY CAST", "SYNTY CAST"),
                w * 0.5,
                12.0 * s,
                19.0 * s,
                [255, 240, 210, 255],
            )
            .aligned(TextAlign::Center)
            .with_face(TextFace::Display),
        );
        list.texts.push(
            TextQuad::new(
                "Fantasy Kingdom - walk / run / attack / cast / greeting / cheering / idle",
                w * 0.5,
                36.0 * s,
                12.5 * s,
                [210, 218, 235, 220],
            )
            .aligned(TextAlign::Center),
        );
        for i in 0..cast_count() {
            let (_, _, pos) = cast_pos(i);
            if let Some((sx, sy)) = view.project([pos[0], 2.04, pos[2]], w, h) {
                list.texts.push(
                    TextQuad::new(
                        cast_member(i).label,
                        sx,
                        sy - 15.0 * s,
                        12.5 * s,
                        [255, 255, 255, 235],
                    )
                    .aligned(TextAlign::Center),
                );
            }
        }
        for (row, r) in CAST.iter().enumerate() {
            // The group label sits on the floor at the row's front-left
            // corner, left-aligned so it runs along the row: mid-height
            // centre-anchored labels hung off the left edge of portrait
            // screens and collided with the next row's nameplates
            // (hud_lint monkey, 390x844).
            let z = row as f32 * 2.3 - 1.05;
            let x0 = -((r.members.len() as f32 - 1.0) / 2.0) * 1.7 - 0.85;
            if let Some((sx, sy)) = view.project([x0, 0.05, z], w, h) {
                list.texts.push(
                    TextQuad::new(r.group, sx, sy, 14.0 * s, [255, 214, 130, 255])
                        .aligned(TextAlign::Left)
                        .with_face(TextFace::Display),
                );
            }
        }
        list
    }

    // ---- what the page reads

    pub fn state_value(&self) -> Value {
        json!({
            "phase": self.flow.phase.name(),
            "cast": cast_count(),
            "secs": self.t,
            "result": Value::Null,
        })
    }
}

/// Which cycle slot (an index into CLIPS) member `i` is in at `t`.
/// Members are staggered by a per-index offset so the stage never moves in
/// lockstep.
fn cycle_slot(spec: &SyntyCastSpec, t: f32, i: usize) -> usize {
    let period = spec.cycle_secs * CLIPS.len() as f32;
    let local = (t + i as f32 * 1.37).rem_euclid(period);
    ((local / spec.cycle_secs) as usize).min(CLIPS.len() - 1)
}

/// Position inside the current cycle slot, 0..1.
fn cycle_phase(spec: &SyntyCastSpec, t: f32, i: usize) -> f32 {
    let local = (t + i as f32 * 1.37).rem_euclid(spec.cycle_secs * CLIPS.len() as f32);
    (local % spec.cycle_secs) / spec.cycle_secs
}

fn hud_scale(w: f32, h: f32) -> f32 {
    (w.min(h) / 400.0).clamp(0.9, 2.6)
}

// ------------------------------------------------------------ the host ----

impl Kit for SyntyCast {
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

impl crate::kit_host::KitHost for SyntyCast {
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
        SyntyCast::confirm(self)
    }
    fn show_title(&mut self) {
        SyntyCast::show_title(self)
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
        SyntyCast::hud(self, width, height, menu)
    }
    fn walk(&mut self, _lx: f32, _lz: f32, _jump: bool) {}
    fn touch(&mut self, _ev: PointerEvent, _w: u32, _h: u32, _t: f32) {}
    fn uses_swipe(&self) -> bool {
        // No page pads over the showroom.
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit_host::KitHost;

    const DT: f32 = 1.0 / 60.0;

    #[test]
    fn the_default_spec_is_valid_and_strict() {
        SyntyCastSpec::default().validate().unwrap();
        let mut v = SyntyCast::new(SyntyCastSpec::default()).world_value()["game"].clone();
        v["bogus"] = json!(1);
        assert!(
            SyntyCastSpec::from_value(&v).is_err(),
            "unknown keys are an error"
        );
        let bad = SyntyCastSpec {
            cycle_secs: 0.0,
            ..SyntyCastSpec::default()
        };
        assert!(bad.validate().is_err());
    }

    #[test]
    fn the_cast_is_22_in_four_labelled_rows() {
        assert_eq!(cast_count(), 22);
        let rows: Vec<usize> = CAST.iter().map(|r| r.members.len()).collect();
        assert_eq!(rows, vec![6, 6, 6, 4]);
        let mut paths: Vec<String> = Vec::new();
        for i in 0..cast_count() {
            let p = glb_path(cast_member(i).file);
            assert!(p.starts_with("assets/models/synty_cast/"), "{p}");
            assert!(!paths.contains(&p), "duplicate {p}");
            paths.push(p);
        }
        // Slots tile the stage: the first member is the front row's left end,
        // the last is the back row.
        assert_eq!(cast_pos(0).2, [-4.25, 0.0, 0.0]);
        assert_eq!(cast_pos(21).2[2], 3.0 * 2.3);
    }

    #[test]
    fn title_and_play_both_advance_the_show() {
        let mut g = SyntyCast::new(SyntyCastSpec::default());
        assert_eq!(g.phase_name(), "title");
        for _ in 0..30 {
            g.tick(DT);
        }
        assert!(g.t > 0.4, "the title attract moves the cast: {}", g.t);
        g.confirm();
        assert_eq!(g.phase_name(), "play");
        let t = g.t;
        for _ in 0..30 {
            g.tick(DT);
        }
        assert!(g.t > t + 0.4);
    }

    #[test]
    fn the_cycle_visits_every_clip_for_every_member() {
        let mut g = SyntyCast::new(SyntyCastSpec::default());
        g.confirm();
        let mut seen: Vec<std::collections::HashSet<String>> =
            (0..cast_count()).map(|_| Default::default()).collect();
        // Two full periods: every member must visit every clip in CLIPS.
        let frames = (g.spec.cycle_secs * CLIPS.len() as f32 * 2.0 / DT) as usize;
        for _ in 0..frames {
            g.tick(DT);
            for (i, mx) in g.mixers.iter().enumerate() {
                seen[i].insert(mx.current.as_ref().unwrap().name.clone());
            }
        }
        for (i, s) in seen.iter().enumerate() {
            assert_eq!(s.len(), CLIPS.len(), "member {i} visited {s:?}");
            assert!(s.contains("attack"), "member {i} never attacked: {s:?}");
            assert!(s.contains("cast"), "member {i} never cast: {s:?}");
            assert!(s.contains("greeting"), "member {i} never greeted: {s:?}");
            assert!(s.contains("cheering"), "member {i} never cheered: {s:?}");
        }
    }

    #[test]
    fn pause_freezes_the_clock() {
        let mut g = SyntyCast::new(SyntyCastSpec::default());
        g.confirm();
        g.tick(DT);
        g.pause_run();
        let t = g.t;
        for _ in 0..30 {
            g.tick(DT);
        }
        assert_eq!(g.t, t);
        g.resume_run();
        g.tick(DT);
        assert!(g.t > t);
    }

    #[test]
    fn hud_labels_the_cast() {
        let mut g = SyntyCast::new(SyntyCastSpec::default());
        g.confirm();
        let _ = g.hud(390, 844, false);
        g.rebuild();
        let hud = g.hud(390, 844, false);
        let texts: Vec<&str> = hud.texts.iter().map(|t| t.text.as_str()).collect();
        assert!(texts.contains(&"Bartender"), "{texts:?}");
        assert!(texts.contains(&"Villagers"), "{texts:?}");
        assert!(texts.contains(&"Fairy +Wings"), "{texts:?}");
    }

    #[test]
    fn the_baked_fixture_is_the_default_world() {
        let want = SyntyCast::new(SyntyCastSpec::default()).world_value();
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/synty_cast_world.json"
        );
        if std::env::var("KAGRA_BAKE").is_ok() {
            std::fs::write(path, serde_json::to_string_pretty(&want).unwrap() + "\n").unwrap();
        }
        let got: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap_or_default())
            .unwrap_or(Value::Null);
        assert_eq!(
            got, want,
            "run `KAGRA_BAKE=1 cargo test -p kagra-shared --lib synty_cast::` to refresh it"
        );
        assert!(is_synty_cast_dump(&got.to_string()));
        let loaded = crate::kit_host::load(&got.to_string()).unwrap().unwrap();
        assert_eq!(loaded.name(), GAME_ID, "the session finds this kit");
    }
}
