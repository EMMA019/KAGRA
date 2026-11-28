//! Genre-agnostic game core shared by every kit.
//!
//! - [`juice`]: springs, camera shake, hitstop, spark bursts.
//! - [`collide`]: entity hitboxes from a spec row (glb AABB × scale, inset).
//! - [`run`]: score / pickups / death, HUD score panel, result hand-off.
//! - [`lives`], [`missions`], [`result`]: the run rules every kit shares
//!   (lives and the blink after a hit, per-run goals, game-over and banner),
//!   driven by the `lives` and `missions` sections of the GameSpec JSON.
//! - [`meta`]: retention rules every kit can share (the coin formula, the daily
//!   seed and streak, JSON patches for unlocks and run modifiers), mirrored in
//!   `kagra/meta_spec.py` and `scripts/preview_site/meta.js`.
//! - [`Kit`] + [`tick_frame`]: the fixed-step frame driver. A kit supplies
//!   one sim step; the core owns substepping, hitstop, title attract, and
//!   juice decay in a fixed order so runs replay exactly.
//!
//! - [`enemies`]: JSON-defined enemy types, movement, unlock stages, spawn
//!   weights, hit/stomp rules and the fairness hook (HOP-BEAT supplies the
//!   placement and the response; see `docs/enemy_kit.md`).
//!
//! - [`swarm`]: arena parts (foe pool, spatial grid, spawn budget, seeded RNG)
//!   for survivor-style kits.
//! - [`stick`]: a floating thumb stick (landing, follow, analog push, smooth look).
//! - [`motion`]: body motion for a crowd of static models (bob, squash, sway, lean, flinch).
//! - [`declare_models`]: name every model a game may show, so the GPU set never changes.
//! - [`declare_walkers`]: the skinned twin of `declare_models` — name every walker model a
//!   game may show later (bosses, summons), so its slots are pinned from the first frame.
//! - [`platform`]: a platformer body (run, jump, dash, coyote time, one-way and moving platforms).
//! - [`platform3d`]: the third-person 3D platformer body (follow camera, AABB platforms,
//!   rider carry, checkpoints, data-declared flight) for obby-style kits.
//! - [`camera_rig`]: the shared camera rigs — the follow rig (yaw is the player's, set at
//!   spawn and moved only by their drag; a damped focus, softer vertically) and a
//!   cinematic orbit rig. The invariants are pinned by tests so a camera change breaks
//!   in CI, not on a device.
//! - [`pickup`]: world items the hero collects by walking over them (placed fixtures and
//!   combat drops: magnet drift, lifetimes, drop caps, respawning spots).
//! - [`grid`]: square-grid moves for tactics (reach with move costs, paths, ranges).
//! - [`view`]: camera math for touch (fit a phone in either orientation, project, ground under a
//!   finger, pick the thing a thumb meant).
//! - [`tween`]: easing curves, tweens, timers, there-and-back motion.
//! - [`progress`]: stages unlocked and a record per stage, kept on the device (`page.save`),
//!   and the stage select on the first story card.
//! - [`raising`]: the tamer state machine (five stats, care meters, the weekly clock,
//!   care mistakes, evolution thresholds) as pure, save-shaped logic.
//! - [`upgrades`]: permanent base-stat levels — a data-driven table (per-level gain, cap,
//!   geometric price curve) a kit declares in JSON, plus the level state its save keeps.
//! - [`floats`]: damage numbers and words rising from a spot in the world.
//! - [`dialogue`]: JSON conversations with faces drawn from shapes, choices, flags, events.
//! - [`items`]: item kinds, a bag with coins, equipment that adds up stats, shops, saves.
//! - [`physics2d`]: side-view rigid boxes and balls (stack, roll, topple, blast).
//! - [`portrait`]: line-art faces for talk scenes and rosters (expressions, caps, haircuts),
//!   drawn as cached [`crate::vector`] meshes.
//! - [`chibi`]: full-body chibi players (a portrait head on a vector body): stand, crouch, run,
//!   pitch, swing, a catcher's squat, a cheer; facing the viewer or from behind.
//! - [`anim`]: a character's moves (locomotion, one-shot attacks with a hit cue, death hold)
//!   as crossfaded glTF clips or a procedural pose.
//! - [`combat`]: bodies with hurt cylinders, attack volumes (sectors, circles), knockback
//!   velocity, hitstun, poise and projectiles for top-down action kits.
//! - [`fx`]: pooled particle emitters (the survivor arena's sim, lifted): a declarative
//!   spec of kinds and flipbook atlases, rendered through textured point clouds.
//!
//! HUD pieces (story and clear cards, list menus, button hit tests) are in [`crate::hud_kit`].
//!
//! The runner kit (`neon_cat.rs`), HOP-BEAT and the survivor arena are the kits today.

