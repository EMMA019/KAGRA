//! Raising: the care-and-growth state machine for tamer kits
//! (game #4, `creature_tamer`). Pure logic — no rendering, no clock of
//! its own. Time moves only when the player acts: one action is one
//! week, a year is 24 weeks, a raising period is 48 actions
//! (graduation itself is a later slice; weeks simply continue here).
//!
//! Stats are the old-Pokémon five — HP / MP / ATK / DEF / SPC — on the
//! design memo's 0..=99 raising scale. Four trainings feed them:
//! marathon -> HP, meditation -> MP, sparring -> ATK + DEF together,
//! magic practice -> SPC. Around them sit the care meters (hunger and
//! happiness on a 0..=4 heart scale, fatigue / stress / loyalty on
//! 0..=100) and the tamagotchi care-mistake rule, translated from
//! "15 minutes" to "one week": at the start of a week the creature may
//! call (hungry, or lonely); ending that week on an action that does
//! not answer the call is a care mistake, and mistakes are cumulative.
//!
//! Trainings can also land a great success （大成功）: a roll on the
//! creature's own seeded dice ([`Rng`], persisted in the save so a
//! reload cannot reroll a week) multiplies the week's stat gains.
//! Chance and multiplier are balance-table numbers, like everything
//! else.
//!
//! Slice 2 adds the arena economy: two tournament kinds (a quarterly
//! rank-up examination and a free-entry prize tournament) that
//! consume the week like any other action, a deterministic
//! turn-based auto-battle ([`Battle`]) the player steers with a
//! pre-battle tactic and a limited cheer, and a shop that turns
//! prize money back into meals and permanent stat boosts. Nobody
//! dies: a KO is a nap, and the tournament week costs fatigue while
//! a win washes stress away (the MF2 shape).
//!
//! Slice 2.6 turns both tournaments into brackets ([`Bracket`]):
//! the prize tournament fields four entrants (two wins to take
//! it), the examination six with two seeds resting through the
//! first round (three wins to pass). Matches the player is not in
//! are settled with the same deterministic battle, so the bracket
//! is alive — by the final, the other side has a winner with a
//! path the player watched happen. HP and MP restore between
//! matches (a festival, not a war of wearing down): every match
//! is a fresh [`Battle`] off the creature's stats.
//!
//! Slice 2.5 adds personality, MF2-style: one hidden continuous
//! axis ([`Creature::nature`], −100..=+100) shown only as a
//! five-band label ([`nature_band`]). It is born from a stage base
//! plus a name-dice variance roll, and it drifts with the daily
//! responses — an answered call and a great success nudge it
//! good-ward, a missed call and a slack training bad-ward. It never
//! multiplies a stat (that is the Pokémon shape, rejected by the
//! research): it tilts the great-success chance, opens a slack
//! （ズル） roll for bad-leaning creatures, and branches the battle
//! traits — a pinch trait on the good side, a counter trait on the
//! bad side. The axis rides on the creature so the graduation
//! slice's inheritance can pass part of it on.
//!
//! Slice 4 makes it feel like a modern raising game. Random
//! events ([`EventDef`], a data pool the kit's world JSON may
//! replace) can follow a home action — never two weeks in a row,
//! never on the week the cycle closes — and their choices move
//! stats, care, money and the nature axis by small amounts; two
//! are gated by the nature band, the MF2 technique-gate flavor.
//!
//! Slice 8 completes the rich push. Hunger remains a complete
//! capability of this shared part, but a kit may switch it off in
//! its own balance table; creature_tamer does, because its food is
//! a monthly effect package rather than a weekly belly to manage.
//! The slice also separates active battle techniques from passive
//! skills: techniques are named moves the auto-battle chooses, and
//! a four-week training camp is their main source.
//!
//! Slice 5 is the Uma-Musume layer, and it starts by cleaning
//! the week's flow (Saka's critique): feeding and playing are
//! no longer week actions. Food is a monthly choice — right
//! after each 4-week block closes, the tamer picks this month's
//! meal ([`Meal`]) and its comforts run until the next block —
//! and playing is a free interaction ([`Creature::pet`]) that
//! costs no week, so loyalty grows as a byproduct of care
//! (answered calls, wins, great successes, small pats) instead
//! of being bought with weeks. The weekly actions are the four
//! trainings, rest, and the tournaments. On top of the cleaned
//! flow: trainings can FAIL — the chance is printed on the
//! button and rises with fatigue ([`failure_chance`]); a
//! five-step mood ([`Creature::mood`]) multiplies training
//! gains; four villager supporters ([`SupporterDef`]) stand on
//! seeded trainings each week, boosting gains and building a
//! bond that fires one mini-event each; a fixed schedule of
//! scenario targets ([`TargetDef`]) gives the 48 weeks a spine
//! and feeds the graduation evaluation; and skills are bought
//! with skill points earned by training and winning, replacing
//! the slice-4 chance teaching (events still teach for free).
//! Battles gain learnable [`Skill`]s: each training has a themed
//! skill it can teach, tournament wins teach the arena pair, and
//! events may teach one too. Skills fire inside [`Battle`] with
//! log announcements, generated foes carry one from rank B up,
//! and none of it passes through reincarnation — graduation only
//! *displays* the inheritance, as factor chips ([`factor_chips`]),
//! an evaluation score and a title ([`evaluation_score`],
//! [`title_for`]). A one-line next goal ([`Creature::goal`])
//! keeps the home screen pointed at the next thing to do.
//!
//! Every number lives in [`Balance`], whose defaults are the pinned
//! opening table; a kit's world JSON may override any field, so the
//! table Saka tunes by feel is data, not code.

use serde::{Deserialize, Serialize};

/// Weeks in one year of the compressed calendar.
pub const WEEKS_PER_YEAR: u32 = 24;
/// Actions in one raising period (two years). Completing this
/// week ends the raising cycle: the partner graduates and returns
/// to the great tree, and the next generation begins (slice 3).
/// A save from before slice 3 can sit past this count; it
/// graduates on its next completed action.
pub const RAISING_WEEKS: u32 = 48;
/// Weeks in one season (a year has four).
pub const WEEKS_PER_SEASON: u32 = 6;
/// The clean session block: a summary is due every this many weeks.
pub const BLOCK_WEEKS: u32 = 4;

/// The five battle stats (old-Pokémon shape), each 0..=99.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stats {
    pub hp: i32,
    pub mp: i32,
    pub atk: i32,
    pub def: i32,
    pub spc: i32,
}

impl Stats {
    pub fn total(&self) -> i32 {
        self.hp + self.mp + self.atk + self.def + self.spc
    }

    fn clamp(&mut self) {
        for v in [
            &mut self.hp,
            &mut self.mp,
            &mut self.atk,
            &mut self.def,
            &mut self.spc,
        ] {
            *v = (*v).clamp(0, 99);
        }
    }

    fn add(&mut self, other: &Stats) {
        self.hp += other.hp;
        self.mp += other.mp;
        self.atk += other.atk;
        self.def += other.def;
        self.spc += other.spc;
    }

    pub fn get(&self, stat: Stat) -> i32 {
        match stat {
            Stat::Hp => self.hp,
            Stat::Mp => self.mp,
            Stat::Atk => self.atk,
            Stat::Def => self.def,
            Stat::Spc => self.spc,
        }
    }

    fn add_stat(&mut self, stat: Stat, delta: i32) {
        match stat {
            Stat::Hp => self.hp += delta,
            Stat::Mp => self.mp += delta,
            Stat::Atk => self.atk += delta,
            Stat::Def => self.def += delta,
            Stat::Spc => self.spc += delta,
        }
    }

    /// Every positive gain halved (the tired-training rule), at least 1
    /// where the full gain was positive.
    fn halved(&self) -> Stats {
        let h = |v: i32| if v > 0 { (v / 2).max(1) } else { v };
        Stats {
            hp: h(self.hp),
            mp: h(self.mp),
            atk: h(self.atk),
            def: h(self.def),
            spc: h(self.spc),
        }
    }

    /// Every positive gain multiplied (the great-success rule),
    /// rounded to the nearest whole point.
    fn scaled(&self, mult: f32) -> Stats {
        let m = |v: i32| {
            if v > 0 {
                (v as f32 * mult).round() as i32
            } else {
                v
            }
        };
        Stats {
            hp: m(self.hp),
            mp: m(self.mp),
            atk: m(self.atk),
            def: m(self.def),
            spc: m(self.spc),
        }
    }
}

/// One of the five stats, for table lookups.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stat {
    Hp,
    Mp,
    Atk,
    Def,
    Spc,
}

/// The care meters, beside the battle stats.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Care {
    /// 0..=4 hearts.
    pub hunger: i32,
    /// 0..=4 hearts.
    pub happiness: i32,
    /// 0..=100. At the tired line trainings weaken; at the collapse
    /// line they are refused and the week becomes a rest.
    pub fatigue: i32,
    /// 0..=100. At the stress line happiness starts to slip.
    pub stress: i32,
    /// 0..=100. Feeds the arena's instruction-follow rate later.
    pub loyalty: i32,
    /// Cumulative care mistakes (never decreases).
    pub mistakes: u32,
}

impl Default for Care {
    fn default() -> Self {
        Self {
            hunger: 3,
            happiness: 3,
            fatigue: 0,
            stress: 0,
            loyalty: 30,
            mistakes: 0,
        }
    }
}

impl Care {
    fn clamp(&mut self) {
        self.hunger = self.hunger.clamp(0, 4);
        self.happiness = self.happiness.clamp(0, 4);
        self.fatigue = self.fatigue.clamp(0, 100);
        self.stress = self.stress.clamp(0, 100);
        self.loyalty = self.loyalty.clamp(0, 100);
    }
}

/// Growth stage. Slice 1 ships three; the design's awakened form is a
/// graduation-slice concern.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stage {
    Baby,
    Young,
    Adult,
}

impl Stage {
    pub fn index(&self) -> usize {
        match self {
            Stage::Baby => 0,
            Stage::Young => 1,
            Stage::Adult => 2,
        }
    }
}

/// What the creature is asking for this week, if anything.
/// Since slice 5 the only call is loneliness: hunger belongs to
/// the monthly meal, and a lonely call is answered by the free
/// pet interaction during the week (see [`Creature::pet`]) — no
/// week action answers or misses it any more. `Hungry` remains
/// only so a pre-slice-5 save still parses; such a call is
/// settled silently (the meal system owns hunger now).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Call {
    Hungry,
    Lonely,
}

/// One week of the player's life (slice 5): the four trainings
/// and rest. Feeding is the monthly meal choice and playing is
/// a free interaction — neither spends the week any more.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Action {
    Marathon,
    Meditate,
    Sparring,
    Magic,
    #[default]
    Rest,
}

impl Action {
    pub const ALL: [Action; 5] = [
        Action::Marathon,
        Action::Meditate,
        Action::Sparring,
        Action::Magic,
        Action::Rest,
    ];

    /// True for the four trainings (the fatigue rules apply to them).
    pub fn is_training(&self) -> bool {
        matches!(
            self,
            Action::Marathon | Action::Meditate | Action::Sparring | Action::Magic
        )
    }
}

/// The arena ladder, lowest first. A creature starts at C; winning
/// the quarterly examination promotes it one step, up to S.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Rank {
    #[default]
    C,
    B,
    A,
    S,
}

impl Rank {
    pub const ALL: [Rank; 4] = [Rank::C, Rank::B, Rank::A, Rank::S];

    /// The rank above this one, if any.
    pub fn next(&self) -> Option<Rank> {
        match self {
            Rank::C => Some(Rank::B),
            Rank::B => Some(Rank::A),
            Rank::A => Some(Rank::S),
            Rank::S => None,
        }
    }

    /// 0 (C) ..= 3 (S): the index into the balance table's per-rank
    /// prize and power rows.
    pub fn index(&self) -> usize {
        match self {
            Rank::C => 0,
            Rank::B => 1,
            Rank::A => 2,
            Rank::S => 3,
        }
    }

    pub fn letter(&self) -> &'static str {
        match self {
            Rank::C => "C",
            Rank::B => "B",
            Rank::A => "A",
            Rank::S => "S",
        }
    }
}

/// The tournament kinds. All consume the week's action and
/// (slice 2.6) run as brackets: see [`Bracket`] for the shapes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TourneyKind {
    /// The quarterly rank-up examination: enterable only in a
    /// season's final week. A six-entrant bracket with two seeded
    /// foes; winning all three matches promotes the creature one
    /// rank and pays a prize. At S rank it becomes a title-defense
    /// exhibition (prize only).
    Official,
    /// The free-entry prize tournament: enterable any week. A
    /// four-entrant bracket against foes near the creature's own
    /// strength; winning both matches pays prize money scaled by
    /// rank, and any earlier exit still pays a small consolation.
    Open,
    /// The festival at the great tree (slice 5): a one-off
    /// scenario target in its fixed week — a single seeded strong
    /// foe, one match, a festival purse. Enterable only in the
    /// festival's week (the kit gates it on the target schedule).
    Festival,
}

/// The pre-battle tactic the player picks. A creature whose loyalty
/// is under the balance table's line may ignore the pick and fight
/// Balanced instead (the MF2 "it won't listen" rule).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tactic {
    /// Physical attacks only, hit harder (+15%).
    Attack,
    /// Cast while it is the better weapon and the MP lasts.
    Balanced,
    /// Cast whenever the MP lasts, then fall back to physical.
    Magic,
}

/// Which side of a battle an event belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Player,
    Foe,
}

impl Side {
    pub fn other(&self) -> Side {
        match self {
            Side::Player => Side::Foe,
            Side::Foe => Side::Player,
        }
    }
}

/// A generated opponent's build shape: where its stat total leans.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Physical,
    Magical,
    Tank,
}

impl Shape {
    /// Stat weights in (hp, mp, atk, def, spc) order.
    fn weights(&self) -> [f32; 5] {
        match self {
            Shape::Physical => [0.30, 0.10, 0.28, 0.17, 0.15],
            Shape::Magical => [0.26, 0.22, 0.12, 0.14, 0.26],
            Shape::Tank => [0.38, 0.08, 0.16, 0.26, 0.12],
        }
    }
}

/// A generated tournament opponent: a stat block plus the shape and
/// rank it was built from (the kit picks a body and tint from these).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Foe {
    pub stats: Stats,
    pub shape: Shape,
    /// The rank this foe represents: the exam's target rank for an
    /// official, the creature's own rank for an open tournament.
    pub rank: Rank,
    /// Battle skills this foe carries (slice 4): from rank B up a
    /// generated foe may carry one seeded skill. The player's own
    /// entrant snapshot carries the creature's learned skills.
    pub skills: Vec<Skill>,
    /// Active battle technique this foe carries (slice 8): from
    /// rank B up a generated foe may carry one seeded technique.
    /// The player's own entrant snapshot carries the creature's
    /// learned techniques.
    pub techniques: Vec<Technique>,
}

/// What the shop sells: the five permanent stat boosts. There
/// is no inventory: buying is using. Food left the shop in
/// slice 5 — the monthly meal choice is the food purchase
/// point now (see [`Meal`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShopItem {
    HpUp,
    MpUp,
    AtkUp,
    DefUp,
    SpcUp,
}

impl ShopItem {
    pub const ALL: [ShopItem; 5] = [
        ShopItem::HpUp,
        ShopItem::MpUp,
        ShopItem::AtkUp,
        ShopItem::DefUp,
        ShopItem::SpcUp,
    ];

    /// The stat a boost raises, if this item is one. (Since
    /// slice 5 every shop item is one — food moved to the
    /// monthly meal choice.)
    pub fn stat(&self) -> Option<Stat> {
        match self {
            ShopItem::HpUp => Some(Stat::Hp),
            ShopItem::MpUp => Some(Stat::Mp),
            ShopItem::AtkUp => Some(Stat::Atk),
            ShopItem::DefUp => Some(Stat::Def),
            ShopItem::SpcUp => Some(Stat::Spc),
        }
    }

    pub fn price(&self, b: &Balance) -> i32 {
        b.stat_up_price
    }
}

/// Why a purchase was refused. A refused purchase changes nothing:
/// the money never goes negative.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuyError {
    InsufficientFunds,
    /// A boost for a stat already at the 99 ceiling.
    Maxed,
}

/// A learnable battle skill. Since slice 5 skills are bought
/// with skill points (SP) earned by training and winning —
/// events still teach one for free — and they fire inside
/// [`Battle`] with a log announcement. Every magnitude is a
/// [`Balance`] number. Skills do NOT pass through
/// reincarnation: each generation learns its own (the factor
/// chips only display the inheritance; they carry nothing).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Skill {
    /// れんぞくげき: a physical hit may land one extra hit.
    Renzoku,
    /// いやしの ひかり: once per battle, heal at low HP.
    Iyashi,
    /// こんしん まほう: casts hit harder for extra MP.
    Konshin,
    /// さきがけ: one opening strike before the first round.
    Sakigake,
    /// まもりの かまえ: damage taken is cut in the opening rounds.
    Mamori,
    /// カウンター: a taken hit may be returned at once.
    Counter,
    /// どくの きば: physical hits may poison.
    Dokukiba,
}

impl Skill {
    pub const ALL: [Skill; 7] = [
        Skill::Renzoku,
        Skill::Iyashi,
        Skill::Konshin,
        Skill::Sakigake,
        Skill::Mamori,
        Skill::Counter,
        Skill::Dokukiba,
    ];

    /// Stable id for state dumps and tests.
    pub fn id(&self) -> &'static str {
        match self {
            Skill::Renzoku => "renzoku",
            Skill::Iyashi => "iyashi",
            Skill::Konshin => "konshin",
            Skill::Sakigake => "sakigake",
            Skill::Mamori => "mamori",
            Skill::Counter => "counter",
            Skill::Dokukiba => "dokukiba",
        }
    }

    /// The SP price of learning this skill (slice 5), from the
    /// balance table's per-skill row (aligned with
    /// [`Skill::ALL`]).
    pub fn cost(&self, b: &Balance) -> i32 {
        let idx = Skill::ALL.iter().position(|s| s == self).unwrap_or(0);
        b.skill_cost[idx]
    }

    /// The stat an event's repeated lesson deepens when the
    /// taught skill is already known (see
    /// [`Creature::apply_event_choice`]).
    fn home_stat(&self) -> Stat {
        match self {
            Skill::Sakigake => Stat::Hp,
            Skill::Iyashi => Stat::Mp,
            Skill::Renzoku | Skill::Counter | Skill::Dokukiba => Stat::Atk,
            Skill::Mamori => Stat::Def,
            Skill::Konshin => Stat::Spc,
        }
    }
}

/// A learnable active battle technique (slice 8). Unlike a
/// passive [`Skill`], a technique is a named move the battle AI
/// deliberately chooses when its condition, MP and cooldown
/// allow; otherwise the fighter uses the normal attack/cast flow.
/// Techniques are learned mainly at a training camp, persist for
/// this creature only, and do not pass through reincarnation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Technique {
    /// A heavy physical strike.
    Heavy,
    /// Two lighter physical strikes in one action.
    Double,
    /// An MP-cost power cast.
    PowerCast,
    /// A physical strike that returns part of the damage as HP.
    Drain,
    /// A self-buff opener: the next damaging actions hit harder.
    BattleCry,
    /// A finisher that grows as the foe weakens.
    Finisher,
    /// A quick physical strike on a short cooldown.
    Swift,
    /// A healing wind, chosen while hurt.
    HealingWind,
}

impl Technique {
    pub const ALL: [Technique; 8] = [
        Technique::Heavy,
        Technique::Double,
        Technique::PowerCast,
        Technique::Drain,
        Technique::BattleCry,
        Technique::Finisher,
        Technique::Swift,
        Technique::HealingWind,
    ];

    /// Stable id for state dumps and tests.
    pub fn id(&self) -> &'static str {
        match self {
            Technique::Heavy => "heavy",
            Technique::Double => "double",
            Technique::PowerCast => "power_cast",
            Technique::Drain => "drain",
            Technique::BattleCry => "battle_cry",
            Technique::Finisher => "finisher",
            Technique::Swift => "swift",
            Technique::HealingWind => "healing_wind",
        }
    }

    fn index(&self) -> usize {
        Self::ALL.iter().position(|t| t == self).unwrap_or(0)
    }

    /// The technique a camp focus favours (slice 8): long running
    /// teaches sustain, meditation teaches restoration, sparring
    /// teaches the heavy blow, and spirit practice teaches the
    /// power cast. Rest is not a camp focus.
    pub fn focus_for(action: Action) -> Option<Technique> {
        match action {
            Action::Marathon => Some(Technique::Drain),
            Action::Meditate => Some(Technique::HealingWind),
            Action::Sparring => Some(Technique::Heavy),
            Action::Magic => Some(Technique::PowerCast),
            Action::Rest => None,
        }
    }
}

/// Which nature bands may meet a random event (slice 4): the
/// MF2 technique-gate flavor — some meetings only happen to a
/// kind heart, some mischief only to a wild one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum EventGate {
    #[default]
    Any,
    /// Only the ヨイ bands (Good and Best).
    GoodSide,
    /// Only the ワル bands (Bad and Worst).
    BadSide,
}

/// What one event choice does when picked. Every field is a
/// delta; stats clamp to the usual 0..=99, care to its own
/// scales, money never drops below zero, nature to ±100.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EventOutcome {
    pub stats: Stats,
    pub hunger: i32,
    pub happiness: i32,
    pub fatigue: i32,
    pub stress: i32,
    pub loyalty: i32,
    pub money: i32,
    pub nature: i32,
    /// Mood steps (slice 5): the five-step やる気 axis moves by
    /// this many steps, clamped to its ends.
    pub mood: i32,
    /// A skill this choice teaches (converted to +2 of its home
    /// stat when already known).
    pub teach: Option<Skill>,
}

/// One choice on an event card: its label, the result line shown
/// after picking it, and what it does.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EventChoice {
    pub label_ja: String,
    pub label_en: String,
    pub result_ja: String,
    pub result_en: String,
    pub outcome: EventOutcome,
}

/// One random event (slice 4): a scene line and two or three
/// choices. The pool is data — the kit's world JSON may replace
/// it wholesale; [`default_events`] is the shipped pool.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EventDef {
    pub id: String,
    pub scene_ja: String,
    pub scene_en: String,
    pub gate: EventGate,
    pub choices: Vec<EventChoice>,
}

/// The shipped event pool: ten small forest meetings. Strings
/// stay inside the font subset (the font test scans this file,
/// comments included).
pub fn default_events() -> Vec<EventDef> {
    let choice = |label_ja: &str,
                  label_en: &str,
                  result_ja: &str,
                  result_en: &str,
                  outcome: EventOutcome| EventChoice {
        label_ja: label_ja.into(),
        label_en: label_en.into(),
        result_ja: result_ja.into(),
        result_en: result_en.into(),
        outcome,
    };
    let ev =
        |id: &str, scene_ja: &str, scene_en: &str, gate: EventGate, choices: Vec<EventChoice>| {
            EventDef {
                id: id.into(),
                scene_ja: scene_ja.into(),
                scene_en: scene_en.into(),
                gate,
                choices,
            }
        };
    vec![
        ev(
            "pond",
            "いけの ほとりで せいれいが ゆれている",
            "A spirit shimmers by the pond.",
            EventGate::Any,
            vec![
                choice(
                    "ちかづく",
                    "Draw near",
                    "せいれいが 笑って 力を わけてくれた",
                    "The spirit smiles and shares its strength.",
                    EventOutcome {
                        stats: Stats {
                            spc: 2,
                            ..Stats::default()
                        },
                        happiness: 1,
                        ..EventOutcome::default()
                    },
                ),
                choice(
                    "そっと 見る",
                    "Watch quietly",
                    "静かな 時間が 心を 落ち着かせた",
                    "The quiet moment settles the heart.",
                    EventOutcome {
                        stress: -8,
                        loyalty: 2,
                        ..EventOutcome::default()
                    },
                ),
            ],
        ),
        ev(
            "berries",
            "森の 奥で あまい 木の実を 見つけた",
            "Sweet berries, deep in the forest.",
            EventGate::Any,
            vec![
                choice(
                    "いっしょに 食べる",
                    "Eat together",
                    "ふたりで 分けて 食べた",
                    "You share them, berry by berry.",
                    EventOutcome {
                        hunger: 1,
                        happiness: 1,
                        nature: 2,
                        ..EventOutcome::default()
                    },
                ),
                choice(
                    "持ち帰る",
                    "Take them home",
                    "あとで 売って お金に なった",
                    "Sold later for a little money.",
                    EventOutcome {
                        money: 40,
                        ..EventOutcome::default()
                    },
                ),
                choice(
                    "実を 残す",
                    "Leave them",
                    "森の みんなの ために 残してきた",
                    "Left for the forest's other mouths.",
                    EventOutcome {
                        nature: 4,
                        loyalty: 2,
                        ..EventOutcome::default()
                    },
                ),
            ],
        ),
        ev(
            "traveler",
            "旅人が 道を たずねてきた",
            "A traveler asks the way.",
            EventGate::Any,
            vec![
                choice(
                    "道を 教える",
                    "Show the way",
                    "旅人が お礼に お金を 置いていった",
                    "The traveler leaves thanks — and coins.",
                    EventOutcome {
                        money: 60,
                        nature: 2,
                        ..EventOutcome::default()
                    },
                ),
                choice(
                    "村まで 送る",
                    "Walk them to the village",
                    "長い 道のりが 足腰を きたえた",
                    "The long walk strengthens the legs.",
                    EventOutcome {
                        stats: Stats {
                            hp: 2,
                            ..Stats::default()
                        },
                        fatigue: 10,
                        ..EventOutcome::default()
                    },
                ),
            ],
        ),
        ev(
            "storm",
            "嵐が 近づいてきた！",
            "A storm is rolling in!",
            EventGate::Any,
            vec![
                choice(
                    "大樹の 下で 雨宿り",
                    "Shelter under the great tree",
                    "嵐が 去るまで 大樹と いっしょに 待った",
                    "You wait it out together, steady and dry.",
                    EventOutcome {
                        stats: Stats {
                            def: 1,
                            ..Stats::default()
                        },
                        stress: -10,
                        ..EventOutcome::default()
                    },
                ),
                choice(
                    "嵐の 中で 修行",
                    "Train in the storm",
                    "風に 負けず 立ち続けた！",
                    "Standing against the wind, unbowed!",
                    EventOutcome {
                        stats: Stats {
                            atk: 2,
                            def: 1,
                            ..Stats::default()
                        },
                        fatigue: 15,
                        mood: -1,
                        ..EventOutcome::default()
                    },
                ),
            ],
        ),
        ev(
            "spirits",
            "せいれいたちが 輪になって まわっている",
            "The spirits turn in a ring.",
            EventGate::Any,
            vec![
                choice(
                    "輪に 加わる",
                    "Join the ring",
                    "まわりながら 魔力を 感じた",
                    "Turning with them, you feel the magic flow.",
                    EventOutcome {
                        stats: Stats {
                            mp: 2,
                            spc: 1,
                            ..Stats::default()
                        },
                        happiness: 1,
                        mood: 1,
                        ..EventOutcome::default()
                    },
                ),
                choice(
                    "歌を 聞く",
                    "Listen to the song",
                    "ふしぎな 歌が 心に 残った",
                    "A strange song stays in the heart.",
                    EventOutcome {
                        stats: Stats {
                            mp: 1,
                            ..Stats::default()
                        },
                        stress: -6,
                        ..EventOutcome::default()
                    },
                ),
            ],
        ),
        ev(
            "bird",
            "ことりが ひとりで 鳴いている",
            "A small bird is crying, all alone.",
            EventGate::Any,
            vec![
                choice(
                    "おうちを さがしてあげる",
                    "Find its home",
                    "ことりが おうちに 帰れた！ お礼に 光る石を くれた",
                    "Home safe! It leaves a shining stone.",
                    EventOutcome {
                        money: 50,
                        nature: 3,
                        ..EventOutcome::default()
                    },
                ),
                choice(
                    "そっと 見守る",
                    "Watch over it",
                    "親が 見つけに 来た",
                    "Its parent finds it at last.",
                    EventOutcome {
                        happiness: 1,
                        loyalty: 3,
                        ..EventOutcome::default()
                    },
                ),
            ],
        ),
        ev(
            "kind_spirit",
            "やさしい せいれいが 手を 差し伸べている",
            "A gentle spirit reaches out a hand.",
            EventGate::GoodSide,
            vec![
                choice(
                    "手を 取る",
                    "Take its hand",
                    "せいれいが こんしんの まほうを 教えてくれた！",
                    "It teaches the wholehearted cast!",
                    EventOutcome {
                        nature: 2,
                        teach: Some(Skill::Konshin),
                        ..EventOutcome::default()
                    },
                ),
                choice(
                    "おじぎを する",
                    "Bow in thanks",
                    "心が あたたかく なった",
                    "Warmth spreads through the heart.",
                    EventOutcome {
                        stress: -12,
                        loyalty: 3,
                        ..EventOutcome::default()
                    },
                ),
            ],
        ),
        ev(
            "murk",
            "黒い 霧が 立ちのぼる",
            "Black mist is rising.",
            EventGate::BadSide,
            vec![
                choice(
                    "霧に 触れてみる",
                    "Touch the mist",
                    "黒い 霧が 体に まとわりついた…",
                    "The black mist clings to the body…",
                    EventOutcome {
                        stress: 8,
                        teach: Some(Skill::Dokukiba),
                        ..EventOutcome::default()
                    },
                ),
                choice(
                    "いたずらして 逃げる",
                    "Poke it and run",
                    "霧を かき回して 大笑いした",
                    "You stir the mist and run off laughing.",
                    EventOutcome {
                        happiness: 1,
                        fatigue: 5,
                        nature: -3,
                        ..EventOutcome::default()
                    },
                ),
            ],
        ),
        ev(
            "song",
            "どこからか 知っている 歌が 聞こえる",
            "A song you know drifts from somewhere.",
            EventGate::Any,
            vec![
                choice(
                    "いっしょに 歌う",
                    "Sing along",
                    "声が 森に 響いて 気分が 晴れた",
                    "Your voices ring out; the mood lifts.",
                    EventOutcome {
                        happiness: 1,
                        stress: -8,
                        mood: 1,
                        ..EventOutcome::default()
                    },
                ),
                choice(
                    "じっと 聞く",
                    "Listen closely",
                    "歌の 力が 体に 宿った",
                    "The song's power settles in.",
                    EventOutcome {
                        stats: Stats {
                            mp: 2,
                            ..Stats::default()
                        },
                        ..EventOutcome::default()
                    },
                ),
            ],
        ),
        ev(
            "rival",
            "ライバルの 育成者が 勝負を 挑んできた！",
            "A rival tamer challenges you!",
            EventGate::Any,
            vec![
                choice(
                    "勝負を 受ける",
                    "Accept",
                    "本気の 勝負！ ふたりとも 力を つけた",
                    "A serious bout! Both grow stronger.",
                    EventOutcome {
                        stats: Stats {
                            atk: 2,
                            spc: 1,
                            ..Stats::default()
                        },
                        fatigue: 12,
                        ..EventOutcome::default()
                    },
                ),
                choice(
                    "笑って かわす",
                    "Laugh it off",
                    "ライバルが ぽかんとして 笑った",
                    "The rival blinks, then laughs too.",
                    EventOutcome {
                        happiness: 1,
                        loyalty: 2,
                        ..EventOutcome::default()
                    },
                ),
                choice(
                    "お金で 勝負",
                    "Wager on it",
                    "勝負は 時の 運… お金を 失った",
                    "Luck was not with you… coins lost.",
                    EventOutcome {
                        money: -30,
                        happiness: 1,
                        ..EventOutcome::default()
                    },
                ),
            ],
        ),
    ]
}

/// The shipped training-camp event pool (slice 8): small deep
/// forest meetings, data-driven like the regular event pool. The
/// kit replaces this table from its world JSON if it wants to.
pub fn default_camp_events() -> Vec<EventDef> {
    let choice = |label_ja: &str,
                  label_en: &str,
                  result_ja: &str,
                  result_en: &str,
                  outcome: EventOutcome| {
        EventChoice {
            label_ja: label_ja.into(),
            label_en: label_en.into(),
            result_ja: result_ja.into(),
            result_en: result_en.into(),
            outcome,
        }
    };
    let event = |id: &str, scene_ja: &str, scene_en: &str, choices: Vec<EventChoice>| EventDef {
        id: id.into(),
        scene_ja: scene_ja.into(),
        scene_en: scene_en.into(),
        gate: EventGate::Any,
        choices,
    };
    vec![
        event(
            "camp_spring",
            "深い 森の いずみを 見つけた",
            "You find a spring deep in the forest.",
            vec![
                choice(
                    "いずみの 水を のむ",
                    "Drink from the spring",
                    "体が かるくなり、心が 落ち着いた",
                    "Your body feels lighter and your heart settles.",
                    EventOutcome {
                        happiness: 1,
                        stress: -10,
                        ..EventOutcome::default()
                    },
                ),
                choice(
                    "水の 音を きく",
                    "Listen to the water",
                    "水の 音が まほうの 形に きこえた",
                    "The water's sound takes the shape of a spell.",
                    EventOutcome {
                        stats: Stats {
                            spc: 2,
                            ..Stats::default()
                        },
                        ..EventOutcome::default()
                    },
                ),
            ],
        ),
        event(
            "camp_echo",
            "古い 木の うろで 声が 反響した",
            "A voice echoes inside an old hollow tree.",
            vec![
                choice(
                    "声を まねる",
                    "Echo the voice",
                    "声の 返し方を 体が おぼえた",
                    "Your body learns how to answer the echo.",
                    EventOutcome {
                        stats: Stats {
                            mp: 2,
                            spc: 1,
                            ..Stats::default()
                        },
                        ..EventOutcome::default()
                    },
                ),
                choice(
                    "静かに ねむる",
                    "Sleep quietly",
                    "深い ねむりで 気持ちが ととのった",
                    "Deep sleep puts your heart in order.",
                    EventOutcome {
                        happiness: 1,
                        stress: -8,
                        mood: 1,
                        ..EventOutcome::default()
                    },
                ),
            ],
        ),
        event(
            "camp_lost_child",
            "森で 小さな 子が まよっている",
            "A small child is lost in the forest.",
            vec![
                choice(
                    "村まで 送る",
                    "Guide them home",
                    "子は 笑って 村へ 帰っていった",
                    "The child smiles and returns to the village.",
                    EventOutcome {
                        happiness: 1,
                        loyalty: 3,
                        ..EventOutcome::default()
                    },
                ),
                choice(
                    "近道を 教える",
                    "Show the shortcut",
                    "子を 見送り、修行に もどった",
                    "You wave them off and return to training.",
                    EventOutcome {
                        stats: Stats {
                            atk: 1,
                            spc: 1,
                            ..Stats::default()
                        },
                        ..EventOutcome::default()
                    },
                ),
            ],
        ),
    ]
}

/// This month's meal (slice 5): picked right after each 4-week
/// block closes (and at a generation's start), it runs until the
/// next block boundary. Every meal refills the belly at the
/// choice; the paid tiers buy comfort — happiness and stress at
/// the choice, a gentler stress drift all block, and the feast
/// even lifts the mood a step. Since slice 6.1 the tiers also
/// empty the belly at different rates (see [`Meal::decay`]):
/// the free meal runs dry mid-block, the paid ones just carry
/// the month. Prices and effects are [`Balance`] numbers.
/// This is the MF2 monthly-food slot, translated to the
/// compressed calendar's 4-week month.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Meal {
    /// The everyday meal: free, no comforts.
    #[default]
    Basic,
    /// The forest meal: a mid price for a calmer month.
    Mid,
    /// The feast: the premium comfort, mood included.
    Premium,
}

impl Meal {
    pub const ALL: [Meal; 3] = [Meal::Basic, Meal::Mid, Meal::Premium];

    /// What picking this meal costs, in G (the basic meal is free).
    pub fn price(&self, b: &Balance) -> i32 {
        match self {
            Meal::Basic => 0,
            Meal::Mid => b.meal_mid_price,
            Meal::Premium => b.meal_premium_price,
        }
    }

    /// The stress drift this meal applies on every weekly tick
    /// while it runs (the paid tiers keep the month calmer).
    fn stress_drift(&self, b: &Balance) -> i32 {
        match self {
            Meal::Basic => 0,
            Meal::Mid => b.meal_mid_stress_drift,
            Meal::Premium => b.meal_premium_stress_drift,
        }
    }

    /// The training-efficiency percent this meal lends a month
    /// when hunger is switched off (slice 8): with no belly to
    /// manage, the tiers separate by the month they create —
    /// a plain month, a calmer and slightly sharper month, or
    /// the feast's lifted month.
    pub fn gain_pct(&self, b: &Balance) -> i32 {
        match self {
            Meal::Basic => 100,
            Meal::Mid => b.meal_mid_gain_pct,
            Meal::Premium => b.meal_premium_gain_pct,
        }
    }

    /// How many belly hearts one weekly tick takes while this
    /// meal runs (slice 6.1): the free meal empties twice as
    /// fast, so a month on it goes hungry before it ends.
    fn decay(&self, b: &Balance) -> i32 {
        match self {
            Meal::Basic => b.meal_basic_decay,
            Meal::Mid => b.meal_mid_decay,
            Meal::Premium => b.meal_premium_decay,
        }
    }
}

/// One villager supporter (slice 5): a friend of the tamer who
/// stands on one training each week (see
/// [`Creature::placement`]). The four are data — the kit's world
/// JSON may rename or re-dress them; `glb` is the body staged in
/// the clearing when the file is mounted, exactly like the
/// evolution line's bodies.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SupporterDef {
    pub id: String,
    pub name_ja: String,
    pub name_en: String,
    pub role_ja: String,
    pub role_en: String,
    pub glb: String,
}

