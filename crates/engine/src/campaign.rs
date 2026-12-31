//! Branch-local objectives. Game adapters provide judged, visible moves and
//! promote only the first step after the actual lock is confirmed.
use crate::{
    policy::{FourWide, Rules, Tactics},
    strategy::Edge,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    pub enabled: bool,
    pub reserve: usize,
    pub max_age: u8,
    pub danger: u8,
    pub power: i32,
    pub defense: i32,
    pub shape: i32,
    pub continuity: i32,
    pub spins: i32,
    pub wide: i32,
    pub chain: i32,
    pub ren_cut: i32,
    pub ren_weak: i32,
    pub spike_min: u8,
    pub spin_depth: u8,
    pub stacking: Stacking,
    #[serde(skip_serializing_if = "zero")]
    pub donation: i32,
    #[serde(skip_serializing_if = "zero")]
    pub finisher: i32,
    #[serde(skip_serializing_if = "zero")]
    pub headroom: i32,
}
fn zero(v: &i32) -> bool {
    *v == 0
}
impl Default for Options {
    fn default() -> Self {
        Self {
            enabled: false,
            reserve: 3,
            max_age: 8,
            danger: 15,
            power: 4,
            defense: 8,
            shape: 3,
            continuity: 5,
            spins: 4,
            wide: 4,
            chain: 3,
            ren_cut: 4,
            ren_weak: 2,
            spike_min: 6,
            spin_depth: 3,
            stacking: Stacking::Auto,
            donation: 0,
            finisher: 0,
            headroom: 0,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stacking {
    #[default]
    Auto,
    Edge,
    SixThree,
    SevenTwo,
    Off,
}

impl Options {
    pub fn expanded(&self) -> Value {
        let mut value = json!(self);
        value["donation"] = json!(self.donation);
        value["finisher"] = json!(self.finisher);
        value["headroom"] = json!(self.headroom);
        value
    }
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.reserve > 6 || !(1..=32).contains(&self.max_age) || !(4..=22).contains(&self.danger)
        {
            return Err("campaign.reserve 需为 0..6，max_age 为 1..32，danger 为 4..22".into());
        }
        if !(1..=40).contains(&self.spike_min) || self.spin_depth > 3 {
            return Err("campaign.spike_min 需为 1..40，spin_depth 为 0..3".into());
        }
        if [
            self.ren_cut,
            self.donation,
            self.finisher,
            self.headroom,
            self.ren_weak,
            self.power,
            self.defense,
            self.shape,
            self.continuity,
            self.spins,
            self.wide,
            self.chain,
        ]
        .into_iter()
        .any(|x| !(0..=100).contains(&x))
        {
            return Err("campaign 战术权重需为 0..100".into());
        }
        Ok(())
    }
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    #[default]
    None,
    Opening,
    Pc,
    FourWide,
    Ren,
    Spin,
    Surge,
    Chain,
    Burst,
    Dig,
    Counter,
    Survival,
    Stack,
}
#[derive(Debug, Clone, Copy, Default)]
pub struct Event {
    pub raw: u64,
    pub sent: u64,
    pub cancelled: u64,
    pub dug: u32,
    pub b2b_before: Option<u32>,
    pub b2b_after: Option<u32>,
    pub released: u64,
    pub opening: bool,
    pub pc_route: bool,
    pub pc_exclusive: bool,
    pub wide_left: Option<u8>,
}

mod donation;
mod field;
mod spins;
use crate::{Piece, policy::four_wide};
use field::{Field, wait};
use spins::Pattern;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Change {
    #[default]
    Start,
    Continue,
    Switch,
    Interrupted,
    Expired,
    Converted,
    Completed,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Plan {
    pub kind: Kind,
    pub age: u8,
    pub gain: i32,
    pub terrain: i32,
    from: Kind,
    change: Change,
    field: Field,
    i_wait: Option<u8>,
    t_wait: Option<u8>,
    pattern: Pattern,
    potential: u8,
    projected_spins: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    donation_plan: Option<donation::Setup>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ren_finish: Option<Finish>,
    spin_value: i32,
    target: Option<u8>,
    target_value: i32,
    escape: i32,
    spin_run: u8,
    channel: Option<u8>,
    residue: u8,
    streak: u8,
    pressure: u8,
    raw: u16,
    cancelled: u16,
    sent: u16,
    spike: u16,
    released: u16,
    b2b: Option<u16>,
    dug: u8,
    rise: u8,
    pc: bool,
    exclusive: bool,
    burst: bool,
    weak: u8,
    broken: u8,
    ren_cost: i32,
    can_continue: Option<bool>,
}
// A converted REN may be followed by either another scored clear or a
// recovery lock. Record the board trade-off independently of raw damage,
// combo credit, and the season-specific Surge classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
struct Finish {
    kind: &'static str,
    recovery: i32,
    units: i32,
}

fn short(n: u64) -> u16 {
    n.min(u16::MAX.into()) as u16
}

fn wide_channel(
    e: &Edge<'_>,
    a: Event,
    wide: FourWide,
    forming: bool,
) -> (Option<crate::policy::Window>, Option<u8>, u8) {
    if !forming {
        return (None, None, 0);
    }
    let window = four_wide(e.after, wide);
    let channel = a
        .wide_left
        .filter(|&x| match x {
            0 | 6 => wide.allow_side,
            1..=5 => wide.allow_center,
            _ => false,
        })
        .or_else(|| window.map(|w| w.start as u8));
    let residue = window
        .filter(|w| Some(w.start as u8) == channel)
        .map_or(0, |w| w.residue as u8);
    (window, channel, residue)
}

impl Kind {
    fn converts_to(self, kind: Kind) -> bool {
        matches!(
            (self, kind),
            (
                Kind::Opening,
                Kind::Pc | Kind::Spin | Kind::Chain | Kind::FourWide
            ) | (Kind::FourWide, Kind::Ren)
                | (Kind::Dig | Kind::Survival, Kind::Counter)
                | (Kind::Chain, Kind::Surge | Kind::Burst)
                | (Kind::Stack, Kind::Spin | Kind::Chain)
                | (Kind::Ren, Kind::Burst)
        )
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Opening => "opening",
            Self::Pc => "pc",
            Self::FourWide => "four_wide",
            Self::Ren => "ren",
            Self::Spin => "spin",
            Self::Surge => "surge",
            Self::Chain => "chain",
            Self::Burst => "burst",
            Self::Dig => "dig",
            Self::Counter => "counter",
            Self::Survival => "survival",
            Self::Stack => "stack",
        }
    }
}

impl Plan {
    pub fn label(&self) -> &'static str {
        self.kind.label()
    }
    pub fn slots(&self) -> u32 {
        u32::from(self.potential)
    }
    pub fn report(&self) -> Value {
        let mut v = json!(self);
        v["formation"] = json!(self.field.formation());
        if self.target.is_some() {
            v["target_formation"] = json!(field::formation(self.target));
        }
        v
    }

    /// Call after enumerating *all* legal siblings, including Hold. This
    /// does not generate any moves or charge credit for invisible pieces.
    pub fn check_ren(&mut self, o: &Options, can_clear: bool) -> i32 {
        if self.broken < 2 || self.can_continue.is_some() {
            return 0;
        }
        self.can_continue = Some(can_clear);
        self.ren_cost = o.ren_weak * i32::from(self.weak.min(6))
            + if can_clear {
                o.ren_cut * i32::from((self.broken - 1).min(8))
            } else {
                0
            };
        self.gain -= self.ren_cost;
        -self.ren_cost
    }

    // A release is specific to S2. Keep the caller's judged release and spin
    // classification, including the policy's disabled tactics.
    fn finish_ren(
        self,
        a: Event,
        before: Field,
        after: Field,
        clearing: bool,
        exit: bool,
        conversion: Option<(&'static str, bool)>,
    ) -> Option<Finish> {
        let recovery = (before.buried() - after.buried() + i32::from(before.peak)
            - i32::from(after.peak)
            + i32::from(after.clean.min(3))
            - i32::from(before.clean.min(3)))
        .clamp(-4, 4);
        let (kind, units) = if clearing {
            if a.cancelled > 0 {
                ("parry", recovery.max(0))
            } else {
                let (kind, converted) = conversion?;
                (kind, if converted { recovery } else { recovery.min(0) })
            }
        } else if exit && self.streak >= 2 && (self.sent > 0 || self.cancelled > 0) {
            ("exit", recovery)
        } else {
            return None;
        };
        Some(Finish {
            kind,
            recovery,
            units,
        })
    }

    pub fn advance(
        self,
        o: &Options,
        rules: Rules,
        t: Tactics,
        wide: FourWide,
        e: &Edge<'_>,
        a: Event,
    ) -> Self {
        if !o.enabled {
            return Self::default();
        }
        let before = Field::read(e.before);
        let after = Field::read(e.after);
        let i_wait = wait(e, Piece::I);
        let t_wait = wait(e, Piece::T);
        let pending = e.pending.saturating_sub(a.cancelled).saturating_sub(e.rise);
        let pressure =
            (u64::from(after.peak) + u64::from(e.virtual_rise) + pending.min(40)).min(255) as u8;
        let urgent = pressure >= o.danger;
        let damaged = e.rise > 0;
        let expired = self.age >= o.max_age;
        let reset = expired || damaged || self.pc;
        let prior = if reset { Kind::None } else { self.kind };
        let dig = t.dig.enabled();
        let uncovered = before.buried() - after.buried();
        let clearing = e.lines > 0;
        let chain_break = a.b2b_before.is_some() && a.b2b_after.is_none() && clearing;
        let released = if rules == Rules::TetrioS2 {
            a.released
        } else {
            0
        };
        let counter = dig
            && (a.cancelled > 0
                || (self.rise > 0 || matches!(prior, Kind::Dig | Kind::Survival)) && a.sent > 0);
        let combo = t.combo.enabled();
        let investing = !urgent && !damaged && e.virtual_rise == 0;
        let forming = investing && t.four_wide.enabled() && combo;
        let (window, channel, residue) = wide_channel(e, a, wide, forming);
        let pattern = if t.tspin.enabled() {
            spins::identify(e, rules)
        } else {
            Pattern::None
        };
        let spun = pattern != Pattern::None;
        let forecast = if t.tspin.enabled() && investing {
            spins::project(e.after, e, o.spin_depth)
        } else {
            spins::Projection::default()
        };
        let potential = forecast.lines;
        let spin_run = if spun && e.piece == Piece::T && e.spin == crate::Spin::Full {
            if reset {
                1
            } else {
                self.spin_run.saturating_add(1)
            }
        } else {
            0
        };
        let donation = potential > 0
            && !clearing
            && e.piece != Piece::T
            && potential > spins::project(e.before, e, o.spin_depth).lines;
        let pc = t.pc.enabled() && e.pc;
        let exclusive = pc && a.pc_exclusive;
        let pc_route = t.pc.enabled() && a.pc_route && investing;
        let opening = t.opening.enabled() && a.opening && investing;
        let sent = short(a.sent);
        // A spike is a run of consecutive sending locks. A new attack after
        // a zero-net clear does not retroactively join an earlier burst.
        let spike = if sent == 0 || reset {
            sent
        } else {
            self.spike.saturating_add(sent)
        };
        let burst = sent > 0 && spike >= u16::from(o.spike_min);
        let weak_before = if reset || !combo || self.broken != 0 || e.before_streak == 0 {
            0
        } else {
            self.weak
        };
        let weak = if combo && investing && !opening && !pc && !pc_route {
            weak_before.saturating_add(u8::from(
                clearing
                    && e.lines <= 2
                    && a.cancelled == 0
                    && a.sent == 0
                    && e.spin == crate::Spin::None,
            ))
        } else {
            0
        };
        let broken =
            if combo && !clearing && investing && !opening && !pc_route && !pc && a.dug == 0 {
                e.before_streak.min(255) as u8
            } else {
                0
            };
        let kind = if pc {
            Kind::Pc
        } else if counter {
            Kind::Counter
        } else if urgent {
            Kind::Survival
        } else if dig
            && (a.dug > 0 || damaged || uncovered > 0 && (e.pending > 0 || before.cover > 0))
        {
            Kind::Dig
        } else if released > 0 {
            Kind::Surge
        } else if pc_route {
            Kind::Pc
        } else if opening {
            Kind::Opening
        } else if channel.is_some() && (a.wide_left.is_some() || !clearing) {
            Kind::FourWide
        } else if spun || donation {
            Kind::Spin
        } else if burst {
            Kind::Burst
        } else if combo && e.streak >= 2 {
            Kind::Ren
        } else if a.b2b_after.is_some() && (clearing || prior == Kind::Chain) {
            Kind::Chain
        } else {
            Kind::Stack
        };

        let same = prior == kind
            && match kind {
                Kind::FourWide => self.channel == channel,
                Kind::Stack => self.field.well == after.well && after.well.is_some(),
                Kind::Ren => e.before_streak > 0 && clearing,
                Kind::Spin => spun || donation,
                Kind::Pc => pc || pc_route,
                _ => true,
            };
        let converted = prior.converts_to(kind);
        let change = if pc {
            Change::Completed
        } else if self.kind == Kind::None {
            Change::Start
        } else if damaged || urgent && !same {
            Change::Interrupted
        } else if expired {
            Change::Expired
        } else if same {
            Change::Continue
        } else if converted {
            Change::Converted
        } else {
            Change::Switch
        };
        let mut gain = o.power
            * (i32::from(sent.min(8)) + i32::from(!exclusive && burst && (reset || !self.burst)));
        if dig {
            gain += o.defense
                * (i32::from(short(a.cancelled).min(8))
                    + a.dug.min(4) as i32
                    + uncovered.clamp(-4, 4)
                    + i32::from(counter));
        }
        if !exclusive && t.tspin.enabled() {
            gain += o.spins
                * (i32::from(spin_run.saturating_sub(1).min(2))
                    + i32::from(spun) * (e.lines.min(3) as i32)
                    + i32::from(spun && e.piece == Piece::T && self.potential > 0 && !reset)
                    - i32::from(
                        !spun
                            && e.piece == Piece::T
                            && self.potential > 0
                            && !reset
                            && investing
                            && !pc
                            && !opening,
                    ));
        }
        if !exclusive && combo && clearing {
            gain += o.chain * e.streak.saturating_sub(1).min(6) as i32;
            if kind == Kind::FourWide && a.wide_left.is_some() {
                gain += o.wide * 2
            }
        }
        // S2 charge only has value when the local judge actually released
        // packets. Under pressure an ordinary clear may be the safest exit.
        if !exclusive && released > 0 {
            gain += o.chain * i32::from(short(released).min(8))
        } else if chain_break && investing && !counter && !pc && e.streak < 3 {
            gain -= o.chain * 2
        } else if !exclusive && a.b2b_after.is_some() && a.b2b_before.is_some() && clearing {
            gain += o.chain
        }
        let advanced = converted
            || same
                && (clearing
                    || opening
                    || pc_route
                    || donation
                    || kind == Kind::FourWide && after.peak > before.peak
                    || kind == Kind::Stack && after.depth > before.depth);
        if advanced && !urgent && !exclusive {
            gain += o.continuity
        }
        // Reward opening an actual channel under pressure, not merely
        // counting every almost-full row as an incoming garbage line.
        let escape = if dig && (urgent || e.pending > 0 || a.dug > 0) {
            let access = |s: Field| {
                i32::from(s.clean.min(4))
                    - i32::from(s.blocked.min(4))
                    - i32::from(s.bends.min(4))
                    - i32::from(s.peak.saturating_sub(10))
            };
            (access(after) - access(before)).clamp(-4, 4)
        } else {
            0
        };
        if !exclusive && (escape > 0 || a.dug == 0 && a.cancelled == 0) {
            gain += o.defense * escape;
        }
        let (target, target_value) =
            if investing && !pc && channel.is_none() && !opening && !pc_route {
                field::target(
                    e.after,
                    o.stacking,
                    e,
                    i_wait,
                    if reset { None } else { self.target },
                )
            } else {
                (None, 0)
            };
        let donation_plan = if o.donation > 0
            && investing
            && t.tspin.enabled()
            && !clearing
            && !opening
            && !pc_route
            && !pc
            && e.before_streak == 0
            && pending == 0
        {
            donation::probe(e, o.spin_depth, potential, o.danger)
        } else {
            None
        };
        let ren_finish = if o.finisher > 0
            && combo
            && e.before_streak >= 1
            && !pc
            && !opening
            && !pc_route
            && !damaged
            && e.virtual_rise == 0
        {
            let conversion = if sent > 0 {
                Some((
                    if released > 0 {
                        "release"
                    } else if e.lines == 4 || spun {
                        "bridge"
                    } else {
                        "convert"
                    },
                    true,
                ))
            } else if investing && e.lines <= 2 && !spun && a.dug == 0 {
                Some(("unconverted", false))
            } else {
                None
            };
            self.finish_ren(a, before, after, clearing, investing && !reset, conversion)
        } else {
            None
        };
        let mut terrain = o.shape * (after.utility(i_wait).clamp(-48, 8) + target_value);
        // Charge the delay to the next visible T; do not spend the
        // projected lines as raw attack, cancellation or combo.
        let spin_value = if potential > 0 {
            let relief = (after.buried() + forecast.relief).clamp(-2, 2);
            (2 * i32::from(potential) + relief + i32::from(forecast.count.saturating_sub(1))
                - i32::from(t_wait.unwrap_or(0).saturating_sub(1)))
            .max(1)
        } else {
            0
        };
        if investing {
            terrain += o.spins * spin_value;
            if let Some(setup) = donation_plan {
                terrain += o.donation * setup.units;
            }
            if let Some(w) = window.filter(|w| Some(w.start as u8) == channel) {
                terrain += o.wide * (w.potential.min(8) as i32 + i32::from(residue % 4 == 3));
            }
            // Protect a ready shaft if a visible I can cash it in. Do not
            // penalize a completed quad, PC, exposed dig or tactical conversion.
            if before.depth >= 4
                && before.well != after.well
                && !clearing
                && i_wait.is_some()
                && !donation
            {
                terrain -= o.shape * 3;
            }
        } else if urgent {
            terrain -= o.defense * (1 + i32::from(pressure - o.danger).min(12));
        }
        if let Some(finish) = ren_finish {
            terrain += o.finisher * finish.units;
        }
        Self {
            kind,
            donation_plan,
            ren_finish,
            age: if same { self.age + 1 } else { 1 },
            gain,
            terrain,
            from: self.kind,
            change,
            field: after,
            i_wait,
            t_wait,
            pattern: if donation { Pattern::Donation } else { pattern },
            potential,
            projected_spins: forecast.count,
            spin_value,
            target,
            target_value,
            escape,
            spin_run,
            channel,
            residue,
            streak: e.streak.min(255) as u8,
            pressure,
            raw: short(a.raw),
            sent,
            cancelled: short(a.cancelled),
            spike,
            released: short(released),
            b2b: a.b2b_after.map(|n| n.min(65535) as u16),
            dug: a.dug.min(255) as u8,
            rise: e.rise.min(255) as u8,
            pc,
            exclusive,
            burst,
            weak,
            broken,
            ren_cost: 0,
            can_continue: None,
        }
    }
}
