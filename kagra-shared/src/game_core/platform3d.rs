//! A third-person platformer body for 3D kits (`forest_obby` is the
//! first): run / jump physics with the feel set players expect
//! (coyote time, a jump buffer, variable jump height, heavier
//! falling), AABB platform collision the part owns, one-way
//! platforms, moving platforms that carry their rider, checkpoints
//! with a fast fall reset, a stage goal, and one data-declared
//! ability (`fly` — a flutter glide: an early lift that decays
//! into a gradual sink, so altitude is a budget, not a free pass;
//! Saka, 2026-11-27). The 2D sibling is [`crate::game_core::platform`];
//! this is not a port of it — the vocabulary (coyote, buffer, the
//! numbers living in a spec table) is shared, the geometry is not.
//!
//! Everything is declared as data: a [`Stage`] is a list of
//! platform boxes (the look of a stage is the kit's props, kept
//! separate), a [`CharParams`] is one character's numbers, and the
//! feel numbers live in [`Balance`]. Platform motion is a pure
//! function of the run clock, so a run replays exactly from the
//! same input column — the tests pin that, never the feel itself
//! (feel is the device's call, tuned through `Balance`).

use serde::{Deserialize, Serialize};

// ------------------------------------------------------------- balance ----

/// The feel table. Every number a device pass may want to move
/// lives here, never as a constant in the step.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Balance {
    /// World gravity (m/s^2) before the character's scale.
    pub gravity: f32,
    /// Seconds after leaving a ledge in which a jump still counts.
    pub coyote_secs: f32,
    /// Seconds before landing in which a jump press is remembered.
    pub buffer_secs: f32,
    /// Gravity multiplier while rising with the button released:
    /// the jump is cut short.
    pub jump_cut_mult: f32,
    /// Gravity multiplier while falling: the snappy drop.
    pub fall_gravity_mult: f32,
    /// Terminal fall speed (m/s).
    pub max_fall_speed: f32,
    /// Horizontal acceleration on the ground / in the air (m/s^2).
    pub ground_accel: f32,
    pub air_accel: f32,
    /// The body's horizontal radius (m) against the boxes.
    pub radius: f32,
    /// The body's height (m): head-bump room under a box.
    pub height: f32,
    /// How far below the feet a floor may be and still count as
    /// the ground the body stands on (moving platforms sinking).
    pub ground_snap: f32,
    /// Follow camera: distance behind the focus, height above it.
    pub cam_dist: f32,
    pub cam_height: f32,
    /// Where the camera looks: height above the feet (the upper
    /// body) and distance ahead of the focus along the view yaw.
    pub cam_look_height: f32,
    pub cam_look_ahead: f32,
    /// Focus damping rates (1/s, exponential): the camera's focus
    /// point trails the body instead of bolting to it — horizontal
    /// first, then vertical (softer, so a jump does not yank the
    /// whole view up with the body).
    pub cam_follow_rate: f32,
    pub cam_rise_rate: f32,
    /// Camera orbit sensitivity: radians of yaw per pixel of
    /// player drag. The part never turns the camera on its own;
    /// this is the only way the yaw moves after spawn.
    pub cam_orbit_rate: f32,
    /// Extra camera distance per m/s of fall speed (capped), so a
    /// long drop pulls the view back a little instead of losing
    /// the landing.
    pub cam_fall_pull: f32,
}

impl Default for Balance {
    fn default() -> Self {
        Self {
            gravity: 24.0,
            coyote_secs: 0.10,
            buffer_secs: 0.12,
            jump_cut_mult: 2.0,
            fall_gravity_mult: 1.4,
            max_fall_speed: 18.0,
            ground_accel: 46.0,
            air_accel: 20.0,
            radius: 0.34,
            height: 1.45,
            ground_snap: 0.14,
            cam_dist: 7.6,
            cam_height: 2.9,
            cam_look_height: 1.35,
            cam_look_ahead: 1.2,
            cam_follow_rate: 5.5,
            cam_rise_rate: 2.5,
            cam_orbit_rate: 0.009,
            cam_fall_pull: 0.10,
        }
    }
}

impl Balance {
    pub fn validate(&self, name: &str) -> Result<(), String> {
        let range = |field: &str, v: f32, lo: f32, hi: f32| {
            if v.is_finite() && (lo..=hi).contains(&v) {
                Ok(())
            } else {
                Err(format!("{name}: {field} must be {lo}..={hi}, got {v}"))
            }
        };
        range("gravity", self.gravity, 1.0, 80.0)?;
        range("coyote_secs", self.coyote_secs, 0.0, 0.5)?;
        range("buffer_secs", self.buffer_secs, 0.0, 0.5)?;
        range("jump_cut_mult", self.jump_cut_mult, 1.0, 5.0)?;
        range("fall_gravity_mult", self.fall_gravity_mult, 1.0, 4.0)?;
        range("max_fall_speed", self.max_fall_speed, 4.0, 60.0)?;
        range("ground_accel", self.ground_accel, 1.0, 200.0)?;
        range("air_accel", self.air_accel, 1.0, 200.0)?;
        range("radius", self.radius, 0.1, 1.0)?;
        range("height", self.height, 0.5, 3.0)?;
        range("ground_snap", self.ground_snap, 0.0, 0.5)?;
        range("cam_dist", self.cam_dist, 2.0, 20.0)?;
        range("cam_height", self.cam_height, 0.5, 8.0)?;
        range("cam_look_height", self.cam_look_height, 0.0, 3.0)?;
        range("cam_look_ahead", self.cam_look_ahead, 0.0, 4.0)?;
        range("cam_follow_rate", self.cam_follow_rate, 0.5, 30.0)?;
        range("cam_rise_rate", self.cam_rise_rate, 0.5, 30.0)?;
        range("cam_orbit_rate", self.cam_orbit_rate, 0.001, 0.05)?;
        range("cam_fall_pull", self.cam_fall_pull, 0.0, 0.5)?;
        Ok(())
    }
}

// ---------------------------------------------------------- characters ----

/// One character's movement numbers. The baseline character (the
/// stage-design yardstick: every stage must clear with these and
/// no ability) is the default.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CharParams {
    pub run_speed: f32,
    pub jump_speed: f32,
    pub gravity_scale: f32,
}

impl Default for CharParams {
    fn default() -> Self {
        Self {
            run_speed: 4.8,
            jump_speed: 8.6,
            gravity_scale: 1.0,
        }
    }
}