/// The shipped four: the mage, the priest, the jester and the
/// blacksmith of the forest village — Synty FK villagers, the
/// NPC cast the design memo always intended. Display names are
/// short kana (the font subset shapes them, as everywhere).
pub fn default_supporters() -> Vec<SupporterDef> {
    let sup = |id: &str, name_ja: &str, name_en: &str, role_ja: &str, role_en: &str, glb: &str| {
        SupporterDef {
            id: id.into(),
            name_ja: name_ja.into(),
            name_en: name_en.into(),
            role_ja: role_ja.into(),
            role_en: role_en.into(),
            glb: glb.into(),
        }
    };
    vec![
        sup(
            "mage",
            "メイジ",
            "Meiji",
            "魔法使い",
            "the mage",
            "assets/models/creature_tamer/supporter_mage.glb",
        ),
        sup(
            "priest",
            "プリス",
            "Purisu",
            "いやしの ひと",
            "the healer",
            "assets/models/creature_tamer/supporter_priest.glb",
        ),
        sup(
            "jester",
            "ジェス",
            "Jesu",
            "祭りの 案内",
            "the festival guide",
            "assets/models/creature_tamer/supporter_jester.glb",
        ),
        sup(
            "blacksmith",
            "テツ",
            "Tetsu",
            "かじや",
            "the blacksmith",
            "assets/models/creature_tamer/supporter_blacksmith.glb",
        ),
    ]
}

/// One festival villager (slice 7): a background body the kit
/// stages around the arena while a battle plays, and gathers
/// for the farewell and the meeting. Pure presentation — no
/// name, no bond, no mechanics; `glb` is the body staged when
/// the file is mounted, exactly like the supporters' bodies.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudienceDef {
    pub id: String,
    pub glb: String,
}

/// The shipped crowd: the forest fairy and three villagers of
/// the FK cast (slice 7). With the four supporters in front of
/// them, eight villagers ring the festival ground.
pub fn default_audience() -> Vec<AudienceDef> {
    let aud = |id: &str, glb: &str| AudienceDef {
        id: id.into(),
        glb: glb.into(),
    };
    vec![
        aud("fairy", "assets/models/creature_tamer/audience_fairy.glb"),
        aud(
            "peasant_f",
            "assets/models/creature_tamer/audience_peasant_f.glb",
        ),
        aud(
            "peasant_m",
            "assets/models/creature_tamer/audience_peasant_m.glb",
        ),
        aud("nun", "assets/models/creature_tamer/audience_nun.glb"),
    ]
}

/// The supporters' bond mini-events (slice 5), one per supporter
/// in [`default_supporters`] order: when a supporter's bond
/// crosses the table's line, their event queues like a random
/// event (never in the same week as one) and fires exactly
/// once per generation.
pub fn default_bond_events() -> Vec<EventDef> {
    let choice = |label_ja: &str,
                  label_en: &str,
                  result_ja: &str,
                  result_en: &str,
                  outcome: EventOutcome| EventChoice {
        label_ja: label_ja.into(),
        label_en: label_en.into(),
        result_ja: result_ja.into(),
        result_en: result_en.into(),
        outcome,
    };
    let ev = |id: &str, scene_ja: &str, scene_en: &str, choices: Vec<EventChoice>| EventDef {
        id: id.into(),
        scene_ja: scene_ja.into(),
        scene_en: scene_en.into(),
        gate: EventGate::Any,
        choices,
    };
    vec![
        ev(
            "bond_mage",
            "メイジが 古い まほう書を 見せてくれた",
            "Meiji shows you an old spellbook.",
            vec![
                choice(
                    "いっしょに 読む",
                    "Read it together",
                    "ふしぎな 文字が 少し 読めるように なった",
                    "The strange letters start to make sense.",
                    EventOutcome {
                        stats: Stats {
                            spc: 2,
                            mp: 1,
                            ..Stats::default()
                        },
                        loyalty: 2,
                        ..EventOutcome::default()
                    },
                ),
                choice(
                    "おちゃを 入れる",
                    "Make tea",
                    "あたたかい おちゃで 心が 落ち着いた",
                    "Warm tea settles the heart.",
                    EventOutcome {
                        stress: -12,
                        happiness: 1,
                        ..EventOutcome::default()
                    },
                ),
            ],
        ),
        ev(
            "bond_priest",
            "プリスが 大樹の 根元で いのっている",
            "Purisu is praying at the great tree's roots.",
            vec![
                choice(
                    "となりで いのる",
                    "Pray beside her",
                    "静かな 力が 体を つつんだ",
                    "A quiet strength wraps the body.",
                    EventOutcome {
                        stats: Stats {
                            hp: 2,
                            ..Stats::default()
                        },
                        mood: 1,
                        ..EventOutcome::default()
                    },
                ),
                choice(
                    "そっと 離れる",
                    "Slip away quietly",
                    "いのりを 守れた 気がした",
                    "You guarded the prayer, in your way.",
                    EventOutcome {
                        nature: 3,
                        loyalty: 2,
                        ..EventOutcome::default()
                    },
                ),
            ],
        ),
        ev(
            "bond_jester",
            "ジェスが 祭りの おどりを 見せてくれた",
            "Jesu shows you the festival dance.",
            vec![
                choice(
                    "いっしょに おどる",
                    "Dance along",
                    "まわりながら 大笑いした！",
                    "Round and round, laughing!",
                    EventOutcome {
                        happiness: 1,
                        mood: 1,
                        loyalty: 2,
                        ..EventOutcome::default()
                    },
                ),
                choice(
                    "声で 応援",
                    "Cheer with claps",
                    "ジェスの おどりが どんどん 上手く なった",
                    "The dance blooms under the applause.",
                    EventOutcome {
                        stats: Stats {
                            atk: 1,
                            spc: 1,
                            ..Stats::default()
                        },
                        nature: 2,
                        ..EventOutcome::default()
                    },
                ),
            ],
        ),
        ev(
            "bond_blacksmith",
            "テツが こわれた どうぐを 直している",
            "Tetsu is mending a broken tool.",
            vec![
                choice(
                    "手伝う",
                    "Lend a hand",
                    "重い どうぐを 持つ うでが きたえられた",
                    "Holding the heavy tools trains the arms.",
                    EventOutcome {
                        stats: Stats {
                            atk: 2,
                            def: 1,
                            ..Stats::default()
                        },
                        fatigue: 8,
                        ..EventOutcome::default()
                    },
                ),
                choice(
                    "見て 学ぶ",
                    "Watch and learn",
                    "どうぐの 大切さが 分かった",
                    "You learn what care for tools means.",
                    EventOutcome {
                        stats: Stats {
                            def: 2,
                            ..Stats::default()
                        },
                        loyalty: 2,
                        ..EventOutcome::default()
                    },
                ),
            ],
        ),
    ]
}

/// Which tournament a scenario target asks for (slice 5).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TargetKind {
    #[default]
    Open,
    Official,
    Festival,
}

impl TargetKind {
    /// The tournament kind that satisfies this target.
    pub fn tourney(&self) -> TourneyKind {
        match self {
            TargetKind::Open => TourneyKind::Open,
            TargetKind::Official => TourneyKind::Official,
            TargetKind::Festival => TourneyKind::Festival,
        }
    }
}

/// One scenario target (slice 5): in its week, win the named
/// tournament. The schedule is data — the kit's world JSON may
/// move the weeks; the shipped schedule follows the design: an
/// early cup, the first exam, a mid cup, a late exam, and the
/// festival at the great tree in the cycle's last full week
/// (story spine B: the festival is the forest's own rite).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TargetDef {
    /// The 1-based week the tournament must be entered in (the
    /// week on the calendar: `creature.week + 1` at entry).
    pub week: u32,
    pub kind: TargetKind,
    pub label_ja: String,
    pub label_en: String,
}

/// The shipped target schedule.
pub fn default_targets() -> Vec<TargetDef> {
    let t = |week: u32, kind: TargetKind, label_ja: &str, label_en: &str| TargetDef {
        week,
        kind,
        label_ja: label_ja.into(),
        label_en: label_en.into(),
    };
    vec![
        t(6, TargetKind::Open, "賞金大会", "the Prize Cup"),
        t(
            12,
            TargetKind::Official,
            "しょうだん しけん",
            "the Rank Exam",
        ),
        t(24, TargetKind::Open, "賞金大会", "the Prize Cup"),
        t(
            36,
            TargetKind::Official,
            "しょうだん しけん",
            "the Rank Exam",
        ),
        t(47, TargetKind::Festival, "森の祭り", "the Forest Festival"),
    ]
}

/// A scenario target's state on the creature (slice 5): still
/// to come, taken, or slipped past. There is no fail state —
/// a missed target only costs its evaluation points.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TargetState {
    #[default]
    Pending,
    Achieved,
    Missed,
}

/// The smallest seeded dice: one xorshift64* state word. A creature
/// carries its own (seeded from its name at birth, persisted in the
/// save), so the great-success sequence is a pure function of the
/// creature's history — tests can pin it, and saving / reloading can
/// never reroll a week that already happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        // Zero is xorshift's absorbing state; never let it in.
        Self(if seed == 0 {
            0x9E37_79B9_7F4A_7C15
        } else {
            seed
        })
    }

    /// A newborn's dice, seeded from its name (FNV-1a over the name
    /// bytes, mixed with the golden-ratio constant).
    pub fn for_name(name: &str) -> Self {
        let mut h: u64 = 0xCBF2_9CE4_8422_2325;
        for b in name.as_bytes() {
            h ^= *b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01B3);
        }
        Self::new(h ^ 0x9E37_79B9_7F4A_7C15)
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// A roll in `0..n`.
    pub fn below(&mut self, n: u32) -> u32 {
        (self.next_u64() % u64::from(n.max(1))) as u32
    }
}

fn default_rng() -> Rng {
    Rng::new(0xC0FF_EE15_600D_D1CE)
}

/// One action's row of the balance table: the stat gains and the care
/// deltas the act itself applies (before the weekly tick).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Row {
    pub gain: Stats,
    pub fatigue: i32,
    pub stress: i32,
    pub loyalty: i32,
    pub hunger: i32,
    pub happiness: i32,
}

/// The whole balance table. Defaults are the opening numbers, pinned
/// by this module's tests; kits override fields from their world JSON.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Balance {
    pub start_stats: Stats,
    pub start_care: Care,
    pub marathon: Row,
    pub meditate: Row,
    pub sparring: Row,
    pub magic: Row,
    pub rest: Row,
    /// Fatigue at or above this halves training gains.
    pub tired_line: i32,
    /// Fatigue at or above this refuses trainings (forced rest).
    pub collapse_line: i32,
    /// Stress at or above this costs happiness on the weekly tick.
    pub stress_line: i32,
    /// Baby -> Young: completed weeks and total-stats thresholds.
    pub evo_young_week: u32,
    pub evo_young_total: i32,
    /// Young -> Adult: completed weeks and total-stats thresholds.
    pub evo_adult_week: u32,
    pub evo_adult_total: i32,
    /// Great-success chance for a training, in percent (0..=100).
    #[serde(default = "default_great_chance_pct")]
    pub great_chance_pct: u32,
    /// Great-success gain multiplier (applied after the tired
    /// halving; fatigue / stress costs are never multiplied).
    #[serde(default = "default_great_mult")]
    pub great_mult: f32,
    /// Personality: the born nature's base per growth stage
    /// [Baby, Young, Adult]. Only the Baby entry is read today —
    /// every creature is born a baby; the other entries reserve
    /// the shape for lines that enter at a later stage.
    #[serde(default = "default_nature_base")]
    pub nature_base: [i32; 3],
    /// Personality: individual variance on the born nature — a
    /// uniform roll in -variance..=+variance on fresh name dice.
    #[serde(default = "default_nature_variance")]
    pub nature_variance: i32,
    /// Personality: nature drift when the week's call is answered.
    #[serde(default = "default_nature_call_answer")]
    pub nature_call_answer: i32,
    /// Personality: nature drift when the week's call goes
    /// unanswered (a tournament week answers no call either).
    #[serde(default = "default_nature_call_miss")]
    pub nature_call_miss: i32,
    /// Personality: nature drift on a training's great success
    /// (the MF2 "praised" beat, folded into the roll itself).
    #[serde(default = "default_nature_great")]
    pub nature_great: i32,
    /// Personality: nature drift on a slack training (the
    /// un-scolded ズル）.
    #[serde(default = "default_nature_slack")]
    pub nature_slack: i32,
    /// Personality: great-success tilt — percentage points added
    /// to the chance at nature +100 (subtracted at −100), linear
    /// in between.
    #[serde(default = "default_nature_great_tilt")]
    pub nature_great_tilt: i32,
    /// Personality: slack chance at nature −100, in percent;
    /// scales linearly to 0 at nature 0 and never applies at
    /// nature >= 0.
    #[serde(default = "default_nature_slack_max_pct")]
    pub nature_slack_max_pct: u32,
    /// Personality: |nature| at or past this opens the battle
    /// traits — the pinch trait on the good side, the counter
    /// trait on the bad side.
    #[serde(default = "default_nature_trait_line")]
    pub nature_trait_line: i32,
    /// Personality: the pinch trait is live while own HP is at or
    /// under this percent of max.
    #[serde(default = "default_nature_pinch_hp_pct")]
    pub nature_pinch_hp_pct: i32,
    /// Personality: damage multiplier of both battle traits, in
    /// percent (150 = +50%).
    #[serde(default = "default_nature_trait_mult_pct")]
    pub nature_trait_mult_pct: i32,
    /// Money a newborn's carer starts with, in G.
    pub start_money: i32,
    /// Fatigue a tournament week costs, win or lose.
    pub tourney_fatigue: i32,
    /// Stress delta of a tournament WIN (negative: a win washes
    /// stress away, the MF2 finding). A loss changes no stress.
    pub tourney_win_stress: i32,
    /// Prize for winning the official examination, per CURRENT rank
    /// [C, B, A, S] (the S entry is the title-defense purse).
    pub official_prize: [i32; 4],
    /// Prize for winning an open tournament, per rank [C, B, A, S].
    pub open_prize: [i32; 4],
    /// Consolation money for losing an open tournament (losing the
    /// official examination pays nothing).
    pub open_consolation: i32,
    /// The stat total a foe of each rank [C, B, A, S] is built at:
    /// the official examination fields the NEXT rank's row.
    pub rank_power: [i32; 4],
    /// Extra foe total for the S-rank title defense (there is no
    /// rank above S to examine against).
    pub official_extra: i32,
    /// Slice 2.6 brackets: percent bump on the rolled total of the
    /// open cup's far-side pair — whoever wins that semifinal has
    /// a round's worth of extra strength waiting in the final.
    #[serde(default = "default_open_round_bump_pct")]
    pub open_round_bump_pct: i32,
    /// Slice 2.6 brackets: percent bump over a peer roll for the
    /// examination seed the player meets in the semifinal.
    #[serde(default = "default_exam_semi_bump_pct")]
    pub exam_semi_bump_pct: i32,
    /// Rounds (both sides act) after which a battle is judged on
    /// remaining HP percent; a tie goes to the foe.
    pub battle_round_cap: u32,
    /// MP one cast spends in battle.
    pub magic_mp_cost: i32,
    /// Cheers available per battle.
    pub cheer_max: u32,
    /// Percent of max HP one cheer restores.
    pub cheer_heal_pct: i32,
    /// Loyalty below this may ignore the chosen tactic (a coin flip
    /// at battle start; the creature then fights Balanced).
    pub tactics_loyalty_line: i32,
    /// The monthly meal (slice 5): prices of the two paid tiers
    /// (the basic meal is free), the belly refill every meal
    /// grants at the choice, and the paid tiers' comforts — the
    /// happiness / stress they apply at the choice, the stress
    /// drift they apply on each weekly tick while they run, and
    /// the mood steps the feast grants at the choice. How fast
    /// the belly empties under each meal is the decay table
    /// right below (slice 6.1).
    #[serde(default = "default_meal_mid_price")]
    pub meal_mid_price: i32,
    #[serde(default = "default_meal_premium_price")]
    pub meal_premium_price: i32,
    #[serde(default = "default_meal_refill")]
    pub meal_refill: i32,
    #[serde(default = "default_meal_mid_happiness")]
    pub meal_mid_happiness: i32,
    #[serde(default = "default_meal_mid_stress")]
    pub meal_mid_stress: i32,
    #[serde(default = "default_meal_mid_stress_drift")]
    pub meal_mid_stress_drift: i32,
    #[serde(default = "default_meal_premium_happiness")]
    pub meal_premium_happiness: i32,
    #[serde(default = "default_meal_premium_stress")]
    pub meal_premium_stress: i32,
    #[serde(default = "default_meal_premium_stress_drift")]
    pub meal_premium_stress_drift: i32,
    #[serde(default = "default_meal_premium_mood")]
    pub meal_premium_mood: i32,
    /// How many belly hearts one weekly tick takes while each
    /// meal runs (slice 6.1): the tiers have distinct hunger
    /// profiles now. The free meal empties two hearts a week —
    /// from a full refill the belly runs dry mid-block, the
    /// happiness slips on the empty ticks, and the call
    /// pressure returns before the month ends; the paid tiers
    /// tick one heart a week and just carry the month (the
    /// premium's extra is its comforts, as before).
    #[serde(default = "default_meal_basic_decay")]
    pub meal_basic_decay: i32,
    #[serde(default = "default_meal_mid_decay")]
    pub meal_mid_decay: i32,
    #[serde(default = "default_meal_premium_decay")]
    pub meal_premium_decay: i32,
    /// Training on a low belly (slice 6.1): at or under this
    /// many hunger hearts, a training's gains scale by
    /// `hunger_gain_pct` in the gain stack — an empty stomach
    /// is a real cost, not just a call.
    #[serde(default = "default_hunger_low_line")]
    pub hunger_low_line: i32,
    #[serde(default = "default_hunger_gain_pct")]
    pub hunger_gain_pct: i32,
    /// Whether the hunger capability runs at all (slice 8).
    /// The shared part's default is ON: hunger is a complete
    /// system here for future games. A kit whose food design
    /// makes the belly redundant — creature_tamer, whose meal
    /// became a monthly choice — sets this false in its own
    /// balance data; then there is no decay, no low-belly gain
    /// step and no belly-driven happiness slip, and the monthly
    /// meal's training-efficiency row below carries the tiers.
    #[serde(default = "default_hunger_enabled")]
    pub hunger_enabled: bool,
    /// Training efficiency of the paid monthly meals (slice 8),
    /// in percent, read only while hunger is switched off: the
    /// mid meal sharpens the month a little, the feast more.
    #[serde(default = "default_meal_mid_gain_pct")]
    pub meal_mid_gain_pct: i32,
    #[serde(default = "default_meal_premium_gain_pct")]
    pub meal_premium_gain_pct: i32,
    /// The free play interaction (slice 5): what one pat grants
    /// (happiness hearts and loyalty) and how many pats a week
    /// allows. Playing never touches the mood — the axes stay
    /// distinct.
    #[serde(default = "default_play_happiness")]
    pub play_happiness: i32,
    #[serde(default = "default_play_loyalty")]
    pub play_loyalty: i32,
    #[serde(default = "default_play_per_week")]
    pub play_per_week: u32,
    /// Loyalty as a byproduct (slice 5): the sources that grow
    /// it now that playing is free — answering the week's call
    /// with a pat, a tournament win, a training's great success.
    /// (Event choices carry their own loyalty deltas as data.)
    #[serde(default = "default_loyalty_call_answer")]
    pub loyalty_call_answer: i32,
    #[serde(default = "default_loyalty_tourney_win")]
    pub loyalty_tourney_win: i32,
    #[serde(default = "default_loyalty_great")]
    pub loyalty_great: i32,
    /// Training failure (slice 5): the chance is zero while
    /// fatigue is under `fail_start`, then rises linearly to
    /// `fail_cap_pct` at fatigue 100. A failed training gains
    /// nothing and pays only `fail_fatigue_pct` of its fatigue
    /// cost.
    #[serde(default = "default_fail_start")]
    pub fail_start: i32,
    #[serde(default = "default_fail_cap_pct")]
    pub fail_cap_pct: u32,
    #[serde(default = "default_fail_fatigue_pct")]
    pub fail_fatigue_pct: i32,
    /// Mood (slice 5): the gain multiplier of each of the five
    /// steps, worst first, in percent. Applied to positive
    /// training gains after the tired/slack halving and before
    /// the great-success multiplier and the supporter bonus —
    /// the documented stacking order.
    #[serde(default = "default_mood_mult_pct")]
    pub mood_mult_pct: [i32; 5],
    /// Supporters (slice 5): the percent bonus on positive
    /// training gains when at least one supporter stands on the
    /// training (applied last in the stacking order), the bond
    /// one shared training adds per present supporter, and the
    /// bond at which a supporter's mini-event queues.
    #[serde(default = "default_supporter_gain_pct")]
    pub supporter_gain_pct: i32,
    #[serde(default = "default_bond_per_training")]
    pub bond_per_training: i32,
    #[serde(default = "default_bond_event_at")]
    pub bond_event_at: i32,
    /// Scenario targets (slice 5): the evaluation points one
    /// achieved target adds at graduation, the festival purse,
    /// and the festival foe's strength — the next rank's power
    /// row plus this extra (plus the S-defense extra at S).
    #[serde(default = "default_eval_target_points")]
    pub eval_target_points: i32,
    #[serde(default = "default_festival_prize")]
    pub festival_prize: i32,
    #[serde(default = "default_festival_power_extra")]
    pub festival_power_extra: i32,
    /// Skill points (slice 5): SP a training awards (a failed
    /// one awards none), the extra a great success adds, the SP
    /// a tournament win awards, and each skill's price, aligned
    /// with [`Skill::ALL`].
    #[serde(default = "default_sp_train")]
    pub sp_train: i32,
    #[serde(default = "default_sp_great_extra")]
    pub sp_great_extra: i32,
    #[serde(default = "default_sp_tourney_win")]
    pub sp_tourney_win: i32,
    #[serde(default = "default_skill_cost")]
    pub skill_cost: [i32; 7],
    /// Shop: one permanent stat point costs this much. The only cap
    /// on boosts is the stats' own 0..=99 range.
    pub stat_up_price: i32,
    pub stat_up_gain: i32,
    /// Graduation (slice 3): the graduate's best stat seeds the
    /// reincarnated partner — the same stat starts at
    /// best / divisor (floor). The heart passes separately: the
    /// newborn's rolled nature is averaged with the graduate's
    /// final nature (see [`Creature::reincarnate`]).
    #[serde(default = "default_inherit_stat_divisor")]
    pub inherit_stat_divisor: i32,
    /// Random events (slice 4): after a home action completes,
    /// the percent chance an event fires. Events never fire two
    /// weeks in a row and never on the cycle's closing week.
    #[serde(default = "default_event_chance_pct")]
    pub event_chance_pct: u32,
    /// れんぞくげき: percent chance of one extra hit, and its
    /// damage as a percent of the hit that triggered it.
    #[serde(default = "default_skill_double_pct")]
    pub skill_double_pct: u32,
    #[serde(default = "default_skill_double_mult_pct")]
    pub skill_double_mult_pct: i32,
    /// いやしの ひかり: once per battle, at or under this percent
    /// of max HP at turn start, heal this percent of max HP.
    #[serde(default = "default_skill_heal_line_pct")]
    pub skill_heal_line_pct: i32,
    #[serde(default = "default_skill_heal_pct")]
    pub skill_heal_pct: i32,
    /// こんしん まほう: casts deal this percent of normal damage
    /// and cost this much extra MP.
    #[serde(default = "default_skill_cast_mult_pct")]
    pub skill_cast_mult_pct: i32,
    #[serde(default = "default_skill_cast_extra_mp")]
    pub skill_cast_extra_mp: i32,
    /// カウンター: percent chance of returning a hit at this
    /// percent of the damage taken.
    #[serde(default = "default_skill_counter_pct")]
    pub skill_counter_pct: u32,
    #[serde(default = "default_skill_counter_mult_pct")]
    pub skill_counter_mult_pct: i32,
    /// さきがけ: one opening strike at this percent of a normal
    /// physical hit, before the side's first action.
    #[serde(default = "default_skill_first_mult_pct")]
    pub skill_first_mult_pct: i32,
    /// まもりの かまえ: damage taken is cut by this percent for
    /// the first this-many rounds.
    #[serde(default = "default_skill_guard_pct")]
    pub skill_guard_pct: i32,
    #[serde(default = "default_skill_guard_rounds")]
    pub skill_guard_rounds: u32,
    /// どくの きば: a physical hit has this percent chance to
    /// poison for this many of the victim's turn starts, each
    /// tick costing this percent of the victim's max HP.
    #[serde(default = "default_skill_poison_pct")]
    pub skill_poison_pct: u32,
    #[serde(default = "default_skill_poison_ticks")]
    pub skill_poison_ticks: u32,
    #[serde(default = "default_skill_poison_pct_hp")]
    pub skill_poison_pct_hp: i32,
    /// Generated foes from rank B up: the percent chance one
    /// carries a seeded skill.
    #[serde(default = "default_foe_skill_pct")]
    pub foe_skill_pct: u32,
    /// Active techniques (slice 8), aligned with
    /// [`Technique::ALL`]: damage percent of a normal strike,
    /// MP cost, and cooldown in the user's own actions.
    #[serde(default = "default_technique_damage_pct")]
    pub technique_damage_pct: [i32; 8],
    #[serde(default = "default_technique_mp_cost")]
    pub technique_mp_cost: [i32; 8],
    #[serde(default = "default_technique_cooldown")]
    pub technique_cooldown: [u32; 8],
    /// The drain technique returns this percent of the damage
    /// it dealt as HP.
    #[serde(default = "default_technique_drain_pct")]
    pub technique_drain_pct: i32,
    /// The healing wind is chosen at or under this percent of
    /// max HP and restores this percent of max HP.
    #[serde(default = "default_technique_heal_line_pct")]
    pub technique_heal_line_pct: i32,
    #[serde(default = "default_technique_heal_pct")]
    pub technique_heal_pct: i32,
    /// The battle cry empowers the next this-many damaging
    /// actions by this percent.
    #[serde(default = "default_technique_buff_pct")]
    pub technique_buff_pct: i32,
    #[serde(default = "default_technique_buff_actions")]
    pub technique_buff_actions: u32,
    /// The finisher reads the foe's remaining HP: at or under
    /// this percent it lands at the finisher percent instead
    /// of its row's base percent.
    #[serde(default = "default_technique_finisher_line_pct")]
    pub technique_finisher_line_pct: i32,
    #[serde(default = "default_technique_finisher_pct")]
    pub technique_finisher_pct: i32,
    /// Generated foes from rank B up: the percent chance one
    /// carries a seeded technique.
    #[serde(default = "default_foe_technique_pct")]
    pub foe_technique_pct: u32,
    /// A tournament win's percent chance to teach one technique
    /// the creature does not know yet (slice 8): camps are the
    /// main source; the arena is the lucky one.
    #[serde(default = "default_tourney_technique_chance_pct")]
    pub tourney_technique_chance_pct: u32,
    /// Training camp (slice 8): the fee for committing a whole
    /// 4-week block, the percent of normal gains each camp week
    /// on the focus pays, the fatigue and stress settled once
    /// on return, and the technique roll — its chance, and the
    /// chance the learned technique is the focus's favoured one.
    #[serde(default = "default_camp_fee")]
    pub camp_fee: i32,
    #[serde(default = "default_camp_gain_pct")]
    pub camp_gain_pct: i32,
    #[serde(default = "default_camp_fatigue")]
    pub camp_fatigue: i32,
    #[serde(default = "default_camp_stress")]
    pub camp_stress: i32,
    #[serde(default = "default_camp_learn_chance_pct")]
    pub camp_learn_chance_pct: u32,
    #[serde(default = "default_camp_focus_chance_pct")]
    pub camp_focus_chance_pct: u32,
    /// The next-goal line (slice 4) calls evolution close when
    /// the shortfall against the stage threshold is at most this.
    #[serde(default = "default_goal_evo_margin")]
    pub goal_evo_margin: i32,
    /// Graduation evaluation weights (slice 4): score = stat
    /// total + rank index * eval_rank_points + tournament wins *
    /// eval_win_points − care misses * eval_miss_penalty,
    /// floored at zero.
    #[serde(default = "default_eval_rank_points")]
    pub eval_rank_points: i32,
    #[serde(default = "default_eval_win_points")]
    pub eval_win_points: i32,
    #[serde(default = "default_eval_miss_penalty")]
    pub eval_miss_penalty: i32,
    /// Factor chips (slice 4): a stat chip earns three stars at
    /// or above this value, two at or above the lower band, else
    /// one.
    #[serde(default = "default_factor_star3_at")]
    pub factor_star3_at: i32,
    #[serde(default = "default_factor_star2_at")]
    pub factor_star2_at: i32,
    /// Title bands (slice 4): the evaluation score at or above
    /// which a graduate is a legend / a master / skilled; below
    /// the last, a young sprout. A heart at or past
    /// title_kind_nature in either direction lifts the tier one
    /// step.
    #[serde(default = "default_title_legend_at")]
    pub title_legend_at: i32,
    #[serde(default = "default_title_master_at")]
    pub title_master_at: i32,
    #[serde(default = "default_title_skilled_at")]
    pub title_skilled_at: i32,
    #[serde(default = "default_title_kind_nature")]
    pub title_kind_nature: i32,
}

fn default_great_chance_pct() -> u32 {
    12
}

fn default_great_mult() -> f32 {
    2.0
}

fn default_nature_base() -> [i32; 3] {
    [10, 0, -10]
}

fn default_nature_variance() -> i32 {
    30
}

fn default_nature_call_answer() -> i32 {
    2
}

fn default_nature_call_miss() -> i32 {
    -3
}

fn default_nature_great() -> i32 {
    2
}

fn default_nature_slack() -> i32 {
    -2
}

fn default_nature_great_tilt() -> i32 {
    6
}

fn default_nature_slack_max_pct() -> u32 {
    10
}

fn default_nature_trait_line() -> i32 {
    20
}

fn default_open_round_bump_pct() -> i32 {
    5
}

fn default_exam_semi_bump_pct() -> i32 {
    10
}

fn default_nature_pinch_hp_pct() -> i32 {
    30
}

fn default_nature_trait_mult_pct() -> i32 {
    150
}

fn default_inherit_stat_divisor() -> i32 {
    10
}

fn default_event_chance_pct() -> u32 {
    25
}

fn default_meal_mid_price() -> i32 {
    150
}

fn default_meal_premium_price() -> i32 {
    400
}

fn default_meal_refill() -> i32 {
    4
}

fn default_meal_mid_happiness() -> i32 {
    1
}

fn default_meal_mid_stress() -> i32 {
    -10
}

fn default_meal_mid_stress_drift() -> i32 {
    -2
}

fn default_meal_premium_happiness() -> i32 {
    2
}

fn default_meal_premium_stress() -> i32 {
    -25
}

fn default_meal_premium_stress_drift() -> i32 {
    -4
}

fn default_meal_premium_mood() -> i32 {
    1
}
fn default_meal_basic_decay() -> i32 {
    2
}
fn default_meal_mid_decay() -> i32 {
    1
}
fn default_meal_premium_decay() -> i32 {
    1
}
fn default_hunger_low_line() -> i32 {
    1
}
fn default_hunger_gain_pct() -> i32 {
    80
}
fn default_hunger_enabled() -> bool {
    true
}
fn default_meal_mid_gain_pct() -> i32 {
    105
}
fn default_meal_premium_gain_pct() -> i32 {
    110
}
fn default_technique_damage_pct() -> [i32; 8] {
    // Aligned with Technique::ALL: Heavy, Double, PowerCast,
    // Drain, BattleCry, Finisher, Swift, HealingWind. The
    // Double row is per strike (it strikes twice); BattleCry
    // and HealingWind deal no damage.
    [160, 70, 180, 110, 0, 130, 90, 0]
}
fn default_technique_mp_cost() -> [i32; 8] {
    [0, 0, 5, 0, 0, 0, 0, 0]
}
fn default_technique_cooldown() -> [u32; 8] {
    [3, 3, 3, 4, 4, 4, 2, 4]
}
fn default_technique_drain_pct() -> i32 {
    50
}
fn default_technique_heal_line_pct() -> i32 {
    50
}
fn default_technique_heal_pct() -> i32 {
    25
}
fn default_technique_buff_pct() -> i32 {
    30
}
fn default_technique_buff_actions() -> u32 {
    2
}
fn default_technique_finisher_line_pct() -> i32 {
    40
}
fn default_technique_finisher_pct() -> i32 {
    220
}
fn default_foe_technique_pct() -> u32 {
    50
}
fn default_tourney_technique_chance_pct() -> u32 {
    15
}
fn default_camp_fee() -> i32 {
    600
}
fn default_camp_gain_pct() -> i32 {
    150
}
fn default_camp_fatigue() -> i32 {
    45
}
fn default_camp_stress() -> i32 {
    10
}
fn default_camp_learn_chance_pct() -> u32 {
    65
}
fn default_camp_focus_chance_pct() -> u32 {
    60
}

fn default_play_happiness() -> i32 {
    1
}

fn default_play_loyalty() -> i32 {
    2
}

fn default_play_per_week() -> u32 {
    3
}

fn default_loyalty_call_answer() -> i32 {
    2
}

fn default_loyalty_tourney_win() -> i32 {
    4
}

fn default_loyalty_great() -> i32 {
    2
}

fn default_fail_start() -> i32 {
    40
}

fn default_fail_cap_pct() -> u32 {
    50
}

fn default_fail_fatigue_pct() -> i32 {
    50
}

fn default_mood_mult_pct() -> [i32; 5] {
    [80, 90, 100, 110, 120]
}

fn default_supporter_gain_pct() -> i32 {
    50
}

fn default_bond_per_training() -> i32 {
    3
}

fn default_bond_event_at() -> i32 {
    10
}

fn default_eval_target_points() -> i32 {
    20
}

fn default_festival_prize() -> i32 {
    1500
}

fn default_festival_power_extra() -> i32 {
    30
}

fn default_sp_train() -> i32 {
    10
}

fn default_sp_great_extra() -> i32 {
    10
}

fn default_sp_tourney_win() -> i32 {
    30
}

fn default_skill_cost() -> [i32; 7] {
    // Aligned with Skill::ALL: Renzoku, Iyashi, Konshin,
    // Sakigake, Mamori, Counter, Dokukiba.
    [80, 100, 120, 60, 80, 100, 120]
}

fn default_skill_double_pct() -> u32 {
    25
}

fn default_skill_double_mult_pct() -> i32 {
    50
}

fn default_skill_heal_line_pct() -> i32 {
    30
}

fn default_skill_heal_pct() -> i32 {
    25
}

fn default_skill_cast_mult_pct() -> i32 {
    150
}

fn default_skill_cast_extra_mp() -> i32 {
    2
}

fn default_skill_counter_pct() -> u32 {
    30
}

fn default_skill_counter_mult_pct() -> i32 {
    50
}

fn default_skill_first_mult_pct() -> i32 {
    60
}

fn default_skill_guard_pct() -> i32 {
    30
}

fn default_skill_guard_rounds() -> u32 {
    2
}

fn default_skill_poison_pct() -> u32 {
    25
}

fn default_skill_poison_ticks() -> u32 {
    3
}

fn default_skill_poison_pct_hp() -> i32 {
    6
}

fn default_foe_skill_pct() -> u32 {
    40
}

fn default_goal_evo_margin() -> i32 {
    15
}

fn default_eval_rank_points() -> i32 {
    25
}

fn default_eval_win_points() -> i32 {
    15
}

fn default_eval_miss_penalty() -> i32 {
    5
}

fn default_factor_star3_at() -> i32 {
    50
}

fn default_factor_star2_at() -> i32 {
    30
}

fn default_title_legend_at() -> i32 {
    260
}

fn default_title_master_at() -> i32 {
    190
}

fn default_title_skilled_at() -> i32 {
    120
}

fn default_title_kind_nature() -> i32 {
    60
}

