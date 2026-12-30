//! One input slot per 60 Hz frame. Lowercase directions stay pressed.
//! Fixed point makes the league ramp exactly 35 units per frame after 7200.
use super::{Field, Fits, HEIGHT, Landing, Piece, Pose, SPAWN, Shape, Step, Timing, step};

const CELL: u32 = 600_000;
const UNIT: u32 = 10 * CELL; // distance accumulator keeps tenths of a frame

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Handling {
    /// Tenths of a frame. ARR zero slides to obstruction.
    pub das: u16,
    pub arr: u16,
    pub dcd: u16,
    /// 1..=40, 41 for instant soft drop.
    pub sdf: u8,
    pub lock_delay: u16,
    pub reset_limit: u8,
    pub allow_180: bool,
    /// None uses league gravity. Override is in thousandths of a cell/frame.
    pub fixed_gravity: Option<u16>,
    /// Strictly greater than the delay in Triangle. Allow the inclusive alternative.
    pub inclusive_delay: bool,
    /// Reproduce the fractional gravity and kicks of s2-local-v1 recordings.
    pub legacy_fall: bool,
}

impl Default for Handling {
    fn default() -> Self {
        Self {
            das: 60,
            arr: 0,
            dcd: 0,
            sdf: 41,
            lock_delay: 30,
            reset_limit: 15,
            allow_180: true,
            fixed_gravity: None,
            inclusive_delay: false,
            legacy_fall: false,
        }
    }
}
impl Handling {
    pub fn gravity_units(self, frame: u32) -> u32 {
        self.fixed_gravity
            .map_or_else(
                || 12000u32.saturating_add(frame.saturating_sub(7200).saturating_mul(35)),
                |m| u32::from(m) * 600,
            )
            .min(20 * CELL)
    }
}

struct World {
    field: Field,
    shape: Shape,
    masks: Fits,
    h: Handling,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct State {
    last: Step,
    frame: u32,
    fall: u32,
    lowest: i8,
    direction: u8,
    held: i64,
    contact: u32,
    resets: u8,
    rotations: u16,
    rotation_resets: u8,
    kicks: u16,
}
impl World {
    fn spawn(
        field: Field,
        piece: Piece,
        h: Handling,
        start: u32,
        clutch: bool,
    ) -> Option<(Self, State)> {
        if !field.valid() || !(1..=41).contains(&h.sdf) {
            return None;
        }
        let shape = Shape::new(piece);
        let masks = Fits::new(field, &shape);
        // Matrix origin 22.04, north-state pivot one row below the origin.
        let mut p = SPAWN.shift(0, 1);
        while !masks.test(p) {
            if !clutch || p.y >= HEIGHT {
                return None;
            }
            p.y += 1;
        }
        if h.gravity_units(start) == 20 * CELL {
            p = masks.drop(p);
        }
        let s = State {
            last: Step::moved(p),
            frame: start,
            fall: UNIT * 96 / 100,
            lowest: p.y,
            direction: 0,
            held: 0,
            contact: 0,
            resets: 0,
            rotations: 0,
            rotation_resets: 0,
            kicks: 0,
        };
        Some((
            Self {
                field,
                shape,
                masks,
                h,
            },
            s,
        ))
    }

    fn manipulate(&self, s: &mut State, k: u8) -> bool {
        let t = Timing {
            allow_180: self.h.allow_180,
            ..Timing::default()
        };
        let next = if !self.h.legacy_fall
            && self.shape.piece == Piece::O
            && matches!(k, b'A' | b'C' | b'F')
        {
            // Stationary O turns affect the timer, but need no new geometry.
            Step {
                pose: s.last.pose,
                kick: Some((k, (0, 0))),
            }
        } else {
            let Some(next) = step(self.shape.piece, s.last.pose, k, t, |p| self.masks.test(p))
            else {
                return false;
            };
            next
        };
        if next.kicked() {
            s.kicks = s.kicks.saturating_add(1);
            // A successful offset puts the matrix 0.1 cells below the
            // ceiling of its new row. In-place turns retain the old phase.
            // Triangle's maximum-movement guard tests the pre-turn count.
            if !self.h.legacy_fall && s.rotations <= u16::from(self.h.reset_limit) + 15 {
                s.fall = UNIT / 10;
            }
        }
        if next.kick.is_some() {
            s.rotations = s.rotations.saturating_add(1);
            s.rotation_resets = (s.rotation_resets + 1).min(63);
        }
        s.last = next;
        s.resets = s.resets.saturating_add(1);
        // At 20G an ARR burst can descend into a gap partway to the wall.
        if self.h.gravity_units(s.frame) == 20 * CELL && matches!(k, b'L' | b'R') {
            self.descend(s, self.masks.drop(s.last.pose));
        }
        if s.resets < self.h.reset_limit {
            s.contact = 0;
        }
        true
    }

    fn shift(&self, s: &mut State, key: u8, dt: u32) {
        let old = s.held;
        s.held += i64::from(dt);
        let (das, arr) = (i64::from(self.h.das), i64::from(self.h.arr));
        if s.held < das {
            return;
        }
        let repeats = if arr == 0 {
            10
        } else {
            let count = |t| if t < das { 0 } else { 1 + (t - das) / arr };
            count(s.held) - if old == 0 { 0 } else { count(old) }
        };
        for _ in 0..repeats {
            if !self.manipulate(s, key.to_ascii_uppercase()) {
                break;
            }
        }
    }

    fn descend(&self, s: &mut State, p: Pose) {
        if p.y < s.last.pose.y {
            s.last = Step::moved(p);
            self.new_low(s, p);
        }
    }