impl CharParams {
    pub fn validate(&self, name: &str) -> Result<(), String> {
        let range = |field: &str, v: f32, lo: f32, hi: f32| {
            if v.is_finite() && (lo..=hi).contains(&v) {
                Ok(())
            } else {
                Err(format!("{name}: {field} must be {lo}..={hi}, got {v}"))
            }
        };
        range("run_speed", self.run_speed, 0.5, 15.0)?;
        range("jump_speed", self.jump_speed, 2.0, 20.0)?;
        range("gravity_scale", self.gravity_scale, 0.3, 2.0)?;
        Ok(())
    }
}

/// The flight numbers of the `fly` ability, resolved. Flight is
/// a flutter glide (Saka, 2026-11-27: the old hold-to-rise model
/// was too strong): holding ACTION lifts at `climb_speed` at
/// first, the lift decays linearly to nothing over
/// `lift_decay_secs` of accumulated flight, and past that the
/// body sinks gently at `sink_speed` until the `stamina_secs`
/// budget runs out and normal falling resumes. Altitude is a
/// budget that runs out — a gap crossing is a judgement of
/// starting height and distance. Touching the ground refills
/// both the stamina and the lift.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlyParams {
    /// Seconds of flight per ground touch.
    pub stamina_secs: f32,
    /// Initial rise speed while ACTION is held (m/s).
    pub climb_speed: f32,
    /// Horizontal speed while flying, as a run-speed fraction.
    pub fly_speed_scale: f32,
    /// Seconds of flight over which the lift decays to zero.
    pub lift_decay_secs: f32,
    /// Gentle descent speed once the lift is gone (m/s).
    pub sink_speed: f32,
}

impl FlyParams {
    /// Peak height one full flight can gain from a standing
    /// start: the climb/sink blend crosses zero at
    /// `decay * climb / (climb + sink)`, and the gain is the
    /// triangle under the climb curve up to there. Kits (and
    /// their autopilots) use this to know what flight can reach.
    pub fn max_gain(&self) -> f32 {
        let span = self.climb_speed + self.sink_speed;
        if span <= 0.0 || self.lift_decay_secs <= 0.0 {
            return 0.0;
        }
        let t_peak = self.lift_decay_secs * self.climb_speed / span;
        0.5 * self.climb_speed * t_peak
    }

    /// Vertical speed at flight age `age` (seconds since the
    /// last ground touch spent flying): full climb at age 0,
    /// blending linearly to `-sink_speed` at `lift_decay_secs`,
    /// clamped there afterwards.
    pub fn climb_at(&self, age: f32) -> f32 {
        if self.lift_decay_secs <= 0.0 {
            return -self.sink_speed;
        }
        let f = (age / self.lift_decay_secs).clamp(0.0, 1.0);
        self.climb_speed * (1.0 - f) - self.sink_speed * f
    }
}

/// A character ability, declared in the roster data. `fly` is the
/// only kind v1 implements; an unknown kind fails the spec load,
/// so a typo never silently ships a powerless character.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Ability {
    Fly {
        /// Seconds of flight per ground touch.
        #[serde(default = "default_stamina")]
        stamina_secs: f32,
        /// Rise speed while the action button is held (m/s).
        #[serde(default = "default_climb")]
        climb_speed: f32,
        /// Horizontal speed while flying, as a run-speed fraction.
        #[serde(default = "default_fly_scale")]
        fly_speed_scale: f32,
        /// Seconds of flight over which the lift decays to zero.
        #[serde(default = "default_lift_decay")]
        lift_decay_secs: f32,
        /// Gentle descent speed once the lift is gone (m/s).
        #[serde(default = "default_sink")]
        sink_speed: f32,
    },
}

fn default_stamina() -> f32 {
    3.0
}
fn default_climb() -> f32 {
    3.2
}
fn default_fly_scale() -> f32 {
    0.9
}
fn default_lift_decay() -> f32 {
    1.6
}
fn default_sink() -> f32 {
    1.1
}

impl Ability {
    /// The fly parameters, when this is the fly ability.
    pub fn fly(&self) -> Option<FlyParams> {
        match *self {
            Ability::Fly {
                stamina_secs,
                climb_speed,
                fly_speed_scale,
                lift_decay_secs,
                sink_speed,
            } => Some(FlyParams {
                stamina_secs,
                climb_speed,
                fly_speed_scale,
                lift_decay_secs,
                sink_speed,
            }),
        }
    }

    pub fn validate(&self, name: &str) -> Result<(), String> {
        if let Some(p) = self.fly() {
            let range = |field: &str, v: f32, lo: f32, hi: f32| {
                if v.is_finite() && (lo..=hi).contains(&v) {
                    Ok(())
                } else {
                    Err(format!("{name}: fly {field} must be {lo}..={hi}, got {v}"))
                }
            };
            range("stamina_secs", p.stamina_secs, 0.2, 20.0)?;
            range("climb_speed", p.climb_speed, 0.5, 12.0)?;
            range("fly_speed_scale", p.fly_speed_scale, 0.1, 1.5)?;
            range("lift_decay_secs", p.lift_decay_secs, 0.3, 10.0)?;
            range("sink_speed", p.sink_speed, 0.2, 6.0)?;
        }
        Ok(())
    }
}

/// The fly parameters of the first fly ability in a list, if any.
pub fn fly_params(abilities: &[Ability]) -> Option<FlyParams> {
    abilities.iter().find_map(|a| a.fly())
}

// ------------------------------------------------------------- stage ------

/// A moving platform's path: the box centre visits `points` in
/// order, ping-ponging, pausing `wait` seconds at each end. The
/// position is a pure function of the run clock.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Motion {
    pub points: Vec<[f32; 3]>,
    pub speed: f32,
    pub wait: f32,
}

impl Default for Motion {
    fn default() -> Self {
        Self {
            points: Vec::new(),
            speed: 1.6,
            wait: 0.6,
        }
    }
}