impl Default for Balance {
    fn default() -> Self {
        let row =
            |gain: Stats, fatigue: i32, stress: i32, loyalty: i32, hunger: i32, happiness: i32| {
                Row {
                    gain,
                    fatigue,
                    stress,
                    loyalty,
                    hunger,
                    happiness,
                }
            };
        Self {
            start_stats: Stats {
                hp: 14,
                mp: 10,
                atk: 8,
                def: 8,
                spc: 8,
            },
            start_care: Care::default(),
            marathon: row(
                Stats {
                    hp: 3,
                    ..Stats::default()
                },
                12,
                2,
                1,
                0,
                0,
            ),
            meditate: row(
                Stats {
                    mp: 3,
                    ..Stats::default()
                },
                4,
                -10,
                0,
                0,
                0,
            ),
            sparring: row(
                Stats {
                    atk: 2,
                    def: 2,
                    ..Stats::default()
                },
                16,
                6,
                1,
                0,
                0,
            ),
            magic: row(
                Stats {
                    spc: 3,
                    ..Stats::default()
                },
                12,
                4,
                0,
                0,
                0,
            ),
            rest: row(Stats::default(), -60, -40, 0, 0, 0),
            tired_line: 70,
            collapse_line: 100,
            stress_line: 60,
            evo_young_week: 8,
            evo_young_total: 60,
            evo_adult_week: 24,
            evo_adult_total: 95,
            great_chance_pct: default_great_chance_pct(),
            great_mult: default_great_mult(),
            nature_base: default_nature_base(),
            nature_variance: default_nature_variance(),
            nature_call_answer: default_nature_call_answer(),
            nature_call_miss: default_nature_call_miss(),
            nature_great: default_nature_great(),
            nature_slack: default_nature_slack(),
            nature_great_tilt: default_nature_great_tilt(),
            nature_slack_max_pct: default_nature_slack_max_pct(),
            nature_trait_line: default_nature_trait_line(),
            nature_pinch_hp_pct: default_nature_pinch_hp_pct(),
            nature_trait_mult_pct: default_nature_trait_mult_pct(),
            start_money: 300,
            tourney_fatigue: 20,
            tourney_win_stress: -30,
            official_prize: [500, 900, 1400, 2000],
            open_prize: [300, 500, 800, 1200],
            open_consolation: 50,
            rank_power: [50, 75, 105, 140],
            official_extra: 20,
            open_round_bump_pct: default_open_round_bump_pct(),
            exam_semi_bump_pct: default_exam_semi_bump_pct(),
            battle_round_cap: 12,
            magic_mp_cost: 3,
            cheer_max: 3,
            cheer_heal_pct: 15,
            tactics_loyalty_line: 40,
            meal_mid_price: default_meal_mid_price(),
            meal_premium_price: default_meal_premium_price(),
            meal_refill: default_meal_refill(),
            meal_mid_happiness: default_meal_mid_happiness(),
            meal_mid_stress: default_meal_mid_stress(),
            meal_mid_stress_drift: default_meal_mid_stress_drift(),
            meal_premium_happiness: default_meal_premium_happiness(),
            meal_premium_stress: default_meal_premium_stress(),
            meal_premium_stress_drift: default_meal_premium_stress_drift(),
            meal_premium_mood: default_meal_premium_mood(),
            meal_basic_decay: default_meal_basic_decay(),
            meal_mid_decay: default_meal_mid_decay(),
            meal_premium_decay: default_meal_premium_decay(),
            hunger_low_line: default_hunger_low_line(),
            hunger_gain_pct: default_hunger_gain_pct(),
            hunger_enabled: default_hunger_enabled(),
            meal_mid_gain_pct: default_meal_mid_gain_pct(),
            meal_premium_gain_pct: default_meal_premium_gain_pct(),
            play_happiness: default_play_happiness(),
            play_loyalty: default_play_loyalty(),
            play_per_week: default_play_per_week(),
            loyalty_call_answer: default_loyalty_call_answer(),
            loyalty_tourney_win: default_loyalty_tourney_win(),
            loyalty_great: default_loyalty_great(),
            fail_start: default_fail_start(),
            fail_cap_pct: default_fail_cap_pct(),
            fail_fatigue_pct: default_fail_fatigue_pct(),
            mood_mult_pct: default_mood_mult_pct(),
            supporter_gain_pct: default_supporter_gain_pct(),
            bond_per_training: default_bond_per_training(),
            bond_event_at: default_bond_event_at(),
            eval_target_points: default_eval_target_points(),
            festival_prize: default_festival_prize(),
            festival_power_extra: default_festival_power_extra(),
            sp_train: default_sp_train(),
            sp_great_extra: default_sp_great_extra(),
            sp_tourney_win: default_sp_tourney_win(),
            skill_cost: default_skill_cost(),
            stat_up_price: 600,
            stat_up_gain: 1,
            inherit_stat_divisor: default_inherit_stat_divisor(),
            event_chance_pct: default_event_chance_pct(),
            skill_double_pct: default_skill_double_pct(),
            skill_double_mult_pct: default_skill_double_mult_pct(),
            skill_heal_line_pct: default_skill_heal_line_pct(),
            skill_heal_pct: default_skill_heal_pct(),
            skill_cast_mult_pct: default_skill_cast_mult_pct(),
            skill_cast_extra_mp: default_skill_cast_extra_mp(),
            skill_counter_pct: default_skill_counter_pct(),
            skill_counter_mult_pct: default_skill_counter_mult_pct(),
            skill_first_mult_pct: default_skill_first_mult_pct(),
            skill_guard_pct: default_skill_guard_pct(),
            skill_guard_rounds: default_skill_guard_rounds(),
            skill_poison_pct: default_skill_poison_pct(),
            skill_poison_ticks: default_skill_poison_ticks(),
            skill_poison_pct_hp: default_skill_poison_pct_hp(),
            foe_skill_pct: default_foe_skill_pct(),
            technique_damage_pct: default_technique_damage_pct(),
            technique_mp_cost: default_technique_mp_cost(),
            technique_cooldown: default_technique_cooldown(),
            technique_drain_pct: default_technique_drain_pct(),
            technique_heal_line_pct: default_technique_heal_line_pct(),
            technique_heal_pct: default_technique_heal_pct(),
            technique_buff_pct: default_technique_buff_pct(),
            technique_buff_actions: default_technique_buff_actions(),
            technique_finisher_line_pct: default_technique_finisher_line_pct(),
            technique_finisher_pct: default_technique_finisher_pct(),
            foe_technique_pct: default_foe_technique_pct(),
            tourney_technique_chance_pct: default_tourney_technique_chance_pct(),
            camp_fee: default_camp_fee(),
            camp_gain_pct: default_camp_gain_pct(),
            camp_fatigue: default_camp_fatigue(),
            camp_stress: default_camp_stress(),
            camp_learn_chance_pct: default_camp_learn_chance_pct(),
            camp_focus_chance_pct: default_camp_focus_chance_pct(),
            goal_evo_margin: default_goal_evo_margin(),
            eval_rank_points: default_eval_rank_points(),
            eval_win_points: default_eval_win_points(),
            eval_miss_penalty: default_eval_miss_penalty(),
            factor_star3_at: default_factor_star3_at(),
            factor_star2_at: default_factor_star2_at(),
            title_legend_at: default_title_legend_at(),
            title_master_at: default_title_master_at(),
            title_skilled_at: default_title_skilled_at(),
            title_kind_nature: default_title_kind_nature(),
        }
    }
}

impl Balance {
    pub fn row(&self, action: Action) -> &Row {
        match action {
            Action::Marathon => &self.marathon,
            Action::Meditate => &self.meditate,
            Action::Sparring => &self.sparring,
            Action::Magic => &self.magic,
            Action::Rest => &self.rest,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        for (name, v, lo, hi) in [
            ("tired_line", self.tired_line, 1, 100),
            ("collapse_line", self.collapse_line, 1, 100),
            ("stress_line", self.stress_line, 1, 100),
            ("evo_young_total", self.evo_young_total, 0, 495),
            ("evo_adult_total", self.evo_adult_total, 0, 495),
        ] {
            if !(lo..=hi).contains(&v) {
                return Err(format!("raising: {name} must be {lo}..={hi}, got {v}"));
            }
        }
        if self.evo_young_week == 0 || self.evo_adult_week <= self.evo_young_week {
            return Err("raising: evolution weeks must satisfy 0 < young < adult".into());
        }
        if self.great_chance_pct > 100 {
            return Err(format!(
                "raising: great_chance_pct must be 0..=100, got {}",
                self.great_chance_pct
            ));
        }
        if !(1.0..=5.0).contains(&self.great_mult) {
            return Err(format!(
                "raising: great_mult must be 1.0..=5.0, got {}",
                self.great_mult
            ));
        }
        for (name, v) in [
            ("nature_base[0]", self.nature_base[0]),
            ("nature_base[1]", self.nature_base[1]),
            ("nature_base[2]", self.nature_base[2]),
            ("nature_call_answer", self.nature_call_answer),
            ("nature_call_miss", self.nature_call_miss),
            ("nature_great", self.nature_great),
            ("nature_slack", self.nature_slack),
        ] {
            if !(-100..=100).contains(&v) {
                return Err(format!("raising: {name} must be -100..=100, got {v}"));
            }
        }
        if !(0..=100).contains(&self.nature_variance) {
            return Err(format!(
                "raising: nature_variance must be 0..=100, got {}",
                self.nature_variance
            ));
        }
        if !(0..=50).contains(&self.nature_great_tilt) {
            return Err(format!(
                "raising: nature_great_tilt must be 0..=50, got {}",
                self.nature_great_tilt
            ));
        }
        if self.nature_slack_max_pct > 100 {
            return Err(format!(
                "raising: nature_slack_max_pct must be 0..=100, got {}",
                self.nature_slack_max_pct
            ));
        }
        if !(0..=100).contains(&self.nature_trait_line) {
            return Err(format!(
                "raising: nature_trait_line must be 0..=100, got {}",
                self.nature_trait_line
            ));
        }
        if !(1..=100).contains(&self.nature_pinch_hp_pct) {
            return Err(format!(
                "raising: nature_pinch_hp_pct must be 1..=100, got {}",
                self.nature_pinch_hp_pct
            ));
        }
        if !(100..=400).contains(&self.nature_trait_mult_pct) {
            return Err(format!(
                "raising: nature_trait_mult_pct must be 100..=400, got {}",
                self.nature_trait_mult_pct
            ));
        }
        if !(0..=100_000).contains(&self.start_money) {
            return Err(format!(
                "raising: start_money must be 0..=100000, got {}",
                self.start_money
            ));
        }
        for (name, v) in [
            ("tourney_fatigue", self.tourney_fatigue),
            ("official_extra", self.official_extra),
            ("open_consolation", self.open_consolation),
            ("meal_mid_price", self.meal_mid_price),
            ("meal_premium_price", self.meal_premium_price),
            ("festival_prize", self.festival_prize),
            ("stat_up_price", self.stat_up_price),
        ] {
            if !(0..=100_000).contains(&v) {
                return Err(format!("raising: {name} must be 0..=100000, got {v}"));
            }
        }
        for (name, v) in [
            ("meal_refill", self.meal_refill),
            ("meal_mid_happiness", self.meal_mid_happiness),
            ("meal_premium_happiness", self.meal_premium_happiness),
            ("play_happiness", self.play_happiness),
            ("meal_basic_decay", self.meal_basic_decay),
            ("meal_mid_decay", self.meal_mid_decay),
            ("meal_premium_decay", self.meal_premium_decay),
            ("hunger_low_line", self.hunger_low_line),
        ] {
            if !(0..=4).contains(&v) {
                return Err(format!("raising: {name} must be 0..=4, got {v}"));
            }
        }
        if !(0..=100).contains(&self.hunger_gain_pct) {
            return Err(format!(
                "raising: hunger_gain_pct must be 0..=100, got {}",
                self.hunger_gain_pct
            ));
        }
        for (name, v) in [
            ("meal_mid_stress", self.meal_mid_stress),
            ("meal_mid_stress_drift", self.meal_mid_stress_drift),
            ("meal_premium_stress", self.meal_premium_stress),
            ("meal_premium_stress_drift", self.meal_premium_stress_drift),
        ] {
            if !(-100..=0).contains(&v) {
                return Err(format!("raising: {name} must be -100..=0, got {v}"));
            }
        }
        if !(0..=5).contains(&self.meal_premium_mood) {
            return Err(format!(
                "raising: meal_premium_mood must be 0..=5, got {}",
                self.meal_premium_mood
            ));
        }
        for (name, v) in [
            ("play_loyalty", self.play_loyalty),
            ("loyalty_call_answer", self.loyalty_call_answer),
            ("loyalty_tourney_win", self.loyalty_tourney_win),
            ("loyalty_great", self.loyalty_great),
            ("bond_per_training", self.bond_per_training),
            ("bond_event_at", self.bond_event_at),
        ] {
            if !(0..=100).contains(&v) {
                return Err(format!("raising: {name} must be 0..=100, got {v}"));
            }
        }
        if self.play_per_week > 10 {
            return Err(format!(
                "raising: play_per_week must be 0..=10, got {}",
                self.play_per_week
            ));
        }
        if !(0..=100).contains(&self.fail_start) {
            return Err(format!(
                "raising: fail_start must be 0..=100, got {}",
                self.fail_start
            ));
        }
        if self.fail_cap_pct > 100 {
            return Err(format!(
                "raising: fail_cap_pct must be 0..=100, got {}",
                self.fail_cap_pct
            ));
        }
        if !(0..=100).contains(&self.fail_fatigue_pct) {
            return Err(format!(
                "raising: fail_fatigue_pct must be 0..=100, got {}",
                self.fail_fatigue_pct
            ));
        }
        if self.mood_mult_pct.iter().any(|v| !(10..=300).contains(v)) {
            return Err("raising: mood_mult_pct entries must be 10..=300".into());
        }
        if !(0..=400).contains(&self.supporter_gain_pct) {
            return Err(format!(
                "raising: supporter_gain_pct must be 0..=400, got {}",
                self.supporter_gain_pct
            ));
        }
        for (name, v) in [
            ("eval_target_points", self.eval_target_points),
            ("festival_power_extra", self.festival_power_extra),
            ("sp_train", self.sp_train),
            ("sp_great_extra", self.sp_great_extra),
            ("sp_tourney_win", self.sp_tourney_win),
        ] {
            if !(0..=1000).contains(&v) {
                return Err(format!("raising: {name} must be 0..=1000, got {v}"));
            }
        }
        if self.skill_cost.iter().any(|v| !(0..=100_000).contains(v)) {
            return Err("raising: skill_cost entries must be 0..=100000".into());
        }
        if !(-100..=0).contains(&self.tourney_win_stress) {
            return Err(format!(
                "raising: tourney_win_stress must be -100..=0, got {}",
                self.tourney_win_stress
            ));
        }
        for (name, row) in [
            ("official_prize", self.official_prize),
            ("open_prize", self.open_prize),
            ("rank_power", self.rank_power),
        ] {
            if row.iter().any(|v| !(0..=100_000).contains(v)) {
                return Err(format!("raising: {name} entries must be 0..=100000"));
            }
        }
        if self.rank_power.windows(2).any(|w| w[1] <= w[0]) {
            return Err("raising: rank_power must strictly increase C < B < A < S".into());
        }
        for (name, v) in [
            ("open_round_bump_pct", self.open_round_bump_pct),
            ("exam_semi_bump_pct", self.exam_semi_bump_pct),
        ] {
            if !(0..=100).contains(&v) {
                return Err(format!("raising: {name} must be 0..=100, got {v}"));
            }
        }
        if !(1..=60).contains(&self.battle_round_cap) {
            return Err(format!(
                "raising: battle_round_cap must be 1..=60, got {}",
                self.battle_round_cap
            ));
        }
        if !(0..=99).contains(&self.magic_mp_cost) {
            return Err(format!(
                "raising: magic_mp_cost must be 0..=99, got {}",
                self.magic_mp_cost
            ));
        }
        if self.cheer_max > 10 || !(1..=100).contains(&self.cheer_heal_pct) {
            return Err("raising: cheer_max must be 0..=10 and cheer_heal_pct 1..=100".into());
        }
        if !(0..=100).contains(&self.tactics_loyalty_line) {
            return Err(format!(
                "raising: tactics_loyalty_line must be 0..=100, got {}",
                self.tactics_loyalty_line
            ));
        }
        if !(1..=10).contains(&self.stat_up_gain) {
            return Err(format!(
                "raising: stat_up_gain must be 1..=10, got {}",
                self.stat_up_gain
            ));
        }
        if !(1..=100).contains(&self.inherit_stat_divisor) {
            return Err(format!(
                "raising: inherit_stat_divisor must be 1..=100, got {}",
                self.inherit_stat_divisor
            ));
        }
        for (name, v) in [
            ("event_chance_pct", self.event_chance_pct),
            ("skill_double_pct", self.skill_double_pct),
            ("skill_counter_pct", self.skill_counter_pct),
            ("skill_poison_pct", self.skill_poison_pct),
            ("foe_skill_pct", self.foe_skill_pct),
        ] {
            if v > 100 {
                return Err(format!("raising: {name} must be 0..=100, got {v}"));
            }
        }
        for (name, v, lo, hi) in [
            ("skill_double_mult_pct", self.skill_double_mult_pct, 0, 200),
            ("skill_heal_line_pct", self.skill_heal_line_pct, 1, 100),
            ("skill_heal_pct", self.skill_heal_pct, 1, 100),
            ("skill_cast_mult_pct", self.skill_cast_mult_pct, 100, 400),
            ("skill_cast_extra_mp", self.skill_cast_extra_mp, 0, 99),
            (
                "skill_counter_mult_pct",
                self.skill_counter_mult_pct,
                0,
                200,
            ),
            ("skill_first_mult_pct", self.skill_first_mult_pct, 0, 200),
            ("skill_guard_pct", self.skill_guard_pct, 0, 90),
            ("skill_poison_pct_hp", self.skill_poison_pct_hp, 1, 50),
            ("goal_evo_margin", self.goal_evo_margin, 0, 495),
            ("eval_rank_points", self.eval_rank_points, 0, 1000),
            ("eval_win_points", self.eval_win_points, 0, 1000),
            ("eval_miss_penalty", self.eval_miss_penalty, 0, 1000),
            ("title_kind_nature", self.title_kind_nature, 0, 100),
        ] {
            if !(lo..=hi).contains(&v) {
                return Err(format!("raising: {name} must be {lo}..={hi}, got {v}"));
            }
        }
        if self.skill_guard_rounds > 12 || self.skill_poison_ticks > 10 {
            return Err(
                "raising: skill_guard_rounds must be 0..=12 and skill_poison_ticks 0..=10".into(),
            );
        }
        for (name, v) in [
            ("meal_mid_gain_pct", self.meal_mid_gain_pct),
            ("meal_premium_gain_pct", self.meal_premium_gain_pct),
            ("technique_drain_pct", self.technique_drain_pct),
            ("technique_heal_line_pct", self.technique_heal_line_pct),
            ("technique_heal_pct", self.technique_heal_pct),
            ("technique_buff_pct", self.technique_buff_pct),
            (
                "technique_finisher_line_pct",
                self.technique_finisher_line_pct,
            ),
            ("technique_finisher_pct", self.technique_finisher_pct),
            ("camp_gain_pct", self.camp_gain_pct),
            ("camp_fatigue", self.camp_fatigue),
            ("camp_stress", self.camp_stress),
        ] {
            if !(0..=400).contains(&v) {
                return Err(format!("raising: {name} must be 0..=400, got {v}"));
            }
        }
        if self
            .technique_damage_pct
            .iter()
            .any(|v| !(0..=400).contains(v))
        {
            return Err("raising: technique_damage_pct entries must be 0..=400".into());
        }
        if self.technique_mp_cost.iter().any(|v| !(0..=99).contains(v)) {
            return Err("raising: technique_mp_cost entries must be 0..=99".into());
        }
        if self.technique_cooldown.iter().any(|v| *v > 12) {
            return Err("raising: technique_cooldown entries must be 0..=12".into());
        }
        if self.technique_buff_actions > 10 {
            return Err("raising: technique_buff_actions must be 0..=10".into());
        }
        for (name, v) in [
            ("foe_technique_pct", self.foe_technique_pct),
            (
                "tourney_technique_chance_pct",
                self.tourney_technique_chance_pct,
            ),
            ("camp_learn_chance_pct", self.camp_learn_chance_pct),
            ("camp_focus_chance_pct", self.camp_focus_chance_pct),
        ] {
            if v > 100 {
                return Err(format!("raising: {name} must be 0..=100, got {v}"));
            }
        }
        if !(0..=100_000).contains(&self.camp_fee) {
            return Err(format!(
                "raising: camp_fee must be 0..=100000, got {}",
                self.camp_fee
            ));
        }
        if !(1..=99).contains(&self.factor_star2_at)
            || !(self.factor_star2_at..=99).contains(&self.factor_star3_at)
        {
            return Err("raising: factor star bands must satisfy 1 <= star2 <= star3 <= 99".into());
        }
        if !(0..=10_000).contains(&self.title_skilled_at)
            || !(self.title_skilled_at..=10_000).contains(&self.title_master_at)
            || !(self.title_master_at..=10_000).contains(&self.title_legend_at)
        {
            return Err(
                "raising: title bands must satisfy 0 <= skilled <= master <= legend <= 10000"
                    .into(),
            );
        }
        Ok(())
    }
}

/// The five displayed bands of the nature axis (the MF2 shape):
/// the raw number itself is never shown, only which band it is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NatureBand {
    /// +60..=+100 （げきヨイ）.
    Best,
    /// +20..=+59 （ヨイ）.
    Good,
    /// −19..=+19 （ふつう）.
    Neutral,
    /// −59..=−20 （ワル）.
    Bad,
    /// −100..=−60 （げきワル）.
    Worst,
}

/// Which band a nature value falls in. The boundaries are the MF2
/// analysis thresholds: ±20 opens the battle traits, ±60 is the
/// extreme band.
pub fn nature_band(nature: i32) -> NatureBand {
    let n = nature.clamp(-100, 100);
    if n >= 60 {
        NatureBand::Best
    } else if n >= 20 {
        NatureBand::Good
    } else if n >= -19 {
        NatureBand::Neutral
    } else if n >= -59 {
        NatureBand::Bad
    } else {
        NatureBand::Worst
    }
}

/// The great-success chance for a training at this nature, in
/// percent: the table's chance tilted linearly by the nature
/// (±tilt points at ∓/±100). The tilt can shrink the chance but
/// never erase it (floor 1%) — except that a table chance of 0
/// stays an off-switch, as the slice-1.1 tests pin.
pub fn great_chance_for(nature: i32, b: &Balance) -> u32 {
    let base = b.great_chance_pct as i32;
    if base <= 0 {
        return 0;
    }
    let tilt = nature.clamp(-100, 100) * b.nature_great_tilt / 100;
    (base + tilt).clamp(1, 100) as u32
}

/// The slack （ズル） chance for a training at this nature, in
/// percent: zero at nature >= 0, scaling linearly to the table's
/// max at nature −100.
pub fn slack_chance_for(nature: i32, b: &Balance) -> u32 {
    if nature >= 0 {
        return 0;
    }
    ((-nature) * b.nature_slack_max_pct as i32 / 100) as u32
}

/// The training failure chance (slice 5) at this fatigue, in
/// percent — the number the training button prints. Zero while
/// fatigue is under the table's start line, then linear to the
/// cap at fatigue 100. A pure function of the fatigue the week
/// starts with, so the button and the roll always agree.
pub fn failure_chance(fatigue: i32, b: &Balance) -> u32 {
    let f = fatigue.clamp(0, 100);
    if f < b.fail_start || b.fail_start >= 100 {
        return 0;
    }
    let span = (100 - b.fail_start).max(1);
    ((f - b.fail_start) * b.fail_cap_pct as i32 / span).clamp(0, 100) as u32
}

/// The mood multiplier (slice 5) for a mood step, as a float:
/// the table's percent for the step (the steps are 0..=4, worst
/// to best; out-of-range values clamp to the ends).
pub fn mood_mult(mood: i32, b: &Balance) -> f32 {
    b.mood_mult_pct[mood.clamp(0, 4) as usize] as f32 / 100.0
}

/// Stored in [`Creature::nature`] when a save predates slice 2.5:
/// the field is absent, so the born value is re-derived from the
/// creature's name (see [`Creature::settle_nature`]). Never a real
/// nature value — the axis is −100..=+100.
pub const NATURE_UNSET: i32 = i32::MIN;

fn default_nature() -> i32 {
    NATURE_UNSET
}

/// Why a training camp was refused. A refused camp changes
/// nothing: the fee never leaves the purse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CampError {
    InsufficientFunds,
    /// A camp commits a whole 4-week block, so it starts only
    /// on a block boundary.
    NotBlockStart,
    /// The camp would run past the raising cycle's end. A camp
    /// ending exactly on the graduation week is allowed.
    CrossesGraduation,
    /// A camp is already running.
    AlreadyAtCamp,
    /// Rest is not a camp focus.
    NotTraining,
}

/// A running training camp (slice 8): the committed 4-week
/// block's state, ridden on the creature so a reload mid-stay
/// resumes the stay. Fatigue and stress are NOT paid week by
/// week at camp; they settle once on return from the values
/// captured here.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CampState {
    pub focus: Action,
    pub weeks_done: u32,
    pub start_fatigue: i32,
    pub start_stress: i32,
    pub gains: Stats,
    pub sp_gained: i32,
    pub evolved: Option<Stage>,
    pub event_done: bool,
    pub learned: Option<Technique>,
}

/// What finishing a camp settled (slice 8): the block's gains,
/// the technique learned if the roll landed, and the care
/// values the return put on the creature.
#[derive(Clone, Debug, PartialEq)]
pub struct CampReport {
    pub focus: Action,
    pub gains: Stats,
    pub sp_gained: i32,
    pub evolved: Option<Stage>,
    pub learned: Option<Technique>,
    pub fatigue: i32,
    pub stress: i32,
}

/// One creature being raised. Serializable: this is the kit's save.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Creature {
    pub name: String,
    pub stats: Stats,
    pub care: Care,
    pub stage: Stage,
    /// Weeks completed (0 at the meeting). The current week on screen
    /// is `week + 1`.
    pub week: u32,
    /// The call pending for the current week, if any.
    pub call: Option<Call>,
    /// Cumulative training gains per stat (the tendency record the
    /// later evolution branches read).
    pub trained: Stats,
    /// Stat gains since the last 4-week summary.
    pub block_gains: Stats,
    /// The creature's own dice (great-success rolls). A slice-1 save
    /// has no dice yet and falls back to a fixed seed.
    #[serde(default = "default_rng")]
    pub rng: Rng,
    /// Personality (slice 2.5): the hidden nature axis,
    /// −100..=+100 — good-leaning at the top, bad-leaning at the
    /// bottom. Born from the table's stage base plus a name-dice
    /// variance roll, then drifted by the daily responses. Only
    /// its five-band label is ever shown. A pre-slice-2.5 save has
    /// no field and stores [`NATURE_UNSET`] until settled. The
    /// value rides on the creature so the graduation slice can
    /// inherit part of it into the next generation.
    #[serde(default = "default_nature")]
    pub nature: i32,
    /// Prize money on hand, in G. A pre-slice-2 save starts at the
    /// shipped starting purse.
    #[serde(default = "default_money")]
    pub money: i32,
    /// The arena rank (C at birth). A pre-slice-2 save starts at C.
    #[serde(default)]
    pub rank: Rank,
    /// Tournament record: entries and wins, kept for the result
    /// panel and later slices.
    #[serde(default)]
    pub tourney_entries: u32,
    #[serde(default)]
    pub tourney_wins: u32,
    /// Which generation of the line this creature is (slice 3):
    /// 1 for the first partner, +1 at every reincarnation. A
    /// pre-slice-3 save is the first generation.
    #[serde(default = "default_generation")]
    pub generation: u32,
    /// The graduated partners of the earlier generations, oldest
    /// first. The record rides on the creature so the whole
    /// lineage stays inside the one save payload; a reincarnation
    /// copies it forward and appends its own graduate.
    #[serde(default)]
    pub graduates: Vec<Graduate>,
    /// Battle skills learned so far (slice 4), in the order
    /// learned. Earned, never inherited: a reincarnation starts
    /// with an empty list. A pre-slice-4 save knows none.
    #[serde(default)]
    pub skills: Vec<Skill>,
    /// Active battle techniques learned so far (slice 8), in
    /// the order learned. Earned, never inherited, exactly like
    /// skills: a reincarnation starts with an empty list. A
    /// pre-slice-8 save knows none.
    #[serde(default)]
    pub techniques: Vec<Technique>,
    /// The running training camp (slice 8), while the creature
    /// is away on one. A pre-slice-8 save is not at camp.
    #[serde(default)]
    pub camp: Option<CampState>,
    /// The pending camp event's index into the camp event pool
    /// (slice 8), while one waits mid-stay for the tamer's
    /// choice. Separate from the random-event slot: the pools
    /// are different tables.
    #[serde(default)]
    pub pending_camp_event: Option<usize>,
    /// The pending random event's index into the event pool,
    /// while one waits for the tamer's choice (slice 4). The
    /// pending event rides on the creature so a reload mid-event
    /// restores its panel; the choice itself consumes no dice.
    #[serde(default)]
    pub pending_event: Option<usize>,
    /// The week the last random event fired (slice 4): events
    /// never fire two weeks in a row.
    #[serde(default)]
    pub last_event_week: u32,
    /// This month's meal (slice 5), chosen at the last block
    /// boundary. A pre-slice-5 save runs the basic meal.
    #[serde(default)]
    pub meal: Meal,
    /// A meal choice is waiting (slice 5): set at birth and at
    /// every block boundary, cleared by the choice. A
    /// pre-slice-5 save owes no choice mid-generation.
    #[serde(default)]
    pub pending_meal: bool,
    /// Free pats given this week (slice 5), against the table's
    /// per-week cap; reset by the weekly tick.
    #[serde(default)]
    pub plays_this_week: u32,
    /// The week's call was answered by a pat (slice 5). The
    /// week action reads and the weekly tick clears it.
    #[serde(default)]
    pub call_answered: bool,
    /// Mood (slice 5): the five-step やる気 axis, 0..=4, born at
    /// the middle step. A pre-slice-5 save starts at the middle
    /// too (the serde default).
    #[serde(default = "default_mood")]
    pub mood: i32,
    /// Skill points (slice 5): earned by training and winning,
    /// spent in the skill panel. A pre-slice-5 save has none —
    /// and keeps whatever skills it already learned.
    #[serde(default)]
    pub sp: i32,
    /// The supporters' bonds (slice 5), aligned with the
    /// supporter table the kit passes in; grown by
    /// [`Creature::settle_supporters`]. Bonds are per
    /// generation: the villagers are the same people, but each
    /// new partner makes its own friendships.
    #[serde(default)]
    pub bonds: Vec<i32>,
    /// Whose bond mini-event has already fired (slice 5),
    /// aligned with `bonds`: each fires exactly once.
    #[serde(default)]
    pub bond_fired: Vec<bool>,
    /// The supporter whose bond event waits for the tamer's
    /// choice (slice 5), queued like a random event.
    #[serde(default)]
    pub pending_bond: Option<usize>,
    /// The scenario targets' states (slice 5), aligned with the
    /// target schedule the kit passes in; grown by
    /// [`Creature::settle_targets`].
    #[serde(default)]
    pub targets: Vec<TargetState>,
    /// Scenario targets achieved so far (slice 5): the count
    /// the graduation record keeps (the states above are the
    /// display; this is the number the evaluation reads, so the
    /// record never depends on the schedule's later edits).
    #[serde(default)]
    pub targets_hit: u32,
}

fn default_mood() -> i32 {
    2
}

fn default_money() -> i32 {
    300
}

fn default_generation() -> u32 {
    1
}

/// One graduated partner, recorded for good (slice 3). When a
/// raising cycle closes, the partner returns to the great tree —
/// nobody dies; the record is the shrine's carving: name, the
/// form it reached, its final strength, and the generation it
/// belonged to. Graduates are record-only in this slice: nothing
/// calls them back yet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Graduate {
    pub name: String,
    /// The growth stage reached at graduation.
    pub stage: Stage,
    /// Final battle stats.
    pub stats: Stats,
    /// The tamer's arena rank at graduation.
    pub rank: Rank,
    /// Final nature on the hidden axis (−100..=+100).
    pub nature: i32,
    /// Weeks raised (the completed cycle length).
    pub weeks: u32,
    /// Which generation this partner was (1 for the first).
    pub generation: u32,
    /// Lifetime care mistakes.
    pub mistakes: u32,
    /// Lifetime tournament record.
    pub tourney_entries: u32,
    pub tourney_wins: u32,
    /// The slice-4 evaluation score and title kind, computed at
    /// graduation from the record above. A pre-slice-4 record
    /// carries the defaults (0 / unrecorded) and the view
    /// computes both on the fly from the same fields instead.
    #[serde(default)]
    pub eval_score: i32,
    #[serde(default)]
    pub title_kind: TitleKind,
    /// Scenario targets achieved in the cycle (slice 5): the
    /// evaluation adds its per-target points for each. A
    /// pre-slice-5 record achieved none it can prove.
    #[serde(default)]
    pub targets_hit: u32,
}

impl Graduate {
    pub fn total(&self) -> i32 {
        self.stats.total()
    }
}

/// What a graduate's title names (slice 4): the field its best
/// stat points at. `Sprout` is only the unrecorded default of a
/// pre-slice-4 record; [`title_kind_of`] computes the real kind
/// from the record's stats.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TitleKind {
    #[default]
    Sprout,
    /// Best stat SPC: the sage.
    Sage,
    /// Best stat ATK: the hero.
    Hero,
    /// Best stat DEF: the guardian.
    Guardian,
    /// Best stat MP: the spirit caller.
    Spirit,
    /// Best stat HP: the healer.
    Healer,
}

/// The title kind a record earns: its best stat's field, ties
/// going to the earlier stat in HP, MP, ATK, DEF, SPC order —
/// the same order the inheritance seed reads.
pub fn title_kind_of(stats: &Stats) -> TitleKind {
    let best = [stats.hp, stats.mp, stats.atk, stats.def, stats.spc]
        .iter()
        .copied()
        .max()
        .unwrap_or(0);
    if stats.spc == best {
        TitleKind::Sage
    } else if stats.atk == best {
        TitleKind::Hero
    } else if stats.def == best {
        TitleKind::Guardian
    } else if stats.mp == best {
        TitleKind::Spirit
    } else {
        TitleKind::Healer
    }
}

/// How high a graduate's title flies (slice 4), lowest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TitleTier {
    Young,
    Skilled,
    Master,
    Legend,
}

/// The graduation evaluation (slice 4): the stat total, plus
/// the rank and the tournament wins, plus the scenario targets
/// achieved (slice 5), minus a small penalty per care miss —
/// never below zero. All weights live in [`Balance`].
pub fn evaluation_score(g: &Graduate, b: &Balance) -> i32 {
    (g.total()
        + g.rank.index() as i32 * b.eval_rank_points
        + g.tourney_wins as i32 * b.eval_win_points
        + g.targets_hit as i32 * b.eval_target_points
        - g.mistakes as i32 * b.eval_miss_penalty)
        .max(0)
}

/// The tier an evaluation score earns: the band table, lifted
/// one step when the graduate's heart sits at or past the
/// table's kind line in either direction (a strongly kind — or
/// strongly wild — heart is a title of its own).
pub fn title_tier_of(score: i32, nature: i32, b: &Balance) -> TitleTier {
    let mut tier = if score >= b.title_legend_at {
        3
    } else if score >= b.title_master_at {
        2
    } else if score >= b.title_skilled_at {
        1
    } else {
        0
    };
    if nature.abs() >= b.title_kind_nature && tier < 3 {
        tier += 1;
    }
    match tier {
        3 => TitleTier::Legend,
        2 => TitleTier::Master,
        1 => TitleTier::Skilled,
        _ => TitleTier::Young,
    }
}

/// A graduate's full title: (tier, kind). A record written by
/// slice 4 answers from its stored score and kind; an older
/// record computes both from its own fields, so every graduate
/// in the shrine carries a title.
pub fn title_of(g: &Graduate, b: &Balance) -> (TitleTier, TitleKind) {
    let score = if g.eval_score > 0 {
        g.eval_score
    } else {
        evaluation_score(g, b)
    };
    let kind = if g.title_kind == TitleKind::Sprout {
        title_kind_of(&g.stats)
    } else {
        g.title_kind
    };
    (title_tier_of(score, g.nature, b), kind)
}

/// One factor chip (slice 4): a stat — or a heart — with its
/// star count. Chips are presentation only: they display the
/// slice-3 inheritance (the stat seed and the halved nature),
/// they carry nothing themselves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FactorKind {
    Hp,
    Mp,
    Atk,
    Def,
    Spc,
    /// |nature| at or past the trait line, good side.
    GoodHeart,
    /// |nature| at or past the trait line, wild side.
    WildHeart,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FactorChip {
    pub kind: FactorKind,
    pub stars: u8,
}

/// A graduate's factor chips (slice 4): the top-two stats as
/// chips (stars by the table's value bands; ties keep the HP,
/// MP, ATK, DEF, SPC order), plus a heart chip when the final
/// nature reaches the trait line in either direction. The
/// first chip is always the graduate's best stat — the stat
/// the inheritance seed reads — so the display can mark it.
pub fn factor_chips(g: &Graduate, b: &Balance) -> Vec<FactorChip> {
    let stars = |v: i32| -> u8 {
        if v >= b.factor_star3_at {
            3
        } else if v >= b.factor_star2_at {
            2
        } else {
            1
        }
    };
    let mut stats = [
        (FactorKind::Hp, g.stats.hp),
        (FactorKind::Mp, g.stats.mp),
        (FactorKind::Atk, g.stats.atk),
        (FactorKind::Def, g.stats.def),
        (FactorKind::Spc, g.stats.spc),
    ];
    // Stable sort: equal values keep the declared order.
    stats.sort_by_key(|e| std::cmp::Reverse(e.1));
    let mut chips: Vec<FactorChip> = stats
        .iter()
        .take(2)
        .map(|(kind, v)| FactorChip {
            kind: *kind,
            stars: stars(*v),
        })
        .collect();
    if g.nature.abs() >= b.nature_trait_line {
        let n = g.nature.abs();
        chips.push(FactorChip {
            kind: if g.nature >= 0 {
                FactorKind::GoodHeart
            } else {
                FactorKind::WildHeart
            },
            stars: if n >= 80 {
                3
            } else if n >= 50 {
                2
            } else {
                1
            },
        });
    }
    chips
}

/// The home screen's next-goal line subject (slice 4), in
/// strict priority: a scenario target whose week has arrived
/// (slice 5) first, then the graduation countdown in the
/// cycle's last stretch (slice 7), then this week's
/// examination, then an evolution within reach, then a
/// pending call, then the wait for the next examination.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goal {
    TargetNow(TargetKind),
    /// The cycle closes soon (slice 7): weeks left, counting
    /// the week being played. Shown from the cycle's 45th
    /// week so the end is felt coming, not stumbled into.
    Graduation(u32),
    ExamNow,
    EvolutionClose,
    AnswerCall,
    ExamIn(u32),
}

impl Creature {
    pub fn new_baby(name: String, b: &Balance) -> Self {
        let nature = Self::born_nature(&name, b);
        let mut c = Self {
            rng: Rng::for_name(&name),
            nature,
            name,
            stats: b.start_stats,
            care: b.start_care,
            stage: Stage::Baby,
            week: 0,
            call: None,
            trained: Stats::default(),
            block_gains: Stats::default(),
            money: b.start_money,
            rank: Rank::C,
            tourney_entries: 0,
            tourney_wins: 0,
            generation: 1,
            graduates: Vec::new(),
            skills: Vec::new(),
            techniques: Vec::new(),
            camp: None,
            pending_camp_event: None,
            pending_event: None,
            last_event_week: 0,
            meal: Meal::Basic,
            pending_meal: true,
            plays_this_week: 0,
            call_answered: false,
            mood: default_mood(),
            sp: 0,
            bonds: Vec::new(),
            bond_fired: Vec::new(),
            pending_bond: None,
            targets: Vec::new(),
            targets_hit: 0,
        };
        c.call = c.next_call();
        c
    }

    pub fn total(&self) -> i32 {
        self.stats.total()
    }

    /// The nature a creature of this name is born with: the baby
    /// stage's base plus a uniform variance roll. The roll is
    /// taken on FRESH name dice, not the creature's own, so being
    /// born never perturbs the great-success sequence the
    /// creature's own dice will produce — same name, same nature,
    /// same dice, forever.
    fn born_nature(name: &str, b: &Balance) -> i32 {
        let mut dice = Rng::for_name(name);
        let var = b.nature_variance.max(0);
        let roll = dice.below((2 * var + 1) as u32) as i32 - var;
        (b.nature_base[Stage::Baby.index()] + roll).clamp(-100, 100)
    }

    /// Resolve a not-yet-born nature: a save from before slice 2.5
    /// stores [`NATURE_UNSET`], and the value the creature was
    /// born with is re-derived from its name, exactly as at
    /// creation. Any stored value is also clamped onto the axis.
    /// Idempotent; the week actions settle on entry, and the kit
    /// settles a loaded save.
    pub fn settle_nature(&mut self, b: &Balance) {
        if self.nature == NATURE_UNSET {
            self.nature = Self::born_nature(&self.name, b);
        }
        self.nature = self.nature.clamp(-100, 100);
    }