    fn new_low(&self, s: &mut State, p: Pose) {
        if p.y < s.lowest {
            s.lowest = p.y;
            s.resets = 0;
            s.rotation_resets = 0;
            // Replenishing movement resets is distinct from spending
            // one to reset the contact timer on a successful input.
            if self.h.legacy_fall {
                s.contact = 0;
            }
        }
    }

    // Split on a frame or input boundary. The active direction is resolved by
    // the caller when both horizontal keys are down.
    fn interval(&self, s: &mut State, input: Segment, dt: u32) -> Option<bool> {
        let key = match input.direction {
            -1 => b'l',
            0 => 0,
            1 => b'r',
            _ => return None,
        };
        if s.direction != key {
            s.direction = key;
            s.held = 0;
            if key != 0 {
                self.manipulate(s, key.to_ascii_uppercase());
            }
        }
        match input.tap {
            b'H' => {
                self.descend(s, self.masks.drop(s.last.pose));
                return Some(true);
            }
            b'L' | b'R' | b'C' | b'A' | b'F' => {
                if input.tap == b'F' && !self.h.allow_180 {
                    return None;
                }
                if self.manipulate(s, input.tap)
                    && key != 0
                    && matches!(input.tap, b'C' | b'A' | b'F')
                    && self.h.dcd > 0
                {
                    s.held = s.held.min(i64::from(self.h.das) - i64::from(self.h.dcd));
                }
            }
            b'.' => (),
            _ => return None,
        }
        if key != 0 {
            self.shift(s, key, dt);
        }
        let g = self.h.gravity_units(s.frame);
        let mut amount = match (input.soft, self.h.sdf) {
            (true, 41) => 400 * CELL * dt,
            (true, n) => (g.max(CELL / 20) * u32::from(n)).min(400 * CELL) * dt,
            _ => g * dt,
        };
        if !self.h.legacy_fall {
            let extra = s
                .rotation_resets
                .saturating_sub(self.h.reset_limit.saturating_add(15));
            amount += u32::from(extra) * (CELL / 2) * dt;
        }
        let p = s.last.pose;
        let floor = self.masks.drop(p);
        let gap = (p.y - floor.y) as u32;
        let distance = amount + s.fall;
        let rows = (distance / UNIT).min(gap);
        self.descend(s, p.shift(0, -(rows as i8)));
        if !self.h.legacy_fall && rows == 0 && amount != 0 && gap != 0 {
            // A downward kick followed by an accepted fractional fall
            // may set a new low even without crossing another row.
            self.new_low(s, p);
        }
        // A fractional final step can enter the last free row. Keep its
        // remainder if it succeeded, but never accrue blocked gravity.
        if rows < gap || (!self.h.legacy_fall && gap != 0 && amount <= gap * UNIT) {
            s.fall = distance % UNIT;
            // Even at the reset limit a fully accepted gravity step
            // does not consult the lock timer until the next obstruction.
            return Some(false);
        }
        if s.resets >= self.h.reset_limit {
            return Some(true);
        }
        // Only blocked gravity consumes lock time. Reaching a new row
        // on a fractional fall does not by itself consume the delay.
        if amount > gap * UNIT {
            s.contact += dt;
        }
        let delay = u32::from(self.h.lock_delay) * 10;
        Some(s.contact > delay || (self.h.inclusive_delay && s.contact >= delay))
    }

    fn advance(&self, s: &mut State, key: u8) -> Option<bool> {
        let mut input = Segment::wait(10);
        match key {
            b'l' => input.direction = -1,
            b'r' => input.direction = 1,
            b'S' => input.soft = true,
            _ => input.tap = key,
        }
        let locked = self.interval(s, input, 10)?;
        s.frame = s.frame.checked_add(1)?;
        Some(locked)
    }

    /// Try real inputs before an idle frame would lock the piece. Do
    /// not leave the ledge, erase a spin, or rely on blocked taps for time.
    fn extend_wait(&self, s: State, available: u32) -> Option<(State, &'static str)> {
        if self.shape.piece == Piece::O && !self.h.legacy_fall {
            let mut next = s;
            // Even a two-wide well leaves room for this in-place turn.
            // Require upward mobility so the reset cannot create a Mini.
            return (self.masks.test(s.last.pose.shift(0, 1))
                && self.advance(&mut next, b'C') == Some(false)
                && next.last.pose == s.last.pose
                && next.resets < self.h.reset_limit)
                .then_some((next, "C"));
        }
        let resets = s.resets.checked_add(2)?;
        if available < 2 || resets >= self.h.reset_limit {
            return None;
        }
        let pairs: &[&str] = if s.last.kick.is_none() {
            &["LR", "RL"]
        } else {
            &["CA", "AC", "FF"]
        };
        for &taps in pairs {
            let mut next = s;
            let keys = taps.as_bytes();
            if self.advance(&mut next, keys[0]) != Some(false) || next.last.pose == s.last.pose {
                continue;
            }
            if self.advance(&mut next, keys[1]) == Some(false)
                && next.resets == resets
                && next.last.pose == s.last.pose
                && next.last.kick.map(|v| v.1) == s.last.kick.map(|v| v.1)
            {
                return Some((next, taps));
            }
        }
        None
    }

