//! Per-edge TETR.IO evidence. Everything here is computed from the projected
//! seat view. A line is advisory until the referee reports its first lock.
use super::{
    Child, Control, Decision, Node, Piece, Policy, Position, Search, Spin, Turn, matches, opening,
};
use crate::{Outcome, Season, battle::Input, movement::Field};
use aotaka_engine::{
    campaign::{Event, Kind, Options, Plan},
    features::heights,
    policy::{FourWide, four_wide},
};
use serde_json::{Value, json};

#[derive(Default)]
pub(crate) struct Session {
    pending: Option<Pending>,
    confirmed: bool,
    mismatch: bool,
}

#[derive(Debug)]
struct Pending {
    input: Input,
    ply: u64,
    frame: u32,
    timing: Timing,
    season: Season,
    field: Field,
    held: Option<Piece>,
    suffix: Vec<Piece>,
    b2b: Option<u32>,
    combo: Option<u32>,
    queue: Vec<crate::Packet>,
    policy: Policy,
    track: Option<Track>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Timing {
    pace: crate::planner::Pace,
    handling: crate::movement::physics::Handling,
    budget: u16,
    reset_wait: bool,
}
impl From<Search> for Timing {
    fn from(cfg: Search) -> Self {
        Self {
            pace: cfg.pace,
            handling: cfg.handling,
            budget: cfg.frame_budget,
            reset_wait: cfg.reset_wait,
        }
    }
}

impl Session {
    pub(crate) fn confirm(&mut self, locks: u64, last: Option<(bool, &str)>) {
        if let Some(p) = &self.pending {
            self.confirmed = p.ply == locks && last == Some((p.input.hold, p.input.path.as_str()));
            if !self.confirmed {
                self.pending = None;
                self.mismatch = true;
            }
        }
    }

    pub(crate) fn resume(
        &mut self,
        policy: &Policy,
        view: &Position,
        visible: &[Piece],
        cfg: Search,
    ) -> Seed {
        let old = std::mem::take(self);
        if !policy.strategy.campaign.enabled && !policy.strategy.pc_reuse {
            return Seed::default();
        }
        let Some(p) = old.pending else {
            return Seed::empty(if old.mismatch {
                "input_changed"
            } else {
                "fresh"
            });
        };
        let own = &view.duel.players[0];
        let reason = if !old.confirmed {
            "unconfirmed"
        } else if p.policy != *policy || p.season != view.duel.season() {
            "policy_changed"
        } else if p.ply != view.locks() || p.frame != view.frame || p.timing != Timing::from(cfg) {
            "clock_changed"
        } else if p.field != view.field || p.track.is_some_and(|t| t.rose) {
            "field_changed"
        } else if p.held != view.hold || !visible.starts_with(&p.suffix) {
            "supply_changed"
        } else if p.b2b != own.b2b || p.combo != own.combo {
            "chain_changed"
        } else if !view.incoming().eq(p.queue.iter()) {
            "incoming_changed"
        } else {
            return Seed {
                reason: "confirmed",
                prior: p.track,
            };
        };
        Seed::empty(reason)
    }

    pub(crate) fn publish(&mut self, decision: &mut Decision) {
        if !decision.fallback
            && let Some(c) = &mut decision.control
        {
            self.pending = c
                .campaign
                .pending
                .take()
                .filter(|p| Some(&p.input) == decision.input.as_ref());
        }
    }
}

#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct Seed {
    reason: &'static str,
    prior: Option<Track>,
}
impl Seed {
    pub(crate) fn confirmed(self) -> bool {
        self.reason == "confirmed"
    }
    fn empty(reason: &'static str) -> Self {
        Self {
            reason,
            prior: None,
        }
    }
    pub(in crate::planner) fn root(self) -> Option<Box<Track>> {
        self.prior.map(Box::new)
    }
}
#[derive(Default, Debug)]
pub(in crate::planner) struct Review {
    seed: Seed,
    pending: Option<Pending>,
    trace: Option<Box<Trace>>,
    reserved: Vec<usize>,
}
// Keep JSON serialization off the search clock, including rejected width passes.
#[derive(Debug)]
struct Trace {
    line: Vec<(Track, Turn)>,
    options: Vec<(Plan, i64, Vec<Input>)>,
}

