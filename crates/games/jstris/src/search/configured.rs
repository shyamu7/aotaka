//! The native policy is an alternative ranking/retention policy for the
//! existing beam. It deliberately never enters a legacy Style's early-return
//! path. Experts submit candidates; only complete layers can publish a move.
use super::*;
use crate::{
    Input, Observation, View,
    configured::{FAMILIES, Progress},
};
use aotaka_engine::turn::{Source, WorkBudget, widths};
use aotaka_engine::{
    policy::{Mode, Policy, Tactic},
    resources::{self, Hint},
    scoring::{Delta, Step as ScoreStep},
};
use serde_json::{Value, json};
use std::time::Instant;

use aotaka_engine::decision::conditioning::{Basis, Condition, Placement, Public};

fn condition(policy: &Policy, obs: &Observation) -> Condition {
    let enemy = obs
        .opponent
        .as_ref()
        .filter(|_| policy.binding().opponent)
        .map(|e| Public {
            board: &e.board,
            pending: u64::from(e.due()) + e.delayed.iter().map(|&(n, _)| u64::from(n)).sum::<u64>(),
            b2b: u32::from(e.chain.b2b),
            combo: e.chain.streak.saturating_sub(1),
            held: e.held,
            queue: &e.queue,
        });
    Condition::new(&policy.decision, enemy)
}

fn effort(cells: &[(u8, u8); 4], hold: bool) -> u32 {
    // Shared by root, path-free frontier and DAG expansions.
    let centre = cells.iter().map(|c| u32::from(c.0)).sum::<u32>() / 4;
    centre.abs_diff(4) + u32::from(hold)
}

mod decision;
mod exploration;
pub(crate) use exploration::Explorer;
mod campaign;
mod plan;
pub(crate) use campaign::Continuation;
mod strategy;
mod wide;
use aotaka_engine::strategy::{Adjustment, Comparison, Edge as TacticalEdge, PcOrder, Previous};
use wide::Channel;

const PC: u8 = 1;
const OPEN: u8 = 2;
const WIDE: u8 = 4;
const TSPIN: u8 = 8;
const COMBO: u8 = 16;
const DIG: u8 = 32;
const LANES: [(u8, Tactic, &str); 6] = [
    (PC, Tactic::Pc, "pc"),
    (OPEN, Tactic::Opening, "opening"),
    (WIDE, Tactic::FourWide, "four_wide"),
    (TSPIN, Tactic::Tspin, "tspin"),
    (COMBO, Tactic::Combo, "combo"),
    (DIG, Tactic::Dig, "dig"),
];
fn labels(bits: u8) -> Vec<&'static str> {
    LANES
        .iter()
        .filter_map(|&(bit, _, name)| (bits & bit != 0).then_some(name))
        .collect()
}

pub(crate) struct Choice {
    pub campaign: Option<Continuation>,
    pub expansions: u64,
    pub tracker: Option<aotaka_engine::decision::Tracker>,
    pub pc_tail: Option<aotaka_engine::strategy::Carry>,
    // TBP returns a geometric target. Its decoder rebuilds the original
    // shortest witness even when the executed input is easier to perform.
    pub canonical: Option<String>,
    pub input: Input,
    pub trace: Value,
    pub depth: usize,
    pub source: Source,
    pub expired: bool,
    pub family: Option<&'static str>,
    pub wide: Option<u8>,
}

struct Turn<'a> {
    condition: Condition,
    policy: &'a Policy,
    weights: &'a Weights,
    progress: &'a Progress,
    me: &'a View,
    end: Option<Instant>,
    pc: bool,
    wide: bool,
    open: bool,
    force: u8,
    prefer: u8,
    meter: bool,
    pressure: i32,
    incoming: u8,
    enemy: Option<(&'a Board, u32)>,
    scoring: bool,
    strategic: bool,
    resumed: Option<&'a Continuation>,
}

fn after_queue(v: &View, queue: &[Piece]) -> aotaka_core::supply::Bag {
    let mut bag = v.bag;
    for &p in &queue[v.queue.len()..] {
        bag.reveal(p);
    }
    bag
}

impl<'a> Turn<'a> {
    fn danger(&self) -> u32 {
        let o = self.policy.strategy.campaign;
        if o.enabled { u32::from(o.danger) } else { 15 }
    }

    fn wide_at(&self, ply: usize) -> bool {
        self.wide
            && (!self.policy.strategy.campaign.enabled
                || self.policy.four_wide.allow_midgame
                || self.progress.locks + ply < 10 && !self.progress.continuation)
    }

    // Use the same authorization at a simulated lock as at a fresh root.
    // Continuation takes precedence over the ten-lock opening boundary.
    fn pc_at(&self, parent: &Branch, ply: usize) -> bool {
        if !self.policy.strategy.campaign.enabled || ply == 0 {
            return self.pc;
        }
        self.policy.tactics.pc.enabled()
            && if parent.state.board == Board::default() && parent.rise == 0 {
                self.policy.pc.allow_continuation
            } else if self.progress.locks + ply >= 10 {
                self.policy.pc.allow_midgame
            } else {
                self.pc
            }
    }

    fn pc_horizon(&self, depth: usize) -> usize {
        if self.policy.strategy.campaign.enabled
            && !self.policy.pc.allow_midgame
            && !self.progress.continuation
        {
            depth.min(10usize.saturating_sub(self.progress.locks))
        } else {
            depth
        }
    }

    fn allow_dpc(&self) -> bool {
        self.policy.tactics.opening.enabled()
            && self
                .policy
                .opening
                .allowed
                .as_ref()
                .is_none_or(|names| names.iter().any(|s| s == "cc-dpc"))
    }

    fn extra_resources(&self) -> bool {
        self.end.is_none() && self.policy.search.max_expansions == 0
    }

    fn expired(&self) -> bool {
        self.end.is_some_and(|t| Instant::now() >= t)
    }

    fn response(&self, sent: i32, danger: i32) -> i32 {
        let alert = i32::from(self.incoming);
        self.pressure * sent * 3 - if danger + alert > 18 { alert * 10 } else { 0 }
    }

    fn observe_enemy(&mut self, obs: &'a Observation) {
        if let Some(enemy) = obs
            .opponent
            .as_ref()
            .filter(|_| self.policy.opponent.enabled)
        {
            let pending = enemy.due()
                + enemy
                    .delayed
                    .iter()
                    .map(|&(n, _)| u32::from(n))
                    .sum::<u32>();
            self.enemy = Some((&enemy.board, pending));
            let h = heights(&enemy.board);
            self.pressure =
                (*h[3..7].iter().max().unwrap() + enemy.due().min(40) as i32 - 9).clamp(0, 10);
            if obs.opponent_offset_ms.is_some() && !self.expired() {
                let schedule =
                    threat::Schedule::new(self.me.cadence, enemy.cadence, obs.opponent_offset_ms);
                let alert = threat::scan(enemy, true, self.end);
                if let Some((_, n)) = schedule.actionable(Some(alert)) {
                    self.incoming = n;
                }
            }
        }
    }

