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

pub(crate) struct Routes {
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
            queue: Vec::with_capacity(128),
            seen: [u32::MAX; POSES * 3],
            winners: [false; POSES * 3],
            landed: [0; 12 * 4 * 3],
            ends: Vec::with_capacity(48),
        }
    }
}

impl Routes {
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
            || !rules.mode.ti()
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
        let lock = m.lock(f, active, key.drop);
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
        let mut routes = Routes::default();
        self.enumerate(&mut routes);
        routes
            .iter()
            .enumerate()
            .map(|(i, lock)| (lock, routes.path(i)))
            .collect()
    }

    pub(crate) fn enumerate(&self, routes: &mut Routes) {
        self.enumerate_from(routes, None);
    }

    pub(crate) fn enumerate_from(&self, routes: &mut Routes, from: Option<super::Continuing>) {
        let masks = self.masks();
        let indexed = Motion {
            masks: Some(&masks),
            ..*self
        };
        indexed.walk(routes, from);
    }

    fn walk(&self, routes: &mut Routes, from: Option<super::Continuing>) {
        routes.seen.fill(u32::MAX);
        routes.winners.fill(false);
        routes.landed.fill(0);
        routes.queue.clear();
        routes.ends.clear();
        let rotations: &[i8] = if self.piece == Piece::O {
            &[0]
        } else if self.rules.rotation_keys() == 1 {
            &[0, 1, -1]
        } else {
            &[0, 1, -1, 2, -2]
        };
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
        } else {
            for &irs in rotations {
                if irs == -2 && self.rules.controls.is_none() {
                    continue;
                }
                for x in [0, -1, 1] {
                    // Require one spare direction sample. With the inclusive
                    // DAS clock, DAS-1 charged ticks suffice at spawn.
                    if x != 0
                        && self.rules.controls.is_some()
                        && self.rules.entry_window() < self.rules.speed.das.max(3)
                    {
                        continue;
                    }
                    let entry = Entry { x, irs, late: 0 };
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
        let mut cursor = 0;
        let low = self.rules.speed.gravity < 5120;
        let commit = if self.rules.style == Style::Ars && !self.rules.mode.ti() {
            Drop::ExtraUp
        } else {
            self.commit_key()
        };
        while cursor < routes.queue.len() {
            let node = routes.queue[cursor];
            let parent = cursor as u16;
            cursor += 1;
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
            let sonic =
                low && self.rules.style == Style::Ars && self.fits(node.f.pose.shift(0, -1));
            if sonic {
                // Keep contact without locking so a later move can tuck.
                try_key(
                    node.f,
                    Input {
                        drop: Drop::Up,
                        ..Default::default()
                    },
                );
            }
            // AE TGM Type can also commit from the air in one frame.
            if !sonic || commit == Drop::ExtraUp {
                try_key(
                    node.f,
                    Input {
                        drop: commit,
                        ..Default::default()
                    },
                );
            }
            let mut half_turn = None;
            for &turn in rotations {
                let mut turned = node.f;
                if turn != 0 {
                    self.turn(&mut turned, turn);
                    if turned == node.f {
                        continue;
                    }
                    // Both 180-degree inputs often reach the same pose. They
                    // can use different kicks, so compare the complete flight.
                    if turn == 2 {
                        half_turn = Some(turned);
                    } else if turn == -2
                        && self.rules.controls.is_none()
                        && self.masks.is_some()
                        && half_turn == Some(turned)
                    {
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
        if low
            && self.rules.style == Style::Srs
            && self.piece == Piece::T
            && self.rules.mode == crate::Mode::Shiranui
            && self.board.0.iter().any(|&v| v > 1)
        {
            self.soft_spins(routes);
        }
    }

    // In low gravity, hard drop commits immediately. Descend to contact on a
    // held soft drop, then rotate before locking. The route still records every
    // frame. Only expand T starts whose three-corner test actually succeeds.
    fn soft_spins(&self, routes: &mut Routes) {
        let down = Input {
            x: 0,
            turn: 0,
            drop: Drop::Down,
        };
        for i in 0..routes.ends.len() {
            let (_, parent, key) = routes.ends[i];
            if key.drop != Drop::Up || key.turn != 0 {
                continue;
            }
            let node = routes.queue[parent as usize];
            let mut f = node.f;
            let mut depth = node.depth;
            while f.grounded == 0 && depth < 44 {
                depth += 1;
                if self.step(&mut f, down) {
                    break;
                }
            }
            if f.grounded == 0 || f.grounded >= self.rules.speed.lock {
                continue;
            }
            let released = depth > node.depth && self.rules.controls.is_some();
            let contact = f;
            if released && self.step(&mut f, Input::default()) {
                continue;
            }
            let prev = if released { Input::default() } else { node.key };
            let mut at = parent;
            for turn in [1, -1, 2, -2] {
                let mut rot = f;
                let key = Input {
                    x: 0,
                    turn,
                    drop: Drop::Up,
                };
                if self.rules.accepts(prev, key)
                    && self.step(&mut rot, key)
                    && self
                        .lock(rot, depth as u16 + u16::from(released) + 1, key.drop)
                        .spin
                        != crate::Spin::None
                {
                    if depth > node.depth && at == parent {
                        at = routes.queue.len() as u16;
                        routes.queue.push(Node {
                            f: contact,
                            parent,
                            key: down,
                            entry: node.entry,
                            depth,
                        });
                        if released {
                            routes.queue.push(Node {
                                f,
                                parent: at,
                                key: Input::default(),
                                entry: node.entry,
                                depth: depth + 1,
                            });
                            at += 1;
                        }
                    }
                    routes.finish(self, rot, at, key);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Block, Board, Charge, Mode, Position};
    use tetrisbot_core::supply::Stream;

    #[test]
    fn route_priority_preserves_the_original_timer_order() {
        let s = Position::new(Mode::AeMaster, Style::Srs, 1800);
        let m = Motion::new(&s.board, Piece::T.into(), s.physics());
        let mut f = m.spawn(Entry::default()).unwrap();
        let mut samples = Vec::new();
        for n in 0..2048 {
            f.forced = n & 1 != 0;
            f.floored = n & 2 != 0;
            f.grounded = (n / 4 % 15) as u8;
            f.charge.ticks = (n / 8 % 10) as u8;
            f.moves = (n / 3 % 17) as u8;
            f.turns = (n / 5 % 9) as u8;
            let key = (
                f.forced,
                f.floored,
                f.grounded,
                f.charge.ticks + 1 < 8,
                f.moves,
                f.turns,
            );
            samples.push((key, priority(f, 8)));
        }
        samples.sort_unstable();
        for w in samples.windows(2) {
            assert_eq!(w[0].0.cmp(&w[1].0), w[0].1.cmp(&w[1].1));
        }
    }

    #[test]
    #[ignore = "8,400 paired route sets including high stacks, overhangs and 2x2 minos"]
    fn every_indexed_route_matches_cell_search_and_replay() {
        compare_routes(false);
    }

    #[test]
    #[ignore = "8,400 sampled-button route sets across DAS, ARR and rotation binding settings"]
    fn sampled_routes_match_cell_search_and_tolerate_one_late_entry_sample() {
        compare_routes(true);
    }

    fn compare_routes(controlled: bool) {
        let mut rng = Stream(14);
        let (mut fast, mut slow) = (Routes::default(), Routes::default());
        let mut count = 0;
        let mut charged = 0;
        let mut buffered = 0;
        for mode in [
            Mode::Shirase,
            Mode::TiMaster,
            Mode::AeMaster,
            Mode::Shiranui,
        ] {
            for i in 0..300 {
                let level = match mode {
                    Mode::Shirase => [0, 300, 1200, 1300][i % 4],
                    Mode::TiMaster => [0, 160, 190, 251, 400, 500, 800, 998][i % 8],
                    Mode::AeMaster => [0, 300, 999, 1100, 1300, 1800, 2310][i % 7],
                    Mode::Shiranui => [0, 915][i % 2],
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
                        single: i % 5 == 0,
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
                    m.enumerate(&mut fast);
                    m.walk(&mut slow, None);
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
                        count += 1;
                    }
                }
            }
        }
        assert!(!controlled || charged > 0);
        eprintln!(
            "verified {count} timed paths, controls={controlled}, delayed={buffered}, charged={charged}"
        );
    }
}