impl Motion {
    /// Centre offset along the path at time `t` (the path points
    /// are absolute centres; this returns the interpolated one).
    pub fn center_at(&self, base: [f32; 3], t: f32) -> [f32; 3] {
        if self.points.len() < 2 || self.speed <= 0.0 {
            return self.points.first().copied().unwrap_or(base);
        }
        // Build the ping-pong timeline once per call: legs there
        // and back, with a wait at each end point.
        let mut legs: Vec<([f32; 3], [f32; 3], f32)> = Vec::new();
        let n = self.points.len();
        for i in 0..n - 1 {
            legs.push((self.points[i], self.points[i + 1], 0.0));
        }
        for i in (1..n).rev() {
            legs.push((self.points[i], self.points[i - 1], 0.0));
        }
        let mut total = 0.0f32;
        for leg in &mut legs {
            let d = dist3(leg.0, leg.1);
            leg.2 = d / self.speed;
            total += leg.2 + self.wait;
        }
        if total <= 0.0 {
            return self.points[0];
        }
        let mut tt = t.rem_euclid(total);
        for leg in &legs {
            if tt < leg.2 {
                let f = if leg.2 > 0.0 { tt / leg.2 } else { 0.0 };
                return [
                    leg.0[0] + (leg.1[0] - leg.0[0]) * f,
                    leg.0[1] + (leg.1[1] - leg.0[1]) * f,
                    leg.0[2] + (leg.1[2] - leg.0[2]) * f,
                ];
            }
            tt -= leg.2;
            if tt < self.wait {
                return leg.1;
            }
            tt -= self.wait;
        }
        self.points[0]
    }
}

fn dist3(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// One collision box. `center`/`size` are the box; a moving box
/// carries a [`Motion`] whose points replace `center` over time.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Platform {
    pub center: [f32; 3],
    pub size: [f32; 3],
    /// Jump up through it, land on top (the classical one-way).
    pub one_way: bool,
    pub motion: Option<Motion>,
}

impl Default for Platform {
    fn default() -> Self {
        Self {
            center: [0.0; 3],
            size: [2.0, 0.5, 2.0],
            one_way: false,
            motion: None,
        }
    }
}

impl Platform {
    pub fn top(&self, center: [f32; 3]) -> f32 {
        center[1] + self.size[1] * 0.5
    }
    pub fn bottom(&self, center: [f32; 3]) -> f32 {
        center[1] - self.size[1] * 0.5
    }
}

/// A stage's collision + flow data. The kit's props draw the
/// look; these boxes are the truth the body moves against.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Stage {
    pub platforms: Vec<Platform>,
    /// Respawn points after the spawn, in course order.
    pub checkpoints: Vec<[f32; 3]>,
    /// Horizontal distance at which a checkpoint / the goal is
    /// considered touched (the point must also be near its level).
    pub touch_radius: f32,
    pub goal: [f32; 3],
    pub spawn: [f32; 3],
    /// Falling below this Y resets to the current checkpoint.
    pub kill_y: f32,
    /// Flight altitude cap (absolute Y), when the stage sets one.
    pub fly_ceiling: Option<f32>,
}

impl Default for Stage {
    fn default() -> Self {
        Self {
            platforms: Vec::new(),
            checkpoints: Vec::new(),
            touch_radius: 1.3,
            goal: [0.0, 0.0, -10.0],
            spawn: [0.0; 3],
            kill_y: -8.0,
            fly_ceiling: None,
        }
    }
}

impl Stage {
    pub fn validate(&self, name: &str) -> Result<(), String> {
        if self.platforms.is_empty() {
            return Err(format!("{name}: a stage needs at least one platform"));
        }
        if self.platforms.len() > 512 {
            return Err(format!(
                "{name}: too many platforms ({})",
                self.platforms.len()
            ));
        }
        for (i, p) in self.platforms.iter().enumerate() {
            if p.size.iter().any(|s| !s.is_finite() || *s <= 0.0) {
                return Err(format!("{name}: platform {i} has a bad size {:?}", p.size));
            }
            if let Some(m) = &p.motion {
                if m.points.len() < 2 {
                    return Err(format!("{name}: platform {i} motion needs 2+ points"));
                }
                if !m.speed.is_finite() || m.speed <= 0.0 || m.wait < 0.0 {
                    return Err(format!("{name}: platform {i} motion has bad speed/wait"));
                }
            }
        }
        if !self.kill_y.is_finite() || self.kill_y >= self.spawn[1] {
            return Err(format!("{name}: kill_y must sit below the spawn"));
        }
        Ok(())
    }

    /// Platform centres at run time `t`.
    pub fn centers_at(&self, t: f32) -> Vec<[f32; 3]> {
        self.platforms
            .iter()
            .map(|p| match &p.motion {
                Some(m) => m.center_at(p.center, t),
                None => p.center,
            })
            .collect()
    }
}

// -------------------------------------------------------------- body ------

/// One step of player input, already in world terms: `wish` is
/// the desired horizontal direction (magnitude 0..=1 scales the
/// speed), `jump_pressed` is the edge, the rest are levels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Input {
    pub wish: [f32; 2],
    pub jump_pressed: bool,
    pub jump_held: bool,
    pub action_held: bool,
}

/// What one step did, for the kit's sounds and sparkles.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Events {
    pub jumped: bool,
    pub landed: bool,
    /// Peak fall speed at the landing (for a squash / thud).
    pub land_speed: f32,
    pub fell_out: bool,
    pub checkpoint: Option<usize>,
    pub cleared: bool,
    pub fly_started: bool,
    pub fly_ended: bool,
}

/// The running body on one stage: physics state plus the run's
/// progress (current checkpoint, falls, clock). One per attempt;
/// the clock drives the moving platforms, so an attempt replays
/// exactly from the same inputs.
#[derive(Clone, Debug, PartialEq)]
pub struct Platformer {
    /// Feet position.
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    pub grounded: bool,
    /// The platform index under the feet, when grounded.
    pub ground: Option<usize>,
    /// Facing yaw (`atan2(x, z)`, the walkers' convention).
    pub facing: f32,
    /// Flight stamina left (seconds); refills on the ground.
    pub stamina: f32,
    /// Seconds spent flying since the last ground touch: the
    /// lift decays over this age, and only the ground refills it
    /// (releasing and re-pressing ACTION mid-air buys nothing).
    pub fly_age: f32,
    pub flying: bool,
    /// Index into `stage.checkpoints`; `None` = the spawn.
    pub checkpoint: Option<usize>,
    pub falls: u32,
    /// Seconds on this attempt's clock (drives the platforms).
    pub time: f32,
    pub finished: bool,
    coyote_t: f32,
    buffer_t: f32,
    was_grounded: bool,
}

impl Platformer {
    pub fn new(stage: &Stage, facing: f32) -> Self {
        Self {
            pos: stage.spawn,
            vel: [0.0; 3],
            grounded: false,
            ground: None,
            facing,
            stamina: 0.0,
            fly_age: 0.0,
            flying: false,
            checkpoint: None,
            falls: 0,
            time: 0.0,
            finished: false,
            coyote_t: 0.0,
            buffer_t: 0.0,
            was_grounded: false,
        }
    }

