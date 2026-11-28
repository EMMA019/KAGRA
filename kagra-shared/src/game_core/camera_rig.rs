//! Shared camera rigs for 3D kits — the camera as a part, not a
//! per-kit hand-roll.
//!
//! Two rigs live here:
//!
//! - [`FollowRig`]: the third-person follow camera. The yaw is the
//!   *player's*: the stage's spawn yaw sets it, a drag orbits it
//!   ([`FollowRig::orbit`]), and the rig never turns it on its own.
//!   What follows the body is the focus point, exponentially damped
//!   — softer vertically, so jumps do not yank the view — and the
//!   view pulls back a little on a fast fall.
//! - [`OrbitRig`]: a cinematic orbit — a slow sweep on a circle
//!   with a gentle dolly-in, a pure function of the showcase clock
//!   (the garden title shot; its parameters are the garden's, and
//!   the tests pin the garden's exact path).
//!
//! Why this is a part: the follow camera used to live inside
//! `platform3d`, and its first version was a *trailing* rig — it
//! eased the yaw toward the body's velocity while the kit computed
//! movement camera-relative to that same yaw. That pair is a
//! positive-feedback loop: hold the stick at any angle and the run
//! curves (with a diagonal held, it spirals), and the constant
//! swing made the player sick on device (forest_obby slice 1.1,
//! commit `1e61502d`). The same disease had already been cured in
//! the dark FPS by switching its auto-turn off. Cameras will keep
//! changing per title; the fix is not a better memory but a shared
//! rig whose *invariants* are pinned by tests, so the next change
//! breaks loudly in CI instead of on a device:
//!
//! 1. **The yaw never turns without orbit input** — feed the rig
//!    any moving target (runs, circles, jumps, falls, teleports)
//!    and the yaw stays bit-exact where spawn / the player's drag
//!    put it. (`invariant_the_yaw_never_turns_without_orbit_input`)
//! 2. **A held stick direction runs straight** — with the kit
//!    convention (movement is camera-relative to the rig's yaw), a
//!    fixed stick over a long drive keeps cross-track at zero.
//!    (`invariant_a_held_stick_direction_runs_straight`)
//! 3. **A jump's bob is damped, not transmitted** — the vertical
//!    focus rate is softer than the horizontal one, so the eye
//!    rises by a fraction of the body's rise, frame by frame and
//!    at the peak. (`invariant_a_jump_bob_is_damped_not_transmitted`)
//!
//! The first-person camera in the FPS kits is the documented next
//! adopter; it stays per-kit in this slice.

use serde::{Deserialize, Serialize};

/// Wrap an angle to (-π, π].
pub fn wrap_angle(a: f32) -> f32 {
    let mut a = a % std::f32::consts::TAU;
    if a > std::f32::consts::PI {
        a -= std::f32::consts::TAU;
    }
    if a < -std::f32::consts::PI {
        a += std::f32::consts::TAU;
    }
    a
}

// ---------------------------------------------------------- follow rig ----

/// The follow rig's numbers. Every value a device pass may want
/// to move lives here, never as a constant in the step.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct FollowParams {
    /// Distance behind the focus, height above it.
    pub dist: f32,
    pub height: f32,
    /// Where the camera looks: height above the feet (the upper
    /// body) and distance ahead of the focus along the view yaw.
    pub look_height: f32,
    pub look_ahead: f32,
    /// Focus damping rates (1/s, exponential): the focus point
    /// trails the body instead of bolting to it — horizontal
    /// first, then vertical (softer, so a jump does not yank the
    /// whole view up with the body).
    pub follow_rate: f32,
    pub rise_rate: f32,
    /// Orbit sensitivity: radians of yaw per pixel of player drag.
    /// The rig never turns the camera on its own; this is the only
    /// way the yaw moves after spawn. (The kit applies it to the
    /// drag; the rig only exposes the number as part of the set.)
    pub orbit_rate: f32,
    /// Extra camera distance per m/s of fall speed (capped), so a
    /// long drop pulls the view back a little instead of losing
    /// the landing.
    pub fall_pull: f32,
}

impl Default for FollowParams {
    /// The platform3d / forest_obby field values (slice 1.1).
    fn default() -> Self {
        Self {
            dist: 7.6,
            height: 2.9,
            look_height: 1.35,
            look_ahead: 1.2,
            follow_rate: 5.5,
            rise_rate: 2.5,
            orbit_rate: 0.009,
            fall_pull: 0.10,
        }
    }
}

