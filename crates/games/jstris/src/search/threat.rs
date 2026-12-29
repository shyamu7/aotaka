//! Three-lock PC opportunities on the *public* opposing field.
//! A witness is a possible reply, not the opponent's commitment.
use super::{live::View, *};
use std::time::Instant;

mod rising;
pub(crate) use rising::{Conditional, rising_pc};

pub(crate) const VISIBLE: u64 = (1 << 20) - 1;

/// Times are relative to our current lock, not to the last enemy lock.
#[derive(Clone, Copy, Default)]
pub(crate) struct Schedule {
    pub ours: crate::Cadence,
    pub times: [u32; 3],
    pub known: bool,
    // Only predicted non-clears may turn queued sends into raised lines.
    // A zero-attack clear still blocks incoming garbage.
    pub quiet: [bool; 3],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Response {
    #[default]
    Normal,
    Forecast,
    Rush(u8),
    Guard(usize),
    Cover,
}

#[derive(Clone, Copy)]
pub(super) struct Window {
    pub known: bool,
    pub start: usize,
    pub before: usize,
    pub through: usize,
    pub due: usize,
    pub release: Option<usize>,
}

impl Schedule {
    pub(crate) fn actionable(self, alert: Option<Alert>) -> Option<(usize, u8)> {
        let a = alert?;
        let k = a.target?;
        let amount = a.sends?[k - 1];
        // If the arrival is outside our six-lock horizon, recheck next turn.
        (self.known && self.times[k - 1] <= self.ours.elapsed(5) && amount >= 4)
            .then_some((k, amount))
    }

    pub(super) fn response(self, style: live::Style, alert: Option<Alert>) -> Response {
        let Some((k, amount)) = self.actionable(alert) else {
            return Response::Normal;
        };
        match style {
            live::Style::PcForecast => Response::Forecast,
            live::Style::PcRush => Response::Rush(amount),
            live::Style::PcGuard => Response::Guard(k),
            _ => Response::Normal,
        }
    }
    /// A legal PC alone says little about intent. A single matching packet
    /// lets the route test a conditional rise without assigning its hole.
    pub(super) fn check_spawn(self, alert: Option<Alert>, forecast: [u8; 3]) -> bool {
        let Some((k, amount)) = self.actionable(alert) else {
            return false;
        };
        let mut packet = [0; 3];
        packet[k - 1] = amount;
        forecast == packet
            && alert.and_then(|a| a.sends) == Some(packet)
            && self.times[k - 1] + crate::rules::GARBAGE_DELAY_MS <= self.ours.elapsed(5)
    }

    pub fn new(
        ours: impl Into<crate::Cadence>,
        theirs: impl Into<crate::Cadence>,
        offset: Option<u32>,
    ) -> Self {
        let (ours, theirs) = (ours.into(), theirs.into());
        Self {
            ours,
            times: std::array::from_fn(|i| offset.unwrap_or(0) + theirs.elapsed(i)),
            known: offset.is_some(),
            quiet: [false; 3],
        }
    }

    pub(super) fn window(self, ply: usize) -> Window {
        let now = self.ours.elapsed(ply);
        Window {
            known: self.known,
            release: self
                .known
                .then(|| release(now, &self.times, &self.quiet))
                .flatten(),
            start: if ply == 0 {
                0
            } else {
                self.times
                    .partition_point(|t| *t <= self.ours.elapsed(ply - 1))
            },
            before: self.times.partition_point(|t| *t < now),
            through: self.times.partition_point(|t| *t <= now),
            due: self
                .times
                .partition_point(|t| *t + crate::rules::GARBAGE_DELAY_MS <= now),
        }
    }
}

/// First forecast lock where this new send could rise. A missing prediction
/// never asserts a non-clear. The judge always handles the actual queue.
pub(super) fn release<const N: usize>(
    now: u32,
    times: &[u32; N],
    quiet: &[bool; N],
) -> Option<usize> {
    let due = now + crate::rules::GARBAGE_DELAY_MS;
    (0..N).find(|&i| quiet[i] && times[i] >= due)
}

/// Net sends still able to intercept a future counterattack. Group packets
/// by their first eligible non-clear. A later send cannot rise earlier.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Credit {
    pub total: u8,
    // Up to four enemy locks in Coach, three in the standard forecast.
    due: [u8; 4],
}

impl Credit {
    pub fn send(&mut self, n: u8, release: Option<usize>) {
        self.total += n;
        if let Some(i) = release {
            self.due[i] += n;
        }
    }

