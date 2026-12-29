//! Features for the Spin policy. Only the ordinary move generator and judge
//! determine whether a spin can be played and how many rows it clears.
use super::*;

pub(super) fn weights(mut w: Weights) -> Weights {
    w.holes += 40;
    w.cover += 10;
    w.rough += 10;
    w
}

// A clear dependency on a second vertical I is expensive. Distinguish
// exposed overhangs from enclosed holes and holes spread over many rows.
// Side access is an estimate, never a claim that a tuck is reachable.
pub(super) fn access(board: &Board, h: &[i32; 10], well: usize) -> i32 {
    let mut score = 0;
    let mut perforated = 0;
    for x in 0..10 {
        let left = if x > 0 { h[x - 1] } else { 40 };
        let right = if x < 9 { h[x + 1] } else { 40 };
        let low = left.min(right);
        if x != well {
            score -= 45 * (low - h[x] - 2).clamp(0, 4);
        }
        let holes = !board.0[x] & ((1u64 << h[x]) - 1);
        if holes == 0 {
            continue;
        }
        perforated |= holes;
        let pair_l = if x >= 2 { left.max(h[x - 2]) } else { 40 };
        let pair_r = if x <= 7 { right.max(h[x + 2]) } else { 40 };
        let side = (holes >> low).count_ones() as i32;
        let wide = (holes >> pair_l.min(pair_r)).count_ones() as i32;
        let sealed = holes & ((1u64 << low) - 1);
        score += 50 * side + 35 * wide - 45 * sealed.count_ones() as i32;
        if sealed != 0 {
            score -= 6 * (63 - sealed.leading_zeros()).min(9) as i32;
        }
    }
    score - 14 * perforated.count_ones() as i32
}

// The original FIFO remains ordered. A search edge can only remove
// lines from its front, by cancellation or by actual insertion. Knowing
// the number of later lines locates this packet without copying the queue.
#[derive(Clone, Copy, Default)]
pub(super) struct Packet {
    size: u32,
    later: u32,
}

impl Packet {
    pub(super) fn largest(view: &live::View) -> Self {
        let mut best = Self::default();
        let delayed = view.delayed.iter().map(|&(size, _)| size);
        for size in view.packets.iter().copied().chain(delayed).map(u32::from) {
            if size > best.size {
                best = Self { size, later: 0 };
            } else {
                best.later += size;
            }
        }
        best
    }

    pub(super) fn remaining(self, pending: u32) -> i32 {
        pending.saturating_sub(self.later).min(self.size) as i32
    }
}

// A T double can start one or two moves before the overhang. A clean
// shaft can be the stem even when the shoulder cells are above its base.
// Count missing cells OUTSIDE the T, so a deep empty board gets no bonus.
pub(super) fn setup(h: &[i32; 10], board: &Board) -> i32 {
    let mut best = 0;
    for x in 1..9 {
        let y = h[x - 1];
        if y != h[x + 1] || y <= h[x] {
            continue;
        }
        let mut missing = 0;
        for (i, c) in board.0.iter().enumerate() {
            if i.abs_diff(x) > 1 {
                missing += 2 - ((c >> (y - 1)) & 3).count_ones();
                if missing > 4 {
                    break;
                }
            }
        }
        if missing <= 4 {
            let support = x >= 2 && h[x - 2] == y + 1 || x <= 7 && h[x + 2] == y + 1;
            best = best.max(150 - 27 * missing as i32 + 40 * i32::from(support));
        }
    }
    best
}

// Look through a temporary cap, including a shaft above a change of
// garbage hole. Count only contiguous rows already in place before the
// spin and still open to a vertical I afterwards.
pub(super) fn reopened(before: &Board, after: &Board) -> i32 {
    let (x, &lowest) = after.0.iter().enumerate().min_by_key(|(_, c)| *c).unwrap();
    let y = 64 - lowest.leading_zeros();
    if before.0[x] >> y == 0 || before.0[x] & ((1 << y) - 1) != lowest {
        return 0;
    }
    let mut full = !before.0[x];
    for i in 0..10 {
        if i != x {
            full &= before.0[i] & after.0[i];
        }
    }
    (full >> y).trailing_ones().min(4) as i32
}