    /// The nature to show and fight with: the stored value, or
    /// the born value for a save that has not settled yet.
    pub fn nature_shown(&self, b: &Balance) -> i32 {
        if self.nature == NATURE_UNSET {
            Self::born_nature(&self.name, b)
        } else {
            self.nature.clamp(-100, 100)
        }
    }

    /// Move the nature along its axis, clamped to ±100.
    fn drift_nature(&mut self, delta: i32) {
        self.nature = (self.nature + delta).clamp(-100, 100);
    }

    /// 1-based year of the current week.
    pub fn year(&self) -> u32 {
        self.week / WEEKS_PER_YEAR + 1
    }

    /// 1-based week inside the year.
    pub fn week_of_year(&self) -> u32 {
        self.week % WEEKS_PER_YEAR + 1
    }

    /// 0 = spring, 1 = summer, 2 = autumn, 3 = winter.
    pub fn season(&self) -> u32 {
        (self.week % WEEKS_PER_YEAR) / WEEKS_PER_SEASON
    }

    /// A summary is due when a 4-week block has just closed.
    pub fn summary_due(&self) -> bool {
        self.week > 0 && self.week.is_multiple_of(BLOCK_WEEKS)
    }

    /// Take the gains of the block that just closed (and reset them).
    pub fn take_block_gains(&mut self) -> Stats {
        std::mem::take(&mut self.block_gains)
    }

    /// The raising cycle is complete: the partner has been raised
    /// for the full [`RAISING_WEEKS`] and graduates instead of
    /// starting another week. The kit checks this after every
    /// completed action (a normal week or a tournament week); a
    /// save from before slice 3 that already sits past the line
    /// is due at once and graduates on its next completed action.
    pub fn graduation_due(&self) -> bool {
        self.week >= RAISING_WEEKS
    }

    /// The record this creature leaves behind at graduation: its
    /// final shape, exactly as the ceremony shows it. The nature
    /// is the shown value, so an unsettled pre-2.5 save records
    /// the nature it was born with.
    pub fn graduate(&self, b: &Balance) -> Graduate {
        let mut g = Graduate {
            name: self.name.clone(),
            stage: self.stage,
            stats: self.stats,
            rank: self.rank,
            nature: self.nature_shown(b),
            weeks: self.week,
            generation: self.generation,
            mistakes: self.care.mistakes,
            tourney_entries: self.tourney_entries,
            tourney_wins: self.tourney_wins,
            eval_score: 0,
            title_kind: TitleKind::Sprout,
            targets_hit: self.targets_hit,
        };
        // The slice-4 evaluation, computed once and stored, so
        // the record keeps the title it graduated with even if
        // the table is tuned later.
        g.eval_score = evaluation_score(&g, b);
        g.title_kind = title_kind_of(&g.stats);
        g
    }

    /// The strongest stat (the inheritance seed reads it). Ties
    /// go to the earlier stat in HP, MP, ATK, DEF, SPC order.
    pub fn best_stat(&self) -> (Stat, i32) {
        let mut best = (Stat::Hp, self.stats.hp);
        for (stat, v) in [
            (Stat::Mp, self.stats.mp),
            (Stat::Atk, self.stats.atk),
            (Stat::Def, self.stats.def),
            (Stat::Spc, self.stats.spc),
        ] {
            if v > best.1 {
                best = (stat, v);
            }
        }
        best
    }

    /// The next generation: a fresh baby, met by the great tree
    /// as this partner's reincarnation, carrying what graduation
    /// passes on. Week, stage, stats, care, the trained tendency
    /// and the dice all reset (born again from the new name).
    /// Two things are inherited. The stat seed: this creature's
    /// best stat grants the same stat a starting bonus of
    /// best / the table's divisor, floored (a best of 60 seeds
    /// +6 at divisor 10). The heart: the newborn's rolled nature
    /// is pulled halfway to this creature's final nature —
    /// (rolled + final) / 2, truncating toward zero.
    /// The tamer's side of the save persists: the purse, the
    /// arena rank (the exam rank is the tamer's license, earned
    /// once and kept), the tournament record, and the graduate
    /// record itself, with this creature appended. The
    /// generation counter advances by one.
    pub fn reincarnate(&self, name: String, b: &Balance) -> Creature {
        let grad = self.graduate(b);
        let mut baby = Creature::new_baby(name, b);
        let (stat, value) = self.best_stat();
        let bonus = if b.inherit_stat_divisor > 0 {
            value / b.inherit_stat_divisor
        } else {
            0
        };
        if bonus > 0 {
            baby.stats.add_stat(stat, bonus);
            baby.stats.clamp();
        }
        baby.nature = ((baby.nature + grad.nature) / 2).clamp(-100, 100);
        baby.money = self.money;
        baby.rank = self.rank;
        baby.tourney_entries = self.tourney_entries;
        baby.tourney_wins = self.tourney_wins;
        baby.generation = self.generation + 1;
        baby.graduates = self.graduates.clone();
        baby.graduates.push(grad);
        baby
    }

    /// The week's call, if the creature wants anything: since
    /// slice 5 only loneliness calls — hunger is the monthly
    /// meal's business, and it speaks through the happiness slip
    /// in the weekly tick, not through a call.
    fn next_call(&self) -> Option<Call> {
        if self.care.happiness <= 1 {
            Some(Call::Lonely)
        } else {
            None
        }
    }

    /// Settle a pre-slice-5 save's hunger call: the meal system
    /// owns hunger now, so a stored Hungry call simply retires
    /// (no mistake, no drift — the migration is silent).
    fn settle_calls(&mut self) {
        if self.call == Some(Call::Hungry) {
            self.call = None;
        }
    }

    /// Move the mood along its five steps, clamped to the ends.
    fn drift_mood(&mut self, delta: i32) {
        self.mood = (self.mood + delta).clamp(0, 4);
    }

    /// The shared tail of every week-consuming act: the weekly tick
    /// (the belly empties at the running meal's rate; a stressed
    /// or starving creature's happiness slips), the week counter,
    /// the evolution check, and next week's call. Returns the
    /// stage reached, if it evolved.
    fn finish_week(&mut self, b: &Balance) -> Option<Stage> {
        // Hunger is a capability of the part, not an obligation
        // (slice 8): a kit that switches it off in its balance
        // table gets no decay and no belly-driven happiness
        // slip — the stored belly simply sits unused.
        if b.hunger_enabled {
            self.care.hunger -= self.meal.decay(b);
            if self.care.hunger <= 0 {
                self.care.happiness -= 1;
            }
        }
        if self.care.stress >= b.stress_line {
            self.care.happiness -= 1;
        }
        // The month's meal runs under the week (slice 5): its
        // stress drift applies on the tick.
        self.care.stress += self.meal.stress_drift(b);
        self.care.clamp();
        self.week += 1;
        // The week's free-interaction budget and the call's
        // answer belong to the week that just ended.
        self.plays_this_week = 0;
        self.call_answered = false;
        // A closed block opens the next month's meal choice
        // (slice 5) — including the closing week of the cycle,
        // where it simply never gets used: the newborn starts
        // with its own choice pending.
        if self.week > 0 && self.week.is_multiple_of(BLOCK_WEEKS) {
            self.pending_meal = true;
        }
        // Evolution: week boundary plus a total-stats threshold, both
        // from the table.
        let next = match self.stage {
            Stage::Baby if self.week >= b.evo_young_week && self.total() >= b.evo_young_total => {
                Some(Stage::Young)
            }
            Stage::Young if self.week >= b.evo_adult_week && self.total() >= b.evo_adult_total => {
                Some(Stage::Adult)
            }
            _ => None,
        };
        if let Some(stage) = next {
            self.stage = stage;
        }
        self.call = self.next_call();
        next
    }

    /// Take one action: one week passes. Applies, in order, the
    /// fatigue rules, the pending-call rule, the action's own row
    /// (with the slice-5 gain stack), the weekly tick, the
    /// evolution check, and next week's call.
    ///
    /// The gain stack for a training, in documented order: the
    /// row's gains are halved when tired or slacked, scaled by
    /// the mood multiplier, blunted when the belly is low
    /// (slice 6.1: at or under the table's hunger line, the
    /// belly the creature brought into the week), multiplied
    /// on a great success, and finally bonused when a supporter
    /// stands on the training. Costs are never scaled, except
    /// that a failed training pays only part of its fatigue
    /// cost.
    pub fn apply(&mut self, action: Action, supporters: &[SupporterDef], b: &Balance) -> Outcome {
        self.settle_nature(b);
        self.settle_calls();
        self.settle_supporters(supporters.len());
        let pending = self.call;
        // Fatigue: a collapsed creature cannot train; the week turns
        // into a rest instead (and a forced rest never counts as a
        // care mistake — the carer was there).
        let mut effective = action;
        let mut forced_rest = false;
        if action.is_training() && self.care.fatigue >= b.collapse_line {
            effective = Action::Rest;
            forced_rest = true;
        }
        let tired = effective.is_training() && self.care.fatigue >= b.tired_line;
        // The pending-call rule (slice 5): the week's call is
        // answered by the free pet interaction, not by the week
        // action — ending the week with the call unanswered is
        // still a care mistake, and the nature drifts with the
        // response either way. A collapse-forced rest is neither
        // — the carer was there.
        let mut mistake = false;
        if pending.is_some() && !forced_rest {
            if self.call_answered {
                self.drift_nature(b.nature_call_answer);
            } else {
                mistake = true;
                self.care.mistakes += 1;
                self.care.loyalty -= 5;
                self.drift_nature(b.nature_call_miss);
            }
        }
        // The action's own rolls (trainings only). Order: slack,
        // then failure, then great success. The slack roll is
        // only thrown when its chance is nonzero, and the failure
        // roll only when the fatigue puts a chance on the table,
        // so a fresh creature at low fatigue keeps the exact dice
        // sequence of the earlier slices. A slacked week cannot
        // fail or shine; a failed week cannot shine.
        let row = b.row(effective);
        let slack_chance = slack_chance_for(self.nature, b);
        let slack =
            effective.is_training() && slack_chance > 0 && self.rng.below(100) < slack_chance;
        let fail_chance = failure_chance(self.care.fatigue, b);
        let failed = !slack
            && effective.is_training()
            && fail_chance > 0
            && self.rng.below(100) < fail_chance;
        let great = !slack
            && !failed
            && effective.is_training()
            && self.rng.below(100) < great_chance_for(self.nature, b);
        // Who stands on this training (slice 5): the placement is
        // a pure function of the week, so the kit's buttons and
        // this roll always agree.
        let present: Vec<usize> = if effective.is_training() {
            self.supporters_present(effective, supporters)
        } else {
            Vec::new()
        };
        // The belly the creature brought into the week (slice
        // 6.1): the row's own hunger delta and the weekly tick
        // both land later, so this is the stomach it trains on.
        // With hunger switched off (slice 8) there is no belly
        // step at all; the month's meal lends its efficiency
        // here instead, in the same slot of the stack.
        let belly_low = b.hunger_enabled && self.care.hunger <= b.hunger_low_line;
        let mut hungry = false;
        let mut deltas = if failed { Stats::default() } else { row.gain };
        if !failed {
            if tired || slack {
                deltas = deltas.halved();
            }
            deltas = deltas.scaled(mood_mult(self.mood, b));
            if belly_low && effective.is_training() {
                hungry = true;
                deltas = deltas.scaled(b.hunger_gain_pct as f32 / 100.0);
            }
            if !b.hunger_enabled && effective.is_training() {
                deltas = deltas.scaled(self.meal.gain_pct(b) as f32 / 100.0);
            }
            // At camp (slice 8) the focus week's gains run at
            // the camp rate, applied after the meal step and
            // before the great-success multiplier — the camp is
            // the week's setting, the great roll is its luck.
            if effective.is_training()
                && self
                    .camp
                    .as_ref()
                    .is_some_and(|camp| camp.focus == effective)
            {
                deltas = deltas.scaled(b.camp_gain_pct as f32 / 100.0);
            }
            if great {
                deltas = deltas.scaled(b.great_mult);
            }
            if !present.is_empty() {
                deltas = deltas.scaled(1.0 + b.supporter_gain_pct as f32 / 100.0);
            }
        }
        self.stats.add(&deltas);
        self.stats.clamp();
        self.trained.add(&deltas);
        self.block_gains.add(&deltas);
        // Costs: a failed training still tires, but only by the
        // table's fraction of its fatigue cost; its stress and
        // the row's other deltas apply in full.
        self.care.fatigue += if failed {
            row.fatigue * b.fail_fatigue_pct / 100
        } else {
            row.fatigue
        };
        self.care.stress += row.stress;
        self.care.loyalty += row.loyalty;
        if b.hunger_enabled {
            self.care.hunger += row.hunger;
        }
        self.care.happiness += row.happiness;
        self.care.clamp();
        // The week's own beats move the nature: a great success is
        // the praised moment, a slack the un-scolded one.
        if great {
            self.drift_nature(b.nature_great);
            self.care.loyalty += b.loyalty_great;
            self.care.clamp();
        }
        if slack {
            self.drift_nature(b.nature_slack);
        }
        // Mood beats (slice 5): a rest restores a step (a forced
        // rest too — it was a rest), a failed training costs one.
        if effective == Action::Rest {
            self.drift_mood(1);
        }
        if failed {
            self.drift_mood(-1);
        }
        // Skill points (slice 5): a training that happened earns
        // SP, a great success earns more; a failed one earns none.
        let mut sp_gained = 0;
        if effective.is_training() && !failed {
            sp_gained = b.sp_train + if great { b.sp_great_extra } else { 0 };
            self.sp += sp_gained;
        }
        // Bonds (slice 5): every supporter standing on the
        // training shares the week — even a failed one; they were
        // there. Then the first bond that crossed its line (and
        // has not fired) queues its mini-event, unless an event
        // of either kind already waits.
        for &idx in &present {
            if let Some(bond) = self.bonds.get_mut(idx) {
                *bond += b.bond_per_training;
            }
        }
        if self.pending_bond.is_none() && self.pending_event.is_none() {
            for idx in 0..supporters.len() {
                if !self.bond_fired.get(idx).copied().unwrap_or(true)
                    && self.bonds.get(idx).copied().unwrap_or(0) >= b.bond_event_at
                {
                    self.pending_bond = Some(idx);
                    break;
                }
            }
        }
        let evolved = self.finish_week(b);
        Outcome {
            action,
            effective,
            forced_rest,
            tired,
            great,
            slack,
            failed,
            hungry,
            mistake,
            deltas,
            evolved,
            week: self.week,
            call: self.call,
            sp_gained,
            present,
        }
    }

    /// The free play interaction (slice 5): a pat for the
    /// partner. It costs no week — happiness and a little
    /// loyalty, up to the table's per-week cap — and it is what
    /// answers the week's lonely call now (with its own small
    /// loyalty thank-you). Returns false when the week's pats
    /// are used up: nothing changes then. The mood is not the
    /// pat's axis and never moves here.
    pub fn pet(&mut self, b: &Balance) -> bool {
        self.settle_calls();
        if self.plays_this_week >= b.play_per_week {
            return false;
        }
        self.plays_this_week += 1;
        self.care.happiness += b.play_happiness;
        self.care.loyalty += b.play_loyalty;
        if self.call == Some(Call::Lonely) && !self.call_answered {
            self.call_answered = true;
            self.care.loyalty += b.loyalty_call_answer;
        }
        self.care.clamp();
        true
    }

    /// Pick this month's meal (slice 5): the choice a block
    /// boundary (or a birth) left pending. The belly refills at
    /// the choice; the paid tiers apply their comforts. A meal
    /// the purse cannot afford is refused and changes nothing —
    /// the basic meal is free, so the choice can never wedge.
    /// Returns the price paid.
    pub fn choose_meal(&mut self, meal: Meal, b: &Balance) -> Result<i32, BuyError> {
        if !self.pending_meal {
            return Ok(0);
        }
        let price = meal.price(b);
        if self.money < price {
            return Err(BuyError::InsufficientFunds);
        }
        self.money -= price;
        self.meal = meal;
        self.pending_meal = false;
        // With hunger off (slice 8) the choice is a pure effect
        // package: no belly is refilled, because no belly runs.
        if b.hunger_enabled {
            self.care.hunger = b.meal_refill;
        }
        match meal {
            Meal::Basic => {}
            Meal::Mid => {
                self.care.happiness += b.meal_mid_happiness;
                self.care.stress += b.meal_mid_stress;
            }
            Meal::Premium => {
                self.care.happiness += b.meal_premium_happiness;
                self.care.stress += b.meal_premium_stress;
                self.drift_mood(b.meal_premium_mood);
            }
        }
        self.care.clamp();
        Ok(price)
    }

    /// Grow the bond vectors to the supporter table's length
    /// (slice 5): a save from before slice 5 — or a world whose
    /// table grew — settles with fresh, unfired bonds.
    pub fn settle_supporters(&mut self, n: usize) {
        self.bonds.resize(n, 0);
        self.bond_fired.resize(n, false);
    }

    /// Where each supporter stands this week (slice 5): a
    /// training index per supporter, in table order. The
    /// placement is a pure function of the creature's name,
    /// generation and week — derived dice, never the creature's
    /// own — so the buttons, the scene and the training roll
    /// all agree, and a reload shows the same friends in the
    /// same places. Two supporters may share a training.
    pub fn placement(&self, supporters: &[SupporterDef]) -> Vec<usize> {
        let key = format!("{}#{}#{}", self.name, self.generation, self.week);
        let mut dice = Rng::for_name(&key);
        (0..supporters.len())
            .map(|_| dice.below(4) as usize)
            .collect()
    }

    /// The supporters standing on one training this week
    /// (slice 5), as table indices.
    pub fn supporters_present(&self, action: Action, supporters: &[SupporterDef]) -> Vec<usize> {
        if !action.is_training() {
            return Vec::new();
        }
        let at = Action::ALL
            .iter()
            .position(|a| *a == action)
            .unwrap_or(usize::MAX);
        self.placement(supporters)
            .iter()
            .enumerate()
            .filter(|(_, p)| **p == at)
            .map(|(i, _)| i)
            .collect()
    }

    /// Grow the target states to the schedule's length and mark
    /// the targets whose week has fully passed unachieved
    /// (slice 5). Called when a week is about to be spent and
    /// when a save loads: a target is live only during its own
    /// week, and an achievement is recorded by the tournament
    /// flow before the next week begins, so anything still
    /// pending behind the calendar has slipped.
    pub fn settle_targets(&mut self, defs: &[TargetDef]) {
        self.targets.resize(defs.len(), TargetState::Pending);
        for (i, def) in defs.iter().enumerate() {
            if self.targets[i] == TargetState::Pending && def.week <= self.week {
                self.targets[i] = TargetState::Missed;
            }
        }
    }

    /// The scenario target live this week (slice 5), if any:
    /// the pending target whose week is the week on screen.
    pub fn target_at(&self, defs: &[TargetDef]) -> Option<usize> {
        defs.iter().enumerate().position(|(i, def)| {
            def.week == self.week + 1 && self.targets.get(i) == Some(&TargetState::Pending)
        })
    }

    /// The next scenario target still to come (slice 5,
    /// pointer fixed in 6.1): the first target that is pending
    /// AND whose week has not passed. The week on the calendar
    /// is `week + 1`, so a target is still to come while its
    /// week number is greater than the completed-weeks count —
    /// the target live this week counts as next until its week
    /// is spent. A target left pending past its week (its
    /// settle still owed) is skipped here, never presented as
    /// next: the pointer only ever aims forward.
    pub fn next_target(&self, defs: &[TargetDef]) -> Option<usize> {
        defs.iter().enumerate().position(|(i, def)| {
            def.week > self.week && self.targets.get(i) == Some(&TargetState::Pending)
        })
    }

    /// Record a scenario target as achieved (slice 5): the
    /// tournament flow calls this when the target's tournament
    /// is won in the target's week.
    pub fn achieve_target(&mut self, idx: usize) {
        if self.targets.get(idx) == Some(&TargetState::Pending) {
            self.targets[idx] = TargetState::Achieved;
            self.targets_hit += 1;
        }
    }

    /// Buy a skill with SP (slice 5): learning is instant when
    /// the points suffice and the skill is new. An unaffordable
    /// skill is refused and changes nothing; re-buying a known
    /// skill is a no-op that costs nothing.
    pub fn learn_skill(&mut self, skill: Skill, b: &Balance) -> Result<i32, BuyError> {
        if self.skills.contains(&skill) {
            return Ok(0);
        }
        let cost = skill.cost(b);
        if self.sp < cost {
            return Err(BuyError::InsufficientFunds);
        }
        self.sp -= cost;
        self.skills.push(skill);
        Ok(cost)
    }

    /// Learn one active technique (slice 8): instant and
    /// idempotent — re-learning a known technique is a no-op.
    /// Returns true when the technique is new.
    pub fn learn_technique(&mut self, technique: Technique) -> bool {
        if self.techniques.contains(&technique) {
            return false;
        }
        self.techniques.push(technique);
        true
    }

    /// The techniques this creature has not learned yet.
    fn unlearned_techniques(&self) -> Vec<Technique> {
        Technique::ALL
            .iter()
            .copied()
            .filter(|t| !self.techniques.contains(t))
            .collect()
    }

    /// Roll a technique lesson on the creature's dice (slice
    /// 8): the camp and tournament-win rolls share this shape.
    /// The chance roll is thrown only when a lesson could land
    /// at all — a creature that knows every technique, or a
    /// table chance of zero, keeps its exact dice stream. When
    /// a focus is given, the focus roll favours its technique.
    fn roll_technique_lesson(
        &mut self,
        chance_pct: u32,
        focus: Option<Action>,
        focus_chance_pct: u32,
        b: &Balance,
    ) -> Option<Technique> {
        let _ = b;
        let unlearned = self.unlearned_techniques();
        if unlearned.is_empty() || chance_pct == 0 {
            return None;
        }
        if self.rng.below(100) >= chance_pct {
            return None;
        }
        if let Some(action) = focus {
            if let Some(favoured) = Technique::focus_for(action) {
                if unlearned.contains(&favoured)
                    && (focus_chance_pct >= 100 || self.rng.below(100) < focus_chance_pct)
                {
                    self.learn_technique(favoured);
                    return Some(favoured);
                }
            }
        }
        let pick = unlearned[self.rng.below(unlearned.len() as u32) as usize];
        self.learn_technique(pick);
        Some(pick)
    }

    /// Commit the current 4-week block to a training camp
    /// (slice 8): pay the fee and go away on one focus training
    /// for the whole block. A camp starts only on a block
    /// boundary and never runs past the cycle's end (ending
    /// exactly on the graduation week is fine). The week's
    /// usual flow is replaced by [`Creature::camp_week`] until
    /// [`Creature::finish_camp`] settles the return.
    pub fn start_camp(&mut self, focus: Action, b: &Balance) -> Result<(), CampError> {
        if !focus.is_training() {
            return Err(CampError::NotTraining);
        }
        if self.camp.is_some() {
            return Err(CampError::AlreadyAtCamp);
        }
        if !self.week.is_multiple_of(BLOCK_WEEKS) {
            return Err(CampError::NotBlockStart);
        }
        if self.week + BLOCK_WEEKS > RAISING_WEEKS {
            return Err(CampError::CrossesGraduation);
        }
        if self.money < b.camp_fee {
            return Err(CampError::InsufficientFunds);
        }
        self.money -= b.camp_fee;
        self.camp = Some(CampState {
            focus,
            weeks_done: 0,
            start_fatigue: self.care.fatigue,
            start_stress: self.care.stress,
            gains: Stats::default(),
            sp_gained: 0,
            evolved: None,
            event_done: false,
            learned: None,
        });
        Ok(())
    }

    /// One week of the camp (slice 8): the focus training at
    /// the camp rate (the gain stack reads the running camp).
    /// The week's fatigue and stress costs are NOT paid here —
    /// the creature trains at its departure condition all stay,
    /// and the bill settles once on return in
    /// [`Creature::finish_camp`]. Returns the week's outcome,
    /// or None when no camp is running.
    pub fn camp_week(&mut self, supporters: &[SupporterDef], b: &Balance) -> Option<Outcome> {
        let camp = self.camp.as_ref()?;
        if camp.weeks_done >= BLOCK_WEEKS {
            return None;
        }
        let focus = camp.focus;
        let fatigue = self.care.fatigue;
        let stress = self.care.stress;
        let outcome = self.apply(focus, supporters, b);
        // Costs deferred: the stay trains at the departure
        // condition. (The week's other care beats — the call
        // rule, mood, nature — stand as the week made them.)
        self.care.fatigue = fatigue;
        self.care.stress = stress;
        if let Some(camp) = self.camp.as_mut() {
            camp.weeks_done += 1;
            camp.gains.add(&outcome.deltas);
            camp.sp_gained += outcome.sp_gained;
            if outcome.evolved.is_some() {
                camp.evolved = outcome.evolved;
            }
        }
        Some(outcome)
    }

    /// Roll the camp's mid-stay event (slice 8): after the
    /// second week, one event from the camp pool waits for the
    /// tamer's choice. The pick is uniform over the pool. No
    /// roll is thrown before the second week, after the event
    /// has fired, or on an empty pool.
    pub fn maybe_camp_event(&mut self, pool: &[EventDef]) -> Option<usize> {
        let camp = self.camp.as_ref()?;
        if camp.weeks_done < 2 || camp.event_done || self.pending_camp_event.is_some() {
            return None;
        }
        if pool.is_empty() {
            return None;
        }
        let pick = self.rng.below(pool.len() as u32) as usize;
        self.pending_camp_event = Some(pick);
        if let Some(camp) = self.camp.as_mut() {
            camp.event_done = true;
        }
        Some(pick)
    }

    /// Apply one choice of the pending camp event (slice 8):
    /// the same outcome machinery as a random event's choice,
    /// read from the camp pool.
    pub fn apply_camp_event_choice(&mut self, choice: usize, pool: &[EventDef]) -> Option<Skill> {
        let idx = self.pending_camp_event.take()?;
        let def = pool.get(idx)?;
        let ch = def.choices.get(choice)?;
        let outcome = ch.outcome;
        self.apply_outcome(&outcome)
    }

    /// Settle the camp's return (slice 8): fatigue and stress
    /// land once, from the departure values plus the table's
    /// camp bill, and the technique roll — the camp is the
    /// main technique source — favours the focus's technique.
    /// Returns the report the return panel reads, or None when
    /// the stay is not complete (or no camp is running).
    pub fn finish_camp(&mut self, b: &Balance) -> Option<CampReport> {
        let camp = self.camp.as_ref()?;
        if camp.weeks_done < BLOCK_WEEKS {
            return None;
        }
        // The bill lands on the care values as the stay left
        // them (camp weeks restored their own costs away, so
        // what stands here is the departure values plus any
        // event or meal beats of the stay).
        self.care.fatigue = (self.care.fatigue + b.camp_fatigue).clamp(0, 100);
        self.care.stress = (self.care.stress + b.camp_stress).clamp(0, 100);
        let learned = self.roll_technique_lesson(
            b.camp_learn_chance_pct,
            Some(camp.focus),
            b.camp_focus_chance_pct,
            b,
        );
        let camp = self.camp.take()?;
        Some(CampReport {
            focus: camp.focus,
            gains: camp.gains,
            sp_gained: camp.sp_gained,
            evolved: camp.evolved,
            learned,
            fatigue: self.care.fatigue,
            stress: self.care.stress,
        })
    }

    /// Roll the post-action random event (slice 4). The kit
    /// calls this right after a home action applies; it returns
    /// the pool index to present, or None. An event never fires
    /// while one is already pending, never on the week the
    /// cycle closes (graduation pre-empts it), and never two
    /// weeks in a row. The chance roll is only thrown when an
    /// event could fire at all, so quiet weeks keep the dice
    /// sequence of the earlier slices; the pick is uniform over
    /// the events whose nature gate the creature's band passes.
    pub fn maybe_event(&mut self, pool: &[EventDef], b: &Balance) -> Option<usize> {
        if self.pending_event.is_some()
            || self.pending_bond.is_some()
            || self.graduation_due()
            || self.week < self.last_event_week.saturating_add(2)
        {
            return None;
        }
        if self.rng.below(100) >= b.event_chance_pct {
            return None;
        }
        let band = nature_band(self.nature_shown(b));
        let eligible: Vec<usize> = pool
            .iter()
            .enumerate()
            .filter(|(_, e)| match e.gate {
                EventGate::Any => true,
                EventGate::GoodSide => matches!(band, NatureBand::Good | NatureBand::Best),
                EventGate::BadSide => matches!(band, NatureBand::Bad | NatureBand::Worst),
            })
            .map(|(i, _)| i)
            .collect();
        if eligible.is_empty() {
            return None;
        }
        let pick = eligible[self.rng.below(eligible.len() as u32) as usize];
        self.pending_event = Some(pick);
        self.last_event_week = self.week;
        Some(pick)
    }

    /// Apply one choice of the pending event (slice 4). The
    /// choice consumes no dice — the event was the roll. Returns
    /// the skill the choice taught, if it taught a new one; a
    /// lesson in an already-known skill deepens its home stat
    /// by 2 instead. An invalid index or choice simply clears
    /// the pending event (a pool swapped by a world edit must
    /// not wedge the save).
    pub fn apply_event_choice(
        &mut self,
        choice: usize,
        pool: &[EventDef],
        _b: &Balance,
    ) -> Option<Skill> {
        let idx = self.pending_event.take()?;
        let def = pool.get(idx)?;
        let ch = def.choices.get(choice)?;
        let outcome = ch.outcome;
        self.apply_outcome(&outcome)
    }

    /// Apply one choice of the pending bond event (slice 5):
    /// the supporter's mini-event resolves like a random event's
    /// choice, and it never fires twice — the fired flag is set
    /// even if the choice index was stale.
    pub fn apply_bond_choice(&mut self, choice: usize, pool: &[EventDef]) -> Option<Skill> {
        let idx = self.pending_bond.take()?;
        self.settle_supporters(pool.len());
        if let Some(fired) = self.bond_fired.get_mut(idx) {
            *fired = true;
        }
        let def = pool.get(idx)?;
        let ch = def.choices.get(choice)?;
        let outcome = ch.outcome;
        self.apply_outcome(&outcome)
    }

    /// What every event choice does, shared by the random pool
    /// and the bond events: the deltas apply at once, clamped to
    /// their scales; a taught skill is learned for free (an
    /// already-known lesson deepens its home stat by 2).
    fn apply_outcome(&mut self, o: &EventOutcome) -> Option<Skill> {
        self.stats.add(&o.stats);
        self.stats.clamp();
        self.care.hunger += o.hunger;
        self.care.happiness += o.happiness;
        self.care.fatigue += o.fatigue;
        self.care.stress += o.stress;
        self.care.loyalty += o.loyalty;
        self.care.clamp();
        self.money = (self.money + o.money).max(0);
        self.drift_nature(o.nature);
        self.drift_mood(o.mood);
        if let Some(skill) = o.teach {
            if self.skills.contains(&skill) {
                let stat = skill.home_stat();
                self.stats.add_stat(stat, 2);
                self.stats.clamp();
                None
            } else {
                self.skills.push(skill);
                Some(skill)
            }
        } else {
            None
        }
    }

    /// The next-goal line's subject, a pure function of the
    /// creature's state, in the documented priority. A scenario
    /// target whose week has arrived (slice 5) outranks even
    /// the examination — in an exam-target week they are the
    /// same week, and the target's wording is the sharper one.
    /// Evolution counts as close when the total is within the
    /// table's margin of the stage threshold AND the stage's
    /// week gate is at most two weeks away — a newborn's total
    /// already sits near the first threshold, so the margin
    /// alone would call it close from the first screen.
    pub fn goal(&self, targets: &[TargetDef], b: &Balance) -> Goal {
        if let Some(idx) = self.target_at(targets) {
            return Goal::TargetNow(targets[idx].kind);
        }
        // The graduation countdown (slice 7): from the cycle's
        // 45th week (four weeks left, counting this one) the
        // approaching end outranks the routine goals — only a
        // target live this very week (the festival, in the
        // last stretch) speaks louder, and it is the rite the
        // countdown is pointing at anyway.
        let left = RAISING_WEEKS.saturating_sub(self.week);
        if left <= 4 {
            return Goal::Graduation(left);
        }
        if self.official_available() {
            return Goal::ExamNow;
        }
        let (shortfall, evo_week) = match self.stage {
            Stage::Baby => (b.evo_young_total - self.total(), b.evo_young_week),
            Stage::Young => (b.evo_adult_total - self.total(), b.evo_adult_week),
            Stage::Adult => (i32::MAX, u32::MAX),
        };
        if shortfall <= b.goal_evo_margin && self.week.saturating_add(2) >= evo_week {
            return Goal::EvolutionClose;
        }
        if self.call.is_some() {
            return Goal::AnswerCall;
        }
        Goal::ExamIn(self.weeks_until_official())
    }

    // ---- tournaments and the shop (slice 2)

    /// The official examination runs in each season's final week
    /// (weeks 6 / 12 / 18 / 24 of the year — the MF2 quarterly
    /// cadence on the compressed calendar).
    pub fn official_available(&self) -> bool {
        self.week_of_year().is_multiple_of(WEEKS_PER_SEASON)
    }

    /// Weeks until the next examination week, 0 when it is this week.
    pub fn weeks_until_official(&self) -> u32 {
        let woy = self.week_of_year();
        (WEEKS_PER_SEASON - woy % WEEKS_PER_SEASON) % WEEKS_PER_SEASON
    }

    /// Enter a tournament: the week is spent. Applies the pending
    /// call rule (a tournament answers no call — but a pat given
    /// earlier in the week does), the entry fatigue, and the
    /// shared week tail. The battle itself is fought with
    /// [`Battle`] and settled by [`Creature::finish_tournament`].
    pub fn begin_tournament(&mut self, b: &Balance) -> TourneyWeek {
        self.settle_nature(b);
        self.settle_calls();
        let mut mistake = false;
        if self.call.is_some() {
            if self.call_answered {
                self.drift_nature(b.nature_call_answer);
            } else {
                mistake = true;
                self.care.mistakes += 1;
                self.care.loyalty -= 5;
                self.drift_nature(b.nature_call_miss);
            }
        }
        self.care.fatigue += b.tourney_fatigue;
        self.tourney_entries += 1;
        self.care.clamp();
        let evolved = self.finish_week(b);
        TourneyWeek {
            mistake,
            evolved,
            week: self.week,
        }
    }

    /// Generate this tournament's opponent on the creature's own
    /// dice (deterministic per creature history, like the
    /// great-success rolls). The official examination fields a foe
    /// built at the NEXT rank's power row (the S-rank defense gets
    /// the table's extra on top); an open tournament fields a foe at
    /// 90..=110% of the creature's own total.
    pub fn make_foe(&mut self, kind: TourneyKind, b: &Balance) -> Foe {
        let shape = [Shape::Physical, Shape::Magical, Shape::Tank][self.rng.below(3) as usize % 3];
        let (total, rank) = match kind {
            TourneyKind::Official => {
                let target = self.rank.next().unwrap_or(Rank::S);
                let mut total = b.rank_power[target.index()];
                if self.rank == Rank::S {
                    total += b.official_extra;
                }
                (total, target)
            }
            TourneyKind::Open => {
                let pct = 90 + self.rng.below(21) as i32;
                ((self.total() * pct / 100).max(20), self.rank)
            }
            TourneyKind::Festival => {
                let target = self.rank.next().unwrap_or(Rank::S);
                let mut total = b.rank_power[target.index()] + b.festival_power_extra;
                if self.rank == Rank::S {
                    total += b.official_extra;
                }
                (total, target)
            }
        };
        Foe {
            stats: distribute(total, shape.weights(), &mut self.rng),
            shape,
            rank,
            skills: self.roll_foe_skills(rank, b),
            techniques: self.roll_foe_techniques(rank, b),
        }
    }

    /// A generated foe's skill roll (slice 4): from rank B up,
    /// the table's percent chance of carrying one skill off the
    /// creature's dice. Rolled after the stat split, so a foe's
    /// stats are the same dice they always were.
    fn roll_foe_skills(&mut self, rank: Rank, b: &Balance) -> Vec<Skill> {
        if rank.index() >= Rank::B.index() && self.rng.below(100) < b.foe_skill_pct {
            vec![Skill::ALL[self.rng.below(Skill::ALL.len() as u32) as usize]]
        } else {
            Vec::new()
        }
    }

    /// A generated foe's technique roll (slice 8): from rank B
    /// up, the table's percent chance of carrying one technique
    /// off the creature's dice. Rolled after the skill roll, so
    /// a foe's stats and skill are the dice they always were.
    fn roll_foe_techniques(&mut self, rank: Rank, b: &Balance) -> Vec<Technique> {
        if rank.index() >= Rank::B.index() && self.rng.below(100) < b.foe_technique_pct {
            vec![Technique::ALL[self.rng.below(Technique::ALL.len() as u32) as usize]]
        } else {
            Vec::new()
        }
    }

    /// Generate the whole bracket for a tournament on the
    /// creature's own dice (deterministic per creature history,
    /// like the great-success rolls). Entrant 0 is the creature
    /// itself (a snapshot of its stats; its matches are fought
    /// fresh, so HP/MP restore between rounds). The open cup rolls
    /// three peers, the far-side pair carrying the table's
    /// per-round bump so the finalist is a stronger foe. The
    /// examination rolls two peer pairs for the first round, a
    /// bumped seed for the player's semifinal, and — waiting in
    /// the other semifinal — the slice-2 examination foe: the
    /// NEXT rank's power row (the S-rank defense gets the table's
    /// extra on top).
    pub fn make_bracket(&mut self, kind: TourneyKind, b: &Balance) -> Bracket {
        let player = Entrant {
            foe: Foe {
                stats: self.stats,
                shape: Shape::Physical,
                rank: self.rank,
                skills: self.skills.clone(),
                techniques: self.techniques.clone(),
            },
            player: true,
        };
        let mut entrants = vec![player];
        let foe = |f: Foe| Entrant {
            foe: f,
            player: false,
        };
        match kind {
            TourneyKind::Open => {
                entrants.push(foe(self.roll_peer_foe(0, b)));
                entrants.push(foe(self.roll_peer_foe(b.open_round_bump_pct, b)));
                entrants.push(foe(self.roll_peer_foe(b.open_round_bump_pct, b)));
            }
            TourneyKind::Official => {
                entrants.push(foe(self.roll_peer_foe(0, b)));
                entrants.push(foe(self.roll_peer_foe(0, b)));
                entrants.push(foe(self.roll_peer_foe(0, b)));
                entrants.push(foe(self.roll_peer_foe(b.exam_semi_bump_pct, b)));
                entrants.push(foe(self.roll_exam_foe(b)));
            }
            TourneyKind::Festival => {
                entrants.push(foe(self.roll_festival_foe(b)));
            }
        }
        Bracket::new(kind, entrants)
    }

