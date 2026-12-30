//! Select only among complete, playable lines. The policy can change a
//! recommendation, never the input sequence or the referee's settlement.
use super::{
    Child, Control, Decision, Mode, Node, Position, Search, Tactic, Turn, bit, matches, safety,
};
use crate::planner::{decision::scenarios, projection};
use aotaka_engine::{
    decision::{Candidate, Line, Read, pick},
    features::peak,
    policy::{Tactics, four_wide},
};
use serde_json::Value;

#[derive(Default, Debug)]
pub(super) struct Arbitration {
    read: Option<Read>,
    trace: Option<Value>,
    pub(super) book: bool,
    // A visit is a survivor of one completed layer of this pass. The same
    // root can contribute several different continuations to the final beam.
    roots: Vec<(bool, String, u32)>,
    // Same root IDs as above. Only filled for adaptive comparisons.
    first: Vec<Line>,
}

impl Arbitration {
    pub(super) fn apply_veto(&self, t: &mut Tactics) {
        if let Some(r) = &self.read {
            if r.avoid_book() && t.opening != Mode::Force {
                t.opening = Mode::Off
            }
            if r.avoid_wide() && t.four_wide != Mode::Force {
                t.four_wide = Mode::Off
            }
        }
    }

    fn id(&self, t: &Turn) -> Option<usize> {
        self.roots
            .iter()
            .position(|(h, p, _)| *h == t.hold && p == &t.landing.path)
    }
}

// s2-bot-lab 21cf3aa, f14_compat/select.rs:2109–2125,2619,2855–2890.
// Visible-height debt is an amount-only warning; actual overflow and spawn
// legality were already tested in successors(). Never count a risen row twice.
fn solvency(t: &Turn, risen: u64, remaining: u64) -> (Option<i64>, bool) {
    if t.outcome.season != crate::Season::S2 {
        return (None, false);
    }
    let headroom = 20 - i64::from(peak(&t.landing.after.board));
    let immediate = headroom.saturating_sub(i64::try_from(risen).unwrap_or(i64::MAX));
    (
        Some(immediate.saturating_sub(i64::try_from(remaining).unwrap_or(i64::MAX))),
        immediate < 0,
    )
}
fn rows(n: u64) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

impl Control {
    pub(in crate::planner) fn begin(&mut self, read: Option<Read>) {
        // Disable priors and reservations as well as the final tie breaker.
        self.arbitration = Arbitration {
            read,
            ..Default::default()
        };
        self.arbitration.apply_veto(&mut self.tactics);
    }