    /// The point a reset returns to: the current checkpoint, or
    /// the spawn before the first one.
    pub fn respawn_point(&self, stage: &Stage) -> [f32; 3] {
        self.checkpoint
            .and_then(|i| stage.checkpoints.get(i).copied())
            .unwrap_or(stage.spawn)
    }

    /// Reset to the current checkpoint (a fall out, or the kit's
    /// retry button). A fall out counts a fall; a manual retry
    /// passes `count_fall = false`.
    pub fn reset_to_checkpoint(&mut self, stage: &Stage, count_fall: bool) {
        self.pos = self.respawn_point(stage);
        self.vel = [0.0; 3];
        self.grounded = false;
        self.ground = None;
        self.flying = false;
        self.fly_age = 0.0;
        self.coyote_t = 0.0;
        self.buffer_t = 0.0;
        if count_fall {
            self.falls += 1;
        }
    }

    /// One fixed step. `t` bookkeeping is internal: the platform
    /// centres are read at the attempt clock before and after.
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        stage: &Stage,
        ch: &CharParams,
        abilities: &[Ability],
        b: &Balance,
        input: &Input,
        dt: f32,
    ) -> Events {
        let mut ev = Events::default();
        if self.finished || dt <= 0.0 {
            return ev;
        }
        let t0 = self.time;
        self.time += dt;
        let t1 = self.time;
        let centers0 = stage.centers_at(t0);
        let centers1 = stage.centers_at(t1);
        let fly = fly_params(abilities);
        let max_stamina = fly.map_or(0.0, |p| p.stamina_secs);
        if self.grounded {
            self.stamina = max_stamina;
            self.fly_age = 0.0;
        }

        // Timers.
        self.coyote_t = if self.grounded {
            b.coyote_secs
        } else {
            (self.coyote_t - dt).max(0.0)
        };
        self.buffer_t = if input.jump_pressed {
            b.buffer_secs
        } else {
            (self.buffer_t - dt).max(0.0)
        };

        // Rider carry: the ground moves, the body rides.
        if self.grounded {
            if let Some(gi) = self.ground {
                if let (Some(c0), Some(c1)) = (centers0.get(gi), centers1.get(gi)) {
                    self.pos[0] += c1[0] - c0[0];
                    self.pos[1] += c1[1] - c0[1];
                    self.pos[2] += c1[2] - c0[2];
                }
            }
        }

        // Flight: hold ACTION to flutter. From the ground it is
        // a take-off; the lift decays with the flight age into a
        // gradual sink, the stamina drains throughout, and the
        // stage ceiling caps the climb.
        let want_fly = input.action_held && fly.is_some() && self.stamina > 0.0;
        if want_fly && !self.flying {
            self.flying = true;
            self.grounded = false;
            self.ground = None;
            ev.fly_started = true;
        }
        if self.flying && !want_fly {
            self.flying = false;
            ev.fly_ended = true;
        }

        // Jump (coyote + buffer), never out of flight.
        if !self.flying && self.buffer_t > 0.0 && (self.grounded || self.coyote_t > 0.0) {
            self.vel[1] = ch.jump_speed;
            self.grounded = false;
            self.ground = None;
            self.buffer_t = 0.0;
            self.coyote_t = 0.0;
            ev.jumped = true;
        }

        // Horizontal: accelerate toward the wish velocity.
        let speed_scale = if self.flying {
            fly.map_or(1.0, |p| p.fly_speed_scale)
        } else {
            1.0
        };
        let wish = [
            input.wish[0] * ch.run_speed * speed_scale,
            input.wish[1] * ch.run_speed * speed_scale,
        ];
        let accel = if self.grounded || self.flying {
            b.ground_accel
        } else {
            b.air_accel
        };
        // The wish is (x, z); the velocity is (x, y, z) — the
        // axes map 0 -> 0 and 1 -> 2, never onto the vertical.
        for (axis, w) in [(0usize, wish[0]), (2usize, wish[1])] {
            let d = w - self.vel[axis];
            let step = accel * dt;
            self.vel[axis] += d.clamp(-step, step);
        }

        // Vertical.
        if self.flying {
            let p = fly.unwrap();
            self.fly_age += dt;
            self.vel[1] = p.climb_at(self.fly_age);
            self.stamina = (self.stamina - dt).max(0.0);
            if self.stamina <= 0.0 {
                self.flying = false;
                ev.fly_ended = true;
            }
        } else {
            let mut g = b.gravity * ch.gravity_scale;
            if self.vel[1] < 0.0 {
                g *= b.fall_gravity_mult;
            } else if self.vel[1] > 0.0 && !input.jump_held {
                g *= b.jump_cut_mult;
            }
            self.vel[1] = (self.vel[1] - g * dt).max(-b.max_fall_speed);
        }

        // Integrate.
        let prev = self.pos;
        self.pos[0] += self.vel[0] * dt;
        self.pos[1] += self.vel[1] * dt;
        self.pos[2] += self.vel[2] * dt;
        if self.flying {
            if let Some(ceil) = stage.fly_ceiling {
                if self.pos[1] > ceil {
                    self.pos[1] = ceil;
                }
            }
        }

        // Collide: sides first (solid boxes only), then floors.
        let r = b.radius;
        let h = b.height;
        for (i, p) in stage.platforms.iter().enumerate() {
            if p.one_way {
                continue;
            }
            let c = centers1[i];
            let (hx, hz) = (p.size[0] * 0.5, p.size[2] * 0.5);
            let (dx, dz) = (self.pos[0] - c[0], self.pos[2] - c[2]);
            if dx.abs() >= hx + r || dz.abs() >= hz + r {
                continue;
            }
            // Only a body beside the box is pushed: feet below its
            // top and head above its base. The feet test reads the
            // PREVIOUS position: a fast fall can end a step below
            // the top, and that body is landing on the box, not
            // entering it from the side — pushing it out the far
            // face would rob the landing the floor pass is about
            // to grant.
            let top = p.top(c);
            let bottom = p.bottom(c);
            if prev[1] >= top - 0.02 || self.pos[1] + h <= bottom {
                continue;
            }
            let push_x = (hx + r) - dx.abs();
            let push_z = (hz + r) - dz.abs();
            if push_x < push_z {
                self.pos[0] = c[0] + if dx >= 0.0 { hx + r } else { -hx - r };
                if self.vel[0] * dx < 0.0 {
                    self.vel[0] = 0.0;
                }
            } else {
                self.pos[2] = c[2] + if dz >= 0.0 { hz + r } else { -hz - r };
                if self.vel[2] * dz < 0.0 {
                    self.vel[2] = 0.0;
                }
            }
        }
        let prev_feet = prev[1];
        let mut landed: Option<usize> = None;
        for (i, p) in stage.platforms.iter().enumerate() {
            let c = centers1[i];
            let (hx, hz) = (p.size[0] * 0.5, p.size[2] * 0.5);
            // Circle-vs-box footprint: the centre inside the box
            // grown by the radius counts as over it.
            if (self.pos[0] - c[0]).abs() >= hx + r || (self.pos[2] - c[2]).abs() >= hz + r {
                continue;
            }
            let top = p.top(c);
            if self.vel[1] <= 0.0 && prev_feet >= top - 0.001 && self.pos[1] <= top {
                // Falling onto the top (one-way included: its
                // only face). Keep the highest such floor.
                if landed.is_none_or(|old| top > stage.platforms[old].top(centers1[old])) {
                    landed = Some(i);
                    self.pos[1] = top;
                }
            } else if !p.one_way && self.vel[1] > 0.0 {
                // Head bump on a solid box's underside.
                let bottom = p.bottom(c);
                if prev_feet + h <= bottom + 0.001 && self.pos[1] + h >= bottom {
                    self.pos[1] = bottom - h;
                    self.vel[1] = 0.0;
                }
            }
        }
        self.was_grounded = self.grounded;
        match landed {
            Some(i) => {
                if !self.grounded {
                    ev.landed = true;
                    ev.land_speed = -self.vel[1];
                }
                self.grounded = true;
                self.ground = Some(i);
                self.vel[1] = 0.0;
                if self.flying {
                    self.flying = false;
                    ev.fly_ended = true;
                }
            }
            None => {
                // Ground maintenance: still over the same floor,
                // within snap distance below the feet — stay
                // grounded (walking, a platform sinking slowly).
                let mut held = false;
                if self.grounded && self.vel[1] <= 0.0 {
                    if let Some(gi) = self.ground {
                        if let Some(p) = stage.platforms.get(gi) {
                            let c = centers1[gi];
                            let (hx, hz) = (p.size[0] * 0.5, p.size[2] * 0.5);
                            let top = p.top(c);
                            if (self.pos[0] - c[0]).abs() < hx + r
                                && (self.pos[2] - c[2]).abs() < hz + r
                                && self.pos[1] <= top + 0.001
                                && self.pos[1] >= top - b.ground_snap
                            {
                                self.pos[1] = top;
                                self.vel[1] = 0.0;
                                held = true;
                            }
                        }
                    }
                }
                if !held {
                    self.grounded = false;
                    self.ground = None;
                }
            }
        }

        // Facing follows the horizontal motion.
        let hs = (self.vel[0].powi(2) + self.vel[2].powi(2)).sqrt();
        if hs > 0.4 {
            let target = self.vel[0].atan2(self.vel[2]);
            self.facing += wrap_angle(target - self.facing) * (1.0 - (-14.0 * dt).exp());
        }

        // Checkpoints, then the goal, then the fall reset.
        for (i, cp) in stage.checkpoints.iter().enumerate() {
            if self.checkpoint.is_some_and(|cur| cur >= i) {
                continue;
            }
            if near_xz(self.pos, *cp, stage.touch_radius) && (self.pos[1] - cp[1]).abs() < 2.2 {
                self.checkpoint = Some(i);
                ev.checkpoint = Some(i);
            }
        }
        if near_xz(self.pos, stage.goal, stage.touch_radius + 0.4)
            && (self.pos[1] - stage.goal[1]).abs() < 2.4
        {
            self.finished = true;
            ev.cleared = true;
            return ev;
        }
        if self.pos[1] < stage.kill_y {
            ev.fell_out = true;
            self.reset_to_checkpoint(stage, true);
        }
        ev
    }
}

