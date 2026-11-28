//! Creature Tamer: a portal-shaped raising sim (game #4).
//!
//! A lost infant creature is found near the great tree and raised in a
//! forest clearing: one action is one week, a year is 24 weeks, and a
//! 4-week block closes with a summary — the session shape the portal
//! asks for, with the first training one tap from the first screen.
//! The rules live in [`crate::game_core::raising`] (five stats, care
//! meters, calls and care mistakes, evolution thresholds); this kit is
//! the picture, the buttons and the save.
//!
//! Slice 1: the raising loop only. The starter evolution line is data
//! (the spec's `line`): goblin -> parasite -> kachujin, light-tier pet
//! bakes with the standard six clips (idle / walk / run / attack / hit
//! / die). The bodies are local stock (Mixamo-derived, untracked like
//! every converted model); where a GLB is absent the pet falls back to
//! the engine's capsule, exactly like other kits' models. Arena,
//! graduation and the village are later slices.
//!
//! Slice 2: the arena. Two tournament kinds (the quarterly rank-up
//! examination and a free-entry prize tournament) consume the week
//! and fight a deterministic auto-battle in the clearing, dressed as
//! a festival: tactics before, a limited cheer during, prizes and
//! rank-ups after. Prize money feeds a one-panel shop (meals and
//! permanent stat boosts, applied on purchase). The battle rules
//! live in [`crate::game_core::raising`]; this kit plays them back.
//!
//! Slice 4: the modern-raising set. Random events (the spec's
//! `events` pool) can follow a home action and pause the week on
//! a choice panel; trainings, tournament wins and events teach
//! battle skills that fire in the auto-battles; the home screen
//! shows a one-line next goal, the learned skills and — for a
//! young heir — the inherited factor chips; graduation scores
//! the cycle with an evaluation and a title; and battles gain a
//! ×2 speed toggle and a skip button that resolves the same
//! deterministic steps instantly.
//!
//! Slice 5: the Uma-Musume layer. Feeding and playing leave the
//! week row: the month opens with a meal choice (after the
//! block summary, and at a generation's start), and a pat is a
//! free interaction on the home screen. Trainings print their
//! failure chance and can fail; a five-step mood multiplies
//! gains and rides the header; four villager supporters (the
//! spec's `supporters`, staged in the clearing when their FK
//! bodies are mounted) stand on seeded trainings, boost them,
//! and each fire one bond event; a fixed target schedule (the
//! spec's `targets`) spines the 48 weeks — an early cup, exams,
//! and the festival at the great tree — and feeds the
//! graduation evaluation; skills are bought with SP in their
//! own panel. The rules all live in [`crate::game_core::raising`].
//!
//! Slice 6: the Uma-style UI overhaul (presentation only — no
//! rule, balance, dice or save changes). The home screen keeps a
//! slim header (name / stage · generation / week / rank · money ·
//! SP / mood) and a goal strip; the full stat-and-care panel moves
//! to a status view behind the header (and the record tab); the
//! four trainings become a 2x2 grid of large cards (gain, fatigue
//! cost, failure chance, supporter chips) with rest and the free
//! pat as smaller secondary buttons under them; and a bottom tab
//! bar (home / tournaments / shop / skills / record) replaces the
//! old ten-button wall on the main screens. Modal flows (battle,
//! event, meal, ceremony, meeting) keep their full-screen shape.
//!
//! Slice 8: the hunger meter leaves this game (the part keeps
//! it; this kit's balance disables it, and the monthly meal is
//! a pure effect package — comfort, stress drift, mood and a
//! training-efficiency flavor). Battles gain active techniques
//! (わざ): named moves the auto-battle chooses and announces,
//! learned mainly at the training camp — a paid 4-week block
//! on one focus training, with a camp event mid-stay and the
//! fatigue and stress settled once on return.
//!
//! Slice 9 (fielding): the shared particle part
//! (`game_core::fx`) moves in — the kit was its last
//! non-consumer among the battle kits. Bursts ride the same
//! battle events and ceremony beats the slice-7 prop rings
//! flash on (hits, techniques, heals, KOs, the evolution
//! celebration, the farewell glow), adding motion to the
//! ring language without replacing it. Presentation only,
//! like everything in slices 6-8: the pool runs on its own
//! seeded RNG, disjoint from every dice stream, and no sim
//! code reads it. The clearing's sky also opts into the
//! renderer's physical atmosphere (`sky_atmosphere`).

use std::cell::Cell;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::anim_mixer::AnimMixer;
use crate::flow::{FlowPhase, GameFlow};
use crate::game_core::fx::{FxPool, FxSpec, KindSpec};
use crate::game_core::raising::{
    default_audience, default_bond_events, default_camp_events, default_events, default_supporters,
    default_targets, evaluation_score, factor_chips, failure_chance, nature_band, title_of, Action,
    AudienceDef, Balance, Battle, BattleEvent, BattleEventKind, Bracket, BuyError, Call, CampError,
    CampReport, Creature, Entrant, EventDef, EventOutcome, FactorKind, Foe, Goal, Graduate,
    HitBoost, Meal, NatureBand, Outcome, Rank, Shape, ShopItem, Side, Skill, Stage, Stats,
    SupporterDef, Tactic, TargetDef, TargetKind, TargetState, Technique, TitleKind, TitleTier,
    TourneyKind, TourneyResult, TourneyWeek,
};
use crate::game_core::view::View;
use crate::game_core::{declare_models, declare_walkers, tick_frame, Core, Kit};
use crate::hop_beat::{glb_prop, glb_ready, light, prop};
use crate::hud_kit::{gauge, hit, round_panel};
use crate::input::PointerEvent;
use crate::scene::{DrawList, Quad, TextAlign, TextFace, TextQuad};
use crate::world_doc::{WorldCamera, WorldDoc, WorldWalker};

/// The `genre` of this kit's world file (and the `game.id` default).
pub const GAME_ID: &str = "creature_tamer";

/// True for a world file whose `genre` is this kit's.
pub fn is_creature_tamer_dump(json: &str) -> bool {
    serde_json::from_str::<Value>(json)
        .ok()
        .and_then(|v| {
            v.get("genre")
                .and_then(|g| g.as_str())
                .map(|s| s == GAME_ID)
        })
        .unwrap_or(false)
}

// ----------------------------------------------------------------- spec ----

/// One stage of the evolution line: which body, at what draw scale,
/// with what albedo tint, and what the stage is called.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LineStage {
    pub glb: String,
    pub scale: f32,
    pub tint: [u32; 3],
    pub name_ja: String,
    pub name_en: String,
}

impl Default for LineStage {
    fn default() -> Self {
        Self {
            glb: String::new(),
            scale: 1.0,
            tint: [255, 255, 255],
            name_ja: String::new(),
            name_en: String::new(),
        }
    }
}

fn line_stage(glb: &str, scale: f32, tint: [u32; 3], ja: &str, en: &str) -> LineStage {
    LineStage {
        glb: glb.into(),
        scale,
        tint,
        name_ja: ja.into(),
        name_en: en.into(),
    }
}

/// The starter line: a small forest imp, a jawed crawler, a horned
/// demon — all clean-graded pet bakes, all two-primitive 384 px light
/// tiers (worst-case texture atlas 768 px, far under the 8,192 cap).
fn default_line() -> Vec<LineStage> {
    vec![
        line_stage(
            "assets/models/creature_tamer/goblin_light.glb",
            0.6,
            [255, 255, 255],
            "ゴブリン",
            "Goblin",
        ),
        line_stage(
            "assets/models/creature_tamer/parasite_light.glb",
            1.0,
            [238, 230, 255],
            "パラサイト",
            "Parasite",
        ),
        line_stage(
            "assets/models/creature_tamer/kachujin_light.glb",
            1.05,
            [255, 226, 205],
            "デーモン",
            "Demon",
        ),
    ]
}

// GAME: the tunables. Every field has a default, unknown keys are an error.

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CreatureTamerSpec {
    pub id: String,
    pub title: String,
    pub seed: u32,
    /// The raising balance table (all of game #4's numbers live here).
    pub raising: Balance,
    /// The random-event pool (slice 4): data, like the balance
    /// table — a world JSON may replace the shipped pool.
    #[serde(default = "default_events")]
    pub events: Vec<EventDef>,
    /// The villager supporters (slice 5): data, like the event
    /// pool — names, roles and the body staged for each.
    #[serde(default = "default_supporters")]
    pub supporters: Vec<SupporterDef>,
    /// The festival crowd (slice 7): background villager
    /// bodies staged around the arena, the farewell and the
    /// meeting — presentation data, like the supporters.
    #[serde(default = "default_audience")]
    pub audience: Vec<AudienceDef>,
    /// The supporters' bond mini-events (slice 5), one per
    /// supporter, in the supporters' order.
    #[serde(default = "default_bond_events")]
    pub bond_events: Vec<EventDef>,
    /// The scenario target schedule (slice 5): data, like the
    /// rest — a world JSON may move the weeks.
    #[serde(default = "default_targets")]
    pub targets: Vec<TargetDef>,
    /// The camp event pool (slice 8): camp-flavoured choices
    /// for the stay's middle week.
    #[serde(default = "default_camp_events")]
    pub camp_events: Vec<EventDef>,
    /// The evolution line: exactly three stages in slice 1.
    pub line: Vec<LineStage>,
    /// Music and sound cues for the page. Passed through; slice 1 is silent.
    pub audio: Option<Value>,
}

impl Default for CreatureTamerSpec {
    fn default() -> Self {
        Self {
            id: GAME_ID.into(),
            title: "Creature Tamer".into(),
            seed: 7,
            // Slice 8: this game disables the part's hunger
            // meter (monthly meals made it a leftover); the
            // part itself keeps it, default on, for future
            // games. The meal tiers now differ by their effect
            // package — comfort, stress drift, mood and the
            // month's training efficiency.
            raising: Balance {
                hunger_enabled: false,
                ..Balance::default()
            },
            events: default_events(),
            camp_events: default_camp_events(),
            supporters: default_supporters(),
            audience: default_audience(),
            bond_events: default_bond_events(),
            targets: default_targets(),
            line: default_line(),
            audio: Some(json!({"enabled": false})),
        }
    }
}

impl CreatureTamerSpec {
    pub fn from_value(v: &Value) -> Result<Self, String> {
        let spec: Self =
            serde_json::from_value(v.clone()).map_err(|e| format!("creature_tamer spec: {e}"))?;
        spec.validate()?;
        Ok(spec)
    }

    pub fn validate(&self) -> Result<(), String> {
        self.raising.validate()?;
        if self.events.is_empty() {
            return Err("creature_tamer: events pool must not be empty".into());
        }
        for (i, e) in self.events.iter().enumerate() {
            if !(2..=3).contains(&e.choices.len()) {
                return Err(format!(
                    "creature_tamer: events[{i}] must have 2..=3 choices, got {}",
                    e.choices.len()
                ));
            }
        }
        if self.supporters.len() != self.bond_events.len() {
            return Err(format!(
                "creature_tamer: supporters ({}) and bond_events ({}) must align",
                self.supporters.len(),
                self.bond_events.len()
            ));
        }
        for (i, e) in self.bond_events.iter().enumerate() {
            if !(2..=3).contains(&e.choices.len()) {
                return Err(format!(
                    "creature_tamer: bond_events[{i}] must have 2..=3 choices, got {}",
                    e.choices.len()
                ));
            }
        }
        if self.camp_events.is_empty() {
            return Err("creature_tamer: camp_events pool must not be empty".into());
        }
        for (i, e) in self.camp_events.iter().enumerate() {
            if !(2..=3).contains(&e.choices.len()) {
                return Err(format!(
                    "creature_tamer: camp_events[{i}] must have 2..=3 choices, got {}",
                    e.choices.len()
                ));
            }
        }
        if self.targets.is_empty() {
            return Err("creature_tamer: targets must not be empty".into());
        }
        for (i, t) in self.targets.iter().enumerate() {
            if !(1..=48).contains(&t.week) {
                return Err(format!(
                    "creature_tamer: targets[{i}] week must be 1..=48, got {}",
                    t.week
                ));
            }
            if i > 0 && t.week <= self.targets[i - 1].week {
                return Err("creature_tamer: targets must be in week order".into());
            }
        }
        if self.line.len() != 3 {
            return Err(format!(
                "creature_tamer: line must have 3 stages, got {}",
                self.line.len()
            ));
        }
        for (i, s) in self.line.iter().enumerate() {
            if s.glb.is_empty() || !(0.2..=2.5).contains(&s.scale) {
                return Err(format!("creature_tamer: line[{i}] has a bad glb or scale"));
            }
            if s.tint.iter().any(|c| *c > 255) {
                return Err(format!("creature_tamer: line[{i}] tint out of range"));
            }
        }
        Ok(())
    }
}

// ------------------------------------------------------------------ save ----

/// What the page keeps on the device (`page.save`): the creature and
/// the best total it has reached.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Save {
    v: u32,
    creature: Creature,
    best_total: u32,
}

// ------------------------------------------------------------------- run ----

/// The screen the kit is on, inside the play phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    /// The meeting scene: story card + naming.
    Meeting,
    /// The home screen: HUD + action buttons.
    Home,
    /// An action's animation is playing; the week applies at its end.
    Acting,
    /// The evolution celebration (waits for a tap).
    Evolution,
    /// The 4-week summary (waits for a tap).
    Summary,
    /// The tournament entry panel: pick a tactic (or back out free).
    Tactics,
    /// The bracket panel (slice 2.6): the field, the results so
    /// far, and the way to the next match.
    Bracket,
    /// The auto-battle is playing back in the clearing.
    Battle,
    /// The battle result panel (waits for a tap).
    Result,
    /// The shop panel (buying applies at once; closing is free).
    Shop,
    /// The graduation ceremony (slice 3): the cycle's summary,
    /// then the farewell at the great tree. Steps advance on taps.
    Graduation,
    /// The graduates record: every past partner's carved line.
    Graduates,
    /// A random event (slice 4): the scene and its choices, then
    /// the result of the picked choice. The week flow waits. A
    /// supporter's bond event (slice 5) shares the panel.
    Event,
    /// The month's meal choice (slice 5): three meals, picked
    /// before the month's first week can start.
    Meal,
    /// The skill panel (slice 5): the seven skills and their SP
    /// prices; buying learns at once. Stands alone like the shop.
    Skills,
    /// The tournament hall (slice 6): the cup and the exam as
    /// large entry cards, reached from the tab bar. Backing out
    /// is free, exactly as the home row's buttons were.
    Tourney,
    /// The status view (slice 6): the full stat / care panel
    /// that used to wall the home screen, behind the header tap
    /// and the record screen. Stands alone like the shop.
    Status,
    /// The training camp (slice 8): select, departure, stay
    /// and return phases in one standalone panel flow.
    Camp,
}

/// The camp panel's phase (slice 8).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum CampPhase {
    Select,
    Departure,
    Stay,
    Return,
}

/// Preset names the meeting scene cycles through (free-text entry has
/// no kit API; the default is prefilled, one tap changes it).
const NAMES: [&str; 8] = [
    "モコ", "ポチ", "チビ", "モリ", "ソラ", "ルナ", "ハナ", "ユキ",
];
pub const DEFAULT_NAME: &str = NAMES[0];

/// The shop panel's feedback line: what the last tap did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ShopNote {
    Bought(ShopItem),
    Denied(BuyError),
}

/// The skill panel's feedback line (slice 5): what the last tap did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SkillsNote {
    Bought(Skill),
    Denied,
}

/// Seconds each action's animation plays before the week applies.
fn act_secs(action: Action) -> f32 {
    match action {
        Action::Marathon => 2.6,
        Action::Sparring => 2.3,
        Action::Magic => 2.1,
        Action::Meditate => 2.0,
        Action::Rest => 1.8,
    }
}

/// The pet clip an action performs.
fn act_clip(action: Action) -> &'static str {
    match action {
        Action::Marathon => "run",
        Action::Sparring | Action::Magic => "attack",
        _ => "idle",
    }
}

/// Battle entrance length in seconds at x1 (slice 7): the
/// fighters run in from the clearing's edges before the first
/// step. Scaled by the playback speed like the step clock.
const BATTLE_INTRO_SECS: f32 = 0.9;
/// The hit-stop beat after a landed hit, in seconds at x1
/// (slice 7).
const HITSTOP_SECS: f32 = 0.12;
/// How long a skill / cast effect ring flashes (slice 7).
const FX_SECS: f32 = 0.5;
/// The farewell walk's length in seconds (slice 7): the
/// partner crosses the clearing to the great tree, then the
/// glow fires.
const FAREWELL_WALK_SECS: f32 = 2.4;

/// Particle kind slots in [`tamer_fx_spec`] (slice 9): the
/// shared `game_core::fx` pool's vocabulary for this kit.
const FX_SPARK: usize = 0;
const FX_BLAST: usize = 1;
const FX_CAST: usize = 2;
const FX_HEAL: usize = 3;
const FX_KO: usize = 4;
const FX_EVO: usize = 5;
const FX_GLOW: usize = 6;

/// One untextured fx kind (slice 9): a soft disc in a fixed
/// colour, sized and faded across the thirds of its life.
fn fx_kind(
    name: &str,
    color: [u8; 3],
    sizes: [f32; 3],
    alphas: [u8; 3],
    drag: f32,
    gravity: f32,
) -> KindSpec {
    KindSpec {
        name: name.into(),
        drag,
        gravity,
        color,
        sizes,
        alphas,
        ..KindSpec::default()
    }
}

/// The kit's particle set (slice 9): untextured soft discs in
/// the festival's own colours — the prop rings' language, with
/// motion. Purely visual: the pool runs on its own seeded RNG
/// and nothing in the sim ever reads it, so the dice streams
/// the tests pin stay exactly as they were.
fn tamer_fx_spec() -> FxSpec {
    FxSpec {
        atlases: Vec::new(),
        kinds: vec![
            // A landed hit: warm sparks that fall and bounce.
            fx_kind(
                "spark",
                [255, 226, 160],
                [0.15, 0.11, 0.06],
                [255, 220, 110],
                2.4,
                9.0,
            ),
            // A technique's hit: the same sparks, bigger and
            // hotter — a chosen move is a bigger moment.
            fx_kind(
                "blast",
                [255, 176, 92],
                [0.32, 0.24, 0.13],
                [255, 230, 130],
                2.8,
                6.0,
            ),
            // A cast: violet motes that hang in the air.
            fx_kind(
                "cast",
                [198, 164, 255],
                [0.21, 0.17, 0.10],
                [240, 200, 105],
                1.8,
                2.5,
            ),
            // A heal: green sparkles rising off the mended
            // fighter (negative gravity floats them up).
            fx_kind(
                "heal",
                [164, 255, 192],
                [0.13, 0.11, 0.07],
                [235, 210, 95],
                1.1,
                -2.6,
            ),
            // The KO: a gold burst over the fallen fighter.
            fx_kind(
                "ko",
                [255, 205, 92],
                [0.36, 0.27, 0.15],
                [255, 235, 145],
                2.0,
                7.5,
            ),
            // The evolution celebration: violet motes rising
            // around the pet while the panel waits.
            fx_kind(
                "evo",
                [219, 182, 255],
                [0.16, 0.14, 0.09],
                [235, 215, 115],
                1.0,
                -1.9,
            ),
            // Soft celebration glow: the farewell at the great
            // tree, a tournament won, a buff's shimmer.
            fx_kind(
                "glow",
                [255, 233, 178],
                [0.19, 0.16, 0.10],
                [220, 190, 85],
                0.9,
                -1.3,
            ),
        ],
        cap: [64, 160, 320],
    }
}

#[derive(Debug)]
pub struct CreatureTamer {
    spec: CreatureTamerSpec,
    core: Core,
    flow: GameFlow,
    doc: WorldDoc,
    creature: Option<Creature>,
    mode: Mode,
    mixer: AnimMixer,
    /// Seconds on the kit clock (title and play share it).
    t: f32,
    /// The action animating now, and the time left of its animation.
    pending: Option<Action>,
    act_t: f32,
    act_len: f32,
    /// The last applied outcome (the toast reads it) and its timer.
    last: Option<Outcome>,
    toast_t: f32,
    /// Gains of the block the summary panel shows.
    block: Option<Stats>,
    /// A summary waits behind the evolution panel (weeks 8 and 24
    /// close a block on the same week they evolve).
    summary_after_evo: bool,
    /// Evolution flash timer (also drives the scale pop).
    flash: f32,
    /// Great-success celebration timer (1 -> 0 over ~0.85 s): drives
    /// the pet's scale pulse and the gold ring under it.
    great_pop: f32,
    /// The tournament kind the tactics panel is offering.
    tourney_pick: Option<TourneyKind>,
    /// The tournament kind the current battle belongs to.
    battle_kind: Option<TourneyKind>,
    /// The live tournament bracket (slice 2.6), from entry until
    /// the result panel closes.
    bracket: Option<Bracket>,
    /// The tactic picked on the entry panel, spent on the first
    /// match once the bracket panel lets it through.
    pending_tactic: Option<Tactic>,
    /// The round the creature fell in, for the result panel (the
    /// champion's is the final round instead).
    out_round: Option<usize>,
    /// The generated opponent for the current battle.
    foe: Option<Foe>,
    /// The battle being played back (rules in game_core::raising).
    battle: Option<Battle>,
    /// The foe's animation mixer (the pet uses `mixer`).
    foe_mixer: AnimMixer,
    /// Seconds until the battle's next step.
    battle_t: f32,
    /// Seconds between the battle's end and the result panel.
    result_t: f32,
    /// The last battle events (the log strip reads these).
    log: Vec<BattleEvent>,
    /// Clip timers: while > 0 the side plays its attack / hit clip
    /// and lunges; at 0 it fades back to idle (unless it was KO'd).
    pet_clip_t: f32,
    foe_clip_t: f32,
    pet_lunge_t: f32,
    foe_lunge_t: f32,
    /// KO fade timer (the loser shrinks away over the result panel).
    ko_t: f32,
    /// The cheer ring flash timer.
    cheer_t: f32,
    /// What entering the tournament week did (result panel notes).
    tourney_week: Option<TourneyWeek>,
    /// What the settled battle paid (the result panel reads it).
    battle_result: Option<TourneyResult>,
    battle_won: bool,
    /// Panels chained behind the result panel.
    evo_after_battle: bool,
    summary_after_battle: bool,
    /// The shop panel's last purchase feedback.
    shop_note: Option<ShopNote>,
    /// The graduation ceremony's step (slice 3): 0 the summary,
    /// 1 the farewell. The tap on the farewell hands the creature
    /// over to `legacy` and reopens the meeting.
    grad_step: u8,
    /// The event panel's phase (slice 4): false while the choices
    /// are offered, true once one is picked and its result shows.
    event_done: bool,
    /// Which choice the event panel's result phase shows.
    event_choice: usize,
    /// The skill the picked event choice taught, if any.
    event_learned: Option<Skill>,
    /// An evolution waits behind the event panel (slice 4).
    evo_after_event: bool,
    /// The battle playback speed (slice 4): 1 or 2. Presentation
    /// only — the sim's steps and dice are untouched by it.
    battle_speed: u8,
    /// The supporters' animation mixers (slice 5), one per
    /// supporter in the spec's table: they idle in the clearing,
    /// and cheer while a training they stand on plays out.
    supporter_mixers: Vec<AnimMixer>,
    /// The festival crowd's mixers (slice 7), one per villager
    /// in the spec's audience table: they idle around the
    /// arena and burst into cheering or clapping on the big
    /// moments, driven by `crowd_t`.
    audience_mixers: Vec<AnimMixer>,
    /// The crowd's burst timer (slice 7): while > 0 the
    /// supporters and villagers play `crowd_clip`; at 0 they
    /// settle back to idle. Presentation only.
    crowd_t: f32,
    crowd_clip: &'static str,
    /// The battle entrance (slice 7): seconds left of the
    /// fighters running in from the clearing's edges to their
    /// marks. The sim does not step until it ends.
    battle_intro_t: f32,
    /// The hit-stop beat (slice 7): a breath the playback
    /// clock holds after a landed hit. Presentation only —
    /// the sim's steps and dice never see it.
    hitstop_t: f32,
    /// The skill / cast effect (slice 7): a coloured ring
    /// flashing at one fighter's feet, and its timer.
    fx_t: f32,
    fx_color: [u32; 3],
    fx_side: Side,
    /// The shared particle pool (slice 9, `game_core::fx`):
    /// bursts ride the same battle events and ceremony beats
    /// the prop rings flash on. Presentation only — the pool
    /// keeps its own seeded RNG, disjoint from every dice
    /// stream the tests pin, and no sim code reads it.
    fx_pool: FxPool,
    /// The evolution celebration's mote timer (slice 9):
    /// while the evolution panel waits for its tap, a fresh
    /// wisp of evo motes rises around the pet every beat.
    fx_evo_t: f32,
    /// The winner's celebration timer on the result screen
    /// (slice 7): one bounce and a gold ring while it runs.
    win_t: f32,
    /// The farewell walk (slice 7): seconds since the
    /// farewell step opened — the partner walks to the great
    /// tree over the first stretch, then the glow fires once
    /// (`farewell_glow`).
    farewell_t: f32,
    farewell_glow: bool,
    /// The free pat's feedback (slice 5): the line the home
    /// screen shows while `pet_t` runs, and its timer. The pat
    /// also plays the pet's walk clip in place.
    pet_note: Option<String>,
    pet_t: f32,
    /// The meal panel's refusal note (slice 5): the paid meal
    /// the purse could not afford.
    meal_note: Option<Meal>,
    /// The skill panel's last purchase feedback (slice 5).
    skills_note: Option<SkillsNote>,
    /// The scenario target the live tournament can achieve
    /// (slice 5): captured at entry, settled at the result.
    battle_target: Option<usize>,
    /// The camp panel's phase and pace (slice 8).
    camp_phase: CampPhase,
    camp_t: f32,
    /// The finished camp's report, while its return panel is up.
    camp_report: Option<CampReport>,
    /// Why the last camp start was refused, on the select panel.
    camp_error: Option<CampError>,
    /// The camp event is the event panel's current business
    /// (its pool and pending slot differ from the weekly one).
    camp_event_active: bool,
    /// The camp ended in an evolution: show the flash after
    /// the return panel closes.
    camp_evo_pending: bool,
    /// The partner that just graduated, held from the farewell
    /// until the new name is decided: the newborn is its
    /// reincarnation (see `raising::Creature::reincarnate`).
    legacy: Option<Creature>,
    name_idx: usize,
    best_total: u32,
    lang_ja: bool,
    size: Cell<(f32, f32)>,
}

impl CreatureTamer {
    pub fn new(spec: CreatureTamerSpec) -> Self {
        let mut flow = GameFlow::new(spec.id.clone());
        flow.title = spec.title.clone();
        flow.tagline = "Raise · Evolve · Protect the forest".into();
        let mut mixer = AnimMixer::new();
        mixer.play("idle");
        let mut foe_mixer = AnimMixer::new();
        foe_mixer.play("idle");
        let supporter_mixers = spec
            .supporters
            .iter()
            .map(|_| {
                let mut m = AnimMixer::new();
                m.play("idle");
                m
            })
            .collect();
        let audience_mixers = spec
            .audience
            .iter()
            .map(|_| {
                let mut m = AnimMixer::new();
                m.play("idle");
                m
            })
            .collect();
        let mut g = Self {
            spec,
            core: Core::default(),
            flow,
            doc: WorldDoc::default(),
            creature: None,
            mode: Mode::Meeting,
            mixer,
            t: 0.0,
            pending: None,
            act_t: 0.0,
            act_len: 0.0,
            last: None,
            toast_t: 0.0,
            block: None,
            summary_after_evo: false,
            flash: 0.0,
            great_pop: 0.0,
            tourney_pick: None,
            battle_kind: None,
            bracket: None,
            pending_tactic: None,
            out_round: None,
            foe: None,
            battle: None,
            foe_mixer,
            battle_t: 0.0,
            result_t: 0.0,
            log: Vec::new(),
            pet_clip_t: 0.0,
            foe_clip_t: 0.0,
            pet_lunge_t: 0.0,
            foe_lunge_t: 0.0,
            ko_t: 0.0,
            cheer_t: 0.0,
            tourney_week: None,
            battle_result: None,
            battle_won: false,
            evo_after_battle: false,
            summary_after_battle: false,
            shop_note: None,
            grad_step: 0,
            event_done: false,
            event_choice: 0,
            event_learned: None,
            evo_after_event: false,
            battle_speed: 1,
            supporter_mixers,
            audience_mixers,
            crowd_t: 0.0,
            crowd_clip: "cheering",
            battle_intro_t: 0.0,
            hitstop_t: 0.0,
            fx_t: 0.0,
            fx_color: [255, 255, 255],
            fx_side: Side::Player,
            fx_pool: FxPool::new(tamer_fx_spec(), 0x7a9e_5001),
            fx_evo_t: 0.0,
            win_t: 0.0,
            farewell_t: 0.0,
            farewell_glow: false,
            pet_note: None,
            pet_t: 0.0,
            meal_note: None,
            skills_note: None,
            battle_target: None,
            camp_phase: CampPhase::Select,
            camp_t: 0.0,
            camp_report: None,
            camp_error: None,
            camp_event_active: false,
            camp_evo_pending: false,
            legacy: None,
            name_idx: 0,
            best_total: 0,
            lang_ja: false,
            size: Cell::new((390.0, 844.0)),
        };
        g.core.stats.alive = true;
        g.build_doc();
        g
    }

    pub fn from_json(json: &str) -> Result<Self, String> {
        let value: Value =
            serde_json::from_str(json).map_err(|e| format!("creature_tamer dump: {e}"))?;
        let spec = match value.get("game") {
            Some(g) => CreatureTamerSpec::from_value(g)?,
            None => CreatureTamerSpec::default(),
        };
        let mut g = Self::new(spec);
        if let Some(best) = value.get("best").and_then(|v| v.as_u64()) {
            g.flow.best_score = best as u32;
        }
        // The kept save, handed in as `world.save` by a page with
        // `page.save`. A corrupt blob just starts a fresh meeting.
        if let Some(save) = value.get("save") {
            if let Ok(parsed) = serde_json::from_value::<Save>(save.clone()) {
                if parsed.v == 1 {
                    g.best_total = parsed.best_total;
                    g.creature = Some(parsed.creature);
                    // A save from before slice 2.5 carries no
                    // nature: resolve the value it was born with,
                    // derived from its name.
                    let bal = g.spec.raising.clone();
                    let supporters = g.spec.supporters.clone();
                    let targets = g.spec.targets.clone();
                    if let Some(c) = g.creature.as_mut() {
                        c.settle_nature(&bal);
                        // Slice 5 settling: the bond and target
                        // tables grow to the spec's shape (a
                        // target whose week passed unachieved is
                        // marked missed — a reload mid-bracket
                        // already forfeits the tournament).
                        c.settle_supporters(supporters.len());
                        c.settle_targets(&targets);
                    }
                    g.mode = Mode::Home;
                    // A save taken mid-event (slice 4) reopens
                    // its panel: the pending event rides on the
                    // creature, so nothing about it is lost. A
                    // pending bond event (slice 5) rides the
                    // same way.
                    if g.creature
                        .as_ref()
                        .is_some_and(|c| c.pending_camp_event.is_some())
                    {
                        // A save taken at the camp event (slice
                        // 8) reopens it, in the camp's pool.
                        g.mode = Mode::Event;
                        g.event_done = false;
                        g.camp_event_active = true;
                    } else if g.creature.as_ref().is_some_and(|c| c.camp.is_some()) {
                        // A save taken mid-camp resumes the stay.
                        g.mode = Mode::Camp;
                        g.camp_phase = CampPhase::Stay;
                    } else if g
                        .creature
                        .as_ref()
                        .is_some_and(|c| c.pending_event.is_some() || c.pending_bond.is_some())
                    {
                        g.mode = Mode::Event;
                        g.event_done = false;
                    } else if g.creature.as_ref().is_some_and(|c| c.pending_meal) {
                        // A save taken at a block boundary (slice
                        // 5) reopens the month's meal choice.
                        g.mode = Mode::Meal;
                    }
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

    // ---- the meeting

    /// The name currently offered on the meeting card.
    pub fn offered_name(&self) -> &'static str {
        NAMES[self.name_idx % NAMES.len()]
    }

    fn cycle_name(&mut self) {
        self.name_idx = (self.name_idx + 1) % NAMES.len();
    }

    /// Decide the offered name: the creature joins, the home screen
    /// opens, and the first training is one tap away. After a
    /// graduation the meeting is a rebirth: the newborn is the
    /// graduated partner's reincarnation and inherits from it.
    /// Either way the generation opens with the month's meal
    /// choice (slice 5) before the first week can start.
    fn decide_name(&mut self) {
        if self.creature.is_none() {
            let name = self.offered_name().to_string();
            self.creature = Some(match self.legacy.take() {
                Some(old) => old.reincarnate(name, &self.spec.raising),
                None => Creature::new_baby(name, &self.spec.raising),
            });
            if let Some(c) = self.creature.as_mut() {
                c.settle_supporters(self.spec.supporters.len());
                c.settle_targets(&self.spec.targets);
            }
        }
        self.mode = if self.creature.as_ref().is_some_and(|c| c.pending_meal) {
            Mode::Meal
        } else {
            Mode::Home
        };
        self.build_doc();
    }

    // ---- the month's meal (slice 5)

    /// Pick one of the month's three meals: the choice applies
    /// at once and the home screen opens. A meal the purse
    /// cannot afford is refused with a note — the free basic
    /// meal always remains, so the month can always start.
    pub fn choose_meal(&mut self, meal: Meal) {
        if self.mode != Mode::Meal {
            return;
        }
        let Some(creature) = self.creature.as_mut() else {
            return;
        };
        match creature.choose_meal(meal, &self.spec.raising) {
            Ok(_) => {
                self.meal_note = None;
                self.mode = Mode::Home;
            }
            Err(_) => {
                self.meal_note = Some(meal);
            }
        }
        self.build_doc();
    }

    // ---- the training camp (slice 8)

    /// Open the camp panel (home, at a block boundary): pick
    /// the stay's one focus training.
    pub fn open_camp(&mut self) {
        if self.mode != Mode::Home {
            return;
        }
        let Some(c) = &self.creature else { return };
        if c.camp.is_some() || c.week % 4 != 0 {
            return;
        }
        self.camp_phase = CampPhase::Select;
        self.camp_error = None;
        self.camp_report = None;
        self.mode = Mode::Camp;
        self.build_doc();
    }

    /// Commit to the camp on one focus training: the fee is
    /// charged by the part; a refusal stays on the panel with
    /// its reason.
    pub fn start_camp(&mut self, focus: Action) {
        if self.mode != Mode::Camp || self.camp_phase != CampPhase::Select {
            return;
        }
        let bal = self.spec.raising.clone();
        let Some(c) = self.creature.as_mut() else {
            return;
        };
        match c.start_camp(focus, &bal) {
            Ok(()) => {
                self.camp_error = None;
                self.camp_phase = CampPhase::Departure;
                self.crowd_burst("cheering", 0.9);
            }
            Err(e) => self.camp_error = Some(e),
        }
        self.build_doc();
    }

    /// Leave for the forest: the stay begins.
    fn camp_depart(&mut self) {
        if self.mode != Mode::Camp || self.camp_phase != CampPhase::Departure {
            return;
        }
        self.camp_phase = CampPhase::Stay;
        self.camp_t = 0.6;
        if let Some(c) = &self.creature {
            if let Some(camp) = &c.camp {
                self.mixer.cross_fade_to(act_clip(camp.focus), 0.15);
            }
        }
        self.build_doc();
    }

    /// One week of the stay, on the camp clock.
    fn camp_step(&mut self) {
        let bal = self.spec.raising.clone();
        let supporters = self.spec.supporters.clone();
        let targets = self.spec.targets.clone();
        let camp_events = self.spec.camp_events.clone();
        let Some(c) = self.creature.as_mut() else {
            return;
        };
        let Some(outcome) = c.camp_week(&supporters, &bal) else {
            return;
        };
        self.best_total = self.best_total.max(c.total().max(0) as u32);
        // Targets whose weeks pass during the stay settle the
        // usual way — the camp does not shield them.
        c.settle_targets(&targets);
        let weeks_done = c.camp.as_ref().map(|camp| camp.weeks_done).unwrap_or(0);
        if outcome.great {
            self.great_pop = 1.0;
        }
        if weeks_done >= 4 {
            let report = c.finish_camp(&bal).expect("a full stay settles");
            self.camp_evo_pending = report.evolved.is_some();
            self.camp_report = Some(report);
            self.camp_phase = CampPhase::Return;
            self.crowd_burst("cheering", 1.2);
            self.mixer.cross_fade_to("idle", 0.2);
        } else if c.maybe_camp_event(&camp_events).is_some() {
            self.camp_event_active = true;
            self.event_done = false;
            self.event_learned = None;
            self.mode = Mode::Event;
        }
        self.build_doc();
    }

    /// Close the return panel: the camp's evolution flash
    /// first if it evolved, then the month's meal at the block
    /// boundary, exactly as a normal block ends — unless the
    /// cycle itself is over.
    fn close_camp_return(&mut self) {
        self.camp_report = None;
        let Some(c) = &self.creature else { return };
        if c.graduation_due() {
            self.begin_graduation();
        } else if self.camp_evo_pending {
            // The flag stays up: the evolution panel's close
            // hands over to the meal choice (see close_panel).
            self.mode = Mode::Evolution;
            self.flash = 1.4;
            self.mixer.cross_fade_to("idle", 0.2);
        } else if c.pending_meal {
            self.mode = Mode::Meal;
        } else {
            self.mode = Mode::Home;
        }
        self.build_doc();
    }

    /// Why a camp start was refused, for the select panel.
    fn camp_error_line(&self) -> String {
        match self.camp_error {
            Some(CampError::InsufficientFunds) => self
                .tr("Not enough money for the camp.", "お金が たりない")
                .to_string(),
            Some(CampError::CrossesGraduation) => self
                .tr(
                    "The camp would cross graduation.",
                    "卒業を またぐ 合宿は できない",
                )
                .to_string(),
            Some(CampError::NotBlockStart) => self
                .tr(
                    "Camps start at a block's first week.",
                    "合宿は 4週の はじめから",
                )
                .to_string(),
            Some(CampError::AlreadyAtCamp) => {
                self.tr("Already at camp.", "もう 合宿中だ").to_string()
            }
            Some(CampError::NotTraining) => self
                .tr("Pick a training to focus on.", "れんしゅうを えらんで")
                .to_string(),
            None => String::new(),
        }
    }

    // ---- the free pat (slice 5)

    /// Pat the partner (home screen only): the free interaction.
    /// No week passes — the pet plays its little walk in place,
    /// and the feedback line reports what the pat did (or that
    /// the week's pats are used up). A pat is also what answers
    /// the week's lonely call.
    pub fn pet(&mut self) {
        if self.mode != Mode::Home {
            return;
        }
        let (petted, answered) = {
            let Some(creature) = self.creature.as_mut() else {
                return;
            };
            let answered = creature.call == Some(Call::Lonely) && !creature.call_answered;
            (creature.pet(&self.spec.raising), answered)
        };
        if petted {
            self.pet_note = Some(if answered {
                self.tr(
                    "Petted! It answers the call.",
                    "なでた！ よびかけに こたえた",
                )
                .to_string()
            } else if self.lang_ja {
                format!("なでた！ なつき +{}", self.spec.raising.play_loyalty)
            } else {
                format!("Petted! Bond +{}", self.spec.raising.play_loyalty)
            });
            self.pet_t = 1.6;
            self.mixer.cross_fade_to("walk", 0.12);
        } else {
            self.pet_note = Some(
                self.tr("Played plenty this week.", "今週は もう たくさん あそんだ")
                    .to_string(),
            );
            self.pet_t = 1.6;
        }
        self.build_doc();
    }

    // ---- the tab bar's screens (slice 6)

    /// The main screens the bottom tab bar lives on: the home
    /// screen and the five tab destinations. Tab switches are
    /// pure navigation — they never spend a week or touch the
    /// dice — so the openers below accept any of them as the
    /// screen they are called from.
    fn at_main_screen(&self) -> bool {
        matches!(
            self.mode,
            Mode::Home | Mode::Tourney | Mode::Shop | Mode::Skills | Mode::Graduates | Mode::Status
        )
    }

    /// Follow a tab: home, the tournament hall, the shop, the
    /// skill panel, or the record (the graduates card, which
    /// also carries the way into the status view).
    fn go_tab(&mut self, tab: Tab) {
        if !self.at_main_screen() {
            return;
        }
        match tab {
            Tab::Home => self.mode = Mode::Home,
            Tab::Tourney => self.mode = Mode::Tourney,
            Tab::Shop => self.open_shop(),
            Tab::Skills => self.open_skills(),
            Tab::Record => self.open_graduates(),
        }
    }

    /// Whether the tab bar shows on the current screen (slice
    /// 6): the main screens carry it, except when a standalone
    /// panel's card runs into its band (a full record on the
    /// smallest phone) — then the card's own close button
    /// remains the way back, and the band takes no taps either.
    fn tabs_shown(&self, w: f32, h: f32) -> bool {
        if !self.at_main_screen() {
            return false;
        }
        let s = hud_scale(w, h);
        let card_bottom = match self.mode {
            Mode::Shop => {
                let (card, _, _) = shop_rects(w, h);
                card[1] + card[3]
            }
            Mode::Skills => {
                let (card, _, _) = skills_rects(
                    w,
                    h,
                    self.creature
                        .as_ref()
                        .map(|c| c.techniques.len())
                        .unwrap_or(0),
                );
                card[1] + card[3]
            }
            Mode::Graduates => {
                let (shown, overflow) = match &self.creature {
                    Some(c) => (
                        c.graduates.len().clamp(1, GRADUATES_SHOWN),
                        c.graduates.len() > GRADUATES_SHOWN,
                    ),
                    None => (1, false),
                };
                let (card, _) = graduates_rects(w, h, shown, overflow);
                card[1] + card[3]
            }
            _ => 0.0,
        };
        card_bottom <= h - TAB_H * s + 1.0
    }

    /// Open the status view (the header tap on the home screen,
    /// or the record card's button).
    pub fn open_status(&mut self) {
        if matches!(self.mode, Mode::Home | Mode::Graduates) {
            self.mode = Mode::Status;
        }
    }

    fn close_status(&mut self) {
        if self.mode == Mode::Status {
            self.mode = Mode::Home;
        }
    }

    // ---- the skill panel (slice 5)

    /// Open the skill panel (a main screen: the home grid's
    /// button until slice 5, the tab bar since slice 6).
    pub fn open_skills(&mut self) {
        if self.at_main_screen() {
            self.skills_note = None;
            self.mode = Mode::Skills;
        }
    }

    fn close_skills(&mut self) {
        if self.mode == Mode::Skills {
            self.mode = Mode::Home;
        }
    }

    /// Buy one skill with SP (skill panel only): learning is
    /// instant; an unaffordable tap only leaves a note.
    pub fn learn_skill(&mut self, skill: Skill) {
        if self.mode != Mode::Skills {
            return;
        }
        let Some(creature) = self.creature.as_mut() else {
            return;
        };
        self.skills_note = Some(match creature.learn_skill(skill, &self.spec.raising) {
            Ok(_) => SkillsNote::Bought(skill),
            Err(_) => SkillsNote::Denied,
        });
    }

    // ---- actions

    /// Start an action's animation (home screen only). The week
    /// applies when the animation ends.
    pub fn start_action(&mut self, action: Action) {
        if self.mode != Mode::Home || self.creature.is_none() {
            return;
        }
        // Spending the week settles the target schedule first
        // (slice 5): a target whose week passed unachieved is
        // marked missed before the new week begins.
        if let Some(c) = self.creature.as_mut() {
            c.settle_targets(&self.spec.targets);
        }
        self.pet_note = None;
        self.pending = Some(action);
        self.act_len = act_secs(action);
        self.act_t = self.act_len;
        self.mode = Mode::Acting;
        self.mixer.cross_fade_to(act_clip(action), 0.15);
        // The supporters standing on this training cheer it on
        // (slice 5); the rest keep idling.
        if action.is_training() {
            let present = self
                .creature
                .as_ref()
                .map(|c| c.supporters_present(action, &self.spec.supporters))
                .unwrap_or_default();
            for (i, m) in self.supporter_mixers.iter_mut().enumerate() {
                if present.contains(&i) {
                    m.cross_fade_to("cheering", 0.2);
                }
            }
        }
        self.build_doc();
    }

    /// The animation ended: the week applies.
    fn apply_pending(&mut self) {
        let Some(action) = self.pending.take() else {
            self.mode = Mode::Home;
            return;
        };
        let Some(creature) = self.creature.as_mut() else {
            self.mode = Mode::Home;
            return;
        };
        let outcome = creature.apply(action, &self.spec.supporters, &self.spec.raising);
        // The week just turned (slice 6.1): a scenario target
        // whose week this was and went unentered is marked
        // missed now, at the moment it slips — not whenever
        // the next settle happens to run — so the summary
        // opening behind this week already reads settled state.
        creature.settle_targets(&self.spec.targets);
        self.best_total = self.best_total.max(creature.total().max(0) as u32);
        if outcome.great {
            self.great_pop = 1.0;
        }
        self.pet_note = None;
        // The supporters settle back to their idle.
        for m in self.supporter_mixers.iter_mut() {
            m.cross_fade_to("idle", 0.3);
        }
        let summary = creature.summary_due();
        if summary {
            self.block = Some(creature.take_block_gains());
        }
        self.toast_t = 2.8;
        // Events (slice 4 + 5): a supporter's bond event queued
        // by the training takes the panel first; otherwise the
        // random event rolls on the creature's dice as the week
        // applies. The graduation pre-empts them all; otherwise
        // the event panel opens ahead of the evolution and
        // summary panels, which queue behind it.
        let bond = creature.pending_bond.is_some();
        let event = if bond {
            None
        } else {
            creature.maybe_event(&self.spec.events, &self.spec.raising)
        };
        // Graduation (slice 3) pre-empts the evolution and summary
        // panels: the week that closes the cycle ends the raising
        // itself, and the ceremony carries its own summary. The
        // block gains are dropped with it — the new generation
        // starts its own blocks.
        if creature.graduation_due() {
            self.block = None;
            self.summary_after_evo = false;
            self.begin_graduation();
        } else if bond || event.is_some() {
            self.event_done = false;
            self.event_choice = 0;
            self.event_learned = None;
            self.evo_after_event = outcome.evolved.is_some();
            self.summary_after_evo = summary;
            self.mode = Mode::Event;
            self.mixer.cross_fade_to("idle", 0.25);
        } else if outcome.evolved.is_some() {
            self.mode = Mode::Evolution;
            self.summary_after_evo = summary;
            self.flash = 1.4;
            self.mixer.cross_fade_to("idle", 0.2);
        } else if summary {
            self.mode = Mode::Summary;
            self.mixer.cross_fade_to("idle", 0.25);
        } else {
            self.mode = Mode::Home;
            self.mixer.cross_fade_to("idle", 0.25);
        }
        self.last = Some(outcome);
        self.build_doc();
    }

    // ---- events (slice 4) and bond events (slice 5)

    /// The event waiting on the panel, if any: a supporter's
    /// bond event takes the panel over a random one (the two
    /// never pend at once, but the bond is checked first).
    fn current_event(&self) -> Option<&EventDef> {
        let c = self.creature.as_ref()?;
        if let Some(idx) = c.pending_camp_event {
            return self.spec.camp_events.get(idx);
        }
        if let Some(idx) = c.pending_bond {
            return self.spec.bond_events.get(idx);
        }
        self.spec.events.get(c.pending_event?)
    }

    /// Pick one of the pending event's choices: the outcome
    /// applies at once and the panel turns to its result line.
    pub fn choose_event(&mut self, choice: usize) {
        if self.mode != Mode::Event || self.event_done {
            return;
        }
        let Some(creature) = self.creature.as_mut() else {
            return;
        };
        self.event_choice = choice;
        self.event_learned = if creature.pending_camp_event.is_some() {
            creature.apply_camp_event_choice(choice, &self.spec.camp_events)
        } else if creature.pending_bond.is_some() {
            creature.apply_bond_choice(choice, &self.spec.bond_events)
        } else {
            creature.apply_event_choice(choice, &self.spec.events, &self.spec.raising)
        };
        self.event_done = true;
        self.build_doc();
    }

    /// Close the event's result: the panels the week queued
    /// behind it (evolution, then the block summary) open in
    /// their turn, or the home screen returns.
    fn close_event(&mut self) {
        if self.mode != Mode::Event || !self.event_done {
            return;
        }
        if self.camp_event_active {
            // Back to the stay (slice 8): the camp clock
            // resumes where the event paused it.
            self.camp_event_active = false;
            self.mode = Mode::Camp;
            self.camp_phase = CampPhase::Stay;
            self.camp_t = 0.8;
            self.build_doc();
            return;
        }
        if self.evo_after_event {
            self.evo_after_event = false;
            self.mode = Mode::Evolution;
            self.flash = 1.4;
            self.mixer.cross_fade_to("idle", 0.2);
        } else if self.summary_after_evo && self.block.is_some() {
            self.summary_after_evo = false;
            self.mode = Mode::Summary;
        } else {
            self.summary_after_evo = false;
            self.mode = Mode::Home;
        }
        self.build_doc();
    }

    /// The tap that closes the evolution or summary panel. A
    /// closed summary hands over to the month's meal choice
    /// (slice 5) before the home screen returns.
    fn close_panel(&mut self) {
        match self.mode {
            Mode::Evolution => {
                if self.camp_evo_pending {
                    // A camp evolution (slice 8): its summary
                    // was the return panel, so the month's meal
                    // choice follows directly.
                    self.camp_evo_pending = false;
                    self.mode = if self.creature.as_ref().is_some_and(|c| c.pending_meal) {
                        Mode::Meal
                    } else {
                        Mode::Home
                    };
                } else if self.summary_after_evo && self.block.is_some() {
                    self.mode = Mode::Summary;
                } else {
                    self.mode = Mode::Home;
                }
                self.summary_after_evo = false;
            }
            Mode::Summary => {
                self.block = None;
                self.mode = if self.creature.as_ref().is_some_and(|c| c.pending_meal) {
                    Mode::Meal
                } else {
                    Mode::Home
                };
            }
            _ => {}
        }
    }

    // ---- graduation (slice 3)

    /// The ceremony opens on its summary step. Called when the
    /// cycle-closing week resolves, from either the action path
    /// or the tournament result path — exactly once per cycle,
    /// because the farewell replaces the creature.
    fn begin_graduation(&mut self) {
        self.grad_step = 0;
        self.mode = Mode::Graduation;
        self.farewell_t = 0.0;
        self.farewell_glow = false;
        self.mixer.cross_fade_to("idle", 0.25);
    }

    /// A tap on the ceremony: the summary gives way to the
    /// farewell — the partner walks to the great tree while
    /// the village gathers and the priest prays, and the glow
    /// fires as it arrives (slice 7) — and the farewell hands
    /// the partner over: it becomes the legacy the next
    /// meeting's newborn reincarnates from, and the meeting
    /// scene reopens by the great tree. A tap during the walk
    /// simply hands over early.
    fn advance_graduation(&mut self) {
        if self.mode != Mode::Graduation {
            return;
        }
        if self.grad_step == 0 {
            self.grad_step = 1;
            self.farewell_t = 0.0;
            self.farewell_glow = false;
            self.flash = 0.0;
            self.mixer.cross_fade_to("walk", 0.15);
            // The priest steps forward for the rite (slice 7):
            // her spot is set in `build_doc`; her clip is the
            // prayer the FK cast carries.
            if let Some(m) = self.supporter_mixers.get_mut(1) {
                m.cross_fade_to("praying", 0.3);
            }
        } else {
            self.legacy = self.creature.take();
            self.name_idx = 0;
            self.mode = Mode::Meeting;
            // The gathering disperses (slice 7).
            for m in self.supporter_mixers.iter_mut() {
                m.cross_fade_to("idle", 0.3);
            }
        }
        self.build_doc();
    }

    /// Open the graduates record (a main screen: the home row's
    /// button until slice 5, the record tab since slice 6).
    pub fn open_graduates(&mut self) {
        if self.at_main_screen() {
            self.mode = Mode::Graduates;
        }
    }

    fn close_graduates(&mut self) {
        if self.mode == Mode::Graduates {
            self.mode = Mode::Home;
        }
    }

    // ---- tournaments

    /// Open the tournament entry panel (the home screen or the
    /// tournament hall). The official examination only opens in
    /// a season's final week; the festival only opens in its
    /// target week (slice 5). Backing out is free: the week is
    /// spent only when a tactic is picked and the battle starts.
    pub fn open_tactics(&mut self, kind: TourneyKind) {
        if !matches!(self.mode, Mode::Home | Mode::Tourney) || self.creature.is_none() {
            return;
        }
        let c = self.creature.as_ref().unwrap();
        if kind == TourneyKind::Official && !c.official_available() {
            return;
        }
        if kind == TourneyKind::Festival
            && !matches!(
                c.target_at(&self.spec.targets),
                Some(idx) if self.spec.targets[idx].kind == TargetKind::Festival
            )
        {
            return;
        }
        self.tourney_pick = Some(kind);
        self.mode = Mode::Tactics;
    }

    /// Pick the entry tactic: the week is spent, the bracket is
    /// generated on the creature's dice, the matches the creature
    /// is not in are simulated, and the bracket panel opens. The
    /// first match itself starts from the panel, with this tactic.
    pub fn start_battle(&mut self, tactic: Tactic) {
        if self.mode != Mode::Tactics || self.bracket.is_some() {
            return;
        }
        let Some(kind) = self.tourney_pick.take() else {
            return;
        };
        let Some(creature) = self.creature.as_mut() else {
            return;
        };
        // The scenario target this entry can achieve (slice 5):
        // the live target whose kind matches the tournament.
        creature.settle_targets(&self.spec.targets);
        self.battle_target = creature
            .target_at(&self.spec.targets)
            .filter(|&idx| self.spec.targets[idx].kind.tourney() == kind);
        let mut bracket = creature.make_bracket(kind, &self.spec.raising);
        let week = creature.begin_tournament(&self.spec.raising);
        bracket.sim_others(&mut creature.rng, &self.spec.raising);
        self.evo_after_battle = week.evolved.is_some();
        if creature.summary_due() {
            self.block = Some(creature.take_block_gains());
            self.summary_after_battle = true;
        } else {
            self.summary_after_battle = false;
        }
        self.best_total = self.best_total.max(creature.total().max(0) as u32);
        self.tourney_week = Some(week);
        self.battle_kind = Some(kind);
        self.battle_won = false;
        self.battle_result = None;
        self.out_round = None;
        self.pending_tactic = Some(tactic);
        self.foe = bracket
            .player_opponent()
            .map(|i| bracket.entrants()[i].foe.clone());
        self.bracket = Some(bracket);
        self.mode = Mode::Bracket;
        self.build_doc();
    }

    /// The bracket panel's button: with the entry tactic still in
    /// hand it starts the first match; between matches it opens
    /// the tactics panel for the next one (a fresh pick per match).
    pub fn bracket_continue(&mut self) {
        if self.mode != Mode::Bracket {
            return;
        }
        if let Some(tactic) = self.pending_tactic.take() {
            self.setup_battle(tactic);
        } else {
            self.mode = Mode::Tactics;
        }
    }

    /// A tactic pick on the per-match panel (the entry panel's
    /// picks go through [`CreatureTamer::start_battle`] instead).
    pub fn pick_tactic(&mut self, tactic: Tactic) {
        if self.mode != Mode::Tactics || self.bracket.is_none() {
            return;
        }
        self.setup_battle(tactic);
    }

    /// Start the player's next bracket match: a fresh battle off
    /// the creature's stats (HP and MP restore between matches),
    /// against the entrant the bracket says is waiting.
    fn setup_battle(&mut self, tactic: Tactic) {
        let Some(bracket) = &self.bracket else {
            return;
        };
        let Some(foe_idx) = bracket.player_opponent() else {
            return;
        };
        let foe = bracket.entrants()[foe_idx].foe.clone();
        let Some(creature) = self.creature.as_mut() else {
            return;
        };
        let battle = Battle::with_techniques(
            creature.stats,
            foe.stats,
            tactic,
            creature.care.loyalty,
            creature.nature_shown(&self.spec.raising),
            creature.rng,
            &creature.skills,
            &foe.skills,
            &creature.techniques,
            &foe.techniques,
            &self.spec.raising,
        );
        self.foe = Some(foe);
        self.battle = Some(battle);
        self.log = Vec::new();
        self.battle_t = 0.7 / self.battle_speed as f32;
        self.result_t = 0.0;
        self.ko_t = 0.0;
        self.pet_clip_t = 0.0;
        self.foe_clip_t = 0.0;
        self.pet_lunge_t = 0.0;
        self.foe_lunge_t = 0.0;
        self.cheer_t = 0.0;
        self.toast_t = 0.0;
        // The entrance (slice 7): both fighters run in from
        // the clearing's edges to their marks, and the crowd
        // starts quiet.
        self.battle_intro_t = BATTLE_INTRO_SECS;
        self.hitstop_t = 0.0;
        self.fx_t = 0.0;
        self.win_t = 0.0;
        self.crowd_t = 0.0;
        for m in self
            .supporter_mixers
            .iter_mut()
            .chain(self.audience_mixers.iter_mut())
        {
            m.cross_fade_to("idle", 0.1);
        }
        self.mode = Mode::Battle;
        self.mixer.cross_fade_to("run", 0.1);
        self.foe_mixer.cross_fade_to("run", 0.1);
        self.build_doc();
    }

    /// The battle ended: persist the dice back into the creature
    /// and record the match in the bracket. A win with matches
    /// left goes back to the bracket panel (the other results of
    /// the round settle first); taking the bracket — or falling
    /// out of it — settles the tournament and shows the result.
    fn finish_battle(&mut self) {
        let Some(battle) = &self.battle else { return };
        let won = battle.player_won();
        let rng = battle.rng_state();
        let Some(kind) = self.battle_kind else {
            return;
        };
        let Some(mut bracket) = self.bracket.take() else {
            return;
        };
        let settled = bracket.record_player(won);
        if !settled {
            let Some(creature) = self.creature.as_mut() else {
                return;
            };
            creature.rng = rng;
            bracket.sim_others(&mut creature.rng, &self.spec.raising);
            self.foe = bracket
                .player_opponent()
                .map(|i| bracket.entrants()[i].foe.clone());
            self.bracket = Some(bracket);
            self.battle = None;
            self.log = Vec::new();
            self.mode = Mode::Bracket;
            self.build_doc();
            return;
        }
        let champion = bracket.player_champion();
        self.out_round = bracket.player_out_round();
        let Some(creature) = self.creature.as_mut() else {
            return;
        };
        creature.rng = rng;
        // The scenario target settles with the tournament
        // (slice 5): taking the bracket in its week achieves it.
        if champion {
            if let Some(idx) = self.battle_target.take() {
                creature.achieve_target(idx);
            }
        } else {
            self.battle_target = None;
        }
        let result = creature.finish_tournament(kind, champion, &self.spec.raising);
        // The tournament week turned too (slice 6.1): settle
        // the target schedule at the moment — a target entered
        // and lost, or a different tournament spent in its
        // week, is missed from here on. (A won target was
        // achieved above, before this settle, and is untouched
        // by it.)
        creature.settle_targets(&self.spec.targets);
        if result.ranked_up.is_some() {
            self.flash = 1.4;
        }
        self.battle_won = champion;
        self.battle_result = Some(result);
        self.mode = Mode::Result;
        // The result staging (slice 7): the crowd answers the
        // outcome, and the winner takes a small celebration —
        // an excited scamper (the pet bodies carry no cheer
        // clip; the pat set the precedent of walk-in-place)
        // with a bounce and a gold ring in `build_doc`.
        self.win_t = 1.0;
        if champion {
            self.crowd_burst("cheering", 2.0);
            self.fx_burst_at(FX_GLOW, 18, Side::Player, [0.0, 0.0], 1.2, 1.9, 1.1);
            self.mixer.cross_fade_to("walk", 0.15);
        } else {
            self.crowd_burst("clapping", 1.2);
            self.fx_burst_at(FX_GLOW, 12, Side::Foe, [0.0, 0.0], 1.2, 1.9, 1.1);
            self.foe_mixer.cross_fade_to("walk", 0.15);
        }
        self.build_doc();
    }

    /// The tap that closes the result panel: an evolution or a block
    /// summary the tournament week earned queues behind it — and a
    /// cycle-closing tournament week queues the graduation instead.
    fn close_result(&mut self) {
        self.battle = None;
        self.foe = None;
        self.bracket = None;
        self.battle_kind = None;
        self.log = Vec::new();
        // The crowd settles as the festival ground empties
        // (slice 7): nobody stays mid-cheer on the home screen.
        self.crowd_t = 0.0;
        self.win_t = 0.0;
        for m in self
            .supporter_mixers
            .iter_mut()
            .chain(self.audience_mixers.iter_mut())
        {
            m.cross_fade_to("idle", 0.2);
        }
        if self.creature.as_ref().is_some_and(|c| c.graduation_due()) {
            self.evo_after_battle = false;
            self.summary_after_battle = false;
            self.block = None;
            self.begin_graduation();
        } else if self.evo_after_battle {
            self.evo_after_battle = false;
            self.summary_after_evo = self.summary_after_battle;
            self.summary_after_battle = false;
            self.mode = Mode::Evolution;
            self.flash = 1.4;
            self.mixer.cross_fade_to("idle", 0.2);
        } else if self.summary_after_battle && self.block.is_some() {
            self.summary_after_battle = false;
            self.mode = Mode::Summary;
        } else {
            self.summary_after_battle = false;
            self.mode = Mode::Home;
        }
        self.build_doc();
    }

    /// The cheer button (battle only): the battle's own limited
    /// heal, with a green ring flash under the pet.
    pub fn cheer(&mut self) {
        if self.mode != Mode::Battle {
            return;
        }
        let Some(battle) = self.battle.as_mut() else {
            return;
        };
        if let Some(event) = battle.cheer(&self.spec.raising) {
            self.push_log(event);
            self.cheer_t = 0.6;
            // The cheer's heal sparkles (slice 9), under the
            // same green ring.
            self.fx_burst_at(FX_HEAL, 8, Side::Player, [0.0, 0.0], 1.0, 1.6, 0.7);
            // The crowd answers a cheer with applause (slice 7).
            self.crowd_burst("clapping", 1.0);
        }
    }

    /// The speed toggle (slice 4, battle only): playback at ×1
    /// or ×2. Presentation only — the sim steps are the same
    /// steps at either speed, and no dice move.
    pub fn toggle_speed(&mut self) {
        if self.mode != Mode::Battle {
            return;
        }
        self.battle_speed = if self.battle_speed >= 2 { 1 } else { 2 };
    }

    /// The skip button (slice 4, battle only): resolve the rest
    /// of the battle instantly. The sim is deterministic and the
    /// skip runs the very same `step()` sequence the playback
    /// would have shown, so the outcome is identical to watching
    /// — only the loser's fall is staged for the result handover.
    pub fn skip_battle(&mut self) {
        if self.mode != Mode::Battle || self.battle.as_ref().is_some_and(|b| b.finished()) {
            return;
        }
        // A skip snaps the staging to the marks (slice 7): no
        // entrance, no hit-stop — the result is the result.
        self.battle_intro_t = 0.0;
        self.hitstop_t = 0.0;
        let mut tail: Vec<BattleEvent> = Vec::new();
        for _ in 0..4096 {
            let event = match self.battle.as_mut() {
                Some(b) => b.step(&self.spec.raising),
                None => None,
            };
            match event {
                Some(e) => {
                    tail.push(e);
                    if tail.len() > 3 {
                        tail.remove(0);
                    }
                }
                None => break,
            }
        }
        // Only the final blows' staging survives the skip: the
        // loser falls, and the normal handover clock runs.
        let last = tail.last().copied();
        for e in tail {
            self.push_log(e);
        }
        if let Some(e) = last {
            self.push_log(e);
            if e.foe_hp <= 0 {
                self.foe_mixer.cross_fade_to("die", 0.1);
                self.foe_clip_t = f32::INFINITY;
            } else if e.player_hp <= 0 {
                self.mixer.cross_fade_to("die", 0.1);
                self.pet_clip_t = f32::INFINITY;
            }
        }
        if self.battle.as_ref().is_some_and(|b| b.finished()) {
            self.result_t = 1.15;
        }
    }

    fn push_log(&mut self, event: BattleEvent) {
        self.log.push(event);
        if self.log.len() > 3 {
            self.log.remove(0);
        }
    }

    /// The crowd answers a big moment (slice 7): the
    /// supporters and villagers around the ring burst into
    /// `clip` for `secs`, then settle back to idle when the
    /// burst timer runs out. Presentation only.
    fn crowd_burst(&mut self, clip: &'static str, secs: f32) {
        self.crowd_clip = clip;
        self.crowd_t = secs;
        for m in self
            .supporter_mixers
            .iter_mut()
            .chain(self.audience_mixers.iter_mut())
        {
            m.cross_fade_to(clip, 0.15);
        }
    }

    /// Settle the crowd back to idle (slice 7). Arena modes
    /// only: at home the supporters' clips belong to the
    /// training choreography, and the farewell's praying
    /// priest must not be disturbed.
    fn crowd_to_idle(&mut self) {
        if !matches!(
            self.mode,
            Mode::Battle | Mode::Result | Mode::Bracket | Mode::Tactics
        ) {
            return;
        }
        for m in self
            .supporter_mixers
            .iter_mut()
            .chain(self.audience_mixers.iter_mut())
        {
            m.cross_fade_to("idle", 0.3);
        }
    }

    /// A skill's effect colour (slice 7): the ring that
    /// flashes at the target's feet when the skill fires.
    fn skill_color(skill: Skill) -> [u32; 3] {
        match skill {
            Skill::Renzoku => [255, 170, 80],
            Skill::Iyashi => [140, 255, 170],
            Skill::Konshin => [190, 130, 255],
            Skill::Sakigake => [255, 230, 120],
            Skill::Mamori => [130, 190, 255],
            Skill::Counter => [255, 110, 110],
            Skill::Dokukiba => [150, 220, 90],
        }
    }

    /// A technique's effect colour (slice 8): the same ring
    /// language as the skills, in the technique family's own
    /// hues — hotter and deeper, so a chosen move reads as a
    /// bigger moment than a passive trigger.
    fn technique_color(technique: Technique) -> [u32; 3] {
        match technique {
            Technique::Heavy => [255, 130, 40],
            Technique::Double => [80, 220, 255],
            Technique::PowerCast => [205, 110, 255],
            Technique::Drain => [255, 80, 130],
            Technique::BattleCry => [255, 205, 60],
            Technique::Finisher => [255, 60, 60],
            Technique::Swift => [170, 235, 255],
            Technique::HealingWind => [120, 255, 190],
        }
    }

    /// Flash the effect ring at one fighter's feet (slice 7).
    fn fx_flash(&mut self, side: Side, color: [u32; 3]) {
        self.fx_side = side;
        self.fx_color = color;
        self.fx_t = FX_SECS;
    }

    /// Burst the shared particle pool at one fighter (slice 9):
    /// the motion layer over the ring [`CreatureTamer::fx_flash`]
    /// flashes. `dir` points from the attacker toward this
    /// fighter (the impact kinds spray along it); the rising
    /// kinds barely use it. Presentation only — the pool's RNG
    /// is its own, so no dice move.
    #[allow(clippy::too_many_arguments)]
    fn fx_burst_at(
        &mut self,
        kind: usize,
        n: u32,
        side: Side,
        dir: [f32; 2],
        speed: f32,
        up: f32,
        life: f32,
    ) {
        let (pos, _) = match side {
            Side::Player => self.pet_pose(),
            Side::Foe => self.foe_pose(),
        };
        let at = [pos[0], pos[1] + 0.75, pos[2]];
        self.fx_pool.burst(kind, n, at, dir, speed, 0.9, up, life);
    }

    /// Play one battle event's clips: the attacker lunges into its
    /// attack clip, the defender flinches — or falls, on a KO. A
    /// skill's own strike (slice 4) plays the same clips; a heal
    /// flashes the cheer ring; a poison tick only logs.
    fn on_battle_event(&mut self, event: BattleEvent) {
        self.push_log(event);
        // The staging layer (slice 7): effect rings, crowd
        // bursts and the hit-stop beat ride on the same events
        // the log reads — the sim neither knows nor cares.
        let defender = match event.actor {
            Side::Player => Side::Foe,
            Side::Foe => Side::Player,
        };
        // The impact direction (slice 9): from the attacker
        // toward the defender, across the arena's x axis.
        let toward = match defender {
            Side::Player => [-1.0, 0.0],
            Side::Foe => [1.0, 0.0],
        };
        match event.kind {
            BattleEventKind::SkillHeal { skill, .. } => {
                self.fx_flash(event.actor, Self::skill_color(skill));
                self.fx_burst_at(FX_HEAL, 10, event.actor, [0.0, 0.0], 1.1, 1.7, 0.75);
                self.crowd_burst("cheering", 1.0);
                if event.actor == Side::Player {
                    self.cheer_t = 0.6;
                }
                return;
            }
            BattleEventKind::SkillHit { skill, .. } => {
                self.fx_flash(defender, Self::skill_color(skill));
                self.fx_burst_at(FX_SPARK, 12, defender, toward, 3.2, 1.9, 0.45);
                self.crowd_burst("cheering", 1.1);
                self.hitstop_t = HITSTOP_SECS / self.battle_speed as f32;
            }
            BattleEventKind::TechniqueHit { technique, .. } => {
                self.fx_flash(defender, Self::technique_color(technique));
                self.fx_burst_at(FX_BLAST, 16, defender, toward, 3.8, 2.3, 0.55);
                self.crowd_burst("cheering", 1.2);
                self.hitstop_t = HITSTOP_SECS / self.battle_speed as f32;
            }
            BattleEventKind::TechniqueHeal { technique, .. } => {
                self.fx_flash(event.actor, Self::technique_color(technique));
                self.fx_burst_at(FX_HEAL, 12, event.actor, [0.0, 0.0], 1.1, 1.8, 0.8);
                self.crowd_burst("cheering", 1.0);
                if event.actor == Side::Player {
                    self.cheer_t = 0.6;
                }
                return;
            }
            BattleEventKind::TechniqueBuff { technique } => {
                self.fx_flash(event.actor, Self::technique_color(technique));
                self.fx_burst_at(FX_GLOW, 10, event.actor, [0.0, 0.0], 0.9, 1.5, 0.9);
                self.crowd_burst("clapping", 1.0);
                return;
            }
            BattleEventKind::Hit { magic, .. } => {
                if magic {
                    // A cast: the pet bodies carry no cast
                    // clip, so the coloured burst at the
                    // target's feet is the spell (slice 7).
                    self.fx_flash(defender, [176, 132, 255]);
                    self.fx_burst_at(FX_CAST, 12, defender, toward, 2.6, 1.6, 0.6);
                } else {
                    self.fx_burst_at(FX_SPARK, 9, defender, toward, 3.0, 1.8, 0.4);
                }
                self.hitstop_t = HITSTOP_SECS / self.battle_speed as f32;
            }
            _ => return,
        }
        // A KO brings the ring to its feet.
        let ko = match defender {
            Side::Player => event.player_hp <= 0,
            Side::Foe => event.foe_hp <= 0,
        };
        if ko {
            self.fx_burst_at(FX_KO, 22, defender, toward, 3.0, 3.2, 0.85);
            self.crowd_burst("cheering", 1.6);
        }
        match event.actor {
            Side::Player => {
                self.mixer.cross_fade_to("attack", 0.08);
                self.pet_clip_t = 0.5;
                self.pet_lunge_t = 0.45;
                if event.foe_hp <= 0 {
                    self.foe_mixer.cross_fade_to("die", 0.1);
                    self.foe_clip_t = f32::INFINITY;
                } else {
                    self.foe_mixer.cross_fade_to("hit", 0.08);
                    self.foe_clip_t = 0.5;
                }
            }
            Side::Foe => {
                self.foe_mixer.cross_fade_to("attack", 0.08);
                self.foe_clip_t = 0.5;
                self.foe_lunge_t = 0.45;
                if event.player_hp <= 0 {
                    self.mixer.cross_fade_to("die", 0.1);
                    self.pet_clip_t = f32::INFINITY;
                } else {
                    self.mixer.cross_fade_to("hit", 0.08);
                    self.pet_clip_t = 0.5;
                }
            }
        }
    }

    /// The battle clock: step the fight, fade clips back to idle,
    /// and hand over to the result panel once it has ended.
    fn advance_battle(&mut self, dt: f32) {
        let (player_ko, foe_ko) = match &self.battle {
            Some(b) => (
                b.finished() && !b.player_won(),
                b.finished() && b.player_won(),
            ),
            None => (false, false),
        };
        if self.pet_clip_t.is_finite() && self.pet_clip_t > 0.0 {
            self.pet_clip_t -= dt;
            if self.pet_clip_t <= 0.0 && !player_ko {
                self.mixer.cross_fade_to("idle", 0.2);
            }
        }
        if self.foe_clip_t.is_finite() && self.foe_clip_t > 0.0 {
            self.foe_clip_t -= dt;
            if self.foe_clip_t <= 0.0 && !foe_ko {
                self.foe_mixer.cross_fade_to("idle", 0.2);
            }
        }
        self.pet_lunge_t = (self.pet_lunge_t - dt).max(0.0);
        self.foe_lunge_t = (self.foe_lunge_t - dt).max(0.0);
        self.cheer_t = (self.cheer_t - dt).max(0.0);
        self.fx_t = (self.fx_t - dt).max(0.0);
        // The entrance (slice 7): the fighters run to their
        // marks before the first step; the sim waits, and the
        // entrance shortens at x2 like the step clock.
        if self.battle_intro_t > 0.0 {
            self.battle_intro_t -= dt * self.battle_speed as f32;
            if self.battle_intro_t <= 0.0 {
                self.battle_intro_t = 0.0;
                if !player_ko {
                    self.mixer.cross_fade_to("idle", 0.15);
                }
                if !foe_ko {
                    self.foe_mixer.cross_fade_to("idle", 0.15);
                }
            }
            return;
        }
        // The hit-stop beat (slice 7): the step clock holds
        // its breath for a moment after a landed hit.
        if self.hitstop_t > 0.0 {
            self.hitstop_t -= dt;
            return;
        }
        let finished = self.battle.as_ref().is_some_and(|b| b.finished());
        if finished {
            self.ko_t += dt;
            self.result_t -= dt;
            if self.result_t <= 0.0 {
                self.finish_battle();
            }
            return;
        }
        self.battle_t -= dt;
        if self.battle_t > 0.0 {
            return;
        }
        self.battle_t = 0.85 / self.battle_speed as f32;
        let event = match self.battle.as_mut() {
            Some(b) => b.step(&self.spec.raising),
            None => None,
        };
        if let Some(event) = event {
            self.on_battle_event(event);
        }
        if self.battle.as_ref().is_some_and(|b| b.finished()) {
            self.result_t = 1.15;
        }
    }

    // ---- the shop

    pub fn open_shop(&mut self) {
        if self.at_main_screen() {
            self.shop_note = None;
            self.mode = Mode::Shop;
        }
    }

    pub fn close_shop(&mut self) {
        if self.mode == Mode::Shop {
            self.mode = Mode::Home;
        }
    }

    /// Buy one item (shop panel only): the effect applies at once.
    pub fn buy_item(&mut self, item: ShopItem) {
        if self.mode != Mode::Shop {
            return;
        }
        let Some(creature) = self.creature.as_mut() else {
            return;
        };
        self.shop_note = Some(match creature.buy(item, &self.spec.raising) {
            Ok(_) => ShopNote::Bought(item),
            Err(e) => ShopNote::Denied(e),
        });
    }

    // ---- sim

    fn advance(&mut self, dt: f32) {
        self.t += dt;
        // The particle pool's clock (slice 9): stepped here,
        // with the mixers, so bursts decay in every mode the
        // staging can fire them in.
        self.fx_pool.step(dt);
        // The evolution celebration (slice 9): while the panel
        // waits, evo motes keep rising around the pet.
        if self.mode == Mode::Evolution {
            self.fx_evo_t -= dt;
            if self.fx_evo_t <= 0.0 {
                self.fx_evo_t = 0.22;
                let (pos, _) = self.pet_pose();
                self.fx_pool.burst(
                    FX_EVO,
                    3,
                    [pos[0], pos[1] + 0.3, pos[2]],
                    [0.0, 0.0],
                    0.7,
                    0.9,
                    1.3,
                    1.1,
                );
            }
        }
        self.mixer.update(dt);
        self.foe_mixer.update(dt);
        for m in self.supporter_mixers.iter_mut() {
            m.update(dt);
        }
        for m in self.audience_mixers.iter_mut() {
            m.update(dt);
        }
        // The crowd's burst runs down (slice 7); at zero the
        // ring settles back to idle swaying.
        if self.crowd_t > 0.0 {
            self.crowd_t -= dt;
            if self.crowd_t <= 0.0 {
                self.crowd_to_idle();
            }
        }
        // The farewell walk (slice 7): the partner crosses to
        // the great tree, and the glow fires as it arrives.
        if self.mode == Mode::Graduation && self.grad_step == 1 {
            self.farewell_t += dt;
            if self.farewell_t >= FAREWELL_WALK_SECS && !self.farewell_glow {
                self.farewell_glow = true;
                self.flash = 1.4;
                // The glow made visible (slice 9): soft gold
                // motes rise around the partner at the tree.
                self.fx_burst_at(FX_GLOW, 20, Side::Player, [0.0, 0.0], 1.1, 1.8, 1.3);
                self.mixer.cross_fade_to("idle", 0.3);
            }
        }
        if self.pet_t > 0.0 {
            self.pet_t -= dt;
            if self.pet_t <= 0.0 && self.mode == Mode::Home {
                // The pat's little walk settles back to idle.
                self.mixer.cross_fade_to("idle", 0.25);
            }
        }
        if self.toast_t > 0.0 {
            self.toast_t -= dt;
        }
        if self.flash > 0.0 {
            self.flash -= dt;
        }
        if self.great_pop > 0.0 {
            self.great_pop = (self.great_pop - dt / 0.85).max(0.0);
        }
        if self.mode == Mode::Acting {
            self.act_t -= dt;
            if self.act_t <= 0.0 {
                self.apply_pending();
            }
        }
        if self.mode == Mode::Camp && self.camp_phase == CampPhase::Stay {
            self.camp_t -= dt;
            if self.camp_t <= 0.0 {
                self.camp_t = 1.15;
                self.camp_step();
            }
        }
        if self.mode == Mode::Battle {
            self.advance_battle(dt);
        } else if self.mode == Mode::Result {
            self.ko_t += dt;
            self.cheer_t = (self.cheer_t - dt).max(0.0);
            self.fx_t = (self.fx_t - dt).max(0.0);
            // The winner's celebration (slice 7): the excited
            // scamper settles halfway through the beat.
            if self.win_t > 0.0 {
                let prev = self.win_t;
                self.win_t = (self.win_t - dt).max(0.0);
                if prev > 0.45 && self.win_t <= 0.45 {
                    if self.battle_won {
                        self.mixer.cross_fade_to("idle", 0.25);
                    } else {
                        self.foe_mixer.cross_fade_to("idle", 0.25);
                    }
                }
            }
            // The crowd keeps celebrating a win while the
            // result panel is up (slice 7): burst after burst,
            // like waves around the ring.
            if self.battle_won && self.crowd_t <= 0.0 {
                self.crowd_burst("cheering", 1.3);
            }
        }
    }

    // ---- picture

    fn stage(&self) -> Stage {
        self.creature
            .as_ref()
            .map(|c| c.stage)
            .unwrap_or(Stage::Baby)
    }

    fn line_stage(&self) -> &LineStage {
        &self.spec.line[self.stage().index()]
    }

    /// Where the pet stands and which way it faces, per screen and
    /// per action choreography. Returns (position, yaw). Yaw follows
    /// the walkers' convention — `atan2(dx, dz)` of the facing
    /// direction (game_core::combat). Slice 1 authored this whole
    /// table in the opposite frame (atan2(-dx, -dz)), which put the
    /// pet's back to the camera, to the dummy, and — the one Saka
    /// caught on device — backwards around the marathon lap.
    fn pet_pose(&self) -> ([f32; 3], f32) {
        let home = [0.0, 0.0, 0.6];
        let sway = (self.t * 0.6).sin() * 0.08;
        if matches!(self.mode, Mode::Battle | Mode::Result) {
            // Face the foe across the clearing (+x), lunging toward
            // it while an attack clip plays; a KO'd pet sinks away.
            let mut x = -1.7;
            if self.battle_intro_t > 0.0 {
                // Running in from the clearing's edge to the
                // mark (slice 7), easing out as it arrives.
                let p = 1.0 - (self.battle_intro_t / BATTLE_INTRO_SECS).clamp(0.0, 1.0);
                let e = 1.0 - (1.0 - p) * (1.0 - p);
                x = -3.6 + 1.9 * e;
            }
            if self.pet_lunge_t > 0.0 {
                let p = 1.0 - self.pet_lunge_t / 0.45;
                x += 0.55 * (p * std::f32::consts::PI).sin();
            }
            let mut pos = [x, 0.0, 0.6];
            if self
                .battle
                .as_ref()
                .is_some_and(|b| b.finished() && !b.player_won())
            {
                pos[1] = -0.25 * (self.ko_t / 1.2).clamp(0.0, 1.0);
            }
            return (pos, std::f32::consts::FRAC_PI_2);
        }
        if self.mode == Mode::Graduation && self.grad_step == 1 {
            // The farewell walk (slice 7): from the home spot
            // to the great tree at the clearing's far edge,
            // facing it — a smoothstep crossing while the
            // farewell timer runs, then standing before it.
            let p = (self.farewell_t / FAREWELL_WALK_SECS).clamp(0.0, 1.0);
            let e = p * p * (3.0 - 2.0 * p);
            return (
                [home[0], 0.0, home[2] + (-2.4 - home[2]) * e],
                std::f32::consts::PI,
            );
        }
        if self.mode == Mode::Acting
            || (self.mode == Mode::Camp && self.camp_phase == CampPhase::Stay)
        {
            let action = self.pending.unwrap_or_else(|| {
                self.creature
                    .as_ref()
                    .and_then(|c| c.camp.as_ref())
                    .map(|camp| camp.focus)
                    .unwrap_or(Action::Rest)
            });
            let p = if self.mode == Mode::Acting && self.act_len > 0.0 {
                (1.0 - self.act_t / self.act_len).clamp(0.0, 1.0)
            } else if self.mode == Mode::Camp {
                let len = act_secs(action).max(0.1);
                (self.t % len) / len
            } else {
                0.0
            };
            let tau = std::f32::consts::TAU;
            match action {
                // One lap of the clearing, starting and ending at
                // home. The velocity of (sin a, cos a) is
                // (cos a, -sin a); the yaw faces along it.
                Action::Marathon => {
                    let a = p * tau;
                    (
                        [2.6 * a.sin(), 0.0, -2.0 + 2.6 * a.cos()],
                        a.cos().atan2(-a.sin()),
                    )
                }
                Action::Meditate => ([-2.3, 0.0, -0.9], std::f32::consts::PI * -0.1),
                Action::Sparring => ([1.9, 0.0, 0.1], std::f32::consts::FRAC_PI_2),
                _ => (home, sway),
            }
        } else {
            (home, sway)
        }
    }

    /// Where the foe stands in the arena: mirrored across the
    /// clearing from the pet, facing it (-x), with the same lunge.
    fn foe_pose(&self) -> ([f32; 3], f32) {
        let mut x = 1.7;
        if self.battle_intro_t > 0.0 {
            // Running in from the opposite edge (slice 7).
            let p = 1.0 - (self.battle_intro_t / BATTLE_INTRO_SECS).clamp(0.0, 1.0);
            let e = 1.0 - (1.0 - p) * (1.0 - p);
            x = 3.6 - 1.9 * e;
        }
        if self.foe_lunge_t > 0.0 {
            let p = 1.0 - self.foe_lunge_t / 0.45;
            x -= 0.55 * (p * std::f32::consts::PI).sin();
        }
        let mut pos = [x, 0.0, 0.6];
        if self
            .battle
            .as_ref()
            .is_some_and(|b| b.finished() && b.player_won())
        {
            pos[1] = -0.25 * (self.ko_t / 1.2).clamp(0.0, 1.0);
        }
        (pos, -std::f32::consts::FRAC_PI_2)
    }

    /// The foe's body: an in-play line body (never a new asset) —
    /// the crawler for club-class foes, the demon for the big ones —
    /// tinted by its build shape and grown a little per rank.
    fn foe_stage(&self) -> (usize, [u32; 3], f32) {
        let Some(foe) = &self.foe else {
            return (1, [255, 255, 255], 1.0);
        };
        let idx = foe_body_idx(foe);
        let tint = match foe.shape {
            Shape::Physical => [255, 214, 170],
            Shape::Magical => [206, 178, 255],
            Shape::Tank => [186, 226, 190],
        };
        let scale = self.spec.line[idx].scale * (1.0 + 0.05 * foe.rank.index() as f32);
        (idx, tint, scale)
    }

    /// A bracket round's name: the last round is the final, the
    /// one before it the semifinal, anything earlier is numbered.
    fn round_label(&self, round: usize, rounds: usize) -> String {
        if round + 1 == rounds {
            self.tr("Final", "決勝").to_string()
        } else if round + 2 == rounds {
            self.tr("Semifinal", "準決勝").to_string()
        } else if self.lang_ja {
            format!("{}回戦", round + 1)
        } else {
            format!("Round {}", round + 1)
        }
    }

    /// A foe's build shape, as the panels name it.
    fn shape_label(&self, shape: Shape) -> &'static str {
        match shape {
            Shape::Magical => self.tr("Magical", "まほう"),
            Shape::Tank => self.tr("Tank", "タンク"),
            Shape::Physical => self.tr("Physical", "ぶつり"),
        }
    }

    /// An entrant's display name: the creature's own name for the
    /// player, the worn body's name for a generated foe.
    fn entrant_name(&self, e: &Entrant) -> String {
        if e.player {
            return self
                .creature
                .as_ref()
                .map(|c| c.name.clone())
                .unwrap_or_default();
        }
        let stage = &self.spec.line[foe_body_idx(&e.foe)];
        if self.lang_ja {
            stage.name_ja.clone()
        } else {
            stage.name_en.clone()
        }
    }

    /// GAME: the 3D world. A forest clearing: ground, a dirt patch,
    /// trees and rocks around, the sacred spring to the left, a
    /// training dummy to the right, a food bowl by the home spot, and
    /// the pet as a skinned walker.
    fn build_doc(&mut self) {
        let season = self.creature.as_ref().map(|c| c.season()).unwrap_or(0);
        let (sky, ground_col): ([u8; 4], [u32; 3]) = match season {
            1 => ([92, 142, 118, 255], [74, 116, 62]),
            2 => ([152, 126, 92, 255], [110, 104, 60]),
            3 => ([140, 150, 162, 255], [96, 106, 92]),
            _ => ([110, 150, 105, 255], [80, 122, 64]),
        };
        let mut doc = WorldDoc {
            version: 1,
            genre: Some(GAME_ID.into()),
            half: 14.0,
            ground: Some(false),
            sky: Some(sky),
            // The physical sky (slice 9): the renderer's
            // procedural atmosphere over the clearing, the
            // season's colour still driving clear and fog.
            sky_atmosphere: Some(true),
            hemi_sky: Some([0.52, 0.56, 0.46]),
            hemi_ground: Some([0.20, 0.18, 0.12]),
            bloom: Some(0.3),
            vignette: Some(0.3),
            fxaa: Some(true),
            tonemap: Some(true),
            ..WorldDoc::default()
        };
        doc.props.push(prop(
            "ground",
            "box",
            "ground",
            [0.0, -0.1, 0.0],
            [26.0, 0.2, 26.0],
            ground_col,
            0.0,
            0.95,
            0.0,
        ));
        doc.props.push(prop(
            "clearing",
            "cylinder",
            "clearing",
            [0.0, 0.01, 0.0],
            [7.4, 0.05, 7.4],
            [122, 102, 74],
            0.0,
            0.95,
            0.0,
        ));
        // Trees around the clearing (a blob fallback where the model
        // is not mounted).
        const TREE: &str = "assets/models/tree.glb";
        let trees: [([f32; 3], f32); 6] = [
            ([-4.6, 0.0, -3.6], 2.1),
            ([4.3, 0.0, -4.1], 1.8),
            ([-5.6, 0.0, 0.6], 2.3),
            ([5.7, 0.0, -0.4], 2.0),
            ([-3.5, 0.0, 3.9], 1.7),
            ([3.9, 0.0, 3.7], 1.9),
        ];
        for (i, (pos, s)) in trees.iter().enumerate() {
            if glb_ready(TREE) {
                doc.props.push(glb_prop(
                    &format!("tree-{i}"),
                    TREE,
                    "tree",
                    *pos,
                    [*s; 3],
                    [255, 255, 255],
                    0.0,
                    None,
                ));
            } else {
                doc.props.push(prop(
                    &format!("tree-{i}"),
                    "sphere",
                    "tree",
                    [pos[0], s * 0.55, pos[2]],
                    [s * 0.8; 3],
                    [52, 96, 48],
                    0.0,
                    0.9,
                    0.0,
                ));
            }
        }
        // The sacred spring (meditation spot): a pool and crystals.
        doc.props.push(prop(
            "spring",
            "cylinder",
            "spring",
            [-2.3, 0.03, -0.9],
            [1.6, 0.05, 1.6],
            [70, 130, 190],
            0.15,
            0.4,
            0.0,
        ));
        const CRYSTAL: &str = "assets/models/kenney/space-kit/rock_crystals.glb";
        for (i, pos) in [[-3.1, 0.0, -1.6], [-1.6, 0.0, -1.8]].iter().enumerate() {
            if glb_ready(CRYSTAL) {
                doc.props.push(glb_prop(
                    &format!("crystal-{i}"),
                    CRYSTAL,
                    "crystal",
                    *pos,
                    [1.1; 3],
                    [255, 255, 255],
                    0.0,
                    None,
                ));
            }
        }
        // The sparring dummy.
        doc.props.push(prop(
            "dummy-body",
            "box",
            "dummy",
            [2.9, 0.55, 0.1],
            [0.5, 1.1, 0.5],
            [140, 105, 60],
            0.0,
            0.9,
            0.0,
        ));
        doc.props.push(prop(
            "dummy-head",
            "sphere",
            "dummy",
            [2.9, 1.32, 0.1],
            [0.42; 3],
            [170, 135, 80],
            0.0,
            0.9,
            0.0,
        ));
        doc.props.push(prop(
            "dummy-arm",
            "box",
            "dummy",
            [2.9, 1.05, 0.1],
            [1.1, 0.12, 0.12],
            [140, 105, 60],
            0.0,
            0.9,
            0.0,
        ));
        // The food bowl by the home spot.
        doc.props.push(prop(
            "bowl",
            "cylinder",
            "bowl",
            [0.95, 0.08, 1.15],
            [0.46, 0.16, 0.46],
            [150, 80, 50],
            0.0,
            0.7,
            0.0,
        ));
        // The magic ring: lit while spirit training runs or an
        // evolution is being celebrated.
        let ring_lit = self.mode == Mode::Evolution
            || (self.mode == Mode::Acting && self.pending == Some(Action::Magic));
        if ring_lit {
            let (pos, _) = self.pet_pose();
            doc.props.push(prop(
                "magic-ring",
                "cylinder",
                "ring",
                [pos[0], 0.04, pos[2]],
                [1.8, 0.04, 1.8],
                [150, 120, 255],
                0.8,
                0.4,
                0.0,
            ));
        }
        // The great-success ring: a gold flash under the pet while
        // the celebration pulse runs (same prop pattern as the magic
        // ring, no new assets).
        if self.great_pop > 0.0 {
            let (pos, _) = self.pet_pose();
            doc.props.push(prop(
                "great-ring",
                "cylinder",
                "ring",
                [pos[0], 0.04, pos[2]],
                [2.1, 0.04, 2.1],
                [255, 196, 64],
                0.85,
                0.4,
                0.0,
            ));
        }
        // The pet.
        let stage = self.line_stage().clone();
        let (pos, yaw) = self.pet_pose();
        let mut scale = stage.scale;
        if self.mode == Mode::Evolution {
            let p = (1.0 - self.flash / 1.4).clamp(0.0, 1.0);
            scale *= 1.0 + 0.3 * (p * std::f32::consts::PI).sin();
        }
        if self.great_pop > 0.0 {
            let p = 1.0 - self.great_pop;
            scale *= 1.0 + 0.22 * (p * std::f32::consts::PI).sin();
        }
        // The winner's bounce on the result screen (slice 7):
        // one hop of the same family as the great-success pop.
        if self.mode == Mode::Result && self.battle_won && self.win_t > 0.0 {
            let p = 1.0 - self.win_t;
            scale *= 1.0 + 0.16 * (p * std::f32::consts::PI).sin();
        }
        // A KO'd pet shrinks away over the result panel (the die
        // clip plus a fade — no corpse stays on the field).
        if matches!(self.mode, Mode::Battle | Mode::Result)
            && self
                .battle
                .as_ref()
                .is_some_and(|b| b.finished() && !b.player_won())
        {
            scale *= 1.0 - 0.85 * (self.ko_t / 1.2).clamp(0.0, 1.0);
        }
        // A tired pet's skin dulls toward rot (the design's fatigue
        // tint — a look, never a number).
        let mut tint = stage.tint;
        if let Some(c) = &self.creature {
            if c.care.fatigue >= self.spec.raising.tired_line {
                tint = [
                    (tint[0] as f32 * 0.55 + 168.0 * 0.45) as u32,
                    (tint[1] as f32 * 0.55 + 178.0 * 0.45) as u32,
                    (tint[2] as f32 * 0.55 + 148.0 * 0.45) as u32,
                ];
            }
        }
        let mut w = WorldWalker {
            id: "walker:pet".into(),
            name: "pet".into(),
            position: pos,
            yaw,
            gltf: glb_ready(&stage.glb).then(|| stage.glb.clone()),
            ..WorldWalker::default()
        };
        self.mixer.apply(&mut w);
        w.anim_blend = 1.0;
        w.scale = Some([scale; 3]);
        w.color = Some(tint);
        doc.walkers.push(w);
        // The supporters (slice 5) and the festival crowd
        // (slice 7): the tamer's villager friends stand around
        // the clearing — at their home spots on the home-side
        // screens, around the ring as the front row of the
        // audience while a battle plays (the jester at the
        // back centre, the festival's announcer), and gathered
        // for the farewell, the priest stepped forward for
        // the rite. The same walker staging as the pet, FK
        // bodies with the standard clips. Where a body is not
        // mounted, a simple stand-in figure (a robed blob on a
        // base) holds the place, like the trees' fallback.
        let arena = matches!(self.mode, Mode::Battle | Mode::Result | Mode::Bracket)
            || (self.mode == Mode::Tactics && self.bracket.is_some());
        let farewell = self.mode == Mode::Graduation && self.grad_step == 1;
        if self.creature.is_some() && self.mode != Mode::Meeting {
            const SPOTS: [([f32; 3], [u32; 3]); 4] = [
                ([-3.6, 0.0, 1.9], [150, 130, 220]),
                ([3.6, 0.0, 1.7], [240, 235, 220]),
                ([-2.7, 0.0, 3.3], [235, 170, 120]),
                ([2.8, 0.0, 3.4], [140, 160, 190]),
            ];
            // The ring (slice 7): mage and priest on the
            // flanks, the jester at the back centre as
            // announcer, the blacksmith on the near side.
            const ARENA_SPOTS: [[f32; 3]; 4] = [
                [-3.9, 0.0, -0.6],
                [3.9, 0.0, -0.8],
                [0.0, 0.0, -3.6],
                [-3.3, 0.0, 2.9],
            ];
            // The farewell gathering (slice 7): the priest
            // (index 1) forward by the great-tree path, the
            // rest of the friends around the clearing.
            const FAREWELL_SPOTS: [[f32; 3]; 4] = [
                [-3.1, 0.0, -1.9],
                [1.7, 0.0, -1.5],
                [-2.5, 0.0, 2.1],
                [3.0, 0.0, -2.2],
            ];
            for (i, sup) in self.spec.supporters.iter().enumerate() {
                let (home_spot, scol) = SPOTS[i % SPOTS.len()];
                let spot = if arena {
                    ARENA_SPOTS[i % ARENA_SPOTS.len()]
                } else if farewell {
                    FAREWELL_SPOTS[i % FAREWELL_SPOTS.len()]
                } else {
                    home_spot
                };
                // Face the clearing's centre: yaw = atan2(dx, dz)
                // of the facing direction (toward the origin).
                let yaw = (-spot[0]).atan2(-spot[2]);
                if glb_ready(&sup.glb) {
                    let mut sw = WorldWalker {
                        id: format!("walker:supporter-{i}"),
                        name: format!("supporter-{i}"),
                        position: spot,
                        yaw,
                        gltf: Some(sup.glb.clone()),
                        ..WorldWalker::default()
                    };
                    if let Some(m) = self.supporter_mixers.get_mut(i) {
                        m.apply(&mut sw);
                    }
                    sw.anim_blend = 1.0;
                    sw.scale = Some([0.95; 3]);
                    doc.walkers.push(sw);
                } else {
                    doc.props.push(prop(
                        &format!("supporter-{i}-base"),
                        "cylinder",
                        "supporter",
                        [spot[0], 0.05, spot[2]],
                        [0.5, 0.1, 0.5],
                        [120, 100, 80],
                        0.0,
                        0.9,
                        0.0,
                    ));
                    doc.props.push(prop(
                        &format!("supporter-{i}-body"),
                        "sphere",
                        "supporter",
                        [spot[0], 0.62, spot[2]],
                        [0.55, 0.85, 0.55],
                        scol,
                        0.0,
                        0.9,
                        0.0,
                    ));
                }
            }
        }
        // The festival crowd (slice 7): the wider village
        // behind the supporters' ring while a battle plays,
        // gathered at the clearing's edge for the farewell,
        // and a few of them present at the meeting, so a new
        // generation starts in company, not in an empty
        // clearing. Background bodies only — idle sway, and
        // the crowd bursts the battle staging drives.
        {
            const ARENA_SPOTS: [[f32; 3]; 4] = [
                [-4.5, 0.0, -2.3],
                [-2.0, 0.0, -4.4],
                [2.1, 0.0, -4.4],
                [4.5, 0.0, -2.4],
            ];
            const FAREWELL_SPOTS: [[f32; 3]; 4] = [
                [-4.2, 0.0, -1.0],
                [-2.2, 0.0, -3.9],
                [2.4, 0.0, -3.9],
                [4.2, 0.0, -1.2],
            ];
            const MEETING_SPOTS: [[f32; 3]; 3] =
                [[-3.8, 0.0, -1.3], [3.9, 0.0, -1.1], [2.9, 0.0, 2.9]];
            const COLORS: [[u32; 3]; 4] = [
                [170, 200, 160],
                [190, 170, 140],
                [150, 160, 190],
                [200, 190, 160],
            ];
            let spots: &[[f32; 3]] = if arena {
                &ARENA_SPOTS
            } else if farewell {
                &FAREWELL_SPOTS
            } else if self.mode == Mode::Meeting {
                &MEETING_SPOTS
            } else {
                &[]
            };
            for (i, aud) in self.spec.audience.iter().enumerate() {
                let Some(&spot) = spots.get(i) else { break };
                let yaw = (-spot[0]).atan2(-spot[2]);
                if glb_ready(&aud.glb) {
                    let mut aw = WorldWalker {
                        id: format!("walker:audience-{i}"),
                        name: format!("audience-{i}"),
                        position: spot,
                        yaw,
                        gltf: Some(aud.glb.clone()),
                        ..WorldWalker::default()
                    };
                    if let Some(m) = self.audience_mixers.get_mut(i) {
                        m.apply(&mut aw);
                    }
                    aw.anim_blend = 1.0;
                    aw.scale = Some([0.95; 3]);
                    doc.walkers.push(aw);
                } else {
                    let acol = COLORS[i % COLORS.len()];
                    doc.props.push(prop(
                        &format!("audience-{i}-base"),
                        "cylinder",
                        "audience",
                        [spot[0], 0.05, spot[2]],
                        [0.5, 0.1, 0.5],
                        [120, 100, 80],
                        0.0,
                        0.9,
                        0.0,
                    ));
                    doc.props.push(prop(
                        &format!("audience-{i}-body"),
                        "sphere",
                        "audience",
                        [spot[0], 0.62, spot[2]],
                        [0.55, 0.85, 0.55],
                        acol,
                        0.0,
                        0.9,
                        0.0,
                    ));
                }
            }
        }
        // The arena: during a battle the clearing dresses up as the
        // festival ground — a ring under each fighter, extra
        // crystals at the sides, and the foe across from the pet.
        if matches!(self.mode, Mode::Battle | Mode::Result) && self.foe.is_some() {
            for (id, x, col) in [
                ("ring-pet", -1.7, [255, 205, 92]),
                ("ring-foe", 1.7, [170, 130, 255]),
            ] {
                doc.props.push(prop(
                    id,
                    "cylinder",
                    "ring",
                    [x, 0.04, 0.6],
                    [2.0, 0.04, 2.0],
                    col,
                    0.55,
                    0.4,
                    0.0,
                ));
            }
            if glb_ready(CRYSTAL) {
                for (i, pos) in [[3.3, 0.0, -1.7], [-3.4, 0.0, 2.6]].iter().enumerate() {
                    doc.props.push(glb_prop(
                        &format!("arena-crystal-{i}"),
                        CRYSTAL,
                        "crystal",
                        *pos,
                        [1.2; 3],
                        [255, 255, 255],
                        0.0,
                        None,
                    ));
                }
            }
            if self.cheer_t > 0.0 {
                let (pos, _) = self.pet_pose();
                doc.props.push(prop(
                    "cheer-ring",
                    "cylinder",
                    "ring",
                    [pos[0], 0.04, pos[2]],
                    [2.2, 0.04, 2.2],
                    [130, 255, 160],
                    0.8,
                    0.4,
                    0.0,
                ));
            }
            // The skill / cast effect (slice 7): a ring in the
            // skill's colour flashing at the struck fighter's
            // feet, fading with its timer — the kit's prop
            // rings are its effect channel, as the magic and
            // cheer rings established.
            if self.fx_t > 0.0 {
                let (pos, _) = match self.fx_side {
                    Side::Player => self.pet_pose(),
                    Side::Foe => self.foe_pose(),
                };
                let a = 0.85 * (self.fx_t / FX_SECS).clamp(0.0, 1.0);
                doc.props.push(prop(
                    "fx-ring",
                    "cylinder",
                    "ring",
                    [pos[0], 0.05, pos[2]],
                    [2.3, 0.04, 2.3],
                    self.fx_color,
                    a,
                    0.4,
                    0.0,
                ));
            }
            // The winner's ring on the result screen (slice 7).
            if self.mode == Mode::Result && self.win_t > 0.0 {
                let (pos, _) = if self.battle_won {
                    self.pet_pose()
                } else {
                    self.foe_pose()
                };
                doc.props.push(prop(
                    "win-ring",
                    "cylinder",
                    "ring",
                    [pos[0], 0.04, pos[2]],
                    [2.2, 0.04, 2.2],
                    [255, 205, 92],
                    0.7,
                    0.4,
                    0.0,
                ));
            }
            let (idx, ftint, mut fscale) = self.foe_stage();
            let fstage = self.spec.line[idx].clone();
            let (fpos, fyaw) = self.foe_pose();
            if self
                .battle
                .as_ref()
                .is_some_and(|b| b.finished() && b.player_won())
            {
                fscale *= 1.0 - 0.85 * (self.ko_t / 1.2).clamp(0.0, 1.0);
            }
            // The foe's winner bounce (slice 7), mirroring
            // the pet's.
            if self.mode == Mode::Result && !self.battle_won && self.win_t > 0.0 {
                let p = 1.0 - self.win_t;
                fscale *= 1.0 + 0.16 * (p * std::f32::consts::PI).sin();
            }
            let mut fw = WorldWalker {
                id: "walker:foe".into(),
                name: "foe".into(),
                position: fpos,
                yaw: fyaw,
                gltf: glb_ready(&fstage.glb).then(|| fstage.glb.clone()),
                ..WorldWalker::default()
            };
            self.foe_mixer.apply(&mut fw);
            fw.anim_blend = 1.0;
            fw.scale = Some([fscale; 3]);
            fw.color = Some(ftint);
            doc.walkers.push(fw);
        }
        // First-occurrence rule: every body the pet may ever wear is
        // declared from the first frame, so an evolution never makes
        // the renderer re-upload the set.
        let mut paths: Vec<&str> = self.spec.line.iter().map(|s| s.glb.as_str()).collect();
        // The supporters' bodies too (slice 5): they are resident
        // from the first frame, never a mid-run first appearance.
        paths.extend(self.spec.supporters.iter().map(|s| s.glb.as_str()));
        // The festival crowd's bodies too (slice 7): the arena
        // gathers them mid-run by design, so they are declared
        // up front like everyone else.
        paths.extend(self.spec.audience.iter().map(|a| a.glb.as_str()));
        declare_walkers(&mut doc, &paths);
        declare_models(&mut doc, &[TREE, CRYSTAL]);
        // The shared particle layer (slice 9): the pool's
        // clouds ride every doc from the first frame — the
        // first-occurrence rule — refilled from the live
        // particles, so a burst never introduces anything the
        // first frame did not already declare.
        self.fx_pool.write_doc(&mut doc);
        let view = self.view();
        doc.cameras.push(WorldCamera {
            id: "camera:main".into(),
            kind: "camera".into(),
            name: "clearing".into(),
            position: view.eye,
            target: view.target,
            fov: view.fov,
            roll: 0.0,
        });
        doc.lights.push(light(
            0,
            "key",
            [3.0, 8.0, -2.0],
            [0.0, 0.0, 0.0],
            [0.95, 0.95, 0.9],
            1.25,
            30.0,
            false,
        ));
        self.doc = doc;
    }

    /// GAME: the camera — an angled, near-fixed diorama view that
    /// fits the clearing either way up.
    fn view(&self) -> View {
        let (w, h) = self.size.get();
        View::frame(
            [0.0, 0.55, 0.2],
            [0.0, 1.5, 1.6],
            44.0,
            &View::ground_box(-6.5, 6.5, -5.8, 5.8, 0.0),
            w / h.max(1.0),
        )
    }

    // ---- what the page reads

    pub fn state_value(&self) -> Value {
        let c = self.creature.as_ref();
        json!({
            "phase": self.flow.phase.name(),
            "mode": match self.mode {
                Mode::Meeting => "meeting",
                Mode::Home => "home",
                Mode::Acting => "acting",
                Mode::Evolution => "evolution",
                Mode::Summary => "summary",
                Mode::Tactics => "tactics",
                Mode::Bracket => "bracket",
                Mode::Battle => "battle",
                Mode::Result => "result",
                Mode::Shop => "shop",
                Mode::Graduation => "graduation",
                Mode::Graduates => "graduates",
                Mode::Event => "event",
                Mode::Meal => "meal",
                Mode::Skills => "skills",
                Mode::Tourney => "tourney",
                Mode::Status => "status",
                Mode::Camp => "camp",
            },
            "score": c.map(|c| c.total().max(0)).unwrap_or(0),
            "best": self.best_total,
            "death": "",
            "result": Value::Null,
            "has_save": c.is_some(),
            "name": c.map(|c| c.name.clone()),
            "generation": c.map(|c| c.generation),
            "graduates": c.map(|c| c.graduates.len()),
            "stage": c.map(|c| c.stage.index()),
            "week": c.map(|c| c.week),
            "money": c.map(|c| c.money),
            "rank": c.map(|c| c.rank.letter()),
            "tourney": c.map(|c| json!({
                "entries": c.tourney_entries, "wins": c.tourney_wins,
            })),
            "stats": c.map(|c| json!({
                "hp": c.stats.hp, "mp": c.stats.mp, "atk": c.stats.atk,
                "def": c.stats.def, "spc": c.stats.spc,
            })),
            "care": c.map(|c| json!({
                "hunger": c.care.hunger, "happiness": c.care.happiness,
                "fatigue": c.care.fatigue, "stress": c.care.stress,
                "loyalty": c.care.loyalty, "mistakes": c.care.mistakes,
            })),
            "skills": c.map(|c| c.skills.iter().map(|s| s.id()).collect::<Vec<_>>()),
            "techniques": c.map(|c| c.techniques.iter().map(|t| t.id()).collect::<Vec<_>>()),
            "camp": c.and_then(|c| c.camp.as_ref()).map(|camp| json!({
                "focus": match camp.focus {
                    Action::Marathon => "marathon",
                    Action::Meditate => "meditate",
                    Action::Sparring => "sparring",
                    Action::Magic => "magic",
                    Action::Rest => "rest",
                },
                "weeks_done": camp.weeks_done,
            })),
            "sp": c.map(|c| c.sp),
            "mood": c.map(|c| c.mood),
            "meal": c.map(|c| match c.meal {
                Meal::Basic => "basic",
                Meal::Mid => "mid",
                Meal::Premium => "premium",
            }),
            "pending_meal": c.map(|c| c.pending_meal),
            "plays_left": c.map(|c| self.spec.raising.play_per_week.saturating_sub(c.plays_this_week)),
            "placement": c.map(|c| c.placement(&self.spec.supporters)),
            "bonds": c.map(|c| c.bonds.clone()),
            "target": c.and_then(|c| c.target_at(&self.spec.targets)).map(|idx| json!({
                "week": self.spec.targets[idx].week,
                "kind": match self.spec.targets[idx].kind {
                    TargetKind::Open => "open",
                    TargetKind::Official => "official",
                    TargetKind::Festival => "festival",
                },
            })),
            "targets": c.map(|c| c.targets.iter().map(|t| match t {
                TargetState::Pending => "pending",
                TargetState::Achieved => "achieved",
                TargetState::Missed => "missed",
            }).collect::<Vec<_>>()),
            "goal": c.map(|c| match c.goal(&self.spec.targets, &self.spec.raising) {
                Goal::TargetNow(kind) => json!({"target_now": match kind {
                    TargetKind::Open => "open",
                    TargetKind::Official => "official",
                    TargetKind::Festival => "festival",
                }}),
                Goal::Graduation(n) => json!({"graduation_in": n}),
                Goal::ExamNow => json!("exam_now"),
                Goal::EvolutionClose => json!("evolution_close"),
                Goal::AnswerCall => json!("answer_call"),
                Goal::ExamIn(n) => json!({"exam_in": n}),
            }),
            "battle_speed": self.battle_speed,
        })
    }
}

fn hud_scale(w: f32, h: f32) -> f32 {
    (w.min(h) / 400.0).clamp(0.9, 2.6)
}

/// One control of the home screen (slice 6): a week action or
/// the free pat. One table drives both the drawing and the hit
/// test. (The skill panel left the grid for the tab bar.)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HomeAction {
    Act(Action),
    Play,
}

/// The tab bar's height, in hud units: the bar is pinned to the
/// bottom of every main screen, and the home layout stacks its
/// cards above it.
const TAB_H: f32 = 54.0;

/// The home layout (slice 6): the four trainings as a 2x2 grid
/// of large cards, with rest and the free pat as two smaller
/// secondary buttons under them, all stacked above the tab bar.
fn home_action_rects(w: f32, h: f32) -> [(HomeAction, [f32; 4]); 6] {
    let s = hud_scale(w, h);
    let gap = 8.0 * s;
    let x0 = 10.0;
    let card_w = (w - 2.0 * x0 - gap) / 2.0;
    let card_h = 94.0 * s;
    let sec_h = 46.0 * s;
    let sec_y = h - (TAB_H + 8.0) * s - sec_h;
    let row2_y = sec_y - gap - card_h;
    let row1_y = row2_y - gap - card_h;
    let cards = [
        Action::Marathon,
        Action::Meditate,
        Action::Sparring,
        Action::Magic,
    ];
    let mut out = [(HomeAction::Play, [0.0; 4]); 6];
    for (i, a) in cards.iter().enumerate() {
        let (cx, cy) = (
            x0 + (i % 2) as f32 * (card_w + gap),
            if i < 2 { row1_y } else { row2_y },
        );
        out[i] = (HomeAction::Act(*a), [cx, cy, card_w, card_h]);
    }
    out[4] = (HomeAction::Act(Action::Rest), [x0, sec_y, card_w, sec_h]);
    out[5] = (HomeAction::Play, [x0 + card_w + gap, sec_y, card_w, sec_h]);
    out
}

/// The slim header's tap target (slice 6): the whole band
/// across the top of the home screen opens the status view.
fn header_rect(w: f32, h: f32) -> [f32; 4] {
    let s = hud_scale(w, h);
    [0.0, 0.0, w, 56.0 * s]
}

/// The bottom tab bar (slice 6): five destinations, always on
/// the main screens. One table drives drawing and hit tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Home,
    Tourney,
    Shop,
    Skills,
    Record,
}

fn tab_rects(w: f32, h: f32) -> [(Tab, [f32; 4]); 5] {
    let s = hud_scale(w, h);
    let y = h - TAB_H * s;
    let tw = w / 5.0;
    let tabs = [Tab::Home, Tab::Tourney, Tab::Shop, Tab::Skills, Tab::Record];
    let mut out = [(Tab::Home, [0.0; 4]); 5];
    for (i, t) in tabs.iter().enumerate() {
        out[i] = (*t, [i as f32 * tw, y, tw, TAB_H * s]);
    }
    out
}

/// The tab a main screen lights up (the status view is a
/// detail page under the home and record tabs alike, so it
/// lights none).
fn active_tab(mode: Mode) -> Option<Tab> {
    match mode {
        Mode::Home | Mode::Acting => Some(Tab::Home),
        Mode::Tourney => Some(Tab::Tourney),
        Mode::Shop => Some(Tab::Shop),
        Mode::Skills => Some(Tab::Skills),
        Mode::Graduates => Some(Tab::Record),
        _ => None,
    }
}

/// The meeting-card buttons (change name / decide) and the panel
/// button (continue) — rects shared by drawing and hit tests.
fn card_rects(w: f32, h: f32) -> ([f32; 4], [f32; 4], [f32; 4]) {
    let s = hud_scale(w, h);
    let card_y = h * 0.46;
    let card_h = 252.0 * s;
    let by = card_y + card_h - 62.0 * s;
    let bw = (w - 48.0 - 3.0 * 12.0 * s) / 2.0;
    let change = [24.0 + 12.0 * s, by, bw, 46.0 * s];
    let decide = [24.0 + 12.0 * s + bw + 12.0 * s, by, bw, 46.0 * s];
    let cont = [w * 0.5 - 70.0 * s, by, 140.0 * s, 46.0 * s];
    (change, decide, cont)
}

/// The block summary's card and continue button (slice 6.1):
/// the summary's line count grew with the slices — the stat
/// gains, the belly line, the care line, and slice 5's two
/// target lines — past what the standard card holds, and the
/// last line landed on the button (Saka's device shot: the
/// next-target line under つづける）. Like the status /
/// bracket / record cards, this card hugs its content: the
/// standard height while the lines fit it, taller when they
/// do not, the button riding the card's bottom edge as
/// always. The panel is modal (any tap closes it), so the
/// button's rect is draw-only and moves with the card.
fn summary_rects(w: f32, h: f32, lines: usize) -> ([f32; 4], [f32; 4]) {
    let s = hud_scale(w, h);
    let need = 56.0 + lines as f32 * 24.0 + 66.0;
    let card_h = need.max(252.0) * s;
    let card = [24.0, h * 0.46, w - 48.0, card_h];
    let cont = [
        w * 0.5 - 70.0 * s,
        card[1] + card_h - 62.0 * s,
        140.0 * s,
        46.0 * s,
    ];
    (card, cont)
}

/// The event panel's choice buttons (slice 4), stacked inside
/// the standard card under the scene line.
fn event_rects(w: f32, h: f32, choices: usize) -> Vec<[f32; 4]> {
    let s = hud_scale(w, h);
    let card_y = h * 0.46;
    (0..choices)
        .map(|i| {
            [
                24.0 + 12.0 * s,
                card_y + 84.0 * s + i as f32 * 48.0 * s,
                w - 48.0 - 24.0 * s,
                42.0 * s,
            ]
        })
        .collect()
}

/// The tournament hall's two entries (slice 6): the prize cup
/// (the festival in its week) and the rank exam. The shop and
/// the graduates record left this row for the tab bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HomeBtn {
    Open,
    Official,
}

/// The tournament hall's card (slice 6): a standalone card in
/// the shop's language — title, the scenario targets' state as
/// two aligned rows on an inset strip, and the two entry
/// cards. Its height is fixed.
fn tourney_card(w: f32, h: f32) -> [f32; 4] {
    let s = hud_scale(w, h);
    [16.0, h * 0.15, w - 32.0, 272.0 * s]
}

/// The hall's two entry cards, stacked inside its card.
fn tourney_entry_rects(w: f32, h: f32) -> [(HomeBtn, [f32; 4]); 2] {
    let s = hud_scale(w, h);
    let card = tourney_card(w, h);
    let x = card[0] + 10.0 * s;
    let ew = card[2] - 20.0 * s;
    let eh = 64.0 * s;
    let y0 = card[1] + 100.0 * s;
    [
        (HomeBtn::Open, [x, y0, ew, eh]),
        (HomeBtn::Official, [x, y0 + eh + 10.0 * s, ew, eh]),
    ]
}

/// (card, back button) for the status view (slice 6): the card
/// holds the title, the stat / care panel the home screen used
/// to carry, a few standing lines (the month's meal, the
/// learned skills, the targets), and the way back. `extra` is
/// how many standing lines the creature has, so the card hugs
/// its content like the record's does.
fn status_rects(w: f32, h: f32, extra: usize) -> ([f32; 4], [f32; 4]) {
    let s = hud_scale(w, h);
    let content = 52.0 + 168.0 + extra as f32 * 21.0 + 60.0;
    let card = [16.0, h * 0.15, w - 32.0, content * s];
    let back = [
        w * 0.5 - 60.0 * s,
        card[1] + card[3] - 50.0 * s,
        120.0 * s,
        38.0 * s,
    ];
    (card, back)
}

/// The tactics panel's buttons: the three tactics in a row and the
/// cancel button under them, inside the standard card.
fn tactic_rects(w: f32, h: f32) -> ([(Tactic, [f32; 4]); 3], [f32; 4]) {
    let s = hud_scale(w, h);
    let card_y = h * 0.46;
    let card_h = 252.0 * s;
    let bw = (w - 48.0 - 24.0 * s - 2.0 * 8.0 * s) / 3.0;
    let y = card_y + card_h - 112.0 * s;
    let tactics = [Tactic::Attack, Tactic::Balanced, Tactic::Magic];
    let mut out = [(Tactic::Balanced, [0.0; 4]); 3];
    for (i, t) in tactics.iter().enumerate() {
        out[i] = (
            *t,
            [24.0 + 12.0 * s + i as f32 * (bw + 8.0 * s), y, bw, 46.0 * s],
        );
    }
    let cancel = [
        w * 0.5 - 60.0 * s,
        card_y + card_h - 54.0 * s,
        120.0 * s,
        40.0 * s,
    ];
    (out, cancel)
}

/// (card, item rows, close button) for the shop panel.
type ShopRects = ([f32; 4], [(ShopItem, [f32; 4]); 5], [f32; 4]);

/// The shop panel's card, its five item rows and its close button.
/// The card is taller than the standard panel card: the rows have
/// to fit. Rows are the buy buttons (buying applies at once).
/// (Food left the shop in slice 5 — the monthly meal choice is
/// the food purchase point now.)
fn shop_rects(w: f32, h: f32) -> ShopRects {
    let s = hud_scale(w, h);
    let card = [16.0, h * 0.24, w - 32.0, 372.0 * s];
    let mut rows = [(ShopItem::HpUp, [0.0; 4]); 5];
    for (i, item) in ShopItem::ALL.iter().enumerate() {
        rows[i] = (
            *item,
            [
                card[0] + 10.0 * s,
                card[1] + 62.0 * s + i as f32 * 40.0 * s,
                card[2] - 20.0 * s,
                36.0 * s,
            ],
        );
    }
    let close = [
        w * 0.5 - 60.0 * s,
        card[1] + card[3] - 48.0 * s,
        120.0 * s,
        38.0 * s,
    ];
    (card, rows, close)
}

/// (card, skill rows, close button) for the skill panel (slice 5):
/// the shop's shape with seven rows — one per skill. Slice 8
/// adds the technique section under them: the card rides
/// higher and grows with the learned techniques' rows (one
/// hint line while there are none), so the section never
/// reaches the close button at either phone size.
type SkillsRects = ([f32; 4], [(Skill, [f32; 4]); 7], [f32; 4]);

/// Where the technique section starts inside the skills card,
/// in design units from the card's top (slice 8).
fn technique_section_y() -> f32 {
    330.0
}

fn skills_rects(w: f32, h: f32, techniques: usize) -> SkillsRects {
    let s = hud_scale(w, h);
    let tech_rows = techniques.max(1) as f32;
    let card_h = technique_section_y() + 24.0 + tech_rows * 27.0 + 54.0;
    let card = [16.0, h * 0.10, w - 32.0, card_h * s];
    let mut rows = [(Skill::Renzoku, [0.0; 4]); 7];
    for (i, skill) in Skill::ALL.iter().enumerate() {
        rows[i] = (
            *skill,
            [
                card[0] + 10.0 * s,
                card[1] + 58.0 * s + i as f32 * 38.0 * s,
                card[2] - 20.0 * s,
                34.0 * s,
            ],
        );
    }
    let close = [
        w * 0.5 - 60.0 * s,
        card[1] + card[3] - 48.0 * s,
        120.0 * s,
        38.0 * s,
    ];
    (card, rows, close)
}

/// The camp panel's card (slice 8): one standalone card for
/// all four phases — select, departure, stay, return.
fn camp_card(w: f32, h: f32) -> [f32; 4] {
    let s = hud_scale(w, h);
    [16.0, h * 0.27, w - 32.0, 348.0 * s]
}

/// The camp select phase's four focus buttons, stacked in
/// the card under its header lines.
fn camp_focus_rects(w: f32, h: f32) -> [(Action, [f32; 4]); 4] {
    let s = hud_scale(w, h);
    let card = camp_card(w, h);
    let trainings = [
        Action::Marathon,
        Action::Meditate,
        Action::Sparring,
        Action::Magic,
    ];
    let mut out = [(Action::Marathon, [0.0; 4]); 4];
    for (i, a) in trainings.iter().enumerate() {
        out[i] = (
            *a,
            [
                card[0] + 10.0 * s,
                card[1] + 92.0 * s + i as f32 * 48.0 * s,
                card[2] - 20.0 * s,
                42.0 * s,
            ],
        );
    }
    out
}

/// The camp panel's bottom button: cancel on the select
/// phase, continue on departure and return.
fn camp_bottom_rect(w: f32, h: f32) -> [f32; 4] {
    let s = hud_scale(w, h);
    let card = camp_card(w, h);
    [
        w * 0.5 - 60.0 * s,
        card[1] + card[3] - 50.0 * s,
        120.0 * s,
        38.0 * s,
    ]
}

/// The home screen's camp entry (slice 8): a slim chip above
/// the training cards' left edge, shown at block boundaries.
fn camp_entry_rect(w: f32, h: f32) -> [f32; 4] {
    let s = hud_scale(w, h);
    let cards = home_action_rects(w, h);
    [10.0, cards[0].1[1] - 32.0 * s, 132.0 * s, 26.0 * s]
}

/// One technique row inside the skills card's technique
/// section (slice 8): name and effect, display only.
fn technique_row_rect(card: [f32; 4], i: usize, s: f32) -> [f32; 4] {
    [
        card[0] + 10.0 * s,
        card[1] + (technique_section_y() + 24.0 + i as f32 * 27.0) * s,
        card[2] - 20.0 * s,
        24.0 * s,
    ]
}

/// The meal panel's three choice buttons (slice 5), stacked
/// inside the standard card under its header.
fn meal_rects(w: f32, h: f32) -> [(Meal, [f32; 4]); 3] {
    let s = hud_scale(w, h);
    let card_y = h * 0.46;
    let mut out = [(Meal::Basic, [0.0; 4]); 3];
    for (i, meal) in Meal::ALL.iter().enumerate() {
        out[i] = (
            *meal,
            [
                24.0 + 12.0 * s,
                card_y + 76.0 * s + i as f32 * 48.0 * s,
                w - 48.0 - 24.0 * s,
                42.0 * s,
            ],
        );
    }
    out
}

/// The battle's cheer button (bottom right of the arena HUD).
fn cheer_rect(w: f32, h: f32) -> [f32; 4] {
    let s = hud_scale(w, h);
    [w - 10.0 - 140.0 * s, h - 70.0 * s, 140.0 * s, 56.0 * s]
}

/// The battle's speed and skip buttons (slice 4, bottom left of
/// the arena HUD, on the cheer button's row): (speed, skip).
fn battle_buttons(w: f32, h: f32) -> ([f32; 4], [f32; 4]) {
    let s = hud_scale(w, h);
    let y = h - 70.0 * s;
    (
        [10.0, y, 72.0 * s, 56.0 * s],
        [10.0 + 80.0 * s, y, 100.0 * s, 56.0 * s],
    )
}

/// Which line body a foe wears: the crawler under a total of
/// 100, the demon at or above it (the foe_stage rule).
fn foe_body_idx(foe: &Foe) -> usize {
    if foe.stats.total() >= 100 {
        2
    } else {
        1
    }
}

/// The bracket panel's card and its continue button (slice 2.6).
/// The card stands alone like the shop's: it is tall, and the
/// renderer draws every text after every quad, so the home panel
/// behind it would bleed through. Its height follows the bracket:
/// a header, a label and a line per match for each round, a
/// status line and the button.
fn bracket_rects(w: f32, h: f32, rounds: usize, matches: usize) -> ([f32; 4], [f32; 4]) {
    let s = hud_scale(w, h);
    let content = 64.0 + (rounds * 20 + matches * 21 + 30) as f32 + 62.0;
    let card = [16.0, h * 0.15, w - 32.0, content * s];
    let button = [
        w * 0.5 - 70.0 * s,
        card[1] + card[3] - 58.0 * s,
        140.0 * s,
        46.0 * s,
    ];
    (card, button)
}

/// The graduates record's card and close button (slice 3). Like
/// the bracket's, the card stands alone and its height follows
/// its content: a header, three lines per graduate shown (the
/// third is the slice-4 title), a line for the ones that did
/// not fit, and the button.
fn graduates_rects(w: f32, h: f32, shown: usize, overflow: bool) -> ([f32; 4], [f32; 4]) {
    let s = hud_scale(w, h);
    let content = 64.0 + (shown * 58) as f32 + if overflow { 24.0 } else { 0.0 } + 62.0;
    let card = [16.0, h * 0.15, w - 32.0, content * s];
    // Slice 6: the button row carries two buttons — the way
    // into the status view on the left, close on the right.
    let button = [
        w * 0.5 + 8.0 * s,
        card[1] + card[3] - 52.0 * s,
        120.0 * s,
        40.0 * s,
    ];
    (card, button)
}

/// The record card's status button (slice 6): the left half of
/// its button row, beside the close button `graduates_rects`
/// returns.
fn graduates_status_rect(w: f32, h: f32, shown: usize, overflow: bool) -> [f32; 4] {
    let s = hud_scale(w, h);
    let (card, close) = graduates_rects(w, h, shown, overflow);
    let _ = card;
    [w * 0.5 - 128.0 * s, close[1], 120.0 * s, 40.0 * s]
}

/// How many graduates the record card lists (the most recent;
/// the rest are counted on its overflow line).
const GRADUATES_SHOWN: usize = 8;

// ------------------------------------------------------------- the HUD ----

impl CreatureTamer {
    fn action_label(&self, action: Action) -> (&'static str, String) {
        let b = &self.spec.raising;
        match action {
            Action::Marathon => (
                self.tr("Marathon", "マラソン"),
                format!("HP +{}", b.marathon.gain.hp),
            ),
            Action::Meditate => (
                self.tr("Meditate", "めいそう"),
                format!("MP +{}", b.meditate.gain.mp),
            ),
            Action::Sparring => (
                self.tr("Sparring", "スパーリング"),
                format!(
                    "{}+{} {}+{}",
                    self.tr("ATK", "攻"),
                    b.sparring.gain.atk,
                    self.tr("DEF", "防"),
                    b.sparring.gain.def
                ),
            ),
            Action::Magic => (
                self.tr("Spirit drill", "せいれい修行"),
                format!("{}+{}", self.tr("SPC", "特"), b.magic.gain.spc),
            ),
            Action::Rest => (
                self.tr("Rest", "きゅうけい"),
                format!("{}{}", self.tr("Fatigue ", "つかれ"), b.rest.fatigue),
            ),
        }
    }

    /// A mood step's label (slice 5), worst to best. Only the
    /// label ever shows — the multiplier stays under the hood.
    fn mood_word(&self, mood: i32) -> &'static str {
        match mood.clamp(0, 4) {
            0 => self.tr("Drained", "ぐったり"),
            1 => self.tr("Low", "いまいち"),
            2 => self.tr("Normal", "ふつう"),
            3 => self.tr("Good", "好調"),
            _ => self.tr("Fired up", "絶好調"),
        }
    }

    /// A meal's display name (slice 5).
    fn meal_name(&self, meal: Meal) -> &'static str {
        match meal {
            Meal::Basic => self.tr("Everyday meal", "いつもの ごはん"),
            Meal::Mid => self.tr("Forest meal", "もりの ごはん"),
            Meal::Premium => self.tr("Feast", "ごちそう"),
        }
    }

    /// What a meal does, as one compact line for its button.
    fn meal_effect(&self, meal: Meal) -> String {
        let b = &self.spec.raising;
        match meal {
            Meal::Basic => self
                .tr("Free · a plain month", "無料 · ふつうの 1ヶ月")
                .to_string(),
            Meal::Mid => {
                if self.lang_ja {
                    format!(
                        "{}G · きぶん+{} · ストレス{} · のび+{}%",
                        b.meal_mid_price,
                        b.meal_mid_happiness,
                        b.meal_mid_stress,
                        b.meal_mid_gain_pct - 100
                    )
                } else {
                    format!(
                        "{}G · Mood +{} · Stress {} · Gains +{}%",
                        b.meal_mid_price,
                        b.meal_mid_happiness,
                        b.meal_mid_stress,
                        b.meal_mid_gain_pct - 100
                    )
                }
            }
            Meal::Premium => {
                if self.lang_ja {
                    format!(
                        "{}G · きぶん+{} · ストレス{} · やる気+{} · のび+{}%",
                        b.meal_premium_price,
                        b.meal_premium_happiness,
                        b.meal_premium_stress,
                        b.meal_premium_mood,
                        b.meal_premium_gain_pct - 100
                    )
                } else {
                    format!(
                        "{}G · Mood +{} · Stress {} · Spirit +{} · Gains +{}%",
                        b.meal_premium_price,
                        b.meal_premium_happiness,
                        b.meal_premium_stress,
                        b.meal_premium_mood,
                        b.meal_premium_gain_pct - 100
                    )
                }
            }
        }
    }

    /// Draw one home control (slice 6). A training is a large
    /// card: its name in the display face, the gain and the
    /// fatigue cost on one line, the failure chance in a warning
    /// colour whenever fatigue puts one on the table, and the
    /// supporters standing on it as a gold chip line. Rest and
    /// the free pat are the smaller secondary buttons under the
    /// cards, in the slate of the old grid's second row.
    fn draw_home_button(&self, list: &mut DrawList, rect: [f32; 4], btn: HomeAction, s: f32) {
        let [x, y, w, h] = rect;
        let Some(c) = &self.creature else { return };
        let b = &self.spec.raising;
        if let HomeAction::Act(action) = btn {
            if action.is_training() {
                round_panel(
                    list,
                    x,
                    y,
                    w,
                    h,
                    h * 0.16,
                    [44, 84, 60, 240],
                    [255, 255, 255, 50],
                    1.5,
                    (0.0, 2.0, 60),
                );
                // A slim accent bar in the training's own stat
                // colour down the card's left edge.
                let accent = match action {
                    Action::Marathon => [110, 220, 120, 255],
                    Action::Meditate => [110, 160, 255, 255],
                    Action::Sparring => [255, 150, 90, 255],
                    _ => [200, 140, 255, 255],
                };
                list.quads.push(Quad::round(
                    x + 5.0 * s,
                    y + 12.0 * s,
                    3.5 * s,
                    h - 24.0 * s,
                    1.75 * s,
                    accent,
                ));
                let (label, gain) = self.action_label(action);
                let sub = if self.lang_ja {
                    format!("{gain} · つかれ +{}", b.row(action).fatigue)
                } else {
                    format!("{gain} · Fatigue +{}", b.row(action).fatigue)
                };
                list.texts.push(
                    TextQuad::new(
                        label,
                        x + w * 0.5,
                        y + 9.0 * s,
                        16.5 * s,
                        [255, 255, 255, 255],
                    )
                    .aligned(TextAlign::Center)
                    .with_face(TextFace::Display),
                );
                list.texts.push(
                    TextQuad::new(
                        &sub,
                        x + w * 0.5,
                        y + 35.0 * s,
                        11.0 * s,
                        [215, 230, 205, 255],
                    )
                    .aligned(TextAlign::Center),
                );
                let mut ly = y + 55.0 * s;
                let fail = failure_chance(c.care.fatigue, b);
                if fail > 0 {
                    list.texts.push(
                        TextQuad::new(
                            &if self.lang_ja {
                                format!("失敗 {fail}%")
                            } else {
                                format!("Fail {fail}%")
                            },
                            x + w * 0.5,
                            ly,
                            11.5 * s,
                            [255, 150, 110, 255],
                        )
                        .aligned(TextAlign::Center),
                    );
                    ly += 19.0 * s;
                }
                let chips = c
                    .supporters_present(action, &self.spec.supporters)
                    .iter()
                    .filter_map(|i| self.spec.supporters.get(*i))
                    .map(|sup| {
                        if self.lang_ja {
                            sup.name_ja.as_str()
                        } else {
                            sup.name_en.as_str()
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(" · ");
                if !chips.is_empty() {
                    list.texts.push(
                        TextQuad::new(&chips, x + w * 0.5, ly, 10.5 * s, [255, 205, 92, 255])
                            .aligned(TextAlign::Center),
                    );
                }
                return;
            }
        }
        // The secondary buttons: rest and the free pat.
        round_panel(
            list,
            x,
            y,
            w,
            h,
            h * 0.32,
            [58, 60, 88, 238],
            [255, 255, 255, 50],
            1.5,
            (0.0, 2.0, 60),
        );
        let (label, sub) = match btn {
            HomeAction::Act(action) => {
                // Rest is the mood's friend: it buys a step back.
                let (label, sub) = self.action_label(action);
                (
                    label.to_string(),
                    format!("{sub} · {}", self.tr("Spirit +1 step", "やる気 +1")),
                )
            }
            HomeAction::Play => {
                let left = b.play_per_week.saturating_sub(c.plays_this_week);
                (
                    self.tr("Play", "あそぶ").to_string(),
                    if self.lang_ja {
                        format!("なつき+{} · あと{left}回", b.play_loyalty)
                    } else {
                        format!("Bond +{} · {left} left", b.play_loyalty)
                    },
                )
            }
        };
        list.texts.push(
            TextQuad::new(
                &label,
                x + w * 0.5,
                y + 5.0 * s,
                13.5 * s,
                [255, 255, 255, 255],
            )
            .aligned(TextAlign::Center),
        );
        list.texts.push(
            TextQuad::new(
                &sub,
                x + w * 0.5,
                y + 25.0 * s,
                10.0 * s,
                [215, 230, 205, 255],
            )
            .aligned(TextAlign::Center),
        );
    }

    /// Draw one tournament-hall entry card (slice 6): the cup
    /// (the festival in its week) or the exam, at the hall's
    /// large size — the label in the display face, the state
    /// line under it.
    fn draw_tourney_button(&self, list: &mut DrawList, rect: [f32; 4], btn: HomeBtn, s: f32) {
        let [x, y, w, h] = rect;
        let Some(c) = &self.creature else { return };
        let b = &self.spec.raising;
        let (label, sub, fill): (&str, String, [u8; 4]) = match btn {
            HomeBtn::Open => {
                // In the festival's week (slice 5) the cup entry
                // becomes the festival entry: the scenario target
                // is the week's whole point.
                if matches!(
                    c.target_at(&self.spec.targets),
                    Some(idx) if self.spec.targets[idx].kind == TargetKind::Festival
                ) {
                    (
                        self.tr("Forest Festival", "森の祭り"),
                        self.tr("The target is here!", "目標大会！").to_string(),
                        [150, 84, 40, 245],
                    )
                } else {
                    (
                        self.tr("Prize Cup", "賞金大会"),
                        format!(
                            "{} {}G",
                            self.tr("Prize", "賞金"),
                            b.open_prize[c.rank.index()]
                        ),
                        [104, 78, 38, 238],
                    )
                }
            }
            HomeBtn::Official => {
                if c.official_available() {
                    let sub = if c.rank == Rank::S {
                        self.tr("Title defense!", "防衛戦！").to_string()
                    } else if self.lang_ja {
                        format!("ランク{}へ！", c.rank.next().unwrap().letter())
                    } else {
                        format!("To rank {}!", c.rank.next().unwrap().letter())
                    };
                    (
                        self.tr("Rank Exam", "しょうだん しけん"),
                        sub,
                        [128, 88, 30, 245],
                    )
                } else {
                    let n = c.week_of_year() + c.weeks_until_official();
                    let sub = if self.lang_ja {
                        format!("つぎ {n}週目")
                    } else {
                        format!("Next: week {n}")
                    };
                    (
                        self.tr("Rank Exam", "しょうだん しけん"),
                        sub,
                        [70, 66, 60, 220],
                    )
                }
            }
        };
        round_panel(
            list,
            x,
            y,
            w,
            h,
            h * 0.24,
            fill,
            [255, 255, 255, 50],
            1.5,
            (0.0, 2.0, 60),
        );
        list.texts.push(
            TextQuad::new(
                label,
                x + w * 0.5,
                y + 10.0 * s,
                16.5 * s,
                [255, 255, 255, 255],
            )
            .aligned(TextAlign::Center)
            .with_face(TextFace::Display),
        );
        list.texts.push(
            TextQuad::new(
                &sub,
                x + w * 0.5,
                y + 38.0 * s,
                12.0 * s,
                [235, 228, 200, 255],
            )
            .aligned(TextAlign::Center),
        );
    }

    fn hearts(&self, n: i32) -> String {
        let n = n.clamp(0, 4) as usize;
        format!("{}{}", "♥".repeat(n), "♡".repeat(4 - n))
    }

    /// A growth stage's word, as the panels name it.
    fn stage_word(&self, stage: Stage) -> &'static str {
        match stage {
            Stage::Baby => self.tr("baby", "あかちゃん"),
            Stage::Young => self.tr("young", "若体"),
            Stage::Adult => self.tr("adult", "成体"),
        }
    }

    /// A nature band's label and colour (the home panel's row and
    /// the graduation summary share the wording).
    fn band_word(&self, band: NatureBand) -> (&'static str, [u8; 4]) {
        match band {
            NatureBand::Best => (self.tr("Best", "すごく ヨイ"), [255, 205, 92, 255]),
            NatureBand::Good => (self.tr("Good", "ヨイ"), [160, 235, 170, 255]),
            NatureBand::Neutral => (self.tr("Neutral", "ふつう"), [235, 240, 230, 255]),
            NatureBand::Bad => (self.tr("Bad", "ワル"), [245, 170, 120, 255]),
            NatureBand::Worst => (self.tr("Worst", "すごく ワル"), [225, 130, 210, 255]),
        }
    }

    /// The next goal's line (slice 4), worded for the goal
    /// strip under the header.
    fn goal_text(&self, c: &Creature) -> String {
        match c.goal(&self.spec.targets, &self.spec.raising) {
            Goal::TargetNow(TargetKind::Festival) => self
                .tr("Goal: win the Forest Festival!", "目標： 森の祭りで 優勝！")
                .to_string(),
            Goal::TargetNow(TargetKind::Official) => self
                .tr(
                    "Goal: pass the target exam!",
                    "目標： 目標の しょうだん しけんに 合格！",
                )
                .to_string(),
            Goal::TargetNow(TargetKind::Open) => self
                .tr(
                    "Goal: win the target Prize Cup!",
                    "目標： 目標の 賞金大会で 優勝！",
                )
                .to_string(),
            Goal::Graduation(n) => {
                if self.lang_ja {
                    format!("もくひょう： 卒業まで あと{n}週")
                } else {
                    format!("Goal: graduation in {n} weeks")
                }
            }
            Goal::ExamNow => self
                .tr(
                    "Goal: enter the rank exam!",
                    "もくひょう： しょうだん しけんに チャレンジ！",
                )
                .to_string(),
            Goal::EvolutionClose => self
                .tr(
                    "Goal: almost ready to evolve",
                    "もくひょう： しんかまで あと少し",
                )
                .to_string(),
            Goal::AnswerCall => self
                .tr(
                    "Goal: answer the call",
                    "もくひょう： よびかけに こたえよう",
                )
                .to_string(),
            Goal::ExamIn(n) => {
                if self.lang_ja {
                    format!("もくひょう： つぎの しけんまで あと{n}週")
                } else {
                    format!("Goal: {n} weeks to the next exam")
                }
            }
        }
    }

    /// The slim header (slice 6): one compact band — the name
    /// and its line on the left, the calendar and the purse on
    /// the right. Tapping the band opens the status view; the
    /// full stat / care panel lives there now, not here.
    fn draw_header(&self, list: &mut DrawList, w: f32, s: f32) {
        let Some(c) = &self.creature else { return };
        let stage = self.line_stage();
        round_panel(
            list,
            0.0,
            0.0,
            w,
            56.0 * s,
            0.0,
            [12, 18, 14, 178],
            [0, 0, 0, 0],
            0.0,
            (0.0, 0.0, 0),
        );
        list.texts.push(
            TextQuad::new(&c.name, 14.0, 6.0 * s, 19.0 * s, [255, 246, 220, 255])
                .with_face(TextFace::Display),
        );
        let stage_name = if self.lang_ja {
            &stage.name_ja
        } else {
            &stage.name_en
        };
        let stage_label = match c.stage {
            Stage::Baby => self.tr("baby", "あかちゃん"),
            Stage::Young => self.tr("young", "若体"),
            Stage::Adult => self.tr("adult", "成体"),
        };
        // The generation rides the stage line (slice 3), and
        // the mood (slice 5) rides it too — the header is where
        // the partner's state greets the tamer.
        let stage_line = if self.lang_ja {
            format!(
                "{stage_name} · {stage_label} · {}代目 · やる気 {}",
                c.generation,
                self.mood_word(c.mood)
            )
        } else {
            format!(
                "{stage_name} · {stage_label} · Gen {} · Spirit {}",
                c.generation,
                self.mood_word(c.mood)
            )
        };
        list.texts.push(TextQuad::new(
            &stage_line,
            14.0,
            32.0 * s,
            11.5 * s,
            [220, 228, 210, 230],
        ));
        let season = match c.season() {
            1 => self.tr("Summer", "夏"),
            2 => self.tr("Autumn", "秋"),
            3 => self.tr("Winter", "冬"),
            _ => self.tr("Spring", "春"),
        };
        let cal = if self.lang_ja {
            format!("{}年目 {}・{}週目", c.year(), season, c.week_of_year())
        } else {
            format!("Year {} · {} · Week {}", c.year(), season, c.week_of_year())
        };
        list.texts.push(
            TextQuad::new(&cal, w - 14.0, 9.0 * s, 13.5 * s, [255, 240, 200, 255])
                .aligned(TextAlign::Right),
        );
        // Rank, purse and SP, under the calendar.
        list.texts.push(
            TextQuad::new(
                &format!(
                    "{} {} · {}G · SP {}",
                    self.tr("Rank", "ランク"),
                    c.rank.letter(),
                    c.money,
                    c.sp
                ),
                w - 14.0,
                32.0 * s,
                12.0 * s,
                [255, 214, 140, 255],
            )
            .aligned(TextAlign::Right),
        );
    }

    /// The care strip (slice 6.1): the decision meters ride
    /// home again. Slice 6 hid the care panel in the status
    /// view, but fatigue is the meter a week is decided by —
    /// Saka: 「ステータスはうえに ほしいかも」「疲れが見えん」.
    /// So a slim band between the header and the goal strip
    /// carries the fatigue as a labelled mini
    /// bar with its number (the bar warms as the fatigue
    /// crosses the failure start, and again at the tired
    /// line), the belly as hearts where the balance enables
    /// hunger (slice 8: not in this game), and the stress as a small
    /// bar with its number. The full panel stays where slice 6
    /// put it, behind the header tap.
    fn draw_care_strip(&self, list: &mut DrawList, w: f32, s: f32) {
        let Some(c) = &self.creature else { return };
        let b = &self.spec.raising;
        round_panel(
            list,
            10.0,
            58.0 * s,
            w - 20.0,
            22.0 * s,
            11.0 * s,
            [14, 22, 16, 168],
            [255, 255, 255, 24],
            1.0,
            (0.0, 2.0, 40),
        );
        let ty = 63.5 * s;
        let label_col = [220, 228, 210, 230];
        // Fatigue, on the left: label, bar, number — the bar
        // and the number share the band colour of the moment.
        let f = c.care.fatigue;
        let fcol = if f >= b.tired_line {
            [240, 120, 90, 255]
        } else if f >= b.fail_start {
            [240, 190, 90, 255]
        } else {
            [150, 205, 150, 255]
        };
        list.texts.push(TextQuad::new(
            self.tr("Fatigue", "つかれ"),
            20.0,
            ty,
            11.0 * s,
            label_col,
        ));
        gauge(
            list,
            52.0 * s,
            66.0 * s,
            56.0 * s,
            6.0 * s,
            f as f32 / 100.0,
            fcol,
            [30, 34, 30, 200],
        );
        list.texts.push(
            TextQuad::new(&format!("{f}"), 116.0 * s, ty, 11.0 * s, fcol).aligned(TextAlign::Right),
        );
        // The belly, centred: the label and the hearts as a
        // pair. Slice 8: this game disables the part's hunger
        // meter, so the segment simply is not drawn — the
        // strip carries fatigue and stress alone.
        if b.hunger_enabled {
            list.texts.push(
                TextQuad::new(
                    self.tr("Belly", "おなか"),
                    w * 0.5 - 6.0,
                    ty,
                    11.0 * s,
                    label_col,
                )
                .aligned(TextAlign::Right),
            );
            list.texts.push(TextQuad::new(
                &self.hearts(c.care.hunger),
                w * 0.5 + 6.0,
                ty,
                11.0 * s,
                [255, 190, 200, 255],
            ));
        }
        // Stress, on the right: label, bar, number, the number
        // ending at the band's edge.
        let st = c.care.stress;
        list.texts.push(
            TextQuad::new(
                &format!("{st}"),
                w - 20.0,
                ty,
                11.0 * s,
                [255, 255, 255, 255],
            )
            .aligned(TextAlign::Right),
        );
        gauge(
            list,
            w - 76.0 * s,
            66.0 * s,
            40.0 * s,
            6.0 * s,
            st as f32 / 100.0,
            [240, 180, 90, 255],
            [30, 34, 30, 200],
        );
        list.texts.push(
            TextQuad::new(
                self.tr("Stress", "ストレス"),
                w - 84.0 * s,
                ty,
                11.0 * s,
                label_col,
            )
            .aligned(TextAlign::Right),
        );
    }

    /// The goal strip (slice 6): a slim band under the care
    /// strip carrying the next goal. The week's call takes the
    /// slot over, as the bubble always did — since slice 5 the
    /// only call is loneliness, answered by the free pat.
    fn draw_goal_strip(&self, list: &mut DrawList, w: f32, s: f32) {
        let Some(c) = &self.creature else { return };
        if c.call == Some(Call::Lonely) && !c.call_answered {
            let text = self.tr(
                "Lonely… (answer with a pat)",
                "さびしい…（あそぶで こたえよう）",
            );
            let bw = w * 0.78;
            round_panel(
                list,
                (w - bw) * 0.5,
                84.0 * s,
                bw,
                26.0 * s,
                13.0 * s,
                [255, 250, 230, 235],
                [0, 0, 0, 0],
                0.0,
                (0.0, 2.0, 50),
            );
            list.texts.push(
                TextQuad::new(text, w * 0.5, 89.0 * s, 13.0 * s, [60, 50, 30, 255])
                    .aligned(TextAlign::Center),
            );
            return;
        }
        if matches!(
            self.mode,
            Mode::Home | Mode::Acting | Mode::Evolution | Mode::Summary
        ) {
            round_panel(
                list,
                10.0,
                84.0 * s,
                w - 20.0,
                26.0 * s,
                13.0 * s,
                [14, 22, 16, 168],
                [255, 255, 255, 24],
                1.0,
                (0.0, 2.0, 40),
            );
            list.texts.push(
                TextQuad::new(
                    &self.goal_text(c),
                    w * 0.5,
                    90.0 * s,
                    12.5 * s,
                    [190, 230, 190, 255],
                )
                .aligned(TextAlign::Center),
            );
        }
    }

    /// The stat / care panel (slices 1–5's home wall, the
    /// status view's body since slice 6): the five stat bars
    /// and the nature band on the left, the care hearts and
    /// meters on the right. The rows share one rhythm and the
    /// numbers line up in right-aligned columns; a hairline
    /// divides the two halves. Drawn directly on the status
    /// card — no second frame inside it. Returns the height.
    fn draw_status_panel(
        &self,
        list: &mut DrawList,
        c: &Creature,
        px: f32,
        py: f32,
        pw: f32,
        s: f32,
    ) -> f32 {
        let ph = 158.0 * s;
        let col_w = (pw - 24.0 * s) / 2.0;
        list.quads.push(Quad::round(
            px + 16.0 * s + col_w,
            py + 8.0 * s,
            1.5 * s,
            ph - 16.0 * s,
            0.75 * s,
            [255, 255, 255, 28],
        ));
        let stats: [(&str, i32, [u8; 4]); 5] = [
            ("HP", c.stats.hp, [110, 220, 120, 255]),
            ("MP", c.stats.mp, [110, 160, 255, 255]),
            (self.tr("ATK", "攻撃"), c.stats.atk, [255, 150, 90, 255]),
            (self.tr("DEF", "防御"), c.stats.def, [170, 180, 200, 255]),
            (
                self.tr("SPC", "とくしゅ"),
                c.stats.spc,
                [200, 140, 255, 255],
            ),
        ];
        for (i, (label, v, col)) in stats.iter().enumerate() {
            let x = px + 12.0 * s;
            let y = py + 10.0 * s + i as f32 * 29.0 * s;
            list.texts
                .push(TextQuad::new(label, x, y, 13.0 * s, [235, 240, 230, 255]));
            gauge(
                list,
                x + 44.0 * s,
                y + 3.0 * s,
                col_w - 76.0 * s,
                8.0 * s,
                *v as f32 / 99.0,
                *col,
                [30, 34, 30, 200],
            );
            list.texts.push(
                TextQuad::new(
                    &format!("{v}"),
                    x + col_w - 26.0 * s,
                    y - 1.0 * s,
                    13.0 * s,
                    [255, 255, 255, 255],
                )
                .aligned(TextAlign::Right),
            );
        }
        // Personality (slice 2.5): the nature band, in the sixth
        // row the stat side leaves free (the care side's sixth
        // row is the bond meter). Only the band is shown — the
        // raw number stays hidden, as in MF2.
        {
            let band = nature_band(c.nature_shown(&self.spec.raising));
            let (label, col) = self.band_word(band);
            let x = px + 12.0 * s;
            let y = py + 10.0 * s + 5.0 * 29.0 * s;
            list.texts.push(TextQuad::new(
                self.tr("Nature", "性格"),
                x,
                y,
                12.5 * s,
                [235, 240, 230, 255],
            ));
            list.texts.push(
                TextQuad::new(label, x + col_w - 12.0 * s, y - 1.0 * s, 12.5 * s, col)
                    .aligned(TextAlign::Right),
            );
        }
        let cx = px + 12.0 * s + col_w + 8.0 * s;
        // The belly row rides only where the balance enables
        // hunger (slice 8: this game does not).
        let mut care_rows: Vec<(&str, String)> = Vec::new();
        if self.spec.raising.hunger_enabled {
            care_rows.push((self.tr("Belly", "おなか"), self.hearts(c.care.hunger)));
        }
        care_rows.push((self.tr("Mood", "きぶん"), self.hearts(c.care.happiness)));
        care_rows.push((
            self.tr("Care misses", "ケアミス"),
            format!("{}", c.care.mistakes),
        ));
        let care_rows = care_rows.as_slice();
        for (i, (label, val)) in care_rows.iter().enumerate() {
            let y = py + 10.0 * s + i as f32 * 29.0 * s;
            list.texts
                .push(TextQuad::new(label, cx, y, 12.5 * s, [235, 240, 230, 255]));
            list.texts.push(
                TextQuad::new(
                    val,
                    cx + col_w - 12.0 * s,
                    y,
                    13.0 * s,
                    [255, 190, 200, 255],
                )
                .aligned(TextAlign::Right),
            );
        }
        let meters: [(&str, i32, [u8; 4]); 3] = [
            (
                self.tr("Fatigue", "つかれ"),
                c.care.fatigue,
                [240, 120, 110, 255],
            ),
            (
                self.tr("Stress", "ストレス"),
                c.care.stress,
                [240, 180, 90, 255],
            ),
            (
                self.tr("Bond", "なつき"),
                c.care.loyalty,
                [255, 150, 200, 255],
            ),
        ];
        for (i, (label, v, col)) in meters.iter().enumerate() {
            let y = py + 10.0 * s + (3 + i) as f32 * 29.0 * s;
            list.texts
                .push(TextQuad::new(label, cx, y, 12.5 * s, [235, 240, 230, 255]));
            gauge(
                list,
                cx + 52.0 * s,
                y + 3.0 * s,
                col_w - 84.0 * s,
                8.0 * s,
                *v as f32 / 100.0,
                *col,
                [30, 34, 30, 200],
            );
            list.texts.push(
                TextQuad::new(
                    &format!("{v}"),
                    cx + col_w - 12.0 * s,
                    y - 1.0 * s,
                    12.5 * s,
                    [255, 255, 255, 255],
                )
                .aligned(TextAlign::Right),
            );
        }
        ph
    }

    /// The home screen (slice 6): the slim header, the care
    /// strip (slice 6.1), the goal strip, the clearing with the
    /// partner and its supporters, and the action area — four
    /// training cards, rest and the free pat, and the month's
    /// meal as a small line above the cards. The toast and the
    /// standing lines (the learned skills, a young heir's
    /// inherited factors) float at the top of the clearing,
    /// under the strips.
    fn hud_home(&self, list: &mut DrawList, w: f32, h: f32, s: f32) {
        let Some(c) = &self.creature else { return };
        self.draw_header(list, w, s);
        self.draw_care_strip(list, w, s);
        self.draw_goal_strip(list, w, s);
        // The toast slot: what the last action did, or — while
        // it is quiet — the standing lines. Under the modal
        // panels (tactics, the ceremony) the slot is suppressed
        // outright, as it was when it hung under the stat panel.
        if !matches!(
            self.mode,
            Mode::Tactics
                | Mode::Bracket
                | Mode::Shop
                | Mode::Graduation
                | Mode::Graduates
                | Mode::Meal
                | Mode::Skills
        ) {
            let mut lines: Vec<(String, f32, [u8; 4])> = Vec::new();
            if self.pet_t > 0.0 {
                if let Some(note) = &self.pet_note {
                    lines.push((note.clone(), 14.0, [255, 190, 210, 255]));
                }
            }
            if lines.is_empty() && self.toast_t > 0.0 {
                if let Some(o) = &self.last {
                    if o.great {
                        // The great-success banner: gold, a size up,
                        // the gains line stacks underneath it.
                        lines.push((
                            self.tr("GREAT SUCCESS!", "大成功！").into(),
                            17.0,
                            [255, 205, 92, 255],
                        ));
                    }
                    let mut line = String::new();
                    let d = &o.deltas;
                    for (label, v) in [
                        ("HP", d.hp),
                        ("MP", d.mp),
                        (self.tr("ATK", "攻"), d.atk),
                        (self.tr("DEF", "防"), d.def),
                        (self.tr("SPC", "特"), d.spc),
                    ] {
                        if v != 0 {
                            line += &format!("{label} +{v}  ");
                        }
                    }
                    if o.forced_rest {
                        line = self
                            .tr(
                                "Too tired — the week became a rest",
                                "つかれすぎ… この週は 休養した",
                            )
                            .into();
                    } else if o.failed {
                        line = self
                            .tr(
                                "It failed… no gains this week",
                                "失敗… この週は のびなかった",
                            )
                            .into();
                    } else if o.slack && o.deltas.total() > 0 {
                        line +=
                            self.tr(" (slacked off: gains halved)", "（ズルした… 効果はんぶん）");
                    } else if o.tired && !o.great && o.deltas.total() > 0 {
                        line += self.tr("(tired: gains halved)", "（つかれて 効果はんぶん）");
                    }
                    if o.hungry && !o.failed && !o.forced_rest && o.deltas.total() > 0 {
                        line +=
                            self.tr(" (hungry: gains blunted)", "（おなかが すいて 効果ダウン）");
                    }
                    if !line.is_empty() {
                        lines.push((line, 14.5, [255, 244, 200, 255]));
                    }
                    if o.sp_gained > 0 {
                        lines.push((format!("SP +{}", o.sp_gained), 13.5, [170, 220, 255, 255]));
                    }
                    if o.mistake {
                        lines.push((
                            self.tr(
                                "The call went unanswered… care miss +1",
                                "よびかけに こたえられなかった… ケアミス +1",
                            )
                            .into(),
                            12.5,
                            [255, 170, 150, 255],
                        ));
                    }
                }
            }
            if lines.is_empty()
                && matches!(
                    self.mode,
                    Mode::Home | Mode::Acting | Mode::Evolution | Mode::Summary
                )
            {
                if !c.skills.is_empty() {
                    let names = c
                        .skills
                        .iter()
                        .map(|sk| self.skill_name(*sk))
                        .collect::<Vec<_>>()
                        .join(" · ");
                    lines.push((
                        if self.lang_ja {
                            format!("スキル： {names}")
                        } else {
                            format!("Skills: {names}")
                        },
                        12.5,
                        [200, 200, 235, 255],
                    ));
                }
                if c.stage == Stage::Baby && c.generation > 1 {
                    if let Some(g) = c.graduates.last() {
                        lines.push((
                            if self.lang_ja {
                                format!("うけついだ ちから： {}", self.chips_line(g))
                            } else {
                                format!("Inherited: {}", self.chips_line(g))
                            },
                            12.5,
                            [255, 214, 140, 255],
                        ));
                    }
                }
            }
            // Four lines worst case (a great success that paid SP
            // on a missed call): 116 / 138 / 157 / 175 in s units
            // (slice 6.1: the care strip took the band above) —
            // clear of the goal strip and of the modal cards at
            // 0.46*h far below.
            let mut y = 116.0 * s;
            for (text, size, col) in &lines {
                list.texts.push(
                    TextQuad::new(text, w * 0.5, y, size * s, *col).aligned(TextAlign::Center),
                );
                y += (size + 5.0) * s;
            }
        }
        // The controls (home only; while acting, a caption instead).
        if self.mode == Mode::Home {
            // The month's meal, a small line above the cards.
            let cards = home_action_rects(w, h);
            list.texts.push(
                TextQuad::new(
                    &if self.lang_ja {
                        format!("ごはん： {}", self.meal_name(c.meal))
                    } else {
                        format!("Meal: {}", self.meal_name(c.meal))
                    },
                    w - 14.0,
                    cards[0].1[1] - 22.0 * s,
                    11.0 * s,
                    [220, 228, 210, 220],
                )
                .aligned(TextAlign::Right),
            );
            // The camp entry (slice 8): at a block boundary
            // the whole block can become a camp instead.
            if c.week % 4 == 0 && c.camp.is_none() {
                let rect = camp_entry_rect(w, h);
                round_panel(
                    list,
                    rect[0],
                    rect[1],
                    rect[2],
                    rect[3],
                    8.0 * s,
                    [62, 44, 30, 235],
                    [255, 205, 92, 60],
                    1.0,
                    (0.0, 2.0, 40),
                );
                list.texts.push(
                    TextQuad::new(
                        &if self.lang_ja {
                            format!("合宿 {}G", self.spec.raising.camp_fee)
                        } else {
                            format!("Camp {}G", self.spec.raising.camp_fee)
                        },
                        rect[0] + rect[2] * 0.5,
                        rect[1] + 6.0 * s,
                        12.0 * s,
                        [255, 220, 140, 255],
                    )
                    .aligned(TextAlign::Center),
                );
            }
            for (btn, rect) in cards {
                self.draw_home_button(list, rect, btn, s);
            }
        } else if self.mode == Mode::Acting {
            if let Some(action) = self.pending {
                let (label, _) = self.action_label(action);
                list.texts.push(
                    TextQuad::new(
                        &format!("{label}…"),
                        w * 0.5,
                        h - 60.0 * s,
                        17.0 * s,
                        [255, 250, 230, 255],
                    )
                    .aligned(TextAlign::Center),
                );
            }
        }
    }

    /// The status view's standing lines (slice 6): the month's
    /// meal, the learned skills when there are any, and the
    /// scenario targets' count. Shared by the drawing and the
    /// hit test (the card's height follows their count).
    fn status_extra_lines(&self, c: &Creature) -> Vec<String> {
        let mut extra: Vec<String> = vec![if self.lang_ja {
            format!("ごはん： {}", self.meal_name(c.meal))
        } else {
            format!("Meal: {}", self.meal_name(c.meal))
        }];
        if !c.skills.is_empty() {
            let names = c
                .skills
                .iter()
                .map(|sk| self.skill_name(*sk))
                .collect::<Vec<_>>()
                .join(" · ");
            extra.push(if self.lang_ja {
                format!("スキル： {names}")
            } else {
                format!("Skills: {names}")
            });
        }
        if !c.techniques.is_empty() {
            let names = c
                .techniques
                .iter()
                .map(|t| self.technique_name(*t))
                .collect::<Vec<_>>()
                .join(" · ");
            extra.push(if self.lang_ja {
                format!("わざ： {names}")
            } else {
                format!("Techniques: {names}")
            });
        }
        let hit = c
            .targets
            .iter()
            .filter(|t| **t == TargetState::Achieved)
            .count();
        extra.push(if self.lang_ja {
            format!("目標： {hit}/{} 達成", self.spec.targets.len())
        } else {
            format!("Targets: {hit}/{} achieved", self.spec.targets.len())
        });
        extra
    }

    /// The status view (slice 6): the stat / care panel on a
    /// standalone card in the shop's language, with the month's
    /// meal, the learned skills and the scenario targets as
    /// standing lines, and the way back. Reached from the
    /// header and from the record card.
    fn hud_status(&self, list: &mut DrawList, w: f32, h: f32, s: f32) {
        let Some(c) = &self.creature else { return };
        let extra = self.status_extra_lines(c);
        let (card, back) = status_rects(w, h, extra.len());
        round_panel(
            list,
            card[0],
            card[1],
            card[2],
            card[3],
            14.0 * s,
            [14, 18, 26, 242],
            [255, 255, 255, 46],
            1.0,
            (0.0, 4.0, 70),
        );
        let cx = w * 0.5;
        list.texts.push(
            TextQuad::new(
                self.tr("Status", "ステータス"),
                cx,
                card[1] + 14.0 * s,
                19.0 * s,
                [255, 240, 200, 255],
            )
            .aligned(TextAlign::Center)
            .with_face(TextFace::Display),
        );
        let panel_y = card[1] + 48.0 * s;
        let ph =
            self.draw_status_panel(list, c, card[0] + 10.0 * s, panel_y, card[2] - 20.0 * s, s);
        let mut y = panel_y + ph + 12.0 * s;
        for line in &extra {
            list.texts.push(
                TextQuad::new(line, cx, y, 12.5 * s, [220, 228, 210, 255])
                    .aligned(TextAlign::Center),
            );
            y += 21.0 * s;
        }
        self.card_button(list, back, self.tr("Back", "もどる"), s, false);
    }

    /// The tournament hall (slice 6): the cup and the exam as
    /// large entry cards on a standalone card, with the
    /// scenario targets' state above them.
    fn hud_tourney(&self, list: &mut DrawList, w: f32, h: f32, s: f32) {
        let Some(c) = &self.creature else { return };
        let card = tourney_card(w, h);
        round_panel(
            list,
            card[0],
            card[1],
            card[2],
            card[3],
            14.0 * s,
            [14, 18, 26, 242],
            [255, 255, 255, 46],
            1.0,
            (0.0, 4.0, 70),
        );
        let cx = w * 0.5;
        list.texts.push(
            TextQuad::new(
                self.tr("Tournaments", "大会"),
                cx,
                card[1] + 14.0 * s,
                19.0 * s,
                [255, 240, 200, 255],
            )
            .aligned(TextAlign::Center)
            .with_face(TextFace::Display),
        );
        // The scenario targets (slice 5) as two aligned rows on
        // an inset strip: labels on the left, the numbers lined
        // up on the right — the count so far, and the next one
        // still to come.
        let hit = c
            .targets
            .iter()
            .filter(|t| **t == TargetState::Achieved)
            .count();
        round_panel(
            list,
            card[0] + 10.0 * s,
            card[1] + 42.0 * s,
            card[2] - 20.0 * s,
            48.0 * s,
            8.0 * s,
            [24, 30, 36, 150],
            [255, 255, 255, 20],
            1.0,
            (0.0, 0.0, 0),
        );
        let lx = card[0] + 22.0 * s;
        let rx = card[0] + card[2] - 22.0 * s;
        list.texts.push(TextQuad::new(
            self.tr("Targets", "目標"),
            lx,
            card[1] + 49.0 * s,
            12.5 * s,
            [190, 205, 190, 255],
        ));
        list.texts.push(
            TextQuad::new(
                &if self.lang_ja {
                    format!("{hit}/{} 達成", self.spec.targets.len())
                } else {
                    format!("{hit}/{} achieved", self.spec.targets.len())
                },
                rx,
                card[1] + 49.0 * s,
                12.5 * s,
                [235, 240, 230, 255],
            )
            .aligned(TextAlign::Right),
        );
        let next = c.next_target(&self.spec.targets).map(|idx| {
            let def = &self.spec.targets[idx];
            if self.lang_ja {
                format!("{}週 {}", def.week, def.label_ja)
            } else {
                format!("Week {} {}", def.week, def.label_en)
            }
        });
        list.texts.push(TextQuad::new(
            self.tr("Next target", "つぎの目標"),
            lx,
            card[1] + 70.0 * s,
            12.5 * s,
            [190, 205, 190, 255],
        ));
        list.texts.push(
            TextQuad::new(
                next.as_deref().unwrap_or(self.tr("None", "なし")),
                rx,
                card[1] + 70.0 * s,
                12.5 * s,
                [235, 240, 230, 255],
            )
            .aligned(TextAlign::Right),
        );
        for (btn, rect) in tourney_entry_rects(w, h) {
            self.draw_tourney_button(list, rect, btn, s);
        }
    }

    /// The bottom tab bar (slice 6), drawn over the main
    /// screens: five destinations, the current one lit with a
    /// brighter fill and a gold rule on top.
    fn draw_tabs(&self, list: &mut DrawList, w: f32, h: f32, s: f32) {
        let active = active_tab(self.mode);
        list.quads.push(Quad::round(
            0.0,
            h - TAB_H * s,
            w,
            TAB_H * s,
            0.0,
            [10, 15, 12, 242],
        ));
        // A hairline rule on the bar's top edge, so the bar
        // reads as one designed navigation zone, not a shadow.
        list.quads.push(Quad::round(
            0.0,
            h - TAB_H * s,
            w,
            1.5 * s,
            0.0,
            [255, 255, 255, 42],
        ));
        for (tab, rect) in tab_rects(w, h) {
            let [x, y, tw, th] = rect;
            if active == Some(tab) {
                list.quads.push(Quad::round(
                    x + 4.0 * s,
                    y + 5.0 * s,
                    tw - 8.0 * s,
                    th - 10.0 * s,
                    10.0 * s,
                    [38, 54, 40, 255],
                ));
                list.quads.push(Quad::round(
                    x + tw * 0.5 - 14.0 * s,
                    y,
                    28.0 * s,
                    3.0 * s,
                    1.5 * s,
                    [255, 205, 92, 255],
                ));
            }
            // A small diamond mark in the tab's own colour
            // above its label — the old button row's fills,
            // kept as the destinations' identities.
            let mark = match tab {
                Tab::Home => [110, 220, 120, 255],
                Tab::Tourney => [240, 190, 90, 255],
                Tab::Shop => [110, 190, 220, 255],
                Tab::Skills => [170, 220, 255, 255],
                Tab::Record => [200, 160, 255, 255],
            };
            list.quads.push(Quad::round(
                x + tw * 0.5 - 3.0 * s,
                y + 9.0 * s,
                6.0 * s,
                6.0 * s,
                1.5 * s,
                mark,
            ));
            let label = match tab {
                Tab::Home => self.tr("Home", "ホーム"),
                Tab::Tourney => self.tr("Cups", "大会"),
                Tab::Shop => self.tr("Shop", "お店"),
                Tab::Skills => self.tr("Skills", "スキル"),
                Tab::Record => self.tr("Record", "記録"),
            };
            list.texts.push(
                TextQuad::new(
                    label,
                    x + tw * 0.5,
                    y + 24.0 * s,
                    12.5 * s,
                    if active == Some(tab) {
                        [255, 246, 220, 255]
                    } else {
                        [196, 206, 196, 255]
                    },
                )
                .aligned(TextAlign::Center),
            );
        }
    }

    /// A centred card used by the meeting, evolution and summary
    /// screens. Returns the card's rect.
    fn card(&self, list: &mut DrawList, w: f32, h: f32, s: f32) -> [f32; 4] {
        let rect = [24.0, h * 0.46, w - 48.0, 252.0 * s];
        round_panel(
            list,
            rect[0],
            rect[1],
            rect[2],
            rect[3],
            14.0 * s,
            [14, 18, 26, 238],
            [255, 255, 255, 46],
            1.0,
            (0.0, 4.0, 70),
        );
        rect
    }

    fn card_button(&self, list: &mut DrawList, rect: [f32; 4], label: &str, s: f32, primary: bool) {
        let [x, y, w, h] = rect;
        let fill = if primary {
            [70, 130, 84, 255]
        } else {
            [52, 58, 78, 255]
        };
        round_panel(
            list,
            x,
            y,
            w,
            h,
            h * 0.4,
            fill,
            [255, 255, 255, 50],
            1.5,
            (0.0, 2.0, 50),
        );
        list.texts.push(
            TextQuad::new(
                label,
                x + w * 0.5,
                y + (h - 15.0 * s) * 0.5,
                15.0 * s,
                [255, 255, 255, 255],
            )
            .aligned(TextAlign::Center),
        );
    }

    fn hud_meeting(&self, list: &mut DrawList, w: f32, h: f32, s: f32) {
        let card = self.card(list, w, h, s);
        let cx = w * 0.5;
        // After a graduation the meeting is a rebirth (slice 3):
        // the infant by the great tree carries the graduated
        // partner's heart.
        let rebirth = self.legacy.is_some();
        list.texts.push(
            TextQuad::new(
                if rebirth {
                    self.tr("Reborn", "うまれかわり")
                } else {
                    self.tr("A lost little one", "もりの まいご")
                },
                cx,
                card[1] + 16.0 * s,
                20.0 * s,
                [255, 240, 200, 255],
            )
            .aligned(TextAlign::Center)
            .with_face(TextFace::Display),
        );
        let body: Vec<&str> = if rebirth {
            if self.lang_ja {
                vec![
                    "大樹の ねもとで、あかちゃんを みつけた。",
                    "まえの あいぼうの 心を かんじる…",
                    "この子は、あの子の うまれかわり かもしれない。",
                    "また いっしょに すごそう。",
                ]
            } else {
                vec![
                    "By the great tree's roots, you found a baby.",
                    "You can feel your old partner's heart in it…",
                    "This little one may be their reincarnation.",
                    "Begin again, together.",
                ]
            }
        } else if self.lang_ja {
            vec![
                "大樹の もりで、まいごの あかちゃんを みつけた。",
                "よどみが ちかづく もりを まもるには、",
                "心を かよわせた あいぼうが ひつようだ。",
                "この子を、むらで そだてよう。",
            ]
        } else {
            vec![
                "You found a lost baby by the great tree.",
                "To guard the forest against the Murk,",
                "it needs a partner whose heart it knows.",
                "Raise this little one in the village.",
            ]
        };
        for (i, line) in body.iter().enumerate() {
            list.texts.push(
                TextQuad::new(
                    line,
                    cx,
                    card[1] + 52.0 * s + i as f32 * 21.0 * s,
                    13.5 * s,
                    [228, 234, 224, 255],
                )
                .aligned(TextAlign::Center),
            );
        }
        // The rebirth meeting names what the child carries
        // (slice 4): the graduated partner's factor chips — the
        // visible shape of the slice-3 inheritance.
        if rebirth {
            if let Some(old) = &self.legacy {
                let grad = old.graduate(&self.spec.raising);
                list.texts.push(
                    TextQuad::new(
                        &if self.lang_ja {
                            format!("うけついだ ちから： {}", self.chips_line(&grad))
                        } else {
                            format!("Inherited power: {}", self.chips_line(&grad))
                        },
                        cx,
                        card[1] + 140.0 * s,
                        12.5 * s,
                        [255, 214, 140, 255],
                    )
                    .aligned(TextAlign::Center),
                );
            }
        }
        list.texts.push(
            TextQuad::new(
                &format!("{}: {}", self.tr("Name", "なまえ"), self.offered_name()),
                cx,
                card[1] + 162.0 * s,
                19.0 * s,
                [255, 255, 255, 255],
            )
            .aligned(TextAlign::Center),
        );
        let (change, decide, _) = card_rects(w, h);
        self.card_button(list, change, self.tr("Change", "かえる"), s, false);
        self.card_button(list, decide, self.tr("Decide", "けってい"), s, true);
    }

    fn hud_evolution(&self, list: &mut DrawList, w: f32, h: f32, s: f32) {
        // The flash.
        if self.flash > 0.0 {
            let a = (self.flash / 1.4 * 190.0) as u8;
            list.quads
                .push(Quad::round(0.0, 0.0, w, h, 0.0, [255, 250, 220, a]));
        }
        let card = self.card(list, w, h, s);
        let cx = w * 0.5;
        let stage = self.line_stage();
        let stage_name = if self.lang_ja {
            &stage.name_ja
        } else {
            &stage.name_en
        };
        list.texts.push(
            TextQuad::new(
                self.tr("Evolution!", "しんか！"),
                cx,
                card[1] + 22.0 * s,
                26.0 * s,
                [255, 230, 150, 255],
            )
            .aligned(TextAlign::Center)
            .with_face(TextFace::Display),
        );
        let name = self
            .creature
            .as_ref()
            .map(|c| c.name.as_str())
            .unwrap_or("");
        let line = if self.lang_ja {
            format!("{name} は {stage_name}に なった！")
        } else {
            format!("{name} became a {stage_name}!")
        };
        list.texts.push(
            TextQuad::new(
                &line,
                cx,
                card[1] + 76.0 * s,
                16.0 * s,
                [255, 255, 255, 255],
            )
            .aligned(TextAlign::Center),
        );
        let (_, _, cont) = card_rects(w, h);
        self.card_button(list, cont, self.tr("Hooray!", "やったー"), s, true);
    }

    fn hud_summary(&self, list: &mut DrawList, w: f32, h: f32, s: f32) {
        let cx = w * 0.5;
        let Some(c) = &self.creature else { return };
        let g = self.block.unwrap_or_default();
        let mut lines: Vec<String> = Vec::new();
        for (label, v) in [
            ("HP", g.hp),
            ("MP", g.mp),
            (self.tr("ATK", "攻撃"), g.atk),
            (self.tr("DEF", "防御"), g.def),
            (self.tr("SPC", "とくしゅ"), g.spc),
        ] {
            if v != 0 {
                lines.push(format!("{label} +{v}"));
            }
        }
        if lines.is_empty() {
            lines.push(
                self.tr("A quiet month of care", "お世話の 1ヶ月だった")
                    .into(),
            );
        }
        // The care line: the belly rides only where the
        // balance enables hunger (slice 8: not in this game).
        if self.spec.raising.hunger_enabled {
            lines.push(format!(
                "{} {} · {} {} · {} {}",
                self.tr("Belly", "おなか"),
                c.care.hunger,
                self.tr("Mood", "きぶん"),
                c.care.happiness,
                self.tr("Bond", "なつき"),
                c.care.loyalty
            ));
        } else {
            lines.push(format!(
                "{} {} · {} {}",
                self.tr("Mood", "きぶん"),
                c.care.happiness,
                self.tr("Bond", "なつき"),
                c.care.loyalty
            ));
        }
        lines.push(format!(
            "{} {}",
            self.tr("Care misses so far:", "ケアミス"),
            c.care.mistakes
        ));
        // The scenario targets (slice 5): the count so far, and
        // the next one still to come — the raising pointer
        // (slice 6.1), which never names a target whose week
        // has passed.
        {
            let hit = c
                .targets
                .iter()
                .filter(|t| **t == TargetState::Achieved)
                .count();
            lines.push(if self.lang_ja {
                format!("目標： {hit}/{} 達成", self.spec.targets.len())
            } else {
                format!("Targets: {hit}/{} achieved", self.spec.targets.len())
            });
            if let Some(def) = c
                .next_target(&self.spec.targets)
                .map(|idx| &self.spec.targets[idx])
            {
                lines.push(if self.lang_ja {
                    format!("つぎの目標： {}週 {}", def.week, def.label_ja)
                } else {
                    format!("Next target: week {} {}", def.week, def.label_en)
                });
            }
        }
        // The last month (slice 7): the block summary that
        // closes week 44 carries one gentle beat — the village
        // has noticed the season turning toward the farewell.
        // No choices, no mechanics; the graduation countdown
        // on the goal line takes the feeling from there.
        if c.week == 44 {
            lines.push(
                self.tr(
                    "The villagers gaze up at the great tree.",
                    "村の ひとたちが 大樹を 見上げている。",
                )
                .into(),
            );
        }
        // The card hugs the lines (slice 6.1): slice 5's target
        // lines outgrew the standard card and the last line
        // landed on the button.
        let (card, cont) = summary_rects(w, h, lines.len());
        round_panel(
            list,
            card[0],
            card[1],
            card[2],
            card[3],
            14.0 * s,
            [14, 18, 26, 238],
            [255, 255, 255, 46],
            1.0,
            (0.0, 4.0, 70),
        );
        list.texts.push(
            TextQuad::new(
                self.tr("4-week summary", "4週の まとめ"),
                cx,
                card[1] + 16.0 * s,
                19.0 * s,
                [255, 240, 200, 255],
            )
            .aligned(TextAlign::Center)
            .with_face(TextFace::Display),
        );
        for (i, line) in lines.iter().enumerate() {
            list.texts.push(
                TextQuad::new(
                    line,
                    cx,
                    card[1] + 56.0 * s + i as f32 * 24.0 * s,
                    14.5 * s,
                    [235, 240, 230, 255],
                )
                .aligned(TextAlign::Center),
            );
        }
        self.card_button(list, cont, self.tr("Continue", "つづける"), s, true);
    }

    /// The random-event panel (slice 4), over the home screen:
    /// a scene line and its choices; once a choice is picked,
    /// the result line, what it changed, and the way onward.
    fn hud_event(&self, list: &mut DrawList, w: f32, h: f32, s: f32) {
        let Some(ev) = self.current_event() else {
            return;
        };
        let card = self.card(list, w, h, s);
        let cx = w * 0.5;
        list.texts.push(
            TextQuad::new(
                self.tr("An event!", "イベント！"),
                cx,
                card[1] + 16.0 * s,
                19.0 * s,
                [255, 240, 200, 255],
            )
            .aligned(TextAlign::Center)
            .with_face(TextFace::Display),
        );
        if !self.event_done {
            list.texts.push(
                TextQuad::new(
                    if self.lang_ja {
                        &ev.scene_ja
                    } else {
                        &ev.scene_en
                    },
                    cx,
                    card[1] + 48.0 * s,
                    14.0 * s,
                    [235, 240, 230, 255],
                )
                .aligned(TextAlign::Center),
            );
            for (i, rect) in event_rects(w, h, ev.choices.len()).iter().enumerate() {
                let label = if self.lang_ja {
                    &ev.choices[i].label_ja
                } else {
                    &ev.choices[i].label_en
                };
                self.card_button(list, *rect, label, s, i == 0);
            }
        } else {
            // The result phase: the picked choice's result line,
            // a compact line of what it changed, and Continue.
            let ch = ev
                .choices
                .get(self.event_choice)
                .or_else(|| ev.choices.first());
            if let Some(ch) = ch {
                list.texts.push(
                    TextQuad::new(
                        if self.lang_ja {
                            &ch.result_ja
                        } else {
                            &ch.result_en
                        },
                        cx,
                        card[1] + 52.0 * s,
                        14.0 * s,
                        [235, 240, 230, 255],
                    )
                    .aligned(TextAlign::Center),
                );
                let line = self.event_outcome_line(&ch.outcome);
                if !line.is_empty() {
                    list.texts.push(
                        TextQuad::new(
                            &line,
                            cx,
                            card[1] + 82.0 * s,
                            13.5 * s,
                            [255, 244, 200, 255],
                        )
                        .aligned(TextAlign::Center),
                    );
                }
            }
            if let Some(skill) = self.event_learned {
                list.texts.push(
                    TextQuad::new(
                        &if self.lang_ja {
                            format!("スキル『{}』を おぼえた！", self.skill_name(skill))
                        } else {
                            format!("Learned the skill {}!", self.skill_name(skill))
                        },
                        cx,
                        card[1] + 110.0 * s,
                        13.5 * s,
                        [255, 205, 92, 255],
                    )
                    .aligned(TextAlign::Center),
                );
            }
            let (_, _, cont) = card_rects(w, h);
            self.card_button(list, cont, self.tr("Continue", "つづける"), s, true);
        }
    }

    /// What an event outcome changed, as one compact line. The
    /// nature axis moves silently (its band is all that ever
    /// shows), like everywhere else.
    fn event_outcome_line(&self, o: &EventOutcome) -> String {
        let mut parts: Vec<String> = Vec::new();
        for (label, v) in [
            ("HP", o.stats.hp),
            ("MP", o.stats.mp),
            (self.tr("ATK", "攻"), o.stats.atk),
            (self.tr("DEF", "防"), o.stats.def),
            (self.tr("SPC", "特"), o.stats.spc),
        ] {
            if v != 0 {
                parts.push(format!("{label} {v:+}"));
            }
        }
        if o.hunger != 0 {
            parts.push(format!("{} {:+}", self.tr("Belly", "おなか"), o.hunger));
        }
        if o.happiness != 0 {
            parts.push(format!("{} {:+}", self.tr("Mood", "きぶん"), o.happiness));
        }
        if o.fatigue != 0 {
            parts.push(format!("{} {:+}", self.tr("Fatigue", "つかれ"), o.fatigue));
        }
        if o.stress != 0 {
            parts.push(format!("{} {:+}", self.tr("Stress", "ストレス"), o.stress));
        }
        if o.loyalty != 0 {
            parts.push(format!("{} {:+}", self.tr("Bond", "なつき"), o.loyalty));
        }
        if o.money != 0 {
            parts.push(format!("{:+}G", o.money));
        }
        parts.join(" · ")
    }

    /// The graduation ceremony (slice 3), over the home screen.
    /// Step 0 is the cycle's summary — the partner's final shape,
    /// as the graduate record keeps it. Step 1 is the farewell
    /// (slice 7): the partner walks to the great tree while the
    /// village gathers around, to be reborn there in a new
    /// form; its heart passes to the next child.
    fn hud_graduation(&self, list: &mut DrawList, w: f32, h: f32, s: f32) {
        let Some(c) = &self.creature else { return };
        if self.grad_step == 1 && self.flash > 0.0 {
            let a = (self.flash / 1.4 * 190.0) as u8;
            list.quads
                .push(Quad::round(0.0, 0.0, w, h, 0.0, [255, 250, 220, a]));
        }
        let card = self.card(list, w, h, s);
        let cx = w * 0.5;
        let stage = self.line_stage();
        let stage_name = if self.lang_ja {
            &stage.name_ja
        } else {
            &stage.name_en
        };
        if self.grad_step == 0 {
            list.texts.push(
                TextQuad::new(
                    self.tr("Graduation summary", "卒業の まとめ"),
                    cx,
                    card[1] + 16.0 * s,
                    19.0 * s,
                    [255, 240, 200, 255],
                )
                .aligned(TextAlign::Center)
                .with_face(TextFace::Display),
            );
            let (band, _) = self.band_word(nature_band(c.nature_shown(&self.spec.raising)));
            // The slice-4 evaluation: the same record the
            // ceremony will carve into the graduates list.
            let grad = c.graduate(&self.spec.raising);
            let score = evaluation_score(&grad, &self.spec.raising);
            let (tier, kind) = title_of(&grad, &self.spec.raising);
            let (tier_word, kind_word) = self.title_words(tier, kind);
            let chips = self.chips_line(&grad);
            let mut lines: Vec<String> = if self.lang_ja {
                vec![
                    format!(
                        "{}（{} · {}）· {}代目",
                        c.name,
                        stage_name,
                        self.stage_word(c.stage),
                        c.generation
                    ),
                    format!(
                        "HP {} · MP {} · 攻 {} · 防 {} · 特 {}",
                        c.stats.hp, c.stats.mp, c.stats.atk, c.stats.def, c.stats.spc
                    ),
                    format!(
                        "合計 {} · ランク {} · 大会 {}勝 / {}戦",
                        c.total(),
                        c.rank.letter(),
                        c.tourney_wins,
                        c.tourney_entries
                    ),
                    format!("ケアミス {} · 性格 {}", c.care.mistakes, band),
                    format!("{}週、いっしょに すごした。", c.week),
                ]
            } else {
                vec![
                    format!(
                        "{} ({} · {}) · Gen {}",
                        c.name,
                        stage_name,
                        self.stage_word(c.stage),
                        c.generation
                    ),
                    format!(
                        "HP {} · MP {} · ATK {} · DEF {} · SPC {}",
                        c.stats.hp, c.stats.mp, c.stats.atk, c.stats.def, c.stats.spc
                    ),
                    format!(
                        "Total {} · Rank {} · Cups {} won / {} entered",
                        c.total(),
                        c.rank.letter(),
                        c.tourney_wins,
                        c.tourney_entries
                    ),
                    format!("Care misses {} · Nature {}", c.care.mistakes, band),
                    format!("{} weeks together.", c.week),
                ]
            };
            lines.push(if self.lang_ja {
                format!("評価 {score} · 称号『{tier_word}{kind_word}』")
            } else {
                format!("Score {score} · Title: {tier_word} {kind_word}")
            });
            lines.push(if self.lang_ja {
                format!("ちから： {chips}")
            } else {
                format!("Factors: {chips}")
            });
            for (i, line) in lines.iter().enumerate() {
                list.texts.push(
                    TextQuad::new(
                        line,
                        cx,
                        card[1] + 50.0 * s + i as f32 * 20.0 * s,
                        13.5 * s,
                        [235, 240, 230, 255],
                    )
                    .aligned(TextAlign::Center),
                );
            }
            let (_, _, cont) = card_rects(w, h);
            self.card_button(list, cont, self.tr("Continue", "つづける"), s, true);
        } else {
            list.texts.push(
                TextQuad::new(
                    self.tr("Graduation", "卒業"),
                    cx,
                    card[1] + 22.0 * s,
                    26.0 * s,
                    [255, 230, 150, 255],
                )
                .aligned(TextAlign::Center)
                .with_face(TextFace::Display),
            );
            let body: Vec<String> = if self.lang_ja {
                vec![
                    format!("{} は 大樹の もとへ かえっていく。", c.name),
                    "大樹の もとで、新しい すがたに 生まれかわる 日を 待つ。".to_string(),
                    "心は つぎの 子に うけつがれる。".to_string(),
                    format!("ありがとう、{}。", c.name),
                ]
            } else {
                vec![
                    format!("{} returns to the great tree.", c.name),
                    "Beneath it, it waits for the day it is reborn in a new form.".to_string(),
                    "Its heart will live on in the next child.".to_string(),
                    format!("Thank you, {}.", c.name),
                ]
            };
            for (i, line) in body.iter().enumerate() {
                list.texts.push(
                    TextQuad::new(
                        line,
                        cx,
                        card[1] + 76.0 * s + i as f32 * 24.0 * s,
                        14.5 * s,
                        [255, 255, 255, 255],
                    )
                    .aligned(TextAlign::Center),
                );
            }
            let (_, _, cont) = card_rects(w, h);
            self.card_button(
                list,
                cont,
                self.tr("To the great tree", "大樹の もとへ"),
                s,
                true,
            );
        }
    }

    /// The graduates record (slice 3): the shrine's carved lines,
    /// one per graduated partner — name, the form it reached, its
    /// generation, and a one-line summary. The card stands alone
    /// like the shop's; it lists the most recent graduates and
    /// counts the rest.
    fn hud_graduates(&self, list: &mut DrawList, w: f32, h: f32, s: f32) {
        let Some(c) = &self.creature else { return };
        let all = &c.graduates;
        let skip = all.len().saturating_sub(GRADUATES_SHOWN);
        let shown = &all[skip..];
        let (card, close) = graduates_rects(w, h, shown.len().max(1), skip > 0);
        round_panel(
            list,
            card[0],
            card[1],
            card[2],
            card[3],
            14.0 * s,
            [14, 18, 26, 242],
            [255, 255, 255, 46],
            1.0,
            (0.0, 4.0, 70),
        );
        let cx = w * 0.5;
        list.texts.push(
            TextQuad::new(
                self.tr("Graduates on record", "卒業生の 記録"),
                cx,
                card[1] + 16.0 * s,
                18.0 * s,
                [255, 240, 200, 255],
            )
            .aligned(TextAlign::Center)
            .with_face(TextFace::Display),
        );
        if all.is_empty() {
            list.texts.push(
                TextQuad::new(
                    self.tr("No graduates yet", "まだ 卒業生は いない"),
                    cx,
                    card[1] + 64.0 * s,
                    13.5 * s,
                    [220, 226, 214, 255],
                )
                .aligned(TextAlign::Center),
            );
        }
        for (i, g) in shown.iter().enumerate() {
            let y = card[1] + 52.0 * s + i as f32 * 58.0 * s;
            let gstage = &self.spec.line[g.stage.index()];
            let gstage_name = if self.lang_ja {
                &gstage.name_ja
            } else {
                &gstage.name_en
            };
            let (band, _) = self.band_word(nature_band(g.nature));
            // The graduate's title (slice 4): stored at its
            // graduation, or computed from the record for an
            // older partner (title_of handles both).
            let (tier, kind) = title_of(g, &self.spec.raising);
            let (tier_word, kind_word) = self.title_words(tier, kind);
            let score = if g.eval_score > 0 {
                g.eval_score
            } else {
                evaluation_score(g, &self.spec.raising)
            };
            let title_line = if self.lang_ja {
                format!("称号『{tier_word}{kind_word}』 · 評価 {score}")
            } else {
                format!("Title: {tier_word} {kind_word} · Score {score}")
            };
            let (head, sub) = if self.lang_ja {
                (
                    format!(
                        "{}（{} · {}）· {}代目",
                        g.name,
                        gstage_name,
                        self.stage_word(g.stage),
                        g.generation
                    ),
                    format!(
                        "合計 {} · ランク {} · 大会 {}勝 · 性格 {}",
                        g.total(),
                        g.rank.letter(),
                        g.tourney_wins,
                        band
                    ),
                )
            } else {
                (
                    format!(
                        "{} ({} · {}) · Gen {}",
                        g.name,
                        gstage_name,
                        self.stage_word(g.stage),
                        g.generation
                    ),
                    format!(
                        "Total {} · Rank {} · Cups {} won · Nature {}",
                        g.total(),
                        g.rank.letter(),
                        g.tourney_wins,
                        band
                    ),
                )
            };
            list.texts.push(
                TextQuad::new(&head, cx, y, 13.5 * s, [255, 246, 220, 255])
                    .aligned(TextAlign::Center),
            );
            list.texts.push(
                TextQuad::new(&sub, cx, y + 19.0 * s, 11.5 * s, [206, 216, 200, 255])
                    .aligned(TextAlign::Center),
            );
            list.texts.push(
                TextQuad::new(
                    &title_line,
                    cx,
                    y + 38.0 * s,
                    11.5 * s,
                    [255, 214, 140, 255],
                )
                .aligned(TextAlign::Center),
            );
        }
        if skip > 0 {
            list.texts.push(
                TextQuad::new(
                    &if self.lang_ja {
                        format!("… ほか {}人", skip)
                    } else {
                        format!("… and {} more", skip)
                    },
                    cx,
                    card[1] + 52.0 * s + shown.len() as f32 * 58.0 * s,
                    12.0 * s,
                    [206, 216, 200, 255],
                )
                .aligned(TextAlign::Center),
            );
        }
        // Slice 6: the status view's way in rides the button
        // row's left half, beside close.
        let status = graduates_status_rect(w, h, shown.len().max(1), skip > 0);
        self.card_button(list, status, self.tr("Status", "ステータス"), s, false);
        self.card_button(list, close, self.tr("Close", "とじる"), s, false);
    }

    /// The bracket panel (slice 2.6): every match of the field,
    /// round by round, with the winners named — including the
    /// other semifinal's winner the creature may meet next. Shown
    /// on entry and between the player's matches; its button
    /// starts the next match (through a fresh tactic pick once
    /// the entry tactic is spent).
    fn hud_bracket(&self, list: &mut DrawList, w: f32, h: f32, s: f32) {
        let Some(bracket) = &self.bracket else {
            return;
        };
        let kind = bracket.kind();
        let rounds = bracket.rounds();
        let matches: usize = rounds.iter().map(|r| r.len()).sum();
        let (card, button) = bracket_rects(w, h, rounds.len(), matches);
        round_panel(
            list,
            card[0],
            card[1],
            card[2],
            card[3],
            14.0 * s,
            [14, 18, 26, 238],
            [255, 255, 255, 46],
            1.0,
            (0.0, 4.0, 70),
        );
        let cx = w * 0.5;
        let title = match kind {
            TourneyKind::Official => self.tr("Rank Exam", "しょうだん しけん"),
            TourneyKind::Open => self.tr("Prize Tournament", "賞金大会"),
            TourneyKind::Festival => self.tr("Forest Festival", "森の祭り"),
        };
        list.texts.push(
            TextQuad::new(
                title,
                cx,
                card[1] + 14.0 * s,
                18.0 * s,
                [255, 240, 200, 255],
            )
            .aligned(TextAlign::Center)
            .with_face(TextFace::Display),
        );
        list.texts.push(
            TextQuad::new(
                &if self.lang_ja {
                    format!("{}ひきの トーナメント", bracket.entrants().len())
                } else {
                    format!("{} entrants", bracket.entrants().len())
                },
                cx,
                card[1] + 38.0 * s,
                11.5 * s,
                [190, 205, 190, 255],
            )
            .aligned(TextAlign::Center),
        );
        let left = card[0] + 16.0 * s;
        let right = card[0] + card[2] - 16.0 * s;
        let player_round = bracket.player_round();
        let mut y = card[1] + 62.0 * s;
        for (r, round) in rounds.iter().enumerate() {
            list.texts.push(TextQuad::new(
                &self.round_label(r, rounds.len()),
                left,
                y,
                12.0 * s,
                [170, 220, 170, 255],
            ));
            y += 20.0 * s;
            for mt in round {
                let name_of = |slot: Option<usize>| match slot {
                    Some(i) => self.entrant_name(&bracket.entrants()[i]),
                    None => "？".to_string(),
                };
                let is_next = player_round == Some(r)
                    && mt.winner.is_none()
                    && (mt.a == Some(0) || mt.b == Some(0));
                let col = if is_next {
                    [255, 230, 170, 255]
                } else if mt.winner.is_some() {
                    [205, 210, 220, 255]
                } else {
                    [235, 240, 230, 255]
                };
                list.texts.push(TextQuad::new(
                    &format!("{} vs {}", name_of(mt.a), name_of(mt.b)),
                    left,
                    y,
                    13.0 * s,
                    col,
                ));
                if let Some(winner) = mt.winner {
                    list.texts.push(
                        TextQuad::new(
                            &if self.lang_ja {
                                format!("{}の勝ち", name_of(Some(winner)))
                            } else {
                                format!("{} wins", name_of(Some(winner)))
                            },
                            right,
                            y,
                            12.0 * s,
                            [255, 205, 92, 255],
                        )
                        .aligned(TextAlign::Right),
                    );
                }
                y += 21.0 * s;
            }
        }
        if let Some(foe_idx) = bracket.player_opponent() {
            let foe = &bracket.entrants()[foe_idx].foe;
            list.texts.push(
                TextQuad::new(
                    &if self.lang_ja {
                        format!(
                            "つぎの あいて： {}（{}）· 合計 {}",
                            self.entrant_name(&bracket.entrants()[foe_idx]),
                            self.shape_label(foe.shape),
                            foe.stats.total()
                        )
                    } else {
                        format!(
                            "Next foe: {} ({}) · total {}",
                            self.entrant_name(&bracket.entrants()[foe_idx]),
                            self.shape_label(foe.shape),
                            foe.stats.total()
                        )
                    },
                    cx,
                    y + 4.0 * s,
                    12.5 * s,
                    [255, 230, 170, 255],
                )
                .aligned(TextAlign::Center),
            );
        }
        let label = if self.pending_tactic.is_some() {
            self.tr("Fight!", "たたかう")
        } else {
            self.tr("Next match", "つぎの しあい")
        };
        self.card_button(list, button, label, s, true);
    }

    /// The tournament panels before a battle. On entry (no
    /// bracket yet): the field, the path, what winning pays, and
    /// the three tactics — picking one spends the week and builds
    /// the bracket; the cancel button backs out free. Between
    /// matches (a bracket lives): the next foe and a fresh tactic
    /// pick; the cancel button returns to the bracket panel.
    fn hud_tactics(&self, list: &mut DrawList, w: f32, h: f32, s: f32) {
        let card = self.card(list, w, h, s);
        let cx = w * 0.5;
        let Some(c) = &self.creature else { return };
        let b = &self.spec.raising;
        let kind = self
            .bracket
            .as_ref()
            .map(|br| br.kind())
            .or(self.tourney_pick)
            .unwrap_or(TourneyKind::Open);
        let mut lines: Vec<String> = Vec::new();
        let title: String = if let Some(bracket) = &self.bracket {
            // The per-match panel: the foe waiting, and the stakes.
            let round = bracket.player_round().unwrap_or(0);
            let rounds = bracket.rounds().len();
            if let Some(foe_idx) = bracket.player_opponent() {
                let entrant = &bracket.entrants()[foe_idx];
                let foe = &entrant.foe;
                lines.push(if self.lang_ja {
                    format!(
                        "あいて： {}（{}）· ランク{} · 合計 {}",
                        self.entrant_name(entrant),
                        self.shape_label(foe.shape),
                        foe.rank.letter(),
                        foe.stats.total()
                    )
                } else {
                    format!(
                        "Foe: {} ({}) · rank {} · total {}",
                        self.entrant_name(entrant),
                        self.shape_label(foe.shape),
                        foe.rank.letter(),
                        foe.stats.total()
                    )
                });
                if round + 1 == rounds {
                    match kind {
                        TourneyKind::Official => {
                            let target = c.rank.next().unwrap_or(Rank::S);
                            lines.push(if c.rank == Rank::S {
                                if self.lang_ja {
                                    format!(
                                        "防衛戦： 勝つと 賞金 {}G",
                                        b.official_prize[c.rank.index()]
                                    )
                                } else {
                                    format!(
                                        "Title defense: win {}G",
                                        b.official_prize[c.rank.index()]
                                    )
                                }
                            } else if self.lang_ja {
                                format!(
                                    "勝つと ランク{} ＋ 賞金 {}G",
                                    target.letter(),
                                    b.official_prize[c.rank.index()]
                                )
                            } else {
                                format!(
                                    "Win: rank {} + {}G",
                                    target.letter(),
                                    b.official_prize[c.rank.index()]
                                )
                            });
                        }
                        TourneyKind::Open => {
                            lines.push(if self.lang_ja {
                                format!("勝つと 賞金 {}G", b.open_prize[c.rank.index()])
                            } else {
                                format!("Win {}G", b.open_prize[c.rank.index()])
                            });
                        }
                        TourneyKind::Festival => {
                            lines.push(if self.lang_ja {
                                format!("勝つと 賞金 {}G", b.festival_prize)
                            } else {
                                format!("Win {}G", b.festival_prize)
                            });
                        }
                    }
                } else {
                    lines.push(self.tr("Win to advance", "勝つと つぎの しあいへ").into());
                }
            }
            self.round_label(round, rounds)
        } else {
            match kind {
                TourneyKind::Official => {
                    let target = c.rank.next().unwrap_or(Rank::S);
                    let mut power = b.rank_power[target.index()];
                    if c.rank == Rank::S {
                        power += b.official_extra;
                    }
                    lines.push(if self.lang_ja {
                        "6ひきの トーナメント（1回戦 → 準決勝 → 決勝）".to_string()
                    } else {
                        "6 entrants (round 1, semifinal, final)".to_string()
                    });
                    lines.push(if self.lang_ja {
                        format!("決勝の 相手は ランク{}（合計 {}）", target.letter(), power)
                    } else {
                        format!("The final foe: rank {} (total {})", target.letter(), power)
                    });
                    lines.push(if c.rank == Rank::S {
                        if self.lang_ja {
                            format!(
                                "防衛戦： 勝ちぬくと 賞金 {}G",
                                b.official_prize[c.rank.index()]
                            )
                        } else {
                            format!(
                                "Title defense: win it for {}G",
                                b.official_prize[c.rank.index()]
                            )
                        }
                    } else if self.lang_ja {
                        format!(
                            "勝ちぬくと ランク{} ＋ 賞金 {}G",
                            target.letter(),
                            b.official_prize[c.rank.index()]
                        )
                    } else {
                        format!(
                            "Win it: rank {} + {}G",
                            target.letter(),
                            b.official_prize[c.rank.index()]
                        )
                    });
                }
                TourneyKind::Open => {
                    lines.push(if self.lang_ja {
                        "4ひきの トーナメント（準決勝 → 決勝）".to_string()
                    } else {
                        "4 entrants (semifinal, final)".to_string()
                    });
                    lines.push(if self.lang_ja {
                        format!(
                            "勝ちぬくと 賞金 {}G · まけても {}G",
                            b.open_prize[c.rank.index()],
                            b.open_consolation
                        )
                    } else {
                        format!(
                            "Win it for {}G · lose and still get {}G",
                            b.open_prize[c.rank.index()],
                            b.open_consolation
                        )
                    });
                }
                TourneyKind::Festival => {
                    lines.push(if self.lang_ja {
                        "大樹の まつり · 1対1の 特別戦".to_string()
                    } else {
                        "The great tree's festival · one special duel".to_string()
                    });
                    lines.push(if self.lang_ja {
                        format!("勝ちぬくと 賞金 {}G", b.festival_prize)
                    } else {
                        format!("Win it for {}G", b.festival_prize)
                    });
                }
            }
            lines.push(if self.lang_ja {
                format!("1週 つかう · つかれ +{}", b.tourney_fatigue)
            } else {
                format!("Uses the week · fatigue +{}", b.tourney_fatigue)
            });
            match kind {
                TourneyKind::Official => self.tr("Rank Exam", "しょうだん しけん"),
                TourneyKind::Open => self.tr("Prize Tournament", "賞金大会"),
                TourneyKind::Festival => self.tr("Forest Festival", "森の祭り"),
            }
            .to_string()
        };
        list.texts.push(
            TextQuad::new(
                &title,
                cx,
                card[1] + 14.0 * s,
                19.0 * s,
                [255, 240, 200, 255],
            )
            .aligned(TextAlign::Center)
            .with_face(TextFace::Display),
        );
        if c.care.loyalty < b.tactics_loyalty_line {
            lines.push(if self.lang_ja {
                format!("なつき {}： 作戦を きかない ことが ある", c.care.loyalty)
            } else {
                format!("Bond {}: may ignore the tactic", c.care.loyalty)
            });
        }
        for (i, line) in lines.iter().enumerate() {
            list.texts.push(
                TextQuad::new(
                    line,
                    cx,
                    card[1] + 46.0 * s + i as f32 * 20.0 * s,
                    13.0 * s,
                    [235, 240, 230, 255],
                )
                .aligned(TextAlign::Center),
            );
        }
        let (rects, cancel) = tactic_rects(w, h);
        for (tactic, rect) in rects {
            let (label, sub): (&str, &str) = match tactic {
                Tactic::Attack => (
                    self.tr("Attack", "こうげき重視"),
                    self.tr("Physical +15%", "物理 +15%"),
                ),
                Tactic::Balanced => (self.tr("Balanced", "バランス"), self.tr("Auto", "おまかせ")),
                Tactic::Magic => (
                    self.tr("Magic", "まほう重視"),
                    self.tr("Cast first", "まほうで 攻める"),
                ),
            };
            let [x, y, bw, bh] = rect;
            round_panel(
                list,
                x,
                y,
                bw,
                bh,
                bh * 0.36,
                [58, 84, 56, 245],
                [255, 255, 255, 50],
                1.5,
                (0.0, 2.0, 50),
            );
            list.texts.push(
                TextQuad::new(
                    label,
                    x + bw * 0.5,
                    y + 5.0 * s,
                    13.0 * s,
                    [255, 255, 255, 255],
                )
                .aligned(TextAlign::Center),
            );
            list.texts.push(
                TextQuad::new(
                    sub,
                    x + bw * 0.5,
                    y + 25.0 * s,
                    10.5 * s,
                    [215, 230, 205, 255],
                )
                .aligned(TextAlign::Center),
            );
        }
        self.card_button(list, cancel, self.tr("Cancel", "やめる"), s, false);
    }

    /// One battle log line, in the reader's language.
    fn log_line(&self, e: &BattleEvent) -> String {
        let name = self
            .creature
            .as_ref()
            .map(|c| c.name.as_str())
            .unwrap_or("");
        match e.kind {
            BattleEventKind::Hit {
                magic,
                damage,
                boost,
            } => {
                let who = match e.actor {
                    Side::Player => name.to_string(),
                    Side::Foe => self.tr("The foe", "あいて").to_string(),
                };
                // A personality trait that fired rides on the line.
                let mark = match boost {
                    HitBoost::Pinch => self.tr(" (Pinch power!)", "（底力！）"),
                    HitBoost::Counter => self.tr(" (Counter!)", "（反撃！）"),
                    HitBoost::None => "",
                };
                if self.lang_ja {
                    format!(
                        "{who} の {}！ {damage} ダメージ{mark}",
                        if magic { "まほう" } else { "こうげき" }
                    )
                } else {
                    format!(
                        "{who} {}! {damage} damage{mark}",
                        if magic { "casts" } else { "attacks" }
                    )
                }
            }
            BattleEventKind::Cheer { healed } => {
                if self.lang_ja {
                    format!("応援！ {name} の HP +{healed}")
                } else {
                    format!("Cheer! {name} heals +{healed} HP")
                }
            }
            BattleEventKind::SkillHit { skill, damage } => {
                let who = match e.actor {
                    Side::Player => name.to_string(),
                    Side::Foe => self.tr("The foe", "あいて").to_string(),
                };
                if self.lang_ja {
                    format!(
                        "{} の スキル『{}』！ {damage} ダメージ",
                        who,
                        self.skill_name(skill)
                    )
                } else {
                    format!(
                        "{}'s skill {}! {damage} damage",
                        who,
                        self.skill_name(skill)
                    )
                }
            }
            BattleEventKind::SkillHeal { healed, .. } => {
                let who = match e.actor {
                    Side::Player => name.to_string(),
                    Side::Foe => self.tr("The foe", "あいて").to_string(),
                };
                if self.lang_ja {
                    format!(
                        "{} の スキル『{}』！ HP +{healed}",
                        who,
                        self.skill_name(Skill::Iyashi)
                    )
                } else {
                    format!(
                        "{}'s skill {}! HP +{healed}",
                        who,
                        self.skill_name(Skill::Iyashi)
                    )
                }
            }
            BattleEventKind::TechniqueHit { technique, damage } => {
                let who = match e.actor {
                    Side::Player => name.to_string(),
                    Side::Foe => self.tr("The foe", "あいて").to_string(),
                };
                if self.lang_ja {
                    format!(
                        "{} の わざ『{}』！ {damage} ダメージ",
                        who,
                        self.technique_name(technique)
                    )
                } else {
                    format!(
                        "{}'s technique {}! {damage} damage",
                        who,
                        self.technique_name(technique)
                    )
                }
            }
            BattleEventKind::TechniqueHeal { technique, healed } => {
                let who = match e.actor {
                    Side::Player => name.to_string(),
                    Side::Foe => self.tr("The foe", "あいて").to_string(),
                };
                if self.lang_ja {
                    format!(
                        "{} の わざ『{}』！ HP +{healed}",
                        who,
                        self.technique_name(technique)
                    )
                } else {
                    format!(
                        "{}'s technique {}! HP +{healed}",
                        who,
                        self.technique_name(technique)
                    )
                }
            }
            BattleEventKind::TechniqueBuff { technique } => {
                let who = match e.actor {
                    Side::Player => name.to_string(),
                    Side::Foe => self.tr("The foe", "あいて").to_string(),
                };
                if self.lang_ja {
                    format!(
                        "{} の わざ『{}』！ こうげき アップ",
                        who,
                        self.technique_name(technique)
                    )
                } else {
                    format!(
                        "{}'s technique {}! Attack up",
                        who,
                        self.technique_name(technique)
                    )
                }
            }
            BattleEventKind::Poison { damage } => {
                if self.lang_ja {
                    match e.actor {
                        Side::Player => format!("{name} は どくで {damage} ダメージ"),
                        Side::Foe => format!("あいては どくで {damage} ダメージ"),
                    }
                } else {
                    match e.actor {
                        Side::Player => format!("{name} takes {damage} poison damage"),
                        Side::Foe => format!("The foe takes {damage} poison damage"),
                    }
                }
            }
        }
    }

    /// A skill's display name.
    fn skill_name(&self, skill: Skill) -> &'static str {
        match skill {
            Skill::Renzoku => self.tr("Double strike", "れんぞくげき"),
            Skill::Iyashi => self.tr("Healing light", "いやしの ひかり"),
            Skill::Konshin => self.tr("Wholehearted cast", "こんしん まほう"),
            Skill::Sakigake => self.tr("First strike", "さきがけ"),
            Skill::Mamori => self.tr("Guarding stance", "まもりの かまえ"),
            Skill::Counter => self.tr("Counter", "カウンター"),
            Skill::Dokukiba => self.tr("Poison fang", "どくの きば"),
        }
    }

    /// One skill's effect, in a few words for the panel row
    /// (slice 5). The numbers live in the Balance table; the row
    /// names the shape of the thing.
    fn skill_effect(&self, skill: Skill) -> String {
        let b = &self.spec.raising;
        match skill {
            Skill::Renzoku => {
                if self.lang_ja {
                    format!("{}%で 2回 こうげき", b.skill_double_pct)
                } else {
                    format!("{}% double strike", b.skill_double_pct)
                }
            }
            Skill::Iyashi => {
                if self.lang_ja {
                    format!("HP {}% かいふく", b.skill_heal_pct)
                } else {
                    format!("Heal {}% HP", b.skill_heal_pct)
                }
            }
            Skill::Konshin => {
                if self.lang_ja {
                    format!("まほう {}%", b.skill_cast_mult_pct)
                } else {
                    format!("Cast {}%", b.skill_cast_mult_pct)
                }
            }
            Skill::Sakigake => self.tr("Strikes first", "かならず 先手").to_string(),
            Skill::Mamori => {
                if self.lang_ja {
                    format!("ダメージ {}% カット", b.skill_guard_pct)
                } else {
                    format!("Damage -{}%", b.skill_guard_pct)
                }
            }
            Skill::Counter => {
                if self.lang_ja {
                    format!("{}%で 反撃", b.skill_counter_pct)
                } else {
                    format!("{}% counter", b.skill_counter_pct)
                }
            }
            Skill::Dokukiba => {
                if self.lang_ja {
                    format!("{}%で どく", b.skill_poison_pct)
                } else {
                    format!("{}% poison", b.skill_poison_pct)
                }
            }
        }
    }

    /// A technique's display name (slice 8): kana-safe, like
    /// the skills' names.
    fn technique_name(&self, technique: Technique) -> &'static str {
        match technique {
            Technique::Heavy => self.tr("Power blow", "ごうけん"),
            Technique::Double => self.tr("Double hit", "にれんげき"),
            Technique::PowerCast => self.tr("Grand spell", "だいまほう"),
            Technique::Drain => self.tr("Drain fang", "きゅうけつ"),
            Technique::BattleCry => self.tr("Battle cry", "たたかいの こえ"),
            Technique::Finisher => self.tr("Finisher", "ひっさつ"),
            Technique::Swift => self.tr("Swift strike", "はやてげき"),
            Technique::HealingWind => self.tr("Healing wind", "いやしの かぜ"),
        }
    }

    /// One technique's effect, in a few words for its panel
    /// row (slice 8). The numbers live in the Balance table.
    fn technique_effect(&self, technique: Technique) -> String {
        let b = &self.spec.raising;
        let pct = |t: Technique| b.technique_damage_pct[t as usize];
        match technique {
            Technique::Heavy => {
                if self.lang_ja {
                    format!("つよい 一撃 {}%", pct(technique))
                } else {
                    format!("Heavy strike {}%", pct(technique))
                }
            }
            Technique::Double => {
                if self.lang_ja {
                    format!("二回 たたく {}%×2", pct(technique))
                } else {
                    format!("Two strikes {}% x2", pct(technique))
                }
            }
            Technique::PowerCast => {
                if self.lang_ja {
                    format!(
                        "MP{} · 大まほう {}%",
                        b.technique_mp_cost[technique as usize],
                        pct(technique)
                    )
                } else {
                    format!(
                        "MP{} - grand cast {}%",
                        b.technique_mp_cost[technique as usize],
                        pct(technique)
                    )
                }
            }
            Technique::Drain => {
                if self.lang_ja {
                    format!("{}% · HPを もどす", pct(technique))
                } else {
                    format!("{}% - drains HP back", pct(technique))
                }
            }
            Technique::BattleCry => {
                if self.lang_ja {
                    format!(
                        "つぎの {}回 こうげき +{}%",
                        b.technique_buff_actions, b.technique_buff_pct
                    )
                } else {
                    format!(
                        "Next {} hits +{}%",
                        b.technique_buff_actions, b.technique_buff_pct
                    )
                }
            }
            Technique::Finisher => {
                if self.lang_ja {
                    format!(
                        "あいて HP{}%以下で {}%",
                        b.technique_finisher_line_pct, b.technique_finisher_pct
                    )
                } else {
                    format!(
                        "Foe at {}% HP: {}%",
                        b.technique_finisher_line_pct, b.technique_finisher_pct
                    )
                }
            }
            Technique::Swift => {
                if self.lang_ja {
                    format!("速い 一撃 {}%", pct(technique))
                } else {
                    format!("Swift strike {}%", pct(technique))
                }
            }
            Technique::HealingWind => {
                if self.lang_ja {
                    format!("HP {}% かいふく", b.technique_heal_pct)
                } else {
                    format!("Heal {}% HP", b.technique_heal_pct)
                }
            }
        }
    }

    /// A title's words: (tier word, kind word) for the graduation
    /// evaluation (slice 4).
    fn title_words(&self, tier: TitleTier, kind: TitleKind) -> (String, String) {
        let tier_word = match tier {
            TitleTier::Legend => self.tr("Legendary", "伝説の"),
            TitleTier::Master => self.tr("Master", "達人の"),
            TitleTier::Skilled => self.tr("Seasoned", "じゅくれんの"),
            TitleTier::Young => self.tr("Young", "かけだしの"),
        };
        let kind_word = match kind {
            TitleKind::Sage => self.tr("Sage", "けんじゃ"),
            TitleKind::Hero => self.tr("Hero", "勇者"),
            TitleKind::Guardian => self.tr("Guardian", "守り手"),
            TitleKind::Spirit => self.tr("Spirit caller", "せいれいの つかい手"),
            TitleKind::Healer => self.tr("Healer", "癒し手"),
            TitleKind::Sprout => self.tr("Sprout", "わかば"),
        };
        (tier_word.into(), kind_word.into())
    }

    /// One factor chip's text (slice 4): the stat or heart, with
    /// its stars.
    fn chip_text(&self, kind: FactorKind, stars: u8) -> String {
        let label = match kind {
            FactorKind::Hp => "HP".to_string(),
            FactorKind::Mp => "MP".to_string(),
            FactorKind::Atk => self.tr("ATK", "攻").to_string(),
            FactorKind::Def => self.tr("DEF", "防").to_string(),
            FactorKind::Spc => self.tr("SPC", "特").to_string(),
            FactorKind::GoodHeart => self.tr("Kind heart", "ヨイの心").to_string(),
            FactorKind::WildHeart => self.tr("Wild heart", "ワルの心").to_string(),
        };
        format!("{} {}", label, "★".repeat(stars as usize))
    }

    /// A graduate's factor chips as one line of text.
    fn chips_line(&self, g: &Graduate) -> String {
        factor_chips(g, &self.spec.raising)
            .iter()
            .map(|chip| self.chip_text(chip.kind, chip.stars))
            .collect::<Vec<_>>()
            .join(" · ")
    }

    /// The arena HUD: both fighters' gauges up top, the turn log
    /// strip and the cheer button below. In the result mode only the
    /// gauges stay (the result card covers the rest).
    fn hud_battle(&self, list: &mut DrawList, w: f32, h: f32, s: f32) {
        let Some(battle) = &self.battle else { return };
        let Some(c) = &self.creature else { return };
        let live = self.mode == Mode::Battle;
        // The foe's panel.
        round_panel(
            list,
            10.0,
            10.0 * s,
            w - 20.0,
            52.0 * s,
            10.0 * s,
            [26, 16, 22, 215],
            [255, 255, 255, 36],
            1.0,
            (0.0, 3.0, 60),
        );
        let (fidx, _, _) = self.foe_stage();
        let fstage = &self.spec.line[fidx];
        let fname = if self.lang_ja {
            &fstage.name_ja
        } else {
            &fstage.name_en
        };
        let shape = match self.foe.as_ref().map(|f| f.shape) {
            Some(Shape::Magical) => self.tr("Magical", "まほう"),
            Some(Shape::Tank) => self.tr("Tank", "タンク"),
            _ => self.tr("Physical", "ぶつり"),
        };
        let frank = self.foe.as_ref().map(|f| f.rank.letter()).unwrap_or("C");
        list.texts.push(TextQuad::new(
            &format!(
                "{}: {} ({}) · {}{}",
                self.tr("Foe", "あいて"),
                fname,
                shape,
                self.tr("Rank ", "ランク"),
                frank
            ),
            20.0,
            15.0 * s,
            13.5 * s,
            [255, 220, 220, 255],
        ));
        gauge(
            list,
            20.0,
            38.0 * s,
            w - 110.0 * s,
            9.0 * s,
            battle.foe_hp() as f32 / battle.foe_max_hp() as f32,
            [240, 110, 100, 255],
            [30, 34, 30, 200],
        );
        list.texts.push(
            TextQuad::new(
                &format!("{}/{}", battle.foe_hp(), battle.foe_max_hp()),
                w - 20.0,
                34.0 * s,
                12.5 * s,
                [255, 255, 255, 255],
            )
            .aligned(TextAlign::Right),
        );
        // The pet's panel.
        round_panel(
            list,
            10.0,
            70.0 * s,
            w - 20.0,
            66.0 * s,
            10.0 * s,
            [14, 20, 16, 215],
            [255, 255, 255, 36],
            1.0,
            (0.0, 3.0, 60),
        );
        list.texts.push(TextQuad::new(
            &c.name,
            20.0,
            76.0 * s,
            14.0 * s,
            [255, 246, 220, 255],
        ));
        list.texts.push(TextQuad::new(
            "HP",
            20.0,
            99.0 * s,
            11.5 * s,
            [235, 240, 230, 255],
        ));
        gauge(
            list,
            48.0 * s,
            101.0 * s,
            w - 138.0 * s,
            8.0 * s,
            battle.player_hp() as f32 / battle.player_max_hp() as f32,
            [110, 220, 120, 255],
            [30, 34, 30, 200],
        );
        list.texts.push(
            TextQuad::new(
                &format!("{}/{}", battle.player_hp(), battle.player_max_hp()),
                w - 20.0,
                96.0 * s,
                12.5 * s,
                [255, 255, 255, 255],
            )
            .aligned(TextAlign::Right),
        );
        list.texts.push(TextQuad::new(
            "MP",
            20.0,
            117.0 * s,
            11.5 * s,
            [235, 240, 230, 255],
        ));
        gauge(
            list,
            48.0 * s,
            119.0 * s,
            w - 138.0 * s,
            7.0 * s,
            if c.stats.mp > 0 {
                battle.player_mp() as f32 / c.stats.mp as f32
            } else {
                0.0
            },
            [110, 160, 255, 255],
            [30, 34, 30, 200],
        );
        list.texts.push(
            TextQuad::new(
                &format!("{}/{}", battle.player_mp(), c.stats.mp),
                w - 20.0,
                114.0 * s,
                12.5 * s,
                [255, 255, 255, 255],
            )
            .aligned(TextAlign::Right),
        );
        if battle.tactics_ignored() {
            list.texts.push(
                TextQuad::new(
                    self.tr(
                        "Too little bond — the tactic was ignored!",
                        "なつきが たりず、作戦が つうじなかった！",
                    ),
                    w * 0.5,
                    144.0 * s,
                    12.5 * s,
                    [255, 190, 150, 255],
                )
                .aligned(TextAlign::Center),
            );
        }
        if !live {
            return;
        }
        // The log strip: the last three events, on a card in
        // the panels' language (slice 6).
        round_panel(
            list,
            10.0,
            h - 172.0 * s,
            w - 20.0,
            64.0 * s,
            10.0 * s,
            [14, 18, 26, 215],
            [255, 255, 255, 36],
            1.0,
            (0.0, 3.0, 60),
        );
        for (i, e) in self.log.iter().enumerate() {
            list.texts.push(TextQuad::new(
                &self.log_line(e),
                20.0,
                h - 164.0 * s + i as f32 * 19.0 * s,
                12.5 * s,
                [235, 240, 230, 255],
            ));
        }
        // A soft band behind the controls row (slice 6), so the
        // buttons read as one control deck apart from the arena.
        list.quads.push(Quad::round(
            0.0,
            h - 84.0 * s,
            w,
            84.0 * s,
            0.0,
            [12, 16, 14, 150],
        ));
        // Round counter (above the button row) and the cheer button.
        list.texts.push(TextQuad::new(
            &format!("{} {}", self.tr("Round", "ラウンド"), battle.round()),
            14.0,
            h - 88.0 * s,
            13.0 * s,
            [255, 240, 200, 255],
        ));
        // The speed and skip buttons (slice 4).
        let (speed_rect, skip_rect) = battle_buttons(w, h);
        for (rect, label, sub) in [
            (
                speed_rect,
                if self.battle_speed >= 2 { "×2" } else { "×1" },
                self.tr("Speed", "そくど"),
            ),
            (skip_rect, self.tr("Skip", "スキップ"), ""),
        ] {
            round_panel(
                list,
                rect[0],
                rect[1],
                rect[2],
                rect[3],
                rect[3] * 0.32,
                [52, 58, 78, 245],
                [255, 255, 255, 50],
                1.5,
                (0.0, 2.0, 60),
            );
            list.texts.push(
                TextQuad::new(
                    label,
                    rect[0] + rect[2] * 0.5,
                    rect[1] + if sub.is_empty() { 17.0 * s } else { 7.0 * s },
                    15.5 * s,
                    [255, 255, 255, 255],
                )
                .aligned(TextAlign::Center),
            );
            if !sub.is_empty() {
                list.texts.push(
                    TextQuad::new(
                        sub,
                        rect[0] + rect[2] * 0.5,
                        rect[1] + 31.0 * s,
                        11.5 * s,
                        [255, 230, 200, 255],
                    )
                    .aligned(TextAlign::Center),
                );
            }
        }
        let rect = cheer_rect(w, h);
        let left = battle.cheers_left();
        let usable = left > 0 && !battle.finished();
        let fill = if usable {
            [178, 92, 40, 245]
        } else {
            [80, 74, 70, 220]
        };
        round_panel(
            list,
            rect[0],
            rect[1],
            rect[2],
            rect[3],
            rect[3] * 0.32,
            fill,
            [255, 255, 255, 50],
            1.5,
            (0.0, 2.0, 60),
        );
        list.texts.push(
            TextQuad::new(
                self.tr("Cheer", "応援"),
                rect[0] + rect[2] * 0.5,
                rect[1] + 7.0 * s,
                15.5 * s,
                [255, 255, 255, 255],
            )
            .aligned(TextAlign::Center),
        );
        list.texts.push(
            TextQuad::new(
                &if self.lang_ja {
                    format!("あと {left} 回")
                } else {
                    format!("{left} left")
                },
                rect[0] + rect[2] * 0.5,
                rect[1] + 31.0 * s,
                11.5 * s,
                [255, 230, 200, 255],
            )
            .aligned(TextAlign::Center),
        );
    }

    /// The result panel: the verdict (the bracket taken, or the
    /// round the creature fell in), the prize, the rank-up
    /// fanfare when the examination was passed.
    fn hud_result(&self, list: &mut DrawList, w: f32, h: f32, s: f32) {
        let Some(result) = &self.battle_result else {
            return;
        };
        let Some(c) = &self.creature else { return };
        if result.ranked_up.is_some() && self.flash > 0.0 {
            let a = (self.flash / 1.4 * 190.0) as u8;
            list.quads
                .push(Quad::round(0.0, 0.0, w, h, 0.0, [255, 250, 220, a]));
        }
        let card = self.card(list, w, h, s);
        let cx = w * 0.5;
        let (title, col) = if self.battle_won {
            (self.tr("Champion!", "優勝！"), [255, 230, 150, 255])
        } else {
            (self.tr("Defeat…", "敗北…"), [200, 205, 215, 255])
        };
        list.texts.push(
            TextQuad::new(title, cx, card[1] + 20.0 * s, 26.0 * s, col)
                .aligned(TextAlign::Center)
                .with_face(TextFace::Display),
        );
        let mut y = card[1] + 60.0 * s;
        if !self.battle_won {
            if let Some(round) = self.out_round {
                let rounds = match self.battle_kind {
                    Some(TourneyKind::Official) => 3,
                    Some(TourneyKind::Festival) => 1,
                    _ => 2,
                };
                list.texts.push(
                    TextQuad::new(
                        &if self.lang_ja {
                            format!("{}で 敗退", self.round_label(round, rounds))
                        } else {
                            format!("Out in the {}", self.round_label(round, rounds))
                        },
                        cx,
                        y,
                        14.5 * s,
                        [220, 200, 190, 255],
                    )
                    .aligned(TextAlign::Center),
                );
                y += 24.0 * s;
            }
        }
        if let Some(new) = result.ranked_up {
            let prev = match new {
                Rank::B => "C",
                Rank::A => "B",
                Rank::S => "A",
                Rank::C => "C",
            };
            list.texts.push(
                TextQuad::new(
                    &if self.lang_ja {
                        format!("ランクアップ！ {prev} → {}", new.letter())
                    } else {
                        format!("Rank up! {prev} → {}", new.letter())
                    },
                    cx,
                    y,
                    17.0 * s,
                    [255, 205, 92, 255],
                )
                .aligned(TextAlign::Center),
            );
            y += 28.0 * s;
        }
        let mut lines: Vec<String> = Vec::new();
        if self.battle_won {
            lines.push(if self.lang_ja {
                format!("賞金 +{}G", result.prize)
            } else {
                format!("Prize +{}G", result.prize)
            });
            lines.push(
                self.tr("Stress washed away!", "ストレスが すっきりした！")
                    .into(),
            );
        } else if result.prize > 0 {
            lines.push(if self.lang_ja {
                format!("参加賞 +{}G", result.prize)
            } else {
                format!("Consolation +{}G", result.prize)
            });
        } else {
            lines.push(self.tr("No prize this time", "賞金は なかった").into());
        }
        lines.push(if self.lang_ja {
            format!("大会 {}勝 · {}戦", c.tourney_wins, c.tourney_entries)
        } else {
            format!(
                "Tournaments: {} wins / {} entries",
                c.tourney_wins, c.tourney_entries
            )
        });
        for line in &lines {
            list.texts.push(
                TextQuad::new(line, cx, y, 14.5 * s, [235, 240, 230, 255])
                    .aligned(TextAlign::Center),
            );
            y += 22.0 * s;
        }
        if result.sp_gained > 0 {
            list.texts.push(
                TextQuad::new(
                    &format!("SP +{}", result.sp_gained),
                    cx,
                    y,
                    13.5 * s,
                    [170, 220, 255, 255],
                )
                .aligned(TextAlign::Center),
            );
            y += 22.0 * s;
        }
        if self.tourney_week.is_some_and(|tw| tw.mistake) {
            list.texts.push(
                TextQuad::new(
                    self.tr(
                        "The call went unanswered… care miss +1",
                        "よびかけに こたえられなかった… ケアミス +1",
                    ),
                    cx,
                    y,
                    12.5 * s,
                    [255, 170, 150, 255],
                )
                .aligned(TextAlign::Center),
            );
        }
        let (_, _, cont) = card_rects(w, h);
        self.card_button(list, cont, self.tr("Continue", "つづける"), s, true);
    }

    fn shop_item_name(&self, item: ShopItem) -> &'static str {
        match item {
            ShopItem::HpUp => self.tr("HP boost", "HPアップ"),
            ShopItem::MpUp => self.tr("MP boost", "MPアップ"),
            ShopItem::AtkUp => self.tr("ATK boost", "こうげきアップ"),
            ShopItem::DefUp => self.tr("DEF boost", "ぼうぎょアップ"),
            ShopItem::SpcUp => self.tr("SPC boost", "とくしゅアップ"),
        }
    }

    fn shop_item_effect(&self, item: ShopItem) -> String {
        let b = &self.spec.raising;
        let (label, _) = match item {
            ShopItem::HpUp => ("HP", ()),
            ShopItem::MpUp => ("MP", ()),
            ShopItem::AtkUp => (self.tr("ATK", "攻"), ()),
            ShopItem::DefUp => (self.tr("DEF", "防"), ()),
            ShopItem::SpcUp => (self.tr("SPC", "特"), ()),
        };
        format!("{label} +{}", b.stat_up_gain)
    }

    /// The shop panel: seven rows, each row a buy button. Buying
    /// applies at once; a row the purse cannot afford shows its
    /// price in red, and a maxed stat shows MAX instead.
    fn hud_shop(&self, list: &mut DrawList, w: f32, h: f32, s: f32) {
        let Some(c) = &self.creature else { return };
        let b = &self.spec.raising;
        let (card, rows, close) = shop_rects(w, h);
        round_panel(
            list,
            card[0],
            card[1],
            card[2],
            card[3],
            14.0 * s,
            [14, 18, 26, 242],
            [255, 255, 255, 46],
            1.0,
            (0.0, 4.0, 70),
        );
        list.texts.push(
            TextQuad::new(
                self.tr("Shop", "ショップ"),
                w * 0.5,
                card[1] + 14.0 * s,
                19.0 * s,
                [255, 240, 200, 255],
            )
            .aligned(TextAlign::Center)
            .with_face(TextFace::Display),
        );
        list.texts.push(
            TextQuad::new(
                &format!("{} {}G", self.tr("Purse:", "所持金"), c.money),
                card[0] + card[2] - 12.0 * s,
                card[1] + 38.0 * s,
                13.0 * s,
                [255, 214, 140, 255],
            )
            .aligned(TextAlign::Right),
        );
        for (item, rect) in rows {
            let price = item.price(b);
            let maxed = item.stat().is_some_and(|st| c.stats.get(st) >= 99);
            let afford = c.money >= price;
            let fill = if maxed {
                [26, 28, 30, 200]
            } else if afford {
                [32, 44, 38, 238]
            } else {
                [30, 30, 34, 220]
            };
            round_panel(
                list,
                rect[0],
                rect[1],
                rect[2],
                rect[3],
                8.0 * s,
                fill,
                [255, 255, 255, 30],
                1.0,
                (0.0, 2.0, 40),
            );
            list.texts.push(TextQuad::new(
                self.shop_item_name(item),
                rect[0] + 10.0 * s,
                rect[1] + 9.0 * s,
                13.0 * s,
                [255, 255, 255, 255],
            ));
            list.texts.push(TextQuad::new(
                &self.shop_item_effect(item),
                rect[0] + 118.0 * s,
                rect[1] + 10.0 * s,
                11.0 * s,
                [200, 210, 195, 255],
            ));
            let (price_text, price_col) = if maxed {
                ("MAX".to_string(), [170, 175, 180, 255])
            } else if afford {
                (format!("{price}G"), [255, 214, 140, 255])
            } else {
                (format!("{price}G"), [240, 130, 120, 255])
            };
            list.texts.push(
                TextQuad::new(
                    &price_text,
                    rect[0] + rect[2] - 10.0 * s,
                    rect[1] + 9.0 * s,
                    13.0 * s,
                    price_col,
                )
                .aligned(TextAlign::Right),
            );
        }
        if let Some(note) = &self.shop_note {
            let (text, col) = match note {
                ShopNote::Bought(item) => (
                    if self.lang_ja {
                        format!("{} を かった！", self.shop_item_name(*item))
                    } else {
                        format!("Bought the {}!", self.shop_item_name(*item))
                    },
                    [180, 240, 170, 255],
                ),
                ShopNote::Denied(BuyError::InsufficientFunds) => (
                    self.tr("Not enough money…", "お金が たりない…").to_string(),
                    [255, 170, 150, 255],
                ),
                ShopNote::Denied(BuyError::Maxed) => (
                    self.tr("That stat is maxed", "その ステータスは MAXだ")
                        .to_string(),
                    [255, 170, 150, 255],
                ),
            };
            list.texts.push(
                TextQuad::new(&text, w * 0.5, card[1] + 272.0 * s, 13.0 * s, col)
                    .aligned(TextAlign::Center),
            );
        }
        self.card_button(list, close, self.tr("Close", "とじる"), s, false);
    }

    /// The month's meal choice (slice 5): a new month has turned
    /// (the calendar is the cue — the panel names the month), and
    /// the tamer picks what the partner eats until the next one.
    /// The paid meals show their price in red when the purse
    /// cannot cover them, and a refused tap leaves its note.
    fn hud_meal(&self, list: &mut DrawList, w: f32, h: f32, s: f32) {
        let Some(c) = &self.creature else { return };
        let card = self.card(list, w, h, s);
        let cx = w * 0.5;
        list.texts.push(
            TextQuad::new(
                self.tr("This month's meal", "今月のごはん"),
                cx,
                card[1] + 16.0 * s,
                19.0 * s,
                [255, 240, 200, 255],
            )
            .aligned(TextAlign::Center)
            .with_face(TextFace::Display),
        );
        let month_line = if self.lang_ja {
            format!(
                "{}年目 {}・{}週目 · 所持金 {}G",
                c.year(),
                match c.season() {
                    1 => "夏",
                    2 => "秋",
                    3 => "冬",
                    _ => "春",
                },
                c.week_of_year(),
                c.money
            )
        } else {
            format!(
                "Year {} · Week {} · {}G",
                c.year(),
                c.week_of_year(),
                c.money
            )
        };
        list.texts.push(
            TextQuad::new(
                &month_line,
                cx,
                card[1] + 44.0 * s,
                12.5 * s,
                [200, 210, 195, 255],
            )
            .aligned(TextAlign::Center),
        );
        for (meal, rect) in meal_rects(w, h) {
            let price = meal.price(&self.spec.raising);
            let afford = c.money >= price;
            let refused = self.meal_note == Some(meal);
            let label = format!("{} — {}", self.meal_name(meal), self.meal_effect(meal));
            let [x, y, bw, bh] = rect;
            let fill = if refused {
                [120, 60, 50, 255]
            } else if meal == Meal::Basic {
                [70, 130, 84, 255]
            } else if afford {
                [52, 58, 78, 255]
            } else {
                [40, 40, 46, 230]
            };
            round_panel(
                list,
                x,
                y,
                bw,
                bh,
                10.0 * s,
                fill,
                [255, 255, 255, 40],
                1.0,
                (0.0, 2.0, 50),
            );
            list.texts.push(
                TextQuad::new(
                    &label,
                    cx,
                    y + 13.0 * s,
                    12.5 * s,
                    if afford || meal == Meal::Basic {
                        [255, 255, 255, 255]
                    } else {
                        [240, 150, 140, 255]
                    },
                )
                .aligned(TextAlign::Center),
            );
        }
        if self.meal_note.is_some() {
            list.texts.push(
                TextQuad::new(
                    self.tr("Not enough money for that one…", "お金が たりない…"),
                    cx,
                    card[1] + card[3] - 30.0 * s,
                    12.5 * s,
                    [255, 170, 150, 255],
                )
                .aligned(TextAlign::Center),
            );
        }
    }

    /// The skill panel (slice 5): the seven skills as rows — the
    /// effect, the SP price, and the state (learned / affordable
    /// / out of reach). Stands alone like the shop's card.
    fn hud_skills(&self, list: &mut DrawList, w: f32, h: f32, s: f32) {
        let Some(c) = &self.creature else { return };
        let b = &self.spec.raising;
        let (card, rows, close) = skills_rects(w, h, c.techniques.len());
        round_panel(
            list,
            card[0],
            card[1],
            card[2],
            card[3],
            14.0 * s,
            [14, 18, 26, 242],
            [255, 255, 255, 46],
            1.0,
            (0.0, 4.0, 70),
        );
        list.texts.push(
            TextQuad::new(
                self.tr("Skills", "スキル"),
                w * 0.5,
                card[1] + 14.0 * s,
                19.0 * s,
                [255, 240, 200, 255],
            )
            .aligned(TextAlign::Center)
            .with_face(TextFace::Display),
        );
        list.texts.push(
            TextQuad::new(
                &format!("SP {}", c.sp),
                card[0] + card[2] - 12.0 * s,
                card[1] + 38.0 * s,
                13.0 * s,
                [170, 220, 255, 255],
            )
            .aligned(TextAlign::Right),
        );
        for (skill, rect) in rows {
            let cost = skill.cost(b);
            let known = c.skills.contains(&skill);
            let afford = c.sp >= cost;
            let fill = if known {
                [52, 62, 40, 238]
            } else if afford {
                [32, 44, 38, 238]
            } else {
                [30, 30, 34, 220]
            };
            round_panel(
                list,
                rect[0],
                rect[1],
                rect[2],
                rect[3],
                8.0 * s,
                fill,
                [255, 255, 255, 30],
                1.0,
                (0.0, 2.0, 40),
            );
            list.texts.push(TextQuad::new(
                self.skill_name(skill),
                rect[0] + 10.0 * s,
                rect[1] + 9.0 * s,
                13.0 * s,
                [255, 255, 255, 255],
            ));
            list.texts.push(TextQuad::new(
                &self.skill_effect(skill),
                rect[0] + 118.0 * s,
                rect[1] + 10.0 * s,
                11.0 * s,
                [200, 210, 195, 255],
            ));
            let (price_text, price_col) = if known {
                (
                    self.tr("Learned", "おぼえた").to_string(),
                    [170, 235, 170, 255],
                )
            } else if afford {
                (format!("{cost} SP"), [170, 220, 255, 255])
            } else {
                (format!("{cost} SP"), [240, 130, 120, 255])
            };
            list.texts.push(
                TextQuad::new(
                    &price_text,
                    rect[0] + rect[2] - 10.0 * s,
                    rect[1] + 9.0 * s,
                    13.0 * s,
                    price_col,
                )
                .aligned(TextAlign::Right),
            );
        }
        // The technique section (slice 8): its own band under
        // the skills, visibly a different family — warm fills
        // and gold names against the skills' cool rows. These
        // are chosen moves, not triggers: they are learned at
        // camp (and rarely at the arena), never bought.
        let sec_y = card[1] + technique_section_y() * s;
        list.quads.push(Quad::round(
            card[0] + 10.0 * s,
            sec_y - 6.0 * s,
            card[2] - 20.0 * s,
            1.5 * s,
            0.0,
            [255, 205, 92, 90],
        ));
        list.texts.push(TextQuad::new(
            self.tr("Techniques — learned at camp", "わざ（合宿で おぼえる）"),
            card[0] + 12.0 * s,
            sec_y,
            13.5 * s,
            [255, 205, 92, 255],
        ));
        if c.techniques.is_empty() {
            let rect = technique_row_rect(card, 0, s);
            list.texts.push(TextQuad::new(
                self.tr(
                    "No techniques yet — camp teaches them.",
                    "まだ わざは ない（合宿で おぼえる）",
                ),
                rect[0] + 10.0 * s,
                rect[1] + 5.0 * s,
                11.5 * s,
                [190, 195, 185, 255],
            ));
        }
        for (i, technique) in c.techniques.iter().enumerate() {
            let rect = technique_row_rect(card, i, s);
            round_panel(
                list,
                rect[0],
                rect[1],
                rect[2],
                rect[3],
                7.0 * s,
                [62, 44, 30, 238],
                [255, 205, 92, 40],
                1.0,
                (0.0, 2.0, 40),
            );
            list.texts.push(TextQuad::new(
                self.technique_name(*technique),
                rect[0] + 10.0 * s,
                rect[1] + 5.0 * s,
                12.5 * s,
                [255, 220, 140, 255],
            ));
            list.texts.push(TextQuad::new(
                &self.technique_effect(*technique),
                rect[0] + 118.0 * s,
                rect[1] + 6.0 * s,
                11.0 * s,
                [235, 225, 200, 255],
            ));
        }
        if let Some(note) = &self.skills_note {
            let (text, col) = match note {
                SkillsNote::Bought(skill) => (
                    if self.lang_ja {
                        format!("スキル『{}』を おぼえた！", self.skill_name(*skill))
                    } else {
                        format!("Learned the skill {}!", self.skill_name(*skill))
                    },
                    [180, 240, 170, 255],
                ),
                SkillsNote::Denied => (
                    self.tr("Not enough SP…", "SPが たりない…").to_string(),
                    [255, 170, 150, 255],
                ),
            };
            list.texts.push(
                TextQuad::new(&text, w * 0.5, card[1] + 40.0 * s, 12.5 * s, col)
                    .aligned(TextAlign::Center),
            );
        }
        self.card_button(list, close, self.tr("Close", "とじる"), s, false);
    }

    /// GAME: the HUD. The page draws the title card; in play, the kit
    /// draws the current screen.
    /// The camp panel (slice 8): one standalone card, four
    /// phases. Select offers the four focus trainings (each
    /// names the technique it favours) and the fee; departure
    /// sends them into the deep forest; the stay counts its
    /// weeks down as the partner trains in the clearing
    /// behind; the return is the block's summary, extended
    /// with the camp's gains and whatever technique the stay
    /// taught.
    fn hud_camp(&self, list: &mut DrawList, w: f32, h: f32, s: f32) {
        let Some(c) = &self.creature else { return };
        let b = &self.spec.raising;
        let card = camp_card(w, h);
        round_panel(
            list,
            card[0],
            card[1],
            card[2],
            card[3],
            14.0 * s,
            [14, 18, 26, 242],
            [255, 255, 255, 46],
            1.0,
            (0.0, 4.0, 70),
        );
        let cx = w * 0.5;
        let title = match self.camp_phase {
            CampPhase::Select => self.tr("Training camp (4 weeks)", "合宿（4週間）"),
            CampPhase::Departure => self.tr("Off to camp!", "合宿へ しゅっぱつ！"),
            CampPhase::Stay => self.tr("At camp…", "合宿中…"),
            CampPhase::Return => self.tr("Welcome home!", "合宿から ただいま！"),
        };
        list.texts.push(
            TextQuad::new(
                title,
                cx,
                card[1] + 14.0 * s,
                19.0 * s,
                [255, 240, 200, 255],
            )
            .aligned(TextAlign::Center)
            .with_face(TextFace::Display),
        );
        let mut y = card[1] + 48.0 * s;
        let line = |list: &mut DrawList, text: &str, col: [u8; 4], y: &mut f32| {
            list.texts
                .push(TextQuad::new(text, cx, *y, 13.0 * s, col).aligned(TextAlign::Center));
            *y += 22.0 * s;
        };
        match self.camp_phase {
            CampPhase::Select => {
                line(
                    list,
                    &if self.lang_ja {
                        format!(
                            "{}G · 1つの れんしゅうを 4週間 · のび {}%",
                            b.camp_fee,
                            b.camp_gain_pct - 100
                        )
                    } else {
                        format!(
                            "{}G - one focus for 4 weeks - gains +{}%",
                            b.camp_fee,
                            b.camp_gain_pct - 100
                        )
                    },
                    [220, 228, 210, 255],
                    &mut y,
                );
                line(
                    list,
                    self.tr(
                        "Fatigue and stress settle on return. Camp can teach a technique!",
                        "つかれと ストレスは 帰ってから。わざを おぼえるかも！",
                    ),
                    [190, 200, 185, 255],
                    &mut y,
                );
                for (action, rect) in camp_focus_rects(w, h) {
                    let (name, gain) = self.action_label(action);
                    round_panel(
                        list,
                        rect[0],
                        rect[1],
                        rect[2],
                        rect[3],
                        8.0 * s,
                        [32, 44, 38, 238],
                        [255, 255, 255, 30],
                        1.0,
                        (0.0, 2.0, 40),
                    );
                    list.texts.push(TextQuad::new(
                        name,
                        rect[0] + 10.0 * s,
                        rect[1] + 13.0 * s,
                        13.5 * s,
                        [255, 255, 255, 255],
                    ));
                    let hint = match Technique::focus_for(action) {
                        Some(t) => {
                            if self.lang_ja {
                                format!("{gain} · わざ『{}』", self.technique_name(t))
                            } else {
                                format!("{gain} - technique {}", self.technique_name(t))
                            }
                        }
                        None => gain,
                    };
                    list.texts.push(
                        TextQuad::new(
                            &hint,
                            rect[0] + rect[2] - 10.0 * s,
                            rect[1] + 14.0 * s,
                            11.5 * s,
                            [255, 220, 140, 255],
                        )
                        .aligned(TextAlign::Right),
                    );
                }
                if self.camp_error.is_some() {
                    list.texts.push(
                        TextQuad::new(
                            &self.camp_error_line(),
                            cx,
                            card[1] + card[3] - 76.0 * s,
                            12.5 * s,
                            [255, 150, 130, 255],
                        )
                        .aligned(TextAlign::Center),
                    );
                }
                self.card_button(
                    list,
                    camp_bottom_rect(w, h),
                    self.tr("Back", "もどる"),
                    s,
                    false,
                );
            }
            CampPhase::Departure => {
                let focus = c.camp.as_ref().map(|camp| camp.focus);
                let focus_name = focus.map(|a| self.action_label(a).0).unwrap_or("");
                line(
                    list,
                    &if self.lang_ja {
                        format!("{}を しゅうちゅうして 4週間", focus_name)
                    } else {
                        format!("Four weeks of {focus_name}")
                    },
                    [220, 228, 210, 255],
                    &mut y,
                );
                line(
                    list,
                    self.tr(
                        "Into the deep forest, with a friend along.",
                        "森の おくへ。サポーターも いっしょだ。",
                    ),
                    [190, 200, 185, 255],
                    &mut y,
                );
                self.card_button(
                    list,
                    camp_bottom_rect(w, h),
                    self.tr("Depart", "しゅっぱつ"),
                    s,
                    true,
                );
            }
            CampPhase::Stay => {
                let (focus_name, done) = match &c.camp {
                    Some(camp) => (self.action_label(camp.focus).0, camp.weeks_done),
                    None => ("", 0),
                };
                line(
                    list,
                    &if self.lang_ja {
                        format!("{} · {}週目 / 4週", focus_name, done + 1)
                    } else {
                        format!("{focus_name} - week {} of 4", done + 1)
                    },
                    [220, 228, 210, 255],
                    &mut y,
                );
                line(
                    list,
                    self.tr("Training deep in the forest…", "森の おくで れんしゅう中…"),
                    [190, 200, 185, 255],
                    &mut y,
                );
            }
            CampPhase::Return => {
                if let Some(r) = &self.camp_report {
                    let g = r.gains;
                    let mut gains: Vec<String> = Vec::new();
                    for (label, v) in [
                        ("HP", g.hp),
                        ("MP", g.mp),
                        (self.tr("ATK", "攻"), g.atk),
                        (self.tr("DEF", "防"), g.def),
                        (self.tr("SPC", "特"), g.spc),
                    ] {
                        if v != 0 {
                            gains.push(format!("{label} +{v}"));
                        }
                    }
                    line(
                        list,
                        &if gains.is_empty() {
                            self.tr("A quiet camp.", "しずかな 合宿だった").to_string()
                        } else {
                            gains.join(" · ")
                        },
                        [255, 246, 220, 255],
                        &mut y,
                    );
                    if r.sp_gained > 0 {
                        line(
                            list,
                            &format!("SP +{}", r.sp_gained),
                            [170, 220, 255, 255],
                            &mut y,
                        );
                    }
                    line(
                        list,
                        &if self.lang_ja {
                            format!("つかれ {} · ストレス {}", r.fatigue, r.stress)
                        } else {
                            format!("Fatigue {} - Stress {}", r.fatigue, r.stress)
                        },
                        [220, 228, 210, 255],
                        &mut y,
                    );
                    if let Some(t) = r.learned {
                        line(
                            list,
                            &if self.lang_ja {
                                format!("わざ『{}』を おぼえた！", self.technique_name(t))
                            } else {
                                format!("Learned the technique {}!", self.technique_name(t))
                            },
                            [255, 205, 92, 255],
                            &mut y,
                        );
                    }
                    if r.evolved.is_some() {
                        line(
                            list,
                            self.tr("And it evolved at camp!", "合宿で しんかした！"),
                            [255, 205, 92, 255],
                            &mut y,
                        );
                    }
                }
                self.card_button(
                    list,
                    camp_bottom_rect(w, h),
                    self.tr("Continue", "つづける"),
                    s,
                    true,
                );
            }
        }
    }

    pub fn hud(&self, w: u32, h: u32, _menu: bool) -> DrawList {
        let (w, h) = (w as f32, h as f32);
        self.size.set((w.max(1.0), h.max(1.0)));
        let s = hud_scale(w, h);
        let mut list = DrawList::default();
        if self.flow.phase == FlowPhase::Pause {
            list.texts.push(
                TextQuad::new(
                    self.tr("PAUSED", "一時停止"),
                    w * 0.5,
                    h * 0.4,
                    30.0 * s,
                    [255; 4],
                )
                .aligned(TextAlign::Center),
            );
            return list;
        }
        if self.flow.phase != FlowPhase::Play {
            return list;
        }
        match self.mode {
            Mode::Meeting => self.hud_meeting(&mut list, w, h, s),
            Mode::Evolution => {
                self.hud_home(&mut list, w, h, s);
                self.hud_evolution(&mut list, w, h, s);
            }
            Mode::Summary => {
                self.hud_home(&mut list, w, h, s);
                self.hud_summary(&mut list, w, h, s);
            }
            Mode::Tactics => {
                self.hud_home(&mut list, w, h, s);
                self.hud_tactics(&mut list, w, h, s);
            }
            Mode::Bracket => {
                // The bracket card stands alone, like the shop's:
                // it starts high on the screen, inside the home
                // panel's text band, and the renderer draws every
                // text after every quad.
                self.hud_bracket(&mut list, w, h, s);
            }
            Mode::Shop => {
                // The shop card stands alone: it starts higher than
                // the modal cards (seven rows to fit), inside the
                // home panel's text band — drawing the home HUD
                // behind it put the panel's labels on top of the
                // card (the renderer draws every text after every
                // quad). The purse is on the card itself.
                self.hud_shop(&mut list, w, h, s);
            }
            Mode::Meal => {
                // The meal card stands alone like the shop's: it
                // starts inside the home panel's text band.
                self.hud_meal(&mut list, w, h, s);
            }
            Mode::Skills => {
                // The skill card stands alone like the shop's:
                // seven rows to fit inside the text band.
                self.hud_skills(&mut list, w, h, s);
            }
            Mode::Graduation => {
                self.hud_home(&mut list, w, h, s);
                self.hud_graduation(&mut list, w, h, s);
            }
            Mode::Event => {
                self.hud_home(&mut list, w, h, s);
                self.hud_event(&mut list, w, h, s);
            }
            Mode::Graduates => {
                // The record card stands alone, like the shop's:
                // its rows start inside the home panel's text band.
                self.hud_graduates(&mut list, w, h, s);
            }
            Mode::Battle => self.hud_battle(&mut list, w, h, s),
            Mode::Result => {
                self.hud_battle(&mut list, w, h, s);
                self.hud_result(&mut list, w, h, s);
            }
            Mode::Tourney => self.hud_tourney(&mut list, w, h, s),
            Mode::Status => self.hud_status(&mut list, w, h, s),
            Mode::Camp => self.hud_camp(&mut list, w, h, s),
            _ => self.hud_home(&mut list, w, h, s),
        }
        // The tab bar (slice 6) rides the main screens, except
        // where a panel card runs into its band (tabs_shown).
        if self.tabs_shown(w, h) {
            self.draw_tabs(&mut list, w, h, s);
        }
        list
    }

    /// A tap on the canvas. True when a button used it.
    pub fn pointer_tap(&mut self, x: f32, y: f32, w: u32, h: u32) -> bool {
        if self.flow.phase != FlowPhase::Play {
            return false;
        }
        let (w, h) = (w.max(1) as f32, h.max(1) as f32);
        self.size.set((w, h));
        // The tab bar (slice 6) takes its taps first on the main
        // screens: switching tabs is pure navigation — it never
        // spends a week and never touches the dice.
        if self.tabs_shown(w, h) {
            if let Some(tab) = hit(&tab_rects(w, h), x, y) {
                self.go_tab(tab);
                return true;
            }
        }
        match self.mode {
            Mode::Meeting => {
                let (change, decide, _) = card_rects(w, h);
                let buttons = [(0u8, change), (1u8, decide)];
                match hit(&buttons, x, y) {
                    Some(0) => {
                        self.cycle_name();
                        true
                    }
                    Some(1) => {
                        self.decide_name();
                        true
                    }
                    _ => false,
                }
            }
            Mode::Home => {
                if hit(&[(0u8, header_rect(w, h))], x, y).is_some() {
                    self.open_status();
                    true
                } else if self
                    .creature
                    .as_ref()
                    .is_some_and(|c| c.week % 4 == 0 && c.camp.is_none())
                    && hit(&[(0u8, camp_entry_rect(w, h))], x, y).is_some()
                {
                    self.open_camp();
                    true
                } else if let Some(btn) = hit(&home_action_rects(w, h), x, y) {
                    match btn {
                        HomeAction::Act(action) => self.start_action(action),
                        HomeAction::Play => self.pet(),
                    }
                    true
                } else {
                    false
                }
            }
            Mode::Tourney => {
                if let Some(btn) = hit(&tourney_entry_rects(w, h), x, y) {
                    match btn {
                        HomeBtn::Open => {
                            // The festival's week turns the cup
                            // entry into the festival entry
                            // (slice 5).
                            let festival = self.creature.as_ref().is_some_and(|c| {
                                matches!(
                                    c.target_at(&self.spec.targets),
                                    Some(idx)
                                        if self.spec.targets[idx].kind == TargetKind::Festival
                                )
                            });
                            self.open_tactics(if festival {
                                TourneyKind::Festival
                            } else {
                                TourneyKind::Open
                            });
                        }
                        HomeBtn::Official => self.open_tactics(TourneyKind::Official),
                    }
                    true
                } else {
                    false
                }
            }
            Mode::Camp => match self.camp_phase {
                CampPhase::Select => {
                    if hit(&[(0u8, camp_bottom_rect(w, h))], x, y).is_some() {
                        self.mode = Mode::Home;
                        true
                    } else if let Some(action) = hit(&camp_focus_rects(w, h), x, y) {
                        self.start_camp(action);
                        true
                    } else {
                        false
                    }
                }
                CampPhase::Departure => {
                    if hit(&[(0u8, camp_bottom_rect(w, h))], x, y).is_some() {
                        self.camp_depart();
                        true
                    } else {
                        false
                    }
                }
                CampPhase::Stay => false,
                CampPhase::Return => {
                    // The return panel is modal: any tap closes it.
                    self.close_camp_return();
                    true
                }
            },
            Mode::Status => {
                let Some(c) = &self.creature else {
                    return false;
                };
                let (_, back) = status_rects(w, h, self.status_extra_lines(c).len());
                if hit(&[(0u8, back)], x, y).is_some() {
                    self.close_status();
                    true
                } else {
                    false
                }
            }
            Mode::Meal => {
                if let Some(meal) = hit(&meal_rects(w, h), x, y) {
                    self.choose_meal(meal);
                    true
                } else {
                    false
                }
            }
            Mode::Skills => {
                let (_, rows, close) = skills_rects(
                    w,
                    h,
                    self.creature
                        .as_ref()
                        .map(|c| c.techniques.len())
                        .unwrap_or(0),
                );
                if hit(&[(0u8, close)], x, y).is_some() {
                    self.close_skills();
                    true
                } else if let Some(skill) = hit(&rows, x, y) {
                    self.learn_skill(skill);
                    true
                } else {
                    false
                }
            }
            Mode::Tactics => {
                let (rects, cancel) = tactic_rects(w, h);
                if hit(&[(0u8, cancel)], x, y).is_some() {
                    if self.bracket.is_some() {
                        // Between matches the week is already spent:
                        // cancel returns to the bracket panel.
                        self.mode = Mode::Bracket;
                    } else {
                        self.tourney_pick = None;
                        self.mode = Mode::Home;
                    }
                    true
                } else if let Some(tactic) = hit(&rects, x, y) {
                    if self.bracket.is_some() {
                        self.pick_tactic(tactic);
                    } else {
                        self.start_battle(tactic);
                    }
                    true
                } else {
                    false
                }
            }
            Mode::Bracket => {
                let Some(bracket) = &self.bracket else {
                    return false;
                };
                let rounds = bracket.rounds().len();
                let matches: usize = bracket.rounds().iter().map(|r| r.len()).sum();
                let (_, button) = bracket_rects(w, h, rounds, matches);
                if hit(&[(0u8, button)], x, y).is_some() {
                    self.bracket_continue();
                    true
                } else {
                    false
                }
            }
            Mode::Battle => {
                let (speed_rect, skip_rect) = battle_buttons(w, h);
                if hit(&[(0u8, speed_rect)], x, y).is_some() {
                    self.toggle_speed();
                    true
                } else if hit(&[(0u8, skip_rect)], x, y).is_some() {
                    self.skip_battle();
                    true
                } else if hit(&[(0u8, cheer_rect(w, h))], x, y).is_some() {
                    self.cheer();
                    true
                } else {
                    false
                }
            }
            Mode::Event => {
                if self.event_done {
                    // The result phase is modal: any tap closes it.
                    self.close_event();
                    true
                } else {
                    let Some(ev) = self.current_event() else {
                        return false;
                    };
                    let rects: Vec<(usize, [f32; 4])> = event_rects(w, h, ev.choices.len())
                        .into_iter()
                        .enumerate()
                        .collect();
                    if let Some(choice) = hit(&rects, x, y) {
                        self.choose_event(choice);
                        true
                    } else {
                        false
                    }
                }
            }
            Mode::Result => {
                // The panel is modal: any tap closes it.
                self.close_result();
                true
            }
            Mode::Shop => {
                let (_, rows, close) = shop_rects(w, h);
                if hit(&[(0u8, close)], x, y).is_some() {
                    self.close_shop();
                    true
                } else if let Some(item) = hit(&rows, x, y) {
                    self.buy_item(item);
                    true
                } else {
                    false
                }
            }
            Mode::Evolution | Mode::Summary => {
                // The panel is modal: any tap closes it.
                self.close_panel();
                true
            }
            Mode::Graduation => {
                // The ceremony is modal: any tap advances it.
                self.advance_graduation();
                true
            }
            Mode::Graduates => {
                let Some(c) = &self.creature else {
                    return false;
                };
                let shown = c.graduates.len().min(GRADUATES_SHOWN);
                let overflow = c.graduates.len() > GRADUATES_SHOWN;
                let status = graduates_status_rect(w, h, shown.max(1), overflow);
                let (_, close) = graduates_rects(w, h, shown.max(1), overflow);
                if hit(&[(0u8, status)], x, y).is_some() {
                    self.open_status();
                    true
                } else if hit(&[(0u8, close)], x, y).is_some() {
                    self.close_graduates();
                    true
                } else {
                    false
                }
            }
            Mode::Acting => false,
        }
    }
}

// ------------------------------------------------------------ the host ----

impl Kit for CreatureTamer {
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
        self.t += dt;
        self.mixer.update(dt);
    }
    fn rebuild(&mut self) {
        self.build_doc();
    }
}

impl crate::kit_host::KitHost for CreatureTamer {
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
        CreatureTamer::confirm(self)
    }
    fn show_title(&mut self) {
        CreatureTamer::show_title(self)
    }
    fn pointer(&mut self, x: f32, y: f32, width: u32, height: u32) -> bool {
        self.pointer_tap(x, y, width, height)
    }
    fn on_key(&mut self, name: &str, down: bool) -> bool {
        if !down || self.flow.phase != FlowPhase::Play {
            return false;
        }
        // Desktop testing: 1..7 fire the home controls in order
        // (1-4 trainings, 5 rest, 6 the free pat, 7 the skill
        // panel), 8 / 9 open the tournaments, 0 opens the shop.
        if self.mode == Mode::Home {
            match name {
                "c" | "C" => {
                    // The camp entry (slice 8), at block boundaries.
                    self.open_camp();
                    return self.mode == Mode::Camp;
                }
                "8" | "Digit8" => {
                    self.open_tactics(TourneyKind::Open);
                    return true;
                }
                "9" | "Digit9" => {
                    self.open_tactics(TourneyKind::Official);
                    return true;
                }
                "0" | "Digit0" => {
                    self.open_shop();
                    return true;
                }
                _ => {}
            }
            match name {
                "1" | "Digit1" => self.start_action(Action::ALL[0]),
                "2" | "Digit2" => self.start_action(Action::ALL[1]),
                "3" | "Digit3" => self.start_action(Action::ALL[2]),
                "4" | "Digit4" => self.start_action(Action::ALL[3]),
                "5" | "Digit5" => self.start_action(Action::ALL[4]),
                "6" | "Digit6" => self.pet(),
                "7" | "Digit7" => self.open_skills(),
                _ => return false,
            }
            return true;
        }
        if matches!(self.mode, Mode::Tourney | Mode::Status) {
            // The tab bar's screens (slice 6): Escape backs out
            // to the home screen, like the panels' close keys.
            if matches!(name, "Escape" | "0" | "Digit0") {
                self.mode = Mode::Home;
                return true;
            }
            return false;
        }
        if self.mode == Mode::Meal {
            match name {
                "1" | "Digit1" => self.choose_meal(Meal::Basic),
                "2" | "Digit2" => self.choose_meal(Meal::Mid),
                "3" | "Digit3" => self.choose_meal(Meal::Premium),
                _ => return false,
            }
            return true;
        }
        if self.mode == Mode::Camp {
            match self.camp_phase {
                CampPhase::Select => match name {
                    "1" | "Digit1" => self.start_camp(Action::Marathon),
                    "2" | "Digit2" => self.start_camp(Action::Meditate),
                    "3" | "Digit3" => self.start_camp(Action::Sparring),
                    "4" | "Digit4" => self.start_camp(Action::Magic),
                    "Escape" | "0" | "Digit0" => {
                        self.mode = Mode::Home;
                    }
                    _ => return false,
                },
                CampPhase::Departure => match name {
                    "Enter" | " " | "Space" => self.camp_depart(),
                    _ => return false,
                },
                CampPhase::Stay => return false,
                CampPhase::Return => match name {
                    "Enter" | " " | "Space" => self.close_camp_return(),
                    _ => return false,
                },
            }
            return true;
        }
        if self.mode == Mode::Skills {
            if matches!(name, "Escape" | "0" | "Digit0") {
                self.close_skills();
                return true;
            }
            return false;
        }
        if self.mode == Mode::Tactics {
            match name {
                "1" | "Digit1" => {
                    if self.bracket.is_some() {
                        self.pick_tactic(Tactic::Attack)
                    } else {
                        self.start_battle(Tactic::Attack)
                    }
                }
                "2" | "Digit2" => {
                    if self.bracket.is_some() {
                        self.pick_tactic(Tactic::Balanced)
                    } else {
                        self.start_battle(Tactic::Balanced)
                    }
                }
                "3" | "Digit3" => {
                    if self.bracket.is_some() {
                        self.pick_tactic(Tactic::Magic)
                    } else {
                        self.start_battle(Tactic::Magic)
                    }
                }
                "Escape" | "0" | "Digit0" => {
                    if self.bracket.is_some() {
                        self.mode = Mode::Bracket;
                    } else {
                        self.tourney_pick = None;
                        self.mode = Mode::Home;
                    }
                }
                _ => return false,
            }
            return true;
        }
        if self.mode == Mode::Battle {
            if matches!(name, "c" | "C" | "Space") {
                self.cheer();
                return true;
            }
            return false;
        }
        if self.mode == Mode::Shop {
            match name {
                "Escape" | "0" | "Digit0" => {
                    self.close_shop();
                    return true;
                }
                _ => {}
            }
            let idx = match name {
                "1" | "Digit1" => 0,
                "2" | "Digit2" => 1,
                "3" | "Digit3" => 2,
                "4" | "Digit4" => 3,
                "5" | "Digit5" => 4,
                _ => return false,
            };
            self.buy_item(ShopItem::ALL[idx]);
            return true;
        }
        if matches!(name, "Enter" | "NumpadEnter" | "Space") {
            match self.mode {
                Mode::Meeting => {
                    self.decide_name();
                    return true;
                }
                Mode::Evolution | Mode::Summary => {
                    self.close_panel();
                    return true;
                }
                Mode::Result => {
                    self.close_result();
                    return true;
                }
                Mode::Bracket => {
                    self.bracket_continue();
                    return true;
                }
                _ => {}
            }
        }
        false
    }
    fn tick(&mut self, dt: f32) {
        tick_frame(self, dt);
    }
    fn hud(&self, width: u32, height: u32, menu: bool) -> DrawList {
        CreatureTamer::hud(self, width, height, menu)
    }
    fn walk(&mut self, _lx: f32, _lz: f32, _jump: bool) {}
    fn touch(&mut self, _ev: PointerEvent, _w: u32, _h: u32, _t: f32) {}
    fn save_json(&self) -> Option<String> {
        self.creature
            .as_ref()
            .map(|c| json!({"v": 1, "creature": c, "best_total": self.best_total}).to_string())
    }
    fn uses_swipe(&self) -> bool {
        // The kit reads the pointer itself (the buttons): the page
        // hides its own pads.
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

    /// A game past the meeting, on the home screen. Since
    /// slice 5 the meeting hands over to the first month's meal
    /// choice; homed picks the free basic meal.
    fn homed() -> CreatureTamer {
        let mut g = CreatureTamer::new(CreatureTamerSpec::default());
        g.confirm();
        assert_eq!(g.mode, Mode::Meeting);
        g.decide_name();
        assert_eq!(g.mode, Mode::Meal);
        g.choose_meal(Meal::Basic);
        assert_eq!(g.mode, Mode::Home);
        g
    }

    /// Run the kit clock until the current action has applied.
    fn settle(g: &mut CreatureTamer) {
        for _ in 0..400 {
            if g.mode != Mode::Acting {
                return;
            }
            g.tick(DT);
        }
        panic!("the action never applied");
    }

    fn tap_button(g: &mut CreatureTamer, action: Action) {
        let rects = home_action_rects(390.0, 844.0);
        let (_, r) = rects
            .iter()
            .find(|(a, _)| *a == HomeAction::Act(action))
            .unwrap();
        let (cx, cy) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        assert!(g.pointer_tap(cx, cy, 390, 844), "the {action:?} button");
        settle(g);
    }

    #[test]
    fn the_default_spec_is_valid_and_strict() {
        CreatureTamerSpec::default().validate().unwrap();
        let mut v = CreatureTamer::new(CreatureTamerSpec::default()).world_value()["game"].clone();
        v["bogus"] = json!(1);
        assert!(CreatureTamerSpec::from_value(&v).is_err());
        let bad = CreatureTamerSpec {
            line: vec![],
            ..CreatureTamerSpec::default()
        };
        assert!(bad.validate().is_err());
    }

    #[test]
    fn the_meeting_names_the_creature_and_opens_the_home() {
        let mut g = CreatureTamer::new(CreatureTamerSpec::default());
        assert_eq!(g.phase_name(), "title");
        g.confirm();
        assert_eq!(g.mode, Mode::Meeting);
        assert_eq!(g.offered_name(), DEFAULT_NAME);
        g.cycle_name();
        assert_ne!(g.offered_name(), DEFAULT_NAME);
        g.decide_name();
        let c = g.creature.as_ref().unwrap();
        assert_eq!(c.name, g.offered_name());
        assert_eq!(c.stats.total(), 48);
        // Slice 5: the first month's meal choice opens the
        // generation, then the home screen.
        assert_eq!(g.mode, Mode::Meal);
        g.choose_meal(Meal::Basic);
        assert_eq!(g.mode, Mode::Home);
        assert!(g.save_json().is_some(), "a named creature is a save");
    }

    #[test]
    fn a_training_tap_plays_then_applies_a_week() {
        let mut g = homed();
        tap_button(&mut g, Action::Marathon);
        let c = g.creature.as_ref().unwrap();
        assert_eq!(c.week, 1);
        assert_eq!(c.stats.hp, 17);
        assert_eq!(g.state_value()["mode"], "home");
        tap_button(&mut g, Action::Sparring);
        let c = g.creature.as_ref().unwrap();
        assert_eq!((c.stats.atk, c.stats.def), (10, 10));
    }

    #[test]
    fn four_weeks_close_on_the_summary() {
        let mut g = homed();
        // The block-gain pins below are the raw training table:
        // clear the village away so no supporter bonus rides
        // them (the bonus itself is pinned in raising's tests).
        g.spec.supporters = Vec::new();
        g.spec.bond_events = Vec::new();
        for a in [
            Action::Marathon,
            Action::Meditate,
            Action::Sparring,
            Action::Rest,
        ] {
            tap_button(&mut g, a);
        }
        // An event may queue ahead of the summary (the dice
        // decide): pick its first choice, close it, and the
        // summary opens behind it.
        if g.mode == Mode::Event {
            g.choose_event(0);
            g.close_event();
        }
        assert_eq!(g.mode, Mode::Summary);
        let block = g.block.unwrap();
        assert_eq!((block.hp, block.atk, block.def), (3, 2, 2));
        // Slice 5: closing the summary hands over to the new
        // month's meal choice, then home.
        g.close_panel();
        assert_eq!(g.mode, Mode::Meal);
        g.choose_meal(Meal::Basic);
        assert_eq!(g.mode, Mode::Home);
    }

    #[test]
    fn the_care_strip_keeps_the_decision_meters_on_home() {
        // Slice 6.1: the fatigue and the stress ride a slim
        // strip under the header — the meters a week is decided
        // by never leave home again. Slice 8: the belly left
        // this game (the part keeps the meter; this kit's
        // balance disables it), so neither its label nor its
        // hearts ride the strip any more.
        let mut g = homed();
        g.set_lang("ja");
        let (w, h) = (390.0, 844.0);
        let s = hud_scale(w, h);
        let mut list = DrawList::default();
        g.hud_home(&mut list, w, h, s);
        let in_strip = |t: &TextQuad| t.y >= 56.0 * s && t.y < 82.0 * s;
        for label in ["つかれ", "ストレス"] {
            assert!(
                list.texts.iter().any(|t| in_strip(t) && t.text == label),
                "the strip names {label}: {:?}",
                list.texts.iter().map(|t| &t.text).collect::<Vec<_>>()
            );
        }
        assert!(
            !list
                .texts
                .iter()
                .any(|t| in_strip(t) && (t.text == "おなか" || t.text.contains('♥'))),
            "no belly on the strip since slice 8"
        );
        // Fresh, the fatigue bar is calm; at 90 it turns urgent
        // (the tired line crossed, the failure chance high).
        assert!(
            !list
                .quads
                .iter()
                .any(|q| q.y >= 58.0 * s && q.y < 82.0 * s && q.color == [240, 120, 90, 255]),
            "no urgent bar on a fresh creature"
        );
        g.creature.as_mut().unwrap().care.fatigue = 90;
        let mut list = DrawList::default();
        g.hud_home(&mut list, w, h, s);
        assert!(
            list.quads
                .iter()
                .any(|q| q.y >= 58.0 * s && q.y < 82.0 * s && q.color == [240, 120, 90, 255]),
            "the fatigue bar turns urgent at 90"
        );
        assert!(
            list.texts.iter().any(|t| in_strip(t) && t.text == "90"),
            "and its number rides along"
        );
    }

    #[test]
    fn the_summary_card_grows_past_its_lines() {
        // Slice 6.1 (Bug A): a fullest summary — all five stats
        // gained, the target lines present — is nine lines, and
        // every one of them must clear the continue button at
        // both phone sizes.
        let mut g = homed();
        g.set_lang("ja");
        g.block = Some(Stats {
            hp: 3,
            mp: 3,
            atk: 2,
            def: 2,
            spc: 3,
        });
        g.mode = Mode::Summary;
        for (w, h) in [(390.0, 844.0), (360.0, 640.0)] {
            let s = hud_scale(w, h);
            let mut list = DrawList::default();
            g.hud_summary(&mut list, w, h, s);
            assert_eq!(
                list.texts.len(),
                11,
                "{w}x{h}: title + nine lines + the button's label"
            );
            let button = list
                .quads
                .iter()
                .find(|q| q.color == [70, 130, 84, 255])
                .unwrap_or_else(|| panic!("{w}x{h}: the continue button is drawn"));
            for t in &list.texts {
                if t.text == "つづける" {
                    continue;
                }
                assert!(
                    t.y + t.size <= button.y + 1.0,
                    "{w}x{h}: {:?} (bottom {}) clears the button (top {})",
                    t.text,
                    t.y + t.size,
                    button.y
                );
            }
            // The card wraps the button and stays on screen.
            let card = list
                .quads
                .iter()
                .find(|q| q.color == [14, 18, 26, 238])
                .expect("the summary card");
            assert!(
                card.y + card.h >= button.y + button.h,
                "{w}x{h}: the card wraps the button"
            );
            assert!(card.y + card.h <= h, "{w}x{h}: the card stays on screen");
        }
    }

    #[test]
    fn a_slipped_target_marks_missed_and_the_summary_points_onward() {
        // Slice 6.1 (Bug B, Saka's device find): week 36 is the
        // exam target's week. Resting through it lets the target
        // slip — it must be marked missed as the week turns,
        // and the summary closing that block must name the W47
        // festival as next, never the target just passed.
        let mut g = elder_game(35);
        g.set_lang("ja");
        assert_eq!(
            g.creature.as_ref().unwrap().next_target(&g.spec.targets),
            Some(3),
            "on its eve the exam target is next"
        );
        tap_button(&mut g, Action::Rest);
        if g.mode == Mode::Event {
            g.choose_event(0);
            g.close_event();
        }
        assert_eq!(g.mode, Mode::Summary);
        let c = g.creature.as_ref().unwrap();
        assert_eq!(c.week, 36);
        assert_eq!(
            c.targets[3],
            TargetState::Missed,
            "marked missed at the moment its week passed"
        );
        assert_eq!(c.next_target(&g.spec.targets), Some(4));
        let t = hud_texts(&g);
        assert!(
            t.iter().any(|x| x.contains("つぎの目標： 47週")),
            "the summary points at the festival: {t:?}"
        );
        assert!(
            !t.iter().any(|x| x.contains("つぎの目標： 36週")),
            "never back at the slipped target: {t:?}"
        );
    }

    #[test]
    fn evolution_swaps_the_stage_and_the_body() {
        // A save one week short of the young threshold, one sparring
        // away from the total.
        let mut c = Creature::new_baby("モコ".into(), &Balance::default());
        c.pending_meal = false;
        c.week = 7;
        c.stats = Stats {
            hp: 20,
            mp: 10,
            atk: 13,
            def: 13,
            spc: 8,
        };
        c.care.fatigue = 0;
        let world = json!({
            "version": 1, "genre": GAME_ID,
            "game": CreatureTamer::new(CreatureTamerSpec::default()).world_value()["game"],
            "save": {"v": 1, "creature": c, "best_total": 64},
        });
        let mut g = CreatureTamer::from_json(&world.to_string()).unwrap();
        assert_eq!(g.mode, Mode::Home, "a save opens on the home screen");
        g.confirm();
        tap_button(&mut g, Action::Sparring);
        let c = g.creature.as_ref().unwrap();
        assert_eq!(c.stage, Stage::Young);
        assert_eq!(
            g.mode,
            Mode::Evolution,
            "week 8 also closes a block: evolution first"
        );
        // The document now wears the second body (where it is mounted).
        let doc = g.document();
        // Slice 5: the pet walks first, the four supporters stand
        // around the clearing behind it — as walkers where their
        // bodies are mounted. Without a body (a clean checkout) a
        // supporter holds its spot as a stand-in prop instead, so
        // the count follows the same gates production branches on.
        let crowd = g
            .spec
            .supporters
            .iter()
            .filter(|s| glb_ready(&s.glb))
            .count();
        assert_eq!(
            doc.walkers.len(),
            1 + crowd,
            "the pet plus the mounted supporters"
        );
        if crate::hop_beat::glb_ready(&g.spec.line[1].glb) {
            assert_eq!(
                doc.walkers[0].gltf.as_deref(),
                Some(g.spec.line[1].glb.as_str())
            );
            assert_eq!(
                doc.declared_walkers.len(),
                11,
                "three bodies, four supporters and four villagers declared"
            );
        }
        g.close_panel();
        assert_eq!(g.mode, Mode::Summary, "the block summary follows");
        g.close_panel();
        assert_eq!(g.mode, Mode::Meal, "then the new month's meal choice");
        g.choose_meal(Meal::Basic);
        assert_eq!(g.mode, Mode::Home);
    }

    #[test]
    fn the_save_round_trips_through_from_json() {
        let mut g = homed();
        tap_button(&mut g, Action::Magic);
        let save = g.save_json().unwrap();
        let world = json!({
            "version": 1, "genre": GAME_ID,
            "game": g.world_value()["game"],
            "save": serde_json::from_str::<Value>(&save).unwrap(),
        });
        let back = CreatureTamer::from_json(&world.to_string()).unwrap();
        assert_eq!(back.creature, g.creature);
        assert_eq!(back.mode, Mode::Home);
        // A fresh game has no save and starts at the meeting.
        let fresh = CreatureTamer::new(CreatureTamerSpec::default());
        assert!(fresh.save_json().is_none());
        assert_eq!(fresh.mode, Mode::Meeting);
    }

    #[test]
    fn the_hud_names_the_pet_and_the_buttons() {
        let mut g = homed();
        g.set_lang("ja");
        let hud = g.hud(390, 844, false);
        let texts: Vec<&str> = hud.texts.iter().map(|t| t.text.as_str()).collect();
        assert!(texts.iter().any(|t| t.contains(DEFAULT_NAME)), "{texts:?}");
        assert!(texts.contains(&"マラソン"), "{texts:?}");
        assert!(texts.contains(&"せいれい修行"), "{texts:?}");
        assert!(texts.contains(&"スパーリング"), "{texts:?}");
    }

    #[test]
    fn the_marathon_pet_faces_its_own_motion() {
        // Regression for the slice-1.1 device report: the lap yaw was
        // atan2(-dx, -dz), so the pet ran the lap backwards.
        let mut g = homed();
        g.start_action(Action::Marathon);
        assert_eq!(g.mode, Mode::Acting);
        for p in [0.08_f32, 0.3, 0.55, 0.8] {
            g.act_t = g.act_len * (1.0 - p);
            let (pos, yaw) = g.pet_pose();
            g.act_t = g.act_len * (1.0 - (p + 0.02));
            let (next, _) = g.pet_pose();
            let dir = [next[0] - pos[0], next[2] - pos[2]];
            let len = (dir[0] * dir[0] + dir[1] * dir[1]).sqrt();
            let dot = (yaw.sin() * dir[0] + yaw.cos() * dir[1]) / len;
            assert!(dot > 0.99, "at p={p} the pet faces {dot:.3} of its motion");
        }
    }

    #[test]
    fn the_static_poses_face_their_subjects() {
        // The same flipped frame turned the home pet's back to the
        // camera and the sparring pet's back to the dummy.
        let mut g = homed();
        let (_, yaw) = g.pet_pose();
        assert!(yaw.cos() > 0.99, "home faces the camera (+z), yaw {yaw}");
        g.start_action(Action::Sparring);
        let (_, yaw) = g.pet_pose();
        assert!(yaw.sin() > 0.99, "sparring faces the dummy (+x), yaw {yaw}");
    }

    #[test]
    fn a_great_success_doubles_the_gain_and_raises_the_banner() {
        let spec = CreatureTamerSpec {
            raising: Balance {
                great_chance_pct: 100,
                ..Balance::default()
            },
            ..CreatureTamerSpec::default()
        };
        let mut g = CreatureTamer::new(spec);
        g.confirm();
        g.decide_name();
        g.choose_meal(Meal::Basic);
        tap_button(&mut g, Action::Marathon);
        let c = g.creature.as_ref().unwrap();
        assert_eq!(c.stats.hp, 20, "14 + 3 x 2");
        assert!(g.great_pop > 0.0, "the celebration pulse is running");
        g.set_lang("ja");
        let hud = g.hud(390, 844, false);
        let texts: Vec<&str> = hud.texts.iter().map(|t| t.text.as_str()).collect();
        assert!(texts.iter().any(|t| t.contains("大成功")), "{texts:?}");
        assert!(texts.iter().any(|t| t.contains("HP +6")), "{texts:?}");
    }

    /// Drive a tournament from its entry panel to the result
    /// panel: the entry pick spends the week, the bracket panel
    /// gates the first match, later matches take a fresh pick,
    /// and a cheer answers whenever the creature is hurt and one
    /// is left (cheers spend no dice, so the drive is exact).
    fn settle_tournament(g: &mut CreatureTamer, tactic: Tactic) {
        if g.mode == Mode::Tactics {
            g.start_battle(tactic);
        }
        for _ in 0..30000 {
            match g.mode {
                Mode::Result => return,
                Mode::Bracket => g.bracket_continue(),
                Mode::Tactics => g.pick_tactic(tactic),
                Mode::Battle => {
                    let hurt = g.battle.as_ref().is_some_and(|b| {
                        !b.finished()
                            && b.cheers_left() > 0
                            && b.player_hp() * 2 < b.player_max_hp()
                    });
                    if hurt {
                        g.cheer();
                    }
                    g.tick(DT);
                }
                _ => g.tick(DT),
            }
        }
        panic!("the tournament never settled");
    }

    #[test]
    fn an_open_tournament_fights_to_a_result_and_pays() {
        let mut g = homed();
        let (money0, week0) = (
            g.creature.as_ref().unwrap().money,
            g.creature.as_ref().unwrap().week,
        );
        g.open_tactics(TourneyKind::Open);
        assert_eq!(g.mode, Mode::Tactics);
        assert_eq!(g.state_value()["mode"], "tactics");
        g.start_battle(Tactic::Attack);
        assert_eq!(g.mode, Mode::Bracket, "the bracket panel opens first");
        assert_eq!(g.state_value()["mode"], "bracket");
        let c = g.creature.as_ref().unwrap();
        assert_eq!(c.week, week0 + 1, "the tournament spent the week");
        assert_eq!(c.care.fatigue, 20, "the entry fatigue applied");
        assert_eq!(c.tourney_entries, 1);
        settle_tournament(&mut g, Tactic::Attack);
        let c = g.creature.as_ref().unwrap();
        assert!(
            c.money > money0,
            "a title pays the prize, a loss the consolation: {} -> {}",
            money0,
            c.money
        );
        assert!(g.battle_result.is_some());
        assert_eq!(g.state_value()["mode"], "result");
        g.close_result();
        assert_eq!(g.mode, Mode::Home);
        assert!(g.save_json().is_some(), "the settled week is a save");
    }

    #[test]
    fn backing_out_of_the_tactics_panel_spends_nothing() {
        let mut g = homed();
        g.open_tactics(TourneyKind::Open);
        let (_, cancel) = tactic_rects(390.0, 844.0);
        let (cx, cy) = (cancel[0] + cancel[2] / 2.0, cancel[1] + cancel[3] / 2.0);
        assert!(g.pointer_tap(cx, cy, 390, 844));
        assert_eq!(g.mode, Mode::Home);
        let c = g.creature.as_ref().unwrap();
        assert_eq!(c.week, 0, "no week was spent");
        assert_eq!(c.tourney_entries, 0);
    }

    #[test]
    fn the_official_exam_promotes_a_ready_creature() {
        // A strong, bonded creature in the season's final week
        // (week 6 of the year: five weeks completed). The bond
        // keeps its tactics listened to on the three-match path,
        // and the caster spread ends every match before the foe
        // can answer: a cast from 60 SPC out-damages any HP pool
        // the path can roll (at most 71, on a semifinal tank).
        let mut c = Creature::new_baby("モコ".into(), &Balance::default());
        c.pending_meal = false;
        c.week = 5;
        c.care.loyalty = 80;
        c.stats = Stats {
            hp: 45,
            mp: 30,
            atk: 5,
            def: 15,
            spc: 60,
        };
        let world = json!({
            "version": 1, "genre": GAME_ID,
            "game": CreatureTamer::new(CreatureTamerSpec::default()).world_value()["game"],
            "save": {"v": 1, "creature": c, "best_total": 155},
        });
        let mut g = CreatureTamer::from_json(&world.to_string()).unwrap();
        g.confirm();
        assert!(g.creature.as_ref().unwrap().official_available());
        g.open_tactics(TourneyKind::Official);
        assert_eq!(g.mode, Mode::Tactics);
        settle_tournament(&mut g, Tactic::Balanced);
        assert!(g.battle_won, "a 155-total caster passes the B exam");
        let result = g.battle_result.unwrap();
        assert_eq!(result.ranked_up, Some(Rank::B));
        assert_eq!(result.prize, 500);
        let c = g.creature.as_ref().unwrap();
        assert_eq!(c.rank, Rank::B);
        assert_eq!(c.money, 300 + 500);
        g.close_result();
        assert_eq!(g.mode, Mode::Home);
        // The examination is gone until the next season closes.
        g.open_tactics(TourneyKind::Official);
        assert_eq!(g.mode, Mode::Home, "no second exam this season");
    }

    #[test]
    fn the_bracket_panel_stands_between_matches_and_hp_restores() {
        // A strong, bonded caster in an open cup (the exam test's
        // spread: its casts end matches before the foe answers).
        // It spends MP in its semifinal, meets the bracket panel,
        // then starts the final with HP, MP and cheers restored.
        let mut c = Creature::new_baby("モコ".into(), &Balance::default());
        c.pending_meal = false;
        c.care.loyalty = 80;
        c.stats = Stats {
            hp: 45,
            mp: 30,
            atk: 5,
            def: 15,
            spc: 60,
        };
        let world = json!({
            "version": 1, "genre": GAME_ID,
            "game": CreatureTamer::new(CreatureTamerSpec::default()).world_value()["game"],
            "save": {"v": 1, "creature": c, "best_total": 155},
        });
        let mut g = CreatureTamer::from_json(&world.to_string()).unwrap();
        g.confirm();
        g.open_tactics(TourneyKind::Open);
        g.start_battle(Tactic::Magic);
        assert_eq!(g.mode, Mode::Bracket);
        g.bracket_continue();
        assert_eq!(g.mode, Mode::Battle, "the semifinal is live");
        // One cast in, the MP is spent — the restore below has
        // something to prove.
        let bal = g.spec.raising.clone();
        {
            let b = g.battle.as_mut().unwrap();
            b.step(&bal);
            assert!(b.player_mp() < 30, "the cast spent MP: {}", b.player_mp());
        }
        for _ in 0..30000 {
            if g.mode != Mode::Battle {
                break;
            }
            let hurt = g.battle.as_ref().is_some_and(|b| {
                !b.finished() && b.cheers_left() > 0 && b.player_hp() * 2 < b.player_max_hp()
            });
            if hurt {
                g.cheer();
            }
            g.tick(DT);
        }
        assert_eq!(
            g.mode,
            Mode::Bracket,
            "a won semifinal returns to the panel"
        );
        let bracket = g.bracket.as_ref().unwrap();
        assert_eq!(bracket.rounds()[0][0].winner, Some(0), "our semifinal");
        assert!(
            bracket.rounds()[0][1].winner.is_some(),
            "the other semifinal was settled too"
        );
        assert!(bracket.player_opponent().is_some(), "a finalist waits");
        // The final starts fresh: a new pick, full gauges.
        g.bracket_continue();
        assert_eq!(g.mode, Mode::Tactics);
        g.pick_tactic(Tactic::Attack);
        assert_eq!(g.mode, Mode::Battle);
        let b = g.battle.as_ref().unwrap();
        assert_eq!(b.player_hp(), b.player_max_hp(), "HP restored");
        assert_eq!(b.player_mp(), 30, "MP restored");
        assert_eq!(b.cheers_left(), 3, "cheers restored");
    }

    #[test]
    fn the_bracket_panel_names_the_field_in_japanese() {
        let mut g = homed();
        g.set_lang("ja");
        g.open_tactics(TourneyKind::Open);
        g.start_battle(Tactic::Balanced);
        assert_eq!(g.mode, Mode::Bracket);
        let hud = g.hud(390, 844, false);
        let texts: Vec<&str> = hud.texts.iter().map(|t| t.text.as_str()).collect();
        assert!(texts.iter().any(|t| t.contains("賞金大会")), "{texts:?}");
        assert!(texts.iter().any(|t| t.contains("準決勝")), "{texts:?}");
        assert!(
            texts.iter().any(|t| t.contains("モコ")),
            "we are on it: {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t.contains("の勝ち")),
            "the settled semifinal names its winner: {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t.contains("つぎの あいて")),
            "{texts:?}"
        );
    }

    #[test]
    fn a_cheer_during_the_battle_heals_and_is_logged() {
        // A sturdier creature than the newborn (a fresh baby can be
        // one-shot by an open foe — a balance note, not this test's
        // business): the point is the foe lands a hit and the cheer
        // answers it.
        let mut c = Creature::new_baby("モコ".into(), &Balance::default());
        c.pending_meal = false;
        c.stats = Stats {
            hp: 40,
            mp: 10,
            atk: 12,
            def: 10,
            spc: 8,
        };
        let world = json!({
            "version": 1, "genre": GAME_ID,
            "game": CreatureTamer::new(CreatureTamerSpec::default()).world_value()["game"],
            "save": {"v": 1, "creature": c, "best_total": 78},
        });
        let mut g = CreatureTamer::from_json(&world.to_string()).unwrap();
        g.confirm();
        g.open_tactics(TourneyKind::Open);
        g.start_battle(Tactic::Balanced);
        g.bracket_continue();
        assert_eq!(g.mode, Mode::Battle, "the first match is live");
        // Fight until the foe has landed a hit, stepping the battle
        // directly (the playback clock would do the same).
        let bal = g.spec.raising.clone();
        for _ in 0..24 {
            let b = g.battle.as_mut().unwrap();
            if b.player_hp() < b.player_max_hp() || b.finished() {
                break;
            }
            b.step(&bal);
        }
        let b = g.battle.as_ref().unwrap();
        assert!(b.player_hp() < b.player_max_hp(), "the foe landed a hit");
        assert!(!b.finished(), "and the creature is still standing");
        let left = b.cheers_left();
        g.cheer();
        let b = g.battle.as_ref().unwrap();
        assert_eq!(b.cheers_left(), left - 1);
        assert!(
            g.log
                .iter()
                .any(|e| matches!(e.kind, BattleEventKind::Cheer { .. })),
            "the cheer is in the log"
        );
    }

    #[test]
    fn the_shop_buys_applies_and_denies() {
        let mut g = homed();
        g.creature.as_mut().unwrap().money = 1000;
        g.open_shop();
        assert_eq!(g.mode, Mode::Shop);
        let (_, rows, _) = shop_rects(390.0, 844.0);
        let tap_row = |g: &mut CreatureTamer, item: ShopItem| {
            let (_, r) = rows.iter().find(|(i, _)| *i == item).unwrap();
            let (cx, cy) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
            assert!(g.pointer_tap(cx, cy, 390, 844), "the {item:?} row");
        };
        // Slice 5: the shop sells boosts only (food is the
        // monthly meal choice now).
        let atk = g.creature.as_ref().unwrap().stats.atk;
        tap_row(&mut g, ShopItem::AtkUp);
        let c = g.creature.as_ref().unwrap();
        assert_eq!(c.money, 400, "1000 - the 600G boost");
        assert_eq!(c.stats.atk, atk + 1, "the boost applied at once");
        assert_eq!(g.shop_note, Some(ShopNote::Bought(ShopItem::AtkUp)));
        // Down to pocket change, a boost is denied, not discounted.
        g.creature.as_mut().unwrap().money = 10;
        tap_row(&mut g, ShopItem::AtkUp);
        let c = g.creature.as_ref().unwrap();
        assert_eq!(c.money, 10, "money never goes negative");
        assert_eq!(
            g.shop_note,
            Some(ShopNote::Denied(BuyError::InsufficientFunds))
        );
        g.close_shop();
        assert_eq!(g.mode, Mode::Home);
    }

    #[test]
    fn the_new_screens_name_themselves() {
        let mut g = homed();
        g.set_lang("ja");
        // Slice 6: the tab bar names the destinations on home,
        // and the tournament hall names its entries.
        let hud = g.hud(390, 844, false);
        let texts: Vec<&str> = hud.texts.iter().map(|t| t.text.as_str()).collect();
        assert!(texts.contains(&"ホーム"), "{texts:?}");
        assert!(texts.contains(&"お店"), "{texts:?}");
        g.go_tab(Tab::Tourney);
        let hud = g.hud(390, 844, false);
        let texts: Vec<&str> = hud.texts.iter().map(|t| t.text.as_str()).collect();
        assert!(texts.contains(&"賞金大会"), "{texts:?}");
        g.mode = Mode::Home;
        g.open_tactics(TourneyKind::Open);
        let hud = g.hud(390, 844, false);
        let texts: Vec<&str> = hud.texts.iter().map(|t| t.text.as_str()).collect();
        assert!(texts.contains(&"こうげき重視"), "{texts:?}");
        assert!(texts.contains(&"まほう重視"), "{texts:?}");
        g.tourney_pick = None;
        g.mode = Mode::Home;
        g.open_shop();
        let hud = g.hud(390, 844, false);
        let texts: Vec<&str> = hud.texts.iter().map(|t| t.text.as_str()).collect();
        assert!(texts.contains(&"HPアップ"), "{texts:?}");
        assert!(texts.contains(&"とくしゅアップ"), "{texts:?}");
    }

    #[test]
    fn a_pre_slice_2_save_still_loads_and_opens_the_home() {
        let g = homed();
        let save = g.save_json().unwrap();
        let mut v: Value = serde_json::from_str(&save).unwrap();
        let c = v["creature"].as_object_mut().unwrap();
        for key in ["money", "rank", "tourney_entries", "tourney_wins"] {
            c.remove(key);
        }
        let world = json!({
            "version": 1, "genre": GAME_ID,
            "game": g.world_value()["game"],
            "save": v,
        });
        let back = CreatureTamer::from_json(&world.to_string()).unwrap();
        assert_eq!(back.mode, Mode::Home);
        let c = back.creature.as_ref().unwrap();
        assert_eq!(c.money, 300);
        assert_eq!(c.rank, Rank::C);
    }

    #[test]
    fn the_status_panel_names_the_nature_band() {
        // Slice 6: the panel lives in the status view now; the
        // band is read there (it was the home panel's sixth row).
        let mut g = homed();
        g.set_lang("ja");
        g.open_status();
        assert_eq!(g.mode, Mode::Status);
        let texts = |g: &CreatureTamer| {
            g.hud(390, 844, false)
                .texts
                .iter()
                .map(|t| t.text.clone())
                .collect::<Vec<_>>()
        };
        // The default baby （モコ, born at -6) reads as the neutral band.
        let t = texts(&g);
        assert!(t.contains(&"性格".to_string()), "{t:?}");
        assert!(t.contains(&"ふつう".to_string()), "{t:?}");
        // The band follows the axis; the raw number never shows.
        g.creature.as_mut().unwrap().nature = 80;
        assert!(texts(&g).contains(&"すごく ヨイ".to_string()));
        g.creature.as_mut().unwrap().nature = 30;
        assert!(texts(&g).contains(&"ヨイ".to_string()));
        g.creature.as_mut().unwrap().nature = -30;
        assert!(texts(&g).contains(&"ワル".to_string()));
        g.creature.as_mut().unwrap().nature = -80;
        assert!(texts(&g).contains(&"すごく ワル".to_string()));
    }

    #[test]
    fn a_slack_training_halves_and_says_so() {
        let mut spec = CreatureTamerSpec::default();
        spec.raising.nature_slack_max_pct = 100;
        let mut g = CreatureTamer::new(spec);
        g.confirm();
        g.decide_name();
        g.choose_meal(Meal::Basic);
        g.creature.as_mut().unwrap().nature = -100;
        g.set_lang("ja");
        tap_button(&mut g, Action::Marathon);
        let o = g.last.as_ref().unwrap();
        assert!(o.slack, "a fully bad nature slacks at a 100% table");
        assert!(!o.great);
        let c = g.creature.as_ref().unwrap();
        assert_eq!(c.stats.hp, 15, "14 + 3 halved to 1");
        let hud = g.hud(390, 844, false);
        assert!(
            hud.texts.iter().any(|t| t.text.contains("ズルした")),
            "the toast names the slack: {:?}",
            hud.texts.iter().map(|t| &t.text).collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_pre_slice_2_5_save_loads_with_its_born_nature() {
        let g = homed();
        let born = g.creature.as_ref().unwrap().nature;
        let save = g.save_json().unwrap();
        let mut v: Value = serde_json::from_str(&save).unwrap();
        v["creature"].as_object_mut().unwrap().remove("nature");
        let world = json!({
            "version": 1, "genre": GAME_ID,
            "game": g.world_value()["game"],
            "save": v,
        });
        let back = CreatureTamer::from_json(&world.to_string()).unwrap();
        assert_eq!(back.mode, Mode::Home);
        let c = back.creature.as_ref().unwrap();
        assert_eq!(c.nature, born, "settled at load to the born value");
        assert_eq!(c.nature, -6, "the pinned derivation for モコ");
    }

    /// A game whose creature stands at the given week with a
    /// history worth recording (slice 3's elder).
    fn elder_game(week: u32) -> CreatureTamer {
        let mut c = Creature::new_baby("モコ".into(), &Balance::default());
        c.pending_meal = false;
        c.week = week;
        c.stage = Stage::Adult;
        c.stats = Stats {
            hp: 60,
            mp: 45,
            atk: 38,
            def: 40,
            spc: 52,
        };
        c.nature = 40;
        c.money = 777;
        c.rank = Rank::A;
        c.tourney_entries = 5;
        c.tourney_wins = 3;
        c.pending_meal = false;
        let world = json!({
            "version": 1, "genre": GAME_ID,
            "game": CreatureTamer::new(CreatureTamerSpec::default()).world_value()["game"],
            "save": {"v": 1, "creature": c, "best_total": 235},
        });
        let mut g = CreatureTamer::from_json(&world.to_string()).unwrap();
        assert_eq!(g.mode, Mode::Home);
        g.confirm();
        g
    }

    fn hud_texts(g: &CreatureTamer) -> Vec<String> {
        g.hud(390, 844, false)
            .texts
            .iter()
            .map(|t| t.text.clone())
            .collect()
    }

    #[test]
    fn the_cycle_closing_week_runs_the_whole_graduation() {
        let mut g = elder_game(47);
        g.set_lang("ja");
        tap_button(&mut g, Action::Rest);
        // The ceremony opens on its summary, not the block summary
        // week 48 would otherwise close on.
        assert_eq!(g.mode, Mode::Graduation);
        assert_eq!(g.state_value()["mode"], "graduation");
        assert_eq!(g.grad_step, 0);
        let t = hud_texts(&g);
        assert!(t.iter().any(|s| s.contains("卒業の まとめ")), "{t:?}");
        assert!(t.iter().any(|s| s.contains("合計 235")), "{t:?}");
        assert!(t.iter().any(|s| s.contains("大会 3勝 / 5戦")), "{t:?}");
        // The farewell.
        assert!(g.pointer_tap(195.0, 700.0, 390, 844));
        assert_eq!(g.grad_step, 1);
        let t = hud_texts(&g);
        assert!(
            t.iter().any(|s| s.contains("大樹の もとへ かえっていく")),
            "{t:?}"
        );
        assert!(t.iter().any(|s| s.contains("ありがとう、モコ")), "{t:?}");
        // The farewell hands over: the meeting reopens as a rebirth.
        assert!(g.pointer_tap(195.0, 700.0, 390, 844));
        assert_eq!(g.mode, Mode::Meeting);
        assert!(g.creature.is_none());
        let t = hud_texts(&g);
        assert!(t.iter().any(|s| s.contains("うまれかわり")), "{t:?}");
        // Deciding the name births generation 2, inheriting.
        g.decide_name();
        g.choose_meal(Meal::Basic);
        assert_eq!(g.mode, Mode::Home);
        let c = g.creature.as_ref().unwrap();
        assert_eq!(c.generation, 2);
        assert_eq!(c.week, 0);
        assert_eq!(c.stage, Stage::Baby);
        assert_eq!(c.graduates.len(), 1);
        assert_eq!(c.graduates[0].name, "モコ");
        assert_eq!(c.graduates[0].total(), 235);
        assert_eq!(c.money, 777, "the purse persists");
        assert_eq!(c.rank, Rank::A, "the tamer's license persists");
        assert_eq!(c.stats.hp, 14 + 6, "the seed: best stat 60 / 10");
        // Exactly once: the newborn's first week is an ordinary one.
        tap_button(&mut g, Action::Rest);
        assert_eq!(g.mode, Mode::Home);
        assert_eq!(g.creature.as_ref().unwrap().week, 1);
    }

    #[test]
    fn a_cycle_closing_tournament_graduates_behind_its_result() {
        let mut g = elder_game(47);
        g.open_tactics(TourneyKind::Open);
        settle_tournament(&mut g, Tactic::Balanced);
        assert_eq!(g.mode, Mode::Result);
        // Closing the result opens the ceremony, not home.
        assert!(g.pointer_tap(195.0, 700.0, 390, 844));
        assert_eq!(g.mode, Mode::Graduation);
        assert_eq!(g.grad_step, 0);
    }

    #[test]
    fn a_pre_slice_3_save_graduates_on_its_next_action() {
        // Strip the slice-3 fields from a save already past the
        // cycle: it loads as generation 1 with no record, and the
        // next completed action opens the ceremony.
        let g = elder_game(50);
        let save = g.save_json().unwrap();
        let mut v: Value = serde_json::from_str(&save).unwrap();
        let c = v["creature"].as_object_mut().unwrap();
        c.remove("generation");
        c.remove("graduates");
        let world = json!({
            "version": 1, "genre": GAME_ID,
            "game": g.world_value()["game"],
            "save": v,
        });
        let mut back = CreatureTamer::from_json(&world.to_string()).unwrap();
        back.confirm();
        let c = back.creature.as_ref().unwrap();
        assert_eq!(c.generation, 1);
        assert!(c.graduates.is_empty());
        tap_button(&mut back, Action::Rest);
        assert_eq!(back.mode, Mode::Graduation);
    }

    #[test]
    fn the_graduates_record_lists_the_carved_lines() {
        let mut g = elder_game(47);
        g.set_lang("ja");
        tap_button(&mut g, Action::Rest);
        assert!(g.pointer_tap(195.0, 700.0, 390, 844));
        assert!(g.pointer_tap(195.0, 700.0, 390, 844));
        g.decide_name();
        g.choose_meal(Meal::Basic);
        // The home header names the generation.
        let t = hud_texts(&g);
        assert!(t.iter().any(|s| s.contains("2代目")), "{t:?}");
        // The record opens from the record tab and closes again
        // (slice 6: the tab bar replaced the home button row).
        tap_tab(&mut g, Tab::Record);
        assert_eq!(g.mode, Mode::Graduates);
        assert_eq!(g.state_value()["mode"], "graduates");
        let t = hud_texts(&g);
        assert!(t.iter().any(|s| s.contains("卒業生の 記録")), "{t:?}");
        assert!(t.iter().any(|s| s.contains("モコ")), "{t:?}");
        assert!(t.iter().any(|s| s.contains("合計 235")), "{t:?}");
        let (_, close) = graduates_rects(390.0, 844.0, 1, false);
        assert!(g.pointer_tap(
            close[0] + close[2] / 2.0,
            close[1] + close[3] / 2.0,
            390,
            844
        ));
        assert_eq!(g.mode, Mode::Home);
    }

    #[test]
    fn the_baked_fixture_is_the_default_world() {
        let want = CreatureTamer::new(CreatureTamerSpec::default()).world_value();
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/creature_tamer_world.json"
        );
        if std::env::var("KAGRA_BAKE").is_ok() {
            std::fs::write(path, serde_json::to_string_pretty(&want).unwrap() + "\n").unwrap();
        }
        let got: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap_or_default())
            .unwrap_or(Value::Null);
        assert_eq!(
            got, want,
            "run `KAGRA_BAKE=1 cargo test -p kagra-shared --lib creature_tamer::` to refresh it"
        );
        assert!(is_creature_tamer_dump(&got.to_string()));
        let loaded = crate::kit_host::load(&got.to_string()).unwrap().unwrap();
        assert_eq!(loaded.name(), GAME_ID, "the session finds this kit");
    }

    // ---- slice 4

    #[test]
    fn an_event_pauses_the_week_and_applies_its_choice() {
        let mut spec = CreatureTamerSpec::default();
        spec.raising.event_chance_pct = 100;
        let mut g = CreatureTamer::new(spec);
        g.confirm();
        g.decide_name();
        g.choose_meal(Meal::Basic);
        g.set_lang("ja");
        // The first week is always quiet (never two in a row,
        // counting from the meeting); the second action fires.
        tap_button(&mut g, Action::Rest);
        assert_eq!(g.mode, Mode::Home);
        tap_button(&mut g, Action::Rest);
        assert_eq!(g.mode, Mode::Event);
        assert_eq!(g.state_value()["mode"], "event");
        let t = hud_texts(&g);
        assert!(t.iter().any(|x| x.contains("イベント")), "{t:?}");
        // Pick the first choice by tapping its button.
        let ev = g.current_event().unwrap().clone();
        let rects = event_rects(390.0, 844.0, ev.choices.len());
        let r = rects[0];
        assert!(g.pointer_tap(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, 390, 844));
        assert!(g.event_done);
        let c = g.creature.as_ref().unwrap();
        assert!(c.pending_event.is_none(), "the choice consumed the event");
        // The result phase closes on any tap, back home (week 2
        // closes no block and evolves nothing).
        assert!(g.pointer_tap(195.0, 700.0, 390, 844));
        assert_eq!(g.mode, Mode::Home);
    }

    #[test]
    fn an_event_waits_out_a_reload() {
        // A save taken mid-event reopens the panel: the pending
        // event rides on the creature.
        let mut spec = CreatureTamerSpec::default();
        spec.raising.event_chance_pct = 100;
        let mut g = CreatureTamer::new(spec);
        g.confirm();
        g.decide_name();
        g.choose_meal(Meal::Basic);
        tap_button(&mut g, Action::Rest);
        tap_button(&mut g, Action::Rest);
        assert_eq!(g.mode, Mode::Event);
        let save = g.save_json().unwrap();
        let world = json!({
            "version": 1, "genre": GAME_ID,
            "game": g.world_value()["game"],
            "save": serde_json::from_str::<Value>(&save).unwrap(),
        });
        let back = CreatureTamer::from_json(&world.to_string()).unwrap();
        assert_eq!(back.mode, Mode::Event);
        assert!(!back.event_done);
    }

    /// A game in its first bracket match, with the drive26
    /// caster spread (casts one-shot the peer pool).
    fn battle_game() -> CreatureTamer {
        let mut g = homed();
        let c = g.creature.as_mut().unwrap();
        c.stats = Stats {
            hp: 45,
            mp: 30,
            atk: 5,
            def: 15,
            spc: 60,
        };
        c.care.loyalty = 80;
        g.open_tactics(TourneyKind::Open);
        g.start_battle(Tactic::Balanced);
        g.bracket_continue();
        assert_eq!(g.mode, Mode::Battle);
        g
    }

    /// Slice 9: the fx pool's clouds are declared on the very
    /// first doc — the first-occurrence rule — one cloud per
    /// kind, all empty before anything bursts.
    #[test]
    fn fx_clouds_ride_the_first_doc_empty() {
        let g = CreatureTamer::new(CreatureTamerSpec::default());
        let doc = g.document();
        assert_eq!(doc.points.len(), tamer_fx_spec().kinds.len());
        for (i, cloud) in doc.points.iter().enumerate() {
            assert!(cloud.id.starts_with("fx-"), "cloud {i}: {}", cloud.id);
            assert!(cloud.positions.is_empty(), "cloud {i} starts empty");
        }
        assert_eq!(doc.sky_atmosphere, Some(true), "the physical sky");
    }

    /// Slice 9: a watched battle bursts particles on its hits,
    /// and the live particles reach the doc the page draws.
    /// (That the bursts never move the dice is pinned by the
    /// dice-stream tests and `skip_and_watch_reach_the_same_result`:
    /// the pool's RNG is its own.)
    #[test]
    fn battle_hits_burst_fx_into_the_doc() {
        let mut g = battle_game();
        let mut saw_particles = false;
        for _ in 0..4000 {
            if g.mode != Mode::Battle {
                break;
            }
            g.tick(DT);
            if !g.fx_pool.is_empty() {
                saw_particles = true;
                let filled = g
                    .document()
                    .points
                    .iter()
                    .filter(|c| !c.positions.is_empty())
                    .count();
                assert!(filled > 0, "live particles reach the doc");
                break;
            }
        }
        assert!(saw_particles, "a battle hit burst the fx pool");
    }

    /// Slice 9: while the evolution panel waits for its tap,
    /// evo motes keep rising around the pet.
    #[test]
    fn the_evolution_celebration_raises_evo_motes() {
        let mut g = homed();
        g.mode = Mode::Evolution;
        for _ in 0..30 {
            g.tick(DT);
        }
        assert!(
            g.fx_pool
                .particles()
                .iter()
                .any(|p| p.kind as usize == FX_EVO),
            "evo motes rose during the celebration"
        );
    }

    /// Play a whole cup out: watch every battle step by step, or
    /// skip each one. No cheers either way.
    fn play_cup(g: &mut CreatureTamer, skip: bool) {
        for _ in 0..300_000 {
            match g.mode {
                Mode::Result => return,
                Mode::Bracket => g.bracket_continue(),
                Mode::Tactics => g.pick_tactic(Tactic::Balanced),
                Mode::Battle => {
                    if skip {
                        g.skip_battle();
                    }
                    g.tick(DT);
                }
                _ => g.tick(DT),
            }
        }
        panic!("the cup never settled");
    }

    #[test]
    fn skip_and_watch_reach_the_same_result() {
        let mut watched = battle_game();
        let mut skipped = battle_game();
        // The battle screen carries the speed toggle and skip.
        watched.set_lang("ja");
        let t = hud_texts(&watched);
        assert!(t.iter().any(|x| x.contains("スキップ")), "{t:?}");
        watched.toggle_speed();
        assert_eq!(watched.battle_speed, 2);
        assert_eq!(watched.state_value()["battle_speed"], 2);
        watched.toggle_speed();
        assert_eq!(watched.battle_speed, 1);
        play_cup(&mut watched, false);
        play_cup(&mut skipped, true);
        assert_eq!(watched.battle_result, skipped.battle_result);
        assert_eq!(watched.battle_won, skipped.battle_won);
        assert_eq!(
            watched.state_value(),
            skipped.state_value(),
            "the skipped cup is the watched cup, exactly"
        );
    }

    // ---- slice 7: staging

    #[test]
    fn the_arena_gathers_a_crowd_and_declares_it() {
        let g = battle_game();
        let doc = g.document();
        let ids: Vec<&str> = doc.walkers.iter().map(|w| w.id.as_str()).collect();
        // The fighters are always staged. The crowd joins them as
        // walkers only where a body is mounted — without one (a
        // clean checkout) the same villager holds the spot as a
        // stand-in prop — so each body is checked against the gate
        // production itself branches on.
        for want in ["walker:pet", "walker:foe"] {
            assert!(ids.contains(&want), "{want} missing: {ids:?}");
        }
        for (i, sup) in g.spec.supporters.iter().enumerate() {
            let id = format!("walker:supporter-{i}");
            assert_eq!(
                ids.contains(&id.as_str()),
                glb_ready(&sup.glb),
                "{id} is staged exactly when its body is mounted: {ids:?}"
            );
        }
        for (i, aud) in g.spec.audience.iter().enumerate() {
            let id = format!("walker:audience-{i}");
            assert_eq!(
                ids.contains(&id.as_str()),
                glb_ready(&aud.glb),
                "{id} is staged exactly when its body is mounted: {ids:?}"
            );
        }
        // Every body the kit may ever stage is declared up front,
        // gated the same way: only the mounted ones are named.
        let declared = g
            .spec
            .line
            .iter()
            .map(|s| &s.glb)
            .chain(g.spec.supporters.iter().map(|s| &s.glb))
            .chain(g.spec.audience.iter().map(|a| &a.glb))
            .filter(|p| glb_ready(p))
            .count();
        assert_eq!(doc.declared_walkers.len(), declared);
        // The jester (supporter 2) stands at the back centre:
        // the announcer's spot.
        if glb_ready(&g.spec.supporters[2].glb) {
            let jester = doc
                .walkers
                .iter()
                .find(|w| w.id == "walker:supporter-2")
                .unwrap();
            assert_eq!(jester.position, [0.0, 0.0, -3.6]);
        }
    }

    #[test]
    fn the_fighters_run_in_before_the_first_step() {
        let mut g = battle_game();
        assert!(g.battle_intro_t > 0.0, "the entrance is running");
        let doc = g.document();
        let pet = doc.walkers.iter().find(|w| w.id == "walker:pet").unwrap();
        assert!(
            pet.position[0] < -3.0,
            "the pet starts at the edge: {:?}",
            pet.position
        );
        assert_eq!(pet.clip_name.as_deref(), Some("run"));
        // The sim does not step during the entrance.
        for _ in 0..200 {
            if g.battle_intro_t <= 0.0 {
                break;
            }
            g.tick(DT);
        }
        assert_eq!(g.battle_intro_t, 0.0);
        let b = g.battle.as_ref().unwrap();
        assert_eq!(b.player_hp(), b.player_max_hp(), "no step has landed");
        assert_eq!(b.foe_hp(), b.foe_max_hp(), "no step has landed");
        let doc = g.document();
        let pet = doc.walkers.iter().find(|w| w.id == "walker:pet").unwrap();
        assert!(
            (pet.position[0] + 1.7).abs() < 1e-4,
            "on its mark: {:?}",
            pet.position
        );
    }

    #[test]
    fn a_skill_hit_flashes_its_colour_and_wakes_the_crowd() {
        let mut g = battle_game();
        let ev = BattleEvent {
            actor: Side::Player,
            kind: BattleEventKind::SkillHit {
                skill: Skill::Dokukiba,
                damage: 5,
            },
            player_hp: 40,
            player_mp: 30,
            foe_hp: 30,
            foe_mp: 10,
        };
        g.on_battle_event(ev);
        assert_eq!(g.fx_color, [150, 220, 90], "the venom skill's colour");
        assert_eq!(g.fx_side, Side::Foe);
        assert!(g.fx_t > 0.0);
        assert!(g.crowd_t > 0.0, "the crowd burst is running");
        assert!(g.hitstop_t > 0.0, "the hit-stop beat is held");
        let clip = g.supporter_mixers[0]
            .current
            .as_ref()
            .map(|c| c.name.as_str());
        assert_eq!(clip, Some("cheering"));
        // A cast flashes violet at the target's feet (the pet
        // bodies carry no cast clip — the burst is the spell).
        let ev = BattleEvent {
            actor: Side::Foe,
            kind: BattleEventKind::Hit {
                magic: true,
                damage: 5,
                boost: HitBoost::None,
            },
            player_hp: 35,
            player_mp: 30,
            foe_hp: 30,
            foe_mp: 4,
        };
        g.on_battle_event(ev);
        assert_eq!(g.fx_color, [176, 132, 255]);
        assert_eq!(g.fx_side, Side::Player);
    }

    #[test]
    fn the_farewell_gathers_the_village_and_walks_to_the_tree() {
        let mut g = elder_game(47);
        g.set_lang("ja");
        tap_button(&mut g, Action::Rest);
        assert_eq!(g.mode, Mode::Graduation);
        g.advance_graduation();
        assert_eq!(g.grad_step, 1);
        // The priest prays, stepped forward by the tree path.
        let clip = g.supporter_mixers[1]
            .current
            .as_ref()
            .map(|c| c.name.as_str());
        assert_eq!(clip, Some("praying"));
        let doc = g.document();
        // The priest stands stepped forward by the tree path —
        // as a walker where the body is mounted; without one (a
        // clean checkout) the stand-in figure holds the spot.
        if glb_ready(&g.spec.supporters[1].glb) {
            let priest = doc
                .walkers
                .iter()
                .find(|w| w.id == "walker:supporter-1")
                .unwrap();
            assert_eq!(priest.position, [1.7, 0.0, -1.5]);
        } else {
            assert!(
                doc.props.iter().any(|p| p.id == "prop:supporter-1-body"),
                "the priest's stand-in holds the forward spot"
            );
        }
        // The village gathers for the farewell: the villagers as
        // walkers where mounted, as stand-ins where not.
        if glb_ready(&g.spec.audience[0].glb) {
            assert!(
                doc.walkers.iter().any(|w| w.id == "walker:audience-0"),
                "the village gathers for the farewell"
            );
        } else {
            assert!(
                doc.props.iter().any(|p| p.id == "prop:audience-0-body"),
                "the village gathers for the farewell (stand-ins)"
            );
        }
        // The wording is the rebirth frame, not the old sleep.
        let t = hud_texts(&g);
        assert!(t.iter().any(|s| s.contains("生まれかわる")), "{t:?}");
        assert!(!t.iter().any(|s| s.contains("眠る")), "{t:?}");
        // The walk: a few seconds of ticks put the partner
        // before the great tree, and the glow fires on arrival.
        for _ in 0..200 {
            g.tick(DT);
        }
        let doc = g.document();
        let pet = doc.walkers.iter().find(|w| w.id == "walker:pet").unwrap();
        assert!(pet.position[2] < -2.3, "at the tree: {:?}", pet.position);
        assert!(g.flash > 0.0, "the glow fired on arrival");
    }

    #[test]
    fn the_last_month_summary_carries_the_village_beat() {
        let mut g = elder_game(43);
        g.set_lang("ja");
        tap_button(&mut g, Action::Rest);
        if g.mode == Mode::Event {
            g.choose_event(0);
            g.close_event();
        }
        assert_eq!(g.mode, Mode::Summary, "week 44 closes a block");
        let t = hud_texts(&g);
        assert!(
            t.iter().any(|s| s.contains("見上げている")),
            "the village beat rides the last regular summary: {t:?}"
        );
        // An ordinary month's summary does not carry it.
        let mut g = elder_game(39);
        g.set_lang("ja");
        tap_button(&mut g, Action::Rest);
        if g.mode == Mode::Event {
            g.choose_event(0);
            g.close_event();
        }
        assert_eq!(g.mode, Mode::Summary);
        let t = hud_texts(&g);
        assert!(!t.iter().any(|s| s.contains("見上げている")), "{t:?}");
    }

    #[test]
    fn the_goal_line_counts_down_in_the_last_stretch() {
        let g = elder_game(44);
        assert_eq!(g.state_value()["goal"], json!({"graduation_in": 4}));
        let mut g = elder_game(44);
        g.set_lang("ja");
        let t = hud_texts(&g);
        assert!(t.iter().any(|s| s.contains("卒業まで あと4週")), "{t:?}");
    }

    #[test]
    fn the_meeting_starts_in_company() {
        let g = CreatureTamer::new(CreatureTamerSpec::default());
        assert_eq!(g.mode, Mode::Meeting);
        let doc = g.document();
        let crowd: Vec<&str> = doc
            .walkers
            .iter()
            .map(|w| w.id.as_str())
            .filter(|id| id.starts_with("walker:audience-"))
            .collect();
        // The meeting's company is the first three villagers, as
        // walkers where their bodies are mounted; without a body
        // (a clean checkout) a stand-in figure holds the spot, so
        // the count follows the same gate production branches on.
        let want = g
            .spec
            .audience
            .iter()
            .take(3)
            .filter(|a| glb_ready(&a.glb))
            .count();
        assert_eq!(
            crowd.len(),
            want,
            "a few villagers at the meeting: {crowd:?}"
        );
    }

    #[test]
    fn the_home_shows_goal_skills_and_inherited_factors() {
        let mut g = homed();
        g.set_lang("ja");
        let t = hud_texts(&g);
        assert!(t.iter().any(|x| x.contains("もくひょう")), "{t:?}");
        assert_eq!(g.state_value()["goal"]["exam_in"], json!(5));
        // Learned skills list under the goal.
        g.creature.as_mut().unwrap().skills.push(Skill::Renzoku);
        let t = hud_texts(&g);
        assert!(t.iter().any(|x| x.contains("れんぞくげき")), "{t:?}");
        assert_eq!(g.state_value()["skills"], json!(["renzoku"]));
        // A second-generation baby shows what it inherited until
        // its first evolution.
        let mut elder = Creature::new_baby("モコ".into(), &Balance::default());
        elder.stats = Stats {
            hp: 60,
            mp: 45,
            atk: 38,
            def: 40,
            spc: 52,
        };
        elder.nature = 40;
        let grad = elder.graduate(&Balance::default());
        let mut baby = Creature::new_baby("ポチ".into(), &Balance::default());
        baby.generation = 2;
        baby.graduates = vec![grad];
        g.creature = Some(baby);
        let t = hud_texts(&g);
        assert!(t.iter().any(|x| x.contains("うけついだ ちから")), "{t:?}");
        assert!(t.iter().any(|x| x.contains("HP ★★★")), "{t:?}");
    }

    #[test]
    fn the_graduation_summary_shows_evaluation_title_and_chips() {
        let mut g = elder_game(47);
        g.set_lang("ja");
        tap_button(&mut g, Action::Rest);
        assert_eq!(g.mode, Mode::Graduation);
        let t = hud_texts(&g);
        // 235 total + rank A (2×25) + 3 wins (3×15) − 0 misses.
        assert!(t.iter().any(|x| x.contains("評価 330")), "{t:?}");
        assert!(t.iter().any(|x| x.contains("伝説の癒し手")), "{t:?}");
        assert!(t.iter().any(|x| x.contains("HP ★★★")), "{t:?}");
        // And the record the ceremony leaves carries the title.
        assert!(g.pointer_tap(195.0, 700.0, 390, 844));
        assert!(g.pointer_tap(195.0, 700.0, 390, 844));
        g.decide_name();
        // Slice 5: the new generation opens with its meal choice.
        assert_eq!(g.mode, Mode::Meal);
        g.choose_meal(Meal::Basic);
        let c = g.creature.as_ref().unwrap();
        let grad = &c.graduates[0];
        assert_eq!(grad.eval_score, 330);
        assert_eq!(grad.title_kind, TitleKind::Healer);
        // The graduates record shows the title line too (slice
        // 6: it opens from the record tab).
        tap_tab(&mut g, Tab::Record);
        assert_eq!(g.mode, Mode::Graduates);
        let t = hud_texts(&g);
        assert!(
            t.iter().any(|x| x.contains("称号『伝説の癒し手』")),
            "{t:?}"
        );
    }

    #[test]
    fn the_toast_names_the_sp_and_stays_in_bounds() {
        // Slice 5: trainings pay SP, and the toast says so.
        let mut spec = CreatureTamerSpec::default();
        spec.raising.event_chance_pct = 0;
        let mut g = CreatureTamer::new(spec);
        g.confirm();
        g.decide_name();
        g.choose_meal(Meal::Basic);
        g.set_lang("ja");
        tap_button(&mut g, Action::Marathon);
        let c = g.creature.as_ref().unwrap();
        assert!(c.sp >= g.spec.raising.sp_train, "the training paid its SP");
        let t = hud_texts(&g);
        assert!(t.iter().any(|x| x.contains("SP +")), "{t:?}");
        // The worst-case toast (great + SP + a missed call)
        // still lints clean on the smallest phone, both languages.
        g.last = Some(Outcome {
            action: Action::Marathon,
            effective: Action::Marathon,
            forced_rest: false,
            tired: false,
            great: true,
            slack: false,
            failed: false,
            hungry: false,
            mistake: true,
            deltas: Stats {
                hp: 6,
                ..Stats::default()
            },
            evolved: None,
            week: 3,
            call: None,
            sp_gained: 20,
            present: vec![0, 2],
        });
        g.toast_t = 2.8;
        for (w, h) in [(360, 640), (390, 844)] {
            let issues = crate::hud_lint::check(&g.hud(w, h, false), w, h);
            assert!(issues.is_empty(), "{w}x{h}: {issues:?}");
        }
    }

    #[test]
    fn a_pre_slice_4_save_loads_with_no_skills() {
        let g = homed();
        let save = g.save_json().unwrap();
        let mut v: Value = serde_json::from_str(&save).unwrap();
        let c = v["creature"].as_object_mut().unwrap();
        c.remove("skills");
        c.remove("pending_event");
        c.remove("last_event_week");
        let world = json!({
            "version": 1, "genre": GAME_ID,
            "game": g.world_value()["game"],
            "save": v,
        });
        let back = CreatureTamer::from_json(&world.to_string()).unwrap();
        assert_eq!(back.mode, Mode::Home);
        let c = back.creature.as_ref().unwrap();
        assert!(c.skills.is_empty());
        assert!(c.pending_event.is_none());
    }

    // ---- slice 5

    /// Tap one home-grid button by its identity.
    fn tap_home(g: &mut CreatureTamer, btn: HomeAction) {
        let rects = home_action_rects(390.0, 844.0);
        let (_, r) = rects.iter().find(|(b, _)| *b == btn).unwrap();
        assert!(
            g.pointer_tap(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, 390, 844),
            "the {btn:?} button"
        );
    }

    /// Tap one tab-bar tab by its identity (slice 6).
    fn tap_tab(g: &mut CreatureTamer, tab: Tab) {
        let rects = tab_rects(390.0, 844.0);
        let (_, r) = rects.iter().find(|(t, _)| *t == tab).unwrap();
        assert!(
            g.pointer_tap(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, 390, 844),
            "the {tab:?} tab"
        );
    }

    #[test]
    fn the_meal_panel_opens_the_generation_and_refuses_what_is_unaffordable() {
        let mut g = CreatureTamer::new(CreatureTamerSpec::default());
        g.confirm();
        g.decide_name();
        g.set_lang("ja");
        assert_eq!(g.mode, Mode::Meal);
        let t = hud_texts(&g);
        assert!(t.iter().any(|x| x.contains("今月のごはん")), "{t:?}");
        assert!(t.iter().any(|x| x.contains("ごちそう")), "{t:?}");
        // The feast costs 400; the purse holds 300: refused, the
        // panel stays, the note shows.
        let (_, premium) = meal_rects(390.0, 844.0)[2];
        assert!(g.pointer_tap(
            premium[0] + premium[2] / 2.0,
            premium[1] + premium[3] / 2.0,
            390,
            844
        ));
        assert_eq!(g.mode, Mode::Meal);
        assert_eq!(g.meal_note, Some(Meal::Premium));
        let t = hud_texts(&g);
        assert!(t.iter().any(|x| x.contains("たりない")), "{t:?}");
        // The free basic meal opens the home screen.
        let (_, basic) = meal_rects(390.0, 844.0)[0];
        assert!(g.pointer_tap(
            basic[0] + basic[2] / 2.0,
            basic[1] + basic[3] / 2.0,
            390,
            844
        ));
        assert_eq!(g.mode, Mode::Home);
        assert_eq!(g.creature.as_ref().unwrap().meal, Meal::Basic);
    }

    #[test]
    fn the_skill_panel_buys_with_sp_and_never_twice() {
        let mut g = homed();
        g.creature.as_mut().unwrap().sp = 200;
        // Slice 6: the panel opens from the skills tab.
        tap_tab(&mut g, Tab::Skills);
        assert_eq!(g.mode, Mode::Skills);
        let (_, rows, _) = skills_rects(390.0, 844.0, 0);
        let (_, r) = rows.iter().find(|(s, _)| *s == Skill::Sakigake).unwrap();
        let (cx, cy) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        assert!(g.pointer_tap(cx, cy, 390, 844));
        let c = g.creature.as_ref().unwrap();
        assert!(c.skills.contains(&Skill::Sakigake));
        assert_eq!(c.sp, 140, "200 - the 60 SP price");
        assert_eq!(g.skills_note, Some(SkillsNote::Bought(Skill::Sakigake)));
        // A known skill's row is a no-op, never a second charge.
        assert!(g.pointer_tap(cx, cy, 390, 844));
        assert_eq!(g.creature.as_ref().unwrap().sp, 140);
        // A skill out of reach is denied, not discounted.
        let (_, r) = rows.iter().find(|(s, _)| *s == Skill::Konshin).unwrap();
        g.creature.as_mut().unwrap().sp = 10;
        assert!(g.pointer_tap(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, 390, 844));
        assert_eq!(g.skills_note, Some(SkillsNote::Denied));
        g.close_skills();
        assert_eq!(g.mode, Mode::Home);
    }

    #[test]
    fn the_pat_is_free_capped_and_spends_no_week() {
        let mut g = homed();
        g.set_lang("ja");
        for _ in 0..3 {
            tap_home(&mut g, HomeAction::Play);
        }
        let c = g.creature.as_ref().unwrap();
        assert_eq!(c.plays_this_week, 3);
        assert_eq!(c.week, 0, "the pat never spends the week");
        assert_eq!(c.care.loyalty, 30 + 3 * 2, "each pat pays its small bond");
        // The cap: a fourth pat changes nothing but the note.
        tap_home(&mut g, HomeAction::Play);
        let c = g.creature.as_ref().unwrap();
        assert_eq!(c.plays_this_week, 3);
        let t = hud_texts(&g);
        assert!(t.iter().any(|x| x.contains("たくさん あそんだ")), "{t:?}");
    }

    #[test]
    fn the_home_buttons_show_supporters_failure_and_mood() {
        let mut g = homed();
        g.set_lang("ja");
        g.creature.as_mut().unwrap().care.fatigue = 90;
        let t = hud_texts(&g);
        assert!(t.iter().any(|x| x.contains("失敗")), "{t:?}");
        assert!(
            t.iter().any(|x| ["メイジ", "プリス", "ジェス", "テツ"]
                .iter()
                .any(|n| x.contains(n))),
            "a supporter's name chip rides a training button: {t:?}"
        );
        assert!(t.iter().any(|x| x.contains("やる気")), "{t:?}");
        assert!(t.iter().any(|x| x.contains("SP 0")), "{t:?}");
    }

    #[test]
    fn the_festival_opens_only_in_its_week() {
        // Week 46 is the festival's eve: the entry opens.
        let mut c = Creature::new_baby("モコ".into(), &Balance::default());
        c.pending_meal = false;
        c.week = 46;
        let world = json!({
            "version": 1, "genre": GAME_ID,
            "game": CreatureTamer::new(CreatureTamerSpec::default()).world_value()["game"],
            "save": {"v": 1, "creature": c, "best_total": 48},
        });
        let mut g = CreatureTamer::from_json(&world.to_string()).unwrap();
        g.confirm();
        assert_eq!(
            g.state_value()["goal"]["target_now"],
            json!("festival"),
            "the goal line points at the festival"
        );
        g.open_tactics(TourneyKind::Festival);
        assert_eq!(g.mode, Mode::Tactics);
        // Any other week refuses it.
        let mut g = homed();
        g.open_tactics(TourneyKind::Festival);
        assert_eq!(g.mode, Mode::Home);
    }

    #[test]
    fn a_pre_slice_5_save_loads_and_plays() {
        // Strip the slice-5 fields from a live save: the load
        // must land on the home screen with the defaults in
        // place (basic meal, middle mood, no SP).
        let g = homed();
        let save = g.save_json().unwrap();
        let mut v: Value = serde_json::from_str(&save).unwrap();
        let c = v["creature"].as_object_mut().unwrap();
        for key in [
            "meal",
            "pending_meal",
            "plays_this_week",
            "call_answered",
            "mood",
            "sp",
            "bonds",
            "bond_fired",
            "pending_bond",
            "targets",
            "targets_hit",
        ] {
            c.remove(key);
        }
        let world = json!({
            "version": 1, "genre": GAME_ID,
            "game": g.world_value()["game"],
            "save": v,
        });
        let mut back = CreatureTamer::from_json(&world.to_string()).unwrap();
        assert_eq!(back.mode, Mode::Home);
        back.confirm();
        let c = back.creature.as_ref().unwrap();
        assert_eq!(c.meal, Meal::Basic);
        assert_eq!(c.mood, 2);
        assert_eq!(c.sp, 0);
        // And the game plays on: a week passes, SP accrues.
        tap_button(&mut back, Action::Rest);
        assert_eq!(back.creature.as_ref().unwrap().week, 1);
    }

    // ---- slice 6

    #[test]
    fn the_tabs_walk_the_main_screens_and_spend_nothing() {
        let mut g = homed();
        let save = g.save_json().unwrap();
        tap_tab(&mut g, Tab::Tourney);
        assert_eq!(g.mode, Mode::Tourney);
        assert_eq!(g.state_value()["mode"], "tourney");
        tap_tab(&mut g, Tab::Shop);
        assert_eq!(g.mode, Mode::Shop);
        tap_tab(&mut g, Tab::Skills);
        assert_eq!(g.mode, Mode::Skills);
        tap_tab(&mut g, Tab::Record);
        assert_eq!(g.mode, Mode::Graduates);
        tap_tab(&mut g, Tab::Home);
        assert_eq!(g.mode, Mode::Home);
        // Pure navigation: the save is byte-identical — no week
        // spent, no dice touched, no purse moved.
        assert_eq!(g.save_json().unwrap(), save);
        assert_eq!(g.creature.as_ref().unwrap().week, 0);
    }

    #[test]
    fn the_header_opens_the_status_view_and_the_panel_left_home() {
        let mut g = homed();
        g.set_lang("ja");
        // The care panel no longer walls the home screen.
        let t = hud_texts(&g);
        assert!(!t.iter().any(|x| x.contains("ケアミス")), "{t:?}");
        // Tapping the header band opens the status view, which
        // carries the whole panel.
        assert!(g.pointer_tap(195.0, 20.0, 390, 844));
        assert_eq!(g.mode, Mode::Status);
        assert_eq!(g.state_value()["mode"], "status");
        let t = hud_texts(&g);
        assert!(t.iter().any(|x| x.contains("ステータス")), "{t:?}");
        assert!(t.iter().any(|x| x.contains("ケアミス")), "{t:?}");
        assert!(t.iter().any(|x| x.contains("攻撃")), "{t:?}");
        // The back button returns home.
        let (_, back) = status_rects(
            390.0,
            844.0,
            g.status_extra_lines(g.creature.as_ref().unwrap()).len(),
        );
        assert!(g.pointer_tap(back[0] + back[2] / 2.0, back[1] + back[3] / 2.0, 390, 844));
        assert_eq!(g.mode, Mode::Home);
        // The record card carries the other way in.
        tap_tab(&mut g, Tab::Record);
        let status = graduates_status_rect(390.0, 844.0, 1, false);
        assert!(g.pointer_tap(
            status[0] + status[2] / 2.0,
            status[1] + status[3] / 2.0,
            390,
            844
        ));
        assert_eq!(g.mode, Mode::Status);
    }

    #[test]
    fn the_tourney_hall_enters_and_backs_out_free() {
        let mut g = homed();
        g.set_lang("ja");
        tap_tab(&mut g, Tab::Tourney);
        let t = hud_texts(&g);
        assert!(t.iter().any(|x| x.contains("賞金大会")), "{t:?}");
        assert!(t.iter().any(|x| x.contains("しょうだん しけん")), "{t:?}");
        // The exam is shut in week 0: the entry refuses and the
        // hall stays.
        let (_, exam) = tourney_entry_rects(390.0, 844.0)[1];
        assert!(g.pointer_tap(exam[0] + exam[2] / 2.0, exam[1] + exam[3] / 2.0, 390, 844));
        assert_eq!(g.mode, Mode::Tourney);
        // The cup opens the tactics panel; cancelling returns
        // home with the week and the purse untouched.
        let (_, cup) = tourney_entry_rects(390.0, 844.0)[0];
        assert!(g.pointer_tap(cup[0] + cup[2] / 2.0, cup[1] + cup[3] / 2.0, 390, 844));
        assert_eq!(g.mode, Mode::Tactics);
        let (_, cancel) = tactic_rects(390.0, 844.0);
        assert!(g.pointer_tap(
            cancel[0] + cancel[2] / 2.0,
            cancel[1] + cancel[3] / 2.0,
            390,
            844
        ));
        assert_eq!(g.mode, Mode::Home);
        let c = g.creature.as_ref().unwrap();
        assert_eq!(c.week, 0);
        assert_eq!(c.money, 300);
    }

    #[test]
    fn the_training_cards_carry_gain_fatigue_failure_and_chips() {
        let mut g = homed();
        g.set_lang("ja");
        let t = hud_texts(&g);
        // The marathon card prints its fatigue cost and a
        // supporter's chip; the cup button left the home screen.
        assert!(t.iter().any(|x| x.contains("つかれ +12")), "{t:?}");
        assert!(
            t.iter().any(|x| ["メイジ", "プリス", "ジェス", "テツ"]
                .iter()
                .any(|n| x.contains(n))),
            "{t:?}"
        );
        assert!(!t.iter().any(|x| x.contains("賞金大会")), "{t:?}");
        // The month's meal rides above the cards.
        assert!(t.iter().any(|x| x.contains("ごはん：")), "{t:?}");
        // Tired, the failure chance joins the card in its place.
        g.creature.as_mut().unwrap().care.fatigue = 90;
        let t = hud_texts(&g);
        assert!(t.iter().any(|x| x.contains("失敗 41%")), "{t:?}");
        // Both phone sizes lint clean on the new home, in both
        // languages (the header's two columns included).
        for (w, h) in [(360, 640), (390, 844)] {
            for lang in ["ja", "en"] {
                g.set_lang(lang);
                let issues = crate::hud_lint::check(&g.hud(w, h, false), w, h);
                assert!(issues.is_empty(), "{lang} {w}x{h}: {issues:?}");
            }
        }
    }

    // ---- slice 8: camp flow, technique log, technique section ----

    #[test]
    fn the_camp_flow_runs_select_depart_stay_return() {
        let mut g = homed();
        g.set_lang("ja");
        // A fresh baby cannot afford the 600G camp on 300G:
        // the panel opens, the start is refused with its note.
        g.open_camp();
        assert_eq!(g.mode, Mode::Camp);
        g.start_camp(Action::Marathon);
        assert_eq!(g.camp_phase, CampPhase::Select);
        assert_eq!(g.camp_error, Some(CampError::InsufficientFunds));
        let t = hud_texts(&g);
        assert!(t.iter().any(|x| x.contains("合宿")), "{t:?}");
        assert!(t.iter().any(|x| x.contains("お金が たりない")), "{t:?}");
        // Fund the stay and go: fee charged, departure, stay.
        g.creature.as_mut().unwrap().money = 1_000;
        g.start_camp(Action::Marathon);
        assert_eq!(g.camp_phase, CampPhase::Departure);
        assert_eq!(g.creature.as_ref().unwrap().money, 400);
        g.camp_depart();
        assert_eq!(g.camp_phase, CampPhase::Stay);
        // The camp clock runs the four weeks (an event may
        // pause the stay: answer it and close it).
        for _ in 0..600 {
            if g.mode == Mode::Camp && g.camp_phase == CampPhase::Return {
                break;
            }
            if g.mode == Mode::Event {
                g.choose_event(0);
                g.close_event();
            }
            g.tick(0.25);
        }
        assert_eq!(g.mode, Mode::Camp);
        assert_eq!(g.camp_phase, CampPhase::Return);
        let report = g.camp_report.as_ref().expect("the return report");
        assert!(
            report.gains.hp > 12,
            "camp marathon gains beat four plain weeks: {:?}",
            report.gains
        );
        assert_eq!(g.state_value()["camp"], serde_json::Value::Null);
        let t = hud_texts(&g);
        assert!(t.iter().any(|x| x.contains("ただいま")), "{t:?}");
        // Closing the return hands over to the month's meal
        // choice, exactly like a normal block summary.
        g.close_camp_return();
        assert_eq!(g.mode, Mode::Meal);
    }

    #[test]
    fn the_camp_panel_and_skills_section_lint_clean() {
        let mut g = homed();
        g.set_lang("ja");
        g.creature.as_mut().unwrap().money = 2_000;
        g.creature
            .as_mut()
            .unwrap()
            .techniques
            .push(Technique::Heavy);
        g.open_camp();
        for (w, h) in [(360, 640), (390, 844)] {
            for lang in ["ja", "en"] {
                g.set_lang(lang);
                let issues = crate::hud_lint::check(&g.hud(w, h, false), w, h);
                assert!(issues.is_empty(), "camp {lang} {w}x{h}: {issues:?}");
            }
        }
        // The skills panel carries its own technique section,
        // distinct from the skill rows.
        g.set_lang("ja");
        g.open_skills();
        let t = hud_texts(&g);
        assert!(t.iter().any(|x| x.contains("わざ")), "{t:?}");
        assert!(t.iter().any(|x| x.contains("ごうけん")), "{t:?}");
        for (w, h) in [(360, 640), (390, 844)] {
            for lang in ["ja", "en"] {
                g.set_lang(lang);
                let issues = crate::hud_lint::check(&g.hud(w, h, false), w, h);
                assert!(issues.is_empty(), "skills {lang} {w}x{h}: {issues:?}");
            }
        }
    }

    #[test]
    fn the_battle_log_names_techniques() {
        // A battle where the partner knows the battle cry:
        // its first action is the named technique, and the
        // log line says わざ, not スキル.
        let mut g = homed();
        g.set_lang("ja");
        {
            let c = g.creature.as_mut().unwrap();
            c.techniques.push(Technique::BattleCry);
            c.techniques.push(Technique::Heavy);
            c.stats = Stats {
                hp: 40,
                mp: 20,
                atk: 16,
                def: 8,
                spc: 10,
            };
        }
        g.open_tactics(TourneyKind::Open);
        g.start_battle(Tactic::Balanced);
        assert_eq!(g.mode, Mode::Bracket);
        g.bracket_continue();
        assert_eq!(g.mode, Mode::Battle);
        // Drive the playback until a technique event lands in
        // the log (the entrance runs first).
        let mut named = false;
        for _ in 0..400 {
            g.tick(0.25);
            if g.log
                .iter()
                .any(|e| matches!(e.kind, BattleEventKind::TechniqueBuff { .. }))
            {
                named = true;
                break;
            }
            if g.mode != Mode::Battle {
                break;
            }
        }
        assert!(named, "the battle cry fired: {:?}", g.log);
        let line = g.log_line(g.log.last().unwrap());
        assert!(line.contains("わざ『たたかいの こえ』"), "{line}");
    }
}