    pub fn receive(&mut self, i: usize, n: u8) -> u8 {
        if n == 0 {
            self.total -= std::mem::take(&mut self.due[i]);
            return 0;
        }
        let mut cancel = self.total.min(n);
        let net = n - cancel;
        self.total -= cancel;
        if cancel > 0 && self.due != [0; 4] {
            for bucket in &mut self.due {
                let used = cancel.min(*bucket);
                *bucket -= used;
                cancel -= used;
                if cancel == 0 {
                    break;
                }
            }
        }
        net
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Alert {
    pub target: Option<usize>,
    pub clipped: bool,
    pub rise_possible: bool,
    pub checked: bool,
    pub interrupted: bool,
    pub nodes: usize,
    // Net sends for one legal line, zero-padded after the PC. This
    // already accounts for known packets, never for new simultaneous fire.
    pub sends: Option<[u8; 3]>,
}

impl Alert {
    pub fn report(self) -> serde_json::Value {
        serde_json::json!({
            "target":self.target, "clipped":self.clipped, "rise_possible":self.rise_possible,
            "checked":self.checked, "interrupted":self.interrupted,
            "nodes":self.nodes, "sends":self.sends
        })
    }
}

pub(crate) fn scan(v: &View, check: bool, deadline: Option<Instant>) -> Alert {
    let board = Board(v.board.0.map(|c| c & VISIBLE));
    let mut alert = Alert {
        clipped: board.0.iter().any(|c| c & (1 << 19) != 0),
        // Only a rise on the first or second lock can precede a PC.
        // Never guess the hole. Refresh on the very next observation.
        rise_possible: !v.packets.is_empty()
            || v.delayed.iter().any(|&(_, ms)| ms <= v.cadence.elapsed(1)),
        ..Default::default()
    };
    if alert.clipped {
        return alert;
    }
    // 4k mod 10 is distinct for k in 1..=3. There is at most one target.
    let Some((k, rows)) =
        pc::targets(&board, 3, 12).find(|&(k, r)| r <= 4 * k as u32 && pc::fillable(board, r))
    else {
        return alert;
    };
    alert.target = Some(k);
    if check {
        let delayed = std::array::from_fn(|ply| {
            v.delayed
                .iter()
                .filter(|(_, ms)| *ms > v.cadence.elapsed(ply))
                .map(|&(n, _)| u32::from(n))
                .sum()
        });
        let state = State {
            board,
            cursor: 0,
            held: v.held,
            chain: v.chain,
            pending: v.due() + delayed[0],
        };
        let mut probe = Probe {
            queue: &v.queue,
            rotations: v.rotations,
            delayed,
            deadline,
            alert: &mut alert,
        };
        let sends = probe.find(state, rows, 0, k);
        alert.checked = !alert.interrupted;
        alert.sends = sends;
    }
    alert
}

struct Probe<'a> {
    queue: &'a [Piece; 6],
    rotations: moves::Rotations,
    delayed: [u32; 3],
    deadline: Option<Instant>,
    alert: &'a mut Alert,
}

impl Probe<'_> {
    // Unlike the own-board solver, don't impose a four/six-row cap or a
    // combo preference. A clear may cancel the last due packet, allowing a
    // later quiet move. Track the FIFO suffix separately at each ply.
    fn find(&mut self, state: State, rows: u32, ply: usize, target: usize) -> Option<[u8; 3]> {
        if self.deadline.is_some_and(|end| Instant::now() >= end) {
            self.alert.interrupted = true;
            return None;
        }
        if ply > 0 && !pc::fillable(state.board, rows) {
            return None;
        }
        let rotations = self.rotations;
        for (_, after, piece, _) in choices(state, self.queue) {
            let mut result = None;
            rotations.for_each_lock_below(&state.board, piece, rows, |cells, spin| {
                if result.is_some() || self.alert.interrupted {
                    return;
                }
                self.alert.nodes += 1;
                let mut next = after;
                let clear = next.board.lock_cells(&cells);
                if clear == 0 && state.pending > self.delayed[ply] {
                    return;
                }
                let pc = next.board == Board::default();
                let raw = next.chain.score(clear, spin, pc).total();
                let cancel = state.pending.min(u32::from(raw));
                next.pending -= cancel;
                let suffix = if ply + 1 == target {
                    pc.then_some([0; 3])
                } else {
                    self.find(next, rows - u32::from(clear), ply + 1, target)
                };
                if let Some(mut line) = suffix {
                    line[ply] = raw - cancel as u8;
                    result = Some(line);
                }
            });
            if result.is_some() || self.alert.interrupted {
                return result;
            }
        }
        None
    }
}

#[cfg(test)]
mod tests;