    fn opening(&self, roots: &[Root]) -> Option<(&'static str, Vec<usize>)> {
        if !self.open || self.expired() || self.incoming > 0 {
            return None;
        }
        let v = self.me;
        let allowed = self.policy.opening.allowed.as_deref();
        let plan = &self.policy.strategy;
        let depth = if self.end.is_none() {
            plan.book_depth
        } else {
            0
        };
        let hints = if plan.book_mirror && self.extra_resources() {
            resources::checked_opening_hints(
                &v.board,
                v.held,
                &v.queue,
                v.bag,
                allowed,
                &plan.exclude,
                depth,
                |board, h| {
                    (!h.pc || self.pc)
                        && moves::can_spawn(board, h.piece)
                        && v.rotations
                            .generate(board, h.piece)
                            .iter()
                            .any(|m| m.cells == h.cells)
                },
            )
        } else {
            resources::ranked_opening_hints(
                &v.board,
                v.held,
                &v.queue,
                v.bag,
                allowed,
                &plan.exclude,
                depth,
            )
        };
        let try_family = |name: &str| {
            if self.expired() || self.progress.family.is_some_and(|old| old != name) {
                return None;
            }
            if let Some(family) = resources::FAMILIES.iter().copied().find(|&id| id == name) {
                if self.progress.continuation != (name == "cc-dpc") {
                    return None;
                }
                // The book specifies geometry. The judge can distinguish
                // several spin outcomes on those exact same four cells.
                let matches = if depth > 0 {
                    hints
                        .iter()
                        .filter(|h| h.source == family && (!h.pc || self.pc))
                        .find_map(|h| {
                            let matched =
                                Root::family_moves(roots, std::slice::from_ref(h), family, self.pc);
                            (!matched.is_empty()).then_some(matched)
                        })
                        .unwrap_or_default()
                } else {
                    Root::family_moves(roots, &hints, family, self.pc)
                };
                return (!matches.is_empty()).then_some((family, matches));
            }
            let family = FAMILIES.iter().copied().find(|&x| x == name)?;
            // Occupancy-only templates do not need a T-spin solver.
            if !self.policy.tactics.tspin.enabled() && !matches!(family, "pco" | "pco_i" | "mko") {
                return None;
            }
            if matches!(family, "tpc" | "dpc" | "pco" | "pco_i") && !self.pc {
                return None;
            }
            if matches!(family, "tpc" | "dpc") && !self.progress.continuation {
                return None;
            }
            if self.progress.continuation && !matches!(family, "tpc" | "dpc") {
                return None;
            }
            let action = if family == "book_tsd" {
                book::lookup(v)?
            } else {
                let style = if matches!(family, "honey" | "honey_tuck" | "stray") {
                    live::Style::Tdpc
                } else {
                    live::Style::Spin
                };
                setups::choose_family(v, style, self.end, Some(family))?
                    .1
                    .action
            };
            roots
                .iter()
                .position(|r| r.input.command() == action)
                .map(|i| (family, vec![i]))
        };
        match &self.policy.opening.allowed {
            Some(list) => list.iter().find_map(|s| try_family(s)),
            None if depth > 0 => hints
                .iter()
                .map(|h| h.source)
                .chain(FAMILIES.iter().copied())
                .find_map(try_family),
            None => resources::FAMILIES
                .iter()
                .chain(FAMILIES)
                .find_map(|s| try_family(s)),
        }
    }

    fn deferred(&self, ply: usize) -> u32 {
        let now = self.me.cadence.elapsed(ply);
        self.me
            .delayed
            .iter()
            .filter(|(_, t)| *t > now)
            .map(|&(n, _)| u32::from(n))
            .sum()
    }
}

// A route records evidence on this branch only. A different continuation of
// the same first move must not contribute its combo or PC to this score.
#[derive(Clone, Copy)]
struct Branch {
    basis: Basis,
    leg: Option<plan::Leg>,
    stats: campaign::Stats,
    state: State,
    first: usize,
    reward: i32,
    // Second and third locks of this one continuation, irrespective of combo.
    future: decision::Future,
    // Net rows on the consecutive clear prefix beginning at this root.
    spike: u32,
    value: i32,
    delta: Delta,
    history: Option<Previous>,
    adjustment: Adjustment,
    safety: u8,
    garbage: u64,
    rise: u8,
    pc_path: bool,
    spin_path: bool,
    proof: u8,
    channel: Channel,
    // Keep the last verified clear even if a later move exits the well.
    well_proof: Channel,
}

#[derive(Default)]
struct Proposals {
    pc_tail: Option<aotaka_engine::strategy::Carry>,
    reused: bool,
    opening: Option<(&'static str, Vec<usize>)>,
    pc: Vec<pc::Step>,
    pcf: Option<(usize, Hint)>,
    reset: Option<resources::Reset>,
    four: Option<resources::FourLine>,
    pc_chain_used: bool,
    pc_parallel: bool,
    mirror_used: bool,
    comparison: Option<Comparison>,
    donation: Vec<pc::Step>,
    double: Option<String>,
}

impl Proposals {
    fn collect(
        ctx: &Turn<'_>,
        queue: &[Piece],
        horizon: usize,
        nodes: &mut usize,
        roots: &[Root],
        task: Option<resources::PcTask>,
    ) -> Self {
        let mut p = Self {
            pc_parallel: task.is_some(),
            ..Default::default()
        };
        let me = ctx.me;
        // With a hard parent limit, only the admitted beam supplies
        // evidence. Do not hide PC or donation recursion outside its quota.
        let limited = ctx.policy.strategy.campaign.enabled && ctx.policy.search.max_expansions != 0;
        let horizon = ctx.pc_horizon(horizon);
        if ctx.pc && !ctx.expired() && !limited && horizon != 0 {
            let chain = ctx.policy.strategy.pc_chain
                && ctx.policy.pc.allow_continuation
                && ctx.extra_resources();
            let clear_from = (0..horizon)
                .find(|&i| me.due() + ctx.deferred(0) > ctx.deferred(i))
                .unwrap_or(usize::MAX);
            let limit = pc::Limits {
                rotations: me.rotations,
                deadline: ctx.end,
                ceiling: 6,
                clear_from,
            };
            if ctx.end.is_none()
                && ctx.incoming == 0
                && clear_from == usize::MAX
                && let Some(route) = if ctx.policy.strategy.pc_reuse
                    && let Some(cached) = ctx.progress.pc_tail.as_ref().and_then(|tail| {
                        tail.resume(
                            ctx.progress.locks as u64,
                            &me.board,
                            me.held,
                            queue,
                            horizon,
                        )
                    }) {
                    p.reused = true;
                    Some(cached)
                } else if ctx.policy.strategy.pc_order == PcOrder::First && !chain {
                    resources::pc_route(&me.board, me.held, queue, horizon)
                } else {
                    p.pc_chain_used = chain;
                    let (route, stats, plans) = strategy::compare(
                        me,
                        queue,
                        horizon,
                        &ctx.policy.strategy,
                        chain,
                        ctx.allow_dpc(),
                        task,
                    );
                    p.four = plans.into_iter().find(|plan| {
                        ctx.pc_horizon(plan.locks) == plan.locks
                            && roots.iter().any(|r| r.matches(&plan.first))
                    });
                    p.comparison = Some(stats);
                    route
                }
                && let Some(first) = route.first()
                && let Some(i) = roots.iter().position(|r| r.matches(&first.hint))
            {
                if ctx.policy.strategy.pc_reuse {
                    p.pc_tail = aotaka_engine::strategy::Carry::after(
                        ctx.progress.locks as u64,
                        queue,
                        &route,
                    );
                }
                p.reset = first.reset;
                p.pcf = Some((i, first.hint));
                p.pc.extend(route.iter().map(|s| (s.board, s.held, s.cursor)));
            }
            // The same beam verifies both sources one lock at a time. Only
            // run the local solver for positions not covered by PCF.
            if p.pc.is_empty() {
                pc::with_route(
                    &me.board,
                    queue,
                    me.held,
                    horizon,
                    nodes,
                    Some(limit),
                    &mut p.pc,
                );
            }
        }
        p.mirror_used = ctx.open
            && ctx.incoming == 0
            && ctx.extra_resources()
            && ctx.policy.strategy.book_mirror;
        p.opening = ctx.opening(roots);
        if !limited && ctx.policy.tactics.tspin.enabled() && !ctx.expired() && ctx.incoming == 0 {
            p.double = spin::donation(me, ctx.end, &mut p.donation, me.rotations).map(|d| d.action);
        }
        p
    }
}

// Garbage coordinates are relative to the observable surface. Remove only
// rows which actually cleared. Predicted rises have unknown holes and cannot
// be mined, used as a spin slot, or contribute a perfect clear.
pub(crate) fn remaining_garbage(mut marked: u64, mut cleared: u64) -> u64 {
    while cleared != 0 {
        let row = 63 - cleared.leading_zeros();
        let bit = 1u64 << row;
        marked = (marked & (bit - 1)) | ((marked >> (row + 1)) << row);
        cleared ^= bit;
    }
    marked
}

struct Edge<'a> {
    parent: u8,
    hold: bool,
    result: &'a simulation::Outcome,
    piece: Piece,
    cells: &'a [(u8, u8); 4],
    spin: Spin,
    first: usize,
}