impl Trace {
    fn report(&self) -> Value {
        let line = self
            .line
            .iter()
            .map(|(t, _)| t.plan.report())
            .collect::<Vec<_>>();
        let witness = self
            .line
            .iter()
            .map(|(t, m)| t.witness(m))
            .collect::<Vec<_>>();
        let alternatives = self
            .options
            .iter()
            .map(|(p, _, _)| p.report())
            .collect::<Vec<_>>();
        let routes = self.options.iter().map(|(_,score,inputs)| json!({
            "score":score, "inputs":inputs.iter().map(|m|crate::record::command(m.hold,&m.path)).collect::<Vec<_>>()
        })).collect::<Vec<_>>();
        json!({"first":line.first(),"line":line,"alternatives":alternatives,
            "witness":witness,"alternative_routes":routes})
    }
}
impl From<Seed> for Review {
    fn from(seed: Seed) -> Self {
        Self {
            seed,
            ..Self::default()
        }
    }
}

impl Review {
    pub(super) fn report(&self, fallback: bool) -> Value {
        let mut r = self
            .trace
            .as_deref()
            .map(Trace::report)
            .unwrap_or_else(|| json!({"first":null,"line":[],"alternatives":[]}));
        r["resume"] = json!(self.seed.reason);
        r["reservations"] = json!(
            self.reserved
                .iter()
                .take(r["line"].as_array().map_or(0, Vec::len))
                .collect::<Vec<_>>()
        );
        r["fallback"] = json!(fallback);
        r
    }

    // Keep the ordinary leader and earlier protected slots. Never allocate
    // new parents or run a second unconstrained search for a specialist.
    pub(super) fn protect(
        &mut self,
        children: &mut [Child<'_>],
        width: usize,
        fixed: usize,
        opt: Options,
    ) -> usize {
        if !opt.enabled {
            return fixed;
        }
        let mut end = fixed.min(children.len());
        let limit = children.len().min(width).min(end + opt.reserve);
        while end < limit {
            let Some(i) = (end..children.len()).find(|&i| {
                let Some(track) = children[i].track.as_ref() else {
                    return false;
                };
                !matches!(track.plan.kind, Kind::None | Kind::Stack)
                    && !children[..end].iter().any(|c| {
                        c.track
                            .as_ref()
                            .is_some_and(|old| old.plan.kind == track.plan.kind)
                    })
            }) else {
                break;
            };
            children[end..=i].rotate_right(1);
            end += 1;
        }
        self.reserved.push(end.saturating_sub(fixed));
        fixed.max(end)
    }
}

pub(in crate::planner) struct Step {
    pub(in crate::planner) ply: usize,
    pub(in crate::planner) opening: bool,
}

/// Keep the same four columns during construction. The wall count changes
/// continuously even when the first complete row has not yet formed.
#[derive(Default, Debug, Clone, Copy)]
struct Well {
    left: u8,
    clears: u8,
    build: i32,
    seed: u16,
}

impl Well {
    fn shape(field: Field, left: usize) -> (i32, u16) {
        let h = heights(&field.board);
        let inside = &h[left..left + 4];
        let floor = *inside.iter().min().unwrap();
        let ceiling = *inside.iter().max().unwrap();
        let mask = inside.iter().enumerate().fold(0, |mask, (x, _)| {
            mask | ((((field.board.0[left + x] >> floor) & 15) as u16) << (4 * x))
        });
        // Top-heavy towers earn no extra progress after four rows. The
        // shortest wall and a flat seed are worth more than a tall spike.
        let walls = h[..left].iter().chain(&h[left + 4..]);
        let min = *walls.clone().min().unwrap();
        let fill: i32 = walls.map(|&x| (x - floor).clamp(0, 4)).sum();
        (
            fill + 4 * (min - ceiling).clamp(0, 4) - 3 * (ceiling - floor - 2).max(0),
            mask,
        )
    }