// The T slot may be higher than the fourth row. Track the floor of
// the I well separately from the rows that the T must clear.
struct Donation {
    rotations: moves::Rotations,
    column: u8,
    floor: u8,
    top: u8,
    voids: u32,
    observed: usize,
    budget: usize,
    nodes: usize,
    deadline: Option<std::time::Instant>,
    trace: Vec<pc::Step>,
}

type First = (bool, Piece, [(u8, u8); 4], Spin);

fn other_holes(board: &Board, well: usize) -> u32 {
    board
        .0
        .iter()
        .enumerate()
        .filter(|&(x, _)| x != well)
        .map(|(_, c)| 64 - c.leading_zeros() - c.count_ones())
        .sum()
}

impl Donation {
    // This is a necessary condition only. The full recursion still
    // checks the order of the pieces and each individual hold decision.
    fn supply(queue: &[Piece], held: Option<Piece>, left: usize, doubles: u8) -> bool {
        let seen = left + usize::from(held.is_none());
        queue
            .iter()
            .take(seen)
            .chain(held.iter())
            .any(|&p| p == Piece::I)
            && queue
                .iter()
                .take(seen - 1)
                .chain(held.iter())
                .filter(|&&p| p == Piece::T)
                .count()
                >= usize::from(doubles)
    }

    fn prove(
        &mut self,
        board: Board,
        held: Option<Piece>,
        queue: &[Piece],
        left: usize,
        doubles: u8,
    ) -> Option<First> {
        if self.budget == 0
            || !Self::supply(queue, held, left, doubles)
            || self
                .deadline
                .is_some_and(|end| std::time::Instant::now() >= end)
        {
            return None;
        }
        self.budget -= 1;
        let current = queue.first().copied();
        let alternate = held.or_else(|| queue.get(1).copied());
        let high = self.top + 2 * doubles;
        let mask = ((1u64 << (2 * doubles)) - 1) << self.top;
        let missing = board
            .0
            .iter()
            .map(|c| (!c & mask).count_ones() as usize)
            .sum::<usize>();
        let spare = (4 * (left - 1)).checked_sub(missing)?;
        let cap = board.0[self.column as usize] >> self.floor;
        for (swap, p) in [(false, current), (true, alternate)] {
            let Some(piece) = p else { continue };
            if swap && current == Some(piece) {
                continue;
            }
            let next = 1 + usize::from(swap && held.is_none());
            let reserve = if swap { current } else { held };
            let cursor = self.observed - queue.len() + next;
            if doubles == 0 {
                if left != 1 || piece != Piece::I || cap != 0 {
                    continue;
                }
                let cells = std::array::from_fn(|i| (self.column, self.floor + i as u8));
                let mut b = board;
                if b.lock_cells(&cells) == 4
                    && other_holes(&b, self.column as usize) <= self.voids
                    && self
                        .rotations
                        .generate(&board, piece)
                        .iter()
                        .any(|m| m.cells == cells)
                {
                    self.trace.push((b, reserve, cursor));
                    return Some((swap, piece, cells, Spin::None));
                }
                continue;
            }
            if current.is_none()
                || left <= usize::from(doubles)
                || (piece != Piece::T && left == usize::from(doubles) + 1)
                || (piece == Piece::T && doubles == 1 && (left != 2 || cap == 0))
            {
                continue;
            }
            let remaining = doubles - u8::from(piece == Piece::T);
            if !Self::supply(&queue[next..], reserve, left - 1, remaining) {
                continue;
            }
            let mut result = None;
            self.rotations.for_each_lock_below(
                &board,
                piece,
                u32::from(high) + 3,
                |cells, spin| {
                    self.nodes += 1;
                    if result.is_some()
                        || (piece == Piece::T && spin != Spin::Full)
                        || cells.iter().any(|&(x, y)| {
                            y + 1 < self.top || (x == self.column && (y < self.top || y >= high))
                        })
                        || cells
                            .iter()
                            .filter(|&&(_, y)| y >= high || y < self.top)
                            .count()
                            > spare
                    {
                        return;
                    }
                    let mut after = board;
                    let lines = after.lock_rows(&cells);
                    if lines.count_ones() != if piece == Piece::T { 2 } else { 0 }
                        || lines & !mask != 0
                    {
                        return;
                    }
                    if self
                        .prove(after, reserve, &queue[next..], left - 1, remaining)
                        .is_some()
                    {
                        self.trace.push((after, reserve, cursor));
                        result = Some((swap, piece, cells, spin));
                    }
                },
            );
            if result.is_some() {
                return result;
            }
        }
        None
    }
}