    /// The festival's single foe (slice 5): built at the NEXT
    /// rank's power row plus the festival extra — a seeded
    /// strong foe for the great tree's rite (at S, the defense
    /// extra stacks on top, as at the examination).
    fn roll_festival_foe(&mut self, b: &Balance) -> Foe {
        let shape = [Shape::Physical, Shape::Magical, Shape::Tank][self.rng.below(3) as usize % 3];
        let target = self.rank.next().unwrap_or(Rank::S);
        let mut total = b.rank_power[target.index()] + b.festival_power_extra;
        if self.rank == Rank::S {
            total += b.official_extra;
        }
        Foe {
            stats: distribute(total, shape.weights(), &mut self.rng),
            shape,
            rank: target,
            skills: self.roll_foe_skills(target, b),
            techniques: self.roll_foe_techniques(target, b),
        }
    }

    /// A foe rolled at 90..=110% of the creature's own total (the
    /// open cup's peer), with an optional percent bump on top.
    /// Dice order matches [`Creature::make_foe`]: shape, share,
    /// then the split.
    fn roll_peer_foe(&mut self, bump_pct: i32, b: &Balance) -> Foe {
        let shape = [Shape::Physical, Shape::Magical, Shape::Tank][self.rng.below(3) as usize % 3];
        let pct = 90 + self.rng.below(21) as i32;
        let total = (self.total() * pct / 100 * (100 + bump_pct) / 100).max(20);
        Foe {
            stats: distribute(total, shape.weights(), &mut self.rng),
            shape,
            rank: self.rank,
            skills: self.roll_foe_skills(self.rank, b),
            techniques: self.roll_foe_techniques(self.rank, b),
        }
    }

    /// The examination's final seed: the NEXT rank's power row,
    /// built exactly like [`Creature::make_foe`]'s official foe.
    fn roll_exam_foe(&mut self, b: &Balance) -> Foe {
        let shape = [Shape::Physical, Shape::Magical, Shape::Tank][self.rng.below(3) as usize % 3];
        let target = self.rank.next().unwrap_or(Rank::S);
        let mut total = b.rank_power[target.index()];
        if self.rank == Rank::S {
            total += b.official_extra;
        }
        Foe {
            stats: distribute(total, shape.weights(), &mut self.rng),
            shape,
            rank: target,
            skills: self.roll_foe_skills(target, b),
            techniques: self.roll_foe_techniques(target, b),
        }
    }

    /// Settle a fought tournament: prize money, the rank-up on an
    /// examination win, and the win's stress relief. `won` means
    /// the creature took the WHOLE bracket (slice 2.6): winning a
    /// match or two on the way out pays like losing did in slice
    /// 2 — the open cup's consolation, or nothing at the exam or
    /// the festival. A win also grows loyalty and lifts the mood
    /// a step, and pays SP (slice 5 — the arena teaches nothing
    /// directly any more); a loss drops the mood a step.
    pub fn finish_tournament(
        &mut self,
        kind: TourneyKind,
        won: bool,
        b: &Balance,
    ) -> TourneyResult {
        let mut ranked_up = None;
        let prize = match (kind, won) {
            (TourneyKind::Official, true) => {
                let prize = b.official_prize[self.rank.index()];
                if let Some(next) = self.rank.next() {
                    self.rank = next;
                    ranked_up = Some(next);
                }
                prize
            }
            (TourneyKind::Official, false) => 0,
            (TourneyKind::Open, true) => b.open_prize[self.rank.index()],
            (TourneyKind::Open, false) => b.open_consolation,
            (TourneyKind::Festival, true) => b.festival_prize,
            (TourneyKind::Festival, false) => 0,
        };
        let mut sp_gained = 0;
        let mut technique_learned = None;
        if won {
            self.tourney_wins += 1;
            self.care.stress += b.tourney_win_stress;
            self.care.loyalty += b.loyalty_tourney_win;
            self.care.clamp();
            self.drift_mood(1);
            sp_gained = b.sp_tourney_win;
            self.sp += sp_gained;
            // The arena's small technique chance (slice 8):
            // the roll is gated behind having something left
            // to learn, exactly like the camp's roll.
            technique_learned =
                self.roll_technique_lesson(b.tourney_technique_chance_pct, None, 0, b);
        } else {
            self.drift_mood(-1);
        }
        self.money += prize;
        TourneyResult {
            prize,
            ranked_up,
            sp_gained,
            technique_learned,
        }
    }

    /// Buy one shop item: the effect applies at once (there is no
    /// inventory). A refused purchase changes nothing — the money
    /// never goes negative, and a boost for a maxed stat is refused
    /// rather than wasted.
    pub fn buy(&mut self, item: ShopItem, b: &Balance) -> Result<i32, BuyError> {
        if let Some(stat) = item.stat() {
            if self.stats.get(stat) >= 99 {
                return Err(BuyError::Maxed);
            }
        }
        let price = item.price(b);
        if self.money < price {
            return Err(BuyError::InsufficientFunds);
        }
        self.money -= price;
        if let Some(stat) = item.stat() {
            self.stats.add_stat(stat, b.stat_up_gain);
        }
        self.stats.clamp();
        self.care.clamp();
        Ok(price)
    }
}

/// What entering a tournament week did, for the kit's readouts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TourneyWeek {
    /// The week's pending call went unanswered.
    pub mistake: bool,
    /// The stage reached by this week, if it evolved.
    pub evolved: Option<Stage>,
    /// Completed weeks after entry.
    pub week: u32,
}

/// What settling a tournament paid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TourneyResult {
    pub prize: i32,
    /// The rank reached by an official win, if it promoted.
    pub ranked_up: Option<Rank>,
    /// The SP the win paid (slice 5; 0 on a loss).
    pub sp_gained: i32,
    /// The technique the win taught, if its roll landed
    /// (slice 8).
    pub technique_learned: Option<Technique>,
}

/// Split a stat total across the five stats by shape weights, with
/// a small per-stat jitter from the dice. Every stat keeps at least
/// 1 point, and HP keeps at least 6 (a foe that folds to one tap is
/// no festival).
fn distribute(total: i32, weights: [f32; 5], rng: &mut Rng) -> Stats {
    let total = total.max(10);
    let mut w = weights;
    for v in w.iter_mut() {
        *v *= 0.9 + rng.below(21) as f32 / 100.0;
    }
    let sum: f32 = w.iter().sum();
    let mut raw = [0i32; 5];
    let mut frac = [0f32; 5];
    let mut used = 0;
    for i in 0..5 {
        let exact = total as f32 * w[i] / sum;
        raw[i] = (exact.floor() as i32).max(1);
        frac[i] = exact - exact.floor();
        used += raw[i];
    }
    // Hand the rounding remainder to the largest fractions.
    let mut order: Vec<usize> = (0..5).collect();
    order.sort_by(|a, b| {
        frac[*b]
            .partial_cmp(&frac[*a])
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut left = total - used;
    let mut k = 0;
    while left > 0 {
        raw[order[k % 5]] += 1;
        left -= 1;
        k += 1;
    }
    while left < 0 {
        // The max(1) floors overshot a tiny total: take from the
        // largest stat that can spare a point.
        let i = (0..5).max_by_key(|i| raw[*i]).unwrap_or(0);
        if raw[i] <= 1 {
            break;
        }
        raw[i] -= 1;
        left += 1;
    }
    if raw[0] < 6 {
        // HP floor: move points from the largest other stat.
        let need = 6 - raw[0];
        let i = (1..5).max_by_key(|i| raw[*i]).unwrap_or(1);
        let take = need.min(raw[i] - 1).max(0);
        raw[i] -= take;
        raw[0] += take;
    }
    Stats {
        hp: raw[0],
        mp: raw[1],
        atk: raw[2],
        def: raw[3],
        spc: raw[4],
    }
}

/// What one [`Creature::apply`] did, for the kit's result readout.
#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    /// The action the player picked.
    pub action: Action,
    /// The action that actually happened (Rest when a training was
    /// refused by the collapse rule).
    pub effective: Action,
    pub forced_rest: bool,
    /// Training gains were halved by fatigue.
    pub tired: bool,
    /// The training landed a great success: gains were multiplied
    /// (fatigue / stress costs were not).
    pub great: bool,
    /// The training slacked （ズル）: a bad-leaning nature rolled
    /// its slack, the gains halved (the tired path), and no great
    /// success could ride on the week.
    pub slack: bool,
    /// The training failed (slice 5): the fatigue-driven roll
    /// missed, the week gained nothing, paid only part of its
    /// fatigue cost, and cost a mood step.
    pub failed: bool,
    /// The training ran on a low belly (slice 6.1): the belly
    /// the creature brought into the week was at or under the
    /// table's hunger line, so the gains were blunted by the
    /// hunger step of the gain stack.
    pub hungry: bool,
    /// The week's pending call went unanswered.
    pub mistake: bool,
    /// Stat gains actually applied (after halving and clamping is not
    /// reflected here; this is the row's gain as applied).
    pub deltas: Stats,
    /// The stage reached by this action, if it evolved.
    pub evolved: Option<Stage>,
    /// Completed weeks after this action.
    pub week: u32,
    /// The call pending for the next week, if any.
    pub call: Option<Call>,
    /// SP this action earned (slice 5; trainings only, and a
    /// failed training earns none).
    pub sp_gained: i32,
    /// The supporters who stood on this training (slice 5),
    /// as supporter-table indices.
    pub present: Vec<usize>,
}

/// A personality trait riding on a hit (slice 2.5): the pinch
/// trait of a good-leaning creature, or the counter trait of a
/// bad-leaning one. Both are announced in the battle log when
/// they fire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitBoost {
    None,
    /// 底力： the creature's nature is at or past the good trait
    /// line and its HP is at or under the pinch percent.
    Pinch,
    /// 反撃： the creature's nature is at or past the bad trait
    /// line and it took a hit since its last attack.
    Counter,
}

/// What kind of event one step of a battle produced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BattleEventKind {
    /// A physical or magical hit landed for this much damage.
    Hit {
        magic: bool,
        damage: i32,
        boost: HitBoost,
    },
    /// The player's cheer healed the creature for this much.
    Cheer { healed: i32 },
    /// A skill's own strike (slice 4): an opening strike, an
    /// extra hit, or a returned hit, for this much damage.
    SkillHit { skill: Skill, damage: i32 },
    /// A skill's heal (slice 4).
    SkillHeal { skill: Skill, healed: i32 },
    /// A technique's strike (slice 8): a chosen named move,
    /// announced as a technique, never as a skill.
    TechniqueHit { technique: Technique, damage: i32 },
    /// A technique's heal (slice 8): the healing wind, or the
    /// HP a drain strike returned (the strike itself is its
    /// own TechniqueHit step first).
    TechniqueHeal { technique: Technique, healed: i32 },
    /// A technique's self-buff (slice 8): the battle cry.
    TechniqueBuff { technique: Technique },
    /// A poison tick at the actor's turn start (slice 4).
    Poison { damage: i32 },
}

/// One step of a battle, with both sides' gauges after it (the kit
/// animates and logs straight from these).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BattleEvent {
    pub actor: Side,
    pub kind: BattleEventKind,
    pub player_hp: i32,
    pub player_mp: i32,
    pub foe_hp: i32,
    pub foe_mp: i32,
}

/// A tournament battle: a deterministic, turn-based exchange the
/// kit plays back step by step. Both sides act once per round, the
/// player first. Physical hits use ATK against DEF; casts use SPC
/// and spend MP, falling back to physical when the MP runs out.
/// After the round cap the winner is whoever keeps the larger HP
/// percent (a tie goes to the foe — the challenger must win).
///
/// The player's nature (slice 2.5) branches two traits, both
/// announced in the log: at or past the good trait line, a pinch
/// trait strengthens its hits while its HP is low; at or past the
/// bad line, a counter trait stores each hit it takes and lands
/// it on the next attack, once. The foe is a generated stat
/// block and has no nature: the traits are the player's alone.
///
/// Slice 4 adds learned [`Skill`]s on both sides. They resolve
/// inside the same step pump — an opening strike and a low-HP
/// heal arrive as their own events before the side's action, a
/// poison tick opens the victim's turn, and extra / returned
/// hits queue as follow-ups that resolve before the next turn —
/// so watching a battle and skipping it are the same sequence
/// of steps, and the outcome cannot differ. Every skill roll is
/// gated behind carrying the skill: a skill-free battle rolls
/// exactly the dice it always has.
///
/// The battle owns a copy of the creature's dice; the kit writes
/// the final state back into the save when the battle ends, so the
/// whole fight is a pure function of the creature's history plus
/// the moments the player cheered.
#[derive(Clone, Debug)]
pub struct Battle {
    player: Stats,
    foe: Stats,
    player_hp: i32,
    player_mp: i32,
    foe_hp: i32,
    foe_mp: i32,
    /// The tactic actually fought with (the loyalty rule may have
    /// replaced the player's pick with Balanced).
    tactic: Tactic,
    tactics_ignored: bool,
    /// The player's nature, for the slice-2.5 traits.
    player_nature: i32,
    /// The counter trait's stored hit: armed by a foe hit, spent
    /// by the player's next attack.
    counter_armed: bool,
    cheers_left: u32,
    round: u32,
    turn: Side,
    winner: Option<Side>,
    rng: Rng,
    /// Both sides' learned skills (slice 4).
    player_skills: Vec<Skill>,
    foe_skills: Vec<Skill>,
    /// Both sides' active techniques (slice 8).
    player_techniques: Vec<Technique>,
    foe_techniques: Vec<Technique>,
    /// Technique cooldowns, per side and technique (slice 8),
    /// counted in the owner's own actions.
    technique_cooldowns: [[u32; 8]; 2],
    /// Damaging actions still empowered by a battle cry
    /// (slice 8), per side.
    technique_buffs: [u32; 2],
    /// Heals a technique owes its user after its strike step
    /// (slice 8): (side, technique, amount).
    technique_heals: std::collections::VecDeque<(Side, Technique, i32)>,
    /// Queued follow-up strikes: (attacker, damage, skill).
    follow_ups: std::collections::VecDeque<(Side, i32, Skill)>,
    /// Whose opening strike has fired.
    opening_done: [bool; 2],
    /// Whose one-time heal has fired.
    heal_used: [bool; 2],
    /// Poison ticks remaining on each side.
    poison: [u32; 2],
    /// The current turn's poison tick has already landed.
    poison_ticked: bool,
}

impl Battle {
    /// Start a battle. The loyalty rule rolls here: loyalty under
    /// the table's line gives a coin flip that the chosen tactic is
    /// ignored and the creature fights Balanced.
    pub fn new(
        player: Stats,
        foe: Stats,
        tactic: Tactic,
        loyalty: i32,
        nature: i32,
        rng: Rng,
        b: &Balance,
    ) -> Battle {
        Self::with_skills(player, foe, tactic, loyalty, nature, rng, &[], &[], b)
    }

    /// Start a battle with both sides' learned skills (slice 4).
    #[allow(clippy::too_many_arguments)]
    pub fn with_skills(
        player: Stats,
        foe: Stats,
        tactic: Tactic,
        loyalty: i32,
        nature: i32,
        rng: Rng,
        player_skills: &[Skill],
        foe_skills: &[Skill],
        b: &Balance,
    ) -> Battle {
        Self::with_techniques(
            player,
            foe,
            tactic,
            loyalty,
            nature,
            rng,
            player_skills,
            foe_skills,
            &[],
            &[],
            b,
        )
    }

    /// Start a battle with skills and active techniques
    /// (slice 8). Technique-free battles are exact: no
    /// technique state is read and no technique dice exist —
    /// there are no technique dice at all; the AI's choice is
    /// a pure function of the battle state.
    #[allow(clippy::too_many_arguments)]
    pub fn with_techniques(
        player: Stats,
        foe: Stats,
        tactic: Tactic,
        loyalty: i32,
        nature: i32,
        mut rng: Rng,
        player_skills: &[Skill],
        foe_skills: &[Skill],
        player_techniques: &[Technique],
        foe_techniques: &[Technique],
        b: &Balance,
    ) -> Battle {
        let mut tactics_ignored = false;
        let mut tactic = tactic;
        if tactic != Tactic::Balanced && loyalty < b.tactics_loyalty_line && rng.below(2) == 0 {
            tactic = Tactic::Balanced;
            tactics_ignored = true;
        }
        Battle {
            player_hp: player.hp.max(1),
            player_mp: player.mp,
            foe_hp: foe.hp.max(1),
            foe_mp: foe.mp,
            player,
            foe,
            tactic,
            tactics_ignored,
            player_nature: nature,
            counter_armed: false,
            cheers_left: b.cheer_max,
            round: 1,
            turn: Side::Player,
            winner: None,
            rng,
            player_skills: player_skills.to_vec(),
            foe_skills: foe_skills.to_vec(),
            player_techniques: player_techniques.to_vec(),
            foe_techniques: foe_techniques.to_vec(),
            technique_cooldowns: [[0; 8]; 2],
            technique_buffs: [0; 2],
            technique_heals: std::collections::VecDeque::new(),
            follow_ups: std::collections::VecDeque::new(),
            opening_done: [false; 2],
            heal_used: [false; 2],
            poison: [0; 2],
            poison_ticked: false,
        }
    }

    pub fn tactic(&self) -> Tactic {
        self.tactic
    }

    pub fn tactics_ignored(&self) -> bool {
        self.tactics_ignored
    }

    pub fn cheers_left(&self) -> u32 {
        self.cheers_left
    }

    pub fn round(&self) -> u32 {
        self.round
    }

    pub fn finished(&self) -> bool {
        self.winner.is_some()
    }

    pub fn winner(&self) -> Option<Side> {
        self.winner
    }

    pub fn player_won(&self) -> bool {
        self.winner == Some(Side::Player)
    }

    pub fn player_hp(&self) -> i32 {
        self.player_hp
    }

    pub fn player_mp(&self) -> i32 {
        self.player_mp
    }

    pub fn foe_hp(&self) -> i32 {
        self.foe_hp
    }

    pub fn foe_mp(&self) -> i32 {
        self.foe_mp
    }

    pub fn player_max_hp(&self) -> i32 {
        self.player.hp.max(1)
    }

    pub fn foe_max_hp(&self) -> i32 {
        self.foe.hp.max(1)
    }

    /// The dice as the battle left them (the kit persists this back
    /// into the creature, so a reload cannot reroll a fought week).
    pub fn rng_state(&self) -> Rng {
        self.rng
    }

    fn snapshot(&self, actor: Side, kind: BattleEventKind) -> BattleEvent {
        BattleEvent {
            actor,
            kind,
            player_hp: self.player_hp,
            player_mp: self.player_mp,
            foe_hp: self.foe_hp,
            foe_mp: self.foe_mp,
        }
    }

    fn side_index(side: Side) -> usize {
        match side {
            Side::Player => 0,
            Side::Foe => 1,
        }
    }

    fn has_skill(&self, side: Side, skill: Skill) -> bool {
        match side {
            Side::Player => self.player_skills.contains(&skill),
            Side::Foe => self.foe_skills.contains(&skill),
        }
    }

    fn has_technique(&self, side: Side, technique: Technique) -> bool {
        match side {
            Side::Player => self.player_techniques.contains(&technique),
            Side::Foe => self.foe_techniques.contains(&technique),
        }
    }

    fn technique_ready(&self, side: Side, technique: Technique) -> bool {
        self.has_technique(side, technique)
            && self.technique_cooldowns[Self::side_index(side)][technique.index()] == 0
    }

    fn start_technique_cooldown(&mut self, side: Side, technique: Technique, b: &Balance) {
        self.technique_cooldowns[Self::side_index(side)][technique.index()] =
            b.technique_cooldown[technique.index()];
    }

    fn tick_technique_cooldowns(&mut self, side: Side) {
        for cd in self.technique_cooldowns[Self::side_index(side)].iter_mut() {
            *cd = cd.saturating_sub(1);
        }
    }

    fn mp_of(&self, side: Side) -> i32 {
        match side {
            Side::Player => self.player_mp,
            Side::Foe => self.foe_mp,
        }
    }

    fn spend_mp(&mut self, side: Side, cost: i32) {
        match side {
            Side::Player => self.player_mp -= cost,
            Side::Foe => self.foe_mp -= cost,
        }
    }

    fn heal_side(&mut self, side: Side, amount: i32) -> i32 {
        let healed = amount.max(0).min(self.max_hp_of(side) - self.hp_of(side));
        match side {
            Side::Player => self.player_hp += healed,
            Side::Foe => self.foe_hp += healed,
        }
        healed
    }

    /// The technique the battle AI chooses for this action
    /// (slice 8), or None for the normal flow. A pure function
    /// of the visible battle state — no dice — in a fixed
    /// priority: restore, rally, finish, overpower, sustain,
    /// then the striking moves.
    fn choose_technique(&self, side: Side, b: &Balance) -> Option<Technique> {
        let mine = match side {
            Side::Player => self.player,
            Side::Foe => self.foe,
        };
        let target = side.other();
        let ready = |t: Technique| self.technique_ready(side, t);
        if ready(Technique::HealingWind)
            && self.hp_of(side) < self.max_hp_of(side)
            && self.hp_of(side) * 100 <= self.max_hp_of(side) * b.technique_heal_line_pct
        {
            return Some(Technique::HealingWind);
        }
        if ready(Technique::BattleCry) && self.technique_buffs[Self::side_index(side)] == 0 {
            return Some(Technique::BattleCry);
        }
        if ready(Technique::Finisher)
            && self.hp_of(target) * 100 <= self.max_hp_of(target) * b.technique_finisher_line_pct
        {
            return Some(Technique::Finisher);
        }
        if ready(Technique::PowerCast)
            && self.mp_of(side) >= b.technique_mp_cost[Technique::PowerCast.index()]
            && mine.spc >= mine.atk
        {
            return Some(Technique::PowerCast);
        }
        if ready(Technique::Drain) && self.hp_of(side) < self.max_hp_of(side) {
            return Some(Technique::Drain);
        }
        if ready(Technique::Double) {
            return Some(Technique::Double);
        }
        if ready(Technique::Heavy) {
            return Some(Technique::Heavy);
        }
        if ready(Technique::Swift) {
            return Some(Technique::Swift);
        }
        None
    }

    /// One technique strike's damage (slice 8): the normal
    /// strike formulas at the technique's percent, with the
    /// finisher's bonus when its line is met, the player's
    /// nature traits as on a normal hit, and an active battle
    /// cry's empowerment. Consumes exactly one damage roll,
    /// like a normal strike.
    fn technique_damage(&mut self, side: Side, technique: Technique, b: &Balance) -> i32 {
        self.technique_damage_empowered(side, technique, b, true)
    }

    fn technique_damage_empowered(
        &mut self,
        side: Side,
        technique: Technique,
        b: &Balance,
        empowered: bool,
    ) -> i32 {
        let (mine, theirs) = match side {
            Side::Player => (self.player, self.foe),
            Side::Foe => (self.foe, self.player),
        };
        let roll = self.rng.below(3) as i32;
        let mut pct = b.technique_damage_pct[technique.index()];
        if technique == Technique::Finisher {
            let target = side.other();
            if self.hp_of(target) * 100 <= self.max_hp_of(target) * b.technique_finisher_line_pct {
                pct = b.technique_finisher_pct;
            }
        }
        let mut damage = if technique == Technique::PowerCast {
            mine.spc + mine.spc / 2 + roll - theirs.def / 4
        } else {
            mine.atk + roll - theirs.def / 2
        };
        damage = (damage.max(1) * pct / 100).max(1);
        if empowered && side == Side::Player {
            if self.counter_armed {
                damage = damage * b.nature_trait_mult_pct / 100;
                self.counter_armed = false;
            } else if self.player_nature >= b.nature_trait_line
                && self.player_hp * 100 <= self.player_max_hp() * b.nature_pinch_hp_pct
            {
                damage = damage * b.nature_trait_mult_pct / 100;
            }
        }
        let idx = Self::side_index(side);
        if empowered && self.technique_buffs[idx] > 0 {
            damage = damage * (100 + b.technique_buff_pct) / 100;
            self.technique_buffs[idx] -= 1;
        }
        damage.max(1)
    }

    /// Resolve one technique action (slice 8) as the acting
    /// side's step. The caller has already ticked the side's
    /// cooldowns and picked the technique.
    fn technique_step(&mut self, actor: Side, technique: Technique, b: &Balance) -> BattleEvent {
        let target = actor.other();
        self.start_technique_cooldown(actor, technique, b);
        match technique {
            Technique::HealingWind => {
                let amount = (self.max_hp_of(actor) * b.technique_heal_pct / 100).max(1);
                let healed = self.heal_side(actor, amount);
                return self.snapshot(actor, BattleEventKind::TechniqueHeal { technique, healed });
            }
            Technique::BattleCry => {
                self.technique_buffs[Self::side_index(actor)] = b.technique_buff_actions;
                return self.snapshot(actor, BattleEventKind::TechniqueBuff { technique });
            }
            Technique::PowerCast => {
                self.spend_mp(actor, b.technique_mp_cost[technique.index()]);
            }
            _ => {}
        }
        let mut damage = self.technique_damage(actor, technique, b);
        if technique == Technique::Double {
            // The second strike rolls its own damage, like a
            // second swing; the event reports the pair together.
            damage += self.technique_damage_empowered(actor, technique, b, false);
        }
        let dealt = self.deal_damage(actor, target, damage, b);
        if technique == Technique::Drain && dealt > 0 && !self.finished() {
            let amount = (dealt * b.technique_drain_pct / 100).max(1);
            self.technique_heals.push_back((actor, technique, amount));
        }
        if !self.finished() {
            self.maybe_counter(target, dealt, b);
        }
        self.snapshot(
            actor,
            BattleEventKind::TechniqueHit {
                technique,
                damage: dealt,
            },
        )
    }

    fn hp_of(&self, side: Side) -> i32 {
        match side {
            Side::Player => self.player_hp,
            Side::Foe => self.foe_hp,
        }
    }

    fn max_hp_of(&self, side: Side) -> i32 {
        match side {
            Side::Player => self.player_max_hp(),
            Side::Foe => self.foe_max_hp(),
        }
    }

    /// Damage after the defender's guard cut (slice 4): a
    /// carrier of the guarding stance takes reduced damage
    /// during the opening rounds.
    fn mitigate(&self, defender: Side, damage: i32, b: &Balance) -> i32 {
        if damage > 0
            && self.round <= b.skill_guard_rounds
            && self.has_skill(defender, Skill::Mamori)
        {
            (damage * (100 - b.skill_guard_pct) / 100).max(1)
        } else {
            damage
        }
    }

    /// Land `damage` on `target` for `attacker`: the guard cut,
    /// the HP subtraction, the nature counter-arm and the winner
    /// check every damaging swing shares. Returns the damage
    /// actually dealt.
    fn deal_damage(&mut self, attacker: Side, target: Side, damage: i32, b: &Balance) -> i32 {
        let dealt = self.mitigate(target, damage, b);
        match target {
            Side::Player => self.player_hp = (self.player_hp - dealt).max(0),
            Side::Foe => self.foe_hp = (self.foe_hp - dealt).max(0),
        }
        // A bad-leaning creature stores the hit it just took: its
        // next attack lands the counter trait (slice 2.5).
        if attacker == Side::Foe && self.player_nature <= -b.nature_trait_line {
            self.counter_armed = true;
        }
        if self.hp_of(target) <= 0 {
            self.winner = Some(attacker);
        }
        dealt
    }

    /// The counter skill (slice 4): a carrier may return a hit
    /// it just took, at the table's percent of the damage dealt.
    fn maybe_counter(&mut self, defender: Side, damage: i32, b: &Balance) {
        if damage > 0
            && !self.finished()
            && self.has_skill(defender, Skill::Counter)
            && self.rng.below(100) < b.skill_counter_pct
        {
            let back = (damage * b.skill_counter_mult_pct / 100).max(1);
            self.follow_ups.push_back((defender, back, Skill::Counter));
        }
    }

    /// The player's cheer: a small heal, usable a limited number of
    /// times per battle, never consuming a turn. Returns None when
    /// no cheer is left, the battle is over, or the creature is
    /// already at full HP.
    pub fn cheer(&mut self, b: &Balance) -> Option<BattleEvent> {
        if self.finished() || self.cheers_left == 0 {
            return None;
        }
        let max = self.player_max_hp();
        if self.player_hp >= max {
            return None;
        }
        let healed = (max * b.cheer_heal_pct / 100)
            .max(1)
            .min(max - self.player_hp);
        self.player_hp += healed;
        self.cheers_left -= 1;
        Some(self.snapshot(Side::Player, BattleEventKind::Cheer { healed }))
    }

    /// Whose weapon a side swings this turn, and for how much: the
    /// damage roll, whether it was a cast (which spends the MP),
    /// and which personality trait rode on it, if any.
    fn strike(&mut self, side: Side, b: &Balance) -> (bool, i32, HitBoost) {
        let (mine, theirs) = match side {
            Side::Player => (self.player, self.foe),
            Side::Foe => (self.foe, self.player),
        };
        let mp = match side {
            Side::Player => self.player_mp,
            Side::Foe => self.foe_mp,
        };
        let tactic = match side {
            Side::Player => self.tactic,
            Side::Foe => Tactic::Balanced,
        };
        // The wholehearted cast (slice 4) spends extra MP for a
        // harder cast; the cast decision reads the real cost.
        let mp_cost = if self.has_skill(side, Skill::Konshin) {
            b.magic_mp_cost + b.skill_cast_extra_mp
        } else {
            b.magic_mp_cost
        };
        let cast = match tactic {
            Tactic::Attack => false,
            Tactic::Magic => mp >= mp_cost,
            Tactic::Balanced => mp >= mp_cost && mine.spc >= mine.atk,
        };
        let roll = self.rng.below(3) as i32;
        let mut damage = if cast {
            mine.spc + mine.spc / 2 + roll - theirs.def / 4
        } else {
            mine.atk + roll - theirs.def / 2
        };
        if !cast && tactic == Tactic::Attack {
            damage = damage * 115 / 100;
        }
        if cast {
            if self.has_skill(side, Skill::Konshin) {
                damage = damage * b.skill_cast_mult_pct / 100;
            }
            match side {
                Side::Player => self.player_mp -= mp_cost,
                Side::Foe => self.foe_mp -= mp_cost,
            }
        }
        // The personality traits (slice 2.5), the player's alone.
        // A stored counter lands first — it is one-shot — and the
        // pinch trait is read off the HP the player swings at.
        let mut boost = HitBoost::None;
        if side == Side::Player {
            if self.counter_armed {
                damage = damage * b.nature_trait_mult_pct / 100;
                self.counter_armed = false;
                boost = HitBoost::Counter;
            } else if self.player_nature >= b.nature_trait_line
                && self.player_hp * 100 <= self.player_max_hp() * b.nature_pinch_hp_pct
            {
                damage = damage * b.nature_trait_mult_pct / 100;
                boost = HitBoost::Pinch;
            }
        }
        (cast, damage.max(1), boost)
    }

    /// Hand the turn over after an action (slice 8 factors
    /// the normal action's tail out so a technique action
    /// ends its turn exactly the same way): after the foe's
    /// action the round either judges at the cap or advances.
    fn advance_turn(&mut self, actor: Side, b: &Balance) {
        if self.finished() {
            return;
        }
        if actor == Side::Foe {
            if self.round >= b.battle_round_cap {
                let player_wins =
                    self.player_hp * self.foe_max_hp() > self.foe_hp * self.player_max_hp();
                self.winner = Some(if player_wins { Side::Player } else { Side::Foe });
            } else {
                self.round += 1;
                self.turn = Side::Player;
                self.poison_ticked = false;
            }
        } else {
            self.turn = Side::Foe;
            self.poison_ticked = false;
        }
    }

    /// Advance the battle by one event. Returns the event, or
    /// None once the battle is finished. Skill beats resolve
    /// inside the pump — follow-ups first, then the acting
    /// side's poison tick, opening strike and low-HP heal, then
    /// its normal action — so one call is always exactly one
    /// announced event, and fighting a battle out is the same
    /// sequence however fast it is played back.
    pub fn step(&mut self, b: &Balance) -> Option<BattleEvent> {
        if self.finished() {
            return None;
        }
        // A drain technique's heal resolves as its own step,
        // right after its strike (slice 8).
        if let Some((side, technique, amount)) = self.technique_heals.pop_front() {
            let healed = self.heal_side(side, amount);
            return Some(self.snapshot(side, BattleEventKind::TechniqueHeal { technique, healed }));
        }
        // Queued follow-ups resolve before the next turn: an
        // extra hit or a returned hit. A returned hit can itself
        // be countered; a counter's hit chains no further.
        if let Some((side, damage, skill)) = self.follow_ups.pop_front() {
            let target = side.other();
            let dealt = self.deal_damage(side, target, damage, b);
            if skill == Skill::Renzoku {
                self.maybe_counter(target, dealt, b);
            }
            return Some(self.snapshot(
                side,
                BattleEventKind::SkillHit {
                    skill,
                    damage: dealt,
                },
            ));
        }
        let actor = self.turn;
        let idx = Self::side_index(actor);
        // Poison ticks once at the victim's turn start; the turn
        // itself still happens on the following steps.
        if !self.poison_ticked && self.poison[idx] > 0 {
            self.poison[idx] -= 1;
            self.poison_ticked = true;
            let damage = (self.max_hp_of(actor) * b.skill_poison_pct_hp / 100).max(1);
            match actor {
                Side::Player => self.player_hp = (self.player_hp - damage).max(0),
                Side::Foe => self.foe_hp = (self.foe_hp - damage).max(0),
            }
            if self.hp_of(actor) <= 0 {
                self.winner = Some(actor.other());
            }
            return Some(self.snapshot(actor, BattleEventKind::Poison { damage }));
        }
        // The opening strike: one hit before the side's first
        // action of the battle.
        if !self.opening_done[idx] && self.has_skill(actor, Skill::Sakigake) {
            self.opening_done[idx] = true;
            let (mine, theirs) = match actor {
                Side::Player => (self.player, self.foe),
                Side::Foe => (self.foe, self.player),
            };
            let roll = self.rng.below(3) as i32;
            let raw =
                ((mine.atk + roll - theirs.def / 2).max(1) * b.skill_first_mult_pct / 100).max(1);
            let dealt = self.deal_damage(actor, actor.other(), raw, b);
            return Some(self.snapshot(
                actor,
                BattleEventKind::SkillHit {
                    skill: Skill::Sakigake,
                    damage: dealt,
                },
            ));
        }
        // The healing light: once per battle, at low HP.
        if self.has_skill(actor, Skill::Iyashi)
            && !self.heal_used[idx]
            && self.hp_of(actor) < self.max_hp_of(actor)
            && self.hp_of(actor) * 100 <= self.max_hp_of(actor) * b.skill_heal_line_pct
        {
            self.heal_used[idx] = true;
            let healed = (self.max_hp_of(actor) * b.skill_heal_pct / 100)
                .max(1)
                .min(self.max_hp_of(actor) - self.hp_of(actor));
            match actor {
                Side::Player => self.player_hp += healed,
                Side::Foe => self.foe_hp += healed,
            }
            return Some(self.snapshot(
                actor,
                BattleEventKind::SkillHeal {
                    skill: Skill::Iyashi,
                    healed,
                },
            ));
        }
        // Active techniques (slice 8): the AI chooses a known
        // technique whose condition, MP and cooldown allow —
        // a pure function of the state, no dice — and it takes
        // the side's action, ending the turn like a normal one.
        // A technique-free battle never reaches a choice and
        // keeps the exact pre-slice-8 dice stream.
        self.tick_technique_cooldowns(actor);
        if let Some(technique) = self.choose_technique(actor, b) {
            let event = self.technique_step(actor, technique, b);
            self.advance_turn(actor, b);
            return Some(event);
        }
        // The side's normal action.
        let (magic, rolled, boost) = self.strike(actor, b);
        let target = actor.other();
        let damage = self.deal_damage(actor, target, rolled, b);
        if !self.finished() {
            if !magic {
                // The double strike and the poison fang ride
                // physical hits only.
                if self.has_skill(actor, Skill::Renzoku) && self.rng.below(100) < b.skill_double_pct
                {
                    let extra = (damage * b.skill_double_mult_pct / 100).max(1);
                    self.follow_ups.push_back((actor, extra, Skill::Renzoku));
                }
                if self.has_skill(actor, Skill::Dokukiba)
                    && self.rng.below(100) < b.skill_poison_pct
                {
                    self.poison[Self::side_index(target)] = b.skill_poison_ticks;
                }
            }
            self.maybe_counter(target, damage, b);
        }
        let event = self.snapshot(
            actor,
            BattleEventKind::Hit {
                magic,
                damage,
                boost,
            },
        );
        self.advance_turn(actor, b);
        Some(event)
    }

    /// Fight the battle out with no cheers (tests and simulations).
    pub fn fight_out(&mut self, b: &Balance) -> Side {
        while !self.finished() {
            self.step(b);
        }
        self.winner.unwrap_or(Side::Foe)
    }
}

/// One entrant in a tournament bracket (slice 2.6). Entrant 0 is
/// always the player's creature: its `foe` block is a snapshot of
/// the creature's stats taken at entry (the kit fights the
/// player's matches with fresh [`Battle`]s off the live stats, so
/// HP and MP restore between matches). Generated entrants carry
/// the foe they were rolled as.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entrant {
    pub foe: Foe,
    pub player: bool,
}

/// One bracket match: two entrant slots (`None` until the matches
/// feeding them are decided) and the winner once it is fought or
/// simulated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BracketMatch {
    pub a: Option<usize>,
    pub b: Option<usize>,
    pub winner: Option<usize>,
}