pub mod anim;
pub mod boss;
pub mod camera_rig;
pub mod chibi;
pub mod chibi3d;
pub mod collide;
pub mod combat;
pub mod companion;
pub mod dialogue;
pub mod enemies;
pub mod feel;
pub mod floats;
pub mod fx;
pub mod grid;
pub mod items;
pub mod juice;
pub mod lives;
pub mod meta;
pub mod mission_cycle;
pub mod missions;
pub mod motion;
pub mod physics2d;
pub mod pickup;
pub mod platform;
pub mod platform3d;
pub mod portrait;
pub mod progress;
pub mod raising;
pub mod result;
pub mod run;
pub mod stick;
pub mod swarm;
pub mod tween;
pub mod upgrades;
pub mod view;

use crate::flow::{FlowPhase, GameFlow};

pub use collide::Hitbox;
pub use juice::{Juice, JuiceShake, Spark, Spring1};
pub use lives::{Hit, Lives, LivesSpec};
pub use missions::{Counters, MissionKind, MissionSpec, MissionsSpec, Tracker};
pub use result::ResultState;
pub use run::RunStats;

/// Shared per-run state every kit carries.
#[derive(Debug, Default)]
pub struct Core {
    pub stats: RunStats,
    pub juice: Juice,
    /// Hits left and the blink after one ([`lives`]).
    pub lives: Lives,
    /// Which goals are done ([`missions`]).
    pub missions: Tracker,
    /// The game-over cue and the banner ([`result`]).
    pub result: ResultState,
}

/// One genre's sim, driven by [`tick_frame`].
pub trait Kit {
    fn core(&self) -> &Core;
    fn core_mut(&mut self) -> &mut Core;
    fn flow(&self) -> &GameFlow;
    fn flow_mut(&mut self) -> &mut GameFlow;
    /// Substeps for a frame of `dt` (anti-tunnelling). At least 1.
    fn substeps(&self, _dt: f32) -> u32 {
        1
    }
    /// One fixed sim step while playing.
    fn step(&mut self, dt: f32);
    /// Title-screen attract motion.
    fn attract(&mut self, dt: f32);
    /// Frozen-frame animation during hitstop.
    fn hitstop_frame(&mut self, _dt: f32) {}
    /// Camera follow after a played frame.
    fn follow(&mut self, _dt: f32) {}
    /// Sparks inside solid geometry are dropped.
    fn blocks_spark(&self, _x: f32, _y: f32, _z: f32) -> bool {
        false
    }
    /// Rebuild the drawable world.
    fn rebuild(&mut self);
}

/// Advance one frame. `dt` is clamped to 50 ms.
pub fn tick_frame<K: Kit>(kit: &mut K, dt: f32) {
    let dt = dt.clamp(0.0, 0.05);
    if dt > 0.0 {
        crate::mixer::tick(dt);
    }
    kit.core_mut().stats.clear_events();
    if dt <= 0.0 {
        kit.rebuild();
        return;
    }
    if kit.core().juice.hitstop > 0.0 {
        let juice = &mut kit.core_mut().juice;
        juice.hitstop = (juice.hitstop - dt).max(0.0);
        finish_juice(kit, dt);
        kit.hitstop_frame(dt);
        let core = kit.core();
        if core.juice.hitstop == 0.0 && !core.stats.alive && kit.flow().phase == FlowPhase::Play {
            let (score, rings, line) = (
                core.stats.score,
                core.stats.rings,
                format!("HIT {}", core.stats.death),
            );
            kit.flow_mut().finish(score, rings, &line);
        }
        kit.rebuild();
        return;
    }
    match kit.flow().phase {
        FlowPhase::Title => {
            kit.attract(dt);
            kit.follow(dt);
        }
        FlowPhase::Play if kit.core().stats.alive => {
            let steps = kit.substeps(dt).max(1);
            let h = dt / steps as f32;
            for _ in 0..steps {
                kit.step(h);
                if !kit.core().stats.alive {
                    break;
                }
            }
            kit.follow(dt);
        }
        _ => {}
    }
    finish_juice(kit, dt);
    kit.rebuild();
}

