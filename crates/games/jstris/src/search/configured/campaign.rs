//! A campaign follows one legal beam path. Potential, realized clears and
//! the lock that can actually be committed are deliberately separate.
use super::*;
use aotaka_core::supply::Bag;
use aotaka_engine::campaign::{Event, Kind, Plan};

/// The successor is only a guard and a proposal, never a new supply source.
#[derive(Clone)]
pub(crate) struct Continuation {
    plan: Plan,
    tail: Vec<plan::Leg>,
    state: State,
    suffix: Vec<Piece>,
    bag: Bag,
    meter: bool,
    due: u32,
    delayed: Vec<(u8, u32)>,
    garbage: u64,
    period_ns: u64,
    rotations: moves::Rotations,
}
impl Continuation {
    pub(super) fn propose(
        t: &Turn<'_>,
        root: State,
        garbage: u64,
        queue: &[Piece],
        path: &[plan::Leg],
    ) -> Option<Self> {
        let first = path.first()?;
        let (_, draw, _, _) = choices(root, queue).find(|&(h, ..)| h == first.hold)?;
        let lock = simulation::lock(draw, &first.cells, first.spin, t.deferred(0), 0);
        if lock.attack.pc || lock.rise > 0 {
            return None;
        }
        let mut due = t.me.due().saturating_sub(lock.cancelled);
        let mut cancel = lock.cancelled.saturating_sub(t.me.due());
        let elapsed = t.me.cadence.elapsed(1);
        let mut delayed = Vec::new();
        for &(n, at) in &t.me.delayed {
            let left = u32::from(n).saturating_sub(cancel);
            cancel = cancel.saturating_sub(u32::from(n));
            if left == 0 {
                continue;
            }
            if at <= elapsed {
                due += left
            } else {
                delayed.push((left as u8, at - elapsed))
            }
        }
        Some(Self {
            plan: first.plan,
            tail: path[1..].to_vec(),
            state: lock.after,
            suffix: t.me.queue[draw.cursor..].to_vec(),
            bag: t.me.bag,
            meter: t.meter,
            due,
            delayed,
            garbage: remaining_garbage(garbage, lock.rows),
            period_ns: t.me.cadence.nanos(),
            rotations: t.me.rotations,
        })
    }
    pub(super) fn check(&self, v: &View, garbage: u64, meter: bool) -> Result<&Self, &'static str> {
        if self.period_ns != v.cadence.nanos() {
            return Err("cadence");
        }
        if v.rotations != self.rotations {
            return Err("rotations");
        }
        if v.board != self.state.board || self.garbage != garbage {
            return Err("board");
        }
        if self.state.chain != v.chain || self.state.held != v.held {
            return Err("hold_or_chain");
        }
        if !v.queue.starts_with(&self.suffix) {
            return Err("preview");
        }
        if self.bag != Bag::default() {
            let mut after = self.bag;
            for &p in &v.queue[self.suffix.len()..] {
                after.reveal(p);
            }
            if after == Bag::default() || after != v.bag {
                return Err("bag");
            }
        }
        if meter != self.meter || self.due != v.due() || self.delayed != v.delayed {
            return Err("meter");
        }
        Ok(self)
    }
}

/// Small branch-local facts protect different ways of reaching a goal.
/// They never contribute attack or spin labels to another branch.
#[derive(Clone, Copy, Default)]
pub(super) struct Stats {
    sent: u8,
    dug: u8,
    cancelled: u8,
    spins: u8,
    reopened: u8,
    followed: u8,
    probe: Option<Forecast>,
}
impl Turn<'_> {
    fn campaign_tactics(&self, parent: &Branch, ply: usize) -> aotaka_engine::policy::Tactics {
        let mut active = self.policy.tactics;
        if !self.pc_at(parent, ply) {
            active.pc = Mode::Off;
        }
        if !self.wide_at(ply) {
            active.four_wide = Mode::Off;
        }
        if !self.open {
            active.opening = Mode::Off;
        }
        active
    }
}