pub(super) fn donation(
    v: &live::View,
    deadline: Option<std::time::Instant>,
    proposal: &mut Vec<pc::Step>,
    rotations: moves::Rotations,
) -> Option<Decision> {
    if v.chain.streak >= 3
        || v.board.0.iter().any(|&c| c >= 1 << 14)
        || !v.packets.is_empty()
        || !v.delayed.is_empty()
    {
        return None;
    }
    // Restrict the candidate rows to a continuous single-gap run.
    let mut one = 0;
    let mut full = u64::MAX;
    for &c in &v.board.0 {
        one = (one & c) | (full & !c);
        full &= c;
    }
    if one & (one >> 1) & (one >> 2) & (one >> 3) == 0 {
        return None;
    }
    let mut q = v.queue.to_vec();
    q.extend(v.bag.forced());
    let known = || q.iter().chain(v.held.iter()).copied();
    let ts = known().filter(|&p| p == Piece::T).count().min(2) as u8;
    if ts == 0 || !known().any(|p| p == Piece::I) {
        return None;
    }
    let mut search = Donation {
        rotations,
        column: 0,
        top: 0,
        floor: 0,
        voids: 0,
        budget: 700,
        nodes: 0,
        deadline,
        observed: q.len(),
        trace: Vec::new(),
    };
    for (x, &col) in v.board.0.iter().enumerate() {
        let a = one & !col;
        let mut starts = a & (a >> 1) & (a >> 2) & (a >> 3) & !(a << 1);
        while starts != 0 {
            let floor = starts.trailing_zeros() as u8;
            starts &= starts - 1;
            search.column = x as u8;
            search.floor = floor;
            search.voids = other_holes(&v.board, x);
            let height = (a >> floor).trailing_ones() as u8;
            // The roof may be on the first or second layer above
            // the well. Allow spare blocks outside the two clears.
            for doubles in (1..=ts).rev() {
                for depth in usize::from(doubles) + 1..=6.min(known().count()) {
                    if !Donation::supply(&q, v.held, depth, doubles) {
                        continue;
                    }
                    for top in floor + height..=floor + height + 1 {
                        let mask = ((1u64 << (2 * doubles)) - 1) << top;
                        if (col & !mask) >> floor != 0 {
                            continue;
                        }
                        let holes = v
                            .board
                            .0
                            .iter()
                            .map(|c| (!c & mask).count_ones() as usize)
                            .sum::<usize>();
                        if holes < usize::from(doubles) * 4
                            || !(holes..=holes + 9).contains(&(4 * (depth - 1)))
                        {
                            continue;
                        }
                        search.top = top;
                        if let Some((swap, piece, cells, spin)) =
                            search.prove(v.board, v.held, &q, depth, doubles)
                        {
                            // Compare an ordinary donation with cashing in
                            // the I now. Reserve a single slot, never give
                            // it priority over a forced win or survival.
                            if doubles == 1 {
                                proposal.extend(search.trace.iter().rev());
                                return None;
                            }
                            let m = rotations
                                .generate(&v.board, piece)
                                .into_iter()
                                .find(|m| m.cells == cells && m.spin == spin)?;
                            return Some(Decision {
                                action: format!("{}{}", if swap { 'S' } else { 'P' }, m.path),
                                nodes: search.nodes,
                                depth,
                            });
                        }
                    }
                }
            }
        }
    }
    None
}

#[cfg(all(test, not(feature = "attack")))]
mod tests;
