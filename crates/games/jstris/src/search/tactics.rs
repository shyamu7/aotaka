//! Path-dependent tactics. Only the ordinary move generator creates edges.
//! None of this history belongs in the shared position cache.
use super::*;
use live::View;

// A contiguous run of single-gap rows may also be a player-built well.
// Track only rows visible at the root, never the holes of future packets.
fn bands(b: &Board, all_gaps: bool) -> (u8, u8) {
    let mut gap = None;
    let mut len = 0;
    let mut top_start = 0;
    for y in 0..40 {
        let mut open = (0..10).filter(|&x| !b.occupied(x, y));
        let Some(x) = open.next() else { break };
        if open.next().is_some() {
            break;
        }
        if gap != Some(x) && gap.is_some() {
            // The historical estimate stops at two distinct runs. In
            // the ablation, keep looking up to the first non-well row.
            if top_start != 0 && !all_gaps {
                break;
            }
            top_start = len;
        }
        len += 1;
        gap = Some(x);
    }
    // The top run is encountered first when digging from above.
    (len, len - top_start)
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
        .filter(|(_, ms)| *ms <= v.cadence.elapsed(2))
        .map(|&(n, _)| n as i32)
        .sum::<i32>();
    let exposure =
        center + v.due() as i32 + soon + forecast.iter().map(|&n| n as i32).sum::<i32>() / 2;
    let (rows, top) = bands(&v.board, false);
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
    net: u8, // After known garbage. Cover may spend part of this on a forecast PC.
    cancelled: u8,
    burst: u8,
    last_send: u8,
    counter: threat::Credit,
    incoming: u8,
    receipts: [u8; 3],
    possible_rise: u8,
    forecast_cancel: u8,
    forecast_blocked: bool,
    pub(super) risen: u8,
    danger: u8,
    pc: u8,
    pc_risk: u8,
    witness: bool,
    hint: bool,
    deferred_combo: bool,
    unpaid: u8,
    pub(super) dry_root: bool,
    spins: u8,
    // Actual full doubles on this legal route (independent of bonuses).
    first_t: u8,
    pub(super) doubles: [u8; 2],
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
    pub window: threat::Window,
    pub response: threat::Response,
    pub spin: Spin,
    pub protect: bool,
    pub spin_focus: bool,
    pub style: Option<live::Style>,
    pub packet: spin::Packet,
    pub target: Option<&'a pc::Step>,
    pub hint: Option<&'a pc::Step>,
}

