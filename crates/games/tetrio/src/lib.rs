//! Offline S1 reference and S2 judge. The caller supplies resolved lock events.
mod attack;
mod s1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Season {
    S1,
    #[default]
    S2,
}

const S2_RISE_CAP: u64 = 8;

impl Season {
    pub(crate) const fn rise_cap(self) -> Option<u64> {
        match self {
            Self::S1 => None,
            Self::S2 => Some(S2_RISE_CAP),
        }
    }

    pub(crate) fn normalize(self, lock: Lock) -> Lock {
        match self {
            Self::S1 => s1::normalize(lock),
            Self::S2 => lock,
        }
    }
}
pub mod battle;
pub mod bot;
pub mod configured;
pub mod movement;
pub mod planner;
pub mod record;
pub mod rival;
pub mod solo;

use aotaka_core::{Board, Piece, Spin};
use std::collections::VecDeque;

/// Present only for a surviving last rotation. Test mobility before clearing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rotation {
    pub piece: Piece,
    pub immobile: bool,
    /// Standard T corner / kick result before All-Mini+.
    pub t_spin: Spin,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lock {
    pub lines: u8,
    pub garbage_lines: u8,
    pub perfect_clear: bool,
    pub rotation: Option<Rotation>,
}

impl Lock {
    fn valid(self) -> bool {
        self.lines <= 4
            && self.garbage_lines <= self.lines
            && (!self.perfect_clear || self.lines > 0)
            && (self.lines < 4 || self.rotation.is_none_or(|r| r.piece == Piece::I))
    }

    pub fn spin(self) -> Spin {
        match self.rotation {
            Some(Rotation {
                piece: Piece::T,
                t_spin: Spin::Full,
                ..
            }) => Spin::Full,
            Some(
                Rotation {
                    piece: Piece::T,
                    t_spin: Spin::Mini,
                    ..
                }
                | Rotation { immobile: true, .. },
            ) => Spin::Mini,
            _ => Spin::None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub season: Season,
    /// None means inactive. First qualifying clear is Some(0).
    pub b2b: Option<u32>,
    pub combo: Option<u32>,
    /// Time-scaled Surge, already included in raw.
    pub released: u64,
    pub raw: Vec<u64>,
    /// Lines removed from the old incoming queue.
    pub cancelled: u64,
    /// Subset of cancelled lines removed using opener credit.
    pub extra_cancelled: u64,
    /// Same-frame mutual cancellation after both old queues.
    pub crossed: u64,
    /// Remaining packets in arrival order.
    pub sent: Vec<u64>,
    pub risen: Vec<Packet>,
}

impl Outcome {
    /// Stored, unscaled Surge after this lock.
    pub fn charge(&self) -> u32 {
        if self.season == Season::S1 {
            0
        } else {
            attack::charge(self.b2b)
        }
    }
}

#[derive(Clone, Debug, Default)]
struct Player {
    queue: VecDeque<Packet>,
    locks: u64,
    sent: u64,
    b2b: Option<u32>,
    combo: Option<u32>,
    // A DPC entry needs an actual clean PC with one carry into the next bag.
    // This is an observation of prior locks, independent of search proposals.
    dpc_start: Option<u64>,
}

/// (recipient, frame, index) identifies one hole even across several rises.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Packet {
    pub frame: u32,
    pub index: u8,
    pub lines: u64,
}

impl Player {
    fn pending(&self) -> u64 {
        self.queue.iter().map(|p| p.lines).sum()
    }

    fn consume(&mut self, mut budget: u64, through: u32, mut taken: impl FnMut(Packet)) -> u64 {
        let initial = budget;
        while budget > 0 {
            let Some(p) = self.queue.front_mut() else {
                break;
            };
            if p.frame > through {
                break;
            }
            let count = p.lines.min(budget);
            taken(Packet { lines: count, ..*p });
            p.lines -= count;
            budget -= count;
            if p.lines == 0 {
                self.queue.pop_front();
            }
        }
        initial - budget
    }