struct Layer<'a> {
    ctx: &'a Turn<'a>,
    proposals: &'a Proposals,
    ply: usize,
    deferred: u32,
    queue: &'a [Piece],
}

impl Layer<'_> {
    fn expand(
        &self,
        parents: &[Branch],
        actions: &mut Vec<Root>,
        rows: &mut Vec<Branch>,
        nodes: &mut usize,
    ) -> bool {
        for (index, parent) in parents.iter().enumerate() {
            // Configured widths are capped at 256; retain stable layer indices.
            let index = u8::try_from(index).expect("validated beam width");
            // One bounded ordinary root pass is the minimum safe work. A
            // blind hard drop can block the next spawn even when a save exists.
            if self.ply != 0 && self.ctx.expired() {
                return false;
            }
            let before = parent.state;
            let Some(board) = raised_surface(&before.board, u32::from(parent.rise)) else {
                continue;
            };
            let odds = if self.ply > 0
                && self.ctx.pc_at(parent, self.ply)
                && self.ctx.policy.strategy.pc_odds != 0
                && self.ctx.end.is_none()
                && parent.rise == 0
                && before.pending == 0
                && self.ctx.incoming == 0
                && self.queue.len() == self.ctx.me.queue.len()
            {
                aotaka_engine::odds::next(
                    &before.board,
                    before.held,
                    &self.queue[before.cursor..],
                    self.ctx.me.bag,
                    4,
                )
            } else {
                vec![]
            };
            for (hold, state, piece, _) in choices(before, self.queue) {
                if self.ply == 0 {
                    for mv in self.ctx.me.rotations.generate(&board, piece) {
                        *nodes += 1;
                        let result = simulation::lock(state, &mv.cells, mv.spin, self.deferred, 0);
                        let edge = Edge {
                            parent: index,
                            hold,
                            result: &result,
                            piece,
                            cells: &mv.cells,
                            spin: mv.spin,
                            first: actions.len(),
                        };
                        if let Some(b) = self.child(*parent, edge) {
                            actions.push(Root {
                                slots: 0,
                                lock: ScoredLock::new(piece, mv.spin, &result),
                                delta: Delta::default(),
                                cells: mv.cells,
                                input: Input {
                                    hold,
                                    path: mv.path,
                                },
                            });
                            rows.push(b);
                        }
                    }
                } else {
                    self.ctx
                        .me
                        .rotations
                        .for_each_lock(&board, piece, |cells, spin| {
                            *nodes += 1;
                            let cells = cells.map(|(x, y)| (x, y - parent.rise));
                            let result =
                                simulation::lock(state, &cells, spin, self.deferred, parent.rise);
                            let edge = Edge {
                                parent: index,
                                hold,
                                result: &result,
                                piece,
                                cells: &cells,
                                spin,
                                first: parent.first,
                            };
                            if let Some(mut b) = self.child(*parent, edge) {
                                b.adjustment.pc_odds = aotaka_engine::odds::value(
                                    &odds,
                                    hold,
                                    piece,
                                    cells,
                                    self.ctx.policy.strategy.pc_odds,
                                );
                                b.value += b.adjustment.pc_odds;
                                rows.push(b);
                            }
                        });
                }
            }
        }
        true
    }

    fn child(&self, parent: Branch, edge: Edge<'_>) -> Option<Branch> {
        let Edge {
            parent: index,
            hold,
            result,
            piece,
            cells,
            spin,
            first,
        } = edge;
        let t = self.ctx;
        let w = t.weights;
        let policy = t.policy.tactics;
        let after = result.after;
        let risen = u32::from(parent.rise) + result.rise;
        if blocked_at_height(&after, risen, self.queue.get(after.cursor).copied()) {
            return None;
        }
        let rise = risen as u8;
        let h = heights(&after.board);
        let danger = *h[3..7].iter().max().unwrap()
            + rise as i32
            + after.pending.saturating_sub(self.deferred).min(40) as i32;
        let safety = parent.safety.max(if danger >= 18 {
            2
        } else if danger >= 15 {
            1
        } else {
            0
        });
        let dug = (parent.garbage & result.rows).count_ones();
        let garbage = remaining_garbage(parent.garbage, result.rows);
        let step = (after.board, after.held, after.cursor);
        let pc = t.pc_at(&parent, self.ply);
        let wide = t.wide_at(self.ply);
        let pc_path =
            pc && parent.pc_path && rise == 0 && self.proposals.pc.get(self.ply) == Some(&step);
        let spin_path =
            parent.spin_path && rise == 0 && self.proposals.donation.get(self.ply) == Some(&step);
        let lines = result.rows.count_ones();
        let channel = if wide && rise == 0 && (self.ply == 0 || parent.channel.left.is_some()) {
            parent
                .channel
                .advance(t, &parent.state, &after, cells, lines)
        } else {
            Channel::default()
        };
        let mut proof = parent.proof;
        let raw = i32::from(result.attack.total());
        let sent = raw - result.cancelled as i32;
        // Real production and cancellations remain valuable with all
        // specialists disabled. Dedicated bonuses never alter rule scoring.
        let mut gain = raw * 140 + 40 * result.cancelled as i32 - 50 * result.rise as i32;
        gain += t.response(sent, danger);
        if lines == 4 && !result.attack.pc {
            gain += w.quad - 4 * 140;
        }
        let exclusive = pc && result.attack.pc && t.policy.strategy.pc_exclusive;
        if result.attack.chain > 0 && !exclusive {
            gain += w.b2b;
        }
        if policy.dig.enabled() && dug > 0 {
            gain += dug as i32 * w.dig_credit;
            proof |= DIG;
        }
        if pc && result.attack.pc {
            gain += w.pc_timing * (6 - self.ply as i32);
            proof |= PC;
        }
        if policy.combo.enabled() && after.chain.streak >= 2 {
            if !exclusive {
                gain += w.combo / 2;
            }
            proof |= COMBO;
        }
        if policy.tspin.enabled() && piece == Piece::T && spin == Spin::Full && lines > 0 {
            if !exclusive {
                gain += w.double_spin / 3;
            }
            proof |= TSPIN;
        }
        if channel.clears > 0 {
            if !exclusive {
                gain += w.combo;
            }
            proof |= WIDE;
        }
        // The root is scored once after the ordinary reserve has been made.
        // Future-layer enumeration has no input path, so never invent its cost.
        let delta = if self.ply != 0 && t.scoring {
            ScoredLock::new(piece, spin, result).evaluate(
                t,
                &parent,
                &after,
                self.queue,
                proof & OPEN != 0,
                0,
            )
        } else {
            Delta::default()
        };
        let (history, adjustment) = if t.strategic {
            let event = TacticalEdge {
                before: &parent.state.board,
                after: &after.board,
                held: after.held,
                remaining: &self.queue[after.cursor..],
                bag: after_queue(t.me, self.queue),
                piece,
                spin,
                lines,
                cells,
                pc: result.attack.pc,
                streak: after.chain.streak,
                before_streak: parent.state.chain.streak,
                b2b: after.chain.b2b,
                pending: u64::from(parent.state.pending),
                rise: u64::from(result.rise),
                virtual_rise: risen,
            };
            let mut active = policy;
            if !pc {
                active.pc = Mode::Off;
            }
            if !wide || (t.policy.strategy.campaign.enabled && !wide::safe(t, &after)) {
                active.four_wide = Mode::Off;
            }
            (
                Some(event.history()),
                t.policy
                    .strategy
                    .adjust(active, t.policy.four_wide, parent.history, &event),
            )
        } else {
            (None, Adjustment::default())
        };
        gain += delta.gain() + adjustment.gain();
        let reward = parent.reward + gain * (100 - w.discount * self.ply as i32) / 100;
        let slots = Slots::new(Some(t.me.rotations), false, &after, self.queue);
        let terrain = terrain_for(
            &after,
            slots,
            w,
            rise as i32,
            policy.tspin.enabled(),
            policy.combo.enabled(),
        );
        let mut basis = Basis::default();
        let mut value =
            reward + terrain + channel.progress * 6 + delta.terrain() + adjustment.terrain();
        if t.condition.active {
            let edge = t.condition.edge(Placement {
                board: &after.board,
                held: after.held,
                remaining: &self.queue[after.cursor..],
                piece,
                spin,
                pc: result.attack.pc,
                b2b_before: parent.state.chain.b2b,
                b2b_after: after.chain.b2b,
                lines: lines as u8,
                raw: raw as u64,
                sent: sent as u64,
                effort: effort(cells, hold),
                terrain: i64::from(terrain),
            });
            basis = parent
                .basis
                .extend(edge, 100 - w.discount * self.ply as i32);
            value += t.condition.score(basis);
        }
        let mut child = Branch {
            basis,
            stats: parent.stats,
            leg: Some(plan::Leg {
                plan: Default::default(),
                parent: index,
                hold,
                cells: *cells,
                spin,
            }),
            state: after,
            first,
            reward,
            future: if t.policy.decision.adaptive && (1..=2).contains(&self.ply) {
                parent.future.add(result)
            } else {
                parent.future
            },
            spike: parent.spike
                + if lines > 0 && parent.state.chain.streak as usize >= self.ply {
                    sent as u32
                } else {
                    0
                },
            value,
            delta,
            history,
            adjustment,
            safety,
            garbage,
            rise,
            pc_path,
            spin_path,
            proof,
            channel,
            well_proof: if channel.clears > 0 {
                channel
            } else {
                parent.well_proof
            },
        };
        // The first lock needs the completed ordinary reserve and book/PC
        // proposals. Annotate it once, in the root scoring loop below.
        if self.ply > 0 && t.policy.strategy.campaign.enabled {
            child.annotate(
                t,
                &parent,
                ScoredLock::new(piece, spin, result),
                self.queue,
                self.ply,
            );
        }
        Some(child)
    }
}

