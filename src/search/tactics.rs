//! Path-dependent tactics. Only the ordinary move generator creates edges.
//! None of this history belongs in the shared position cache.
use super::*;
use live::View;

// A contiguous run of single-gap rows may also be a player-built well.
// Track only rows visible at the root, never the holes of future packets.
fn bands(b: &Board) -> (u8, u8) {
    let mut gap = None;
    let mut len = 0;
    let mut first = 0;
    for y in 0..40 {
        let mut open = (0..10).filter(|&x| !b.occupied(x, y));
        let Some(x) = open.next() else { break };
        if open.next().is_some() {
            break;
        }
        if gap != Some(x) && gap.is_some() {
            if first != 0 {
                break;
            }
            first = len;
        }
        len += 1;
        gap = Some(x);
    }
    // The top run is encountered first when digging from above.
    (len, len - first)
}

fn eta(held: Option<Piece>, q: &[Piece], piece: Piece) -> i32 {
    if held == Some(piece) {
        return 0;
    }
    // An empty hold can immediately take the next visible piece.
    q.iter()
        .position(|&p| p == piece)
        .map_or(7, |n| n.saturating_sub(usize::from(held.is_none())) as i32)
}

// A local four-wide needs walls (or the edge) and a mostly filled
// outside. Its value must eventually be realized by legal clears.
fn four_wide(h: &[i32; 10]) -> u8 {
    let mut best = 0;
    for x in 0..=6 {
        let wall = h[..x].iter().chain(&h[x + 4..]).copied().min().unwrap();
        let bottom = *h[x..x + 4].iter().min().unwrap();
        let high = *h[x..x + 4].iter().max().unwrap();
        if high - bottom <= 3 && wall > high && wall >= bottom + 3 {
            best = best.max((wall - bottom).min(6) as u8);
        }
    }
    best
}

pub(super) fn app_window(board: &Board, pending: u32, streak: u32, threat: [u8; 3]) -> bool {
    let pressure = pending.saturating_add(threat.into_iter().map(u32::from).sum::<u32>());
    streak < 3 && safety_margin(board, pressure) >= 4
}

// Restrict the adjustment to low pressure. Only a real clear can
// earn credit, and cancelling a line counts just like sending one.
pub(super) fn efficiency(before: &State, after: &State, piece: Piece, rows: u64, sent: i32) -> i32 {
    let margin = safety_margin(&after.board, after.pending);
    if margin == 0 || before.chain.streak >= 3 {
        return 0;
    }
    let n = rows.count_ones() as i32;
    let raw = if n == 0 {
        0
    } else {
        sent + (before.pending - after.pending) as i32
    };
    let mut bonus = 0;
    if n > 0 {
        bonus += 45 * raw - 18 * n;
        if before.chain.b2b && !after.chain.b2b {
            bonus -= 25;
        }
        if after.chain.b2b && before.chain.b2b {
            bonus += 15;
        }
    }
    if piece == Piece::T && (n == 0 || !after.chain.b2b) {
        bonus -= 15;
    }
    bonus * margin / 6
}

// Only a clear can consume queued lines by cancellation. A non-clear
// removes due packets from the forecast because they have risen instead.
pub(super) fn cancel_cost(before: &State, after: &State, rows: u64) -> i32 {
    if rows == 0 || before.pending <= after.pending {
        return 0;
    }
    let room = safety_margin(&before.board, before.pending).min(5);
    230 * (before.pending - after.pending) as i32 * room / 5
}

pub(super) fn urgent(v: &View, forecast: [u8; 3]) -> bool {
    let h = heights(&v.board);
    let center = *h[3..7].iter().max().unwrap();
    let soon = v
        .delayed
        .iter()
        .filter(|(_, ms)| *ms <= v.period * 2)
        .map(|&(n, _)| n as i32)
        .sum::<i32>();
    let exposure =
        center + v.due() as i32 + soon + forecast.iter().map(|&n| n as i32).sum::<i32>() / 2;
    let (rows, top) = bands(&v.board);
    exposure >= 12
        || (exposure >= 8 && (rows > top || buried_entry(&v.board) >= 3))
        || (rows >= 4 && exposure >= 9 && eta(v.held, &v.queue, Piece::I) > 2)
}