    pub(super) fn record_visits(
        &mut self,
        nodes: &[Child<'_>],
        root: &Position,
        q: &[crate::Piece],
    ) {
        if self.arbitration.read.is_none() {
            return;
        }
        for n in nodes {
            let t = n.first();
            if let Some(i) = self.arbitration.id(t) {
                self.arbitration.roots[i].2 += 1;
                continue;
            }
            if self.policy.decision.adaptive {
                // A deeper child cannot introduce an unseen first input.
                // Bind the projected slots and chain deltas while its own
                // first-lock state is still available.
                debug_assert!(n.turns.prefix.is_empty());
                let first = self.first_lock(root, n, &q[n.cursor..]);
                self.arbitration.first.push(first);
            }
            self.arbitration
                .roots
                .push((t.hold, t.landing.path.clone(), 1));
        }
    }

    fn first_lock(&self, root: &Position, n: &Child<'_>, remaining: &[crate::Piece]) -> Line {
        let t = n.first();
        let o = &t.outcome;
        let lock = t.landing.lock;
        let active = self.active(root);
        let (ren_delta, chain_delta, due) = n.track.as_ref().map_or_else(
            || super::campaign::margins(root, t, active.combo.enabled()),
            |track| track.margins(),
        );
        let slots = n.track.as_ref().map_or_else(
            || {
                if active.tspin.enabled() && o.risen.is_empty() {
                    aotaka_engine::slots::project(&n.pos.field.board, n.pos.hold, remaining, 3)
                        .lines
                } else {
                    0
                }
            },
            |track| track.plan.slots(),
        );
        let inputs = t.landing.path.bytes().filter(|&k| k != b'.').count() + usize::from(t.hold);
        Line {
            kind: n.track.as_ref().map_or("", |track| track.plan.label()),
            inputs: inputs as u32,
            timing_ms: rows(u64::from(t.frame.saturating_sub(root.frame)) * 1000 / 60),
            dug: if active.dig.enabled() {
                lock.garbage_lines.into()
            } else {
                0
            },
            due: rows(due),
            released: rows(o.released),
            // S1 retains B2B eligibility without a numeric Surge balance.
            bank: match o.season {
                crate::Season::S1 => u32::from(o.b2b.is_some()),
                crate::Season::S2 => o.charge(),
            },
            slots,
            spin: if active.tspin.enabled() && lock.spin() != crate::Spin::None {
                lock.lines.into()
            } else {
                0
            },
            ren: if active.combo.enabled() {
                o.combo.map_or(0, |n| n.saturating_add(1))
            } else {
                0
            },
            ren_delta,
            chain_delta,
            exclusive: active.pc.enabled()
                && lock.perfect_clear
                && self.policy.strategy.pc_exclusive,
            ..Default::default()
        }
    }

    fn facts(
        &self,
        root: &Position,
        n: &Node,
        cfg: Search,
        pressure: [i64; 3],
    ) -> Option<Candidate> {
        let first = &n.turns[0];
        let o = &first.outcome;
        let incoming = root.duel.pending()[0];
        let risen = o.risen.iter().map(|p| p.lines).sum();
        let pending = incoming.saturating_sub(o.cancelled).saturating_sub(risen);
        let board = projection::project(first.landing.after, &o.risen, cfg, root.revealed)?.board;
        let (solvency, topout) = solvency(first, risen, pending);
        let root_id = self.arbitration.id(first)?;
        let (entry, tail) = safety(root, n);
        let pressure = (pressure.iter().sum::<i64>() + 3 * pressure.into_iter().min().unwrap()) / 6;
        // Keep recognising a well even if the opponent model disabled its
        // search bonus, so a surviving build can still be deprioritised.
        let wide = self.policy.tactics.four_wide.enabled()
            && (root.locks() < 14 || self.policy.four_wide.allow_midgame)
            && (n.evidence & bit(Tactic::FourWide) != 0
                || (risen == 0
                    && first.landing.lock.lines == 0
                    && four_wide(&board, self.policy.four_wide)
                        .is_some_and(|w| w.depth >= 2 && w.residue <= 6)));
        let line = if self.policy.decision.adaptive {
            let mut line = *self.arbitration.first.get(root_id)?;
            line.tail = Some(n.pos.field.board);
            line.depth = n.turns.len() as u32;
            // The projected final field already includes every materialized rise.
            for t in n.turns.iter().skip(1).take(2) {
                line.future_sent = line
                    .future_sent
                    .saturating_add(rows(t.outcome.sent.iter().sum()));
                line.future_cancelled = line
                    .future_cancelled
                    .saturating_add(rows(t.outcome.cancelled));
            }
            line
        } else {
            Line::default()
        };
        Some(Candidate {
            line,
            root: root_id,
            board,
            rise: 0,
            pending,
            incoming,
            lines: u32::from(first.landing.lock.lines),
            sent: rows(o.sent.iter().sum()),
            raw: rows(o.raw.iter().sum()),
            cancelled: rows(o.cancelled),
            opening: self.arbitration.book && n.evidence & bit(Tactic::Opening) != 0,
            wide,
            pc: first.landing.lock.perfect_clear,
            forced: n.evidence & self.mask(Mode::Force) != 0,
            risk: entry,
            tail_risk: tail,
            score: n.score + pressure.clamp(-500, 250),
            visits: self.arbitration.roots[root_id].2,
            spike: rows(
                n.turns
                    .iter()
                    .take_while(|t| {
                        if self.policy.decision.adaptive {
                            t.outcome.sent.iter().any(|&p| p > 0)
                        } else {
                            t.landing.lock.lines > 0
                        }
                    })
                    .flat_map(|t| t.outcome.sent.iter())
                    .sum(),
            ),
            solvency,
            topout,
        })
    }
}

impl Decision {
    pub(crate) fn decision_report(&self) -> Option<&Value> {
        self.control.as_ref()?.arbitration.trace.as_ref()
    }
    pub(super) fn arbitrate(
        &mut self,
        root: &Position,
        beam: &[Node],
        cfg: Search,
        leader: usize,
    ) -> usize {
        let Some(c) = self.control.as_mut() else {
            return leader;
        };
        let Some(read) = c.arbitration.read.as_ref() else {
            return leader;
        };
        if self.fallback || cfg.expired() {
            return leader;
        }
        let mut lines = Vec::with_capacity(beam.len());
        for (i, n) in beam.iter().enumerate() {
            if cfg.expired() {
                return leader;
            }
            let pressure = if let (Some(enemy), Some(at)) = (self.opponent, self.reply_frames)
                && (c.unconditional_response || crate::attack::charge(root.b2b()) > 0)
            {
                scenarios(root, &n.turns, enemy, at)
            } else {
                [0; 3]
            };
            let Some(facts) = c.facts(root, n, cfg, pressure) else {
                return leader;
            };
            lines.push((i, pressure, facts));
        }
        // Preserve the result of the ordinary, mode and forced selectors as
        // rank zero, then compare the remaining complete lines in score order.
        lines.sort_by_key(|(i, _, f)| (*i != leader, std::cmp::Reverse(f.score)));
        let facts: Vec<_> = lines.iter().map(|(_, _, f)| *f).collect();
        let Some(choice) = pick(&c.policy.decision, read, &facts) else {
            return leader;
        };
        if cfg.expired() {
            return leader;
        }
        let (i, pressure, _) = lines[choice.index];
        let mut trace = choice.trace;
        if c.condition.strength > 0 {
            trace["conditioning"] = c.condition.report(lines.iter().map(|(index, _, facts)| {
                let n = &beam[*index];
                let turn = &n.turns[0];
                (
                    facts.root,
                    crate::record::command(turn.hold, &turn.landing.path),
                    n.score,
                    n.basis,
                )
            }));
        }
        if let Some(details) = trace.get_mut("adaptive") {
            details["origin"] = Value::from(c.reason);
        }
        if let Some(rows) = trace
            .get_mut("adaptive")
            .and_then(|v| v.get_mut("rows"))
            .and_then(Value::as_array_mut)
        {
            for row in rows {
                if let Some((hold, path, _)) = row["root"]
                    .as_u64()
                    .and_then(|root| c.arbitration.roots.get(root as usize))
                {
                    row["input"] = Value::String(crate::record::command(*hold, path));
                }
            }
        }
        if cfg.expired() {
            return leader;
        }
        c.arbitration.trace = Some(trace);
        if i != leader {
            let n = &beam[i];
            c.selected = n.evidence;
            c.solver_selected = c.solver.first().is_some_and(|h| matches(h, &n.turns[0]));
            c.reason = "decision";
            self.select_line(n, pressure);
        }
        i
    }
}

#[cfg(test)]
mod adaptive;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Duel, Packet, Piece::*, Season, configured};
    use aotaka_engine::policy::Rules;

    #[test]
    fn s2_rescue_selects_a_playable_first_turn_without_charging_the_rise_twice() {
        let mut p = configured::defaults("immediate", Rules::TetrioS2).unwrap();
        p.decision.solvency = true;
        p.decision.topout = true;
        p.search.depth = 1;
        let mut cfg = Search::default();
        let mode = configured::bind(&p, &mut cfg).unwrap();
        let q = [I, O, J, S, L, T];
        // On the taller line, an I on the wall breaches row twenty. In the
        // second case even the low lines still owe two delayed rows.
        for (lines, reason) in [(8, "solvency"), (10, "topout")] {
            let mut pos = Position {
                duel: Duel::for_season(Season::S2),
                frame: 99,
                ..Default::default()
            };
            pos.field.board.0[0] = (1 << 12) - 1;
            pos.duel.players[0].queue.push_back(Packet {
                frame: 0,
                index: 0,
                lines,
            });
            let mut c = Control::new(&pos, &p, cfg, mode, None);
            c.begin(Some(Read::default()));
            let mut beam = Vec::new();
            pos.successors(&q, cfg, |next, t| {
                if t.hold {
                    return;
                }
                c.arbitration.roots.push((false, t.landing.path.clone(), 1));
                beam.push(Node {
                    pos: next,
                    track: None,
                    cursor: t.consumed,
                    basis: Default::default(),
                    gain: 0,
                    on_route: false,
                    evidence: 0,
                    score: i64::from(peak(&t.landing.after.board)),
                    turns: vec![t],
                });
            });
            beam.sort_by_key(|n| std::cmp::Reverse(n.score));
            let mut d = Decision {
                mode,
                control: Some(c),
                ..Default::default()
            };
            let i = d.choose(&pos, &beam, cfg, None);
            let trace = d.decision_report().unwrap();
            assert_eq!(trace["reason"], reason, "{trace}");
            assert_ne!(i, 0);
            let t = &d.alternatives[d.selected].first;
            assert_eq!(t, &beam[i].turns[0]);
            assert_eq!(peak(&beam[i].pos.field.board), 20);
            assert_eq!(beam[i].pos.duel.pending()[0], lines - 8);
            assert_eq!(solvency(t, 8, lines - 8), (Some(8 - lines as i64), false));
            assert_eq!(
                pos.play_path(&q, false, &t.landing.path, cfg).as_ref(),
                Some(t)
            );
        }
        p.rules = Rules::TetrioS1;
        assert!(configured::validate(&p).is_err());
    }
}