    fn finish(&self, s: State, path: String) -> Landing {
        let cells = self.shape.cells(s.last.pose);
        let rotation = self
            .field
            .rotation(&self.shape, s.last, |p| self.masks.test(p));
        let (lock, after) = self.field.clear(cells, rotation);
        Landing {
            cells,
            frames: path.len() as u32,
            path,
            kicks: s.kicks,
            rotation_input: s.last.rotation_input(),
            lock,
            after,
        }
    }
}

pub enum Tick {
    Falling,
    Locked(Landing),
}
pub struct Flight {
    world: World,
    state: State,
    path: String,
    done: bool,
}

impl Flight {
    pub fn new(field: Field, piece: Piece, h: Handling, start: u32, clutch: bool) -> Option<Self> {
        let (world, state) = World::spawn(field, piece, h, start, clutch)?;
        Some(Self {
            world,
            state,
            path: String::new(),
            done: false,
        })
    }
    pub fn anchor(&self) -> (i8, i8) {
        (self.state.last.pose.x, self.state.last.pose.y)
    }
    /// Current cells before the next input, or the final cells before line clears.
    pub fn cells(&self) -> super::Cells {
        self.world.shape.cells(self.state.last.pose)
    }
    pub fn tick(&mut self, key: u8) -> Option<Tick> {
        if self.done {
            return None;
        }
        let mut next = self.state;
        self.done = self.world.advance(&mut next, key)?;
        self.state = next;
        self.path.push(char::from(key));
        Some(if self.done {
            Tick::Locked(self.world.finish(next, std::mem::take(&mut self.path)))
        } else {
            Tick::Falling
        })
    }
}
impl Field {
    /// Check the next spawn for every child without building the other 43
    /// pivot masks. Actual motion still uses Flight.
    pub(crate) fn can_spawn(&self, piece: Piece, h: Handling, clutch: bool) -> bool {
        if !self.valid() || !(1..=41).contains(&h.sdf) {
            return false;
        }
        let north = aotaka_core::srs::north(piece);
        let y = SPAWN.y + 1;
        let fits = |y| {
            north
                .iter()
                .all(|&(dx, dy)| !super::occupied(self.board, SPAWN.x + dx, y + dy))
        };
        fits(y) || (clutch && (y + 1..HEIGHT).any(fits))
    }

    pub fn replay_timed(
        &self,
        piece: Piece,
        path: &str,
        h: Handling,
        start: u32,
        clutch: bool,
    ) -> Option<Landing> {
        let mut f = Flight::new(*self, piece, h, start, clutch)?;
        for (i, k) in path.bytes().enumerate() {
            if let Tick::Locked(m) = f.tick(k)? {
                return (i + 1 == path.len()).then_some(m);
            }
        }
        None
    }
}

#[derive(Clone, Copy)]
struct Visit {
    state: State,
    parent: usize,
    /// A single mid-route wait, propagated to descendants. It is wall time
    /// but does not consume the manipulation budget.
    waited: u32,
    key: u8,
    repeat_only: bool,
}

fn path(nodes: &[Visit], mut id: usize, key: u8, hard: bool) -> String {
    let mut bytes = vec![];
    if hard {
        bytes.push(b'H');
    }
    bytes.push(key);
    while id > 0 {
        let node = &nodes[id];
        if node.key == b'.' {
            bytes.extend(std::iter::repeat_n(b'.', node.waited as usize));
        } else {
            bytes.push(node.key);
        }
        id = nodes[id].parent;
    }
    bytes.reverse();
    String::from_utf8(bytes).expect("ASCII frame inputs")
}

enum Entry<'a> {
    Spawn {
        drift: bool,
        preferred: &'a [Landing],
    },
    Resume(&'a mut RouteBudget),
}

/// Bounds for a single suffix request. Count stored BFS snapshots, not
/// allocator overhead or the process RSS. A cutoff discards partial results.
pub(crate) struct RouteBudget {
    pub nodes: usize,
    pub bytes: usize,
    pub visited: usize,
    pub exhausted: Option<&'static str>,
}

impl RouteBudget {
    fn admit(&mut self, count: usize) -> bool {
        self.exhausted = if count > self.nodes {
            Some("nodes")
        } else if count > self.bytes / size_of::<Visit>() {
            Some("snapshot_bytes")
        } else {
            self.visited = count;
            None
        };
        self.exhausted.is_none()
    }
}

impl Flight {
    // Resume from the true DAS, gravity phase, contact timer and last kick.
    // Prefix frames are already consumed. Never prepend spawn-time waiting.
    pub(crate) fn continuations(
        &self,
        limits: MoveLimits,
        budget: &mut RouteBudget,
    ) -> Vec<Landing> {
        if self.done || !budget.admit(1) {
            return vec![];
        }
        self.world.field.routes(
            &self.world,
            self.state,
            self.state.frame,
            limits,
            Entry::Resume(budget),
        )
    }
}

#[derive(Clone, Copy)]
pub(crate) struct MoveLimits {
    pub actions: u16,
    pub period: u32,
    pub reset_wait: bool,
    pub deadline: Option<std::time::Instant>,
}

impl Field {
    /// Bounded breadth-first expansion. Distinguish whether the next frame of
    /// gravity can cross a row. Keep unfinished DAS and soft-drop runs as well.
    /// This is not exhaustive over waits or longer fractional fall histories.
    pub fn timed_moves(
        &self,
        piece: Piece,
        h: Handling,
        start: u32,
        clutch: bool,
        budget: u16,
    ) -> Vec<Landing> {
        self.paced_moves(
            piece,
            h,
            start,
            clutch,
            MoveLimits {
                actions: budget,
                period: 0,
                reset_wait: false,
                deadline: None,
            },
        )
    }

