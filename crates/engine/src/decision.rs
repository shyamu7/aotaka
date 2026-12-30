//! Final arbitration consumes only witnesses from a completed search layer.
//! No path generation or settlement happens here.
use crate::{
    Board, Piece,
    policy::{FourWide, Rules},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
mod adaptive;
pub mod conditioning;
mod model;
mod scout;
pub use model::{Read, Tracker};

#[derive(Default, Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Safety {
    #[default]
    Off,
    Center,
    Visits,
}

#[derive(Default, Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AfterPc {
    #[default]
    Normal,
    Seed,
    NoRival,
    Plain,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub book_first: bool,
    pub safety: Safety,
    pub solvency: bool,
    pub topout: bool,
    pub wide_response: bool,
    pub confirmations: u32,
    pub ren_gap: u32,
    pub after_pc: AfterPc,
    pub gate: i32,
    pub belief: i32,
    pub intent: i32,
    #[serde(skip_serializing_if = "default_adaptive")]
    pub adaptive: bool,
    #[serde(skip_serializing_if = "default_position")]
    pub position: i32,
    #[serde(skip_serializing_if = "default_offense")]
    pub offense: i32,
    #[serde(skip_serializing_if = "default_relief")]
    pub relief: i32,
    #[serde(skip_serializing_if = "default_tempo")]
    pub tempo: i32,
    #[serde(skip_serializing_if = "default_horizon")]
    pub horizon: i32,
    #[serde(skip_serializing_if = "default_reserve")]
    pub reserve: i32,
    #[serde(skip_serializing_if = "default_scouting")]
    pub scouting: i32,
    #[serde(skip_serializing_if = "default_danger")]
    pub danger: i32,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub last_stand: bool,
    #[serde(skip_serializing_if = "zero")]
    pub prediction: i32,
    #[serde(skip_serializing_if = "zero")]
    pub conditioning: i32,
    #[serde(skip_serializing_if = "ten")]
    pub condition_term1: i32,
    #[serde(skip_serializing_if = "ten")]
    pub condition_term2: i32,
    #[serde(skip_serializing_if = "ten")]
    pub condition_attack: i32,
    #[serde(skip_serializing_if = "ten")]
    pub condition_terrain: i32,
}
fn ten(v: &i32) -> bool {
    *v == 10
}
fn zero(v: &i32) -> bool {
    *v == 0
}
fn default_adaptive(v: &bool) -> bool {
    *v == Settings::default().adaptive
}
fn default_position(v: &i32) -> bool {
    *v == Settings::default().position
}
fn default_offense(v: &i32) -> bool {
    *v == Settings::default().offense
}
fn default_relief(v: &i32) -> bool {
    *v == Settings::default().relief
}
fn default_tempo(v: &i32) -> bool {
    *v == Settings::default().tempo
}
fn default_horizon(v: &i32) -> bool {
    *v == Settings::default().horizon
}
fn default_reserve(v: &i32) -> bool {
    *v == Settings::default().reserve
}
fn default_scouting(v: &i32) -> bool {
    *v == Settings::default().scouting
}
fn default_danger(v: &i32) -> bool {
    *v == Settings::default().danger
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            book_first: false,
            safety: Safety::Off,
            solvency: false,
            topout: false,
            wide_response: false,
            confirmations: 3,
            ren_gap: 5,
            after_pc: AfterPc::Normal,
            gate: 0,
            belief: 0,
            intent: 0,
            adaptive: false,
            position: 3,
            offense: 5,
            relief: 6,
            tempo: 1,
            horizon: 3,
            reserve: 2,
            scouting: 4,
            danger: 15,
            last_stand: false,
            prediction: 0,
            conditioning: 0,
            condition_term1: 10,
            condition_term2: 10,
            condition_attack: 10,
            condition_terrain: 10,
        }
    }
}
impl Settings {
    /// Include inactive defaults in the editor, but keep older receipt hashes stable.
    pub fn expanded(&self) -> Value {
        let mut value = json!(self);
        value["adaptive"] = json!(self.adaptive);
        value["position"] = json!(self.position);
        value["offense"] = json!(self.offense);
        value["relief"] = json!(self.relief);
        value["tempo"] = json!(self.tempo);
        value["horizon"] = json!(self.horizon);
        value["reserve"] = json!(self.reserve);
        value["scouting"] = json!(self.scouting);
        value["danger"] = json!(self.danger);
        value["last_stand"] = json!(self.last_stand);
        value["prediction"] = json!(self.prediction);
        value["conditioning"] = json!(self.conditioning);
        value["condition_term1"] = json!(self.condition_term1);
        value["condition_term2"] = json!(self.condition_term2);
        value["condition_attack"] = json!(self.condition_attack);
        value["condition_terrain"] = json!(self.condition_terrain);

        value
    }
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
    pub fn validate(&self, rules: Rules) -> Result<(), String> {
        if !(4..=20).contains(&self.danger) {
            return Err("decision.danger 应为 4..20".into());
        }
        if [
            self.position,
            self.offense,
            self.relief,
            self.tempo,
            self.horizon,
            self.reserve,
            self.scouting,
            self.prediction,
            self.conditioning,
            self.condition_term1,
            self.condition_term2,
            self.condition_attack,
            self.condition_terrain,
        ]
        .into_iter()
        .any(|w| !(0..=100).contains(&w))
        {
            return Err("decision 自适应权重应为 0..100 的整数".into());
        }
        if (self.solvency || self.topout) && rules != Rules::TetrioS2 {
            return Err("decision.solvency 和 decision.topout 只适用于 tetrio-s2".into());
        }
        if !(1..=32).contains(&self.confirmations) || self.ren_gap > 64 {
            return Err("decision.confirmations 应为 1..32，ren_gap 应为 0..64".into());
        }
        if [self.gate, self.belief, self.intent]
            .into_iter()
            .any(|w| !(0..=100).contains(&w))
        {
            return Err("decision.gate、belief 和 intent 应为 0..100 的整数".into());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Enemy {
    pub board: Board,
    pub pending: u64,
    pub b2b: bool,
    pub ren: u32,
    pub held: Option<Piece>,
    pub visible_t: Option<bool>,
    pub locks: Option<u64>,
    pub at_ms: Option<u64>,
    pub charge: Option<u32>,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Observation {
    pub own: Board,
    pub ren: u32,
    pub after_pc: bool,
    pub enemy: Option<Enemy>,
    pub wide: Option<FourWide>,
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct Line {
    #[serde(skip)]
    pub tail: Option<Board>,
    #[serde(skip)]
    pub kind: &'static str,
    pub exclusive: bool,
    pub ren_delta: i32,
    pub chain_delta: i32,
    pub depth: u32,
    pub inputs: u32,
    pub dug: u32,
    pub due: u32,
    pub released: u32,
    pub bank: u32,
    pub future_sent: u32,
    pub future_cancelled: u32,
    pub future_rise: u32,
    pub slots: u32,
    pub spin: u32,
    pub ren: u32,
    pub timing_ms: u32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Candidate {
    pub line: Line,
    pub root: usize,
    pub board: Board,
    /// Only the part of the rise not materialized on the first-lock board.
    pub rise: u32,
    pub pending: u64,
    pub incoming: u64,
    pub lines: u32,
    pub raw: u32,
    pub sent: u32,
    pub cancelled: u32,
    pub opening: bool,
    pub wide: bool,
    pub pc: bool,
    pub forced: bool,
    pub risk: u64,
    pub tail_risk: u64,
    pub score: i64,
    pub visits: u32,
    pub spike: u32,
    pub solvency: Option<i64>,
    pub topout: bool,
}

/// Results refer to the caller's list, not to a new move or a reconstructed board.
pub struct Pick {
    pub index: usize,
    pub trace: Value,
}

impl Candidate {
    fn center(&self, safety: Safety) -> u64 {
        let end = if safety == Safety::Center { 6 } else { 7 };
        let peak = self.board.0[3..end]
            .iter()
            .map(|c| 64 - c.leading_zeros())
            .max()
            .unwrap();
        (u64::from(peak) + u64::from(self.rise)).saturating_add(self.pending)
    }
    fn summary(&self, s: &Settings, bonus: i32) -> Value {
        json!({"root":self.root,"score":self.score,"bonus":bonus,"visits":self.visits,
          "center":self.center(s.safety),"risk":self.risk,"tail_risk":self.tail_risk,"spike":self.spike,
          "sent":self.sent,"raw":self.raw,"cancelled":self.cancelled,"pending":self.pending,
          "rise":self.rise,"solvency":self.solvency,"topout":self.topout,
          "opening":self.opening,"wide":self.wide,"pc":self.pc,"forced":self.forced})
    }
}

/// Input order breaks ties. Safety may veto a forced line, but optional
/// reranking may not silently overrule an equally safe mandatory tactic.
/// Visits are completed beam work, not Monte Carlo estimates.
pub fn pick(s: &Settings, read: &Read, candidates: &[Candidate]) -> Option<Pick> {
    if s.adaptive {
        return adaptive::pick(s, read, candidates);
    }
    let first = candidates.first()?;
    let mut pool: Vec<_> = (0..candidates.len()).collect();
    let mut reason = "original";
    let mut safe = None;
    let mut rescue = false;
    if s.solvency
        && first.solvency.is_some_and(|v| v < 0)
        && let Some(i) = candidates
            .iter()
            .position(|c| !c.topout && c.solvency.is_some_and(|v| v >= 0))
    {
        pool = vec![i];
        reason = "solvency";
        rescue = true;
    } else if s.topout
        && first.topout
        && let Some(i) = candidates.iter().position(|c| !c.topout)
    {
        pool = vec![i];
        reason = "topout";
        rescue = true;
    }
    if !rescue {
        // Once the leader is solvent, do not undo that guarantee in a
        // later book or opponent-based tie break.
        if s.solvency && first.solvency.is_some_and(|v| v >= 0) {
            pool.retain(|&i| candidates[i].solvency.is_some_and(|v| v >= 0));
        }
        if s.topout && !first.topout {
            pool.retain(|&i| !candidates[i].topout);
        }
        let filter =
            s.safety == Safety::Visits || (s.safety == Safety::Center && first.incoming > 0);
        if filter {
            let viable: Vec<_> = pool
                .iter()
                .copied()
                .filter(|&i| candidates[i].center(s.safety) <= 20)
                .collect();
            safe = Some(viable.len());
            if viable.is_empty() {
                // CC falls back to the highest spike. clys keeps visit rank 0.
                let i = *pool.iter().max_by_key(|&&i| {
                    let c = &candidates[i];
                    (
                        if s.safety == Safety::Center {
                            c.spike
                        } else {
                            c.visits
                        },
                        std::cmp::Reverse(i),
                    )
                })?;
                reason = if s.safety == Safety::Center {
                    "spike"
                } else {
                    "visits_fallback"
                };
                pool = vec![i];
            } else {
                if viable[0] != 0 {
                    reason = "center";
                }
                pool = viable;
            }
        }
        let initial = &candidates[pool[0]];
        pool.retain(|&i| {
            candidates[i].risk <= initial.risk && candidates[i].tail_risk <= initial.tail_risk
        });
        if first.forced && pool.iter().any(|&i| candidates[i].forced) {
            pool.retain(|&i| candidates[i].forced);
        }
        if !first.forced {
            let avoid =
                |c: &Candidate| (read.avoid_wide() && c.wide) || (read.avoid_book() && c.opening);
            if pool.iter().any(|&i| !avoid(&candidates[i])) {
                if avoid(&candidates[pool[0]]) {
                    reason = "switch";
                }
                pool.retain(|&i| !avoid(&candidates[i]));
            }
        }
        if s.book_first && !read.avoid_book() && pool.iter().any(|&i| candidates[i].opening) {
            if !candidates[pool[0]].opening {
                reason = "book";
            }
            pool.retain(|&i| candidates[i].opening);
        }
    }
    let base = pool[0];
    let mut index = base;
    if pool.len() > 1 && s.safety == Safety::Visits {
        index = *pool
            .iter()
            .max_by_key(|&&i| (candidates[i].visits, std::cmp::Reverse(i)))?;
        if index != base {
            reason = "visits";
        }
    }
    let leader = index;
    let base_bonus = read.bonus(s, &candidates[leader]);
    let mut bonus = base_bonus;
    // Compare score *differences* to the incumbent. A zero opponent signal
    // must preserve the native choice, including its non-additive tie breaks.
    for &i in &pool {
        let c = &candidates[i];
        if s.safety == Safety::Visits && c.visits != candidates[leader].visits {
            continue;
        }
        let b = read.bonus(s, c);
        if b > base_bonus
            && c.score.saturating_add(i64::from(b))
                > candidates[index].score.saturating_add(i64::from(bonus))
        {
            index = i;
            bonus = b;
            reason = "opponent";
        }
    }
    let c = &candidates[index];
    Some(Pick {
        index,
        trace: json!({"reason":reason,"changed":index!=0,"action_changed":first.root!=c.root,
        "rank":index,"candidates":candidates.len(),"eligible":pool.len(),"safe":safe,
        "safety":s.safety,"incoming":first.incoming,"model":read,
        "original":first.summary(s,read.bonus(s,first)),"chosen":c.summary(s,bonus)}),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(root: usize, height: u32) -> Candidate {
        let mut c = Candidate {
            root,
            incoming: 4,
            pending: 3,
            ..Default::default()
        };
        c.board.0[3] = (1 << height) - 1;
        c
    }
    #[test]
    fn center_uses_post_lock_meter_and_does_not_subtract_a_clear_twice() {
        let cfg = Settings {
            safety: Safety::Center,
            ..Default::default()
        };
        let read = Read::default();
        assert!(pick(&cfg, &read, &[]).is_none());
        let mut bad = row(0, 18);
        bad.lines = 4;
        bad.cancelled = 1;
        let good = row(1, 17);
        let x = pick(&cfg, &read, &[bad, good]).unwrap();
        assert_eq!(x.index, 1);
        assert_eq!(x.trace["reason"], "center");
        assert_eq!(x.trace["original"]["center"], 21);
        assert_eq!(x.trace["chosen"]["center"], 20);
        bad.pending = 0;
        bad.rise = 3;
        assert_eq!(pick(&cfg, &read, &[bad, good]).unwrap().index, 1);
        bad.incoming = 0;
        assert_eq!(pick(&cfg, &read, &[bad, good]).unwrap().index, 0);
    }
    #[test]
    fn center_and_visits_have_different_fourth_column_and_all_risky_fallbacks() {
        let mut cfg = Settings {
            safety: Safety::Center,
            ..Default::default()
        };
        let r = Read::default();
        let mut a = row(0, 17);
        a.board.0[6] = 1 << 18;
        a.visits = 9;
        let b = Candidate {
            spike: 8,
            visits: 3,
            ..row(1, 17)
        };
        assert_eq!(pick(&cfg, &r, &[a, b]).unwrap().index, 0);
        cfg.safety = Safety::Visits;
        assert_eq!(pick(&cfg, &r, &[a, b]).unwrap().index, 1);
        let b = Candidate {
            pending: u64::MAX,
            ..b
        };
        a.rise = 1;
        assert_eq!(
            pick(&cfg, &r, &[b, a]).unwrap().trace["reason"],
            "visits_fallback"
        );
        assert_eq!(pick(&cfg, &r, &[b, a]).unwrap().index, 1);
        cfg.safety = Safety::Center;
        let x = pick(&cfg, &r, &[a, b]).unwrap();
        assert_eq!(x.index, 1);
        assert_eq!(x.trace["safe"], 0);
        assert_eq!(x.trace["reason"], "spike");
    }
    #[test]
    fn rescues_before_topout_and_never_overrides_a_solvent_choice_with_book() {
        let cfg = Settings {
            solvency: true,
            topout: true,
            book_first: true,
            ..Default::default()
        };
        let r = Read::default();
        let bad = Candidate {
            topout: true,
            solvency: Some(-5),
            ..row(0, 21)
        };
        let reserve = Candidate {
            opening: true,
            solvency: Some(-1),
            ..row(1, 18)
        };
        let good = Candidate {
            solvency: Some(0),
            ..row(2, 17)
        };
        let x = pick(&cfg, &r, &[bad, reserve, good]).unwrap();
        assert_eq!((x.index, &x.trace["reason"]), (2, &json!("solvency")));
        let x = pick(&cfg, &r, &[bad, reserve]).unwrap();
        assert_eq!((x.index, &x.trace["reason"]), (1, &json!("topout")));
        assert_eq!(pick(&cfg, &r, &[good, reserve]).unwrap().index, 0);
    }
    #[test]
    fn book_requires_equal_or_better_risk_and_respects_mandatory_lines() {
        let cfg = Settings {
            book_first: true,
            ..Default::default()
        };
        let r = Read::default();
        let a = row(0, 5);
        let b = Candidate {
            opening: true,
            ..row(1, 6)
        };
        assert_eq!(pick(&cfg, &r, &[a, b]).unwrap().index, 1);
        assert_eq!(
            pick(&cfg, &r, &[Candidate { forced: true, ..a }, b])
                .unwrap()
                .index,
            0
        );
        assert_eq!(
            pick(&cfg, &r, &[a, Candidate { risk: 1, ..b }])
                .unwrap()
                .index,
            0
        );
        let delayed = Candidate { tail_risk: 2, ..a };
        let earlier = Candidate { risk: 1, ..b };
        assert_eq!(pick(&cfg, &r, &[delayed, earlier]).unwrap().index, 0);
        assert_eq!(pick(&Settings::default(), &r, &[a, b]).unwrap().index, 0);
    }
    #[test]
    fn opponent_bonus_must_change_the_order_and_cannot_waive_safety() {
        let cfg = Settings {
            gate: 10,
            safety: Safety::Center,
            ..Default::default()
        };
        let mut enemy = Enemy::default();
        enemy.board.0[4] = (1 << 20) - 1;
        let frame = Observation {
            enemy: Some(enemy),
            ..Default::default()
        };
        let mut tracker = Tracker::default();
        let read = tracker.observe(&cfg, &frame);
        let a = row(0, 5);
        let b = Candidate {
            score: -10,
            sent: 7,
            ..row(1, 6)
        };
        let choice = pick(&cfg, &read, &[a, b]).unwrap();
        assert_eq!(
            (choice.index, &choice.trace["reason"]),
            (1, &json!("opponent"))
        );
        let unsafe_b = Candidate { pending: 20, ..b };
        assert_eq!(pick(&cfg, &read, &[a, unsafe_b]).unwrap().index, 0);
        let blind = tracker.observe(&cfg, &Observation::default());
        assert_eq!(pick(&cfg, &blind, &[a, b]).unwrap().index, 0);
    }
}