impl FollowParams {
    pub fn validate(&self, name: &str) -> Result<(), String> {
        let range = |field: &str, v: f32, lo: f32, hi: f32| {
            if v.is_finite() && (lo..=hi).contains(&v) {
                Ok(())
            } else {
                Err(format!("{name}: {field} must be {lo}..={hi}, got {v}"))
            }
        };
        range("dist", self.dist, 2.0, 20.0)?;
        range("height", self.height, 0.5, 8.0)?;
        range("look_height", self.look_height, 0.0, 3.0)?;
        range("look_ahead", self.look_ahead, 0.0, 4.0)?;
        range("follow_rate", self.follow_rate, 0.5, 30.0)?;
        range("rise_rate", self.rise_rate, 0.5, 30.0)?;
        range("orbit_rate", self.orbit_rate, 0.001, 0.05)?;
        range("fall_pull", self.fall_pull, 0.0, 0.5)?;
        Ok(())
    }
}

/// The third-person follow camera. See the module docs for the
/// invariants this type is held to; the tests at the bottom of
/// this file pin them by name.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FollowRig {
    /// The view yaw. Set at spawn ([`FollowRig::new`]), moved
    /// only by the player's [`FollowRig::orbit`].
    pub yaw: f32,
    focus: [f32; 3],
    primed: bool,
}

impl FollowRig {
    pub fn new(yaw: f32) -> Self {
        Self {
            yaw,
            focus: [0.0; 3],
            primed: false,
        }
    }

    /// The player's re-aim: turn the view by `dyaw` radians.
    /// The *only* way the yaw moves after spawn.
    pub fn orbit(&mut self, dyaw: f32) {
        self.yaw = wrap_angle(self.yaw + dyaw);
    }

    /// Pin the focus to `pos` (teleports: a fall-out reset, a
    /// manual retry) so the camera cuts instead of gliding across
    /// the stage.
    pub fn snap_to(&mut self, pos: [f32; 3]) {
        self.focus = pos;
        self.primed = true;
    }

    /// The damped focus point the eye is built from.
    pub fn focus(&self) -> [f32; 3] {
        self.focus
    }

    /// Advance the rig toward the body at `pos` (feet) with
    /// vertical speed `vel_y`, and return `(eye, target)` for
    /// this frame. Never touches the yaw.
    pub fn update(
        &mut self,
        pos: [f32; 3],
        vel_y: f32,
        dt: f32,
        p: &FollowParams,
    ) -> ([f32; 3], [f32; 3]) {
        if !self.primed {
            self.snap_to(pos);
        }
        let kh = 1.0 - (-p.follow_rate * dt).exp();
        let kv = 1.0 - (-p.rise_rate * dt).exp();
        self.focus[0] += (pos[0] - self.focus[0]) * kh;
        self.focus[2] += (pos[2] - self.focus[2]) * kh;
        self.focus[1] += (pos[1] - self.focus[1]) * kv;
        let fwd = [self.yaw.sin(), self.yaw.cos()];
        let fall_pull = if vel_y < 0.0 {
            (-vel_y * p.fall_pull).min(2.5)
        } else {
            0.0
        };
        let dist = p.dist + fall_pull;
        let eye = [
            self.focus[0] - fwd[0] * dist,
            self.focus[1] + p.height + fall_pull * 0.4,
            self.focus[2] - fwd[1] * dist,
        ];
        let target = [
            self.focus[0] + fwd[0] * p.look_ahead,
            self.focus[1] + p.look_height,
            self.focus[2] + fwd[1] * p.look_ahead,
        ];
        (eye, target)
    }
}

// ----------------------------------------------------------- orbit rig ----

/// The orbit rig's numbers: a slow sweep on a circle around
/// `center`, dollied in over the first stretch, with a gentle
/// height bob, looking at a target that drifts a little.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct OrbitParams {
    /// The eye circle's centre (`[x, _, z]`; the eye's height is
    /// the rig's own, not the centre's).
    pub center: [f32; 3],
    /// Sweep start angle (rad) and rate (rad/s).
    pub start_angle: f32,
    pub sweep_rate: f32,
    /// Circle radius, and the dolly-in: the radius shrinks by
    /// `dolly_rate`/s up to `dolly_max`, then holds.
    pub radius: f32,
    pub dolly_rate: f32,
    pub dolly_max: f32,
    /// Eye height, sinking by `sink_rate`/s up to `sink_max`,
    /// plus a sinusoidal bob (`bob_amp` at `bob_rate` rad/s).
    pub height: f32,
    pub sink_rate: f32,
    pub sink_max: f32,
    pub bob_amp: f32,
    pub bob_rate: f32,
    /// The look target, drifting along +x by `target_drift_rate`/s
    /// up to `target_drift_max`.
    pub target: [f32; 3],
    pub target_drift_rate: f32,
    pub target_drift_max: f32,
}