#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct Route {
    rows: u8,
    top: u8,
    dug: u8,
    first_dig: u8,
    switch: u8,
    run: u8,
    longest: u8,
    prefix: u8,
    wide: u8,
    wide_clears: u8,
    net: u8,
    cancelled: u8,
    burst: u8,
    last_send: u8,
    counter: u8,
    incoming: u8,
    risen: u8,
    danger: u8,
    pc: u8,
    witness: bool,
    spins: u8,
}

pub(super) struct Edge<'a> {
    pub weights: &'a Weights,
    pub ply: usize,
    pub rows: u64,
    pub piece: Piece,
    pub sent: i32,
    pub queue: &'a [Piece],
    pub deferred: u32,
    pub pressure: i32,
    pub threat: [u8; 3],
    pub spin: Spin,
    pub protect: bool,
    pub target: Option<&'a pc::Step>,
}

impl Route {
    pub(super) fn start(board: &Board) -> Self {
        let (rows, top) = bands(board);
        Self {
            rows,
            top,
            wide: four_wide(&heights(board)),
            witness: true,
            ..Self::default()
        }
    }
    // Cached edges cannot see prior rises. Reprice only empty-surface
    // clears using the ordinary chain table, without a perfect clear.
    pub(super) fn correct_clear(
        self,
        before: &State,
        mut after: State,
        gain: i32,
        sent: i32,
        rows: u64,
        spin: Spin,
    ) -> (State, i32, i32) {
        if self.risen == 0 || after.board != Board::default() {
            return (after, gain, sent);
        }
        let mut chain = before.chain;
        let raw = i32::from(chain.score(rows.count_ones() as u8, spin, false).total());
        let cancelled = before.pending.min(raw as u32);
        after.pending = before.pending - cancelled;
        (
            after,
            165 * raw + 40 * cancelled as i32,
            raw - cancelled as i32,
        )
    }
    pub(super) fn protected(self) -> bool {
        self.witness || self.spins > 1 || self.pc > 0
    }
    pub(super) fn priorities(self) -> [i32; 4] {
        [
            self.burst.into(),
            self.prefix.into(),
            self.dug.into(),
            -i32::from(self.pc),
        ]
    }
    pub(crate) fn report(self) -> serde_json::Value {
        serde_json::json!({"prefix":self.prefix,"longest":self.longest,"dig_at":self.first_dig,
            "next_band_at":self.switch,"dug":self.dug,"net":self.net,"cancel":self.cancelled,
            "two_lock_burst":self.burst,"pc_at":self.pc,"four_wide":self.wide,"wide_clears":self.wide_clears,"risk":self.danger})
    }
    fn dig(&mut self, mask: u64, turn: u8) -> u8 {
        let count = |n: u8| (mask & ((1u64 << n) - 1)).count_ones() as u8;
        let dug = count(self.rows);
        if dug > 0 {
            if self.dug == 0 {
                self.first_dig = turn;
            }
            self.dug += dug;
            let below = count(self.rows - self.top);
            if below > 0 && self.switch == 0 {
                self.switch = turn;
            }
            self.top -= dug - below;
            self.rows -= dug;
        }
        dug
    }
    // Forecast one possible exchange independently of the real FIFO.
    // Previous sends can absorb a reply. Simultaneous sends cross.
    fn exchange(&mut self, enemy: u8, sent: u8) -> u8 {
        let left = enemy.saturating_sub(self.counter);
        self.counter = self.counter.saturating_sub(enemy);
        let out = sent.saturating_sub(self.incoming);
        self.incoming = self.incoming.saturating_sub(sent) + left;
        self.counter += out;
        out
    }
    // Return permanent edge credit and a non-accumulating position estimate.
    pub(super) fn step(&mut self, before: &State, after: &State, e: Edge<'_>) -> (i32, i32) {
        let turn = e.ply as u8 + 1;
        let clear = e.rows != 0;
        let lines = e.rows.count_ones() as i32;
        let sent = e.sent as u8;
        let due = before.pending.saturating_sub(e.deferred);
        self.witness &= e
            .target
            .is_some_and(|&(b, h, c)| (b, h, c) == (after.board, after.held, after.cursor));
        // After a rise the simulated surface omits the new garbage. Emptying
        // that surface alone cannot prove a perfect clear.
        let phantom = e.protect && self.risen > 0 && after.board == Board::default();
        if !phantom && after.board == Board::default() && self.pc == 0 {
            self.pc = turn;
        }
        if clear {
            self.cancelled += (before.pending - after.pending) as u8;
            self.run += 1;
            self.wide_clears += u8::from(self.wide > 0);
            self.longest = self.longest.max(self.run);
            if self.prefix + 1 == turn {
                self.prefix = turn;
            }
        } else {
            self.run = 0;
            self.risen = self.risen.saturating_add(due.min(40) as u8);
        }
        self.net += sent;
        self.burst = self.burst.max(sent + self.last_send);
        self.last_send = sent;
        let threat = e.threat.get(e.ply).copied().unwrap_or_default();
        let available = self.exchange(threat, sent);
        let dug = self.dig(e.rows, turn);
        let h = heights(&after.board);
        let peak = *h.iter().max().unwrap();
        let center = *h[3..7].iter().max().unwrap();
        // Don't treat a delayed packet as being about to rise immediately.
        let future = after.pending.min(e.deferred);
        let exposed = center
            + i32::from(self.risen)
            + (after.pending - future + future.div_ceil(2)).min(40) as i32;
        let next_threat = e
            .threat
            .iter()
            .skip(e.ply + 1)
            .map(|&n| n as i32)
            .sum::<i32>();
        let risk = exposed
            + (i32::from(self.incoming) + (next_threat - i32::from(self.counter)).max(0)) / 2;
        self.danger = risk.min(255) as u8;
        let w = e.weights;
        let stress = (risk - w.stress_start).clamp(0, 8);
        let q = &e.queue[after.cursor..];
        let i_wait = eta(after.held, q, Piece::I);
        let t_wait = eta(after.held, q, Piece::T);
        let mut gain = 0;
        let mut position = 0;
        if e.protect {
            if self.pc == turn {
                gain += 400;
            } else if stress == 0 && self.risen == 0 {
                if e.piece == Piece::T && lines >= 2 && e.spin == Spin::Full {
                    self.spins += 1;
                    gain += 60 + 40 * i32::from(before.chain.b2b);
                } else if e.piece == Piece::T && !clear && t_wait >= 3 {
                    gain -= 25;
                }
            }
        }
        // The baseline already adds 40 per cancellation and charges 50
        // per risen line. On a low clean stack, allow banking a well
        // instead of automatically spending a ready attack on defence.
        let room = (w.attack_room - risk).clamp(0, 5);
        if self.rows == self.top && peak <= 9 {
            gain += room * (e.sent.min(8) * 6 + if clear { 0 } else { due.min(5) as i32 * 6 });
        }
        if clear {
            let cancelled = (before.pending - after.pending) as i32;
            gain += stress * (cancelled.min(due as i32) * 5 + cancelled * 2);
            let slack = (w.attack_room - risk - cancelled).clamp(0, 5);
            gain -= slack * 7 * cancelled;
            // A known early finish leaves more turns to rebuild.
            if self.pc == turn {
                gain += w.pc_timing * (6 - i32::from(turn)).max(0);
            }
            // Late REN pays real damage. Don't award a zero-attack skim
            // just because the previous move also cleared.
            gain += (before.chain.streak.min(9) as i32 - w.ren_start).max(0) * e.sent.min(4) * 3;
            if dug > 0 {
                gain += i32::from(dug) * (w.dig_credit + stress * 3) + e.sent.min(4) * 3;
                if self.switch == turn {
                    gain += 20 + stress * 4;
                }
            }
            if before.chain.b2b
                && !after.chain.b2b
                && before.chain.streak < 2
                && stress == 0
                && self.pc != turn
            {
                gain -= 35;
            }
        }
        // Credit the window before a plausible counter, not the same tick.
        if e.ply < 2 {
            let intercept = (next_threat - i32::from(self.counter - available))
                .max(0)
                .min(i32::from(available));
            gain += intercept * (6 + stress * 2);
            if e.pressure > 16 {
                gain += (e.pressure - 16) * i32::from(available.min(6));
            }
        }
        // Entering a deep well without its key piece is expensive. Retain
        // a T for an accessible slot, except when it is needed to dig now.
        if self.rows >= 3 && self.rows == self.top {
            position -= i_wait.min(5) * (5 + stress * 2);
            if e.piece == Piece::I && lines < 3 && dug == 0 && i_wait > 2 {
                gain -= 32;
            }
        }
        if e.piece == Piece::T && !clear && t_wait >= 3 && stress < 4 {
            gain -= 25;
        }
        if t_wait >= 2 && cavity(&after.board, &h).is_some() {
            position -= (t_wait - 1) * (14 + stress * 3);
        }
        self.wide = if peak >= 3 && risk <= 14 {
            four_wide(&h)
        } else {
            0
        };
        if self.wide > 0 {
            position += i32::from(self.wide) * 6;
        }
        // Price the position at the end of a chain, including the garbage
        // that would rise on its first non-clear. Don't count every ply.
        position -= stress * stress * 3 + (risk - 16).max(0) * 55;
        position -= i32::from(self.risen) * (peak - 8).max(0) * 4;
        position += i32::from(self.burst.min(10)) * w.burst_credit
            + i32::from(self.longest.saturating_sub(2)) * 10;
        if self.rows > 0 && stress > 0 {
            position -= stress * buried_entry(&after.board) * 4;
        }
        (gain, position)
    }
}

