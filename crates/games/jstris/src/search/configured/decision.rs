//! Re-rank only complete, legal branches. An attack projection never
//! authorizes an input, or makes the next unseen packet a current threat.
use super::*;
use aotaka_engine::decision::{self, Candidate, Enemy, Line, Read, Tracker};

/// At most two u8 attack totals. The simultaneous attack on the other side
/// and any not-yet-announced garbage are never included in this projection.
#[derive(Default, Clone, Copy)]
pub(super) struct Future {
    sent: u16,
    cancelled: u16,
}
impl Future {
    pub(super) fn add(self, lock: &simulation::Outcome) -> Self {
        let cancelled = lock.cancelled as u16;
        Self {
            sent: self.sent + (u16::from(lock.attack.total()) - cancelled),
            cancelled: self.cancelled + cancelled,
        }
    }
}

pub(super) struct Evidence<'a> {
    pub paths: &'a plan::Paths,
    pub garbage: u64,
}

impl Evidence<'_> {
    fn line(&self, t: &Turn<'_>, b: &Branch, a: &Root, rows: u64) -> Line {
        let lock = a.lock;
        let tactics = t.policy.tactics;
        let (depth, plan) = self.paths.first(b);
        // Use the same judge as the search, including PC replacement.
        // The diagnostic combo and chain components alone can be misleading
        // because a perfect clear overrides both even in a long chain.
        let mut chain = t.me.chain;
        let delta = |mut prior: crate::Chain| {
            let attack = prior.score(lock.lines as u8, lock.spin, lock.pc);
            i32::from(lock.raw) - i32::from(attack.total())
        };
        let ren_delta = if tactics.combo.enabled() {
            delta(crate::Chain { streak: 0, ..chain })
        } else {
            0
        };
        let chain_delta = delta(crate::Chain {
            b2b: false,
            ..chain
        });
        chain.score(lock.lines as u8, lock.spin, lock.pc);
        Line {
            depth,
            tail: Some(b.state.board),
            kind: plan.label(),
            slots: if !tactics.tspin.enabled() {
                0
            } else if t.policy.strategy.campaign.enabled {
                plan.slots()
            } else {
                a.slots
            },
            inputs: a.input_count(),
            dug: if tactics.dig.enabled() {
                (rows & self.garbage).count_ones()
            } else {
                0
            },
            due: if t.meter { t.me.due() } else { 0 },
            ren_delta,
            chain_delta,
            spin: if !tactics.tspin.enabled() || lock.spin == Spin::None {
                0
            } else {
                lock.lines
            },
            ren: if tactics.combo.enabled() {
                chain.streak
            } else {
                0
            },
            bank: u32::from(chain.b2b),
            future_sent: u32::from(b.future.sent),
            future_cancelled: u32::from(b.future.cancelled),
            // The Jstris search omits *all* risen rows from the tail board.
            future_rise: u32::from(b.rise),
            exclusive: lock.pc && t.pc && t.policy.strategy.pc_exclusive,
            // No Surge, and a scheduled lock interval is not an input time.
            ..Default::default()
        }
    }
}

/// A changed suggestion at the same lock starts from committed history.
/// Seat::confirm is the only place that adopts the updated tracker.
pub(super) fn observe(t: &Turn<'_>, obs: &Observation) -> Option<(Tracker, Read)> {
    if t.policy.decision.is_default() {
        return None;
    }
    let mut tracker = t.progress.tracker.clone();
    let enemy = obs
        .opponent
        .as_ref()
        .filter(|_| t.policy.binding().opponent)
        .map(|e| Enemy {
            board: Board(e.board.0.map(|c| c & threat::VISIBLE)),
            charge: None,
            at_ms: if t.policy.decision.adaptive && obs.opponent_offset_ms.is_some() {
                e.cadence.last_lock_ms()
            } else {
                None
            },
            pending: u64::from(e.due()) + e.delayed.iter().map(|&(n, _)| u64::from(n)).sum::<u64>(),
            b2b: e.chain.b2b,
            ren: e.chain.streak,
            held: e.held,
            visible_t: Some(e.queue.contains(&Piece::T)),
            // TBP permits a relative clock without a lock ordinal. Such
            // snapshots share the default first cadence, so use public
            // board/chain changes until a positive count is available.
            locks: obs
                .opponent_offset_ms
                .map(|_| e.cadence.locks() as u64)
                .filter(|&locks| locks > 0),
        });
    let read = tracker.observe(
        &t.policy.decision,
        &decision::Observation {
            own: t.me.board,
            ren: t.me.chain.streak,
            after_pc: t.progress.after_pc,
            enemy,
            wide: t.wide.then_some(t.policy.four_wide),
        },
    );
    Some((tracker, read))
}