fn finish_juice<K: Kit>(kit: &mut K, dt: f32) {
    let mut juice = std::mem::take(&mut kit.core_mut().juice);
    juice.tick_sparks(dt, |x, y, z| kit.blocks_spark(x, y, z));
    juice.decay(dt);
    kit.core_mut().juice = juice;
}

/// Name every glTF model a game may show as a hidden prop, so the set of models the GPU holds
/// is the same from the first frame to the last. Without it, the first frame that shows a new
/// model, or the frame its last copy goes away, makes the renderer decode and upload every
/// model again: a hitch of tens of milliseconds on a phone (`WorldDoc::gpu_mesh_key`).
/// A model that is not mounted (yet) is skipped, like a prop that falls back to a primitive.
pub fn declare_models(doc: &mut crate::world_doc::WorldDoc, models: &[&str]) {
    for (i, path) in models.iter().enumerate() {
        if !crate::hop_beat::glb_ready(path) {
            continue;
        }
        doc.props.push(crate::world_doc::WorldProp {
            id: format!("prop:model-{i}"),
            kind: "prop".into(),
            name: "model".into(),
            model: "box".into(),
            gltf: Some((*path).to_string()),
            scale: [1.0; 3],
            enabled: false,
            is_static: true,
            collider: Some("none".into()),
            ..crate::world_doc::WorldProp::default()
        });
    }
}

/// The skinned twin of [`declare_models`]: name every glTF model a game may later show as a
/// skinned walker (a boss that spawns mid-run, a summoned ally, a companion who joins and
/// leaves). Without it, the first frame such a walker enters the doc — and the frame its
/// corpse leaves — changes the skinned slot set, so the renderer drops and re-uploads every
/// mesh: a hitch of seconds on a phone with a large model set (`WorldDoc::gpu_mesh_key`).
/// Declared models keep pinned slots from the first frame, and the walker takes those same
/// slots over when it appears. A model that is not mounted (yet) is skipped, exactly like
/// `declare_models`.
pub fn declare_walkers(doc: &mut crate::world_doc::WorldDoc, models: &[&str]) {
    for path in models {
        if !crate::hop_beat::glb_ready(path) {
            continue;
        }
        let spec = (*path).to_string();
        if !doc.declared_walkers.contains(&spec) {
            doc.declared_walkers.push(spec);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_spec::GameSpec;

    #[test]
    fn stats_roll_fractional_points_and_die_once() {
        let mut s = RunStats::default();
        s.add_points(0.6);
        s.add_points(0.6);
        assert_eq!(s.score, 1);
        s.pickup(100);
        assert_eq!((s.score, s.rings, s.just_rings), (101, 1, 1));
        assert!(s.die("CRATE"));
        assert!(!s.die("BARREL"));
        assert_eq!(s.death, "CRATE");
    }

    #[test]
    fn seeded_sparks_replay_and_respect_blockers() {
        let run = |blocked: bool| {
            let mut j = Juice::seeded(7);
            j.burst(0.0, 0.5, 0.0, 50, [255, 0, 0], 3.0, 0.1);
            assert_eq!(j.sparks.len(), juice::MAX_SPARKS);
            j.tick_sparks(1.0 / 60.0, |_, _, _| blocked);
            j.sparks.iter().map(|s| s.x).collect::<Vec<_>>()
        };
        assert_eq!(run(false), run(false));
        assert!(run(true).is_empty());
    }

    #[test]
    fn hitbox_is_floor_seated_and_inset() {
        let spec = GameSpec::default();
        let crate_box = Hitbox::place(&spec, &spec.obstacles[0], 1.0, 20.0);
        assert!(crate_box.skin_min[1].abs() < 1e-6);
        assert!(crate_box.feet_hit(1.0, 0.0, 20.0));
        assert!(!crate_box.feet_hit(1.0, crate_box.hit_top + 0.01, 20.0));
        assert!(!crate_box.feet_hit(1.0 + crate_box.hit_hx + 0.01, 0.0, 20.0));
    }
}
