//! Bounded BFS over timed controls. This is a candidate generator, not a claim
//! of exhaustiveness. Keep a path to a pose again when the lock margin improves.
//! Each edge, including the final drop, passes through the frame interpreter.
use super::{Drop, Entry, Flight, Input, Lock, Motion, Path, Piece, Style};

const MAX_FRAMES: u8 = 14;
const MAX_STATES: usize = 512;
const SLIDE_RESERVE: usize = 128;
const POSES: usize = 12 * 28 * 4;
const NONE: u16 = u16::MAX;

// Lower wins. Lexicographic over two kick flags, grounded time, whether a
// repeat is ready on the next frame, then the two u8 reset counts. Keeping
// this key in the index avoids chasing a queued parent on every failed edge.
#[inline]
fn priority(f: Flight, das: u8) -> u32 {
    let uncharged = f.charge.ticks.saturating_add(1) < das;
    (u32::from(f.forced) << 26)
        | (u32::from(f.floored) << 25)
        | (u32::from(f.grounded) << 17)
        | (u32::from(uncharged) << 16)
        | (u32::from(f.moves) << 8)
        | u32::from(f.turns)
}

#[derive(Clone, Copy)]
struct Node {
    f: Flight,
    parent: u16,
    key: Input,
    entry: Entry,
    depth: u8,
}

// Only an uninterrupted entry hold can accumulate more ticks than active
// frames. Prefer its progress over grounded time so a cold tap at the same
// pose does not prune the first repeat. Retain button and ARR priority.
fn partial_priority(n: Node, das: u8, key: u32) -> u32 {
    let ticks = n.f.charge.ticks;
    let remaining = if n.entry.x != 0 && ticks > n.depth {
        das.saturating_sub(ticks)
    } else {
        32
    };
    // Grounded time <= MAX_FRAMES fits four bits. Repack below ARR (bit 24).
    (key & 0xff00_0000)
        | (u32::from(n.f.forced) << 23)
        | (u32::from(n.f.floored) << 22)
        | (u32::from(remaining) << 16)
        | (u32::from(n.f.grounded) << 12)
        | (key & 0x7ff)
}

pub(crate) struct Routes {
    partial_late: Option<u8>,
    queue: Vec<Node>,
    // Index the retained route by pose and horizontal direction. The queue
    // preserves the distinct timers, charge, kick and reset counters.
    seen: [u32; POSES * 3],
    winners: [bool; POSES * 3],
    landed: [u32; 12 * 4 * 3],
    ends: Vec<(Lock, u16, Input)>,
}

impl Default for Routes {
    fn default() -> Self {
        Self {
            partial_late: None,
            queue: Vec::with_capacity(128),
            seen: [u32::MAX; POSES * 3],
            winners: [false; POSES * 3],
            landed: [0; 12 * 4 * 3],
            ends: Vec::with_capacity(48),
        }
    }
}

impl Routes {
    pub(crate) fn with_partial_charge() -> Self {
        Self {
            partial_late: Some(0),
            ..Self::default()
        }
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = Lock> + '_ {
        self.ends.iter().map(|v| v.0)
    }

    pub(crate) fn path(&self, index: usize) -> Path {
        let (lock, mut id, key) = self.ends[index];
        let mut inputs = vec![Input::default(); lock.active as usize];
        inputs[lock.active as usize - 1] = key;
        loop {
            let node = self.queue[id as usize];
            if node.parent == NONE {
                return Path {
                    entry: node.entry,
                    inputs,
                };
            }
            let start = self.queue[node.parent as usize].depth as usize;
            inputs[start..node.depth as usize].fill(node.key);
            id = node.parent;
        }
    }

    // In low gravity Ti CLASSIC needs two extra states after sliding:
    // sonic drop and release before Down. Reserve space for completing
    // these paths even when other moves have filled the regular queue.
    fn can_extend_slide(&self, n: Node, rules: super::Physics) -> bool {
        if self.queue.len() >= MAX_STATES + SLIDE_RESERVE
            || rules.controls.is_none()
            || rules.style != Style::Ars
            || rules.speed.gravity >= 5120
        {
            return false;
        }
        n.key.drop == Drop::Up
            || n.key == Input::default() && self.queue[n.parent as usize].key.drop == Drop::Up
            || n.key.turn == 0 && n.f.charge.ticks >= rules.speed.das
    }