/// Each width pass has its own visit totals, including the shared root
/// expansion once. Count legal children in this layer, not PC solver work.
pub(super) fn select(
    t: &Turn<'_>,
    read: &Read,
    rows: &[Branch],
    roots: &[Root],
    visits: &mut Vec<u32>,
    leader: usize,
    evidence: Evidence<'_>,
) -> (Branch, Option<Value>) {
    visits.resize(roots.len(), 0);
    let mut best: Vec<Option<&Branch>> = vec![None; roots.len()];
    for b in rows {
        visits[b.first] += 1;
        let slot = &mut best[b.first];
        if slot.is_none_or(|old| b.rank(t) < old.rank(t)) {
            *slot = Some(b);
        }
    }
    // Use the same representative for score, tactical proof, spike and
    // publication. Sibling branches cannot donate a better attack.
    let mut ranked: Vec<_> = best.into_iter().flatten().collect();
    ranked.sort_unstable_by_key(|b| (b.first != leader, b.rank(t)));
    let low = t.me.board.0.iter().all(|&col| col < 1 << 10);
    let due = if t.meter { t.me.due() } else { 0 };
    let facts: Vec<_> = ranked
        .iter()
        .map(|b| {
            let a = &roots[b.first];
            let lock = a.lock;
            let mut board = t.me.board;
            let rows = board.lock_rows(&a.cells);
            Candidate {
                line: if t.policy.decision.adaptive {
                    evidence.line(t, b, a, rows)
                } else {
                    Line::default()
                },
                board,
                rise: lock.rise,
                // Delayed packets are cancellable but cannot rise this lock.
                pending: u64::from(due.saturating_sub(lock.cancelled).saturating_sub(lock.rise)),
                incoming: u64::from(due),
                lines: lock.lines,
                sent: lock.sent(),
                cancelled: lock.cancelled,
                raw: u32::from(lock.raw),
                opening: low && b.proof & OPEN != 0,
                wide: t.wide && (b.channel.left.is_some() || b.proof & WIDE != 0),
                pc: lock.pc,
                score: i64::from(b.value),
                visits: visits[b.first],
                spike: b.spike,
                solvency: None,
                topout: false,
                forced: b.proof & t.force != 0,
                risk: u64::from(b.safety),
                tail_risk: 0,
                root: b.first,
            }
        })
        .collect();
    if let Some(pick) = decision::pick(&t.policy.decision, read, &facts) {
        let mut trace = pick.trace;
        if t.condition.strength > 0 {
            trace["conditioning"] = t.condition.report(ranked.iter().map(|b| {
                (
                    b.first,
                    roots[b.first].input.command(),
                    i64::from(b.value),
                    b.basis,
                )
            }));
        }
        (*ranked[pick.index], Some(trace))
    } else {
        (*ranked[0], None)
    }
}

pub(super) fn leader(
    ctx: &Turn<'_>,
    rows: &[Branch],
    baseline: Branch,
    proposed_root: Option<usize>,
) -> Branch {
    // Match the local input and its best complete continuation.
    // Preserve safety and every tactical proof, then let the ordinary
    // decision policy inspect the proposed leader as usual.
    proposed_root
        .filter(|&i| i != baseline.first)
        .and_then(|i| {
            rows.iter()
                .filter(|b| b.first == i)
                .min_by_key(|b| b.rank(ctx))
        })
        .filter(|b| b.safety == baseline.safety && b.proof == baseline.proof)
        .copied()
        .unwrap_or(baseline)
}