// Charge only exposure on the simulated path. Pending garbage may still
// be cancelled, and an unknown hole is never assumed to be accessible.
fn exposure(weight: i32, board: &Board, rise: u8, lines: u32) -> i32 {
    if weight == 0 || rise == 0 {
        return 0;
    }
    let center = board.0[3..7]
        .iter()
        .map(|c| 64 - c.leading_zeros())
        .max()
        .unwrap_or_default();
    let excess = (center + u32::from(rise)).saturating_sub(13).min(8) as i32;
    weight * excess * (1 + i32::from(lines == 0))
}

impl Branch {
    fn current(&self) -> Plan {
        self.leg.map(|l| l.plan).unwrap_or_default()
    }
    pub(super) fn campaign_key(&self) -> (Kind, u8, u8) {
        let plan = self.current();
        (plan.kind, plan.age, self.stats.followed)
    }
    pub(super) fn annotate(
        &mut self,
        t: &Turn<'_>,
        parent: &Branch,
        lock: ScoredLock,
        q: &[Piece],
        ply: usize,
    ) {
        self.stats.probe = None;
        let options = &t.policy.strategy.campaign;
        let prev = parent
            .leg
            .map(|l| l.plan)
            .or_else(|| t.resumed.map(|c| c.plan))
            .unwrap_or_default();
        let leg = self.leg.as_mut().expect("expanded branch");
        let dug = parent.garbage.count_ones() - self.garbage.count_ones();
        let active = t.campaign_tactics(parent, ply);
        let edge = TacticalEdge {
            before: &parent.state.board,
            after: &self.state.board,
            held: self.state.held,
            remaining: &q[self.state.cursor..],
            bag: after_queue(t.me, q),
            piece: lock.piece,
            spin: lock.spin,
            lines: lock.lines,
            cells: &leg.cells,
            pc: lock.pc,
            streak: self.state.chain.streak,
            before_streak: parent.state.chain.streak,
            b2b: self.state.chain.b2b,
            pending: u64::from(parent.state.pending),
            rise: u64::from(lock.rise),
            virtual_rise: u32::from(self.rise),
        };
        let event = Event {
            raw: u64::from(lock.raw),
            sent: u64::from(lock.sent()),
            cancelled: u64::from(lock.cancelled),
            dug,
            b2b_before: parent.state.chain.b2b.then_some(0),
            b2b_after: self.state.chain.b2b.then_some(0),
            released: 0,
            opening: ply == 0 && self.proof & OPEN != 0,
            pc_route: self.pc_path,
            wide_left: self.channel.left,
            pc_exclusive: t.policy.strategy.pc_exclusive,
        };
        leg.plan = prev.advance(
            options,
            t.policy.rules,
            active,
            t.policy.four_wide,
            &edge,
            event,
        );
        if self.rise == 0
            && usize::from(self.stats.followed) == ply
            && let Some(goal) = t.resumed.and_then(|c| c.tail.get(ply))
            && goal.hold == leg.hold
            && goal.spin == leg.spin
            && goal.cells == leg.cells
        {
            self.stats.followed += 1;
        }
        self.stats.sent += lock.sent() as u8;
        self.stats.cancelled += lock.cancelled as u8;
        self.stats.dug += dug as u8;
        if active.tspin.enabled()
            && lock.piece == Piece::T
            && lock.spin == Spin::Full
            && lock.lines > 0
        {
            self.stats.spins += 1;
            if self.rise == 0 {
                self.stats.reopened += spin::reopened(edge.before, edge.after) as u8;
            }
        }
        leg.plan.gain -= exposure(options.headroom, &self.state.board, self.rise, lock.lines);
        let gain = leg.plan.gain * (100 - t.weights.discount * ply as i32) / 100;
        self.reward += gain;
        self.value += gain + leg.plan.terrain;
    }
    fn specialist_rank(&self) -> (u8, Reverse<i32>, Reverse<i32>, Reverse<u8>, usize) {
        let quality = match self.current().kind {
            Kind::Ren => self.state.chain.streak as i32,
            Kind::FourWide => 100 * i32::from(self.channel.clears) + self.channel.progress,
            Kind::Spin => {
                i32::from(8 * self.stats.spins + self.stats.reopened) + i32::from(self.spin_path)
            }
            Kind::Dig | Kind::Counter | Kind::Survival => {
                i32::from(self.stats.dug) + i32::from(self.stats.cancelled)
            }
            Kind::Pc => i32::from(self.pc_path),
            Kind::Chain | Kind::Burst => i32::from(self.stats.sent),
            _ => 0,
        };
        (
            self.safety,
            Reverse(quality),
            Reverse(self.value),
            Reverse(self.stats.followed),
            self.first,
        )
    }
}