    #[inline]
    fn push(&mut self, n: Node, rules: super::Physics) {
        if n.depth >= MAX_FRAMES
            || self.queue.len() >= MAX_STATES && !self.can_extend_slide(n, rules)
        {
            return;
        }
        let f = n.f;
        let p = f.pose;
        let index = (((p.y as usize * 12 + (p.x + 1) as usize) * 4 + p.r as usize) * 3)
            + (f.charge.dir + 1) as usize;
        let das = rules.speed.das;
        let mut key = priority(f, das);
        if let Some(c) = rules.controls {
            // Retain progress through ARR without flooding the bounded queue
            // with every partial DAS charge at the same pose.
            let wait = if f.charge.ticks < das {
                c.arr
            } else {
                c.arr.saturating_sub(f.charge.ticks - das)
            };
            // At an equivalent pose prefer free buttons. The exact prior
            // direction and rotation still travel with every retained node.
            let held = n.key.turn.unsigned_abs() + u8::from(n.key.drop != Drop::None);
            key = (u32::from(held) << 29)
                | (u32::from(wait.saturating_sub(1)) << 24)
                | ((key >> 16) << 10)
                | (u32::from(f.moves) << 5)
                | u32::from(f.turns);
        }
        if self
            .partial_late
            .is_some_and(|late| rules.entry_window().saturating_sub(late) < das.saturating_sub(1))
        {
            key = partial_priority(n, das, key);
        }
        if key >= self.seen[index] {
            return;
        }
        self.seen[index] = key;
        self.queue.push(n);
    }

    fn finish(&mut self, m: &Motion<'_>, f: Flight, parent: u16, key: Input) {
        if m.masks.is_some() {
            // BFS keeps the first identical landing. Only T changes its spin
            // at a fixed pose, depending on no rotation / normal / fifth kick.
            let spin_key = match (m.piece, f.kick) {
                (Piece::T, 5) => 2,
                (Piece::T, 1..) => 1,
                _ => 0,
            };
            let p = f.pose;
            let idx = ((p.x + 1) as usize * 4 + p.r as usize) * 3 + spin_key;
            let bit = 1 << p.y;
            if self.landed[idx] & bit != 0 {
                return;
            }
            self.landed[idx] |= bit;
        }
        let active = self.queue[parent as usize].depth as u16 + 1;
        let lock = m.lock(f, active);
        let (x, y) = lock.cells[0];
        let r = match m.piece {
            Piece::O => 0,
            Piece::I | Piece::S | Piece::Z => f.pose.r % 2,
            _ => f.pose.r,
        };
        let slot = ((y as usize * 12 + x as usize) * 4 + r as usize) * 3 + lock.spin as usize;
        if !self.winners[slot] {
            self.winners[slot] = true;
            self.ends.push((lock, parent, key));
        }
    }
}

