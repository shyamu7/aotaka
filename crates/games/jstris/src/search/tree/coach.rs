//! Re-score strong alternatives in matched, hypothetical futures. No arena RNG.
use super::*;
use crate::supply::{Bag, Stream};
use serde_json::{Value, json};

const STYLES: [&str; 5] = ["火力", "连击", "防守", "蓄力", "均衡"];
#[derive(Default)]
pub(crate) struct Coach {
    pub report: Value,
    pub warm: bool,
    previous: Option<(Board, [Piece; 6], Option<Piece>)>,
    expected: [Option<Board>; 5],
    evidence: [i32; 5],
    forecast: Value,
    lines: [[u8; 4]; 6],
    quiet: [[bool; 4]; 6],
    weights: [u32; 6],
    cadence: crate::Cadence,
    warmed: Option<(Board, [Piece; 6], Option<Piece>, String)>,
}

// Each hypothesis scores legal moves differently. Evaluate the actual first
// board only when the opponent advances, not when we ask again for a suggestion.
impl Coach {
    pub fn predict(&mut self, enemy: Option<&View>, period: u32, w: &Weights) -> [u8; 3] {
        if self.warm {
            return [0; 3];
        }
        self.lines = [[0; 4]; 6];
        self.quiet = [[false; 4]; 6];
        self.forecast = Value::Null;
        let Some(v) = enemy else {
            self.previous = None;
            return [0; 3];
        };
        self.cadence = v.cadence;
        let key = (v.board, v.queue, v.held);
        if let Some(old) = self.previous
            && old != key
            && (old.1[1..] == v.queue[..5] || (old.2.is_none() && old.1[2..] == v.queue[..4]))
        {
            for (rating, predicted) in self.evidence.iter_mut().zip(self.expected) {
                let error = predicted.map_or(24, |b| {
                    b.0.iter()
                        .zip(v.board.0)
                        .map(|(a, b)| (a ^ b).count_ones() as i32)
                        .sum::<i32>()
                        .min(24)
                });
                *rating = (*rating * 7 + 10 * error + 4) / 8;
            }
        }
        self.previous = Some(key);
        // Keep the deeper original beam as an anchor for total pressure.
        self.weights[..5].copy_from_slice(&self.evidence.map(|e| 1000 / (10 + e as u32)));
        self.weights[5] = self.weights[..5].iter().sum::<u32>() / 3;
        let projection = super::project(v, w);
        self.lines[5][..3].copy_from_slice(&projection.sends);
        self.quiet[5][..3].copy_from_slice(&projection.quiet);
        let total = self.weights.iter().sum::<u32>();
        for k in 0..5 {
            let mut state = initial(v);
            let mut packets = meter(v, k);
            self.expected[k] = None;
            for t in 0..4 {
                let best = options(state, v, w, false)
                    .into_iter()
                    .filter_map(|m| {
                        let mut copy = packets.clone();
                        let (s, sent) = apply(&m, &mut copy, START + v.cadence.elapsed(t), v)?;
                        let h = heights(&s.board);
                        let bonus = match k {
                            0 => 130 * i32::from(sent) + 80 * i32::from(s.chain.b2b),
                            1 => 190 * s.chain.streak.min(8) as i32,
                            2 => {
                                -95 * h[3..7].iter().max().unwrap()
                                    - 60 * copy.pending().min(40) as i32
                            }
                            3 => {
                                if t == 0 {
                                    100 * i32::from(
                                        s.held == Some(Piece::I) || s.held == Some(Piece::T),
                                    ) - 30 * i32::from(sent)
                                } else {
                                    145 * i32::from(sent)
                                }
                            }
                            _ => 0,
                        };
                        Some((m.prior + bonus, s, copy, sent))
                    })
                    .max_by_key(|m| m.0);
                let Some((_, s, m, n)) = best else { break };
                if t == 0 {
                    self.expected[k] = Some(s.board)
                }
                state = s;
                packets = m;
                self.lines[k][t] = n;
                self.quiet[k][t] = state.chain.streak == 0;
            }
        }
        // The reference beam has no fourth-ply output. Exclude it for that window.
        let mut pressure = [0i32; 3];
        let mut sums = [(0i32, 0u32); 6];
        let mut windows = Vec::new();
        for t in 0..4 {
            let ms = v.cadence.rounded() + v.cadence.elapsed(t);
            let bucket = if period == v.cadence.rounded() {
                t
            } else {
                ((ms - 1) / period) as usize
            };
            let mass = if t == 3 {
                total - self.weights[5]
            } else {
                total
            };
            let (mut hits, mut sum, mut peak) = (0, 0, 0);
            for (i, (&line, &weight)) in self.lines.iter().zip(&self.weights).enumerate() {
                if line[t] > 0 {
                    hits += weight;
                }
                sum += u32::from(line[t]) * weight;
                peak = peak.max(line[t]);
                if let Some(target) = pressure.get_mut(bucket) {
                    *target += i32::from(line[t]) * weight as i32;
                    sums[i].0 += i32::from(line[t]);
                    sums[i].1 = weight;
                }
            }
            windows.push(
                json!({"ms":ms,"pct":100*hits/mass,"mean":sum as f64/mass as f64,"max":peak}),
            );
        }
        let best = self.weights[..5].iter().max().unwrap();
        let label = if self.weights[..5].iter().filter(|x| *x == best).count() == 1 {
            STYLES[self.weights.iter().position(|x| x == best).unwrap()]
        } else {
            "未确定"
        };
        self.forecast = json!({"style":label,"weights":self.weights,"windows":windows});
        let mut out = pressure.map(|n| ((n as u32 + total / 2) / total) as u8);
        if sums.iter().all(|(_, weight)| *weight == 0) {
            return out;
        }
        // Reconcile independent rounding with the median total pressure.
        sums.sort_unstable();
        let mut acc = 0;
        let median = sums
            .into_iter()
            .find(|(_, w)| {
                acc += w;
                acc * 2 >= total
            })
            .unwrap()
            .0;
        let mut diff = median - out.iter().copied().map(i32::from).sum::<i32>();
        while diff != 0 {
            let index = (0..3)
                .filter(|&i| diff > 0 || out[i] > 0)
                .max_by_key(|&i| diff.signum() * (pressure[i] - i32::from(out[i]) * total as i32))
                .unwrap();
            out[index] = (i32::from(out[index]) + diff.signum()) as u8;
            diff -= diff.signum();
        }
        out
    }
}