    /// Time the route at spawn or before hard drop. On a board with a roof,
    /// also try descending partway after leaving a ledge. Forced locks win.
    pub(crate) fn paced_moves(
        &self,
        piece: Piece,
        h: Handling,
        start: u32,
        clutch: bool,
        limits: MoveLimits,
    ) -> Vec<Landing> {
        let Some((world, mut initial)) = World::spawn(*self, piece, h, start, clutch) else {
            return vec![];
        };
        // As for replay_input, a slow route may exceed the target interval
        // but never the sum of that interval and the input allowance.
        let wall = limits.period.saturating_add(u32::from(limits.actions));
        let drift = !h.legacy_fall
            && h.sdf == 41
            && h.gravity_units(start) < CELL
            && h.gravity_units(start.saturating_add(wall))
                .saturating_mul(wall)
                >= CELL * 9 / 10
            && self.board.0.iter().any(|c| (c >> 1) & !c != 0);
        // For slow play, spend the long part of the wait in open air. This
        // leaves room to rotate after soft drop before the lock delay expires.
        // Never wait through a forced lock or strand the piece inside a stack.
        let lead = limits.period.saturating_sub(u32::from(h.lock_delay).max(1));
        if lead > 0 {
            let spawn = initial;
            let safe_y = self
                .board
                .0
                .iter()
                .map(|c| 64 - c.leading_zeros())
                .max()
                .unwrap() as i8
                + 2;
            while initial.frame - start < lead {
                if (initial.frame - start).is_multiple_of(64)
                    && limits
                        .deadline
                        .is_some_and(|d| std::time::Instant::now() >= d)
                {
                    return vec![];
                }
                let mut idle = initial;
                if world.advance(&mut idle, b'.') != Some(false) || idle.last.pose.y < safe_y {
                    break;
                }
                initial = idle;
            }
            // Waiting can use up the headroom needed to turn and cross a
            // tall edge. Check an immediate start too if within the fall
            // distance of a turn and six taps. Prefer the paced route when
            // both reach the same cells and spin.
            let sweep = (h.gravity_units(initial.frame.saturating_add(6)) * 7).div_ceil(CELL);
            if initial.frame > start && (drift || (initial.last.pose.y - safe_y) as u32 <= sweep) {
                let mut moves = self.routes(
                    &world,
                    initial,
                    start,
                    limits,
                    Entry::Spawn {
                        drift: false,
                        preferred: &[],
                    },
                );
                let extra = self.routes(
                    &world,
                    spawn,
                    start,
                    limits,
                    Entry::Spawn {
                        drift,
                        preferred: &moves,
                    },
                );
                if extra.is_empty() {
                    return moves;
                }
                moves.extend(extra);
                moves.sort_by_key(|m| (m.cells, m.lock.spin()));
                return moves;
            }
        }
        self.routes(
            &world,
            initial,
            start,
            limits,
            Entry::Spawn {
                drift,
                preferred: &[],
            },
        )
    }