// Protect distinct prefixes inside the existing beam budget. Never evict
// the ordinary top candidate or reintroduce a losing child. The final
// choice uses the common score, not these specialist rankings.
pub(super) fn reserve(next: &[Node], beam: &mut [Node], w: &Weights) {
    if beam.len() < 2 {
        return;
    }
    let mut lanes = [None::<(i32, usize)>; 8];
    for (index, n) in next.iter().enumerate() {
        if n.score == TOP_OUT {
            continue;
        }
        let r = n.route;
        let mut offer = |lane: usize, bonus: i32| {
            let score = n.score + bonus;
            if lanes[lane].is_none_or(|(v, _)| score > v) {
                lanes[lane] = Some((score, index));
            }
        };
        if r.spins > 0 && n.state.chain.b2b {
            offer(7, 450 * i32::from(r.spins));
        }
        if r.witness {
            offer(0, 0);
        }
        if r.prefix > 0 {
            offer(1, 2000 * i32::from(r.prefix));
        }
        if r.dug > 0 {
            offer(
                2,
                w.dig_priority * i32::from(r.dug) + 450 * i32::from(r.switch > 0)
                    - 60 * i32::from(r.first_dig),
            );
        }
        if r.net > 0 {
            offer(3, 250 * i32::from(r.net + r.burst));
        }
        offer(4, 150 * i32::from(r.cancelled) - 160 * i32::from(r.danger));
        if r.wide > 0 || r.wide_clears > 0 {
            offer(5, 70 * i32::from(r.wide) + 280 * i32::from(r.wide_clears));
        }
        if r.run >= 2 {
            offer(6, w.ren_priority * i32::from(r.run));
        }
    }
    let mut keep = 1;
    for (_, index) in lanes.into_iter().flatten() {
        if keep == beam.len() {
            break;
        }
        let child = next[index];
        if let Some(j) = beam.iter().position(|n| n.state == child.state) {
            if j < keep {
                continue;
            }
            beam[keep..=j].rotate_right(1);
        } else {
            beam[keep..].rotate_right(1);
            beam[keep] = child;
        }
        keep += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Piece::*;
    use live::{Planner, Style};

    fn position() -> View {
        View {
            board: Board([15, 15, 15, 15, 15, 15, 15, 15, 15, 0]),
            held: Some(I),
            queue: [Z, J, S, L, O, T],
            bag: Default::default(),
            chain: Chain::default(),
            period: 200,
            packets: vec![],
            delayed: vec![],
        }
    }

    #[test]
    #[cfg(not(feature = "attack"))]
    fn app_returns_to_tactics_under_pressure() {
        let mut v = position();
        assert!(app_window(&v.board, 2, 0, [4, 0, 0]));
        assert!(!app_window(&v.board, 3, 0, [4, 0, 0]));
        assert!(!app_window(&v.board, 0, 3, [0; 3]));
        v.packets = vec![8];
        let choose = |style| {
            let mut p = Planner::new(style, Weights::default());
            let action = p.choose(v.clone(), None, None).unwrap();
            (action, p.info, p.route.report())
        };
        assert_eq!(choose(Style::Tactics), choose(Style::App));
        assert_eq!(choose(Style::App), choose(Style::Power));
    }

    #[test]
    #[cfg(not(feature = "attack"))]
    fn power_checks_packet_size_space_and_chain_on_every_turn() {
        let mut v = position();
        let mut p = Planner::new(Style::Power, Weights::default());
        p.width_override = Some(4);
        let mut active = |v: &View| {
            p.choose(v.clone(), None, None).unwrap();
            p.bank
        };
        v.delayed = vec![(4, 300)];
        assert!(active(&v));
        v.delayed.clear();
        v.packets = vec![2, 2];
        assert!(!active(&v));
        v.packets = vec![4, 1];
        v.period = 250;
        assert!(active(&v));
        v.period = 251;
        assert!(!active(&v));
        v.period = 500;
        v.packets = vec![4];
        assert!(active(&v));
        v.chain.streak = 3;
        assert!(!active(&v));
        v.chain.streak = 0;
        v.board.0[0] = 511;
        assert!(!active(&v));
        v.packets.clear();
        assert!(!active(&v));
    }

    #[test]
    #[cfg(not(feature = "attack"))]
    fn app_counts_cancelled_attack_but_not_a_rise() {
        let mut s = State {
            board: Board([1, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
            held: None,
            cursor: 0,
            chain: Default::default(),
            pending: 4,
        };
        let mut after = s;
        after.pending = 0;
        after.chain.b2b = true;
        assert_eq!(cancel_cost(&s, &after, 0), 0);
        assert_eq!(cancel_cost(&s, &after, 3), 920);
        let cancelled = efficiency(&s, &after, T, 3, 0);
        assert_eq!(efficiency(&s, &after, O, 0, 0), 0);
        s.pending = 0;
        assert!(cancelled > 0);
        assert_eq!(cancelled, efficiency(&s, &after, T, 3, 4));
        s.chain.streak = 3;
        assert_eq!(efficiency(&s, &after, T, 3, 4), 0);
    }

    #[test]
    fn rising_garbage_invalidates_a_surface_pc_but_keeps_b2b() {
        let before = State {
            board: position().board,
            held: Some(I),
            cursor: 0,
            chain: Chain {
                b2b: true,
                streak: 0,
            },
            pending: 6,
        };
        let after = State {
            board: Board::default(),
            pending: 0,
            ..before
        };
        let mut route = Route::default();
        assert_eq!(
            route
                .correct_clear(&before, after, 2040, 4, 15, Spin::None)
                .2,
            4
        );
        route.risen = 3;
        let (state, _, sent) = route.correct_clear(&before, after, 2040, 4, 15, Spin::None);
        assert_eq!((state.pending, sent), (1, 0));
    }

    #[test]
    fn first_and_second_gaps_survive_unrelated_skims() {
        let mut b = Board::default();
        b.rise(3, 2);
        b.rise(2, 7);
        let mut r = Route::start(&b);
        assert_eq!((r.rows, r.top), (5, 3));
        assert_eq!(r.dig(1 << 5, 1), 0);
        assert_eq!(r.dig(0b10100, 2), 2);
        assert_eq!((r.first_dig, r.switch, r.rows, r.top), (2, 0, 3, 1));
        assert_eq!(r.dig(0b110, 3), 2);
        assert_eq!((r.switch, r.dug, r.top), (3, 4, 0));
        assert_eq!(r.dig(1, 4), 1);
        assert_eq!(r.dig(1, 5), 0);
        assert_eq!(r.switch, 3);
    }

    #[test]
    fn projected_crossfire_does_not_cancel_in_the_same_tick() {
        let mut r = Route::default();
        assert_eq!(r.exchange(5, 4), 4);
        assert_eq!((r.counter, r.incoming), (4, 5));
        assert_eq!(r.exchange(6, 3), 0);
        assert_eq!((r.counter, r.incoming), (0, 4));
        assert_eq!(r.exchange(0, 5), 1);
        assert_eq!((r.counter, r.incoming), (1, 0));
    }

    #[test]
    fn reserve_eta_and_forecast_trigger_early_defence() {
        let mut v = position();
        assert_eq!(eta(Some(T), &v.queue, T), 0);
        assert_eq!(eta(None, &v.queue, J), 0);
        assert_eq!(eta(Some(I), &v.queue, T), 5);
        assert_eq!(eta(Some(O), &v.queue, I), 7);
        v.delayed = vec![(5, 400)];
        assert!(!urgent(&v, [0; 3]));
        v.held = Some(J);
        assert!(urgent(&v, [0; 3]));
        v.delayed[0].1 = 401;
        assert!(!urgent(&v, [0; 3]));
        assert!(urgent(&v, [5, 5, 6]));
    }

    #[test]
    fn natural_four_wide_needs_walls_and_a_playable_floor() {
        assert_eq!(four_wide(&[5, 5, 5, 0, 0, 1, 1, 5, 5, 5]), 5);
        assert_eq!(four_wide(&[0, 1, 0, 1, 4, 4, 4, 4, 4, 4]), 4);
        assert_eq!(four_wide(&[4, 4, 4, 4, 0, 4, 4, 4, 4, 4]), 0);
    }

    #[test]
    fn specialist_prefixes_fit_the_beam_and_do_not_select_a_dead_move() {
        let make = |first, score, route| Node {
            first,
            score,
            route,
            reward: 0,
            inputs: 0,
            state: State {
                board: Board([first as u64; 10]),
                held: None,
                cursor: 1,
                chain: Chain::default(),
                pending: 0,
            },
        };
        let mut candidates: Vec<_> = (0..10)
            .map(|i| make(i, 100 - i as i32, Route::default()))
            .collect();
        candidates[6].route.witness = true;
        candidates[7].route.prefix = 1;
        candidates[8].route.dug = 1;
        candidates[9].route.prefix = 5;
        candidates[9].score = TOP_OUT;
        let mut beam = candidates[..4].to_vec();
        reserve(&candidates, &mut beam, &Weights::default());
        assert_eq!(
            beam.iter().map(|n| n.first).collect::<Vec<_>>(),
            [0, 6, 7, 8]
        );
    }

    #[test]
    fn live_replanning_drops_old_forecasts_and_matches_threads() {
        let sequence = || {
            let mut p = Planner::new(Style::Tactics, Weights::default());
            let mut v = position();
            let enemy = v.clone();
            v.packets = vec![4];
            v.chain.streak = 5;
            let a = p.choose(v.clone(), Some(enemy), None).unwrap();
            assert!(p.last_threat.iter().any(|&x| x > 0));
            let b = p.choose(v.clone(), None, None).unwrap();
            assert_eq!(p.last_threat, [0; 3]);
            let mut fresh = Planner::new(Style::Tactics, Weights::default());
            assert_eq!(fresh.choose(v, None, None).unwrap(), b);
            assert_eq!(p.route.report(), fresh.route.report());
            (a, b, p.route.report())
        };
        let single = sequence();
        #[cfg(not(target_arch = "wasm32"))]
        assert_eq!(
            single,
            rayon::ThreadPoolBuilder::new()
                .num_threads(2)
                .build()
                .unwrap()
                .install(sequence)
        );
    }

    #[test]
    fn high_stack_from_212022_has_legal_ren_but_no_third_clear() {
        let mut v = position();
        v.board = Board([
            0xffff, 0x03ff, 0x3fc3, 0x7fff, 0x7c3f, 0x3fff, 0x7fff, 0xffff, 0xfffc, 0x1ffff,
        ]);
        v.held = Some(O);
        v.chain.streak = 4;
        v.period = 500;
        v.packets = vec![1];
        let mut p = Planner::new(Style::Tactics, Weights::default());
        let a = p.choose(v.clone(), None, None).unwrap();
        let piece = if a.starts_with('S') { O } else { Z };
        assert!(moves::replay(&v.board, piece, &a[1..]).is_some());
        assert!(p.route.prefix <= 2);
        let mut count = 0;
        for z in moves::generate(&v.board, Z) {
            let mut b = v.board;
            if b.judge(&z).unwrap() == 0 {
                continue;
            }
            for j in moves::generate(&b, J) {
                let mut c = b;
                if c.judge(&j).unwrap() == 0 {
                    continue;
                }
                count += 1;
                for piece in [S, O] {
                    assert!(moves::generate(&c, piece).iter().all(|m| {
                        let mut d = c;
                        d.judge(m).unwrap() == 0
                    }));
                }
            }
        }
        assert_eq!(count, 2);
    }
}