fn sample_queue(v: &View, index: usize) -> [Piece; 19] {
    let mut queue = [Piece::I; 19];
    queue[..6].copy_from_slice(&v.queue);
    let mut bag = v.bag;
    let mut rng = Stream(3059 + index as u64);
    for piece in &mut queue[6..] {
        if bag.draws().next().is_none() {
            bag = Bag::remaining(&[
                Piece::I,
                Piece::O,
                Piece::T,
                Piece::J,
                Piece::L,
                Piece::S,
                Piece::Z,
            ]);
        }
        let n = bag.draws().count();
        *piece = bag.draws().nth(rng.below(n as u64)).unwrap();
        bag.reveal(*piece);
    }
    queue
}

fn structure(s: State, visible: &[Piece]) -> i32 {
    let h = heights(&s.board);
    let (well, &low) = h.iter().enumerate().min_by_key(|(_, v)| **v).unwrap();
    let floor = h
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != well)
        .map(|(_, v)| *v)
        .min()
        .unwrap();
    let depth = floor - low;
    let ready = |p| s.held == Some(p) || visible.contains(&p);
    let mut score = if matches!(well, 0 | 2 | 3 | 6 | 7 | 9) && depth >= 2 {
        32
    } else {
        0
    };
    if !ready(Piece::I) {
        score -= 55 * (depth - 3).max(0);
    }
    if ready(Piece::T) {
        if let Some((b, 2)) = cavity(&s.board, &h) {
            score += 65;
            if matches!(cavity(&b, &heights(&b)), Some((_, 2)))
                || triple(&b, moves::Rotations::Quarter).is_some()
            {
                score += 90
            }
        } else if let Some(after) = triple(&s.board, moves::Rotations::Quarter) {
            score += 55;
            if matches!(cavity(&after, &heights(&after)), Some((_, 2))) {
                score += 85;
            }
        }
    }
    score
}