    fn next(
        prior: Option<Self>,
        cfg: FourWide,
        before: &Position,
        after: &Position,
        t: &Turn,
        opt: Options,
    ) -> Option<Self> {
        let h = heights(&after.field.board);
        let top = *h.iter().max().unwrap() as u64;
        let lines = t.landing.lock.lines;
        if !t.outcome.risen.is_empty()
            || top.saturating_add(after.duel.pending()[0]) >= u64::from(opt.danger)
        {
            return None;
        }
        let existing = four_wide(&before.field.board, cfg);
        let fixed = prior.map(|w| w.left as usize).or(existing.map(|w| w.start));
        let mut best = None;
        for left in 0..=6 {
            if fixed.is_some_and(|n| left != n)
                || !(if left == 0 || left == 6 {
                    cfg.allow_side
                } else {
                    cfg.allow_center
                })
            {
                continue;
            }
            let (new, seed) = Self::shape(after.field, left);
            let (old, _) = Self::shape(before.field, left);
            let clears = if lines > 0 {
                if existing.is_none_or(|w| w.start != left || w.residue > 6)
                    || !t
                        .landing
                        .cells
                        .iter()
                        .all(|&(x, _)| (left..left + 4).contains(&(x as usize)))
                {
                    continue;
                }
                prior.map_or(1, |w| w.clears.saturating_add(1))
            } else {
                if new <= old
                    || new < 4
                    || seed.count_ones() > 6
                    || t.landing
                        .cells
                        .iter()
                        .any(|&(x, _)| (left..left + 4).contains(&(x as usize)))
                {
                    continue;
                }
                0
            };
            let key = (new - old, new, std::cmp::Reverse(left.abs_diff(3)));
            if best.is_none_or(|(k, _)| k < key) {
                best = Some((
                    key,
                    Self {
                        left: left as u8,
                        clears,
                        build: if lines > 0 { 0 } else { new - old },
                        seed,
                    },
                ));
            }
        }
        best.map(|(_, w)| w)
    }
}

/// Compare the same clear, at the same frame, against the same FIFO queue
/// without one chain. Opener credit and actual packet splitting still apply.
fn conversion(pos: &Position, t: &Turn, without_combo: bool) -> i32 {
    let mut player = pos.duel.players[0].clone();
    if without_combo {
        player.combo = None
    } else {
        player.b2b = None
    }
    let lock = t.landing.lock;
    let alt = match pos.duel.season() {
        Season::S1 => crate::s1::lock(&mut player, t.frame, lock),
        Season::S2 => player.lock(t.frame, lock, pos.duel.assumptions),
    };
    let effective = |out: &Outcome| out.cancelled + out.sent.iter().sum::<u64>();
    (effective(&t.outcome) as i64 - effective(&alt) as i64).clamp(-40, 40) as i32
}

/// One definition for tracked campaigns and independent final arbitration.
/// Inputs have already been filtered to the seat's allowed observation.
pub(super) fn margins(before: &Position, t: &Turn, combo: bool) -> (i32, i32, u64) {
    let clear = t.landing.lock.lines > 0;
    let out = &t.outcome;
    let delay = before.duel.assumptions.garbage_delay(before.duel.season());
    let mature = before
        .incoming()
        .take_while(|p| p.frame.saturating_add(delay) <= t.frame)
        .map(|p| p.lines)
        .sum::<u64>();
    let ren_delta = if clear && combo && before.duel.players[0].combo.is_some() {
        conversion(before, t, true)
    } else {
        0
    };
    let chain_delta = if clear && before.b2b().is_some() && (out.released > 0 || out.b2b.is_some())
    {
        conversion(before, t, false)
    } else {
        0
    };
    (ren_delta, chain_delta, mature)
}

#[derive(Debug, Clone, Copy)]
pub(in crate::planner) struct Track {
    pub(in crate::planner) plan: Plan,
    well: Option<Well>,
    solver: bool,
    rose: bool,
    setup: bool,
    converted: bool,
    ren_delta: i32,
    chain_delta: i32,
    mature: u64,
    // Bit i records whether that parent had a legal clearing sibling, including
    // Hold. Reuse the search result during proof rendering (no second search).
    can_clear: u8,
    bridge_ready: bool,
    finish_kind: &'static str,
    finish_value: i32,
    defend: i32,
}

impl Track {
    fn finish(&mut self, opt: &Options, ply: usize, can_clear: bool) -> i32 {
        if can_clear {
            self.can_clear |= 1 << ply;
        }
        self.plan.check_ren(opt, can_clear)
    }

