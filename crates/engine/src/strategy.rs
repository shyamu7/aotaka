//! Optional tactical choices. All inputs come from the same simulated branch.
use crate::{
    Board, Piece, Spin,
    features::{Surface, heights},
    policy::{FourWide, Tactics, four_wide},
    slots,
};
use aotaka_core::supply::Bag;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PcOrder {
    #[default]
    First,
    Fastest,
    Attack,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Strategy {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub pc_chain: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub pc_overlap: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub pc_expectimax: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub pc_four_line: bool,
    #[serde(skip_serializing_if = "zero_samples")]
    pub pc_samples: usize,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub book_mirror: bool,
    #[serde(skip_serializing_if = "crate::campaign::Options::is_default")]
    pub campaign: crate::campaign::Options,
    pub pc_order: PcOrder,
    pub pc_reuse: bool,
    pub pc_exclusive: bool,
    pub pc_odds: i32,
    pub book_depth: usize,
    pub exclude: Vec<String>,
    pub slot_limit: usize,
    pub bag_slots: bool,
    pub slot_lines: i32,
    pub projected_surface: bool,
    pub ren: [i32; 5],
    pub break_first: i32,
    pub short_b2b: i32,
    pub bridge: i32,
    pub counter: i32,
    pub wide_donation: i32,
    pub early_fire: i32,
}

fn zero_samples(n: &usize) -> bool {
    *n == 0
}
impl Strategy {
    pub fn is_default(&self) -> bool {
        self == &Self::default()
    }
    pub fn validate(&self) -> Result<(), String> {
        self.campaign.validate()?;
        if self.pc_samples > 5040 {
            return Err("strategy.pc_samples 需为 0..5040".into());
        }
        if self.book_depth > 6 || self.slot_limit > 3 {
            return Err("strategy.book_depth 需为 0..6，slot_limit 需为 0..3".into());
        }
        if self.exclude.len() > 64
            || self.exclude.iter().enumerate().any(|(i, name)| {
                self.exclude[..i].contains(name) || !crate::resources::valid_exclusion(name)
            })
        {
            return Err(
                "strategy.exclude 需要当前图谱中存在的家族:章节，最多 64 项且不能重复".into(),
            );
        }
        if self
            .ren
            .into_iter()
            .chain([
                self.pc_odds,
                self.slot_lines,
                self.break_first,
                self.short_b2b,
                self.bridge,
                self.counter,
                self.wide_donation,
                self.early_fire,
            ])
            .any(|n| !(-100..=100).contains(&n))
        {
            return Err("strategy 权重需为 -100..100 的整数".into());
        }
        Ok(())
    }
}

#[derive(Default, Debug, Clone, Copy, Serialize)]
pub struct Comparison {
    pub candidates: usize,
    pub legal: usize,
    pub cost: u64,
    pub raw: u64,
}

impl PcOrder {
    /// Never let the score of an unverified suffix select a geometric first move.
    pub fn choose<T>(
        self,
        routes: Vec<T>,
        mut verify: impl FnMut(&T) -> Option<(u64, u64)>,
    ) -> (Option<T>, Comparison) {
        let mut stats = Comparison {
            candidates: routes.len(),
            ..Default::default()
        };
        let mut best = None;
        for route in routes {
            let Some((cost, raw)) = verify(&route) else {
                continue;
            };
            stats.legal += 1;
            let better = match self {
                Self::First => false,
                Self::Fastest => cost < stats.cost || (cost == stats.cost && raw > stats.raw),
                Self::Attack => raw > stats.raw || (raw == stats.raw && cost < stats.cost),
            };
            if best.is_none() || better {
                best = Some(route);
                stats.cost = cost;
                stats.raw = raw;
            }
        }
        (best, stats)
    }
}

/// History limited to the preceding lock of this very line. Never infer an
/// observed predecessor from a positive B2B counter alone.
#[derive(Default, Clone, Copy)]
pub struct Previous {
    pub difficult: bool,
    pub setup: bool,
    pub received: bool,
}
pub struct Edge<'a> {
    pub before: &'a Board,
    pub after: &'a Board,
    pub held: Option<Piece>,
    pub remaining: &'a [Piece],
    pub bag: Bag,
    pub piece: Piece,
    pub spin: Spin,
    pub lines: u32,
    pub cells: &'a [(u8, u8); 4],
    pub pc: bool,
    pub streak: u32,
    pub before_streak: u32,
    pub b2b: bool,
    pub pending: u64,
    pub rise: u64,
    pub virtual_rise: u32,
}