    fn routes(
        &self,
        world: &World,
        initial: State,
        start: u32,
        limits: MoveLimits,
        entry: Entry<'_>,
    ) -> Vec<Landing> {
        use std::collections::BTreeMap;
        let (mut drift, preferred, mut limit) = match entry {
            Entry::Spawn { drift, preferred } => (drift, preferred, None),
            Entry::Resume(budget) => (false, &[][..], Some(budget)),
        };
        let MoveLimits {
            actions: budget,
            period,
            reset_wait,
            deadline,
        } = limits;
        let expired = || deadline.is_some_and(|d| std::time::Instant::now() >= d);
        let h = world.h;
        let piece = world.shape.piece;
        let prefix = initial.frame - start;
        let end = initial.frame.saturating_add(u32::from(budget));
        // ARR can cross a trench in a single burst. A sequence of taps
        // that is just as fast in open air can fall into that trench.
        let charge = u32::from(h.das).div_ceil(10).min(u32::from(budget));
        let fall = h.gravity_units(end).saturating_mul(10 * charge);
        let top = 64 - self.board.0.iter().fold(0, |a, &b| a | b).leading_zeros();
        let near = (top + 2 + fall.div_ceil(UNIT).min(HEIGHT as u32)) as i8;
        let slide = |s: &State| {
            !h.legacy_fall
                && h.arr < 10
                && s.last.pose.y < near
                && s.fall >= UNIT.saturating_sub(fall)
        };
        let mut nodes = vec![Visit {
            state: initial,
            parent: 0,
            waited: 0,
            key: 0,
            repeat_only: false,
        }];
        // After sonic drop and a shift, a second path to the same pose may
        // still cross a row on the next kick. Merging those paths loses tucks.
        let mut visited = [[[0u64; 11]; 4]; 2];
        let fixed = (end <= 7200 || h.fixed_gravity.is_some())
            .then(|| UNIT - 10 * (h.gravity_units(start) % CELL));
        let mut mark = |s: &State| {
            let p = s.last.pose;
            let threshold = fixed.unwrap_or_else(|| UNIT - 10 * (h.gravity_units(s.frame) % CELL));
            let phase = usize::from(s.fall >= threshold);
            let bits = &mut visited[phase][p.r as usize][(p.x + 1) as usize];
            let fresh = *bits & (1 << p.y) == 0;
            *bits |= 1 << p.y;
            fresh
        };
        mark(&initial);
        // With BFS the first hard drop at this pose/spin is the fastest
        // within its class. Implicit H costs one extra frame, so never let
        // one hide an explicit H or a natural lock at the same breadth.
        let mut drops = [[[[0u64; 11]; 4]; 3]; 2];
        let mut best = BTreeMap::new();
        let mut id = 0;
        let mut late = Vec::new();
        loop {
            if id == nodes.len() {
                if drift {
                    drift = false;
                    world.ledge_entries(&mut nodes, &mut late, &mut mark, limits);
                } else if !late.is_empty() {
                    // Expand every on-time continuation before a longer wait
                    // can claim its intermediate pose or hard-drop key.
                    late.sort_by_key(|n| n.state.frame);
                    nodes.extend(late.drain(..).filter(|n| mark(&n.state)));
                } else {
                    break;
                }
                continue;
            }
            if id.is_multiple_of(16) && expired() {
                return vec![];
            }
            let Visit {
                state: s,
                key: prev,
                waited,
                repeat_only,
                ..
            } = nodes[id];
            let end = end.saturating_add(waited.min(period.saturating_sub(prefix)));
            if s.frame >= end {
                id += 1;
                continue;
            }
            let keys: &[u8] = if repeat_only {
                std::slice::from_ref(&prev)
            } else {
                b"HLRCAFSlr"
            };
            for &key in keys {
                // Prune late repeats only when taps have enough clearance.
                if matches!(key, b'l' | b'r') && !repeat_only && s.direction != key {
                    let x = s.last.pose.x;
                    let space = if key == b'l' { x + 1 } else { 9 - x };
                    if i32::from(h.das) >= 10 * i32::from(space) && (space <= 1 || !slide(&s)) {
                        continue;
                    }
                }
                if piece == Piece::O && matches!(key, b'A' | b'C' | b'F') {
                    continue;
                }
                let mut next = s;
                let Some(mut locked) = world.advance(&mut next, key) else {
                    continue;
                };
                // The last action can be a rotation, leaving no budget for
                // H. Use only unspent waiting frames, stopping at first lock.
                if !locked && next.frame == end {
                    for idle in prefix + waited..period {
                        if idle.is_multiple_of(64) && expired() {
                            return vec![];
                        }
                        match world.advance(&mut next, b'.') {
                            Some(true) => {
                                locked = true;
                                break;
                            }
                            Some(false) => (),
                            None => break,
                        }
                    }
                    if !locked {
                        continue;
                    }
                }
                let p = next.last.pose;
                let grounded = !world.masks.test(p.shift(0, -1));
                let fresh = !locked && mark(&next);
                // A revisit can have different spin evidence. Score it before
                // merging; any following successful manipulation supersedes it.
                let hard = !locked && !fresh && grounded && next.frame < end;
                if locked || hard {
                    let rotation = self.rotation(&world.shape, next.last, |q| world.masks.test(q));
                    let spin = super::Lock {
                        rotation,
                        ..Default::default()
                    }
                    .spin();
                    let bits = &mut drops[usize::from(hard)][spin as usize][p.r as usize]
                        [(p.x + 1) as usize];
                    if (!hard && key != b'H') || *bits & (1 << p.y) == 0 {
                        if hard || key == b'H' {
                            *bits |= 1 << p.y;
                        }
                        let len = next.frame - start + u32::from(hard);
                        let slot = best.entry((world.shape.cells(p), spin)).or_insert((
                            u32::MAX,
                            0,
                            0,
                            false,
                            next,
                        ));
                        if len < slot.0 {
                            *slot = (len, id, key, hard, next);
                        }
                    }
                }
                if locked || next.frame >= end {
                    continue;
                }
                let continue_run = match key {
                    b'l' | b'r' => {
                        let dir = if key == b'l' { -1 } else { 1 };
                        (world.masks.test(p.shift(dir, 0)) || (!grounded && slide(&next)))
                            && next.held < i64::from(h.das) + 10
                    }
                    b'S' => !grounded && p == s.last.pose,
                    _ => false,
                };
                if fresh || continue_run {
                    if let Some(budget) = &mut limit
                        && !budget.admit(nodes.len() + 1)
                    {
                        return vec![];
                    }
                    nodes.push(Visit {
                        state: next,
                        parent: id,
                        waited,
                        key,
                        repeat_only: !fresh,
                    });
                }
            }
            id += 1;
        }
        // Both lists are ordered by occupied cells and spin. Skip duplicate
        // early routes before allocating their paths or simulating long waits.
        let mut seen = preferred
            .iter()
            .map(|m| (m.cells, m.lock.spin()))
            .peekable();
        best.into_iter()
            .filter_map(|(key, entry)| {
                while seen.peek().is_some_and(|old| *old < key) {
                    seen.next();
                }
                (seen.peek() != Some(&key)).then_some(entry)
            })
            .take_while(|_| !expired())
            .filter_map(|(len, id, key, hard, s)| {
                let mut input = path(&nodes, id, key, hard);
                if prefix > 0 {
                    input.insert_str(0, &".".repeat(prefix as usize));
                }
                if input.len() < len as usize {
                    input.extend(std::iter::repeat_n('.', len as usize - input.len()));
                }
                if len >= period || !input.ends_with('H') {
                    return Some(world.finish(s, input));
                }
                // A revisited grounded pose stores the state before its
                // implicit H. A direct H stores the state after it.
                let mut state = if hard { s } else { nodes[id].state };
                input.pop();
                input.reserve((period as usize - input.len()).min(2048));
                // Idle gravity and an immediate hard drop reach the same
                // floor. Either way only a descent can clear the spin.
                // Count every idle frame as contact for a conservative
                // upper bound. Keep the tick loop if a forced lock is possible.
                let idle = period - len;
                if idle <= 64
                    && state.resets < h.reset_limit
                    && state.contact + idle * 10 < u32::from(h.lock_delay) * 10
                    && start.checked_add(period).is_some()
                {
                    input.extend(std::iter::repeat_n('.', idle as usize));
                    input.push('H');
                    return Some(world.finish(s, input));
                }
                // len already includes the final hard drop. Reserve it even
                // when a later natural lock may make it unnecessary.
                let mut spare = u32::from(budget) - (len - prefix - nodes[id].waited);
                while input.len() < period as usize {
                    if input.len().is_multiple_of(64) && expired() {
                        return None;
                    }
                    let left = period as usize - input.len();
                    let k = if left == 1 { b'H' } else { b'.' };
                    let mut next = state;
                    let locked = world.advance(&mut next, k)?;
                    // If just two waits remain, start a pair now even when
                    // only the second wait would force a lock.
                    if reset_wait
                        && spare > 0
                        && left > 1
                        && next.last.pose == state.last.pose
                        && (locked
                            || (left == 3 && (piece != Piece::O || h.legacy_fall) && {
                                let mut probe = next;
                                world.advance(&mut probe, b'.') == Some(true)
                            }))
                        && let Some((reset, taps)) =
                            world.extend_wait(state, spare.min(left as u32 - 1))
                    {
                        input.push_str(taps);
                        state = reset;
                        spare -= taps.len() as u32;
                        continue;
                    }
                    input.push(char::from(k));
                    state = next;
                    if locked {
                        let landing = world.finish(state, input);
                        if nodes[id].waited > 0
                            && landing.frames < period
                            && let Some(m) = world.retime_entry(initial, &landing, limits)
                        {
                            return Some(m);
                        }
                        return Some(landing);
                    }
                }
                None
            })
            .collect()
    }
}

impl World {
    /// A tuck can arrive too early to wait out the remainder on the ground.
    /// Move the excess to the airborne part and re-run every input, including
    /// the reserved hard drop. A changed fall phase may invalidate the tuck.
    fn retime_entry(&self, initial: State, early: &Landing, limits: MoveLimits) -> Option<Landing> {
        let period = limits.period as usize;
        let delay = period.checked_sub(early.path.len())?;
        let wait = early.path.find('.')?;
        let mut state = initial;
        let mut path = String::with_capacity(period.min(2048));
        let keys = early.path[..wait]
            .bytes()
            .chain(std::iter::repeat_n(b'.', delay))
            .chain(early.path[wait..].bytes())
            .take(period - 1)
            .chain([b'H']);
        for key in keys {
            if path.len().is_multiple_of(64)
                && limits
                    .deadline
                    .is_some_and(|d| std::time::Instant::now() >= d)
            {
                return None;
            }
            path.push(char::from(key));
            if self.advance(&mut state, key)? {
                if path.len() != period {
                    return None;
                }
                let next = self.finish(state, path);
                return (next.cells == early.cells && next.lock.spin() == early.lock.spin())
                    .then_some(next);
            }
        }
        None
    }