impl Motion<'_> {
    pub fn landings(&self) -> Vec<(Lock, Path)> {
        self.collect_landings(Routes::default())
    }

    /// Offline alternative to landings(). Keep the first neutral_frames
    /// updates neutral (including lead), then optionally delay the chord
    /// one more update. For line clears use the PREVIOUS speed's clear
    /// length to exclude animation, or zero to allow all of it. The returned
    /// paths encode this exact schedule, not a guarantee under later delivery.
    pub fn partial_landings(
        &self,
        neutral_frames: u8,
        late: bool,
    ) -> Result<Vec<(Lock, Path)>, String> {
        let controls = self
            .rules
            .controls
            .ok_or("partial DAS requires sampled controls")?;
        controls.validate()?;
        if neutral_frames > self.rules.entry {
            return Err("neutral prefix exceeds entry".into());
        }
        let extra = neutral_frames
            .saturating_sub(controls.lead)
            .saturating_add(u8::from(late));
        Ok(self.collect_landings(Routes {
            partial_late: Some(extra),
            ..Routes::default()
        }))
    }

    fn collect_landings(&self, mut routes: Routes) -> Vec<(Lock, Path)> {
        self.enumerate(&mut routes);
        routes
            .iter()
            .enumerate()
            .map(|(i, lock)| (lock, routes.path(i)))
            .collect()
    }

    pub(crate) fn enumerate(&self, routes: &mut Routes) {
        let _ = self.enumerate_from(routes, None, || true);
    }

    /// An interrupted batch exposes no landings, even if some locks were found.
    #[must_use]
    pub(crate) fn enumerate_from(
        &self,
        routes: &mut Routes,
        from: Option<super::Continuing>,
        keep_going: impl FnMut() -> bool,
    ) -> bool {
        let masks = self.masks();
        let indexed = Motion {
            masks: Some(&masks),
            ..*self
        };
        indexed.walk(routes, from, keep_going)
    }

    fn walk(
        &self,
        routes: &mut Routes,
        from: Option<super::Continuing>,
        mut keep_going: impl FnMut() -> bool,
    ) -> bool {
        routes.seen.fill(u32::MAX);
        routes.winners.fill(false);
        routes.landed.fill(0);
        routes.queue.clear();
        routes.ends.clear();
        self.seed_routes(routes, from);
        let mut cursor = 0;
        while cursor < routes.queue.len() {
            // Bound work between clock reads without charging settlement nodes.
            if cursor % 8 == 0 && !keep_going() {
                routes.ends.clear();
                routes.queue.clear();
                return false;
            }
            self.expand_route(routes, cursor as u16);
            cursor += 1;
        }
        true
    }

    fn rotations(&self) -> &'static [i8] {
        if self.piece == Piece::O {
            &[0]
        } else {
            &[0, 1, -1]
        }
    }

    fn seed_routes(&self, routes: &mut Routes, from: Option<super::Continuing>) {
        if let Some(start) = from {
            routes.push(
                Node {
                    f: start.f,
                    key: start.key,
                    entry: start.entry,
                    parent: NONE,
                    depth: 0,
                },
                self.rules,
            );
            return;
        }
        for &irs in self.rotations() {
            for x in [0, -1, 1] {
                let Some(entry) = self.rules.entry_candidate(x, irs, routes.partial_late) else {
                    continue;
                };
                if let Some(f) = self.spawn(entry) {
                    routes.push(
                        Node {
                            f,
                            entry,
                            key: entry.held(),
                            parent: NONE,
                            depth: 0,
                        },
                        self.rules,
                    );
                }
            }
        }
    }

    fn expand_route(&self, routes: &mut Routes, parent: u16) {
        let commit = self.commit_key();
        let low = self.rules.speed.gravity < 5120;
        let node = routes.queue[parent as usize];
        let depth = node.depth + 1;
        let mut try_key = |mut f: Flight, key: Input| {
            if !self.rules.accepts(node.key, key) {
                return;
            }
            if self.translate(&mut f, key) {
                routes.finish(self, f, parent, key);
            } else {
                routes.push(
                    Node {
                        f,
                        parent,
                        key,
                        entry: node.entry,
                        depth,
                    },
                    self.rules,
                );
            }
        };
        let sonic = low && self.rules.style == Style::Ars && self.fits(node.f.pose.shift(0, -1));
        try_key(
            node.f,
            Input {
                drop: if sonic { Drop::Up } else { commit },
                ..Default::default()
            },
        );
        for &turn in self.rotations() {
            let mut turned = node.f;
            if turn != 0 {
                self.turn(&mut turned, turn);
                if turned == node.f {
                    continue;
                }
            }
            for x in [0, -1, 1] {
                if x == 0
                    && turn == 0
                    && node.f.charge.dir == 0
                    && (self.rules.controls.is_none() || node.key == Input::default())
                {
                    continue;
                }
                try_key(
                    turned,
                    Input {
                        x,
                        turn,
                        drop: Drop::None,
                    },
                );
            }
            if turn != 0 && !low {
                try_key(
                    turned,
                    Input {
                        x: 0,
                        turn,
                        drop: commit,
                    },
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::supply::Stream;
    use crate::{Block, Board, Charge, Mode, Position};

    #[test]
    fn interrupted_walk_discards_locks_and_can_reuse_storage() {
        let s = Position::new(Mode::Shirase, Style::Srs, 0);
        let motion = Motion::new(&s.board, Piece::T.into(), s.physics());
        let mut routes = Routes::default();
        let mut probes = 0;
        assert!(!motion.enumerate_from(&mut routes, None, || {
            probes += 1;
            probes < 3
        }));
        assert_eq!(probes, 3);
        assert!(routes.iter().next().is_none());
        assert!(routes.queue.is_empty());

        let expected = motion.landings();
        assert!(!expected.is_empty());
        motion.enumerate(&mut routes);
        let actual: Vec<_> = routes
            .iter()
            .enumerate()
            .map(|(i, l)| (l, routes.path(i)))
            .collect();
        assert_eq!(actual, expected);
    }

    #[test]
    fn compare_ti_routes() {
        compare_routes(true);
        compare_routes(false);
    }
    fn compare_routes(controlled: bool) {
        let mut rng = Stream(14);
        let (mut fast, mut slow) = (Routes::default(), Routes::default());
        let mut count = 0;
        let mut charged = 0;
        let mut buffered = 0;
        for mode in [Mode::Shirase, Mode::TiMaster] {
            for i in 0..300 {
                let level = match mode {
                    Mode::Shirase => [0, 300, 1200, 1300][i % 4],
                    Mode::TiMaster => [0, 160, 190, 251, 400, 500, 800, 998][i % 8],
                };
                let style = if rng.below(2) == 0 {
                    Style::Ars
                } else {
                    Style::Srs
                };
                let mut s = Position::new(mode, style, level);
                let top = 1 + rng.below(22) as u64;
                s.board = Board(std::array::from_fn(|_| {
                    let n = rng.below(top);
                    ((1 << n) - 1) & (rng.below(1 << 22) | rng.below(1 << 22)) as u64
                }));
                s.entry = rng.below(24) as u8;
                s.charge = Charge {
                    dir: rng.below(3) as i8 - 1,
                    ticks: rng.below(10) as u8,
                };
                if controlled {
                    s.controls = Some(crate::Controls {
                        arr: 1 + (i % 3) as u8,
                        lead: 1 + (i % 2) as u8,
                        das: match i % 11 {
                            0 => Some(1),
                            1 => Some(32),
                            _ => None,
                        },
                    });
                    if s.entry == 0 {
                        s.charge = Charge::default();
                    }
                }
                for piece in [
                    Piece::I,
                    Piece::O,
                    Piece::T,
                    Piece::S,
                    Piece::Z,
                    Piece::J,
                    Piece::L,
                ] {
                    let m = Motion::new(
                        &s.board,
                        Block {
                            piece,
                            turn: rng.below(4) as u8,
                        },
                        s.physics(),
                    );
                    let (n, b, c) = check_piece(&m, &mut fast, &mut slow, controlled);
                    count += n;
                    buffered += b;
                    charged += c;
                }
            }
        }
        assert!(!controlled || charged > 0);
        eprintln!(
            "verified {count} timed paths, controls={controlled}, delayed={buffered}, charged={charged}"
        );
    }

    fn check_piece(
        m: &Motion<'_>,
        fast: &mut Routes,
        slow: &mut Routes,
        controlled: bool,
    ) -> (usize, usize, usize) {
        let (mut buffered, mut charged) = (0, 0);
        m.enumerate(fast);
        assert!(m.walk(slow, None, || true));
        assert_eq!(fast.ends.len(), slow.ends.len());
        for (j, lock) in fast.iter().enumerate() {
            let p = fast.path(j);
            assert_eq!(p, slow.path(j));
            assert_eq!(lock, slow.ends[j].0);
            assert_eq!(m.replay(&p).unwrap(), lock);
            if controlled && (p.entry.x != 0 || p.entry.irs != 0) {
                let mut observed = p.clone();
                observed.entry.late = 1;
                assert_eq!(m.replay(&observed), Ok(lock));
                buffered += 1;
                charged += usize::from(p.entry.x != 0);
            }
        }
        (fast.ends.len(), buffered, charged)
    }
}