fn near_xz(a: [f32; 3], b: [f32; 3], r: f32) -> bool {
    (a[0] - b[0]).powi(2) + (a[2] - b[2]).powi(2) <= r * r
}

/// Wrap an angle to (-pi, pi], the shortest-arc form.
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

// -------------------------------------------------------------- camera ----

impl Balance {
    /// The camera half of the table, as the shared rig's params.
    pub fn follow_params(&self) -> crate::game_core::camera_rig::FollowParams {
        crate::game_core::camera_rig::FollowParams {
            dist: self.cam_dist,
            height: self.cam_height,
            look_height: self.cam_look_height,
            look_ahead: self.cam_look_ahead,
            follow_rate: self.cam_follow_rate,
            rise_rate: self.cam_rise_rate,
            orbit_rate: self.cam_orbit_rate,
            fall_pull: self.cam_fall_pull,
        }
    }
}

/// The follow camera: a thin body-shaped adapter over the shared
/// [`crate::game_core::camera_rig::FollowRig`]. The rig owns the
/// semantics and the invariants (the yaw is the player's — set by
/// the stage's spawn yaw, moved only by a drag — the focus is
/// exponentially damped, softer vertically, and the view pulls
/// back a little on a fast fall; see the rig's module docs for
/// the device verdict that killed the auto-trailing rig this
/// replaced). This type only translates a [`Platformer`] +
/// [`Balance`] into rig inputs, so kits keep the API they already
/// use: `yaw` and `orbit` resolve through the deref to the rig.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraRig {
    rig: crate::game_core::camera_rig::FollowRig,
}

impl CameraRig {
    pub fn new(yaw: f32) -> Self {
        Self {
            rig: crate::game_core::camera_rig::FollowRig::new(yaw),
        }
    }

    /// Pin the focus to the body (teleports: a fall-out reset, a
    /// manual retry) so the camera cuts instead of gliding
    /// across the stage.
    pub fn snap(&mut self, body: &Platformer) {
        self.rig.snap_to(body.pos);
    }

    /// Advance the rig and return `(eye, target)` for this frame.
    pub fn update(&mut self, body: &Platformer, dt: f32, b: &Balance) -> ([f32; 3], [f32; 3]) {
        self.rig
            .update(body.pos, body.vel[1], dt, &b.follow_params())
    }
}

impl std::ops::Deref for CameraRig {
    type Target = crate::game_core::camera_rig::FollowRig;

    fn deref(&self) -> &Self::Target {
        &self.rig
    }
}

impl std::ops::DerefMut for CameraRig {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.rig
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    fn flat_stage() -> Stage {
        Stage {
            platforms: vec![Platform {
                center: [0.0, -0.25, 0.0],
                size: [30.0, 0.5, 30.0],
                ..Platform::default()
            }],
            spawn: [0.0, 0.0, 0.0],
            goal: [0.0, 0.0, -12.0],
            kill_y: -8.0,
            ..Stage::default()
        }
    }