/// A tournament bracket (slice 2.6): the open cup fields four
/// entrants (semifinal, final — two wins to take it); the
/// examination fields six, with entrants 4 and 5 seeded past the
/// first round (the player's path is three wins: a peer, a bumped
/// seed, then the winner of the other semifinal — in practice the
/// next-rank seed waiting there). Matches the player is not in
/// are settled by [`Bracket::sim_others`] with the same
/// deterministic battle the player fights, so every name on the
/// bracket earned its place. All dice come from the caller's
/// `Rng`, threaded in and out like a battle's.
#[derive(Clone, Debug)]
pub struct Bracket {
    kind: TourneyKind,
    entrants: Vec<Entrant>,
    rounds: Vec<Vec<BracketMatch>>,
    /// Where each match's winner goes: (round, match, fills the
    /// `a` slot). `None` on the final — its winner is the champion.
    next: Vec<Vec<Option<(usize, usize, bool)>>>,
    /// (round, match) of the player's next match, while entered.
    player_match: Option<(usize, usize)>,
    /// The round the player fell in, once out.
    player_out_round: Option<usize>,
    champion: Option<usize>,
}

impl Bracket {
    fn new(kind: TourneyKind, entrants: Vec<Entrant>) -> Bracket {
        let m = |a: Option<usize>, b: Option<usize>| BracketMatch { a, b, winner: None };
        let (rounds, next) = match kind {
            TourneyKind::Open => (
                vec![
                    vec![m(Some(0), Some(1)), m(Some(2), Some(3))],
                    vec![m(None, None)],
                ],
                vec![vec![Some((1, 0, true)), Some((1, 0, false))], vec![None]],
            ),
            TourneyKind::Official => (
                vec![
                    vec![m(Some(0), Some(1)), m(Some(2), Some(3))],
                    vec![m(None, Some(4)), m(None, Some(5))],
                    vec![m(None, None)],
                ],
                vec![
                    vec![Some((1, 0, true)), Some((1, 1, true))],
                    vec![Some((2, 0, true)), Some((2, 0, false))],
                    vec![None],
                ],
            ),
            TourneyKind::Festival => (vec![vec![m(Some(0), Some(1))]], vec![vec![None]]),
        };
        Bracket {
            kind,
            entrants,
            rounds,
            next,
            player_match: Some((0, 0)),
            player_out_round: None,
            champion: None,
        }
    }

    pub fn kind(&self) -> TourneyKind {
        self.kind
    }

    pub fn entrants(&self) -> &[Entrant] {
        &self.entrants
    }

    pub fn rounds(&self) -> &[Vec<BracketMatch>] {
        &self.rounds
    }

    /// The round the player's next match is in (0-based), while
    /// the player is still in the bracket.
    pub fn player_round(&self) -> Option<usize> {
        self.player_match.map(|(r, _)| r)
    }

    /// The entrant the player faces next, while still in.
    pub fn player_opponent(&self) -> Option<usize> {
        let (r, m) = self.player_match?;
        let mt = &self.rounds[r][m];
        match (mt.a, mt.b) {
            (Some(0), other) => other,
            (other, Some(0)) => other,
            _ => None,
        }
    }

    /// The round the player fell in, once out (never set for the
    /// champion).
    pub fn player_out_round(&self) -> Option<usize> {
        self.player_out_round
    }

    /// The champion's entrant index, once the final is decided.
    pub fn champion(&self) -> Option<usize> {
        self.champion
    }

    pub fn player_champion(&self) -> bool {
        self.champion == Some(0)
    }

    fn set_winner(&mut self, r: usize, m: usize, winner: usize) {
        self.rounds[r][m].winner = Some(winner);
        match self.next[r][m] {
            Some((nr, nm, fills_a)) => {
                if fills_a {
                    self.rounds[nr][nm].a = Some(winner);
                } else {
                    self.rounds[nr][nm].b = Some(winner);
                }
            }
            None => self.champion = Some(winner),
        }
    }

    /// Record the player's match result. Returns true when the
    /// tournament is settled for the player: champion, or out.
    pub fn record_player(&mut self, won: bool) -> bool {
        let Some((r, m)) = self.player_match else {
            return true;
        };
        let mt = self.rounds[r][m];
        let foe = match (mt.a, mt.b) {
            (Some(0), other) => other,
            (other, Some(0)) => other,
            _ => None,
        }
        .unwrap_or(0);
        self.set_winner(r, m, if won { 0 } else { foe });
        if won {
            self.player_match = self.next[r][m].map(|(nr, nm, _)| (nr, nm));
            self.champion == Some(0)
        } else {
            self.player_out_round = Some(r);
            self.player_match = None;
            true
        }
    }

    /// Settle every match the player is not in whose fighters are
    /// both known, in round order, until no more can be decided.
    /// Runs on the caller's dice, threaded through each simulation
    /// exactly like a fought battle's.
    pub fn sim_others(&mut self, rng: &mut Rng, b: &Balance) {
        loop {
            let mut progressed = false;
            for r in 0..self.rounds.len() {
                for m in 0..self.rounds[r].len() {
                    let mt = self.rounds[r][m];
                    if mt.winner.is_some() {
                        continue;
                    }
                    let (Some(a), Some(f)) = (mt.a, mt.b) else {
                        continue;
                    };
                    if a == 0 || f == 0 {
                        continue; // the player's match is played, never simulated
                    }
                    let winner = sim_match(&self.entrants, a, f, rng, b);
                    self.set_winner(r, m, winner);
                    progressed = true;
                }
            }
            if !progressed {
                break;
            }
        }
    }
}