    /// Try each newly crossed row above the floor. A second sonic drop would
    /// pass a side entrance here. Use the real fall accumulator and stop on
    /// contact, deadline or the first lock. Descendants use the normal BFS.
    fn ledge_entries(
        &self,
        nodes: &mut Vec<Visit>,
        late: &mut Vec<Visit>,
        mut mark: impl FnMut(&State) -> bool,
        limits: MoveLimits,
    ) {
        let count = nodes.len();
        let end = nodes[0]
            .state
            .frame
            .saturating_add(limits.period)
            .saturating_add(u32::from(limits.actions));
        for parent in 1..count {
            let v = nodes[parent];
            let mut s = v.state;
            let p = s.last.pose;
            let base = nodes[v.parent].state.last.pose;
            let floor = self.masks.drop(p).y;
            if p.y <= floor + 1 || self.masks.test(base.shift(0, -1)) {
                continue;
            }
            // Leave one frame for the first action after the wait.
            let remaining = end.saturating_sub(s.frame);
            let mut waited = 0;
            while waited + 1 < remaining {
                if limits
                    .deadline
                    .is_some_and(|d| std::time::Instant::now() >= d)
                {
                    return;
                }
                let old = s.last.pose.y;
                if self.advance(&mut s, b'.') != Some(false) || s.last.pose.y <= floor {
                    break;
                }
                waited += 1;
                if s.last.pose.y != old {
                    let entry = Visit {
                        state: s,
                        parent,
                        key: b'.',
                        waited,
                        repeat_only: false,
                    };
                    if waited > limits.period {
                        late.push(entry);
                    } else if mark(&s) {
                        nodes.push(entry);
                    }
                }
                // The first idle tick released DAS and updated low-water
                // resets. Until the next row, only the phase and time change.
                // Never jump across a gravity change or a row boundary.
                let until = if self.h.fixed_gravity.is_some() {
                    remaining
                } else {
                    7200_u32.saturating_sub(s.frame)
                };
                if until > 0 && s.rotation_resets <= self.h.reset_limit.saturating_add(15) {
                    let rate = 10 * self.h.gravity_units(s.frame);
                    let empty = (UNIT - 1 - s.fall).checked_div(rate).unwrap_or(u32::MAX);
                    let skip = empty.min(until).min(remaining - waited - 1);
                    s.fall += rate * skip;
                    s.frame += skip;
                    waited += skip;
                }
            }
        }
        nodes[count..].sort_by_key(|n| n.state.frame);
    }
}

#[test]
fn a_slow_tuck_enters_the_shelf_between_two_horizontal_inputs() {
    // League archive 249/4/20. Hold consumed frame 437. A second instant
    // soft drop would fall past the two-cell entrance under the right roof.
    let field = Field {
        board: crate::Board([127, 127, 55, 0, 1, 37, 39, 63, 63, 63]),
        garbage: 1,
    };
    let cells = [(5, 3), (5, 4), (6, 3), (6, 4)];
    let moves = |h, actions, period| {
        field.paced_moves(
            Piece::O,
            h,
            437,
            true,
            MoveLimits {
                actions,
                period,
                reset_wait: false,
                deadline: None,
            },
        )
    };
    for das in [55, 60] {
        let h = Handling {
            das,
            ..Handling::default()
        };
        let proof = format!("LLSR{}RR{}H", ".".repeat(149), ".".repeat(27));
        assert_eq!(
            field
                .replay_timed(Piece::O, &proof, h, 437, true)
                .unwrap()
                .cells,
            cells
        );
        let all = moves(h, 48, 183);
        let found: Vec<_> = all.iter().filter(|m| m.cells == cells).collect();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].frames, 183, "{}", found[0].path);
        for m in all {
            assert!(m.path.bytes().filter(|&k| k != b'.').count() <= 48);
            assert!(!m.path.ends_with('H') || m.frames >= 183);
            assert_eq!(
                field.replay_timed(Piece::O, &m.path, h, 437, true).as_ref(),
                Some(&m)
            );
        }
        assert!(!moves(h, 2, 183).iter().any(|m| m.cells == cells));
        assert!(!moves(h, 48, 8).iter().any(|m| m.cells == cells));
        let legacy = Handling {
            legacy_fall: true,
            ..h
        };
        assert!(!moves(legacy, 48, 183).iter().any(|m| m.cells == cells));
    }
}