#[derive(Default)]
struct Trial {
    value: i32,
    depth: usize,
    sent: i32,
    burst: i32,
    ren: u32,
    pcs: u32,
    dug: u32,
    received: u32,
    path: Vec<&'static str>,
    nodes: usize,
}

struct Scenario<'a> {
    me: &'a View,
    w: &'a Weights,
    sample: usize,
    horizon: usize,
    attacks: [u8; 4],
    quiet: [bool; 4],
    cadence: crate::Cadence,
    first_ms: u32,
}
impl Scenario<'_> {
    fn run(&self, action: &str) -> Trial {
        let mut trial = Trial::default();
        let mut s = initial(self.me);
        let mut packets = meter(self.me, self.sample);
        let q = sample_queue(self.me, self.sample);
        let mut history = [0; 4];
        let mut last_spin = None;
        let mut sequence = 0;
        let mut incoming = 0;
        let mut garbage = 0u64;
        for y in 0..40 {
            if s.board.0.iter().filter(|c| (*c >> y) & 1 == 1).count() != 9 {
                break;
            }
            garbage |= 1 << y;
        }
        let mut counter = threat::Credit::default();
        let times = std::array::from_fn(|i| self.first_ms + self.cadence.elapsed(i));
        let mut pc_route = Vec::new();
        let mut pc_start = 0;
        for t in 0..self.horizon {
            let elapsed = self.me.cadence.elapsed(t);
            let mut receive = |time: u32, m: &mut Meter, c: &mut threat::Credit| {
                while incoming < 4 && times[incoming] <= time {
                    let n = self.attacks[incoming];
                    let net = c.receive(incoming, n);
                    if net > 0 {
                        m.push(
                            START + times[incoming],
                            net,
                            (self.sample + 3 * incoming) % 10,
                        );
                    }
                    incoming += 1;
                }
            };
            if elapsed > 0 {
                receive(elapsed - 1, &mut packets, &mut counter);
            }
            let mut best = None;
            let end = (s.cursor + 6).min(q.len());
            // A projected clear opens a new PC cycle. Try it only with
            // the six pieces visible at that hypothetical turn.
            if !ATTACK
                && trial.pcs > 0
                && packets.pending() == 0
                && pc_route.is_empty()
                && t + 2 < self.horizon
                && s.board != Board::default()
                && s.board.0.iter().all(|c| *c < 16)
            {
                pc_start = s.cursor;
                pc::with_route(
                    &s.board,
                    &q[s.cursor..end],
                    s.held,
                    (end - s.cursor - usize::from(s.held.is_none())).min(self.horizon - t),
                    &mut trial.nodes,
                    Some(pc::Limits {
                        rotations: moves::Rotations::Quarter,
                        ceiling: 4,
                        deadline: None,
                        clear_from: usize::MAX,
                    }),
                    &mut pc_route,
                );
                pc_route.reverse();
            }
            let target = pc_route.pop();
            for (swap, after, p, has_t) in choices(s, &q[..end]) {
                if t == 0 && swap != action.starts_with('S') {
                    continue;
                }
                let mut visit = |cells: [(u8, u8); 4], spin| {
                    trial.nodes += 1;
                    let (mut child, gain, raw, rows) =
                        transition_at(after, p, &cells, spin, self.w, 0, 0);
                    let mut m = packets.clone();
                    let sent = m.cancel(raw as u8);
                    let (rise, overflow) = m.insert(&mut child.board, START + elapsed, rows != 0);
                    if overflow || !moves::can_spawn(&child.board, q[child.cursor]) {
                        return;
                    }
                    let h = heights(&child.board);
                    let exposed = h[3..7].iter().max().unwrap() + m.pending().min(40) as i32;
                    let dug = (rows & garbage).count_ones();
                    let line = rows.count_ones();
                    let label = match (child.board == Board::default(), spin, line) {
                        (true, _, _) => "PC",
                        (_, Spin::Full, 2) => "TSD",
                        (_, Spin::Full, 3) => "TST",
                        (_, _, 4) => "四消",
                        (_, _, 0) => "铺场",
                        _ if dug > 0 => "挖掘",
                        _ => "消行",
                    };
                    let matches = target.is_some_and(|(b, h, c)| {
                        b == child.board && h == child.held && c + pc_start == child.cursor
                    });
                    let rank = gain
                        + 1000 * i32::from(matches && m.pending() == 0)
                        + evaluate(&child, has_t, self.w)
                        + 60 * i32::from(sent)
                        + 55 * dug as i32
                        + 20 * child.chain.streak.min(10) as i32
                        - 100 * (exposed - 13).max(0);
                    if best.as_ref().is_none_or(
                        |(old, ..): &(i32, State, Meter, u8, u32, u64, &str)| rank > *old,
                    ) {
                        best = Some((rank, child, m, sent, rise, rows, label));
                    }
                };
                if t == 0 {
                    if let Some(mv) = moves::replay(&s.board, p, &action[1..]) {
                        visit(mv.cells, mv.spin);
                    }
                } else {
                    moves::for_each_lock(&s.board, p, visit);
                }
            }
            let Some((_, next, m, sent, rise, rows, label)) = best else {
                trial.value -= 8000;
                break;
            };
            if target.is_some_and(|(b, h, c)| {
                b != next.board || h != next.held || c + pc_start != next.cursor
            }) {
                pc_route.clear();
            }
            packets = m;
            receive(elapsed, &mut packets, &mut counter);
            counter.send(sent, threat::release(elapsed, &times, &self.quiet));
            trial.dug += (garbage & rows).count_ones();
            let mut mask = rows;
            while mask != 0 {
                let y = 63 - mask.leading_zeros();
                let low = (1u64 << y) - 1;
                garbage = (garbage & low) | ((garbage >> 1) & !low);
                mask ^= 1 << y;
            }
            garbage = (garbage << rise) | ((1u64 << rise) - 1);
            trial.received += rise;
            if matches!(label, "TSD" | "TST") {
                if matches!(
                    (last_spin, label),
                    (Some("TSD"), "TSD" | "TST") | (Some("TST"), "TSD")
                ) {
                    sequence += 1;
                }
                last_spin = Some(label);
            } else if rows != 0 {
                last_spin = None;
            }
            trial.depth += 1;
            trial.sent += i32::from(sent);
            history[t % 4] = i32::from(sent);
            trial.burst = trial.burst.max(history.iter().sum());
            trial.ren = trial.ren.max(next.chain.streak);
            trial.pcs += u32::from(label == "PC");
            if t < 6 {
                trial.path.push(label);
            }
            s = next;
        }
        trial.value += trial.sent * 55
            + sequence * 80
            + trial.burst * 32
            + trial.dug as i32 * 35
            + trial.pcs as i32 * 110
            + 18 * trial.ren.min(10) as i32
            + nnue::long_value(s)
            + structure(s, &q[s.cursor..(s.cursor + 6).min(q.len())])
            + evaluate(&s, false, self.w) / 6
            - 60 * packets.pending().min(40) as i32;
        trial
    }
}