pub(super) fn specialists<'a>(
    t: &Turn<'_>,
    rows: &'a [Branch],
    exclude: Option<usize>,
) -> Vec<&'a Branch> {
    let budget = t.policy.strategy.campaign.reserve;
    if budget == 0 {
        return vec![];
    }
    let mut best: Vec<&Branch> = Vec::with_capacity(12);
    for row in rows {
        let kind = row.current().kind;
        if Some(row.first) == exclude || kind == Kind::None || row.rise != 0 {
            continue;
        }
        if let Some(prev) = best.iter_mut().find(|b| b.current().kind == kind) {
            if row.specialist_rank() < prev.specialist_rank() {
                *prev = row;
            }
        } else {
            best.push(row);
        }
    }
    best.sort_by_key(|b| (b.safety, b.stats.followed == 0, b.rank(t)));
    best.truncate(budget);
    best
}

pub(super) struct Alternative {
    branch: Branch,
    path: Vec<plan::Leg>,
}
pub(super) fn alternatives(
    t: &Turn<'_>,
    rows: &[Branch],
    paths: &plan::Paths,
    selected: Branch,
) -> Vec<Alternative> {
    if !t.policy.strategy.campaign.enabled {
        return vec![];
    }
    specialists(t, rows, Some(selected.first))
        .into_iter()
        .map(|b| Alternative {
            branch: *b,
            path: paths.route(*b),
        })
        .collect()
}

/// Compare sibling actions in the same visible state. A legal clear
/// belonging to a different parent cannot establish a voluntary REN cut.
// Keep all siblings for REN break checks and opening and PC proposals.
// Only expansion of the selected first moves is private to a replica.
pub(super) fn evaluate(
    t: &Turn<'_>,
    rows: &mut Vec<Branch>,
    q: &[Piece],
    ply: usize,
    terminal: bool,
    work: &mut WorkBudget,
) {
    if t.policy.strategy.campaign.enabled {
        assess(t, rows, q, ply, terminal, work);
    }
    if ply == 0
        && let Some((lane, count)) = t.progress.partition
    {
        rows.retain(|b| b.first % count == lane);
    }
}