#[derive(Clone, Copy, Default, Serialize)]
pub struct Adjustment {
    pub ren: i32,
    pub break_first: i32,
    pub short_b2b: i32,
    pub bridge: i32,
    pub counter: i32,
    pub wide_donation: i32,
    pub early_fire: i32,
    pub pc_odds: i32,
    pub fills: u32,
    pub slot_lines: i32,
    pub surface: i32,
}
impl Adjustment {
    pub fn gain(self) -> i32 {
        self.ren
            + self.break_first
            + self.short_b2b
            + self.bridge
            + self.counter
            + self.wide_donation
            + self.early_fire
    }
    pub fn terrain(self) -> i32 {
        self.slot_lines + self.surface + self.pc_odds
    }
}

impl Edge<'_> {
    pub fn history(&self) -> Previous {
        let difficult = self.lines > 0 && self.b2b;
        let top = *heights(self.after)[3..7].iter().max().unwrap() as u32;
        Previous {
            difficult,
            setup: difficult
                && (self.spin == Spin::Mini || self.spin == Spin::Full && self.lines == 1),
            received: self.lines == 0
                && self.rise > 0
                && top.saturating_add(self.virtual_rise) < 16,
        }
    }
}

impl Strategy {
    pub fn adjust(
        &self,
        t: Tactics,
        wide: FourWide,
        prev: Option<Previous>,
        s: &Edge<'_>,
    ) -> Adjustment {
        let mut a = Adjustment::default();
        let tsd = s.piece == Piece::T && s.spin == Spin::Full && s.lines == 2 && t.tspin.enabled();
        if !(s.pc && self.pc_exclusive && t.pc.enabled()) {
            if t.combo.enabled() {
                if !s.pc && s.streak > 2 {
                    a.ren = self.ren[((s.streak - 3) / 2).min(4) as usize]
                }
                if s.before_streak == 1 && s.lines == 0 {
                    a.break_first = self.break_first
                }
                if prev.is_some_and(|p| !p.difficult) && s.b2b && s.lines > 0 && s.streak < 6 {
                    a.short_b2b = self.short_b2b
                }
            }
            if prev.is_some_and(|p| p.setup) && tsd && s.b2b && s.streak >= 2 {
                a.bridge = self.bridge
            }
            // Unlike a static opportunity, the reply must occur on this branch.
            if t.dig.enabled() && prev.is_some_and(|p| p.received) && (tsd || s.lines == 4) {
                a.counter = self.counter
            }
            if t.four_wide.enabled()
                && t.combo.enabled()
                && s.lines > 0
                && s.rise == 0
                && s.virtual_rise == 0
                && let Some(w) = four_wide(s.before, wide)
                && s.cells
                    .iter()
                    .all(|&(x, _)| (w.start..w.start + 4).contains(&(x as usize)))
            {
                if tsd
                    && four_wide(s.after, wide)
                        .is_some_and(|n| n.start == w.start && n.residue % 4 != 0)
                {
                    a.wide_donation = self.wide_donation
                } else if s.pending == 0 && s.before_streak == 0 && !tsd && w.depth >= 2 {
                    a.early_fire = self.early_fire
                }
            }
        }
        if self.slot_limit > 0 && t.tspin.enabled() && s.virtual_rise == 0 {
            let p = if self.bag_slots {
                slots::project_bag(s.after, s.held, s.remaining, s.bag, self.slot_limit)
            } else {
                slots::project(s.after, s.held, s.remaining, self.slot_limit)
            };
            a.fills = p.fills;
            a.slot_lines = p.lines as i32 * self.slot_lines;
            if self.projected_surface && p.board != *s.after {
                let cost = |b: &Board| {
                    let m = Surface::measure(b, &heights(b), None);
                    38 * m.holes + 4 * m.roughness + 6 * m.peak
                };
                a.surface = cost(s.after) - cost(&p.board);
            }
        }
        a
    }
}