/// One simulated match between two generated entrants: a plain
/// battle with no tactic pick, no loyalty drama and no nature
/// traits — the foes have none of those. The first-named entrant
/// swings first each round, like the player does.
fn sim_match(entrants: &[Entrant], a: usize, f: usize, rng: &mut Rng, b: &Balance) -> usize {
    let mut battle = Battle::with_techniques(
        entrants[a].foe.stats,
        entrants[f].foe.stats,
        Tactic::Balanced,
        100,
        0,
        *rng,
        &entrants[a].foe.skills,
        &entrants[f].foe.skills,
        &entrants[a].foe.techniques,
        &entrants[f].foe.techniques,
        b,
    );
    let winner = battle.fight_out(b);
    *rng = battle.rng_state();
    if winner == Side::Player {
        a
    } else {
        f
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn baby() -> (Creature, Balance) {
        let b = Balance::default();
        (Creature::new_baby("モコ".into(), &b), b)
    }

    #[test]
    fn the_opening_table_is_pinned() {
        let b = Balance::default();
        b.validate().unwrap();
        assert_eq!(
            b.start_stats,
            Stats {
                hp: 14,
                mp: 10,
                atk: 8,
                def: 8,
                spc: 8
            }
        );
        assert_eq!(b.start_stats.total(), 48);
        assert_eq!(b.marathon.gain.hp, 3);
        assert_eq!(b.sparring.gain.atk, 2);
        assert_eq!(b.sparring.gain.def, 2);
        assert_eq!(b.meditate.gain.mp, 3);
        assert_eq!(b.magic.gain.spc, 3);
        assert_eq!(b.rest.fatigue, -60);
        // Slice 5: the monthly meal, the free pat, the failure
        // curve, the mood table, SP and the supporters.
        assert_eq!((b.meal_mid_price, b.meal_premium_price), (150, 400));
        assert_eq!(b.meal_refill, 4);
        // Slice 6.1: the tiers' hunger profiles and the
        // low-belly training blunt.
        assert_eq!(
            (b.meal_basic_decay, b.meal_mid_decay, b.meal_premium_decay),
            (2, 1, 1)
        );
        assert_eq!((b.hunger_low_line, b.hunger_gain_pct), (1, 80));
        assert_eq!(
            (
                b.meal_mid_happiness,
                b.meal_mid_stress,
                b.meal_mid_stress_drift
            ),
            (1, -10, -2)
        );
        assert_eq!(
            (
                b.meal_premium_happiness,
                b.meal_premium_stress,
                b.meal_premium_stress_drift,
                b.meal_premium_mood
            ),
            (2, -25, -4, 1)
        );
        assert_eq!(
            (b.play_happiness, b.play_loyalty, b.play_per_week),
            (1, 2, 3)
        );
        assert_eq!(
            (
                b.loyalty_call_answer,
                b.loyalty_tourney_win,
                b.loyalty_great
            ),
            (2, 4, 2)
        );
        assert_eq!(
            (b.fail_start, b.fail_cap_pct, b.fail_fatigue_pct),
            (40, 50, 50)
        );
        assert_eq!(b.mood_mult_pct, [80, 90, 100, 110, 120]);
        assert_eq!(
            (b.sp_train, b.sp_great_extra, b.sp_tourney_win),
            (10, 10, 30)
        );
        assert_eq!(b.skill_cost, [80, 100, 120, 60, 80, 100, 120]);
        assert_eq!(
            (b.supporter_gain_pct, b.bond_per_training, b.bond_event_at),
            (50, 3, 10)
        );
        assert_eq!(b.eval_target_points, 20);
        assert_eq!((b.festival_prize, b.festival_power_extra), (1500, 30));
        assert_eq!((b.evo_young_week, b.evo_young_total), (8, 60));
        assert_eq!((b.evo_adult_week, b.evo_adult_total), (24, 95));
        assert_eq!(b.great_chance_pct, 12);
        assert_eq!(b.great_mult, 2.0);
        assert_eq!(b.nature_base, [10, 0, -10]);
        assert_eq!(b.nature_variance, 30);
        assert_eq!(
            (
                b.nature_call_answer,
                b.nature_call_miss,
                b.nature_great,
                b.nature_slack
            ),
            (2, -3, 2, -2)
        );
        assert_eq!(b.nature_great_tilt, 6);
        assert_eq!(b.nature_slack_max_pct, 10);
        assert_eq!((b.open_round_bump_pct, b.exam_semi_bump_pct), (5, 10));
        assert_eq!(b.nature_trait_line, 20);
        assert_eq!(b.nature_pinch_hp_pct, 30);
        assert_eq!(b.nature_trait_mult_pct, 150);
        assert_eq!(b.inherit_stat_divisor, 10);
        // Slice 4: events, skills, goal, evaluation, factors, titles.
        assert_eq!(b.event_chance_pct, 25);
        assert_eq!((b.skill_double_pct, b.skill_double_mult_pct), (25, 50));
        assert_eq!((b.skill_heal_line_pct, b.skill_heal_pct), (30, 25));
        assert_eq!((b.skill_cast_mult_pct, b.skill_cast_extra_mp), (150, 2));
        assert_eq!((b.skill_counter_pct, b.skill_counter_mult_pct), (30, 50));
        assert_eq!(b.skill_first_mult_pct, 60);
        assert_eq!((b.skill_guard_pct, b.skill_guard_rounds), (30, 2));
        assert_eq!(
            (
                b.skill_poison_pct,
                b.skill_poison_ticks,
                b.skill_poison_pct_hp
            ),
            (25, 3, 6)
        );
        assert_eq!(b.foe_skill_pct, 40);
        assert_eq!(b.goal_evo_margin, 15);
        assert_eq!(
            (b.eval_rank_points, b.eval_win_points, b.eval_miss_penalty),
            (25, 15, 5)
        );
        assert_eq!((b.factor_star2_at, b.factor_star3_at), (30, 50));
        assert_eq!(
            (b.title_skilled_at, b.title_master_at, b.title_legend_at),
            (120, 190, 260)
        );
        assert_eq!(b.title_kind_nature, 60);
    }

    #[test]
    fn the_calendar_is_24_weeks_a_year_and_four_week_blocks() {
        let (mut c, b) = baby();
        assert_eq!((c.year(), c.week_of_year(), c.season()), (1, 1, 0));
        for _ in 0..6 {
            c.apply(Action::Rest, &[], &b);
        }
        assert_eq!((c.week_of_year(), c.season()), (7, 1), "summer at week 7");
        assert!(!c.summary_due(), "week 6 does not close a block");
        let (mut c, b) = baby();
        for _ in 0..4 {
            c.apply(Action::Rest, &[], &b);
        }
        assert!(c.summary_due());
        for _ in 0..20 {
            c.apply(Action::Rest, &[], &b);
        }
        assert_eq!((c.year(), c.week_of_year()), (2, 1));
    }

    #[test]
    fn each_training_feeds_its_stat_and_a_week_passes() {
        // The raw training table: the belly is topped up before
        // each week so the slice-6.1 low-belly blunt stays out
        // of the way (it has its own test).
        let (mut c, b) = baby();
        let o = c.apply(Action::Marathon, &[], &b);
        assert_eq!(o.deltas.hp, 3);
        assert_eq!(c.stats.hp, 17);
        assert_eq!(c.week, 1);
        c.care.hunger = 4;
        let o = c.apply(Action::Sparring, &[], &b);
        assert_eq!((o.deltas.atk, o.deltas.def), (2, 2));
        c.care.hunger = 4;
        let o = c.apply(Action::Meditate, &[], &b);
        assert_eq!(o.deltas.mp, 3);
        c.care.hunger = 4;
        let o = c.apply(Action::Magic, &[], &b);
        assert_eq!(o.deltas.spc, 3);
        assert_eq!(c.trained.total(), 3 + 4 + 3 + 3);
    }

    #[test]
    fn hunger_ticks_down_and_the_monthly_meal_restores_it() {
        let (mut c, b) = baby();
        assert_eq!(c.care.hunger, 3);
        c.apply(Action::Rest, &[], &b);
        assert_eq!(
            c.care.hunger, 1,
            "the basic meal empties two hearts a week (slice 6.1)"
        );
        // The block turns: the meal choice pends, and choosing
        // refills the belly for the month ahead.
        for _ in 0..3 {
            c.apply(Action::Rest, &[], &b);
        }
        assert!(c.pending_meal, "the block boundary pends the choice");
        assert_eq!(c.care.hunger, 0);
        assert_eq!(c.choose_meal(Meal::Basic, &b), Ok(0));
        assert_eq!(c.care.hunger, 4, "the refill caps at a full belly");
        assert!(!c.pending_meal);
        // A paid meal the purse cannot cover is refused whole:
        // no money moves, the choice stays pending.
        let (mut c, b) = baby();
        c.money = 100;
        assert_eq!(
            c.choose_meal(Meal::Premium, &b),
            Err(BuyError::InsufficientFunds)
        );
        assert_eq!(c.money, 100);
        assert!(c.pending_meal);
        assert_eq!(
            c.choose_meal(Meal::Mid, &b),
            Err(BuyError::InsufficientFunds)
        );
        // The premium meal pays its comforts at choice time.
        let (mut c, b) = baby();
        c.money = 500;
        c.care.stress = 60;
        assert_eq!(c.choose_meal(Meal::Premium, &b), Ok(400));
        assert_eq!(c.money, 100);
        assert_eq!(c.meal, Meal::Premium);
        assert_eq!(c.care.stress, 35, "the feast's relief lands at once");
        assert_eq!(c.mood, 3, "and the spirit steps up a notch");
    }

    #[test]
    fn meal_tiers_have_distinct_hunger_profiles() {
        // Slice 6.1: from the same full refill, the free meal
        // runs dry mid-block (and the empty ticks slip the
        // happiness), while both paid tiers just carry the
        // month — the belly empties exactly as it turns.
        let b = Balance::default();
        let run = |meal: Meal| {
            let (mut c, _) = baby();
            c.money = 1_000;
            c.choose_meal(meal, &b).unwrap();
            assert_eq!(c.care.hunger, 4, "every meal refills full");
            let mut belly = Vec::new();
            for _ in 0..4 {
                c.apply(Action::Rest, &[], &b);
                belly.push(c.care.hunger);
            }
            (belly, c.care.happiness)
        };
        let (basic, basic_happy) = run(Meal::Basic);
        assert_eq!(basic, [2, 0, 0, 0], "basic goes hungry before month-end");
        let (mid, mid_happy) = run(Meal::Mid);
        assert_eq!(mid, [3, 2, 1, 0], "the mid meal just sustains the month");
        let (premium, _) = run(Meal::Premium);
        assert_eq!(premium, [3, 2, 1, 0], "the premium sustains too");
        assert!(
            basic_happy < mid_happy,
            "the empty ticks cost the basic month its happiness ({basic_happy} vs {mid_happy})"
        );
        // And the call pressure is back: a basic month played
        // without a single pat ends with the lonely call pending
        // (the happiness slipped to the call line on the empty
        // ticks) — answering or missing it matters again.
        let (mut c, b) = baby();
        c.choose_meal(Meal::Basic, &b).unwrap();
        for _ in 0..4 {
            c.apply(Action::Rest, &[], &b);
        }
        assert_eq!(c.call, Some(Call::Lonely), "hunger speaks as a call again");
    }

    #[test]
    fn a_low_belly_blunts_training_gains_after_the_mood_step() {
        // Slice 6.1: the hunger step of the gain stack sits
        // after mood and before the great-success step. Twins
        // share a name, so their dice agree roll for roll; only
        // the belly differs.
        let b = Balance::default();
        let train = |hunger: i32, mood: i32| {
            let (mut c, _) = baby();
            c.care.hunger = hunger;
            c.mood = mood;
            let out = c.apply(Action::Marathon, &[], &b);
            (c.stats.hp, out.hungry)
        };
        // A full belly at a plain mood: the row lands whole.
        assert_eq!(train(4, 2), (17, false), "HP 14 + 3");
        // A low belly: 3 × 0.8 rounds to 2, and the outcome
        // says why.
        assert_eq!(train(1, 2), (16, true), "HP 14 + 2 on an empty stomach");
        // The stacking order, pinned: at the best mood the fed
        // twin gains 3 × 1.2 → 4; the hungry twin applies mood
        // first (→ 4) and hunger second (4 × 0.8 → 3). Hunger
        // first would give 2 × 1.2 → 2 instead.
        assert_eq!(train(4, 4), (18, false));
        assert_eq!(train(1, 4), (17, true), "mood, then hunger");
        // Resting is not a training: a low belly never flags it.
        let (mut c, _) = baby();
        c.care.hunger = 0;
        let out = c.apply(Action::Rest, &[], &b);
        assert!(!out.hungry);
    }

    #[test]
    fn an_unanswered_call_is_a_care_mistake_and_a_pat_answers_it() {
        // Since slice 5 the only call is loneliness, and the free
        // pat is its answer — the week's action no longer matters.
        let (mut c, b) = baby();
        c.care.happiness = 1;
        c.call = Some(Call::Lonely);
        let o = c.apply(Action::Marathon, &[], &b);
        assert!(o.mistake);
        assert_eq!(c.care.mistakes, 1);
        let (mut c, b) = baby();
        c.care.happiness = 1;
        c.call = Some(Call::Lonely);
        let loyalty = c.care.loyalty;
        assert!(c.pet(&b), "the pat lands");
        assert!(c.call_answered);
        assert_eq!(
            c.care.loyalty,
            loyalty + b.play_loyalty + b.loyalty_call_answer,
            "the pat pays its small bond, the answer a little more"
        );
        let o = c.apply(Action::Marathon, &[], &b);
        assert!(!o.mistake);
        assert_eq!(c.care.mistakes, 0);
        assert_eq!(
            c.care.loyalty,
            loyalty + b.play_loyalty + b.loyalty_call_answer + b.marathon.loyalty,
            "and the week itself adds only the training row's drift"
        );
        // A leftover hungry call from an old save settles silently:
        // it is never produced any more and never a mistake.
        let (mut c, b) = baby();
        c.call = Some(Call::Hungry);
        assert!(!c.apply(Action::Marathon, &[], &b).mistake);
    }

    #[test]
    fn fatigue_halves_training_then_refuses_it() {
        let (mut c, b) = baby();
        c.care.fatigue = 70;
        let o = c.apply(Action::Marathon, &[], &b);
        assert!(o.tired && !o.forced_rest);
        assert_eq!(o.deltas.hp, 1, "3 halved is 1 (rounded down, min 1)");
        let (mut c, b) = baby();
        c.care.fatigue = 100;
        let hp = c.stats.hp;
        let o = c.apply(Action::Marathon, &[], &b);
        assert!(o.forced_rest);
        assert_eq!(o.effective, Action::Rest);
        assert_eq!(c.stats.hp, hp, "no training happened");
        assert_eq!(c.care.fatigue, 40, "the week became a rest (-60)");
        assert!(!o.mistake, "a forced rest is never a care mistake");
    }

    #[test]
    fn evolution_needs_both_the_week_and_the_total() {
        let (mut c, b) = baby();
        // Eight weeks of pure rest: the week arrives, the total does not.
        for _ in 0..8 {
            assert_eq!(c.apply(Action::Rest, &[], &b).evolved, None);
        }
        assert_eq!(c.stage, Stage::Baby);
        // A trained baby crosses both lines at week 8.
        let (mut c, b) = baby();
        let plan = [
            Action::Marathon,
            Action::Sparring,
            Action::Rest,
            Action::Marathon,
            Action::Sparring,
            Action::Rest,
            Action::Meditate,
            Action::Magic,
        ];
        let mut last = None;
        for a in plan {
            last = c.apply(a, &[], &b).evolved;
        }
        assert_eq!(last, Some(Stage::Young));
        assert_eq!(c.stage, Stage::Young);
        assert!(c.total() >= b.evo_young_total, "total {}", c.total());
    }

    #[test]
    fn block_gains_accumulate_until_taken() {
        let (mut c, b) = baby();
        c.apply(Action::Marathon, &[], &b);
        c.apply(Action::Sparring, &[], &b);
        let gains = c.take_block_gains();
        assert_eq!((gains.hp, gains.atk, gains.def), (3, 2, 2));
        assert_eq!(c.take_block_gains().total(), 0);
    }

    #[test]
    fn stats_and_care_stay_in_range() {
        let (mut c, b) = baby();
        for _ in 0..60 {
            c.apply(Action::Marathon, &[], &b);
        }
        assert!(c.stats.hp <= 99);
        assert!((0..=4).contains(&c.care.hunger));
        assert!((0..=100).contains(&c.care.fatigue));
    }

    #[test]
    fn a_creature_round_trips_through_json() {
        let (mut c, b) = baby();
        c.apply(Action::Sparring, &[], &b);
        let text = serde_json::to_string(&c).unwrap();
        let back: Creature = serde_json::from_str(&text).unwrap();
        assert_eq!(back, c);
    }

    #[test]
    fn a_great_success_multiplies_gains_but_not_costs() {
        let b = Balance {
            great_chance_pct: 100,
            ..Balance::default()
        };
        let (mut c, _) = baby();
        let o = c.apply(Action::Marathon, &[], &b);
        assert!(o.great);
        assert_eq!(o.deltas.hp, 6, "3 x 2.0");
        assert_eq!(c.stats.hp, 20);
        assert_eq!(c.trained.hp, 6, "the tendency record sees the real gains");
        assert_eq!(c.care.fatigue, 12, "the fatigue cost is never multiplied");
        // Sparring doubles both of its stats.
        let o = c.apply(Action::Sparring, &[], &b);
        assert!(o.great);
        assert_eq!((o.deltas.atk, o.deltas.def), (4, 4));
    }

    #[test]
    fn the_great_multiplier_and_chance_come_from_the_table() {
        let b = Balance {
            great_chance_pct: 0,
            ..Balance::default()
        };
        let (mut c, _) = baby();
        let o = c.apply(Action::Marathon, &[], &b);
        assert!(!o.great, "a 0% table never rolls a great success");
        assert_eq!(o.deltas.hp, 3);
        // A fractional multiplier rounds to the nearest point.
        let b = Balance {
            great_chance_pct: 100,
            great_mult: 1.5,
            ..Balance::default()
        };
        let (mut c, _) = baby();
        let o = c.apply(Action::Marathon, &[], &b);
        assert!(o.great);
        assert_eq!(o.deltas.hp, 5, "3 x 1.5 = 4.5, rounded to 5");
        // A tired great success is halved first, then multiplied.
        let (mut c, _) = baby();
        c.care.fatigue = 70;
        let o = c.apply(Action::Marathon, &[], &b);
        assert!(o.tired && o.great);
        assert_eq!(o.deltas.hp, 2, "(3 halved to 1) x 1.5 = 1.5, rounded to 2");
    }

    #[test]
    fn rests_and_forced_rests_never_roll_a_great_success() {
        let b = Balance {
            great_chance_pct: 100,
            ..Balance::default()
        };
        let (mut c, _) = baby();
        assert!(
            !c.apply(Action::Rest, &[], &b).great,
            "rest is not a training"
        );
        let (mut c, _) = baby();
        c.care.fatigue = 100;
        let o = c.apply(Action::Marathon, &[], &b);
        assert!(o.forced_rest && !o.great, "the week became a rest");
    }

    #[test]
    fn the_dice_are_deterministic_and_survive_a_save_round_trip() {
        let b = Balance::default();
        let plan = [
            Action::Marathon,
            Action::Sparring,
            Action::Meditate,
            Action::Magic,
            Action::Marathon,
            Action::Sparring,
        ];
        let run = |c: &mut Creature| {
            plan.iter()
                .map(|a| c.apply(*a, &[], &b).great)
                .collect::<Vec<_>>()
        };
        let (mut a, _) = baby();
        let (mut twin, _) = baby();
        assert_eq!(
            run(&mut a),
            run(&mut twin),
            "same name, same history, same dice"
        );
        // A save / load mid-sequence keeps the sequence (no reroll).
        let (mut c, _) = baby();
        let mut seq = Vec::new();
        for (i, act) in plan.iter().enumerate() {
            if i == 3 {
                let text = serde_json::to_string(&c).unwrap();
                c = serde_json::from_str(&text).unwrap();
            }
            seq.push(c.apply(*act, &[], &b).great);
        }
        let (mut a2, _) = baby();
        assert_eq!(seq, run(&mut a2));
        // The pinned opening sequence for the default name: no great
        // successes in the first rolls (the kit's opening tests rely
        // on plain gains).
        let (mut moko, _) = baby();
        assert!(!moko.apply(Action::Marathon, &[], &b).great);
        assert!(!moko.apply(Action::Sparring, &[], &b).great);
    }

    #[test]
    fn a_newborn_starts_with_the_purse_and_the_lowest_rank() {
        let (c, b) = baby();
        assert_eq!(c.money, b.start_money);
        assert_eq!(c.money, 300);
        assert_eq!(c.rank, Rank::C);
        assert_eq!((c.tourney_entries, c.tourney_wins), (0, 0));
        assert_eq!(Rank::C.next(), Some(Rank::B));
        assert_eq!(Rank::S.next(), None);
    }

    #[test]
    fn the_official_examination_runs_in_season_final_weeks() {
        let (mut c, b) = baby();
        assert!(!c.official_available(), "week 1 is no examination");
        assert_eq!(c.weeks_until_official(), 5);
        for _ in 0..5 {
            c.apply(Action::Rest, &[], &b);
        }
        assert!(c.official_available(), "week 6 closes the season");
        assert_eq!(c.weeks_until_official(), 0);
        c.apply(Action::Rest, &[], &b);
        assert!(!c.official_available());
        assert_eq!(c.weeks_until_official(), 5);
    }

    #[test]
    fn a_tournament_week_costs_fatigue_and_answers_no_call() {
        let (mut c, b) = baby();
        let week = c.begin_tournament(&b);
        assert!(!week.mistake, "no call was pending");
        assert_eq!(c.week, 1);
        assert_eq!(c.care.fatigue, 20, "the entry fatigue, win or lose");
        assert_eq!(
            c.care.hunger, 1,
            "the weekly tick still runs (basic decay since 6.1)"
        );
        assert_eq!(c.tourney_entries, 1);
        // A pending call goes unanswered by a tournament (the
        // only call since slice 5 is loneliness).
        let (mut c, b) = baby();
        c.call = Some(Call::Lonely);
        let week = c.begin_tournament(&b);
        assert!(week.mistake);
        assert_eq!(c.care.mistakes, 1);
    }

    #[test]
    fn foes_are_generated_on_the_creatures_own_dice() {
        let (mut a, b) = baby();
        let (mut twin, _) = baby();
        let fa = a.make_foe(TourneyKind::Open, &b);
        let ft = twin.make_foe(TourneyKind::Open, &b);
        assert_eq!(fa, ft, "same name, same history, same foe");
        // The open foe stands near the creature's own total (48).
        assert!(
            (40..=56).contains(&fa.stats.total()),
            "open foe total {}",
            fa.stats.total()
        );
        assert!(fa.stats.hp >= 6, "the HP floor holds");
        assert_eq!(fa.rank, Rank::C);
        // The examination fields the NEXT rank's power row (B = 75).
        let (mut c, b) = baby();
        let exam = c.make_foe(TourneyKind::Official, &b);
        assert_eq!(exam.rank, Rank::B);
        assert!(
            (70..=80).contains(&exam.stats.total()),
            "exam foe total {}",
            exam.stats.total()
        );
    }

    #[test]
    fn an_official_win_promotes_and_pays_a_win_washes_stress() {
        let (mut c, b) = baby();
        c.care.stress = 50;
        let r = c.finish_tournament(TourneyKind::Official, true, &b);
        assert_eq!(r.prize, 500, "the C-row official prize");
        assert_eq!(r.ranked_up, Some(Rank::B));
        assert_eq!(c.rank, Rank::B);
        assert_eq!(c.money, 300 + 500);
        assert_eq!(c.care.stress, 20, "50 - 30 for the win");
        assert_eq!(c.tourney_wins, 1);
        // Losing the examination pays nothing and relieves nothing.
        let r = c.finish_tournament(TourneyKind::Official, false, &b);
        assert_eq!(r.prize, 0);
        assert_eq!(r.ranked_up, None);
        assert_eq!(c.care.stress, 20);
        // At S the examination is a defense: prize, no promotion.
        c.rank = Rank::S;
        let r = c.finish_tournament(TourneyKind::Official, true, &b);
        assert_eq!(r.prize, 2000);
        assert_eq!(r.ranked_up, None);
        assert_eq!(c.rank, Rank::S);
    }

    #[test]
    fn an_open_win_pays_by_rank_and_a_loss_pays_the_consolation() {
        let (mut c, b) = baby();
        let r = c.finish_tournament(TourneyKind::Open, true, &b);
        assert_eq!(r.prize, 300, "the C-row open prize");
        let r = c.finish_tournament(TourneyKind::Open, false, &b);
        assert_eq!(r.prize, 50, "the consolation");
        assert_eq!(c.money, 300 + 300 + 50);
        c.rank = Rank::A;
        let r = c.finish_tournament(TourneyKind::Open, true, &b);
        assert_eq!(r.prize, 800, "the A-row open prize");
    }

    /// Drive a bracket the way the kit does: simulate the matches
    /// the player is not in, then record the player's results.
    fn drive_bracket(
        c: &mut Creature,
        kind: TourneyKind,
        b: &Balance,
        results: &[bool],
    ) -> Bracket {
        let mut bracket = c.make_bracket(kind, b);
        let mut rng = c.rng;
        bracket.sim_others(&mut rng, b);
        for &won in results {
            assert!(bracket.player_opponent().is_some(), "a match waits");
            let done = bracket.record_player(won);
            bracket.sim_others(&mut rng, b);
            if done {
                break;
            }
        }
        c.rng = rng;
        bracket
    }

    #[test]
    fn brackets_have_the_decided_shapes() {
        let (mut c, b) = baby();
        let open = c.make_bracket(TourneyKind::Open, &b);
        assert_eq!(open.entrants().len(), 4, "the open cup fields four");
        assert_eq!(open.rounds().len(), 2, "semifinal and final");
        assert_eq!(open.rounds()[0].len(), 2);
        assert_eq!(open.rounds()[1].len(), 1);
        assert!(open.entrants()[0].player);
        assert_eq!(open.player_round(), Some(0));
        assert_eq!(open.player_opponent(), Some(1));
        // The far-side pair carries the per-round bump: their totals
        // (45..=54 off a 48 base) sit above a plain peer's (43..=52).
        for e in &open.entrants()[2..] {
            assert!((45..=54).contains(&e.foe.stats.total()), "far total");
        }
        assert!((43..=52).contains(&open.entrants()[1].foe.stats.total()));

        let (mut c, b) = baby();
        let exam = c.make_bracket(TourneyKind::Official, &b);
        assert_eq!(exam.entrants().len(), 6, "the examination fields six");
        assert_eq!(exam.rounds().len(), 3, "three wins to pass");
        // The seeds wait in the semifinals' second slots.
        assert_eq!(exam.rounds()[1][0].b, Some(4));
        assert_eq!(exam.rounds()[1][1].b, Some(5));
        // The final seed is the next rank's power row, exactly.
        let seed = &exam.entrants()[5];
        assert_eq!(seed.foe.rank, Rank::B);
        assert_eq!(seed.foe.stats.total(), 75, "the B power row");
        // The semifinal seed is a bumped peer (47..=58 off 48).
        assert!((47..=58).contains(&exam.entrants()[4].foe.stats.total()));
    }

    #[test]
    fn brackets_are_deterministic_for_the_same_dice() {
        let (mut a, b) = baby();
        let (mut twin, _) = baby();
        let ka = drive_bracket(&mut a, TourneyKind::Official, &b, &[true, true, true]);
        let kt = drive_bracket(&mut twin, TourneyKind::Official, &b, &[true, true, true]);
        assert_eq!(ka.entrants(), kt.entrants(), "same name, same field");
        assert_eq!(ka.rounds(), kt.rounds(), "same results everywhere");
        assert_eq!(ka.champion(), kt.champion());
        assert!(ka.player_champion());
    }

    #[test]
    fn an_open_champion_takes_the_prize_and_the_record() {
        let (mut c, b) = baby();
        c.care.stress = 50;
        c.begin_tournament(&b);
        let bracket = drive_bracket(&mut c, TourneyKind::Open, &b, &[true, true]);
        assert!(bracket.player_champion(), "two wins take the cup");
        let r = c.finish_tournament(TourneyKind::Open, bracket.player_champion(), &b);
        assert_eq!(r.prize, 300, "the C-row open prize");
        assert_eq!(c.money, 300 + 300);
        assert_eq!(c.tourney_wins, 1, "one tournament, one title");
        assert_eq!(c.tourney_entries, 1);
        assert_eq!(c.care.stress, 20, "the win washes stress away");
    }

    #[test]
    fn an_open_exit_still_pays_the_consolation_once() {
        let (mut c, b) = baby();
        c.begin_tournament(&b);
        let bracket = drive_bracket(&mut c, TourneyKind::Open, &b, &[false]);
        assert_eq!(bracket.player_out_round(), Some(0), "out in the semifinal");
        assert!(!bracket.player_champion());
        let r = c.finish_tournament(TourneyKind::Open, false, &b);
        assert_eq!(r.prize, 50, "the consolation, once");
        assert_eq!(c.money, 300 + 50);
        assert_eq!(c.tourney_wins, 0);
        // Even a final loss pays no more than the consolation.
        let (mut c, b) = baby();
        let bracket = drive_bracket(&mut c, TourneyKind::Open, &b, &[true, false]);
        assert_eq!(bracket.player_out_round(), Some(1), "out in the final");
        let r = c.finish_tournament(TourneyKind::Open, bracket.player_champion(), &b);
        assert_eq!(r.prize, 50);
    }

    #[test]
    fn an_exam_champion_promotes_after_three_wins() {
        let (mut c, b) = baby();
        c.begin_tournament(&b);
        let bracket = drive_bracket(&mut c, TourneyKind::Official, &b, &[true, true, true]);
        assert!(bracket.player_champion());
        let r = c.finish_tournament(TourneyKind::Official, true, &b);
        assert_eq!(r.ranked_up, Some(Rank::B));
        assert_eq!(r.prize, 500);
        assert_eq!(c.rank, Rank::B);
    }

    #[test]
    fn an_exam_exit_promotes_nothing_and_pays_nothing() {
        let (mut c, b) = baby();
        c.begin_tournament(&b);
        let bracket = drive_bracket(&mut c, TourneyKind::Official, &b, &[true, false]);
        assert_eq!(bracket.player_out_round(), Some(1), "out in the semifinal");
        let r = c.finish_tournament(TourneyKind::Official, bracket.player_champion(), &b);
        assert_eq!(r.prize, 0);
        assert_eq!(r.ranked_up, None);
        assert_eq!(c.rank, Rank::C);
        assert_eq!(c.money, 300, "the purse is untouched");
    }

    #[test]
    fn the_other_side_always_produces_a_finalist() {
        // The player falls in the first round of the examination;
        // the bracket still completes and crowns a generated foe.
        let (mut c, b) = baby();
        let bracket = drive_bracket(&mut c, TourneyKind::Official, &b, &[false]);
        let champion = bracket.champion().expect("a champion is crowned");
        assert_ne!(champion, 0, "not the fallen player");
        let final_match = &bracket.rounds()[2][0];
        assert_eq!(final_match.winner, Some(champion));
        assert!(final_match.a.is_some() && final_match.b.is_some());
        // Same for the open cup after a semifinal exit.
        let (mut c, b) = baby();
        let bracket = drive_bracket(&mut c, TourneyKind::Open, &b, &[false]);
        assert!(bracket.champion().is_some_and(|w| w != 0));
    }

    #[test]
    fn a_battle_is_deterministic_for_the_same_dice() {
        let b = Balance::default();
        let stats = Stats {
            hp: 20,
            mp: 10,
            atk: 12,
            def: 9,
            spc: 11,
        };
        let run = || {
            let mut battle = Battle::new(stats, stats, Tactic::Balanced, 80, 0, Rng::new(42), &b);
            let mut events = Vec::new();
            while let Some(e) = battle.step(&b) {
                events.push(e);
            }
            (events, battle.winner())
        };
        let (events_a, winner_a) = run();
        let (events_b, winner_b) = run();
        assert_eq!(events_a, events_b, "same seed, same fight");
        assert_eq!(winner_a, winner_b);
        assert!(!events_a.is_empty());
    }

    #[test]
    fn battles_end_by_ko_or_by_the_round_cap_judgment() {
        let b = Balance::default();
        // A heavyweight against a weakling: a KO, well before the cap.
        let strong = Stats {
            hp: 40,
            mp: 0,
            atk: 30,
            def: 20,
            spc: 5,
        };
        let weak = Stats {
            hp: 10,
            mp: 0,
            atk: 4,
            def: 2,
            spc: 3,
        };
        let mut battle = Battle::new(strong, weak, Tactic::Attack, 100, 0, Rng::new(7), &b);
        assert_eq!(battle.fight_out(&b), Side::Player);
        assert_eq!(battle.foe_hp(), 0, "a KO, not a judgment");
        assert!(battle.round() <= b.battle_round_cap);
        // Two walls that cannot hurt each other: the cap judges on
        // HP percent, and a tie goes to the foe.
        let wall = Stats {
            hp: 30,
            mp: 0,
            atk: 2,
            def: 99,
            spc: 2,
        };
        let mut battle = Battle::new(wall, wall, Tactic::Balanced, 100, 0, Rng::new(9), &b);
        assert_eq!(battle.fight_out(&b), Side::Foe, "equal percents: foe");
        assert_eq!(battle.round(), b.battle_round_cap);
    }

    #[test]
    fn casts_spend_mp_and_fall_back_to_physical_when_it_runs_out() {
        let b = Balance::default();
        let mage = Stats {
            hp: 30,
            mp: 3,
            atk: 4,
            def: 5,
            spc: 20,
        };
        let dummy = Stats {
            hp: 99,
            mp: 0,
            atk: 1,
            def: 0,
            spc: 1,
        };
        let mut battle = Battle::new(mage, dummy, Tactic::Magic, 100, 0, Rng::new(3), &b);
        let first = battle.step(&b).unwrap();
        assert!(
            matches!(first.kind, BattleEventKind::Hit { magic: true, .. }),
            "the first strike is a cast: {:?}",
            first.kind
        );
        assert_eq!(first.player_mp, 0, "the cast spent the MP");
        battle.step(&b).unwrap(); // the foe's turn
        let second = battle.step(&b).unwrap();
        assert!(
            matches!(second.kind, BattleEventKind::Hit { magic: false, .. }),
            "no MP left: a physical fallback"
        );
    }

    #[test]
    fn low_loyalty_may_ignore_the_tactic_and_a_cheer_heals_a_limited_number_of_times() {
        let b = Balance::default();
        let stats = Stats {
            hp: 20,
            mp: 10,
            atk: 10,
            def: 8,
            spc: 10,
        };
        // Loyalty 0 with the shipped line: the coin flip is the
        // dice's first roll; seed 2 lands on "ignored".
        let mut ignored = None;
        for seed in 0..10 {
            let battle = Battle::new(stats, stats, Tactic::Attack, 0, 0, Rng::new(seed), &b);
            if battle.tactics_ignored() {
                assert_eq!(battle.tactic(), Tactic::Balanced);
                ignored = Some(());
                break;
            }
        }
        assert!(ignored.is_some(), "some seed's creature won't listen");
        // A loyal creature always keeps the pick.
        for seed in 0..10 {
            let battle = Battle::new(stats, stats, Tactic::Attack, 100, 0, Rng::new(seed), &b);
            assert!(!battle.tactics_ignored());
            assert_eq!(battle.tactic(), Tactic::Attack);
        }
        // Cheers: capped, and each heals the table's percent.
        let mut battle = Battle::new(stats, stats, Tactic::Balanced, 100, 0, Rng::new(5), &b);
        assert!(battle.cheer(&b).is_none(), "full HP: nothing to heal");
        battle.step(&b).unwrap(); // player hits
        battle.step(&b).unwrap(); // foe hits back
        let hurt = battle.player_hp();
        assert!(hurt < 20);
        let ev = battle.cheer(&b).unwrap();
        assert_eq!(
            ev.kind,
            BattleEventKind::Cheer {
                healed: battle.player_hp() - hurt
            }
        );
        assert_eq!(battle.cheers_left(), b.cheer_max - 1);
    }

    #[test]
    fn the_shop_applies_at_once_and_never_overspends() {
        // Since slice 5 the shop sells stat boosts only — food
        // moved to the monthly meal choice.
        let (mut c, b) = baby();
        c.money = 1000;
        // A stat boost is permanent and priced high.
        let atk = c.stats.atk;
        let paid = c.buy(ShopItem::AtkUp, &b).unwrap();
        assert_eq!(paid, 600);
        assert_eq!(c.stats.atk, atk + 1);
        assert_eq!(c.money, 400);
        // A maxed stat refuses the boost instead of wasting the money.
        c.stats.atk = 99;
        let money = c.money;
        assert_eq!(c.buy(ShopItem::AtkUp, &b), Err(BuyError::Maxed));
        assert_eq!(c.money, money);
        // Insufficient funds are refused, never negative.
        c.money = 10;
        assert_eq!(c.buy(ShopItem::HpUp, &b), Err(BuyError::InsufficientFunds));
        assert_eq!(c.money, 10);
    }

    #[test]
    fn a_pre_slice_2_save_loads_with_the_new_defaults() {
        // A slice-1 save: no money / rank / record fields at all.
        let text = r#"{"name":"モコ","stats":{"hp":14,"mp":10,"atk":8,"def":8,"spc":8},
            "care":{"hunger":3,"happiness":3,"fatigue":0,"stress":0,"loyalty":30,"mistakes":0},
            "stage":"Baby","week":3,"call":null,
            "trained":{"hp":0,"mp":0,"atk":0,"def":0,"spc":0},
            "block_gains":{"hp":0,"mp":0,"atk":0,"def":0,"spc":0}}"#;
        let c: Creature = serde_json::from_str(text).unwrap();
        assert_eq!(c.money, 300, "the shipped starting purse");
        assert_eq!(c.rank, Rank::C);
        assert_eq!((c.tourney_entries, c.tourney_wins), (0, 0));
        assert_eq!(c.week, 3, "the old fields survive untouched");
    }

    // ---- personality (slice 2.5)

    #[test]
    fn nature_bands_follow_the_mf2_thresholds() {
        for (v, band) in [
            (100, NatureBand::Best),
            (60, NatureBand::Best),
            (59, NatureBand::Good),
            (20, NatureBand::Good),
            (19, NatureBand::Neutral),
            (0, NatureBand::Neutral),
            (-19, NatureBand::Neutral),
            (-20, NatureBand::Bad),
            (-59, NatureBand::Bad),
            (-60, NatureBand::Worst),
            (-100, NatureBand::Worst),
        ] {
            assert_eq!(nature_band(v), band, "nature {v}");
        }
    }

    #[test]
    fn a_newborns_nature_is_its_born_roll_and_stays_in_range() {
        let b = Balance::default();
        // The pinned baby: base +10, the name dice's variance roll
        // lands at -16, so モコ is born at -6 (a hair bad-leaning:
        // slack chance still 0, tilt still 0 — the earlier slices'
        // dice sequences are untouched, as their tests pin).
        let (c, _) = baby();
        assert_eq!(c.nature, -6);
        // Same name, same nature; the roll never leaves base ±
        // variance, whatever the name.
        for name in ["モコ", "ポチ", "タマ", "ゴン", "ルル", "a", "クリス"] {
            let c = Creature::new_baby(name.into(), &b);
            assert_eq!(c.nature, Creature::new_baby(name.into(), &b).nature);
            assert!(
                (-20..=40).contains(&c.nature),
                "{name} born at {} (base 10 ± 30)",
                c.nature
            );
        }
        // A zero-variance table pins every newborn to the base.
        let b0 = Balance {
            nature_variance: 0,
            ..Balance::default()
        };
        assert_eq!(Creature::new_baby("だれか".into(), &b0).nature, 10);
    }

    #[test]
    fn the_great_chance_tilts_with_nature_and_floors_at_one_percent() {
        let b = Balance::default();
        assert_eq!(great_chance_for(0, &b), 12, "no tilt at neutral");
        assert_eq!(great_chance_for(100, &b), 18, "+6 at the top");
        assert_eq!(great_chance_for(-100, &b), 6, "-6 at the bottom");
        assert_eq!(great_chance_for(50, &b), 15, "linear in between");
        assert_eq!(great_chance_for(-50, &b), 9);
        // The floor: a thin table chance can shrink but not vanish.
        let thin = Balance {
            great_chance_pct: 3,
            ..Balance::default()
        };
        assert_eq!(great_chance_for(-100, &thin), 1);
        // ...except a 0% table, which stays an off-switch.
        let off = Balance {
            great_chance_pct: 0,
            ..Balance::default()
        };
        assert_eq!(great_chance_for(100, &off), 0);
        // And the cap holds at the top.
        let sure = Balance {
            great_chance_pct: 100,
            ..Balance::default()
        };
        assert_eq!(great_chance_for(100, &sure), 100);
    }

    #[test]
    fn the_slack_chance_scales_with_a_bad_nature_only() {
        let b = Balance::default();
        assert_eq!(slack_chance_for(100, &b), 0);
        assert_eq!(slack_chance_for(0, &b), 0);
        assert_eq!(slack_chance_for(-6, &b), 0, "6 x 10 / 100 rounds to 0");
        assert_eq!(slack_chance_for(-50, &b), 5);
        assert_eq!(slack_chance_for(-100, &b), 10, "the table max");
    }

    #[test]
    fn a_slack_training_halves_gains_blocks_greats_and_drifts_bad_ward() {
        // A table where slack is certain for a fully bad nature,
        // and greats would be certain too — slack must win.
        let b = Balance {
            nature_slack_max_pct: 100,
            great_chance_pct: 100,
            ..Balance::default()
        };
        let (mut c, _) = baby();
        c.nature = -100;
        let o = c.apply(Action::Marathon, &[], &b);
        assert!(o.slack);
        assert!(!o.great, "no great success rides on a slacked week");
        assert_eq!(o.deltas.hp, 1, "3 halved (the tired path)");
        assert_eq!(c.stats.hp, 15);
        assert_eq!(c.nature, -100, "the -2 drift, clamped at the floor");
        // At -99 the drift shows: 99% slack still fires on this
        // creature's dice (its first roll is 66), and -99 - 2
        // clamps to -100.
        let (mut c, _) = baby();
        c.nature = -99;
        let o = c.apply(Action::Marathon, &[], &b);
        assert!(o.slack);
        assert_eq!(c.nature, -100);
        // A neutral or good nature never slacks, even at max table.
        for nature in [0, 50, 100] {
            let (mut c, _) = baby();
            c.nature = nature;
            for _ in 0..4 {
                assert!(!c.apply(Action::Marathon, &[], &b).slack);
                c.care.fatigue = 0;
            }
        }
    }

    #[test]
    fn slack_never_applies_to_rests_or_a_forced_rest() {
        let b = Balance {
            nature_slack_max_pct: 100,
            ..Balance::default()
        };
        let (mut c, _) = baby();
        c.nature = -100;
        assert!(
            !c.apply(Action::Rest, &[], &b).slack,
            "rest is not a training"
        );
        let (mut c, _) = baby();
        c.nature = -100;
        c.care.fatigue = 100;
        let o = c.apply(Action::Marathon, &[], &b);
        assert!(o.forced_rest && !o.slack, "the week became a rest");
    }

    #[test]
    fn nature_drifts_with_calls_greats_and_clamps_at_both_ends() {
        let b = Balance::default();
        // An answered call nudges good-ward (the pat answers,
        // the drift lands when the week resolves).
        let (mut c, _) = baby();
        c.nature = 0;
        c.call = Some(Call::Lonely);
        assert!(c.pet(&b));
        let o = c.apply(Action::Marathon, &[], &b);
        assert!(!o.mistake);
        assert_eq!(c.nature, 2, "the answered-call drift");
        // A missed call nudges bad-ward (and is still a mistake).
        let (mut c, _) = baby();
        c.nature = 0;
        c.call = Some(Call::Lonely);
        let o = c.apply(Action::Marathon, &[], &b);
        assert!(o.mistake);
        assert_eq!(c.nature, -3, "the missed-call drift");
        // A tournament week answers no call: same bad-ward drift.
        let (mut c, _) = baby();
        c.nature = 0;
        c.call = Some(Call::Lonely);
        c.begin_tournament(&b);
        assert_eq!(c.nature, -3);
        // A great success is the praised beat.
        let sure = Balance {
            great_chance_pct: 100,
            ..Balance::default()
        };
        let (mut c, _) = baby();
        c.nature = 0;
        let o = c.apply(Action::Marathon, &[], &sure);
        assert!(o.great);
        assert_eq!(c.nature, 2, "the great-success drift");
        // The axis clamps at both ends.
        let (mut c, _) = baby();
        c.nature = 99;
        c.call = Some(Call::Lonely);
        assert!(c.pet(&b));
        c.apply(Action::Marathon, &[], &b);
        assert_eq!(c.nature, 100);
        let (mut c, _) = baby();
        c.nature = -99;
        c.call = Some(Call::Lonely);
        c.apply(Action::Marathon, &[], &b);
        assert_eq!(c.nature, -100);
    }

    #[test]
    fn a_pre_slice_2_5_save_derives_the_nature_it_was_born_with() {
        // The slice-2-era save shape: every field but nature.
        let text = r#"{"name":"モコ","stats":{"hp":20,"mp":10,"atk":8,"def":8,"spc":8},
            "care":{"hunger":3,"happiness":3,"fatigue":0,"stress":0,"loyalty":30,"mistakes":0},
            "stage":"Baby","week":3,"call":null,
            "trained":{"hp":0,"mp":0,"atk":0,"def":0,"spc":0},
            "block_gains":{"hp":0,"mp":0,"atk":0,"def":0,"spc":0},
            "money":450,"rank":"B","tourney_entries":2,"tourney_wins":1}"#;
        let b = Balance::default();
        let mut c: Creature = serde_json::from_str(text).unwrap();
        assert_eq!(c.nature, NATURE_UNSET, "the absent field is the sentinel");
        let born = Creature::new_baby("モコ".into(), &b).nature;
        assert_eq!(c.nature_shown(&b), born, "shown = derived, pre-settle");
        c.settle_nature(&b);
        assert_eq!(c.nature, born, "settled to the born value");
        assert_eq!(c.nature, -6, "the pinned derivation for this name");
        assert_eq!(c.money, 450, "the rest of the save is untouched");
        // And a settled creature round-trips its nature exactly.
        let text = serde_json::to_string(&c).unwrap();
        let back: Creature = serde_json::from_str(&text).unwrap();
        assert_eq!(back, c);
    }

    #[test]
    fn the_pinch_trait_strengthens_a_hurt_good_nature() {
        let b = Balance::default();
        // The player swings for 10..12; the foe hits back for
        // 15..17, dropping the player to 3..5 of 20 — under the
        // 30% pinch line — without ending it.
        let player = Stats {
            hp: 20,
            mp: 0,
            atk: 10,
            def: 0,
            spc: 0,
        };
        let foe = Stats {
            hp: 99,
            mp: 0,
            atk: 15,
            def: 0,
            spc: 0,
        };
        let mut battle = Battle::new(player, foe, Tactic::Balanced, 100, 20, Rng::new(11), &b);
        let first = battle.step(&b).unwrap();
        assert!(
            matches!(
                first.kind,
                BattleEventKind::Hit {
                    boost: HitBoost::None,
                    ..
                }
            ),
            "full HP: no pinch yet"
        );
        battle.step(&b).unwrap(); // the foe's hit lands
        assert!(battle.player_hp() <= 6, "hurt: {}", battle.player_hp());
        let pinched = battle.step(&b).unwrap();
        match pinched.kind {
            BattleEventKind::Hit {
                damage,
                boost: HitBoost::Pinch,
                ..
            } => assert!(
                (15..=18).contains(&damage),
                "10..12 x 1.5 = 15..18, got {damage}"
            ),
            other => panic!("the pinch trait must fire, got {other:?}"),
        }
        // One step below the trait line, the same fight never fires.
        let mut battle = Battle::new(player, foe, Tactic::Balanced, 100, 19, Rng::new(11), &b);
        for _ in 0..4 {
            let e = battle.step(&b).unwrap();
            if e.actor == Side::Player {
                assert!(matches!(
                    e.kind,
                    BattleEventKind::Hit {
                        boost: HitBoost::None,
                        ..
                    }
                ));
            }
        }
        // And a good nature at healthy HP has no pinch either.
        let gentle = Stats {
            hp: 99,
            mp: 0,
            atk: 1,
            def: 0,
            spc: 0,
        };
        let mut battle = Battle::new(player, gentle, Tactic::Balanced, 100, 100, Rng::new(11), &b);
        for _ in 0..4 {
            let e = battle.step(&b).unwrap();
            if e.actor == Side::Player {
                assert!(matches!(
                    e.kind,
                    BattleEventKind::Hit {
                        boost: HitBoost::None,
                        ..
                    }
                ));
            }
        }
        // The multiplier itself is the table's.
        let b2 = Balance {
            nature_trait_mult_pct: 200,
            ..Balance::default()
        };
        let mut battle = Battle::new(player, foe, Tactic::Balanced, 100, 20, Rng::new(11), &b2);
        battle.step(&b2).unwrap();
        battle.step(&b2).unwrap();
        let pinched = battle.step(&b2).unwrap();
        match pinched.kind {
            BattleEventKind::Hit {
                damage,
                boost: HitBoost::Pinch,
                ..
            } => assert!(
                (20..=24).contains(&damage),
                "10..12 x 2.0 = 20..24, got {damage}"
            ),
            other => panic!("the pinch trait must fire, got {other:?}"),
        }
    }

    #[test]
    fn the_counter_trait_lands_the_hit_it_took_on_the_next_attack() {
        let b = Balance::default();
        let player = Stats {
            hp: 30,
            mp: 0,
            atk: 10,
            def: 0,
            spc: 0,
        };
        let foe = Stats {
            hp: 99,
            mp: 0,
            atk: 8,
            def: 0,
            spc: 0,
        };
        // At the bad trait line (-20): the first attack is plain
        // (nothing taken yet), the foe hits, and the next attack
        // lands the counter.
        let mut battle = Battle::new(player, foe, Tactic::Balanced, 100, -20, Rng::new(4), &b);
        let first = battle.step(&b).unwrap();
        assert!(matches!(
            first.kind,
            BattleEventKind::Hit {
                boost: HitBoost::None,
                ..
            }
        ));
        battle.step(&b).unwrap(); // the foe's hit arms the counter
        let counter = battle.step(&b).unwrap();
        match counter.kind {
            BattleEventKind::Hit {
                damage,
                boost: HitBoost::Counter,
                ..
            } => assert!(
                (15..=18).contains(&damage),
                "10..12 x 1.5 = 15..18, got {damage}"
            ),
            other => panic!("the counter trait must fire, got {other:?}"),
        }
        // One step above the line, no counter ever arms.
        let mut battle = Battle::new(player, foe, Tactic::Balanced, 100, -19, Rng::new(4), &b);
        for _ in 0..6 {
            let e = battle.step(&b).unwrap();
            if e.actor == Side::Player {
                assert!(matches!(
                    e.kind,
                    BattleEventKind::Hit {
                        boost: HitBoost::None,
                        ..
                    }
                ));
            }
        }
    }

    // ---- slice 3: graduation and reincarnation ----

    /// A creature raised to the end of its cycle, with a history
    /// worth recording: money spent and won, a rank, a record.
    fn elder() -> (Creature, Balance) {
        let (mut c, b) = baby();
        c.week = RAISING_WEEKS;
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
        c.care.mistakes = 2;
        (c, b)
    }

    #[test]
    fn graduation_is_due_exactly_at_the_cycle_end() {
        let (mut c, b) = baby();
        c.week = RAISING_WEEKS - 1;
        assert!(!c.graduation_due(), "week 47 still raises");
        c.apply(Action::Rest, &[], &b);
        assert_eq!(c.week, RAISING_WEEKS);
        assert!(c.graduation_due(), "completing week 48 ends the cycle");
    }

    #[test]
    fn the_graduate_record_keeps_the_final_shape() {
        let (c, b) = elder();
        let g = c.graduate(&b);
        assert_eq!(g.name, "モコ");
        assert_eq!(g.stage, Stage::Adult);
        assert_eq!(g.stats, c.stats);
        assert_eq!(g.total(), 235);
        assert_eq!(g.rank, Rank::A);
        assert_eq!(g.nature, 40);
        assert_eq!(g.weeks, RAISING_WEEKS);
        assert_eq!(g.generation, 1);
        assert_eq!(g.mistakes, 2);
        assert_eq!((g.tourney_entries, g.tourney_wins), (5, 3));
    }

    #[test]
    fn reincarnation_starts_fresh_and_inherits() {
        let (c, b) = elder();
        let baby = c.reincarnate("ポチ".into(), &b);
        // Fresh: week 1 of generation 2, a baby again, start care.
        assert_eq!(baby.week, 0);
        assert_eq!(baby.stage, Stage::Baby);
        assert_eq!(baby.generation, 2);
        assert_eq!(baby.care, b.start_care);
        assert!(baby.trained.total() == 0 && baby.block_gains.total() == 0);
        // The stat seed: the best stat (HP 60) seeds +60/10 = +6
        // onto the same stat; every other stat is the plain start.
        assert_eq!(baby.stats.hp, b.start_stats.hp + 6);
        assert_eq!(baby.stats.mp, b.start_stats.mp);
        assert_eq!(baby.stats.atk, b.start_stats.atk);
        assert_eq!(baby.stats.def, b.start_stats.def);
        assert_eq!(baby.stats.spc, b.start_stats.spc);
        // The heart: the rolled nature for the new name, averaged
        // with the graduate's final 40.
        let rolled = Creature::new_baby("ポチ".into(), &b).nature;
        assert_eq!(baby.nature, (rolled + 40) / 2);
        assert_ne!(baby.nature, rolled, "the graduate's heart pulls");
        // The tamer's side persists.
        assert_eq!(baby.money, 777);
        assert_eq!(baby.rank, Rank::A);
        assert_eq!((baby.tourney_entries, baby.tourney_wins), (5, 3));
        // The record: one graduate, the elder itself.
        assert_eq!(baby.graduates.len(), 1);
        assert_eq!(baby.graduates[0], c.graduate(&b));
        // And the newborn is nowhere near its own graduation.
        assert!(!baby.graduation_due());
    }

    #[test]
    fn the_lineage_compounds_over_generations() {
        let (c, b) = elder();
        let gen2 = c.reincarnate("ポチ".into(), &b);
        let mut gen2_elder = gen2.clone();
        gen2_elder.week = RAISING_WEEKS;
        let gen3 = gen2_elder.reincarnate("チビ".into(), &b);
        assert_eq!(gen3.generation, 3);
        assert_eq!(gen3.graduates.len(), 2);
        assert_eq!(gen3.graduates[0].name, "モコ");
        assert_eq!(gen3.graduates[1].name, "ポチ");
        assert_eq!(gen3.graduates[1].generation, 2);
    }

    #[test]
    fn a_pre_slice_3_save_loads_as_generation_one() {
        let (c, b) = elder();
        let mut v = serde_json::to_value(&c).unwrap();
        let obj = v.as_object_mut().unwrap();
        obj.remove("generation");
        obj.remove("graduates");
        let back: Creature = serde_json::from_value(v).unwrap();
        assert_eq!(back.generation, 1, "no field: the first generation");
        assert!(back.graduates.is_empty());
        assert!(back.graduation_due(), "week 48 already: due at once");
        let _ = b;
    }

    #[test]
    fn a_save_past_the_cycle_graduates_on_its_next_action() {
        // A pre-slice-3 save that ran past week 48 (the calendar
        // used to run on without penalty): still due, and the
        // graduate records the weeks it actually lived.
        let (mut c, b) = elder();
        c.week = RAISING_WEEKS + 5;
        assert!(c.graduation_due());
        c.apply(Action::Rest, &[], &b);
        assert!(c.graduation_due(), "the next action keeps it due");
        let g = c.graduate(&b);
        assert_eq!(g.weeks, RAISING_WEEKS + 6);
    }

    // ---- slice 4: events

    #[test]
    fn events_fire_by_the_rules() {
        let b = Balance {
            event_chance_pct: 100,
            ..Balance::default()
        };
        let pool = default_events();
        let mut c = Creature::new_baby("モコ".into(), &b);
        c.week = 5;
        c.apply(Action::Rest, &[], &b);
        let fired = c.maybe_event(&pool, &b);
        assert!(fired.is_some(), "a 100% table fires");
        assert_eq!(c.pending_event, fired);
        assert_eq!(c.last_event_week, 6);
        // While one is pending, no second roll happens.
        assert_eq!(c.maybe_event(&pool, &b), None);
        c.apply_event_choice(0, &pool, &b);
        assert!(c.pending_event.is_none());
        // Never two weeks in a row: week 7 is quiet even at 100%.
        c.apply(Action::Rest, &[], &b);
        assert_eq!(c.maybe_event(&pool, &b), None, "the week after is quiet");
        // Week 8 may fire again.
        c.apply(Action::Rest, &[], &b);
        assert!(c.maybe_event(&pool, &b).is_some());
        c.apply_event_choice(0, &pool, &b);
        // Never on the closing week: graduation pre-empts.
        c.week = RAISING_WEEKS - 1;
        c.apply(Action::Rest, &[], &b);
        assert!(c.graduation_due());
        assert_eq!(c.maybe_event(&pool, &b), None);
        // A 0% table never fires.
        let b0 = Balance {
            event_chance_pct: 0,
            ..Balance::default()
        };
        let mut c0 = Creature::new_baby("ポチ".into(), &b0);
        c0.week = 5;
        c0.apply(Action::Rest, &[], &b0);
        assert_eq!(c0.maybe_event(&pool, &b0), None);
    }

    #[test]
    fn event_gates_follow_the_nature_band() {
        let b = Balance {
            event_chance_pct: 100,
            ..Balance::default()
        };
        let pool = default_events();
        let murk = pool.iter().position(|e| e.id == "murk").unwrap();
        let kind = pool.iter().position(|e| e.id == "kind_spirit").unwrap();
        // A kind heart never meets the murk; a wild one never
        // meets the kind spirit.
        for name in [
            "モコ", "ポチ", "チビ", "モリ", "ソラ", "ルナ", "ハナ", "ユキ",
        ] {
            let mut good = Creature::new_baby(name.into(), &b);
            good.week = 5;
            good.nature = 80;
            good.apply(Action::Rest, &[], &b);
            assert_ne!(good.maybe_event(&pool, &b), Some(murk), "{name}");
            let mut wild = Creature::new_baby(name.into(), &b);
            wild.week = 5;
            wild.nature = -80;
            wild.apply(Action::Rest, &[], &b);
            assert_ne!(wild.maybe_event(&pool, &b), Some(kind), "{name}");
        }
        // A pool of only the murk is simply empty for a kind heart.
        let only_murk = vec![pool[murk].clone()];
        let mut good = Creature::new_baby("モコ".into(), &b);
        good.week = 5;
        good.nature = 80;
        good.apply(Action::Rest, &[], &b);
        assert_eq!(good.maybe_event(&only_murk, &b), None);
        let mut wild = Creature::new_baby("モコ".into(), &b);
        wild.week = 5;
        wild.nature = -80;
        wild.apply(Action::Rest, &[], &b);
        assert_eq!(wild.maybe_event(&only_murk, &b), Some(0));
    }

    #[test]
    fn event_choices_apply_their_outcomes() {
        let b = Balance::default();
        let pool = default_events();
        assert!((8..=10).contains(&pool.len()), "the shipped pool size");
        for (idx, ev) in pool.iter().enumerate() {
            assert!((2..=3).contains(&ev.choices.len()), "{} choices", ev.id);
            for (ci, ch) in ev.choices.iter().enumerate() {
                let mut c = Creature::new_baby("モコ".into(), &b);
                c.money = 100;
                c.nature = 0;
                c.pending_event = Some(idx);
                let o = &ch.outcome;
                let learned = c.apply_event_choice(ci, &pool, &b);
                assert_eq!(c.pending_event, None, "{} choice {ci} clears", ev.id);
                assert_eq!(c.money, (100 + o.money).max(0), "{} choice {ci}", ev.id);
                assert_eq!(c.nature, o.nature.clamp(-100, 100), "{} choice {ci}", ev.id);
                assert_eq!(
                    c.stats.hp,
                    (b.start_stats.hp + o.stats.hp).clamp(0, 99),
                    "{} choice {ci}",
                    ev.id
                );
                assert_eq!(
                    c.stats.spc,
                    (b.start_stats.spc + o.stats.spc).clamp(0, 99),
                    "{} choice {ci}",
                    ev.id
                );
                assert_eq!(
                    c.care.hunger,
                    (b.start_care.hunger + o.hunger).clamp(0, 4),
                    "{} choice {ci}",
                    ev.id
                );
                assert_eq!(
                    c.care.fatigue,
                    (b.start_care.fatigue + o.fatigue).clamp(0, 100),
                    "{} choice {ci}",
                    ev.id
                );
                match o.teach {
                    Some(skill) => {
                        assert_eq!(learned, Some(skill), "{} choice {ci}", ev.id);
                        assert!(c.skills.contains(&skill));
                    }
                    None => assert_eq!(learned, None, "{} choice {ci}", ev.id),
                }
            }
        }
        // The wager cannot take the purse below zero.
        let rival = pool.iter().position(|e| e.id == "rival").unwrap();
        let mut c = Creature::new_baby("モコ".into(), &b);
        c.money = 10;
        c.pending_event = Some(rival);
        c.apply_event_choice(2, &pool, &b);
        assert_eq!(c.money, 0);
        // A repeated lesson deepens the home stat instead.
        let kind = pool.iter().position(|e| e.id == "kind_spirit").unwrap();
        let mut c = Creature::new_baby("モコ".into(), &b);
        c.skills.push(Skill::Konshin);
        let spc = c.stats.spc;
        c.pending_event = Some(kind);
        assert_eq!(c.apply_event_choice(0, &pool, &b), None);
        assert_eq!(c.stats.spc, spc + 2);
        assert_eq!(c.skills.len(), 1);
    }

    // ---- slice 5: skill points (the chance-based learning of
    // slice 4 is gone — trainings and wins pay SP, the panel
    // spends it)

    #[test]
    fn trainings_award_sp_and_greats_award_more() {
        let b = Balance::default();
        let mut c = Creature::new_baby("モコ".into(), &b);
        let o = c.apply(Action::Marathon, &[], &b);
        assert_eq!(o.sp_gained, b.sp_train);
        assert_eq!(c.sp, b.sp_train);
        // A great success pays the extra on top.
        let sure = Balance {
            great_chance_pct: 100,
            ..Balance::default()
        };
        let mut c = Creature::new_baby("モコ".into(), &sure);
        let o = c.apply(Action::Marathon, &[], &sure);
        assert!(o.great);
        assert_eq!(o.sp_gained, sure.sp_train + sure.sp_great_extra);
        // A rest pays nothing, and neither does a failed week
        // (the failure test below pins the failed shape).
        let mut c = Creature::new_baby("モコ".into(), &b);
        assert_eq!(c.apply(Action::Rest, &[], &b).sp_gained, 0);
    }

    #[test]
    fn a_tournament_win_awards_sp_and_a_loss_does_not() {
        let b = Balance::default();
        let mut c = Creature::new_baby("モコ".into(), &b);
        let r = c.finish_tournament(TourneyKind::Open, false, &b);
        assert_eq!(r.sp_gained, 0);
        assert_eq!(c.sp, 0);
        let r = c.finish_tournament(TourneyKind::Open, true, &b);
        assert_eq!(r.sp_gained, b.sp_tourney_win);
        assert_eq!(c.sp, b.sp_tourney_win);
    }

    #[test]
    fn sp_buys_skills_and_a_known_skill_is_free() {
        let b = Balance::default();
        let mut c = Creature::new_baby("モコ".into(), &b);
        // Not enough SP: refused whole, nothing learned.
        assert_eq!(
            c.learn_skill(Skill::Sakigake, &b),
            Err(BuyError::InsufficientFunds)
        );
        assert!(c.skills.is_empty());
        // Enough: the price is paid and the skill is known.
        c.sp = 100;
        assert_eq!(c.learn_skill(Skill::Sakigake, &b), Ok(60));
        assert_eq!(c.sp, 40);
        assert!(c.skills.contains(&Skill::Sakigake));
        // Buying a known skill is a free no-op (the panel greys
        // it, but the rule itself never double-charges).
        assert_eq!(c.learn_skill(Skill::Sakigake, &b), Ok(0));
        assert_eq!(c.sp, 40);
    }

    #[test]
    fn foe_skills_come_from_rank_b_up() {
        let b = Balance {
            foe_skill_pct: 100,
            ..Balance::default()
        };
        // A C-rank creature's open bracket fields C-rank peers:
        // no skills. Its examination foe is a B: one skill.
        let mut c = Creature::new_baby("モコ".into(), &b);
        let bracket = c.make_bracket(TourneyKind::Open, &b);
        assert!(bracket
            .entrants()
            .iter()
            .skip(1)
            .all(|e| e.foe.skills.is_empty()));
        let foe = c.make_foe(TourneyKind::Official, &b);
        assert_eq!(foe.rank, Rank::B);
        assert_eq!(foe.skills.len(), 1);
        // From B up, the open peers carry one too.
        let mut c = Creature::new_baby("モコ".into(), &b);
        c.rank = Rank::B;
        let bracket = c.make_bracket(TourneyKind::Open, &b);
        assert!(bracket
            .entrants()
            .iter()
            .skip(1)
            .all(|e| e.foe.skills.len() == 1));
        // A 0% table fields none at any rank.
        let b0 = Balance {
            foe_skill_pct: 0,
            ..Balance::default()
        };
        let mut c = Creature::new_baby("モコ".into(), &b0);
        c.rank = Rank::S;
        assert!(c.make_foe(TourneyKind::Official, &b0).skills.is_empty());
    }

    fn skilled_battle(
        player: Stats,
        foe: Stats,
        player_skills: &[Skill],
        foe_skills: &[Skill],
        b: &Balance,
    ) -> Battle {
        Battle::with_skills(
            player,
            foe,
            Tactic::Attack,
            100,
            0,
            Rng::new(42),
            player_skills,
            foe_skills,
            b,
        )
    }

    #[test]
    fn the_opening_strike_fires_once_before_the_first_action() {
        let b = Balance::default();
        let stats = Stats {
            hp: 30,
            mp: 0,
            atk: 12,
            def: 4,
            spc: 0,
        };
        let mut battle = skilled_battle(stats, stats, &[Skill::Sakigake], &[], &b);
        let first = battle.step(&b).unwrap();
        assert_eq!(first.actor, Side::Player);
        assert!(
            matches!(
                first.kind,
                BattleEventKind::SkillHit {
                    skill: Skill::Sakigake,
                    damage
                } if damage > 0 && first.foe_hp < 30
            ),
            "{first:?}"
        );
        // And only once: the rest of the fight has no second one.
        let mut openings = 0;
        while let Some(e) = battle.step(&b) {
            if matches!(
                e.kind,
                BattleEventKind::SkillHit {
                    skill: Skill::Sakigake,
                    ..
                }
            ) {
                openings += 1;
            }
        }
        assert_eq!(openings, 0);
    }

    #[test]
    fn the_double_strike_and_counter_queue_follow_ups() {
        let b = Balance {
            skill_double_pct: 100,
            skill_counter_pct: 100,
            ..Balance::default()
        };
        let stats = Stats {
            hp: 60,
            mp: 0,
            atk: 12,
            def: 4,
            spc: 0,
        };
        let mut battle = skilled_battle(stats, stats, &[Skill::Renzoku], &[Skill::Counter], &b);
        let hit = battle.step(&b).unwrap();
        assert!(matches!(hit.kind, BattleEventKind::Hit { .. }), "{hit:?}");
        // The extra hit resolves before the foe's turn…
        let extra = battle.step(&b).unwrap();
        assert_eq!(extra.actor, Side::Player);
        assert!(matches!(
            extra.kind,
            BattleEventKind::SkillHit {
                skill: Skill::Renzoku,
                ..
            }
        ));
        // …and the foe's counter returns it at once.
        let back = battle.step(&b).unwrap();
        assert_eq!(back.actor, Side::Foe);
        assert!(matches!(
            back.kind,
            BattleEventKind::SkillHit {
                skill: Skill::Counter,
                ..
            }
        ));
        // The extra hit is countered too (at a 100% table the
        // queue holds a second return), then the foe's turn.
        let back2 = battle.step(&b).unwrap();
        assert!(matches!(
            back2.kind,
            BattleEventKind::SkillHit {
                skill: Skill::Counter,
                ..
            }
        ));
        let turn = battle.step(&b).unwrap();
        assert_eq!(turn.actor, Side::Foe);
        assert!(matches!(turn.kind, BattleEventKind::Hit { .. }));
    }

    #[test]
    fn the_guard_stance_cuts_opening_damage() {
        let b = Balance::default();
        let stats = Stats {
            hp: 60,
            mp: 0,
            atk: 12,
            def: 4,
            spc: 0,
        };
        let mut plain = skilled_battle(stats, stats, &[], &[], &b);
        let mut guarded = skilled_battle(stats, stats, &[], &[Skill::Mamori], &b);
        let (a, g) = (plain.step(&b).unwrap(), guarded.step(&b).unwrap());
        let (BattleEventKind::Hit { damage: raw, .. }, BattleEventKind::Hit { damage: cut, .. }) =
            (a.kind, g.kind)
        else {
            panic!("both first steps are hits: {a:?} {g:?}");
        };
        assert_eq!(cut, (raw * 70 / 100).max(1), "the table's 30% cut");
        assert!(cut < raw);
    }

    #[test]
    fn the_wholehearted_cast_hits_harder_for_more_mp() {
        let b = Balance::default();
        let caster = Stats {
            hp: 30,
            mp: 20,
            atk: 4,
            def: 4,
            spc: 16,
        };
        let wall = Stats {
            hp: 99,
            mp: 0,
            atk: 4,
            def: 4,
            spc: 0,
        };
        let cast_with = |skills: &[Skill]| {
            let mut battle = Battle::with_skills(
                caster,
                wall,
                Tactic::Magic,
                100,
                0,
                Rng::new(42),
                skills,
                &[],
                &b,
            );
            battle.step(&b).unwrap()
        };
        let plain = cast_with(&[]);
        let whole = cast_with(&[Skill::Konshin]);
        let (
            BattleEventKind::Hit {
                damage: d0,
                magic: m0,
                ..
            },
            BattleEventKind::Hit {
                damage: d1,
                magic: m1,
                ..
            },
        ) = (plain.kind, whole.kind)
        else {
            panic!("both first steps are casts: {plain:?} {whole:?}");
        };
        assert!(m0 && m1);
        assert_eq!(d1, d0 * 150 / 100, "the table's cast multiplier");
        assert_eq!(plain.player_mp, 20 - 3, "a plain cast spends the base cost");
        assert_eq!(whole.player_mp, 20 - 5, "the wholehearted cast spends +2");
    }

    #[test]
    fn the_healing_light_fires_once_at_low_hp() {
        let b = Balance::default();
        let frail = Stats {
            hp: 40,
            mp: 0,
            atk: 5,
            def: 0,
            spc: 0,
        };
        let brute = Stats {
            hp: 99,
            mp: 0,
            atk: 15,
            def: 0,
            spc: 0,
        };
        let mut battle = skilled_battle(frail, brute, &[Skill::Iyashi], &[], &b);
        let mut heals = 0;
        let mut healed_for = 0;
        while let Some(e) = battle.step(&b) {
            if let BattleEventKind::SkillHeal { healed, .. } = e.kind {
                heals += 1;
                healed_for = healed;
                assert!(
                    e.player_hp > healed,
                    "the heal lands on a living, hurt creature: {e:?}"
                );
            }
        }
        assert_eq!(heals, 1, "once per battle");
        assert_eq!(healed_for, 40 * 25 / 100, "the table's heal percent");
    }

    #[test]
    fn the_poison_fang_ticks_at_turn_starts() {
        let b = Balance {
            skill_poison_pct: 100,
            ..Balance::default()
        };
        let stats = Stats {
            hp: 60,
            mp: 0,
            atk: 12,
            def: 4,
            spc: 0,
        };
        let mut battle = skilled_battle(stats, stats, &[Skill::Dokukiba], &[], &b);
        let mut ticks = 0;
        while let Some(e) = battle.step(&b) {
            if let BattleEventKind::Poison { damage } = e.kind {
                ticks += 1;
                assert_eq!(e.actor, Side::Foe, "the victim's turn start");
                assert_eq!(damage, 60 * 6 / 100, "the table's tick percent");
            }
        }
        assert!(ticks >= 1, "the fang lands at a 100% table: {ticks}");
    }

    #[test]
    fn fighting_out_matches_stepping_event_for_event() {
        // The skip identity (slice 4): a battle resolved by
        // fight_out is the battle the step pump plays, exactly —
        // same events, same winner, same dice afterwards.
        let b = Balance::default();
        let player = Stats {
            hp: 55,
            mp: 20,
            atk: 14,
            def: 8,
            spc: 15,
        };
        let foe = Stats {
            hp: 55,
            mp: 20,
            atk: 13,
            def: 9,
            spc: 14,
        };
        let ps = [
            Skill::Renzoku,
            Skill::Dokukiba,
            Skill::Sakigake,
            Skill::Counter,
        ];
        let fs = [Skill::Mamori, Skill::Iyashi, Skill::Konshin];
        let mut stepped = Battle::with_skills(
            player,
            foe,
            Tactic::Balanced,
            100,
            0,
            Rng::new(7),
            &ps,
            &fs,
            &b,
        );
        let mut events = Vec::new();
        while let Some(e) = stepped.step(&b) {
            events.push(e);
        }
        let mut fought = Battle::with_skills(
            player,
            foe,
            Tactic::Balanced,
            100,
            0,
            Rng::new(7),
            &ps,
            &fs,
            &b,
        );
        let winner = fought.fight_out(&b);
        assert_eq!(winner, stepped.winner().unwrap());
        assert_eq!(fought.player_hp(), stepped.player_hp());
        assert_eq!(fought.player_mp(), stepped.player_mp());
        assert_eq!(fought.foe_hp(), stepped.foe_hp());
        assert_eq!(fought.rng_state(), stepped.rng_state());
        assert!(
            events.iter().any(|e| matches!(
                e.kind,
                BattleEventKind::SkillHit { .. } | BattleEventKind::Poison { .. }
            )),
            "the fixture actually fires skills: {events:?}"
        );
    }

    #[test]
    fn skills_do_not_pass_through_reincarnation() {
        let (mut c, b) = elder();
        c.skills = vec![Skill::Renzoku, Skill::Counter];
        let gen2 = c.reincarnate("ポチ".into(), &b);
        assert!(gen2.skills.is_empty(), "each generation learns its own");
        assert!(gen2.pending_event.is_none());
    }

    // ---- slice 4: goal, evaluation, titles, factors

    #[test]
    fn the_goal_line_follows_its_priority() {
        let b = Balance::default();
        let targets = default_targets();
        // A live scenario target outranks everything (slice 5):
        // week 5 is the first cup's week.
        let mut c = Creature::new_baby("モコ".into(), &b);
        c.week = 5; // week_of_year 6: the W6 target AND a final week
        c.settle_targets(&targets);
        c.call = Some(Call::Lonely);
        assert_eq!(c.goal(&targets, &b), Goal::TargetNow(TargetKind::Open));
        // An examination week with no target on it: the exam.
        let mut c = Creature::new_baby("モコ".into(), &b);
        c.week = 17; // week_of_year 18: a final week, no target
        c.settle_targets(&targets);
        c.call = Some(Call::Lonely);
        assert_eq!(c.goal(&targets, &b), Goal::ExamNow);
        // Evolution close: the total within the margin AND the
        // week gate near. A newborn's total alone is not close.
        let mut c = Creature::new_baby("モコ".into(), &b);
        c.stats = Stats {
            hp: 25,
            mp: 10,
            atk: 10,
            def: 10,
            spc: 8,
        }; // total 63, past the young threshold
        assert_ne!(
            c.goal(&targets, &b),
            Goal::EvolutionClose,
            "week 0 is not close"
        );
        c.week = 6;
        assert_eq!(c.goal(&targets, &b), Goal::EvolutionClose);
        // A pending call outranks the wait for the next exam.
        let mut c = Creature::new_baby("モコ".into(), &b);
        c.week = 1;
        c.call = Some(Call::Lonely);
        assert_eq!(c.goal(&targets, &b), Goal::AnswerCall);
        // Otherwise the countdown to the next examination.
        let mut c = Creature::new_baby("モコ".into(), &b);
        assert_eq!(c.goal(&targets, &b), Goal::ExamIn(5));
        c.week = 3;
        assert_eq!(c.goal(&targets, &b), Goal::ExamIn(2));
    }

    #[test]
    fn the_goal_line_counts_down_to_graduation() {
        let b = Balance::default();
        let targets = default_targets();
        // Week 44 is played as the cycle's 45th week: four
        // weeks left, and the countdown outranks the routine
        // goals — even a pending call (slice 7).
        let mut c = Creature::new_baby("モコ".into(), &b);
        c.week = 44;
        c.settle_targets(&targets);
        c.call = Some(Call::Lonely);
        assert_eq!(c.goal(&targets, &b), Goal::Graduation(4));
        // The cycle's last week counts one.
        let mut c = Creature::new_baby("モコ".into(), &b);
        c.week = 47;
        c.settle_targets(&targets);
        assert_eq!(c.goal(&targets, &b), Goal::Graduation(1));
        // But a target live this week still speaks first: the
        // festival is live at week 46 (played as week 47) —
        // it is the rite the countdown points at.
        let mut c = Creature::new_baby("モコ".into(), &b);
        c.week = 46;
        c.settle_targets(&targets);
        assert_eq!(c.goal(&targets, &b), Goal::TargetNow(TargetKind::Festival));
        // One week earlier there is no countdown yet.
        let mut c = Creature::new_baby("モコ".into(), &b);
        c.week = 43;
        c.settle_targets(&targets);
        assert!(!matches!(c.goal(&targets, &b), Goal::Graduation(_)));
    }

    fn graduate_record(stats: Stats, rank: Rank, nature: i32, wins: u32, misses: u32) -> Graduate {
        Graduate {
            name: "モコ".into(),
            stage: Stage::Adult,
            stats,
            rank,
            nature,
            weeks: RAISING_WEEKS,
            generation: 1,
            mistakes: misses,
            tourney_entries: wins + 2,
            tourney_wins: wins,
            eval_score: 0,
            title_kind: TitleKind::Sprout,
            targets_hit: 0,
        }
    }

    #[test]
    fn the_evaluation_and_titles_follow_the_table() {
        let b = Balance::default();
        // The slice-3 elder: total 235, rank A, 3 wins, 2 misses.
        let g = graduate_record(
            Stats {
                hp: 60,
                mp: 45,
                atk: 38,
                def: 40,
                spc: 52,
            },
            Rank::A,
            40,
            3,
            2,
        );
        assert_eq!(evaluation_score(&g, &b), 235 + 2 * 25 + 3 * 15 - 2 * 5);
        assert_eq!(
            title_of(&g, &b),
            (TitleTier::Legend, TitleKind::Healer),
            "a 320 score; HP is the elder's best stat"
        );
        // A fresh baby's record: a young healer (HP is its best).
        let g = graduate_record(
            Stats {
                hp: 14,
                mp: 10,
                atk: 8,
                def: 8,
                spc: 8,
            },
            Rank::C,
            0,
            0,
            0,
        );
        assert_eq!(evaluation_score(&g, &b), 48);
        assert_eq!(title_of(&g, &b), (TitleTier::Young, TitleKind::Healer));
        // A strong heart lifts the tier one step.
        let mut g = graduate_record(
            Stats {
                hp: 40,
                mp: 30,
                atk: 40,
                def: 30,
                spc: 35,
            },
            Rank::B,
            60,
            0,
            0,
        );
        assert_eq!(evaluation_score(&g, &b), 175 + 25);
        assert_eq!(title_of(&g, &b).0, TitleTier::Legend, "200 lifted past 190");
        g.nature = 0;
        assert_eq!(title_of(&g, &b).0, TitleTier::Master);
        // The penalty floors at zero.
        let g = graduate_record(
            Stats {
                hp: 6,
                mp: 1,
                atk: 1,
                def: 1,
                spc: 1,
            },
            Rank::C,
            0,
            0,
            100,
        );
        assert_eq!(evaluation_score(&g, &b), 0);
        // Graduation stores the evaluation on the record.
        let (c, b) = elder();
        let g = c.graduate(&b);
        assert_eq!(g.eval_score, evaluation_score(&g, &b));
        assert_eq!(g.title_kind, title_kind_of(&g.stats));
        assert_ne!(g.title_kind, TitleKind::Sprout);
    }

    #[test]
    fn factor_chips_follow_the_bands() {
        let b = Balance::default();
        // The elder: HP 60 and SPC 52 lead, nature 40 is kind.
        let g = graduate_record(
            Stats {
                hp: 60,
                mp: 45,
                atk: 38,
                def: 40,
                spc: 52,
            },
            Rank::A,
            40,
            3,
            2,
        );
        assert_eq!(
            factor_chips(&g, &b),
            vec![
                FactorChip {
                    kind: FactorKind::Hp,
                    stars: 3
                },
                FactorChip {
                    kind: FactorKind::Spc,
                    stars: 3
                },
                FactorChip {
                    kind: FactorKind::GoodHeart,
                    stars: 1
                },
            ],
            "the first chip is the seed stat"
        );
        // Star bands: 30 earns two, 29 one. A wild heart at -80
        // earns three.
        let g = graduate_record(
            Stats {
                hp: 30,
                mp: 29,
                atk: 10,
                def: 10,
                spc: 10,
            },
            Rank::C,
            -80,
            0,
            0,
        );
        assert_eq!(
            factor_chips(&g, &b),
            vec![
                FactorChip {
                    kind: FactorKind::Hp,
                    stars: 2
                },
                FactorChip {
                    kind: FactorKind::Mp,
                    stars: 1
                },
                FactorChip {
                    kind: FactorKind::WildHeart,
                    stars: 3
                },
            ]
        );
        // A quiet heart (|nature| under the trait line) adds none.
        let g = graduate_record(
            Stats {
                hp: 30,
                mp: 29,
                atk: 10,
                def: 10,
                spc: 10,
            },
            Rank::C,
            19,
            0,
            0,
        );
        assert_eq!(factor_chips(&g, &b).len(), 2);
        // Ties keep the HP, MP, ATK, DEF, SPC order.
        let g = graduate_record(
            Stats {
                hp: 50,
                mp: 50,
                atk: 50,
                def: 10,
                spc: 10,
            },
            Rank::C,
            0,
            0,
            0,
        );
        let chips = factor_chips(&g, &b);
        assert_eq!(chips[0].kind, FactorKind::Hp);
        assert_eq!(chips[1].kind, FactorKind::Mp);
    }

    #[test]
    fn a_pre_slice_4_save_loads_with_no_skills_and_no_event() {
        let (c, b) = elder();
        let mut v = serde_json::to_value(&c).unwrap();
        let obj = v.as_object_mut().unwrap();
        obj.remove("skills");
        obj.remove("pending_event");
        obj.remove("last_event_week");
        let back: Creature = serde_json::from_value(v).unwrap();
        assert!(back.skills.is_empty());
        assert_eq!(back.pending_event, None);
        assert_eq!(back.last_event_week, 0);
        // And an old graduate record computes its title on the fly.
        let mut gv = serde_json::to_value(back.graduate(&b)).unwrap();
        let gobj = gv.as_object_mut().unwrap();
        gobj.remove("eval_score");
        gobj.remove("title_kind");
        let g: Graduate = serde_json::from_value(gv).unwrap();
        assert_eq!(g.eval_score, 0);
        assert_eq!(g.title_kind, TitleKind::Sprout);
        let (tier, kind) = title_of(&g, &b);
        assert_ne!(kind, TitleKind::Sprout);
        assert_eq!(tier, title_tier_of(evaluation_score(&g, &b), g.nature, &b));
    }

    // ---- slice 5: failure, mood, supporters, targets, meals

    #[test]
    fn the_failure_curve_is_a_pure_function_of_fatigue() {
        let b = Balance::default();
        assert_eq!(failure_chance(0, &b), 0);
        assert_eq!(
            failure_chance(b.fail_start, &b),
            0,
            "the threshold itself is safe"
        );
        assert_eq!(failure_chance(70, &b), 25, "half-way up the ramp");
        assert_eq!(failure_chance(100, &b), b.fail_cap_pct, "the cap");
        assert_eq!(failure_chance(130, &b), b.fail_cap_pct, "and beyond");
    }

    #[test]
    fn a_failed_training_gains_nothing_and_costs_less() {
        let b = Balance::default();
        // Scan names (the dice seed) for one whose first tired
        // training fails: at fatigue 90 the chance is 41%.
        let mut found = None;
        for name in [
            "モコ", "ポコ", "チビ", "マル", "ハナ", "ソラ", "ユキ", "リン",
        ] {
            let mut c = Creature::new_baby(name.into(), &b);
            c.care.fatigue = 90;
            let mood = c.mood;
            let o = c.apply(Action::Marathon, &[], &b);
            if o.failed {
                assert_eq!(o.deltas.total(), 0, "no gains on a failure");
                assert!(!o.great, "no great roll rides a failure");
                assert_eq!(o.sp_gained, 0);
                assert_eq!(
                    c.care.fatigue,
                    90 + b.marathon.fatigue * b.fail_fatigue_pct / 100,
                    "the fatigue cost is the table's reduced share"
                );
                assert_eq!(c.mood, mood - 1, "and the spirit dips");
                found = Some(());
                break;
            }
        }
        assert!(found.is_some(), "some name's dice fail at 41%");
        // Under the threshold a failure is impossible, whatever
        // the dice say.
        for name in ["モコ", "ポコ", "チビ", "マル"] {
            let mut c = Creature::new_baby(name.into(), &b);
            c.care.fatigue = b.fail_start;
            assert!(!c.apply(Action::Marathon, &[], &b).failed);
        }
    }

    #[test]
    fn the_mood_multiplies_gains_and_moves_on_its_triggers() {
        let b = Balance::default();
        assert_eq!(mood_mult(2, &b), 1.0, "the middle step is neutral");
        // The extremes, on a plain training (fatigue 0: no
        // halving, no failure; greats may interfere — pin the
        // multiplier through the helper instead of the dice).
        assert!((mood_mult(4, &b) - 1.2).abs() < f32::EPSILON);
        assert!((mood_mult(0, &b) - 0.8).abs() < f32::EPSILON);
        // Rest lifts the spirit one step; the premium meal too
        // (pinned in the meal test); a tournament win lifts it
        // and a loss drops it.
        let (mut c, b) = baby();
        c.mood = 1;
        c.apply(Action::Rest, &[], &b);
        assert_eq!(c.mood, 2);
        let (mut c, b) = baby();
        c.mood = 2;
        c.finish_tournament(TourneyKind::Open, true, &b);
        assert_eq!(c.mood, 3);
        let (mut c, b) = baby();
        c.mood = 2;
        c.finish_tournament(TourneyKind::Open, false, &b);
        assert_eq!(c.mood, 1);
        // The pat never moves the mood — it is the happiness and
        // loyalty axis, kept distinct.
        let (mut c, b) = baby();
        assert!(c.pet(&b));
        assert_eq!(c.mood, 2);
        // And the mood clamps at both ends.
        let (mut c, b) = baby();
        c.mood = 4;
        c.apply(Action::Rest, &[], &b);
        assert_eq!(c.mood, 4);
    }

    #[test]
    fn the_mood_stacks_after_halving_and_before_the_great() {
        // The documented order: base -> halved -> mood -> great
        // -> supporter. A tired, fired-up, certain-great marathon:
        // 3 halved to 1, x1.2 rounds to 1, x2 = 2.
        let b = Balance {
            great_chance_pct: 100,
            ..Balance::default()
        };
        let (mut c, _) = baby();
        c.care.fatigue = 70;
        c.mood = 4;
        let o = c.apply(Action::Marathon, &[], &b);
        assert!(o.tired && o.great);
        assert_eq!(o.deltas.hp, 2);
        // A drained spirit on a fresh week: 3 x 0.8 rounds to 2.
        let b0 = Balance {
            great_chance_pct: 0,
            ..Balance::default()
        };
        let (mut c, _) = baby();
        c.mood = 0;
        let o = c.apply(Action::Marathon, &[], &b0);
        assert_eq!(o.deltas.hp, 2);
    }

    #[test]
    fn supporter_placement_is_deterministic_and_the_bonus_stacks_last() {
        let defs = default_supporters();
        assert_eq!(defs.len(), 4);
        let (c, _) = baby();
        let first = c.placement(&defs);
        assert_eq!(first.len(), 4);
        assert_eq!(first, c.placement(&defs), "same week, same village");
        // Training where a supporter stands pays the bonus on
        // the gains (after halving/mood/great) and bonds.
        let action = [
            Action::Marathon,
            Action::Meditate,
            Action::Sparring,
            Action::Magic,
        ][first[0]];
        let b0 = Balance {
            great_chance_pct: 0,
            ..Balance::default()
        };
        let (mut c, _) = baby();
        let present = c.supporters_present(action, &defs);
        assert!(!present.is_empty());
        let o = c.apply(action, &defs, &b0);
        let base = b0.row(action).gain.total();
        let want = (base as f32 * 1.5).round() as i32;
        assert_eq!(o.deltas.total(), want, "the +50% supporter bonus");
        assert_eq!(o.present, present);
        for i in &present {
            assert_eq!(c.bonds[*i], b0.bond_per_training);
        }
        // Nobody present: no bonus, no bonds.
        let (mut c, _) = baby();
        let o = c.apply(action, &[], &b0);
        assert_eq!(o.deltas.total(), base);
        assert!(c.bonds.iter().all(|v| *v == 0));
    }

    #[test]
    fn a_bond_event_fires_once_at_the_threshold() {
        let b = Balance::default();
        let defs = default_supporters();
        let pool = default_bond_events();
        assert_eq!(pool.len(), defs.len());
        let (mut c, _) = baby();
        // Walk supporter 0's bond to the threshold by training
        // on their tile (fatigue reset each week to stay fresh).
        let mut fired_at = None;
        for week in 0..8 {
            // Train where supporter 0 stands this week.
            let place = c.placement(&defs);
            let action = [
                Action::Marathon,
                Action::Meditate,
                Action::Sparring,
                Action::Magic,
            ][place[0]];
            let present = c.supporters_present(action, &defs);
            assert!(present.contains(&0));
            c.care.fatigue = 0;
            c.apply(action, &defs, &b);
            if c.pending_bond == Some(0) {
                fired_at = Some(week);
                break;
            }
        }
        assert!(fired_at.is_some(), "the bond crosses within 8 shared weeks");
        // The choice applies its outcome and the event never
        // fires twice.
        let before = c.stats.total();
        c.apply_bond_choice(0, &pool);
        assert_eq!(c.pending_bond, None);
        assert!(c.stats.total() >= before, "the outcome landed");
        for _ in 0..4 {
            c.care.fatigue = 0;
            c.apply(Action::Marathon, &defs, &b);
            assert_eq!(c.pending_bond, None, "once only");
        }
    }

    #[test]
    fn targets_mark_achieved_or_missed_and_pay_evaluation_points() {
        let b = Balance::default();
        let defs = default_targets();
        let (mut c, _) = baby();
        c.settle_targets(&defs);
        assert_eq!(c.target_at(&defs), None, "week 1 has no live target");
        // The W6 cup week: live at week index 5.
        c.week = 5;
        c.settle_targets(&defs);
        assert_eq!(c.target_at(&defs), Some(0));
        c.achieve_target(0);
        assert_eq!(c.targets[0], TargetState::Achieved);
        assert_eq!(c.targets_hit, 1);
        // A week passing unmet marks the next one missed.
        let (mut c, _) = baby();
        c.week = 6;
        c.settle_targets(&defs);
        assert_eq!(c.targets[0], TargetState::Missed);
        assert_eq!(c.targets_hit, 0);
        // The evaluation pays per achieved target.
        let mut g = graduate_record(
            Stats {
                hp: 60,
                mp: 45,
                atk: 38,
                def: 40,
                spc: 52,
            },
            Rank::A,
            40,
            3,
            2,
        );
        let base = evaluation_score(&g, &b);
        g.targets_hit = 3;
        assert_eq!(evaluation_score(&g, &b), base + 3 * b.eval_target_points);
        // And the festival fields its one strong foe.
        let (mut c, b) = baby();
        let bracket = c.make_bracket(TourneyKind::Festival, &b);
        assert_eq!(bracket.entrants().len(), 2, "one foe, one duel");
        let foe = &bracket.entrants()[1].foe;
        assert_eq!(foe.rank, Rank::B, "the next rank's body");
        assert_eq!(
            foe.stats.total(),
            b.rank_power[1] + b.festival_power_extra,
            "plus the festival's extra"
        );
    }

    #[test]
    fn a_passed_target_is_never_next_and_w36_can_still_be_taken() {
        // Slice 6.1 (Saka's device find): at generation week 37
        // the summary still named the W36 exam target as next.
        // The pointer must only ever aim forward.
        let b = Balance::default();
        let defs = default_targets();
        // On the exam target's eve it is both live and next.
        let (mut c, _) = baby();
        c.week = 35;
        c.settle_targets(&defs);
        assert_eq!(c.target_at(&defs), Some(3), "W36 is live in its week");
        assert_eq!(c.next_target(&defs), Some(3));
        assert_eq!(c.goal(&defs, &b), Goal::TargetNow(TargetKind::Official));
        // Won during week 36, it is achieved as ever.
        c.achieve_target(3);
        assert_eq!(c.targets[3], TargetState::Achieved);
        assert_eq!(c.targets_hit, 1);
        // A twin that lets the week slip: the settle marks it
        // missed, the pointer advances to the festival, and the
        // goal line never resurrects it.
        let (mut c, _) = baby();
        c.week = 36;
        c.settle_targets(&defs);
        assert_eq!(c.targets[3], TargetState::Missed);
        assert_eq!(c.next_target(&defs), Some(4), "next is the W47 festival");
        assert!(
            !matches!(c.goal(&defs, &b), Goal::TargetNow(_)),
            "a slipped target leaves the goal line"
        );
        // Even with the settle still owed (a display reached
        // straight after the week turned), the pointer skips
        // the stale pending target on its own.
        let (mut c, _) = baby();
        c.week = 36;
        c.targets = vec![TargetState::Pending; defs.len()];
        assert_eq!(c.targets[3], TargetState::Pending, "the settle is owed");
        assert_eq!(c.next_target(&defs), Some(4), "never aims backwards");
    }

    #[test]
    fn the_meal_drifts_stress_over_the_block_and_the_pat_is_capped() {
        let b = Balance::default();
        let (mut c, _) = baby();
        assert_eq!(
            c.choose_meal(Meal::Premium, &b),
            Err(BuyError::InsufficientFunds),
            "a broke tamer cannot feast"
        );
        // The drift, isolated by a twin on the basic meal doing
        // the same weeks: the premium twin's stress sits lower
        // by the choice relief plus the per-week drift. (Rest's
        // own -40 stress would clamp both twins at zero over
        // two weeks, so the second week meditates instead.)
        let (mut rich, _) = baby();
        rich.money = 1000;
        rich.care.stress = 90;
        rich.choose_meal(Meal::Premium, &b).unwrap();
        let (mut plain, _) = baby();
        plain.care.stress = 90;
        plain.choose_meal(Meal::Basic, &b).unwrap();
        rich.apply(Action::Rest, &[], &b);
        plain.apply(Action::Rest, &[], &b);
        assert_eq!(
            plain.care.stress - rich.care.stress,
            25 + 4,
            "choice relief 25 + one week of drift 4"
        );
        rich.apply(Action::Meditate, &[], &b);
        plain.apply(Action::Meditate, &[], &b);
        assert_eq!(
            plain.care.stress - rich.care.stress,
            25 + 2 * 4,
            "and the drift keeps running in week two"
        );
        // The pat: capped per week, resets with the week.
        let (mut c, b) = baby();
        for _ in 0..b.play_per_week {
            assert!(c.pet(&b));
        }
        assert!(!c.pet(&b), "the cap holds");
        c.apply(Action::Rest, &[], &b);
        assert!(c.pet(&b), "a new week, a fresh cap");
    }

    #[test]
    fn a_pre_slice_5_save_loads_with_a_basic_meal_and_no_sp() {
        // A slice-4 save: strip every slice-5 field back out.
        let (c, b) = elder();
        let mut v = serde_json::to_value(&c).unwrap();
        let obj = v.as_object_mut().unwrap();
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
            obj.remove(key);
        }
        let back: Creature = serde_json::from_value(v).unwrap();
        assert_eq!(back.meal, Meal::Basic);
        assert!(!back.pending_meal);
        assert_eq!(back.mood, 2, "the middle step");
        assert_eq!(back.sp, 0);
        assert!(back.bonds.is_empty() && back.targets.is_empty());
        assert_eq!(back.skills, c.skills, "learned skills survive the upgrade");
        let _ = b;
    }

    // ---- slice 8: hunger off, techniques, camp ----

    fn no_hunger() -> Balance {
        Balance {
            hunger_enabled: false,
            ..Balance::default()
        }
    }

    #[test]
    fn the_part_keeps_hunger_on_by_default() {
        // The part's default stays ON: only a kit's own
        // balance turns the meter off.
        assert!(Balance::default().hunger_enabled);
        no_hunger().validate().unwrap();
    }

    #[test]
    fn hunger_off_means_no_decay_no_slip_no_blunt() {
        let mut b = no_hunger();
        b.great_chance_pct = 0; // the gain read must be the plain one
        let (mut c, _) = baby();
        c.meal = Meal::Mid;
        c.care.hunger = 0;
        c.care.happiness = 2;
        // Four weeks of trainings: the belly never moves, the
        // happiness never slips for it, and an empty belly
        // never blunts a gain.
        for _ in 0..4 {
            c.care.fatigue = 0;
            let o = c.apply(Action::Marathon, &[], &b);
            assert!(!o.hungry);
            assert_eq!(o.deltas.hp, 3, "the full marathon gain, unblunted");
        }
        assert_eq!(c.care.hunger, 0, "no weekly decay with hunger off");
        assert_eq!(c.care.happiness, 2, "no belly-driven happiness slip");
        // The meal choice refills nothing with hunger off.
        c.money = 1_000;
        c.choose_meal(Meal::Premium, &b).unwrap();
        assert_eq!(c.care.hunger, 0);
    }

    #[test]
    fn hunger_off_meal_tiers_boost_training_efficiency() {
        let b = no_hunger();
        // Mid: +5% — marathon 3 stays 3, sparring 2+2 becomes
        // 2+2 (floor), so read the boost on a doubled great:
        // use the magic drill instead: 3 * 105% = 3. The clean
        // read is the premium tier on a great success.
        let (mut c, _) = baby();
        c.meal = Meal::Premium;
        // The stack's read is clearest on HP via a big base:
        // set a custom marathon gain through a cloned table.
        let mut b2 = b.clone();
        b2.marathon.gain.hp = 20;
        b2.great_chance_pct = 0; // the efficiency read must be exact
        let o = c.apply(Action::Marathon, &[], &b2);
        assert_eq!(o.deltas.hp, 22, "20 * 110% premium efficiency");
        let (mut c2, _) = baby();
        c2.meal = Meal::Mid;
        let o2 = c2.apply(Action::Marathon, &[], &b2);
        assert_eq!(o2.deltas.hp, 21, "20 * 105% mid efficiency");
        let (mut c3, _) = baby();
        let o3 = c3.apply(Action::Marathon, &[], &b2);
        assert_eq!(o3.deltas.hp, 20, "basic meal: no efficiency flavor");
    }

    #[test]
    fn technique_free_battles_keep_the_pre_slice8_dice() {
        // Two identical battles, one built the slice-4 way and
        // one through the technique constructor with no
        // techniques: the event streams and the dice state
        // must be identical, event for event.
        let b = Balance::default();
        let stats = Stats {
            hp: 30,
            mp: 12,
            atk: 14,
            def: 9,
            spc: 15,
        };
        let mut plain = Battle::with_skills(
            stats,
            stats,
            Tactic::Balanced,
            80,
            0,
            Rng::new(42),
            &[Skill::Renzoku],
            &[],
            &b,
        );
        let mut teched = Battle::with_techniques(
            stats,
            stats,
            Tactic::Balanced,
            80,
            0,
            Rng::new(42),
            &[Skill::Renzoku],
            &[],
            &[],
            &[],
            &b,
        );
        let mut stream_a = Vec::new();
        while let Some(e) = plain.step(&b) {
            stream_a.push(format!("{:?}", e.kind));
        }
        let mut stream_b = Vec::new();
        while let Some(e) = teched.step(&b) {
            stream_b.push(format!("{:?}", e.kind));
        }
        assert_eq!(stream_a, stream_b);
        assert_eq!(plain.rng_state(), teched.rng_state());
    }

    #[test]
    fn techniques_fire_named_events() {
        let b = Balance::default();
        let strong = Stats {
            hp: 40,
            mp: 20,
            atk: 16,
            def: 8,
            spc: 10,
        };
        let frail = Stats {
            hp: 24,
            mp: 6,
            atk: 6,
            def: 4,
            spc: 5,
        };
        // BattleCry opens (buff), then the empowered Heavy
        // lands: both named, in that order.
        let mut battle = Battle::with_techniques(
            strong,
            frail,
            Tactic::Balanced,
            100,
            0,
            Rng::new(7),
            &[],
            &[],
            &[Technique::BattleCry, Technique::Heavy],
            &[],
            &b,
        );
        let first = battle.step(&b).unwrap();
        assert!(matches!(
            first.kind,
            BattleEventKind::TechniqueBuff {
                technique: Technique::BattleCry
            }
        ));
        // The foe takes its plain turn, then the heavy strike.
        let mut saw_heavy = false;
        for _ in 0..6 {
            let Some(e) = battle.step(&b) else { break };
            if matches!(
                e.kind,
                BattleEventKind::TechniqueHit {
                    technique: Technique::Heavy,
                    damage
                } if damage > 10
            ) {
                saw_heavy = true;
                break;
            }
        }
        assert!(saw_heavy, "the buffed heavy strike lands named");
        // The healing wind fires only under its line.
        let mut hurt = Battle::with_techniques(
            strong,
            strong,
            Tactic::Balanced,
            100,
            0,
            Rng::new(9),
            &[],
            &[],
            &[Technique::HealingWind],
            &[],
            &b,
        );
        hurt.player_hp = 10;
        let e = hurt.step(&b).unwrap();
        assert!(matches!(
            e.kind,
            BattleEventKind::TechniqueHeal {
                technique: Technique::HealingWind,
                healed: 10
            }
        ));
    }

    #[test]
    fn foe_techniques_come_from_rank_b() {
        let b = Balance::default();
        let (mut c, _) = baby();
        c.rank = Rank::C;
        let mut any = false;
        for i in 0..40u64 {
            let foe = c.roll_peer_foe(0, &b);
            assert!(foe.techniques.is_empty(), "C-rank foes carry no technique");
            let _ = foe;
            let mut c2 = Creature::new_baby("タロ".into(), &b);
            c2.rank = Rank::A;
            c2.rng = Rng::new(1000 + i);
            let foe2 = c2.roll_peer_foe(0, &b);
            if !foe2.techniques.is_empty() {
                any = true;
            }
        }
        assert!(any, "A-rank foes sometimes carry a technique");
    }

    #[test]
    fn camp_refusals_and_the_graduation_boundary() {
        let b = Balance::default();
        let (mut c, _) = baby();
        // Mid-block: refused.
        c.week = 2;
        assert_eq!(
            c.start_camp(Action::Marathon, &b),
            Err(CampError::NotBlockStart)
        );
        // A camp starting on the graduation week itself would
        // run past the cycle's end: refused.
        c.week = 48;
        c.money = 10_000;
        assert_eq!(
            c.start_camp(Action::Marathon, &b),
            Err(CampError::CrossesGraduation)
        );
        // Rest is not a focus.
        c.week = 40;
        assert_eq!(c.start_camp(Action::Rest, &b), Err(CampError::NotTraining));
        // An empty purse is refused, and charges nothing.
        c.money = 100;
        assert_eq!(
            c.start_camp(Action::Marathon, &b),
            Err(CampError::InsufficientFunds)
        );
        assert_eq!(c.money, 100);
        assert!(c.camp.is_none());
        // The last block (weeks 45-48) ends exactly AT the
        // graduation week, never past it: allowed.
        c.week = 44;
        c.money = 10_000;
        assert!(c.start_camp(Action::Marathon, &b).is_ok());
        assert!(c.camp.is_some());
    }

    #[test]
    fn camp_weeks_boost_the_focus_and_settle_costs_once() {
        let b = Balance::default();
        let (mut c, _) = baby();
        c.money = 1_000;
        c.week = 4;
        c.care.fatigue = 20;
        c.care.stress = 30;
        c.start_camp(Action::Marathon, &b).unwrap();
        assert_eq!(c.money, 1_000 - b.camp_fee);
        let mut hp_gained = 0;
        for _ in 0..4 {
            let o = c.camp_week(&[], &b).expect("a camp week");
            hp_gained += o.deltas.hp;
            // Costs are deferred during the stay.
            assert_eq!(c.care.fatigue, 20, "fatigue waits for the return");
        }
        // Marathon 3 at the camp's +50% always beats the same
        // four weeks trained plainly at the same condition
        // (the twin resets its fatigue each week, mirroring
        // the camp's deferred costs).
        let (mut twin, _) = baby();
        twin.week = 4;
        twin.care.fatigue = 20;
        twin.care.stress = 30;
        let mut plain = 0;
        for _ in 0..4 {
            twin.care.fatigue = 20;
            plain += twin.apply(Action::Marathon, &[], &b).deltas.hp;
        }
        assert!(
            hp_gained >= plain + 2,
            "camp {hp_gained} beats plain {plain}"
        );
        let report = c.finish_camp(&b).expect("the stay settles");
        assert_eq!(report.gains.hp, hp_gained);
        assert_eq!(c.care.fatigue, 20 + b.camp_fatigue);
        assert_eq!(c.care.stress, 30 + b.camp_stress);
        assert!(c.camp.is_none());
    }

    #[test]
    fn camp_event_and_learning_roll() {
        let b = Balance::default();
        let pool = default_camp_events();
        // The event fires once, mid-stay.
        let (mut c, _) = baby();
        c.money = 5_000;
        c.start_camp(Action::Sparring, &b).unwrap();
        let mut fired = None;
        for _ in 0..4 {
            c.camp_week(&[], &b).unwrap();
            if fired.is_none() {
                fired = c.maybe_camp_event(&pool);
            } else {
                assert!(c.maybe_camp_event(&pool).is_none(), "once per camp");
            }
        }
        assert!(fired.is_some(), "the mid-stay event fires");
        let idx = c.pending_camp_event.expect("pending");
        let before = c.stats;
        c.apply_camp_event_choice(0, &pool);
        let _ = (idx, before);
        assert!(c.pending_camp_event.is_none());
        let _ = c.finish_camp(&b).unwrap();
        // Over many camps the learning roll lands often (65%),
        // and what it teaches is never a repeat.
        let mut learned_count = 0;
        for seed in 0..20u64 {
            let mut c = Creature::new_baby(format!("コ{seed}"), &b);
            c.money = 5_000;
            c.rng = Rng::new(seed * 31 + 5);
            c.start_camp(Action::Magic, &b).unwrap();
            for _ in 0..4 {
                c.camp_week(&[], &b).unwrap();
            }
            let report = c.finish_camp(&b).unwrap();
            if let Some(t) = report.learned {
                learned_count += 1;
                assert!(c.techniques.contains(&t));
                assert_eq!(c.techniques.len(), 1);
            }
        }
        assert!(
            learned_count >= 6,
            "the 65% roll lands over 20 camps: {learned_count}"
        );
    }

    #[test]
    fn tournament_wins_can_teach_a_technique() {
        let b = Balance {
            tourney_technique_chance_pct: 100,
            ..Balance::default()
        };
        let (mut c, _) = baby();
        let r = c.finish_tournament(TourneyKind::Open, true, &b);
        let t = r.technique_learned.expect("a sure roll teaches");
        assert!(c.techniques.contains(&t));
        // A loss never teaches.
        let (mut c2, _) = baby();
        let r2 = c2.finish_tournament(TourneyKind::Open, false, &b);
        assert!(r2.technique_learned.is_none());
    }

    #[test]
    fn techniques_and_camp_do_not_survive_the_save_shape() {
        // Old saves (no techniques / camp keys) load with the
        // defaults: no techniques, no camp.
        let (c, b) = baby();
        let mut v = serde_json::to_value(&c).unwrap();
        let obj = v.as_object_mut().unwrap();
        for key in ["techniques", "camp", "pending_camp_event"] {
            obj.remove(key);
        }
        let back: Creature = serde_json::from_value(v).unwrap();
        assert!(back.techniques.is_empty());
        assert!(back.camp.is_none());
        assert!(back.pending_camp_event.is_none());
        let _ = b;
    }
}