    fn run(
        stage: &Stage,
        ch: &CharParams,
        abilities: &[Ability],
        inputs: &[Input],
    ) -> (Platformer, Vec<Events>) {
        let b = Balance::default();
        let mut p = Platformer::new(stage, std::f32::consts::PI);
        let mut evs = Vec::new();
        for input in inputs {
            evs.push(p.step(stage, ch, abilities, &b, input, DT));
        }
        (p, evs)
    }

    fn settle(stage: &Stage, ch: &CharParams) -> Platformer {
        let (p, _) = run(stage, ch, &[], &[Input::default(); 10]);
        assert!(p.grounded, "the body settles onto the floor");
        p
    }

    #[test]
    fn the_body_falls_and_lands_on_a_platform() {
        let stage = flat_stage();
        let ch = CharParams::default();
        let mut p = Platformer::new(&stage, 0.0);
        p.pos = [0.0, 3.0, 0.0];
        let b = Balance::default();
        let mut landed = false;
        for _ in 0..120 {
            let ev = p.step(&stage, &ch, &[], &b, &Input::default(), DT);
            landed |= ev.landed;
            if p.grounded {
                break;
            }
        }
        assert!(landed && p.grounded);
        assert!(
            (p.pos[1] - 0.0).abs() < 1e-4,
            "feet on the top: {}",
            p.pos[1]
        );
    }

    #[test]
    fn a_jump_rises_and_comes_back() {
        let stage = flat_stage();
        let ch = CharParams::default();
        let mut p = settle(&stage, &ch);
        let b = Balance::default();
        let mut peak = 0.0f32;
        let press = Input {
            jump_pressed: true,
            jump_held: true,
            ..Input::default()
        };
        let ev = p.step(&stage, &ch, &[], &b, &press, DT);
        assert!(ev.jumped);
        let held = Input {
            jump_held: true,
            ..Input::default()
        };
        for _ in 0..180 {
            p.step(&stage, &ch, &[], &b, &held, DT);
            peak = peak.max(p.pos[1]);
            if p.grounded && p.time > 0.5 {
                break;
            }
        }
        // v^2 / 2g with the fall multiplier shaping the way down:
        // the apex sits a little under the clean figure.
        assert!(peak > 1.2 && peak < 1.7, "held jump apex {peak}");
        assert!(p.grounded);
    }

    #[test]
    fn a_released_jump_is_shorter_than_a_held_one() {
        let stage = flat_stage();
        let ch = CharParams::default();
        let b = Balance::default();
        let apex = |hold: bool| {
            let mut p = settle(&stage, &ch);
            let press = Input {
                jump_pressed: true,
                jump_held: true,
                ..Input::default()
            };
            p.step(&stage, &ch, &[], &b, &press, DT);
            let mut peak = 0.0f32;
            for _ in 0..180 {
                let input = Input {
                    jump_held: hold,
                    ..Input::default()
                };
                p.step(&stage, &ch, &[], &b, &input, DT);
                peak = peak.max(p.pos[1]);
                if p.grounded && p.time > 0.3 {
                    break;
                }
            }
            peak
        };
        assert!(
            apex(false) < apex(true) * 0.75,
            "cut {} vs held {}",
            apex(false),
            apex(true)
        );
    }

    #[test]
    fn coyote_time_forgives_a_late_press() {
        // A narrow ledge: run off its edge, press a few frames later.
        let stage = Stage {
            platforms: vec![Platform {
                center: [0.0, -0.25, 2.0],
                size: [4.0, 0.5, 4.0],
                ..Platform::default()
            }],
            spawn: [0.0, 0.0, 2.0],
            kill_y: -30.0,
            ..Stage::default()
        };
        let ch = CharParams::default();
        let b = Balance::default();
        let mut p = settle(&stage, &ch);
        let run_input = Input {
            wish: [0.0, -1.0],
            ..Input::default()
        };
        // Run to the edge and just past it.
        for _ in 0..40 {
            p.step(&stage, &ch, &[], &b, &run_input, DT);
            if !p.grounded {
                break;
            }
        }
        assert!(!p.grounded, "ran off the ledge");
        // Three frames of falling (0.05 s < 0.10 s coyote), then press.
        for _ in 0..3 {
            p.step(&stage, &ch, &[], &b, &run_input, DT);
        }
        let press = Input {
            wish: [0.0, -1.0],
            jump_pressed: true,
            jump_held: true,
            ..Input::default()
        };
        let ev = p.step(&stage, &ch, &[], &b, &press, DT);
        assert!(ev.jumped, "the coyote window still counts the jump");
        assert!(p.vel[1] > 0.0);
    }

    #[test]
    fn the_buffer_forgives_an_early_press() {
        let stage = flat_stage();
        let ch = CharParams::default();
        let b = Balance::default();
        let mut p = Platformer::new(&stage, 0.0);
        p.pos = [0.0, 0.15, 0.0];
        // Press while still falling, close above the floor: the
        // press must fire on the landing step, not before.
        let press = Input {
            jump_pressed: true,
            jump_held: true,
            ..Input::default()
        };
        let ev = p.step(&stage, &ch, &[], &b, &press, DT);
        assert!(!ev.jumped, "no jump mid-air without coyote");
        let held = Input {
            jump_held: true,
            ..Input::default()
        };
        let mut jumped_on_land = false;
        for _ in 0..30 {
            let ev = p.step(&stage, &ch, &[], &b, &held, DT);
            if ev.jumped {
                jumped_on_land = true;
                break;
            }
        }
        assert!(jumped_on_land, "the buffered press fires as it lands");
    }

    #[test]
    fn falling_is_heavier_than_rising() {
        let stage = flat_stage();
        let ch = CharParams::default();
        let b = Balance::default();
        // Time from apex (v=0) to fall 1 m vs rise 1 m from v=0
        // under jump gravity: compare accelerations directly.
        let mut up = settle(&stage, &ch);
        up.vel[1] = 0.0;
        up.grounded = false;
        up.ground = None;
        up.pos[1] = 5.0;
        let held = Input {
            jump_held: true,
            ..Input::default()
        };
        up.step(&stage, &ch, &[], &b, &held, DT);
        let rise_g = -up.vel[1] / DT;
        let mut down = settle(&stage, &ch);
        down.vel[1] = -0.01;
        down.grounded = false;
        down.ground = None;
        down.pos[1] = 5.0;
        down.step(&stage, &ch, &[], &b, &Input::default(), DT);
        let fall_g = (-down.vel[1] - 0.01) / DT;
        assert!(
            fall_g > rise_g * 1.3,
            "fall {fall_g} should clearly beat rise {rise_g}"
        );
    }