// A single slot may protect a proof in progress but cannot promote it at
// publication. In particular, a well or donated T alone isn't a scored spin.
impl Branch {
    fn guide(self) -> u8 {
        self.proof
            | (u8::from(self.pc_path) * PC)
            | (u8::from(self.spin_path) * TSPIN)
            | (u8::from(self.channel.left.is_some()) * WIDE)
    }
    fn ordinary(self) -> (u8, Reverse<i32>, usize) {
        (self.safety, Reverse(self.value), self.first)
    }
    fn rank(self, t: &Turn<'_>) -> (u8, bool, Reverse<i32>, bool, usize) {
        (
            self.safety,
            self.proof & t.force == 0,
            Reverse(self.value),
            self.proof & t.prefer == 0,
            self.first,
        )
    }
}

// Retain the lock facts until we know whether this root matches an opening.
// Later layers have that evidence when they score each child.
#[derive(Clone, Copy)]
struct ScoredLock {
    piece: Piece,
    spin: Spin,
    lines: u32,
    pc: bool,
    raw: u8,
    cancelled: u32,
    rise: u32,
}

impl ScoredLock {
    fn new(piece: Piece, spin: Spin, result: &simulation::Outcome) -> Self {
        Self {
            piece,
            spin,
            lines: result.rows.count_ones(),
            pc: result.attack.pc,
            raw: result.attack.total(),
            cancelled: result.cancelled,
            rise: result.rise,
        }
    }

    fn sent(self) -> u32 {
        u32::from(self.raw) - self.cancelled
    }

    fn evaluate(
        self,
        t: &Turn<'_>,
        parent: &Branch,
        after: &State,
        queue: &[Piece],
        opening: bool,
        time: u32,
    ) -> Delta {
        t.policy
            .scoring
            .evaluate(&self.step(t, parent, after, queue, opening, time))
    }

    fn step<'a>(
        self,
        t: &'a Turn<'_>,
        parent: &'a Branch,
        after: &'a State,
        queue: &[Piece],
        opening: bool,
        time: u32,
    ) -> ScoreStep<'a> {
        let before = &parent.state;
        let visible = &queue[before.cursor..];
        let has_i = [false, true].into_iter().any(|hold| {
            preview::draw(visible, before.held, hold).is_some_and(|d| d.piece == Piece::I)
        });
        ScoreStep {
            before: &before.board,
            after: &after.board,
            incoming: before.pending,
            rise_before: u32::from(parent.rise),
            rise_after: u32::from(parent.rise) + self.rise,
            has_i,
            placed: self.piece,
            lines: self.lines,
            full_spin: self.spin == Spin::Full,
            pc: self.pc,
            opening,
            sent: self.sent(),
            cancelled: self.cancelled,
            enemy: t.enemy,
            time,
        }
    }
}