#[test]
fn instant_drop_can_miss_an_entrance_that_fits_the_wall_budget() {
    // The L in 1873459076, seat 1, ply 25. The requested path mixed sonic
    // drop with a one-cell soft drop. Fall one row off a ledge instead.
    let field = Field {
        board: crate::Board([3, 0, 21, 29, 31, 31, 31, 15, 7, 15]),
        garbage: 1,
    };
    let cells = [(1, 0), (1, 1), (2, 1), (3, 1)];
    let h = Handling::default();
    let prove = format!("CLLLLSF{}FCH", ".".repeat(48));
    let witness = field.replay_timed(Piece::L, &prove, h, 427, true).unwrap();
    assert_eq!(witness.cells, cells);
    assert_eq!(witness.lock.spin(), crate::Spin::Mini);
    assert_eq!((witness.lock.lines, witness.lock.garbage_lines), (2, 1));
    let routes = |actions, period| {
        field.paced_moves(
            Piece::L,
            h,
            427,
            true,
            MoveLimits {
                actions,
                period,
                reset_wait: false,
                deadline: None,
            },
        )
    };
    let found = routes(48, 18)
        .into_iter()
        .find(|m| m.cells == cells)
        .unwrap();
    assert_eq!(found.lock, witness.lock);
    assert!(found.frames > 18 && found.frames <= witness.frames);
    assert_eq!(
        Some(&found),
        field
            .replay_timed(Piece::L, &found.path, h, 427, true)
            .as_ref()
    );
    assert!(!routes(18, 18).iter().any(|m| m.cells == cells));
}

#[test]
fn slow_pacing_keeps_a_wall_route_that_must_start_before_waiting() {
    // Actual 0.7 PPS game. After Hold the upper edge of the left column
    // needs a high horizontal approach. Waiting at spawn cuts it off.
    let field = Field {
        board: crate::Board([16383, 4065, 2047, 447, 511, 223, 1535, 8190, 1023, 895]),
        garbage: 63,
    };
    let h = Handling::default();
    let target = field
        .replay_timed(
            Piece::I,
            &format!("ALLLL{}", ".".repeat(47)),
            h,
            10251,
            false,
        )
        .unwrap();
    assert_eq!(target.cells, [(0, 14), (0, 15), (0, 16), (0, 17)]);
    for reset_wait in [false, true] {
        let moves = field.paced_moves(
            Piece::I,
            h,
            10251,
            false,
            MoveLimits {
                actions: 48,
                period: 85,
                reset_wait,
                deadline: None,
            },
        );
        let own: Vec<_> = moves
            .iter()
            .filter(|m| m.cells == target.cells && m.lock.spin() == target.lock.spin())
            .collect();
        assert_eq!(own.len(), 1);
        let m = own[0];
        assert!(m.frames >= 85 || !m.path.ends_with('H'));
        assert_eq!(
            field
                .replay_timed(Piece::I, &m.path, h, 10251, false)
                .as_ref(),
            Some(m)
        );
    }
}

#[test]
fn delaying_a_grounded_t_spin_preserves_the_full_single() {
    // The same slot as zen_soft_drop_then_rotation_is_a_full_single.
    let mut field = Field::default();
    field.board.0 = [15, 27, 15, 11, 7, 5, 0, 1, 1, 3];
    let h = Handling {
        fixed_gravity: Some(20_000),
        lock_delay: 4,
        ..Handling::default()
    };
    let single = |reset_wait| {
        field
            .paced_moves(
                Piece::T,
                h,
                0,
                false,
                MoveLimits {
                    actions: 7,
                    period: 10,
                    reset_wait,
                    deadline: None,
                },
            )
            .into_iter()
            .find(|m| {
                m.cells == [(5, 1), (6, 0), (6, 1), (7, 1)] && m.lock.spin() == crate::Spin::Full
            })
            .unwrap()
    };
    let (early, on_time) = (single(false), single(true));
    assert_eq!(early.lock.lines, 1);
    assert_eq!(early.lock, on_time.lock);
    assert_eq!(early.after, on_time.after);
    assert!(early.frames < on_time.frames);
    assert_eq!(on_time.frames, 10);
    assert_eq!(
        field.replay_timed(Piece::T, &on_time.path, h, 0, false),
        Some(on_time.clone())
    );
}