    #[test]
    fn a_one_way_platform_lets_the_body_up_through_and_lands_it() {
        let stage = Stage {
            platforms: vec![
                Platform {
                    center: [0.0, -0.25, 0.0],
                    size: [20.0, 0.5, 20.0],
                    ..Platform::default()
                },
                Platform {
                    center: [0.0, 1.1, 0.0],
                    size: [4.0, 0.2, 4.0],
                    one_way: true,
                    ..Platform::default()
                },
            ],
            spawn: [0.0, 0.0, 0.0],
            kill_y: -8.0,
            ..Stage::default()
        };
        let ch = CharParams::default();
        let b = Balance::default();
        let mut p = settle(&stage, &ch);
        let press = Input {
            jump_pressed: true,
            jump_held: true,
            ..Input::default()
        };
        p.step(&stage, &ch, &[], &b, &press, DT);
        let held = Input {
            jump_held: true,
            ..Input::default()
        };
        let mut peak = 0.0f32;
        for _ in 0..240 {
            p.step(&stage, &ch, &[], &b, &held, DT);
            peak = peak.max(p.pos[1]);
            if p.grounded && p.time > 0.4 {
                break;
            }
        }
        assert!(peak > 1.2, "rose through the one-way top: {peak}");
        assert!(
            p.grounded && (p.pos[1] - 1.2).abs() < 1e-3,
            "landed on it: {}",
            p.pos[1]
        );
    }

    #[test]
    fn a_moving_platform_carries_its_rider() {
        let stage = Stage {
            platforms: vec![Platform {
                center: [0.0, -0.25, 0.0],
                size: [3.0, 0.5, 3.0],
                motion: Some(Motion {
                    points: vec![[0.0, -0.25, 0.0], [6.0, -0.25, 0.0]],
                    speed: 2.0,
                    wait: 0.0,
                }),
                ..Platform::default()
            }],
            spawn: [0.0, 0.0, 0.0],
            kill_y: -30.0,
            ..Stage::default()
        };
        let ch = CharParams::default();
        let mut p = settle(&stage, &ch);
        let x0 = p.pos[0];
        let b = Balance::default();
        for _ in 0..60 {
            p.step(&stage, &ch, &[], &b, &Input::default(), DT);
            assert!(p.grounded, "the rider stays aboard");
        }
        assert!(p.pos[0] > x0 + 1.5, "carried from {x0} to {}", p.pos[0]);
        assert!((p.pos[1]).abs() < 1e-4, "still on the top");
    }

    #[test]
    fn a_checkpoint_and_a_fall_reset_to_it() {
        let mut stage = flat_stage();
        stage.checkpoints = vec![[0.0, 0.0, -6.0]];
        stage.platforms = vec![Platform {
            center: [0.0, -0.25, 2.0],
            size: [6.0, 0.5, 10.0],
            ..Platform::default()
        }];
        let ch = CharParams::default();
        let b = Balance::default();
        let mut p = settle(&stage, &ch);
        // Walk to the checkpoint.
        let fwd = Input {
            wish: [0.0, -1.0],
            ..Input::default()
        };
        let mut got = None;
        for _ in 0..120 {
            let ev = p.step(&stage, &ch, &[], &b, &fwd, DT);
            got = got.or(ev.checkpoint);
            if got.is_some() {
                break;
            }
        }
        assert_eq!(got, Some(0));
        // Walk off the end and fall out: back at the checkpoint.
        let mut fell = false;
        for _ in 0..600 {
            let ev = p.step(&stage, &ch, &[], &b, &fwd, DT);
            if ev.fell_out {
                fell = true;
                break;
            }
        }
        assert!(fell, "walked off and fell out");
        assert_eq!(p.falls, 1);
        assert_eq!(p.pos, stage.checkpoints[0]);
    }

    fn glide_abilities() -> Vec<Ability> {
        vec![Ability::Fly {
            stamina_secs: 3.0,
            climb_speed: 3.2,
            fly_speed_scale: 0.9,
            lift_decay_secs: 1.6,
            sink_speed: 1.1,
        }]
    }

    #[test]
    fn flight_flutters_up_then_gradually_sinks() {
        // The glide model (Saka, 2026-11-27): holding ACTION
        // lifts early, the lift decays, and she sinks gradually
        // while still held — altitude is a budget, not a climb.
        let stage = flat_stage();
        let ch = CharParams::default();
        let abilities = glide_abilities();
        let b = Balance::default();
        let mut p = settle(&stage, &ch);
        // One grounded step with the ability equipped: the
        // ground refills the stamina (settle runs ability-free).
        p.step(&stage, &ch, &abilities, &b, &Input::default(), DT);
        assert!(
            p.stamina > 2.9,
            "standing on the ground refills the stamina"
        );
        let hold = Input {
            action_held: true,
            ..Input::default()
        };
        let ev = p.step(&stage, &ch, &abilities, &b, &hold, DT);
        assert!(ev.fly_started);
        let mut peak = 0.0f32;
        let mut peak_step = 0usize;
        let mut sank_while_holding = false;
        let mut ended = false;
        for i in 0..300 {
            let ev = p.step(&stage, &ch, &abilities, &b, &hold, DT);
            ended |= ev.fly_ended;
            if p.pos[1] > peak {
                peak = p.pos[1];
                peak_step = i;
            }
            if i > peak_step + 20 && p.pos[1] < peak - 0.15 && p.stamina > 0.2 {
                sank_while_holding = true;
            }
            if p.grounded && i > 10 {
                break;
            }
        }
        let params = abilities[0].fly().unwrap();
        assert!(peak > 1.2, "the early lift gains real height: {peak}");
        assert!(
            peak < params.max_gain() + 0.35,
            "but the gain is capped by the model: peak {peak} vs max_gain {}",
            params.max_gain()
        );
        assert!(
            sank_while_holding,
            "past the lift she sinks even while held and fueled"
        );
        assert!(ended && p.grounded, "ran dry and came back down");
        // A character without the ability never leaves by ACTION.
        let mut q = settle(&stage, &ch);
        let ev = q.step(&stage, &ch, &[], &b, &hold, DT);
        assert!(!ev.fly_started && !q.flying);
    }