#[derive(Clone)]
struct Root {
    slots: u32,
    lock: ScoredLock,
    delta: Delta,
    cells: [(u8, u8); 4],
    input: Input,
}

impl Root {
    // Count real inputs in the shortest witness, before any ergonomic
    // refinement. A direct P command is a selector, not an extra press.
    fn input_count(&self) -> u32 {
        self.input.path.len() as u32 + u32::from(self.input.hold)
    }

    fn family_moves(roots: &[Self], hints: &[Hint], family: &str, pc: bool) -> Vec<usize> {
        let candidates: Vec<_> = hints
            .iter()
            .filter(|h| h.source == family && (!h.pc || pc))
            .collect();
        if candidates.is_empty() {
            return vec![];
        }
        roots
            .iter()
            .enumerate()
            .filter_map(|(i, root)| candidates.iter().any(|h| root.matches(h)).then_some(i))
            .collect()
    }

    // Reuse a locally generated and judged input. Fumen and pcf coordinates
    // alone do not establish reachable movement under Jstris rotations.
    fn matches(&self, hint: &Hint) -> bool {
        self.lock.piece == hint.piece
            && self.input.hold == hint.hold
            && self.cells == hint.cells
            && self.lock.rise == 0
    }
}

type RootStats = (u32, Option<(i64, i64)>);

struct Published {
    route: Vec<plan::Leg>,
    alternatives: Vec<campaign::Alternative>,
    available: u32,
    training: Option<Vec<RootStats>>,
    decision: Option<Value>,
    changed: bool,
    explored: bool,
    width: usize,
    attempted: u8,
    retained: u8,
    depth: usize,
    ordinary: Branch,
    selected: Branch,
    compared: usize,
    evidence: u8,
}

fn retain(
    children: &[Branch],
    survivors: &mut Vec<Branch>,
    width: usize,
    t: &Turn<'_>,
    chosen: Option<Branch>,
) {
    // Keep the ordinary best. Force and prefer receive the first remaining
    // slots, then other evidence, then fill the unused slots by beam rank.
    let mut reserved = Vec::with_capacity(7);
    let Some(best) = children.iter().min_by_key(|b| b.ordinary()) else {
        return;
    };
    reserved.push(*best);
    // Protect the re-ranked line without evicting the ordinary reserve.
    if let Some(candidate) = chosen
        && candidate.first != best.first
        && width > 1
    {
        reserved.push(candidate);
    }
    let key = |b: &Branch| {
        (
            b.state,
            b.rise,
            b.first,
            b.guide(),
            b.channel.left,
            b.campaign_key(),
        )
    };
    for priority in [t.force, t.prefer, !(t.force | t.prefer)] {
        if priority == !(t.force | t.prefer) && t.policy.strategy.campaign.enabled {
            for candidate in campaign::specialists(t, children, None) {
                if reserved.len() >= width {
                    break;
                }
                if !reserved.iter().any(|r| key(r) == key(candidate)) {
                    reserved.push(*candidate);
                }
            }
        }
        for (bit, _, _) in LANES {
            if priority & bit == 0 || reserved.len() == width {
                continue;
            }
            if let Some(candidate) =
                children
                    .iter()
                    .filter(|b| b.guide() & bit != 0)
                    .min_by_key(|b| {
                        (
                            b.safety,
                            b.proof & bit == 0,
                            Reverse(if bit == WIDE { b.channel.progress } else { 0 }),
                            b.ordinary(),
                        )
                    })
            {
                if !reserved.iter().any(|r| key(r) == key(candidate)) {
                    reserved.push(*candidate);
                }
            }
        }
    }
    beam::select_distinct(
        children,
        survivors,
        width,
        |b| b.ordinary(),
        |b| Some(key(b)),
    );
    for (at, r) in reserved.iter().enumerate() {
        if let Some(i) = survivors.iter().position(|b| key(b) == key(r)) {
            survivors.remove(i);
        }
        survivors.insert(at, *r);
    }
    survivors.truncate(width);
}