/// A suggested suffix is private to one seat, one ruleset and one game.
/// It contains neither executable input nor a score. Match the next actual
/// lock and its public supply before the local generator can consider it.
#[derive(Clone, Debug)]
pub struct Carry {
    lock: u64,
    board: Board,
    held: Option<Piece>,
    visible: Vec<Piece>,
    rest: Vec<crate::resources::PcStep>,
}
impl Carry {
    pub fn after(lock: u64, visible: &[Piece], plan: &[crate::resources::PcStep]) -> Option<Self> {
        let (done, tail) = plan.split_first()?;
        if tail.is_empty() {
            return None;
        }
        let mut rest = tail.to_vec();
        for step in &mut rest {
            step.cursor = step.cursor.checked_sub(done.cursor)?;
        }
        Some(Self {
            lock: lock.checked_add(1)?,
            board: done.board,
            held: done.held,
            visible: visible.get(done.cursor..)?.to_vec(),
            rest,
        })
    }
    pub fn resume(
        &self,
        lock: u64,
        board: &Board,
        held: Option<Piece>,
        visible: &[Piece],
        depth: usize,
    ) -> Option<Vec<crate::resources::PcStep>> {
        (self.lock == lock
            && self.board == *board
            && self.held == held
            && visible.starts_with(&self.visible)
            && self.rest.len() <= depth
            && self.rest.last()?.cursor <= visible.len())
        .then(|| self.rest.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::{Mode, Policy, Rules};
    use Piece::*;
    fn edge() -> Edge<'static> {
        Edge {
            before: &Board([15, 15, 15, 0, 0, 0, 0, 15, 15, 15]),
            after: &Board([1, 0, 5, 3, 3, 3, 3, 3, 3, 3]),
            piece: I,
            held: Some(T),
            remaining: &[],
            bag: Bag::default(),
            lines: 1,
            streak: 1,
            before_streak: 0,
            b2b: false,
            spin: Spin::None,
            cells: &[(3, 0), (4, 0), (5, 0), (6, 0)],
            pending: 0,
            rise: 0,
            virtual_rise: 0,
            pc: false,
        }
    }
    #[test]
    fn pc_order_uses_the_whole_verified_line() {
        let routes = [None, Some((20, 8)), Some((30, 12)), Some((20, 9))];
        for (order, expected) in [(PcOrder::Fastest, 3), (PcOrder::Attack, 2)] {
            let (picked, report) = order.choose(vec![0, 1, 2, 3], |i| routes[*i]);
            assert_eq!(picked, Some(expected));
            assert_eq!((report.candidates, report.legal), (4, 3));
        }
    }
    #[test]
    fn ren_break_and_b2b_use_separate_gates() {
        let mut p = Policy::new(Rules::Jstris);
        let s = Strategy {
            ren: [2, 4, 6, 8, 10],
            break_first: -7,
            short_b2b: -5,
            pc_exclusive: true,
            ..Default::default()
        };
        let mut e = edge();
        for (streak, points) in [
            (1, 0),
            (2, 0),
            (3, 2),
            (4, 2),
            (5, 4),
            (7, 6),
            (9, 8),
            (11, 10),
            (20, 10),
        ] {
            e.streak = streak;
            assert_eq!(s.adjust(p.tactics, p.four_wide, None, &e).ren, points);
        }
        e.streak = 3;
        e.b2b = true;
        let prior = Some(Previous::default());
        assert_eq!(s.adjust(p.tactics, p.four_wide, prior, &e).gain(), -3);
        assert_eq!(s.adjust(p.tactics, p.four_wide, None, &e).gain(), 2);
        e.pc = true;
        assert_eq!(s.adjust(p.tactics, p.four_wide, prior, &e).gain(), 0);
        e.pc = false;
        e.lines = 0;
        e.streak = 0;
        e.before_streak = 1;
        assert_eq!(s.adjust(p.tactics, p.four_wide, prior, &e).gain(), -7);
        p.tactics.combo = Mode::Off;
        assert_eq!(s.adjust(p.tactics, p.four_wide, prior, &e).gain(), 0);
    }
    #[test]
    fn only_a_following_clear_can_collect_a_bridge_or_counter() {
        let mut p = Policy::new(Rules::TetrioS2);
        let s = Strategy {
            bridge: 29,
            counter: 20,
            ..Default::default()
        };
        let setup = Edge {
            spin: Spin::Mini,
            b2b: true,
            ..edge()
        };
        let tsd = Edge {
            streak: 2,
            lines: 2,
            piece: T,
            spin: Spin::Full,
            b2b: true,
            ..edge()
        };
        assert_eq!(s.adjust(p.tactics, p.four_wide, None, &setup).gain(), 0);
        assert_eq!(
            s.adjust(p.tactics, p.four_wide, Some(setup.history()), &tsd)
                .gain(),
            29
        );
        let mut rise = Edge {
            lines: 0,
            rise: 2,
            streak: 0,
            ..edge()
        };
        let quad = Edge { lines: 4, ..edge() };
        assert_eq!(
            s.adjust(p.tactics, p.four_wide, Some(rise.history()), &quad)
                .gain(),
            20
        );
        rise.virtual_rise = 15;
        assert_eq!(
            s.adjust(p.tactics, p.four_wide, Some(rise.history()), &quad)
                .gain(),
            0
        );
        p.tactics.tspin = Mode::Off;
        assert_eq!(
            s.adjust(p.tactics, p.four_wide, Some(setup.history()), &tsd)
                .gain(),
            0
        );
    }
    #[test]
    fn wide_donation_requires_connected_walls_after_the_double() {
        let mut p = Policy::new(Rules::Jstris);
        p.tactics.four_wide = Mode::Auto;
        let s = Strategy {
            wide_donation: 25,
            early_fire: -20,
            ..Default::default()
        };
        let mut e = edge();
        assert_eq!(s.adjust(p.tactics, p.four_wide, None, &e).gain(), -20);
        e.pending = 1;
        assert_eq!(s.adjust(p.tactics, p.four_wide, None, &e).gain(), 0);
        e.piece = T;
        e.spin = Spin::Full;
        e.lines = 2;
        e.after = &Board([3, 3, 3, 1, 1, 1, 0, 3, 3, 3]);
        assert_eq!(s.adjust(p.tactics, p.four_wide, None, &e).gain(), 25);
        e.after = e.before;
        assert_eq!(s.adjust(p.tactics, p.four_wide, None, &e).gain(), 0);
    }
    #[test]
    fn slot_projection_changes_only_frontier_features() {
        let p = Policy::new(Rules::TetrioS1);
        let mut s = Strategy {
            slot_limit: 2,
            slot_lines: 12,
            ..Default::default()
        };
        let mut e = edge();
        let a = s.adjust(p.tactics, p.four_wide, None, &e);
        assert_eq!((a.gain(), a.terrain(), a.fills), (0, 24, 1));
        s.projected_surface = true;
        assert_ne!(s.adjust(p.tactics, p.four_wide, None, &e).surface, 0);
        e.held = None;
        assert_eq!(s.adjust(p.tactics, p.four_wide, None, &e).terrain(), 0);
    }
}