    #[test]
    fn flight_still_stops_at_the_ceiling() {
        let mut stage = flat_stage();
        stage.fly_ceiling = Some(1.2);
        let ch = CharParams::default();
        let abilities = glide_abilities();
        let b = Balance::default();
        let mut p = settle(&stage, &ch);
        let hold = Input {
            action_held: true,
            ..Input::default()
        };
        for _ in 0..40 {
            p.step(&stage, &ch, &abilities, &b, &hold, DT);
            assert!(
                p.pos[1] <= 1.2 + 1e-4,
                "the ceiling caps the flutter: {}",
                p.pos[1]
            );
        }
        assert!(p.pos[1] > 1.0, "she still rises to the cap early");
    }

    #[test]
    fn touching_the_goal_clears_the_stage() {
        let stage = flat_stage();
        let ch = CharParams::default();
        let b = Balance::default();
        let mut p = settle(&stage, &ch);
        let fwd = Input {
            wish: [0.0, -1.0],
            ..Input::default()
        };
        let mut cleared = false;
        for _ in 0..600 {
            let ev = p.step(&stage, &ch, &[], &b, &fwd, DT);
            if ev.cleared {
                cleared = true;
                break;
            }
        }
        assert!(cleared && p.finished);
    }

    #[test]
    fn the_same_inputs_replay_to_the_same_place() {
        let stage = flat_stage();
        let ch = CharParams::default();
        let inputs: Vec<Input> = (0..300)
            .map(|i| Input {
                wish: [(i as f32 * 0.37).sin(), -0.8],
                jump_pressed: i % 47 == 0,
                jump_held: i % 47 < 20,
                action_held: false,
            })
            .collect();
        let (a, _) = run(&stage, &ch, &[], &inputs);
        let (c, _) = run(&stage, &ch, &[], &inputs);
        assert_eq!(a.pos, c.pos);
        assert_eq!(a.falls, c.falls);
    }

    #[test]
    fn spec_validation_rejects_bad_numbers() {
        let b = Balance {
            gravity: 0.0,
            ..Balance::default()
        };
        assert!(b.validate("test").is_err());
        let mut stage = flat_stage();
        stage.kill_y = 99.0;
        assert!(stage.validate("test").is_err());
        let ch = CharParams {
            jump_speed: 0.0,
            ..CharParams::default()
        };
        assert!(ch.validate("test").is_err());
        // An unknown ability kind never parses.
        let bad = serde_json::json!({"kind": "teleport"});
        assert!(serde_json::from_value::<Ability>(bad).is_err());
        let good = serde_json::json!({"kind": "fly"});
        let a: Ability = serde_json::from_value(good).unwrap();
        assert_eq!(
            a.fly(),
            Some(FlyParams {
                stamina_secs: 3.0,
                climb_speed: 3.2,
                fly_speed_scale: 0.9,
                lift_decay_secs: 1.6,
                sink_speed: 1.1,
            })
        );
        // The glide's reach, from the model: a 3.2 climb decaying
        // over 1.6 s against a 1.1 sink peaks just under 2 m.
        let gain = a.fly().unwrap().max_gain();
        assert!((1.7..2.1).contains(&gain), "max_gain {gain}");
    }

    #[test]
    fn the_camera_yaw_never_moves_on_its_own() {
        // The device verdict that killed the trailing rig: the
        // yaw eased toward the velocity, the frame rotated under
        // a held stick, the run curved and the swing made the
        // player sick. Whatever the body does — run a square,
        // jump, fall — the rig's yaw stays exactly where the
        // stage (or the player's drag) put it.
        let stage = flat_stage();
        let ch = CharParams::default();
        let b = Balance::default();
        let mut body = Platformer::new(&stage, std::f32::consts::PI);
        let mut rig = CameraRig::new(0.7);
        let legs = [[0.0, -1.0], [1.0, 0.0], [0.0, 1.0], [-1.0, 0.0]];
        for (i, wish) in legs.iter().enumerate() {
            for f in 0..90 {
                let input = Input {
                    wish: *wish,
                    jump_pressed: f == 20,
                    jump_held: f < 40,
                    ..Input::default()
                };
                body.step(&stage, &ch, &[], &b, &input, DT);
                rig.update(&body, DT, &b);
                assert_eq!(rig.yaw, 0.7, "leg {i} frame {f}: the yaw moved on its own");
            }
        }
        // Only the player's drag turns it.
        rig.orbit(0.25);
        assert!((rig.yaw - 0.95).abs() < 1e-6);
    }

    #[test]
    fn the_camera_focus_damps_instead_of_bolting_to_the_body() {
        // The eye trails a damped focus: one frame after a
        // teleport the focus has only part-way closed the gap,
        // and given time it converges. A snap cuts the glide.
        let stage = flat_stage();
        let ch = CharParams::default();
        let b = Balance::default();
        let mut body = settle(&stage, &ch);
        let mut rig = CameraRig::new(std::f32::consts::PI);
        let (eye0, _) = rig.update(&body, DT, &b);
        body.pos = [6.0, 0.0, -6.0];
        let (eye1, _) = rig.update(&body, DT, &b);
        let closed = (eye1[0] - eye0[0]).hypot(eye1[2] - eye0[2]);
        let gap = (6.0f32).hypot(-6.0);
        assert!(
            closed > 0.0 && closed < gap * 0.2,
            "one frame closed {closed} of {gap}: the focus is not damping"
        );
        for _ in 0..240 {
            rig.update(&body, DT, &b);
        }
        let (eye2, _) = rig.update(&body, DT, &b);
        let fwd0 = [rig.yaw.sin(), rig.yaw.cos()];
        let settled = [
            body.pos[0] - fwd0[0] * b.cam_dist,
            body.pos[2] - fwd0[1] * b.cam_dist,
        ];
        assert!(
            (eye2[0] - settled[0]).abs() < 0.01 && (eye2[2] - settled[1]).abs() < 0.01,
            "the focus never converges: eye {eye2:?}, want {settled:?}"
        );
        // A snap pins the focus: the next eye is the body's own
        // offset, no glide at all.
        body.pos = [-9.0, 0.0, 9.0];
        rig.snap(&body);
        let (eye3, _) = rig.update(&body, DT, &b);
        let fwd = [rig.yaw.sin(), rig.yaw.cos()];
        let want = [
            body.pos[0] - fwd[0] * b.cam_dist,
            body.pos[2] - fwd[1] * b.cam_dist,
        ];
        assert!((eye3[0] - want[0]).abs() < 1e-4 && (eye3[2] - want[1]).abs() < 1e-4);
    }
}