impl Route {
    pub(super) fn start(board: &Board, all_gaps: bool) -> Self {
        let (rows, top) = bands(board, all_gaps);
        Self {
            rows,
            top,
            wide: four_wide(&heights(board)),
            witness: true,
            hint: true,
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
    pub(super) fn has_pc(self) -> bool {
        self.witness || self.pc > 0
    }
    pub(super) fn recheck(self) -> bool {
        self.dry_root && !matches!(self.pc, 1 | 2)
    }
    pub(super) fn needs_cover(self) -> bool {
        // With one matching packet and no real meter, danger includes
        // half of any forecast still held back at the visible horizon.
        self.recheck()
            && self.first_dig != 1
            && (self.forecast_blocked
                || (self.incoming > 0 && self.danger + self.incoming.div_ceil(2) > 20))
    }
    pub(super) fn improves_cover(self, current: Self) -> bool {
        !self.dry_root
            && !self.forecast_blocked
            && self.possible_rise <= current.possible_rise
            && self.net >= current.net
            && self.forecast_cancel > current.forecast_cancel
    }
    pub(super) fn first_t_double(self) -> bool {
        self.first_t != 0 && self.first_t == self.doubles[0]
    }
    // Compare only routes over the very same visible horizon. A near tie
    // cannot buy fewer sends or add pressure beyond the low-risk band.
    pub(super) fn keeps_pressure(self, original: Self) -> bool {
        !self.dry_root && self.net >= original.net && self.danger <= original.danger.max(10)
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
            "first_t":self.first_t,"doubles":self.doubles,"risen":self.risen,"possible_rise":self.possible_rise,
            "cover_cancel":self.forecast_cancel, "cover_blocked":self.forecast_blocked,
            "two_lock_burst":self.burst,"pc_at":self.pc,"pc_risk":self.pc_risk,"four_wide":self.wide,"wide_clears":self.wide_clears,"risk":self.danger})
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
    fn exchange(&mut self, enemy: Option<(usize, u8)>, sent: u8, release: Option<usize>) -> u8 {
        let left = enemy.map_or(0, |(i, n)| self.counter.receive(i, n));
        let out = sent.saturating_sub(self.incoming);
        self.incoming = self.incoming.saturating_sub(sent) + left;
        self.counter.send(out, release);
        out
    }
    // Forecast packets are an estimate, never part of the real FIFO, the
    // spawn check or the reward for a cancellation. A quiet lock can make
    // earlier receipts impossible to intercept with a later T-spin.
    fn expire_threat(&mut self, due_count: usize) {
        // FIFO cancellation leaves a suffix of the original receipts.
        let delayed = self.receipts.iter().skip(due_count).sum::<u8>();
        let due = self.incoming.saturating_sub(delayed);
        self.incoming -= due;
        self.possible_rise += due;
    }

    // Return permanent edge credit and a non-accumulating position estimate.
    pub(super) fn step(&mut self, before: &State, after: &State, e: Edge<'_>) -> (i32, i32) {
        let turn = e.ply as u8 + 1;
        let clear = e.rows != 0;
        let lines = e.rows.count_ones() as i32;
        let sent = e.sent as u8;
        if turn == 1 {
            self.dry_root = lines == 1
                && e.spin == Spin::None
                && sent == 0
                && before.pending == after.pending
                && after.board != Board::default();
        }
        if self.first_t == 0 && e.piece == Piece::T {
            self.first_t = turn;
        }
        if e.piece == Piece::T
            && e.spin == Spin::Full
            && lines == 2
            && let Some(time) = self.doubles.iter_mut().find(|t| **t == 0)
        {
            *time = turn;
        }
        let due = before.pending.saturating_sub(e.deferred);
        self.hint &= e
            .hint
            .is_some_and(|&(b, h, c)| (b, h, c) == (after.board, after.held, after.cursor));
        self.witness &= e
            .target
            .is_some_and(|&(b, h, c)| (b, h, c) == (after.board, after.held, after.cursor));
        // After a rise the simulated surface omits the new garbage. Emptying
        // that surface alone cannot prove a perfect clear.
        let phantom =
            (e.protect || e.spin_focus) && self.risen > 0 && after.board == Board::default();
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
        // A faster opponent may send several packets between our locks.
        // They can be cancelled now. A same-tick packet can only cross.
        let window = e.window;
        for i in window.start..window.before {
            self.receipts[i] = e.threat[i].saturating_sub(self.counter.total);
            self.exchange(Some((i, e.threat[i])), 0, None);
        }
        let threat = if window.through > window.before {
            let amount = e.threat[window.before];
            self.receipts[window.before] = amount.saturating_sub(self.counter.total);
            Some((window.before, amount))
        } else {
            None
        };
        // Only the part remaining after older packets can be credited to
        // the forecast PC. Concurrent attacks cannot absorb one another.
        let response_gain = match e.response {
            threat::Response::Rush(amount) if e.ply == 0 => 200 * i32::from(sent.min(amount)),
            // Cover admits only one packet. Incoming here excludes a
            // same-tick forecast, as well as already cancelled or raised rows.
            threat::Response::Cover => {
                self.forecast_cancel += sent.min(self.incoming);
                0
            }
            threat::Response::Guard(k) if window.before >= k => {
                let older = self.incoming.saturating_sub(self.receipts[k - 1]);
                let offset = sent.min(self.incoming).saturating_sub(older);
                200 * i32::from(offset)
            }
            _ => 0,
        };
        let available = self.exchange(threat, sent, window.release);
        let before_rise = self.possible_rise;
        if e.spin_focus && !clear && self.incoming > 0 {
            self.expire_threat(window.due);
        }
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
            .skip(window.through)
            .map(|&n| n as i32)
            .sum::<i32>();
        let risk = exposed
            + (i32::from(self.incoming) + (next_threat - i32::from(self.counter.total)).max(0)) / 2
            + (3 * i32::from(self.possible_rise) + 2) / 4;
        self.danger = risk.min(255) as u8;
        let w = e.weights;
        let stress = (risk - w.stress_start).clamp(0, 8);
        let q = &e.queue[after.cursor..];
        let i_wait = eta(after.held, q, Piece::I);
        let t_wait = eta(after.held, q, Piece::T);
        let mut gain = response_gain;
        let mut position = 0;
        // Observe the first conditional rise without changing scores
        // or using an undisclosed hole. A clear defers the rise as usual.
        if e.response == threat::Response::Cover
            && self.possible_rise > before_rise
            && let Some(&next) = q.first()
            && blocked_at_height(
                after,
                u32::from(self.risen) + u32::from(self.possible_rise),
                Some(next),
            )
        {
            self.forecast_blocked = true;
        }
        if e.style == Some(live::Style::SpinFlow) {
            // A pair of zero-attack singles can lead into a real combo, an
            // attack absorbed by the meter, or a PC. Charge a missed return
            // only when the visible legal continuation actually breaks it.
            // Only an actual payoff on this edge settles the debt. A PC
            // earlier in the route or a prefix later abandoned cannot do so.
            if self.pc == turn || sent != 0 || clear && before.pending > after.pending {
                self.unpaid = 0;
            } else if !clear {
                gain -= 150 * i32::from(self.unpaid);
                self.unpaid = 0;
            } else if e.spin == Spin::None
                && lines == 1
                && dug == 0
                && before.pending == 0
                && self.risen == 0
                && self.possible_rise == 0
                && risk <= 12
                && before.board.0.iter().all(|c| *c < 1 << 12)
            {
                self.unpaid += 1;
            }
        }
        if e.spin_focus && self.pc == turn {
            gain += 760;
            // Only a predicted packet already past a non-clearing lock
            // can invalidate this PC. Do not count clears blocking a rise,
            // concurrent sends, or rows projected after its completion.
            if window.known {
                self.pc_risk = self.possible_rise;
                if e.style == Some(live::Style::PcRisk) {
                    // At four rows discount the base search award (1800).
                    // The observed board and its judge stay unchanged.
                    gain -= 450 * i32::from(self.pc_risk.min(4));
                }
            }
        }
        if std::mem::take(&mut self.deferred_combo) && clear {
            // The third uninterrupted clear scores a combo (or a PC).
            gain += 60;
        }
        if e.spin_focus && self.pc != turn && !self.witness {
            // A buried entry or imminent rise is worth a T. Prefer multi-line
            // spins only while there is time to build an overhang.
            let danger =
                risk.max(peak + i32::from(self.risen) + (after.pending - future).min(40) as i32);
            let room = (13 - danger).clamp(0, 6);
            if lines == 1
                && e.spin == Spin::None
                && sent == 0
                && before.pending == 0
                && self.risen == 0
                && self.possible_rise == 0
                && self.incoming == 0
                && next_threat <= 3
                && danger <= 11
                && before.board.0.iter().all(|c| *c < 1 << 10)
            {
                match e.style {
                    // A quiet first single trades a live chain or a setup
                    // for no damage. Keep the ordinary score on an entry dig.
                    Some(live::Style::SpinClean) if before.chain.streak == 0 && dug == 0 => {
                        gain -= 180 + 90 * i32::from(before.chain.b2b);
                    }
                    // Isolate the second-clear reward, even when digging.
                    Some(live::Style::SpinRen) if before.chain.streak == 1 => {
                        self.deferred_combo = true;
                    }
                    _ => {}
                }
            }
            let rise = i32::from(self.risen);
            position -= 25 * (danger - 11).max(0) + 42 * (risk - 13).max(0);
            position -= 70 * (peak + rise - 10).max(0).min(rise);
            position -= 10 * i32::from(self.possible_rise) * (risk - 10).clamp(0, 8);
            // A net spike is valuable only when the first attack actually
            // passed through cancellation. Encourage consecutive sends.
            if room > 0 {
                let burst = i32::from(self.burst.saturating_sub(5).min(7));
                position += room * (14 * burst + 5 * i32::from(self.net));
                if sent >= 3 && e.ply < 3 {
                    gain += room * i32::from(available.min(6)) * 2;
                }
            }
            if risk >= 10 {
                gain += 16 * i32::from(dug);
            }
            if risk >= 14 && clear {
                gain += 12 * (before.pending - after.pending) as i32;
            }
            if rise >= 4 && risk <= 13 && peak + rise <= 13 {
                // The incoming hole is unknown. Prefer a line that can
                // counter from the surface without relying on its location.
                position += (14 - risk).min(4) * i32::from(self.burst.min(8)) * 13;
            }
            if e.piece == Piece::T && before.chain.streak < 3 && room > 0 {
                let bonus = match (e.spin, lines) {
                    (Spin::Full, 2 | 3) => {
                        self.spins += 1;
                        215
                    }
                    // Use a single to repair an entry or make room for another T.
                    (Spin::Full, 1) if t_wait <= 2 || dug > 0 => 125,
                    (Spin::Full, 1) => 45,
                    _ if dug > 0 || due > 0 => 0,
                    _ => -100,
                };
                gain += bonus * room / 6;
                if e.spin == Spin::Full && clear && i_wait <= 2 {
                    let well = spin::reopened(&before.board, &after.board);
                    position += well * (8 - i_wait * 2) * room;
                }
            }
            if clear && !after.chain.b2b && before.chain.streak < 2 && dug == 0 && due == 0 {
                gain -= (8 + 2 * lines) * room;
            }
            if clear {
                if self.hint && (e.spin == Spin::Full && lines == 2 || lines == 4) {
                    gain += 165;
                }
                // Reward the second clear which puts the next one in
                // combo range. Never turn this into a penalty at high REN.
                gain += match before.chain.streak {
                    0 => 0,
                    1 if self.deferred_combo => 0,
                    1 => 60,
                    _ => 30,
                };
                gain += 40 * i32::from(dug);
                if e.spin == Spin::Full && lines >= 2 {
                    gain += 160;
                } else if lines == 4 {
                    gain += 100;
                }
            }
            if danger <= 14 {
                position += match after.held {
                    Some(Piece::T) => 175,
                    Some(Piece::I) => 50,
                    _ => 0,
                };
            }

            // A short cancellation can strand a one-to-three-line remnant.
            // Discount that loss when headroom is tight. Several small
            // packets need not have the same hole, so never pool them.
            let band = e.packet.remaining(before.pending);
            let left = e.packet.remaining(after.pending);
            if clear && risk <= 15 {
                if band >= 4 && left < 4 {
                    let space = (14 - peak - rise - after.pending.min(20) as i32).clamp(0, 5);
                    gain -= (460 + 130 * left) * space / 5;
                }
                if risk > 11 {
                    gain += 25 * (before.pending - after.pending) as i32;
                }
            }
            if !clear && band - left >= 4 && risk <= 14 && peak + rise <= 14 {
                gain += 240;
            }
            if danger <= 12
                && (left >= 4 || next_threat >= 4 || rise >= 4)
                && after.held == Some(Piece::I)
            {
                position += 120;
            }
            if after.held == Some(Piece::T) && room > 0 {
                // A second T about to spawn removes the option to swap.
                let distance = q.iter().position(|&p| p == Piece::T).unwrap_or(7) as i32;
                position += (distance.min(3) - 2) * 10 * room;
            }
        }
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
        if window.through < 3 {
            let intercept = (next_threat - i32::from(self.counter.total - available))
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
        if t_wait >= 2 && open_slot(&after.board, &h, e.spin_focus && risk <= 10).is_some() {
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
pub(super) fn reserve(next: &[Node], beam: &mut [Node], w: &Weights, spin_focus: bool) {
    if beam.len() < 2 {
        return;
    }
    let mut lanes = [None::<(i32, usize)>; 9];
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
        if r.hint {
            offer(8, 0);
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
        if let Some(j) = beam
            .iter()
            .position(|n| n.beam_key(spin_focus) == child.beam_key(spin_focus))
        {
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

    #[test]
    fn saving_the_first_t_requires_that_piece_to_make_the_double() {
        let mut route = Route::default();
        assert!(!route.first_t_double());
        route.first_t = 1;
        route.doubles = [4, 0];
        assert!(!route.first_t_double());
        route.first_t = 4;
        assert!(route.first_t_double());
    }

    #[test]
    fn near_ties_must_keep_output_and_respect_the_pressure_band() {
        let mut original = Route {
            net: 6,
            danger: 7,
            dry_root: true,
            ..Default::default()
        };
        let mut candidate = Route {
            danger: 10,
            dry_root: false,
            ..original
        };
        assert!(candidate.keeps_pressure(original));
        assert!(!original.keeps_pressure(original));
        candidate.net = 5;
        assert!(!candidate.keeps_pressure(original));
        candidate.net = 7;
        candidate.danger = 11;
        assert!(!candidate.keeps_pressure(original));
        original.danger = 11;
        assert!(candidate.keeps_pressure(original));
    }

    fn position() -> View {
        View {
            rotations: Default::default(),
            board: Board([15, 15, 15, 15, 15, 15, 15, 15, 15, 0]),
            held: Some(I),
            queue: [Z, J, S, L, O, T],
            bag: Default::default(),
            chain: Chain::default(),
            cadence: 200u32.into(),
            packets: vec![],
            delayed: vec![],
        }
    }

    #[test]
    fn cover_tracks_the_first_projected_collision_without_altering_scores() {
        let w = Weights::default();
        let state = State {
            board: Board([1, 1, 3, 65535, 0, 0, 0, 0, 0, 0]),
            held: Some(T),
            cursor: 0,
            chain: Chain::default(),
            pending: 0,
        };
        let simulate = |response, next, block| {
            let mut route = Route::default();
            let mut costs = Vec::new();
            let mut blocked = Vec::new();
            for ply in 0..4 {
                let e = Edge {
                    weights: &w,
                    ply,
                    rows: u64::from(block && ply == 1),
                    piece: T,
                    sent: 0,
                    queue: &[next],
                    deferred: 0,
                    pressure: 0,
                    threat: [5, 0, 0],
                    window: threat::Schedule::new(500, 500, Some(0)).window(ply),
                    response,
                    spin: Spin::None,
                    protect: false,
                    spin_focus: true,
                    style: Some(Style::Spin180Cover),
                    packet: Default::default(),
                    target: None,
                    hint: None,
                };
                costs.push(route.step(&state, &state, e).0);
                blocked.push(route.forecast_blocked);
                assert_eq!(route.risen, 0);
            }
            assert_eq!(route.possible_rise, 5);
            (costs, blocked)
        };
        let collisions = |next, block| {
            let normal = simulate(threat::Response::Normal, next, block);
            let cover = simulate(threat::Response::Cover, next, block);
            assert_eq!(normal.0, cover.0);
            cover.1
        };
        assert_eq!(collisions(I, false), [false, true, true, true]);
        assert_eq!(collisions(O, false), [false; 4]);
        assert_eq!(collisions(I, true), [false, false, true, true]);
    }

    #[test]
    fn cover_recheck_preserves_digging_and_output() {
        let current = Route {
            dry_root: true,
            incoming: 7,
            danger: 17,
            forecast_cancel: 1,
            net: 3,
            ..Default::default()
        };
        assert!(current.needs_cover());
        assert!(
            !Route {
                danger: 16,
                ..current
            }
            .needs_cover()
        );
        assert!(
            !Route {
                first_dig: 1,
                ..current
            }
            .needs_cover()
        );
        let improved = Route {
            forecast_cancel: 3,
            dry_root: false,
            ..current
        };
        assert!(improved.improves_cover(current));
        for rejected in [
            Route { net: 2, ..improved },
            Route {
                forecast_cancel: 1,
                ..improved
            },
            Route {
                forecast_blocked: true,
                ..improved
            },
            Route {
                possible_rise: 1,
                ..improved
            },
            Route {
                dry_root: true,
                ..improved
            },
        ] {
            assert!(!rejected.improves_cover(current));
        }
    }

    #[test]
    fn single_cost_only_applies_to_unpaid_quiet_clears() {
        let w = Weights::default();
        let step = |r: &mut Route, style, streak, pending, spin, lines, peak| {
            let b = State {
                board: Board([1u64 << (peak - 1); 10]),
                held: Some(I),
                cursor: 0,
                chain: Chain { streak, b2b: true },
                pending,
            };
            let mut a = b;
            a.board = Board([1, 0, 2, 0, 1, 0, 1, 2, 0, 0]);
            let sent = a.chain.score(lines, spin, false).total();
            let ply = streak as usize;
            let edge = Edge {
                weights: &w,
                ply,
                rows: (1 << lines) - 1,
                piece: L,
                sent: sent.into(),
                queue: &[I, O, J, S],
                deferred: 0,
                pressure: 0,
                threat: [0; 3],
                window: threat::Schedule::new(500, 500, Some(0)).window(ply),
                response: Default::default(),
                spin,
                protect: false,
                spin_focus: true,
                style: Some(style),
                packet: Default::default(),
                target: None,
                hint: None,
            };
            r.step(&b, &a, edge).0
        };
        let diff = |streak, pending, spin, lines, peak| {
            let score = |style| {
                step(
                    &mut Route::default(),
                    style,
                    streak,
                    pending,
                    spin,
                    lines,
                    peak,
                )
            };
            score(Style::SpinClean) - score(Style::Spin)
        };
        assert_eq!(diff(0, 0, Spin::None, 1, 7), -270);
        assert_eq!(diff(0, 0, Spin::None, 1, 11), 0);
        assert_eq!(diff(0, 3, Spin::None, 1, 7), 0);
        assert_eq!(diff(1, 0, Spin::None, 1, 7), 0);
        assert_eq!(diff(2, 0, Spin::None, 1, 7), 0);
        assert_eq!(diff(0, 0, Spin::Mini, 1, 7), 0);
        assert_eq!(diff(0, 0, Spin::Full, 1, 7), 0);
        assert_eq!(diff(0, 0, Spin::None, 2, 7), 0);
        let mut after_pc = Route {
            pc: 1,
            ..Default::default()
        };
        step(&mut after_pc, Style::SpinFlow, 1, 0, Spin::None, 1, 6);
        assert_eq!(after_pc.unpaid, 1);
        let pair = |style, last| {
            let mut r = Route::default();
            [
                step(&mut r, style, 1, 0, Spin::None, 1, 6),
                step(&mut r, style, 2, 0, Spin::None, last, 6),
            ]
        };
        for last in [0, 1] {
            let a = pair(Style::Spin, last);
            let b = pair(Style::SpinRen, last);
            assert_eq!(b[0] - a[0], -60);
            assert_eq!(b[1] - a[1], if last == 0 { 0 } else { 60 });
            let c = pair(Style::SpinFlow, last);
            assert_eq!(c[0], a[0]);
            assert_eq!(c[1] - a[1], if last == 0 { -150 } else { 0 });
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
        v.cadence = 250u32.into();
        assert!(active(&v));
        v.cadence = 251u32.into();
        assert!(!active(&v));
        v.cadence = 500u32.into();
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
        let mut r = Route::start(&b, false);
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
    fn dig_ablation_starts_at_the_last_gap_and_counts_each_row_once() {
        // Visible holes at lock 342 of 626205-1. The upper gap returns
        // to column 5. It is a third run even though there are two columns.
        let mut b = Board::default();
        b.rise(1, 5);
        b.rise(2, 2);
        b.rise(5, 5);
        b.0[4] |= 1 << 8;
        assert_eq!(bands(&b, false), (7, 2));
        assert_eq!(bands(&b, true), (8, 1));
        let mut limited = Route::start(&b, false);
        let mut full = Route::start(&b, true);
        assert_eq!(limited.dig(1 << 7, 1), 0);
        assert_eq!(full.dig(1 << 7, 1), 1);
        assert_eq!(
            (full.rows, full.top, full.first_dig, full.switch),
            (7, 0, 1, 0)
        );
        assert_eq!(full.dig(0b11 << 5, 2), 2);
        assert_eq!((full.rows, full.top, full.switch), (5, 0, 2));
        assert_eq!(full.dig(0b11 << 3, 3), 2);
        assert_eq!((full.dug, full.switch), (5, 2));
        // A discontinuity separates an upper player-built well.
        for x in 0..9 {
            b.0[x] |= 1 << 9;
        }
        assert_eq!(bands(&b, true), (8, 1));
    }

    #[test]
    fn projected_crossfire_does_not_cancel_in_the_same_tick() {
        let mut r = Route::default();
        assert_eq!(r.exchange(Some((0, 5)), 4, None), 4);
        assert_eq!((r.counter.total, r.incoming), (4, 5));
        assert_eq!(r.exchange(Some((0, 6)), 3, None), 0);
        assert_eq!((r.counter.total, r.incoming), (0, 4));
        assert_eq!(r.exchange(Some((0, 0)), 5, None), 1);
        assert_eq!((r.counter.total, r.incoming), (1, 0));
    }

    #[test]
    fn estimated_rises_respect_speed_and_fifo_cancellation() {
        // A 500 ms delay expires at the next lock at 2 PPS, and the
        // third subsequent lock at 5 PPS. A clear can defer that rise.
        for delay in [1, 3] {
            let mut r = Route {
                receipts: [5, 3, 0],
                ..Default::default()
            };
            r.exchange(Some((0, 5)), 0, None);
            let period = if delay == 1 { 500 } else { 200 };
            let clock = threat::Schedule::new(period, period, Some(0));
            r.expire_threat(clock.window(0).due);
            assert_eq!((r.incoming, r.possible_rise), (5, 0));
            assert_eq!(r.exchange(Some((0, 3)), 2, None), 0);
            assert_eq!(r.incoming, 6);
            r.expire_threat(clock.window(delay).due);
            assert_eq!((r.incoming, r.possible_rise), (3, 3));
            r.expire_threat(clock.window(delay + 1).due);
            assert_eq!((r.incoming, r.possible_rise), (0, 6));
            assert_eq!(r.exchange(Some((0, 0)), 4, None), 4);
            assert_eq!(r.risen, 0);
        }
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
        reserve(&candidates, &mut beam, &Weights::default(), false);
        assert_eq!(
            beam.iter().map(|n| n.first).collect::<Vec<_>>(),
            [0, 6, 7, 8]
        );
        candidates[0].route.risen = 4;
        candidates[6].state = candidates[0].state;
        let mut beam = candidates[..4].to_vec();
        reserve(&candidates, &mut beam, &Weights::default(), true);
        assert_eq!(beam[1].first, 6);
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
        v.cadence = 500u32.into();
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