pub(crate) fn choose(
    policy: &Policy,
    weights: &Weights,
    progress: &Progress,
    obs: &Observation,
    garbage: u64,
    meter: bool,
    explorer: &mut Explorer,
) -> Result<Choice, String> {
    let t = policy.tactics;
    let me = &obs.me;
    let resume = progress
        .campaign
        .as_ref()
        .map(|c| c.check(me, garbage, meter));
    let resumed = resume.and_then(Result::ok);
    let mut reset;
    let progress = if policy.strategy.campaign.enabled && resume.is_some_and(|r| r.is_err()) {
        reset = progress.clone();
        reset.wide = None;
        reset.family = None;
        reset.pc_tail = None;
        &reset
    } else {
        progress
    };
    let start = (policy.search.budget_us != 0).then(Instant::now);
    let end = start
        .map(|s| policy.search.deadline(s))
        .transpose()?
        .flatten();
    if !moves::can_spawn(&me.board, me.queue[0]) {
        return Err("当前块不能出生".into());
    }
    let mode_mask = |mode| {
        LANES.iter().fold(0, |m, &(bit, k, _)| {
            m | if t.get(k) == mode { bit } else { 0 }
        })
    };
    // An unlabelled resync cannot distinguish a new game from a midgame
    // snapshot. Respect both permissions until the lock count proves phase.
    let (phase, pc_allowed) = if progress.continuation {
        ("continuation", policy.pc.allow_continuation)
    } else if progress.locks >= 10 {
        ("midgame", policy.pc.allow_midgame)
    } else if progress.phase_known {
        ("opening", policy.pc.allow_opening)
    } else {
        (
            "unknown",
            policy.pc.allow_opening
                && policy.pc.allow_midgame
                && (progress.locks > 0
                    || me.board != Board::default()
                    || policy.pc.allow_continuation),
        )
    };
    let mut ctx = Turn {
        condition: condition(policy, obs),
        policy,
        weights,
        progress,
        me,
        end,
        meter,
        pc: t.pc.enabled() && pc_allowed,
        wide: t.four_wide.enabled()
            && t.combo.enabled()
            && (phase == "opening"
                || (!policy.strategy.campaign.enabled && progress.wide.is_some())
                || policy.four_wide.allow_midgame),
        open: t.opening.enabled()
            && (progress.opening || progress.continuation)
            && me.packets.is_empty()
            && me.delayed.is_empty(),
        force: mode_mask(Mode::Force),
        prefer: mode_mask(Mode::Prefer),
        pressure: 0,
        incoming: 0,
        enemy: None,
        scoring: policy.scoring.enabled(),
        strategic: !policy.strategy.is_default(),
        resumed,
    };
    // A checked hard drop is always available from an empty input prefix.
    // Replace it with a complete ordinary layer before discretionary work.
    let mut queue = me.queue.to_vec();
    if let Some(p) = me.bag.forced() {
        queue.push(p);
    }
    let depth = preview::horizon(&queue, me.held, policy.search.depth);
    let early = policy
        .strategy
        .pc_overlap
        .then(|| strategy::prefetch(&ctx, &queue, depth))
        .flatten();
    let exploration_workers = progress
        .pc_workers
        .saturating_sub(usize::from(early.is_some()))
        .max(1);
    let pc_overlap = early.is_some();
    let advice = policy
        .exploration
        .enabled()
        .then(|| explorer.advise(policy, weights, obs, garbage, meter, exploration_workers));
    let mut work = WorkBudget::new(policy.search.max_expansions);
    if let Some(a) = &advice
        && !work.admit(a.expansions as usize)
    {
        return Err("探索超出总预算".into());
    }
    let mut actions = Vec::new();
    let mut nodes = 0usize;
    let initial = State {
        board: me.board,
        held: me.held,
        cursor: 0,
        chain: me.chain,
        pending: me.due() + ctx.deferred(0),
    };
    let root = Branch {
        basis: Basis::default(),
        leg: None,
        stats: Default::default(),
        state: initial,
        first: 0,
        reward: 0,
        future: Default::default(),
        spike: 0,
        value: 0,
        delta: Delta::default(),
        history: None,
        adjustment: Adjustment::default(),
        safety: 0,
        garbage,
        rise: 0,
        pc_path: true,
        spin_path: true,
        proof: 0,
        channel: Channel::default(),
        well_proof: Channel::default(),
    };
    let decision = decision::observe(&ctx, obs);
    // Suppress optional plans before generating or rewarding them. Force
    // still goes through the usual legality and safety checks.
    let suppressed_wide = ctx.wide
        && ctx.force & WIDE == 0
        && decision.as_ref().is_some_and(|(_, read)| read.avoid_wide());
    let suppressed_opening = ctx.open
        && ctx.force & OPEN == 0
        && decision.as_ref().is_some_and(|(_, read)| read.avoid_book());
    ctx.wide &= !suppressed_wide;
    ctx.open &= !suppressed_opening;
    // Overlap only the public geometric search with the ordinary root.
    // The completed result is checked against the full current request.
    let mut task = if policy.strategy.pc_overlap {
        early
    } else {
        strategy::prefetch(&ctx, &queue, depth)
    };
    let mut completed: Option<Published> = None;
    let mut root_choice = None;
    let mut proposals = Proposals::default();
    let mut rows = Vec::with_capacity(policy.search.width * 64);
    let mut cached_roots = Vec::new();
    let mut immediate = Vec::new();
    let mut stopped = false;
    let mut target_count = 0;
    let mut first_legal = None;
    let mut proposed_root = None;
    let mut passes = 0usize;
    let mut first_width = 0;
    // KasugAI 15b8bae, crates/bot/src/main.rs: worker. Only a complete
    // layer can replace the last answer. All passes share one clock and quota.
    for width in widths(policy.search) {
        if passes == 0 {
            first_width = width;
        } else if ctx.expired() {
            stopped = true;
            break;
        }
        passes += 1;
        let mut visits = Vec::new();
        let mut paths = plan::Paths::default();
        let mut available = 0;
        let mut attempted = 0;
        let mut retained = 0;
        let budget = SearchBudget::fixed(width, depth);
        beam::search(root, budget, |layer, parents, next| {
            let ply = layer.ply;
            // The annotation and root move ordering do not depend on width.
            // Re-select survivors without re-expanding, recharging, or asking
            // experts again. This cache never crosses a decision boundary.
            if ply == 0 && !cached_roots.is_empty() {
                if decision.is_some() || policy.training_trace {
                    visits.resize(actions.len(), 1);
                }
                retain(&cached_roots, next, width, &ctx, root_choice);
                available = u32::from(cached_roots.iter().any(|b| b.state.chain.streak > 0));
                attempted = cached_roots.iter().fold(0, |mask, b| mask | b.guide());
                retained = next.iter().fold(0, |mask, b| mask | b.guide());
                return Step::Advance;
            }
            if ply != 0 && ctx.expired() {
                stopped = true;
                return Step::Stop;
            }
            if !work.admit(parents.len()) {
                return Step::Stop;
            }
            if ply > 0 {
                paths.retain(parents);
            }
            rows.clear();
            let data = Layer {
                ctx: &ctx,
                proposals: &proposals,
                ply,
                deferred: ctx.deferred(ply),
                queue: &queue,
            };
            if !data.expand(parents, &mut actions, &mut rows, &mut nodes) {
                stopped = true;
                return Step::Stop;
            }
            if rows.is_empty() {
                return Step::Stop;
            }
            if ply == 0 {
                // Keep the safest ordinary move even if the clock expired
                // during root enumeration.
                first_legal = rows.iter().min_by_key(|b| b.ordinary()).copied();
                if ctx.expired() {
                    stopped = true;
                    return Step::Stop;
                }
                if let Some(cmd) = advice.as_ref().and_then(|a| a.command.as_ref()) {
                    proposed_root = actions.iter().position(|a| a.input.command() == *cmd);
                }
                ctx.observe_enemy(obs);
                proposals =
                    Proposals::collect(&ctx, &queue, depth, &mut nodes, &actions, task.take());
                if ctx.expired() {
                    stopped = true;
                    return Step::Stop;
                }
                // Re-score each root with the same public opponent observation
                // and annotate it only after its ordinary competitor exists.
                for b in &mut rows {
                    let a = &mut actions[b.first];
                    let step = (b.state.board, b.state.held, b.state.cursor);
                    b.pc_path = b.rise == 0 && proposals.pc.first() == Some(&step);
                    b.spin_path = b.rise == 0
                        && (proposals.donation.first() == Some(&step)
                            || proposals
                                .double
                                .as_ref()
                                .is_some_and(|cmd| cmd == &a.input.command()));
                    if proposals
                        .opening
                        .as_ref()
                        .is_some_and(|(_, matches)| matches.contains(&b.first))
                    {
                        b.proof |= OPEN;
                    }
                    let danger = heights(&b.state.board)[3..7].iter().max().unwrap()
                        + i32::from(b.rise)
                        + b.state.pending.saturating_sub(ctx.deferred(0)).min(40) as i32;
                    if ctx.scoring {
                        let time = a.input_count();
                        b.delta = a.lock.evaluate(
                            &ctx,
                            &root,
                            &b.state,
                            &queue,
                            b.proof & OPEN != 0,
                            time,
                        );
                        a.delta = b.delta;
                    }
                    let projected = proposals
                        .four
                        .filter(|p| a.matches(&p.first))
                        .map_or(0, |p| p.prior());
                    let reward =
                        ctx.response(a.lock.sent() as i32, danger) + b.delta.gain() + projected;
                    b.reward += reward;
                    b.value += reward + b.delta.terrain();
                    if ctx.policy.strategy.campaign.enabled {
                        b.annotate(&ctx, &root, a.lock, &queue, ply);
                    } else if ctx.policy.decision.adaptive
                        && ctx.policy.tactics.tspin.enabled()
                        && b.rise == 0
                    {
                        // Preserve this root's remaining supply even after widening.
                        a.slots = aotaka_engine::slots::project(
                            &b.state.board,
                            b.state.held,
                            &queue[b.state.cursor..],
                            3,
                        )
                        .lines;
                    }
                }
            }
            if policy.strategy.campaign.enabled {
                campaign::assess(
                    &ctx,
                    &mut rows,
                    &queue,
                    ply,
                    layer.remaining == 0,
                    &mut work,
                );
            }
            let evidence = rows.iter().fold(0, |mask, b| mask | b.proof);
            let attempted_here = rows.iter().fold(0, |mask, b| mask | b.guide());
            let ordinary = *rows.iter().min_by_key(|b| b.ordinary()).unwrap();
            let baseline = *rows.iter().min_by_key(|b| b.rank(&ctx)).unwrap();
            // Match the local input and its best complete continuation.
            // Preserve safety and every tactical proof, then let the ordinary
            // decision policy inspect the proposed leader as usual.
            let leader = proposed_root
                .filter(|&i| i != baseline.first)
                .and_then(|i| {
                    rows.iter()
                        .filter(|b| b.first == i)
                        .min_by_key(|b| b.rank(&ctx))
                })
                .filter(|b| b.safety == baseline.safety && b.proof == baseline.proof)
                .copied()
                .unwrap_or(baseline);
            let (selected, mut trace) = if let Some((_, read)) = &decision {
                decision::select(
                    &ctx,
                    read,
                    &rows,
                    &actions,
                    &mut visits,
                    leader.first,
                    decision::Evidence {
                        paths: &paths,
                        garbage,
                    },
                )
            } else {
                (leader, None)
            };
            if let Some(adaptive) = trace.as_mut().and_then(|v| v.get_mut("adaptive")) {
                adaptive["origin"] = json!(if leader.first != baseline.first {
                    "exploration"
                } else if leader.proof & ctx.force != 0 {
                    "force"
                } else {
                    "ordinary"
                });
            }
            // decision::select already counted generated children when enabled.
            if policy.training_trace && decision.is_none() {
                visits.resize(actions.len(), 0);
                for b in &rows {
                    visits[b.first] += 1;
                }
            }
            let changed = leader.first != selected.first;
            let explored = !changed && leader.first != baseline.first;
            let protected = (baseline.first != selected.first).then_some(selected);
            if ply == 0 {
                root_choice = protected;
            }
            if policy.training_trace && ply == 0 {
                immediate.resize(actions.len(), 0);
                for b in &rows {
                    immediate[b.first] = i64::from(b.reward);
                }
            }
            let mut roots = vec![false; actions.len()];
            for b in &rows {
                roots[b.first] = true;
                // Any interruption caps this streak at ply, even if it
                // restarted immediately after the first lock.
                if b.state.chain.streak > ply as u32 {
                    available = ply as u32 + 1;
                }
            }
            let compared = roots.into_iter().filter(|&seen| seen).count();
            if layer.remaining > 0 {
                retain(&rows, next, layer.width, &ctx, protected);
            }
            if ctx.expired() {
                stopped = true;
                return Step::Stop;
            }
            target_count += rows.len();
            attempted |= attempted_here;
            retained |= next.iter().fold(0, |mask, b| mask | b.guide());
            if completed.as_ref().is_none_or(|old| ply + 1 >= old.depth) {
                completed = Some(Published {
                    route: paths.route(selected),
                    alternatives: campaign::alternatives(&ctx, &rows, &paths, selected),
                    available,
                    training: policy.training_trace.then(|| {
                        // Copy the exact completed pass, not the visit totals of
                        // a subsequent, wider pass interrupted before this depth.
                        let mut stats: Vec<RootStats> = visits.iter().map(|&n| (n, None)).collect();
                        for b in &rows {
                            let best = &mut stats[b.first].1;
                            if best.is_none_or(|(score, _)| i64::from(b.value) > score) {
                                *best = Some((i64::from(b.value), i64::from(b.reward)));
                            }
                        }
                        stats
                    }),
                    decision: trace,
                    changed,
                    explored,
                    width,
                    attempted,
                    retained,
                    depth: ply + 1,
                    ordinary,
                    selected,
                    compared,
                    evidence,
                });
            }
            if ply == 0 && width < policy.search.width && depth > 1 {
                cached_roots.clone_from(&rows);
            }
            if layer.remaining == 0 {
                Step::Stop
            } else {
                Step::Advance
            }
        });
        if depth == 1 || stopped || work.exhausted() || completed.is_none() {
            break;
        }
    }
    let mut report = work.report();
    if let Some(a) = &advice {
        report["exploration_expansions"] = json!(a.expansions);
    }
    report["passes"] = json!(passes);
    report["root_reuses"] = json!(passes.saturating_sub(1));
    let tracker = decision.map(|(tracker, _)| tracker);
    let fallback = completed.is_none();
    if fallback {
        proposals = Proposals::default();
    }
    let Some(last) = completed.or_else(|| {
        first_legal.map(|best| Published {
            route: vec![],
            alternatives: vec![],
            available: 0,
            training: None,
            decision: None,
            changed: false,
            explored: false,
            width: first_width,
            attempted: 0,
            retained: 0,
            depth: 1,
            ordinary: best,
            selected: best,
            compared: actions.len(),
            evidence: 0,
        })
    }) else {
        let input = Input {
            hold: false,
            path: "H".into(),
        };
        let elapsed_us = start.map(|t| t.elapsed().as_micros() as u64);
        report["width"] = json!(0);
        report["stop"] = json!(if stopped { "deadline" } else { "no_move" });
        let mut trace = json!({"work":report,"meter_known":ctx.meter,"opponent_seen":ctx.enemy.is_some(),"action":"PH","ordinary":"PH","fallback":true,"nodes":nodes,
            "depth":0,"selected":[],"truncated":stopped,"elapsed_us":elapsed_us,"budget_us":policy.search.budget_us,"force_met":false,"reason":if stopped{"deadline"}else{"no_surviving_move"}});
        if let Some(a) = advice {
            trace["exploration"] = a.report;
            trace["exploration"]["applied"] = json!(false);
        }
        return Ok(Choice {
            expansions: work.used(),
            tracker,
            pc_tail: None,
            campaign: None,
            canonical: None,
            input,
            source: Source::HardDrop,
            expired: stopped,
            depth: 0,
            trace,
            family: None,
            wide: None,
        });
    };
    let best = last.selected;
    let a = &mut actions[best.first];
    let input_count = a.input_count();
    let canonical = if !fallback
        && let Some(path) = me
            .rotations
            .easier_path(&me.board, a.lock.piece, &a.input.path, end)
    {
        let old = a.input.command();
        a.input.path = path;
        Some(old)
    } else {
        None
    };
    let elapsed_us = start.map(|t| t.elapsed().as_micros() as u64);
    stopped |= ctx.expired();
    let a = &actions[best.first];
    let well = if best.well_proof.clears > 0 {
        best.well_proof
    } else {
        best.channel
    };
    let family = proposals
        .opening
        .as_ref()
        .map(|p| p.0)
        .filter(|_| best.proof & OPEN != 0);
    let forced = ctx.force != 0 && best.proof & ctx.force != 0 && !fallback;
    let reason = if fallback {
        "deadline_reserve"
    } else if forced {
        "force"
    } else if ctx.force != 0 {
        "no_safe_proof"
    } else if last.explored {
        "exploration"
    } else if last.changed {
        "decision"
    } else if best.first != last.ordinary.first {
        "prefer_tie"
    } else {
        "ordinary"
    };
    report["width"] = json!(last.width);
    report["stop"] = json!(if work.exhausted() {
        "max_expansions"
    } else if stopped {
        "deadline"
    } else if last.depth < depth {
        "no_continuation"
    } else {
        "complete"
    });
    let truncated = stopped || work.exhausted();
    let mut trace = json!({
        "nodes":nodes,"depth":last.depth,"compared_roots":last.compared,"completed_paths":target_count,
        "fallback":fallback || (ctx.force != 0 && !forced),"truncated":truncated,"reason":reason,
        "elapsed_us":elapsed_us,"budget_us":policy.search.budget_us,
        "action":a.input.command(),"ordinary":actions[last.ordinary.first].input.command(),
        "value":best.value,"ordinary_value":last.ordinary.value,"safety":best.safety,
        "selected":if fallback{vec![]}else{labels(best.proof)},
        "proposed":labels(last.attempted),"retained":labels(last.retained),"compared":labels(last.evidence),
        "force_met":forced,"opening":family,"opening_proposal":proposals.opening.as_ref().map(|p|p.0),
        "pc_hint":proposals.pcf.map(|(i,h)| {
            let selected = a.matches(&h);
            let proposed = if selected {a} else {&actions[i]};
            json!({"source":h.source,"locks":h.locks,"action":proposed.input.command(),"selected":selected})
        }),
        "pc_phase":phase,"pc_enabled":ctx.pc,"pc_route":proposals.pc.len(),"four_wide_enabled":ctx.wide,
        "well":well.left,"well_floor":well.floor,"well_clears":well.clears,"well_builds":well.builds,
        "meter_known":ctx.meter,"opponent_seen":ctx.enemy.is_some(),"threat":ctx.incoming,
        "due":me.due(),"delayed":ctx.deferred(0),"pressure":ctx.pressure,
        "projection":{"raw":a.lock.raw,"cancelled":a.lock.cancelled,"sent":a.lock.sent(),"rise":a.lock.rise}
    });
    trace["work"] = report;
    if !fallback {
        let source = if family.is_some() {
            "book"
        } else if best.proof & PC != 0 {
            "pc"
        } else {
            "ordinary"
        };
        let steps = plan::steps(&ctx, initial, &queue, garbage, &last.route);
        trace["plan"] = aotaka_engine::debug::plan(source, steps, last.available);
    }
    let mut campaign = None;
    if policy.strategy.campaign.enabled && !fallback {
        trace["campaign"] = campaign::report(&ctx, &last, &actions, resume.and_then(Result::err));
        campaign = Continuation::propose(&ctx, initial, garbage, &queue, &last.route);
    }
    if policy.strategy.pc_overlap {
        trace["pc_overlap"] = json!(pc_overlap);
    }
    if policy.strategy.pc_chain || policy.strategy.book_mirror {
        trace["resources"] = json!({
            "unbounded":ctx.extra_resources(),"pc_reset":proposals.reset,
            "pc_chain":proposals.pc_chain_used,
            "pc_parallel":proposals.pc_parallel,
            "book_mirror":proposals.mirror_used,
        });
    }
    if let Some(mut plan) = proposals.four {
        plan.selected = !fallback && a.matches(&plan.first);
        trace["resources"]["four_line"] = json!(plan);
    }
    if let Some(stats) = last.training {
        // Refine the chosen command before assigning stable path indices.
        let mut roots = aotaka_engine::training::Roots::default();
        for ((action, (visits, score)), gain) in actions.iter().zip(stats).zip(immediate) {
            roots.insert(action.input.command(), visits, score, gain);
        }
        let mut after = root.state;
        after.board.lock_cells(&a.cells);
        let opening = proposals
            .opening
            .as_ref()
            .is_some_and(|(_, ids)| ids.contains(&best.first));
        let edge = a
            .lock
            .step(&ctx, &root, &after, &queue, opening, input_count);
        if let Some(report) = roots.report(
            &a.input.command(),
            (i64::from(best.value), i64::from(best.reward)),
            policy.scoring.features(&edge),
            last.depth,
            truncated,
        ) {
            trace["training"] = report;
        }
    }
    if let Some(a) = advice {
        trace["exploration"] = a.report;
        trace["exploration"]["applied"] = json!(last.explored);
    }
    if let Some(mut d) = last.decision {
        // Rank is local to the completed pass. Root indexes the actual
        // command, including any equivalent ergonomic refinement above.
        if let Some(rows) = d
            .pointer_mut("/adaptive/rows")
            .and_then(Value::as_array_mut)
        {
            for row in rows {
                let root = row["root"].as_u64().expect("ranked root") as usize;
                row["input"] = json!(actions[root].input.command());
            }
        }
        d["suppressed_wide"] = json!(suppressed_wide);
        d["suppressed_opening"] = json!(suppressed_opening);
        trace["decision"] = d;
    }
    if ctx.strategic && !fallback {
        trace["strategy"] =
            json!({"last":best.adjustment,"pc":proposals.comparison,"pc_reused":proposals.reused});
    }
    if (ctx.scoring || ctx.strategic) && !fallback {
        trace["evaluation"] = json!({
            "reward":best.reward,"position":best.value-best.reward,"score":best.value,
            "delta":best.delta,"depth":last.depth,"root_inputs":input_count,
            "root_delta":a.delta,"time_unit":"root_inputs"
        });
    }
    if let Some(shortest) = &canonical {
        trace["shortest_action"] = json!(shortest);
    }
    Ok(Choice {
        expansions: work.used(),
        tracker,
        campaign,
        pc_tail: if !fallback && proposals.pcf.is_some_and(|(_, h)| a.matches(&h)) {
            proposals.pc_tail
        } else {
            None
        },
        input: a.input.clone(),
        canonical,
        depth: last.depth,
        source: if fallback {
            Source::LegalReserve
        } else {
            Source::Search
        },
        expired: stopped,
        trace,
        family,
        wide: well.left.filter(|_| !fallback),
    })
}