    pub(super) fn margins(&self) -> (i32, i32, u64) {
        (self.ren_delta, self.chain_delta, self.mature)
    }

    fn witness(&self, t: &Turn) -> Value {
        let out = &t.outcome;
        json!({
            "input":crate::record::command(t.hold,&t.landing.path),
            "frame":t.frame, "piece":format!("{:?}",t.piece),
            "spin":format!("{:?}",t.landing.lock.spin()),
            "lines":t.landing.lock.lines, "garbage":t.landing.lock.garbage_lines,
            "mature":self.mature,"rose":self.rose,
            "estimated_cancelled":out.cancelled,"estimated_sent":out.sent,
            "extra_cancelled":out.extra_cancelled,"released":out.released,
            "stored":out.charge(),"b2b":out.b2b,"combo":out.combo,
            "ren_delta":self.ren_delta,"chain_delta":self.chain_delta,
            "conversion":self.finish_kind,"conversion_gain":self.finish_value,"defense_gain":self.defend,
            "setup":self.setup,"converted":self.converted,"pc_prefix":self.solver,
            "well":self.well.map(|w|json!({"left":w.left,"floor":w.seed,
                "progress":w.build,"consecutive":w.clears})),
        })
    }
}

// SOLD 21cf3aa, src-js/s2-conversion-qualified-ren-finisher-classification.mjs.
// The JS adapter counts a first combo/B2B as 1. Our judge uses Some(0).
// A Mini bridge receives its bonus at the real next TSD, never in anticipation.
struct Finish {
    ren: u32,
    charge: u32,
    marginal: i32,
    release: i32,
    bridge: bool,
    tsd: bool,
}
impl Finish {
    fn classify(&self, t: &Turn, o: Options) -> (&'static str, i32) {
        let lock = t.landing.lock;
        let out = &t.outcome;
        if self.charge >= 6 && out.released >= 5 && self.release >= 5 {
            return ("high_surge", o.chain * self.release.min(12));
        }
        if self.ren < 2 {
            return ("ordinary", 0);
        }
        if self.bridge {
            return ("setup_tsd", o.spins * 5);
        }
        if out.b2b.is_some() && self.marginal > 0 && (lock.lines == 4 || self.tsd) {
            return ("ren_b2b", o.power * self.marginal.min(8));
        }
        if self.ren >= 6 || out.cancelled > 0 {
            return ("long_or_defensive", o.power * self.marginal.clamp(0, 8));
        }
        if lock.spin() == Spin::None && matches!(lock.lines, 1 | 2) {
            // -0.6 source units converted to quarters, rounded once.
            return ("low_ren", -((12 * o.ren_weak + 2) / 5));
        }
        ("ordinary", 0)
    }
}

impl Control {
    pub(in crate::planner) fn finish_family(&self, family: &mut [Child<'_>], ply: usize) {
        let o = &self.policy.strategy.campaign;
        if !o.enabled || !self.tactics.combo.enabled() {
            return;
        }
        let any = family.iter().any(|n| n.turns.last.landing.lock.lines != 0);
        for n in family {
            if let Some(t) = &mut n.track {
                let delta = i64::from(t.finish(o, ply, any));
                n.score += delta;
                n.gain += delta;
            }
        }
    }

    pub(in crate::planner) fn track(
        &self,
        prior: Option<&Track>,
        before: &Position,
        after: &Position,
        t: &Turn,
        remaining: &[Piece],
        step: Step,
    ) -> Option<Box<Track>> {
        let opt = self.policy.strategy.campaign;
        if !opt.enabled {
            return None;
        }
        let out = &t.outcome;
        let lock = t.landing.lock;
        let edge = self.edge(before, after, t, remaining);
        // Allow the shared plan to recognize a counter after a rise in this
        // simulated line. Never inherit a stale well or a setup past its age.
        let continuation = prior.filter(|p| !p.rose && p.plan.age < opt.max_age);
        let active = self.active(before);
        let wide = active.four_wide.enabled() && active.combo.enabled();
        let well = if wide && !lock.perfect_clear {
            Well::next(
                continuation.and_then(|p| p.well),
                self.policy.four_wide,
                before,
                after,
                t,
                opt,
            )
        } else {
            None
        };
        let solver = active.pc.enabled()
            && (step.ply == 0 || prior.is_some_and(|p| p.solver))
            && self.solver.get(step.ply).is_some_and(|h| matches(h, t))
            && (step.ply + 1 < self.solver.len() || lock.perfect_clear);
        let event = Event {
            raw: out.raw.iter().copied().sum(),
            sent: out.sent.iter().copied().sum(),
            cancelled: out.cancelled,
            dug: lock.garbage_lines.into(),
            b2b_before: before.b2b(),
            b2b_after: out.b2b,
            released: out.released,
            pc_exclusive: self.policy.strategy.pc_exclusive,
            opening: step.opening,
            pc_route: solver,
            wide_left: well.map(|w| w.left),
        };
        let mut plan = prior.map(|p| p.plan).unwrap_or_default().advance(
            &opt,
            self.policy.rules,
            active,
            self.policy.four_wide,
            &edge,
            event,
        );
        let clear = lock.lines > 0;
        let spin = active.tspin.enabled() && clear && lock.spin() != Spin::None;
        let setup = spin && !lock.perfect_clear && (lock.spin() == Spin::Mini || lock.lines == 1);
        let tsd = spin && t.piece == Piece::T && lock.spin() == Spin::Full && lock.lines == 2;
        let converted = tsd && continuation.is_some_and(|p| p.setup);
        let (ren_delta, chain_delta, mature) = margins(before, t, active.combo.enabled());
        // Keep combat outcomes independent from the bounded scoring terms.
        let exclusive = active.pc.enabled() && lock.perfect_clear && event.pc_exclusive;
        let eligible = !exclusive && clear && before.duel.season() == Season::S2;
        let ren = if active.combo.enabled() {
            edge.streak
        } else {
            0
        };
        let bridge = converted && continuation.is_some_and(|p| p.bridge_ready);
        let (finish_kind, finish_value) = if eligible {
            Finish {
                ren,
                charge: before.b2b().map_or(0, |n| n.saturating_add(1)),
                marginal: ren_delta,
                release: chain_delta,
                bridge,
                tsd,
            }
            .classify(t, opt)
        } else {
            ("ordinary", 0)
        };
        if !exclusive {
            if before.duel.season() == Season::S1 {
                plan.gain +=
                    opt.chain * chain_delta.clamp(-4, 4) + opt.power * ren_delta.clamp(-4, 4);
            } else {
                plan.gain += finish_value;
            }
            if converted && finish_kind != "setup_tsd" {
                plan.gain += opt.spins
            }
            if let Some(w) = well {
                plan.terrain += opt.wide * w.build.clamp(0, 4);
                if w.clears > 1 {
                    plan.gain += opt.wide * i32::from(w.clears.min(4) - 1)
                }
            }
        }
        // Value on-time cancellation and a verified exit from a high stack.
        // Apply only to the current edge; the judge still settles every packet.
        let defend = if !exclusive && active.dig.enabled() && clear {
            let pressure = |pos: &Position| {
                (aotaka_engine::features::peak(&pos.field.board) as u64)
                    .saturating_add(pos.duel.pending()[0])
            };
            let escape = pressure(before) >= u64::from(opt.danger)
                && pressure(after) < u64::from(opt.danger);
            opt.defense * (out.cancelled.min(mature).min(4) as i32 + i32::from(escape))
        } else {
            0
        };
        plan.gain += defend;
        Some(Box::new(Track {
            plan,
            well,
            solver,
            rose: !out.risen.is_empty(),
            setup,
            converted,
            ren_delta,
            chain_delta,
            mature,
            can_clear: if step.ply == 0 {
                0
            } else {
                prior.map_or(0, |p| p.can_clear)
            },
            bridge_ready: !exclusive && setup && ren >= 2 && out.b2b.is_some(),
            finish_kind,
            finish_value,
            defend,
        }))
    }

    // Rebuild only the selected line, rather than copying a trace into
    // every child. The replay uses exactly the same projected clock and bag.
    pub(in crate::planner) fn prove_campaign(
        &mut self,
        beam: &[Node],
        pick: usize,
        root: &Position,
        q: &[Piece],
        cfg: Search,
        route: &opening::Route,
    ) {
        let enabled = self.policy.strategy.campaign.enabled;
        if !(enabled
            || self.policy.strategy.pc_reuse && self.solver_selected && self.pc_tail.is_some())
        {
            return;
        }
        let selected = &beam[pick];
        let mut pos = root.clone();
        let mut cursor = 0;
        let mut track = self.campaign.seed.root();
        let mut line = vec![];

        let mut on_route = !route.turns.is_empty();
        let mut pending = None;
        for (ply, t) in selected.turns.iter().enumerate() {
            let draw = pos.draw(&q[cursor..], t.hold).expect("visible search path");
            let (after, _) = pos
                .resolve(draw, t.landing.clone(), cfg)
                .expect("judged search path");
            cursor += t.consumed;
            on_route &= self.active(&pos).opening.enabled()
                && (route.turns.get(ply).is_none_or(|r| r == t)
                    || (ply == 0 && self.on_book_move(t)));
            track = self.track(
                track.as_deref(),
                &pos,
                &after,
                t,
                &q[cursor..],
                Step {
                    ply,
                    opening: on_route && ply < route.turns.len(),
                },
            );
            if let Some(active) = track.as_deref_mut() {
                let mask = selected.track.as_ref().expect("scored branch").can_clear;
                active.finish(&self.policy.strategy.campaign, ply, mask & (1 << ply) != 0);
                line.push((*active, t.clone()));
            }
            if ply == 0 {
                pending = Some(Pending {
                    input: Input::from(t),
                    ply: after.locks(),
                    frame: t.frame,
                    timing: cfg.into(),
                    season: after.duel.season(),
                    field: after.field,
                    held: after.hold,
                    suffix: q[cursor..].to_vec(),
                    b2b: t.outcome.b2b,
                    combo: t.outcome.combo,
                    queue: after.incoming().copied().collect(),
                    policy: self.policy.clone(),
                    track: track.as_deref().copied(),
                });
            }
            if !enabled {
                self.campaign.pending = pending;
                return;
            }
            pos = after;
        }
        debug_assert_eq!(
            selected.track.as_ref().map(|p| p.plan),
            track.as_ref().map(|p| p.plan)
        );

        let mut inputs = vec![Input::from(&selected.turns[0])];
        let mut options = vec![];
        for candidate in beam {
            if options.len() >= self.policy.strategy.campaign.reserve {
                break;
            }
            let Some(t) = candidate.track.as_ref() else {
                continue;
            };
            let first = &candidate.turns[0];
            let input = Input::from(first);
            if inputs.contains(&input) {
                continue;
            }
            inputs.push(input);
            options.push((
                t.plan,
                candidate.score,
                candidate.turns.iter().map(Input::from).collect(),
            ));
        }
        self.campaign.pending = pending;
        self.campaign.trace = Some(Box::new(Trace { line, options }));
    }
}

#[cfg(test)]
mod tests;