#[test]
fn waiting_resets_keep_the_same_cells_and_spin_within_both_limits() {
    let h = Handling {
        fixed_gravity: Some(20_000),
        lock_delay: 4,
        ..Handling::default()
    };
    let moves = |f: Field, piece, h, actions, period, reset_wait| {
        f.paced_moves(
            piece,
            h,
            10_000,
            false,
            MoveLimits {
                actions,
                period,
                reset_wait,
                deadline: None,
            },
        )
    };
    let empty = Field::default();
    let straight = |h, actions, reset_wait| {
        let raw = moves(empty, Piece::O, h, actions, 14, false);
        let cells = raw.iter().find(|m| m.path.starts_with('.')).unwrap().cells;
        moves(empty, Piece::O, h, actions, 14, reset_wait)
            .into_iter()
            .find(|m| m.cells == cells)
            .unwrap()
    };
    assert_eq!(straight(h, 48, false).frames, 5);
    let on_time = straight(h, 48, true);
    assert_eq!(on_time.frames, 14);
    assert!(on_time.path.ends_with('H'));
    let legacy = Handling {
        legacy_fall: true,
        ..h
    };
    assert_eq!(straight(legacy, 2, true).frames, 5);
    assert_eq!(straight(h, 1, true).frames, 5);
    assert_eq!(straight(h, 2, true).frames, 9);
    let limited = straight(h, 3, true);
    assert!((6..14).contains(&limited.frames));
    assert_eq!(
        straight(
            Handling {
                reset_limit: 2,
                ..legacy
            },
            48,
            true
        )
        .frames,
        5
    );
    assert_eq!(
        straight(
            Handling {
                reset_limit: 2,
                ..h
            },
            48,
            true
        )
        .frames,
        9
    );
    let well = Field {
        board: crate::Board([3, 3, 3, 3, 0, 0, 3, 3, 3, 3]),
        garbage: 3,
    };
    let double = |h, reset| {
        moves(well, Piece::O, h, 4, 14, reset)
            .into_iter()
            .find(|m| m.lock.garbage_lines == 2)
            .unwrap()
    };
    let slow = double(h, true);
    assert_eq!(double(h, false).frames, 5);
    assert_eq!(double(legacy, true).frames, 5);
    assert_eq!(slow.frames, 14);
    assert_eq!(slow.path, "....C...C...CH");
    assert_eq!(slow.lock.spin(), crate::Spin::None);
    assert_eq!(
        well.replay_timed(Piece::O, &slow.path, h, 10_000, false),
        Some(slow)
    );
    let mut field = Field::default();
    let mut extended = 0;
    let mut spins = 0;
    for i in 0..12 {
        field.board.0 = std::array::from_fn(|x| (1 << ((x * 7 + i * x * x) % 5)) - 1);
        for piece in [
            Piece::I,
            Piece::O,
            Piece::T,
            Piece::L,
            Piece::J,
            Piece::S,
            Piece::Z,
        ] {
            let h = Handling {
                inclusive_delay: i % 2 == 1,
                allow_180: i % 3 != 0,
                ..h
            };
            let base = moves(field, piece, h, 13, 22, false);
            let steady = moves(field, piece, h, 13, 22, true);
            assert_eq!(base.len(), steady.len());
            for (a, b) in base.into_iter().zip(steady) {
                assert_eq!((a.cells, a.lock, a.after), (b.cells, b.lock, b.after));
                assert!((a.frames..=22).contains(&b.frames));
                assert!(b.path.bytes().filter(|&k| k != b'.').count() <= 13);
                assert_eq!(
                    field.replay_timed(piece, &b.path, h, 10_000, false),
                    Some(b.clone())
                );
                extended += usize::from(b.frames > a.frames);
                spins += usize::from(a.lock.rotation.is_some());
            }
        }
    }
    assert!(extended > 0 && spins > 0);
}

/// Relative input interval, with the tap applied at its left boundary.
#[derive(Clone, Copy, Debug)]
pub struct Segment {
    pub tenths: u16,
    pub direction: i8,
    pub soft: bool,
    pub tap: u8,
}
impl Segment {
    pub fn wait(tenths: u16) -> Self {
        Self {
            tenths,
            direction: 0,
            soft: false,
            tap: b'.',
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Observation {
    pub tenths: u32,
    pub anchor: (i8, i8),
    pub cells: super::Cells,
    pub lock: Option<super::Lock>,
}

impl Field {
    /// Sample one piece to the end of the input trace or its first lock.
    pub fn observe(
        &self,
        piece: Piece,
        h: Handling,
        start: u32,
        clutch: bool,
        trace: &[Segment],
    ) -> Option<Observation> {
        let (w, mut s) = World::spawn(*self, piece, h, start, clutch)?;
        let mut tenths = 0u32;
        let mut locked = false;
        'segments: for mut input in trace.iter().copied() {
            let mut left = u32::from(input.tenths);
            if left == 0 {
                return None;
            }
            while left > 0 {
                let dt = left.min(10 - tenths % 10);
                locked = w.interval(&mut s, input, dt)?;
                if input.tap == b'H' {
                    break 'segments;
                }
                tenths = tenths.checked_add(dt)?;
                if locked {
                    break 'segments;
                }
                if tenths % 10 == 0 {
                    s.frame = s.frame.checked_add(1)?;
                }
                left -= dt;
                input.tap = b'.';
            }
        }
        let p = s.last.pose;
        let cells = w.shape.cells(p);
        let lock = locked.then(|| {
            let rotation = self.rotation(&w.shape, s.last, |q| w.masks.test(q));
            self.clear(cells, rotation).0
        });
        Some(Observation {
            tenths,
            anchor: (p.x, p.y),
            cells,
            lock,
        })
    }
}

#[test]
fn spawn_filter_matches_flight_for_all_pieces_and_clutch_heights() {
    use Piece::*;
    let check = |field: Field, h: Handling, frame| {
        for piece in [I, O, T, S, Z, J, L] {
            for clutch in [false, true] {
                assert_eq!(
                    field.can_spawn(piece, h, clutch),
                    Flight::new(field, piece, h, frame, clutch).is_some(),
                    "{piece:?} clutch={clutch} {field:?}"
                );
            }
        }
    };
    for sdf in [0, 1, 41, 42] {
        check(
            Field::default(),
            Handling {
                sdf,
                ..Handling::default()
            },
            0,
        );
    }
    let h = Handling::default();
    let mut field = Field::default();
    for height in 20..=41 {
        field.board.0[3..=6].fill((1 << height) - 1);
        check(field, h, 10_000);
    }
    let mut rng = aotaka_core::supply::Stream(4711);
    for frame in 0..2048 {
        // Keep the edges empty so irregular centers never fill a row.
        for c in &mut field.board.0[3..=6] {
            *c = rng.below(1 << 40) as u64;
        }
        check(field, h, frame * 500);
    }
}

#[path = "movement/execution.rs"]
mod execution;
pub use execution::{can_start, execute};