impl OrbitParams {
    /// The Kyoto garden's title shot, as fielded in `garden_demo`
    /// (a slow sweep across the south front with a dolly-in over
    /// the first minute). The tests pin this exact path; the kit
    /// adopts the rig by swapping its local path function for
    /// [`OrbitRig::garden`].
    pub fn garden() -> Self {
        Self {
            center: [0.0, 0.0, 0.6],
            start_angle: -0.55,
            sweep_rate: 0.016,
            radius: 14.5,
            dolly_rate: 0.055,
            dolly_max: 3.4,
            height: 4.1,
            sink_rate: 0.013,
            sink_max: 0.9,
            bob_amp: 0.25,
            bob_rate: 0.11,
            target: [-0.6, 1.0, 0.9],
            target_drift_rate: 0.007,
            target_drift_max: 0.9,
        }
    }
}

/// A cinematic orbit: `(eye, target)` as a pure function of the
/// showcase clock, so tests and replays see the same shot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OrbitRig {
    pub params: OrbitParams,
}

impl OrbitRig {
    pub fn new(params: OrbitParams) -> Self {
        Self { params }
    }

    /// The garden's rig (see [`OrbitParams::garden`]).
    pub fn garden() -> Self {
        Self::new(OrbitParams::garden())
    }

    /// The shot at clock `t` (seconds since the showcase started).
    pub fn at(&self, t: f32) -> ([f32; 3], [f32; 3]) {
        let p = &self.params;
        let th = p.start_angle + t * p.sweep_rate;
        let r = p.radius - (t * p.dolly_rate).min(p.dolly_max);
        let h = p.height - (t * p.sink_rate).min(p.sink_max) + p.bob_amp * (t * p.bob_rate).sin();
        let eye = [p.center[0] + r * th.sin(), h, p.center[2] + r * th.cos()];
        let target = [
            p.target[0] + (t * p.target_drift_rate).min(p.target_drift_max),
            p.target[1],
            p.target[2],
        ];
        (eye, target)
    }
}