#[cfg(all(test, not(feature = "attack")))]
#[test]
fn book_geometry_preserves_both_fin_and_neo_lock_results() {
    let board = Board([3, 3, 3, 7, 16, 17, 3, 3, 3, 3]);
    let hint = Hint {
        piece: Piece::T,
        cells: [(4, 0), (4, 1), (4, 2), (5, 1)],
        source: "cc-mko",
        pc: false,
        locks: 1,
        hold: false,
    };
    let moves = moves::generate(&board, Piece::T);
    let roots: Vec<_> = moves
        .iter()
        .map(|m| Root {
            slots: 0,
            delta: Delta::default(),
            lock: ScoredLock {
                piece: Piece::T,
                spin: m.spin,
                lines: 0,
                pc: false,
                raw: 0,
                cancelled: 0,
                rise: 0,
            },
            cells: m.cells,
            input: Input {
                hold: false,
                path: m.path.clone(),
            },
        })
        .collect();
    let matched = Root::family_moves(&roots, &[hint], hint.source, false);
    let results: Vec<_> = matched.iter().map(|&i| moves[i].spin).collect();
    assert!(results.contains(&Spin::Mini) && results.contains(&Spin::Full));
    let hint = Hint { pc: true, ..hint };
    assert!(Root::family_moves(&roots, &[hint], hint.source, false).is_empty());
}