impl Coach {
    pub fn review(
        &mut self,
        p: &mut live::Planner,
        v: &View,
        original: &str,
        w: &Weights,
    ) -> Option<String> {
        if self.warm {
            self.warmed = Some((v.board, v.queue, v.held, original.into()));
            return None;
        }
        let risk = heights(&v.board)[3..7].iter().max().unwrap()
            + v.due().min(40) as i32
            + p.last_threat.iter().copied().map(i32::from).sum::<i32>() / 2;
        let urgent = risk >= 12 || v.chain.streak >= 3;
        let horizon = if v.cadence.rounded() < 120 {
            10
        } else if urgent {
            15
        } else {
            12
        };
        let count = if v.cadence.rounded() < 120 {
            2
        } else if urgent {
            8
        } else {
            5
        };
        let mut candidates = vec![(original.to_string(), 0)];
        let base = p.roots.first().map_or(0, |(n, _)| n.score);
        for (n, a) in p.roots.iter().take(if urgent { 4 } else { 3 }) {
            if a != original {
                candidates.push((a.clone(), (n.score - base).max(-600)));
            }
        }
        // Explicitly keep attack, continuation and excavation alternatives
        // even if all three highest beam scores favor the same style.
        for key in 0..4 {
            if let Some((n, a)) = p
                .roots
                .iter()
                .filter(|(n, _)| n.route.priorities()[key] != 0)
                .max_by_key(|(n, _)| (n.route.priorities()[key], n.score))
                && !candidates.iter().any(|(b, _)| b == a)
            {
                candidates.push((a.clone(), (n.score - base).max(-750)));
            }
        }
        let book = if v.delayed.is_empty() {
            book::lookup(v)
        } else {
            None
        };
        let prepared = self
            .warmed
            .take()
            .filter(|(b, q, h, _)| (*b, *q, *h) == (v.board, v.queue, v.held))
            .map(|(_, _, _, a)| a);
        for (a, prior) in [(book.as_ref(), -70), (prepared.as_ref(), -140)] {
            if let Some(a) = a
                && !candidates.iter().any(|(b, _)| b == a)
            {
                let piece = if a.starts_with('S') {
                    v.held.unwrap_or(v.queue[1])
                } else {
                    v.queue[0]
                };
                if moves::replay(&v.board, piece, &a[1..]).is_some() {
                    candidates.push((a.clone(), prior));
                }
            }
        }
        let mut best = None;
        let mut score = None;
        let mut baseline_losses = 0;
        let mut work = 0;
        for (action, prior) in &candidates {
            let mut trials = Vec::new();
            for i in 0..count {
                if p.expired() {
                    return None;
                }
                let mut rank =
                    (2 * i + 1) as u32 * self.weights.iter().sum::<u32>() / (2 * count as u32);
                let k = self
                    .weights
                    .iter()
                    .position(|&w| {
                        if rank < w {
                            true
                        } else {
                            rank -= w;
                            false
                        }
                    })
                    .unwrap_or(4);
                let trial = Scenario {
                    me: v,
                    w,
                    sample: i,
                    horizon,
                    attacks: self.lines[k],
                    quiet: if p.schedule.known {
                        self.quiet[k]
                    } else {
                        [false; 4]
                    },
                    cadence: self.cadence,
                    first_ms: if p.schedule.known {
                        p.schedule.times[0]
                    } else {
                        self.cadence.rounded().saturating_sub(v.cadence.rounded())
                    },
                }
                .run(action);
                work += trial.nodes;
                trials.push(trial);
            }
            let avg = trials.iter().map(|t| t.value).sum::<i32>() / count as i32;
            let worst = trials.iter().map(|t| t.value).min()?;
            let value = prior + avg / 3 + worst / if urgent { 5 } else { 12 };
            // A greedy rollout is weaker than the beam. With no opponent
            // observation only override it for a clear survival advantage.
            let losses = trials.iter().filter(|t| t.depth < horizon).count();
            if action == original {
                baseline_losses = losses;
            } else if losses > baseline_losses
                || (self.forecast.is_null() && losses + 2 > baseline_losses)
                || (risk >= 14 && losses == baseline_losses)
            {
                continue;
            }
            let rank = (Reverse(losses), value);
            if score.is_none_or(|old| rank > old) {
                score = Some(rank);
                best = Some((action, trials));
            }
        }
        let (choice, mut trials) = best?;
        trials.sort_by_key(|t| t.value);
        let typical = &trials[count / 2];
        let failures = trials.iter().filter(|t| t.depth < horizon).count();
        let intent = if risk >= 14 || failures > 0 {
            "保命"
        } else if typical.pcs > 0 {
            "全消"
        } else if typical.ren >= 5 {
            "连击"
        } else if typical.dug >= 3 {
            "挖掘"
        } else if typical.received > 0 && risk < 10 {
            "接收反击"
        } else if typical.burst >= 7 {
            "集中攻击"
        } else if book.as_ref() == Some(choice) {
            "定式"
        } else {
            "铺场"
        };
        p.info.0 += work;
        if p.schedule.known
            && let Some(windows) = self.forecast["windows"].as_array_mut()
        {
            for (t, window) in windows.iter_mut().enumerate() {
                window["ms"] = json!(p.schedule.times[0] + self.cadence.elapsed(t));
            }
        }
        self.report = json!({"enemy":self.forecast,"risk":risk,"intent":intent,"samples":count,
            "failures":failures,"horizon":horizon,"path":typical.path,"burst":typical.burst,
            "ren":typical.ren,"dug":typical.dug,"pcs":typical.pcs,"net":typical.sent,
            "pc_samples":trials.iter().filter(|t|t.pcs>0).count(),
            "candidates":candidates.len(),"prepared":prepared.is_some(),"reused":p.graph.reused});
        Some(choice.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Piece::*;
    fn view() -> View {
        View {
            rotations: Default::default(),
            board: Board::default(),
            queue: [I, O, T, L, J, S],
            held: None,
            chain: Chain::default(),
            bag: Bag::remaining(&[Z]),
            packets: vec![],
            cadence: 500u32.into(),
            delayed: vec![],
        }
    }
    #[test]
    fn future_samples_respect_the_visible_bag() {
        for i in 0..10 {
            let q = sample_queue(&view(), i);
            assert_eq!(q[..6], view().queue);
            assert_eq!(q[6], Z);
            assert_eq!(q[7..14].iter().collect::<HashSet<_>>().len(), 7);
        }
    }
    #[test]
    fn independent_clocks_and_no_stale_forecast() {
        let mut v = view();
        v.board = Board([15; 10]);
        v.board.0[0] = 0;
        let w = Weights::default();
        let mut model = Coach::default();
        let out = model.predict(Some(&v), 250, &w);
        assert_eq!(out[0], 0);
        assert!(out[1] > 0);
        assert_eq!(model.forecast["windows"][0]["ms"], 500);
        assert_eq!(model.predict(Some(&v), 100, &w), [0; 3]);
        assert_eq!(model.evidence, [0; 5]);
        v.queue.rotate_left(1);
        v.board = Board([1, 1, 1, 1, 0, 0, 0, 0, 0, 0]);
        model.predict(Some(&v), 500, &w);
        assert!(model.evidence.iter().any(|&e| e > 0));
        assert_eq!(model.predict(None, 500, &w), [0; 3]);
        assert!(model.forecast.is_null());
    }
    #[test]
    fn exact_pc_and_fresh_preparation() {
        let mut v = view();
        v.board = Board([15; 10]);
        v.board.0[0] = 0;
        let mut p = live::Planner::new(live::Style::Coach, Weights::default());
        p.coach.warm = true;
        p.choose(v.clone(), None, None).unwrap();
        p.coach.warm = false;
        let a = p.choose(v.clone(), None, None).unwrap();
        assert_eq!(p.coach.report["prepared"], true);
        assert_eq!(p.coach.report["pc_samples"], p.coach.report["samples"]);
        assert!(moves::replay(&v.board, I, &a[1..]).is_some());
        p.coach.warm = true;
        p.choose(v.clone(), None, None).unwrap();
        v.board = Board::default();
        p.coach.warm = false;
        p.choose(v, None, None).unwrap();
        assert_eq!(p.coach.report["prepared"], false);
    }
}