fn assess(
    t: &Turn<'_>,
    rows: &mut [Branch],
    q: &[Piece],
    ply: usize,
    terminal: bool,
    work: &mut WorkBudget,
) {
    let opt = &t.policy.strategy.campaign;
    let discount = 100 - t.weights.discount * ply as i32;
    // Layer::expand appends all draws for one parent before the next.
    for siblings in rows.chunk_by_mut(|a, b| a.leg.unwrap().parent == b.leg.unwrap().parent) {
        let can_clear = siblings.iter().any(|b| b.state.chain.streak > 0);
        for b in siblings {
            let plan = &mut b.leg.as_mut().unwrap().plan;
            let old = plan.gain * discount / 100;
            plan.check_ren(opt, can_clear);
            let delta = plan.gain * discount / 100 - old;
            b.reward += delta;
            b.value += delta;
        }
    }
    if !t.extra_resources() {
        return;
    }

    // Reserve a small shortlist for actual next-lock checks. Compare
    // distinct roots before spending more probes on the same command.
    let mut shortlist = Vec::new();
    for (i, b) in rows.iter().enumerate() {
        if b.rise != 0 || b.state.board == Board::default() {
            continue;
        }
        let draw_t = t.policy.tactics.tspin.enabled()
            && opt.spin_depth > 0
            && opt.spins > 0
            && wide::safe(t, &b.state)
            && choices(b.state, q).any(|(_, _, p, _)| p == Piece::T);
        let response =
            terminal && t.policy.tactics.dig.enabled() && (b.state.pending > 0 || b.garbage != 0);
        let ren = terminal && t.policy.tactics.combo.enabled() && b.state.chain.streak > 0;
        if draw_t || ren || response {
            shortlist.push(i);
        }
    }
    shortlist.sort_by_key(|&i| rows[i].rank(t));
    let mut chosen = Vec::with_capacity(8);
    for distinct in [true, false] {
        for &i in &shortlist {
            if chosen.len() == 8 {
                break;
            }
            if chosen
                .iter()
                .any(|&j: &usize| j == i || (distinct && rows[j].first == rows[i].first))
            {
                continue;
            }
            chosen.push(i);
        }
    }
    for i in chosen {
        let b = &mut rows[i];
        if let Some(probe) = forecast(t, b, q, ply + 1, terminal, work) {
            // A potential is replaced at the next layer and never enters
            // accumulated damage, proof bits, or the committed path.
            b.value += probe.score;
            b.leg.as_mut().unwrap().plan.terrain += probe.score;
            b.spin_path |= probe.spin_lines >= 2;
            b.stats.probe = Some(probe);
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Forecast {
    possible: u8,
    hits: u8,
    in_well: u8,
    well: Option<u8>,
    known: bool,
    examined: usize,
    spin_lines: u8,
    relief: u32,
    score: i32,
}

impl Forecast {
    fn report(self) -> Value {
        json!({"possible":self.possible, "hits":self.hits, "in_well":self.in_well,
            "well": self.well, "known":self.known, "examined":self.examined,
            "spin_lines":self.spin_lines,"relief":self.relief,"score":self.score})
    }
}

/// Only the REN coverage can branch on a missing draw. Spin and defensive
/// checks require an actual visible witness, never a hypothetical piece.
fn forecast(
    t: &Turn<'_>,
    b: &Branch,
    q: &[Piece],
    depth: usize,
    terminal: bool,
    work: &mut WorkBudget,
) -> Option<Forecast> {
    let opt = &t.policy.strategy.campaign;
    let ren = terminal && t.policy.tactics.combo.enabled() && b.state.chain.streak > 0;
    let defend = terminal && t.policy.tactics.dig.enabled();
    let spin = t.policy.tactics.tspin.enabled() && opt.spin_depth > 0 && wide::safe(t, &b.state);
    let rest = &q[b.state.cursor..];
    let need = 1 + usize::from(b.state.held.is_none());
    let mut visible = rest.to_vec();
    let draws: Vec<_> = if rest.len() >= need {
        vec![None]
    } else if ren && rest.len() + 1 == need {
        after_queue(t.me, q).draws().map(Some).collect()
    } else {
        return None;
    };
    if draws.is_empty() || !work.admit(draws.len()) {
        return None;
    }
    let mut outcome = Forecast {
        possible: draws.len() as u8,
        known: draws[0].is_none(),
        well: b.channel.left,
        ..Forecast::default()
    };
    let mut state = b.state;
    state.cursor = 0;
    let deferred = t.deferred(depth);
    let mature = state.pending.saturating_sub(deferred);
    for &draw in &draws {
        visible.truncate(rest.len());
        visible.extend(draw);
        let (mut clears, mut well) = (false, false);
        for (_, played, piece, _) in choices(state, &visible) {
            if !ren && !defend && piece != Piece::T {
                continue;
            }
            for m in t.me.rotations.generate(&state.board, piece) {
                outcome.examined += 1;
                let step = simulation::lock(played, &m.cells, m.spin, deferred, 0);
                if step.rows == 0
                    || blocked_at_height(&step.after, 0, visible.get(played.cursor).copied())
                {
                    continue;
                }
                clears = true;
                if outcome.known && defend {
                    let dig = (b.garbage & step.rows).count_ones();
                    outcome.relief = outcome.relief.max(step.cancelled.min(mature) + dig);
                }
                if outcome.known
                    && spin
                    && piece == Piece::T
                    && m.spin == Spin::Full
                    && !(step.attack.pc && t.policy.strategy.pc_exclusive && t.pc_at(b, depth))
                {
                    outcome.spin_lines = outcome.spin_lines.max(step.rows.count_ones() as u8);
                }
                if ren
                    && t.wide_at(depth)
                    && b.channel.left.is_some()
                    && b.channel
                        .advance(t, &state, &step.after, &m.cells, step.rows.count_ones())
                        .left
                        == b.channel.left
                {
                    well = true;
                }
            }
        }
        outcome.hits += u8::from(clears);
        outcome.in_well += u8::from(well);
    }
    // A single future lock may offer competing continuations. Never add a
    // dig on one input to a spin on a different input.
    let continuation = if ren {
        (opt.chain * b.state.chain.streak.min(6) as i32 * i32::from(outcome.hits)
            + opt.wide * i32::from(outcome.in_well))
            / i32::from(outcome.possible)
    } else {
        0
    };
    let attack = opt.spins * i32::from(outcome.spin_lines) * (1 + i32::from(b.stats.spins > 0));
    let rescue = opt.defense * outcome.relief.min(6) as i32;
    outcome.score = continuation.max(attack).max(rescue);
    Some(outcome)
}

pub(super) fn report(
    t: &Turn<'_>,
    last: &Published,
    actions: &[Root],
    reset: Option<&str>,
) -> Value {
    let b = last.selected;
    let alternatives: Vec<_> = last
        .alternatives
        .iter()
        .map(|candidate| {
            let row = candidate.branch;
            let mut report = row.current().report();
            report["action"] = json!(actions[row.first].input.command());
            report["score"] = json!(row.value);
            report["next"] = json!(row.stats.probe.map(Forecast::report));
            report["safety"] = json!(row.safety);
            report["line"] = json!(
                candidate
                    .path
                    .iter()
                    .map(|step| step.plan.kind)
                    .collect::<Vec<_>>()
            );
            report["proof"] = json!(labels(row.proof));
            report
        })
        .collect();
    let line = last
        .route
        .iter()
        .map(|step| step.plan.report())
        .collect::<Vec<_>>();
    json!({"first":line[0],"line":line,"alternatives":alternatives,
        "resumed":t.resumed.is_some(),"reset":reset,"followed":b.stats.followed,
        "sent":b.stats.sent,"cancelled":b.stats.cancelled,"dug":b.stats.dug,
        "full_spins":b.stats.spins,"reopened":b.stats.reopened,
        "next":b.stats.probe.map(Forecast::report),
        "ren_coverage":b.stats.probe.filter(|_| t.policy.tactics.combo.enabled() && b.state.chain.streak > 0).map(Forecast::report)})
}

#[cfg(test)]
mod headroom_tests {
    use super::*;

    #[test]
    fn only_realized_rise_reduces_center_clearance() {
        let mut board = Board::default();
        board.0[0] = (1 << 20) - 1;
        board.0[4] = (1 << 12) - 1;
        assert_eq!(exposure(40, &board, 1, 0), 0);
        assert_eq!(exposure(40, &board, 4, 0), 240);
        assert_eq!(exposure(40, &board, 4, 1), 120);
        assert_eq!(exposure(0, &board, 4, 0), 0);
        board.0[5] = (1 << 19) - 1;
        assert_eq!(exposure(40, &board, 0, 0), 0);
    }
}