    fn lock(&mut self, frame: u32, lock: Lock, assumptions: Assumptions) -> Outcome {
        let mut result = attack::S2.score(self.b2b, self.combo, frame, lock);
        self.b2b = result.b2b;
        self.combo = result.combo;
        if lock.lines == 0 {
            if let Some(through) = frame.checked_sub(assumptions.garbage_delay(Season::S2)) {
                self.consume(S2_RISE_CAP, through, |packet| result.risen.push(packet));
            }
        }
        self.locks += 1;
        let mut boosted = false;
        for (index, &packet) in result.raw.iter().enumerate() {
            if index == 0 || !assumptions.boost_once_per_lock {
                boosted =
                    self.locks <= OPENER_LOCKS && assumptions.boost(self.pending(), self.sent);
            }
            let used = self.consume(if boosted { packet * 2 } else { packet }, frame, |_| {});
            result.cancelled += used;
            result.extra_cancelled += used.saturating_sub(packet);
            if used < packet {
                result.sent.push(packet - used);
            }
        }
        result
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    InvalidLock,
    FrameOrder,
}

/// Boundaries that the public replay fields do not settle.
#[derive(Clone, Copy, Debug, Default)]
pub struct Assumptions {
    /// Off: strict comparison per the patch notes. On: Triangle's >=.
    pub boost_on_equal: bool,
    /// Off: compare again after each packet. On: keep the initial decision.
    pub boost_once_per_lock: bool,
    /// Off: active at send + 20 frames. On: strictly after.
    pub activate_after_boundary: bool,
}
pub(crate) const OPENER_LOCKS: u64 = 14;
impl Assumptions {
    pub(crate) fn garbage_delay(self, season: Season) -> u32 {
        match season {
            Season::S1 => 0,
            Season::S2 => 20 + u32::from(self.activate_after_boundary),
        }
    }
    fn boost(self, pending: u64, sent: u64) -> bool {
        pending > sent || (self.boost_on_equal && pending == sent)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Duel {
    season: Season,
    assumptions: Assumptions,
    players: [Player; 2],
    last_frame: Option<u32>,
}

impl Duel {
    pub fn for_season(season: Season) -> Self {
        Self {
            season,
            ..Self::default()
        }
    }
    pub fn season(&self) -> Season {
        self.season
    }

    pub fn new(assumptions: Assumptions) -> Self {
        Self {
            assumptions,
            ..Self::default()
        }
    }
    pub fn pending(&self) -> [u64; 2] {
        self.players.each_ref().map(Player::pending)
    }

    /// Both players must submit together. None is no lock, not a zero-line lock.
    pub fn step(
        &mut self,
        frame: u32,
        locks: [Option<Lock>; 2],
    ) -> Result<[Option<Outcome>; 2], Error> {
        if self.last_frame.is_some_and(|last| frame <= last) {
            return Err(Error::FrameOrder);
        }
        if locks.iter().flatten().any(|lock| !lock.valid()) {
            return Err(Error::InvalidLock);
        }
        self.last_frame = Some(frame);
        let mut outs: [Option<Outcome>; 2] = std::array::from_fn(|i| {
            locks[i].map(|lock| {
                let player = &mut self.players[i];
                let out = match self.season {
                    Season::S1 => s1::lock(player, frame, lock),
                    Season::S2 => player.lock(frame, lock, self.assumptions),
                };
                if lock.perfect_clear {
                    player.dpc_start = (player.locks % 7 == 6).then_some(player.locks);
                } else if !out.risen.is_empty()
                    || player
                        .dpc_start
                        .is_some_and(|start| player.locks - start >= 15)
                {
                    player.dpc_start = None;
                }
                out
            })
        });
        let totals = outs
            .each_ref()
            .map(|out| out.as_ref().map_or(0, |o| o.sent.iter().sum::<u64>()));
        // In the zero-turn S1 model, simultaneous attacks enter both meters
        // after settlement. There is no synthetic network cancellation.
        let crossed = match self.season {
            Season::S1 => 0,
            Season::S2 => totals[0].min(totals[1]),
        };
        for (i, out) in outs.iter_mut().enumerate() {
            let Some(out) = out else { continue };
            out.crossed = crossed;
            let mut left = crossed;
            out.sent.retain_mut(|lines| {
                let n = left.min(*lines);
                left -= n;
                *lines -= n;
                *lines > 0
            });
            for (index, &lines) in out.sent.iter().enumerate() {
                self.players[i].sent += lines;
                self.players[1 - i].queue.push_back(Packet {
                    frame,
                    index: index as u8,
                    lines,
                });
            }
        }
        Ok(outs)
    }
}

/// Indexed collection keeps beam ties in input order, independent of scheduling.
fn parallel_map<'a, T: Sync, R: Send>(
    jobs: &'a [T],
    workers: usize,
    f: impl Fn(&'a T) -> R + Sync,
) -> Vec<R> {
    #[cfg(target_arch = "wasm32")]
    let _ = workers;
    #[cfg(not(target_arch = "wasm32"))]
    if jobs.len() > 1 && workers != 1 {
        use rayon::prelude::*;
        use std::cell::RefCell;
        // The match driver searches both seats in sequence. Reuse one pool
        // across layers and turns, never the unconstrained global pool.
        thread_local! {
            static POOL: RefCell<Option<rayon::ThreadPool>> = const { RefCell::new(None) };
        }
        let limit = std::thread::available_parallelism().map_or(1, usize::from);
        let count = if workers == 0 {
            limit
        } else {
            workers.min(limit)
        };
        if count == 1 {
            return jobs.iter().map(f).collect();
        }
        return POOL.with_borrow_mut(|slot| {
            if slot
                .as_ref()
                .is_some_and(|pool| pool.current_num_threads() != count)
            {
                *slot = None;
            }
            let pool = slot.get_or_insert_with(|| {
                rayon::ThreadPoolBuilder::new()
                    .num_threads(count)
                    .build()
                    .expect("cannot start S2 search threads")
            });
            pool.install(|| jobs.par_iter().map(&f).collect())
        });
    }
    jobs.iter().map(f).collect()
}