// ---------------------------------------------------------------- tests ----

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    /// The kit convention (forest_obby's `current_input`): the
    /// stick is camera-relative to the rig's yaw — screen up is
    /// the camera's forward.
    fn wish_from_stick(yaw: f32, sx: f32, sy: f32) -> [f32; 2] {
        let (sin, cos) = (yaw.sin(), yaw.cos());
        let (rx, fz) = (sx, -sy);
        [rx * -cos + fz * sin, rx * sin + fz * cos]
    }

    #[test]
    fn invariant_the_yaw_never_turns_without_orbit_input() {
        // The trailing rig this part replaced eased the yaw
        // toward the velocity: any of these motions would have
        // moved it on the first frame. Runs in every direction,
        // a circle, reversals, jump arcs, a long fall, teleports —
        // the yaw stays bit-exact where spawn put it.
        let p = FollowParams::default();
        let mut rig = FollowRig::new(0.7);
        let mut pos = [0.0f32; 3];
        for tick in 0..3600 {
            let t = tick as f32 * DT;
            // A path that runs, circles, and reverses.
            let phase = (tick / 300) % 4;
            let dir = match phase {
                0 => [1.0, 0.0],
                1 => [0.0, 1.0],
                2 => [-1.0, 0.0],
                _ => [0.0, -1.0],
            };
            let circ = [t.cos(), t.sin()];
            let step = if tick % 2 == 0 { dir } else { circ };
            pos[0] += step[0] * 4.6 * DT;
            pos[2] += step[1] * 4.6 * DT;
            // Jump arcs and falls on top.
            let cyc = (t % 1.4) / 1.4;
            let vel_y: f32;
            if cyc < 0.45 {
                pos[1] = 4.0 * 1.1 * (cyc / 0.45) * (1.0 - cyc / 0.45) * 0.45;
                vel_y = 3.0;
            } else if tick % 997 < 30 {
                vel_y = -15.0; // a long fall
                pos[1] = (pos[1] - 15.0 * DT).max(-30.0);
            } else {
                pos[1] = 0.0;
                vel_y = 0.0;
            }
            if tick == 1800 {
                rig.snap_to([40.0, 0.0, -25.0]); // a teleport cuts, never turns
                pos = [40.0, 0.0, -25.0];
            }
            rig.update(pos, vel_y, DT, &p);
            assert_eq!(
                rig.yaw.to_bits(),
                0.7f32.to_bits(),
                "tick {tick}: the yaw turned without orbit input"
            );
        }
        // Only the player's orbit moves it — exactly by the drag.
        rig.orbit(0.25);
        assert!((rig.yaw - 0.95).abs() < 1e-6);
        rig.orbit(-0.5);
        assert!((rig.yaw - 0.45).abs() < 1e-6);
        let orbited = rig.yaw.to_bits();
        for _ in 0..600 {
            rig.update([pos[0] + 1.0, 0.0, pos[2]], 0.0, DT, &p);
            assert_eq!(rig.yaw.to_bits(), orbited, "the yaw drifted after an orbit");
        }
    }

    #[test]
    fn invariant_a_held_stick_direction_runs_straight() {
        // The device bug, replayed as a loop: hold the stick at a
        // fixed ~20° diagonal, compute movement camera-relative to
        // the rig's yaw every tick (the kit convention), and run
        // for 30 s. The old rig rotated the frame under the stick
        // and this drive spiralled (1.98 m of cross-track over
        // 1.47 m of progress in the slice-1.1 trace). Here the
        // cross-track stays at float noise and the run goes far.
        let p = FollowParams::default();
        let mut rig = FollowRig::new(0.7);
        let stick = (0.342f32, -0.940f32); // ~20° right of screen-up, unit
        let w0 = wish_from_stick(rig.yaw, stick.0, stick.1);
        let mut pos = [0.0f32; 3];
        let mut max_cross = 0.0f32;
        let mut progress = 0.0f32;
        for tick in 0..1800 {
            let wish = wish_from_stick(rig.yaw, stick.0, stick.1);
            pos[0] += wish[0] * 4.6 * DT;
            pos[2] += wish[1] * 4.6 * DT;
            // Hop along the way: the vertical channel must not
            // leak into the heading either.
            let cyc = (tick % 84) as f32 / 84.0;
            let (y, vy) = if cyc < 0.45 {
                (4.0 * 1.1 * cyc * (1.0 - cyc), 3.0)
            } else {
                (0.0, 0.0)
            };
            pos[1] = y;
            rig.update(pos, vy, DT, &p);
            progress = pos[0] * w0[0] + pos[2] * w0[1];
            let cross = (pos[0] * -w0[1] + pos[2] * w0[0]).abs();
            max_cross = max_cross.max(cross);
        }
        assert!(
            progress > 120.0,
            "the held stick barely progressed: {progress} m"
        );
        assert!(
            max_cross < 0.01,
            "cross-track {max_cross} m over {progress} m: the run curved"
        );
    }

    #[test]
    fn invariant_a_jump_bob_is_damped_not_transmitted() {
        // The eye is bolted to nothing: it trails a focus whose
        // vertical rate is the soft one. A bolted eye (the pre-1.1
        // rig) would rise 1:1 with the body, frame by frame and
        // at the peak; this rig transmits a fraction of both.
        let p = FollowParams::default();
        let mut rig = FollowRig::new(0.0);
        let mut pos = [0.0f32; 3];
        let (eye0, _) = rig.update(pos, 0.0, DT, &p);
        for _ in 0..120 {
            rig.update(pos, 0.0, DT, &p);
        }
        let (eye_settled, _) = rig.update(pos, 0.0, DT, &p);
        assert!(
            (eye_settled[1] - eye0[1]).abs() < 1e-3,
            "the rig never settled"
        );

        // One jump: a 1.15 m arc over 0.62 s.
        let peak = 1.15f32;
        let dur = 0.62f32;
        let frames = (dur / DT) as usize;
        let mut prev_eye = eye_settled[1];
        let mut max_eye_rise = 0.0f32;
        for f in 1..=frames {
            let cyc = f as f32 / frames as f32;
            let y = 4.0 * peak * cyc * (1.0 - cyc);
            pos[1] = y;
            let focus_before = rig.focus();
            let (eye, _) = rig.update(pos, 3.0, DT, &p);
            // Per frame the eye may only close the damping
            // fraction of the gap it still has to the body — a
            // bolted eye closes all of it (ratio 1.0). (Comparing
            // against the body's own step would be wrong near the
            // peak, where the body slows but the focus is still
            // catching up.)
            let gap_before = y - focus_before[1];
            let eye_step = eye[1] - prev_eye;
            if gap_before > 0.01 {
                assert!(
                    eye_step < gap_before * 0.10,
                    "frame {f}: the eye closed {eye_step} of its {gap_before} gap in one frame"
                );
            }
            max_eye_rise = max_eye_rise.max(eye[1] - eye_settled[1]);
            prev_eye = eye[1];
        }
        assert!(
            max_eye_rise < peak * 0.8,
            "the eye rose {max_eye_rise} of the body's {peak} jump: the bob came through"
        );
        assert!(
            max_eye_rise > 0.05,
            "the eye never followed the jump at all"
        );
        // Landed and settled, the eye is back where it started.
        pos[1] = 0.0;
        for _ in 0..180 {
            rig.update(pos, 0.0, DT, &p);
        }
        let (eye_back, _) = rig.update(pos, 0.0, DT, &p);
        assert!(
            (eye_back[1] - eye_settled[1]).abs() < 0.01,
            "the eye did not return after the jump"
        );
    }

    #[test]
    fn invariant_a_snap_cuts_instead_of_gliding() {
        // Teleports (fall-out reset, retry) pin the focus: the
        // very next eye is the body's own offset, no glide.
        let p = FollowParams::default();
        let mut rig = FollowRig::new(std::f32::consts::PI);
        rig.update([0.0, 0.0, 0.0], 0.0, DT, &p);
        rig.snap_to([-9.0, 0.0, 9.0]);
        let (eye, _) = rig.update([-9.0, 0.0, 9.0], 0.0, DT, &p);
        let fwd = [rig.yaw.sin(), rig.yaw.cos()];
        let want = [-9.0 - fwd[0] * p.dist, 9.0 - fwd[1] * p.dist];
        assert!((eye[0] - want[0]).abs() < 1e-4 && (eye[2] - want[1]).abs() < 1e-4);
        assert_eq!(rig.focus(), [-9.0, 0.0, 9.0]);
    }

    #[test]
    fn orbit_rig_reproduces_the_gardens_cinematic_path() {
        // The garden's title shot, pinned at five clock points
        // (values from the kit's original path function). If the
        // rig's math ever drifts from the fielded shot, this
        // breaks instead of the demo quietly changing.
        let rig = OrbitRig::garden();
        let cases: [(f32, [f32; 3], [f32; 3]); 5] = [
            (0.0, [-7.57896, 4.10000, 12.96161], [-0.60000, 1.0, 0.9]),
            (10.0, [-5.30363, 4.19280, 13.50248], [-0.53000, 1.0, 0.9]),
            (45.0, [2.03442, 3.27202, 12.45166], [-0.28500, 1.0, 0.9]),
            (90.0, [8.62550, 3.08562, 7.58647], [0.03000, 1.0, 0.9]),
            (200.0, [5.23954, 3.19779, -9.18556], [0.30000, 1.0, 0.9]),
        ];
        for (t, want_eye, want_target) in cases {
            let (eye, target) = rig.at(t);
            for i in 0..3 {
                assert!(
                    (eye[i] - want_eye[i]).abs() < 1e-3,
                    "t={t}: eye[{i}] {} != {}",
                    eye[i],
                    want_eye[i]
                );
                assert!(
                    (target[i] - want_target[i]).abs() < 1e-3,
                    "t={t}: target[{i}] {} != {}",
                    target[i],
                    want_target[i]
                );
            }
        }
        // The dolly-in ends: past ~62 s the radius holds at
        // radius - dolly_max.
        let p = rig.params;
        for t in [70.0, 120.0, 300.0] {
            let (eye, _) = rig.at(t);
            let r = (eye[0] - p.center[0]).hypot(eye[2] - p.center[2]);
            assert!(
                (r - (p.radius - p.dolly_max)).abs() < 1e-3,
                "t={t}: radius {r} should have stopped dolling"
            );
        }
    }

    #[test]
    fn follow_params_validate_like_the_platform3d_table() {
        assert!(FollowParams::default().validate("test").is_ok());
        let bad = FollowParams {
            dist: 99.0,
            ..FollowParams::default()
        };
        assert!(bad.validate("test").is_err());
        let bad = FollowParams {
            rise_rate: f32::NAN,
            ..FollowParams::default()
        };
        assert!(bad.validate("test").is_err());
    }
}
