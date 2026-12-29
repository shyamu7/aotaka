//! Bounded perfect-clear search on a shallow board. Only use known pieces.
use super::*;

type Choice = (bool, [(u8, u8); 4], Spin);

#[derive(Clone, Copy)]
enum FirstClear {
    Spin(u8),
    // An ordinary double or triple before the PC earns additional
    // damage. A four-line PC itself always sends exactly ten.
    Multiple,
}
impl FirstClear {
    fn accepts(self, piece: Piece, spin: Spin, lines: u8, empty: bool) -> bool {
        match self {
            Self::Spin(min) => {
                (piece != Piece::T && lines == 0) || (spin == Spin::Full && lines >= min)
            }
            Self::Multiple => lines == 0 || (lines >= 2 && !empty),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Limits {
    pub rotations: moves::Rotations,
    pub deadline: Option<std::time::Instant>,
    pub ceiling: u32,
    // Avoid interrupting an established combo or letting a known packet rise.
    pub clear_from: usize,
}

pub(super) type Step = (Board, Option<Piece>, usize);

struct Solver<'a> {
    route: Vec<Step>,
    limits: Option<Limits>,
    depth: usize,
    queue: &'a [Piece],
    budget: usize,
    nodes: usize,
    // Initial rectangle height and an optional setup preference.
    first_clear: Option<(u32, FirstClear)>,
    // A setup may prescribe an exact lock count at a bag boundary.
    exact: bool,
    failed: HashSet<(Board, Option<Piece>, usize, usize)>,
}

impl<'a> Solver<'a> {
    fn rotations(&self) -> moves::Rotations {
        self.limits.map(|l| l.rotations).unwrap_or_default()
    }

    fn new(queue: &'a [Piece], depth: usize, limits: Option<Limits>) -> Self {
        Self {
            route: Vec::new(),
            limits,
            depth,
            queue,
            budget: 700,
            nodes: 0,
            first_clear: None,
            exact: false,
            failed: HashSet::new(),
        }
    }

    fn attempt(
        &mut self,
        board: Board,
        held: Option<Piece>,
        rows: u32,
        nodes: &mut usize,
    ) -> Option<Decision> {
        // A reserve is usable on the final simulated turn, but the
        // actual first action always requires a current piece.
        self.queue.first()?;
        let result = self.solve(board, held, 0, self.depth, rows);
        *nodes += self.nodes;
        let (hold, cells, spin) = result?;
        if self
            .limits
            .and_then(|l| l.deadline)
            .is_some_and(|end| std::time::Instant::now() >= end)
        {
            return None;
        }
        let piece = if hold {
            held.or_else(|| self.queue.get(1).copied())?
        } else {
            *self.queue.first()?
        };
        let mv = self
            .rotations()
            .generate(&board, piece)
            .into_iter()
            .find(|m| m.cells == cells && m.spin == spin)?;
        Some(Decision {
            action: format!("{}{}", if hold { 'S' } else { 'P' }, mv.path),
            depth: self.depth,
            nodes: *nodes,
        })
    }

    fn solve(
        &mut self,
        board: Board,
        held: Option<Piece>,
        cursor: usize,
        left: usize,
        rows: u32,
    ) -> Option<Choice> {
        if self.budget == 0
            || self
                .limits
                .and_then(|l| l.deadline)
                .is_some_and(|end| std::time::Instant::now() >= end)
            || self.failed.contains(&(board, held, cursor, left))
        {
            return None;
        }
        if self.limits.is_some() && !fillable(board, rows) {
            return None;
        }
        if self.exact
            && self.queue.len().saturating_sub(cursor) + usize::from(held.is_some()) == left
            && !balanced(board, rows, held, &self.queue[cursor..])
        {
            return None;
        }
        if self.exact && left <= 5 && !fits_columns(board, rows, held, &self.queue[cursor..], left)
        {
            return None;
        }
        self.budget -= 1;
        let current = self.queue.get(cursor).copied();
        // A bag finish can use the reserved piece on the last turn even
        // before the new bag is revealed. No other move may depend on it.
        if current.is_none() && left != 1 {
            return None;
        }
        let swapped = held.or_else(|| self.queue.get(cursor + 1).copied());
        for (hold, piece) in [(false, current), (true, swapped)] {
            let Some(piece) = piece else { continue };
            if hold && current == Some(piece) {
                continue;
            }
            let next = cursor + 1 + usize::from(hold && held.is_none());
            let reserve = if hold { current } else { held };
            let mut found = None;
            self.rotations()
                .for_each_lock_below(&board, piece, rows, |cells, spin| {
                    self.nodes += 1;
                    if found.is_some() {
                        return;
                    }
                    let mut child = board;
                    let lines = child.lock_cells(&cells);
                    if let Some((initial, preference)) = self.first_clear
                        && initial == rows
                        && !preference.accepts(piece, spin, lines, child == Board::default())
                    {
                        return;
                    }
                    if lines == 0
                        && self
                            .limits
                            .is_some_and(|l| self.depth - left >= l.clear_from)
                    {
                        return;
                    }
                    if (child == Board::default() && (!self.exact || left == 1))
                        || (left > 1
                            && self
                                .solve(child, reserve, next, left - 1, rows - u32::from(lines))
                                .is_some())
                    {
                        self.route.push((child, reserve, next));
                        found = Some((hold, cells, spin));
                    }
                });
            if found.is_some() {
                return found;
            }
        }
        self.failed.insert((board, held, cursor, left));
        None
    }
}

pub(super) fn find(
    board: &Board,
    queue: &[Piece],
    held: Option<Piece>,
    horizon: usize,
    nodes: &mut usize,
) -> Option<Decision> {
    bounded(board, queue, held, horizon, nodes, None)
}

// A piece spanning two columns needs adjacent empty cells on the same
// row. Clearing full rows cannot open a sealed boundary in the remaining
// rectangle. Each side must therefore be fillable by whole tetrominoes.
pub(super) fn fillable(board: Board, rows: u32) -> bool {
    let mask = (1 << rows) - 1;
    let mut empty = 0;
    for cols in board.0.windows(2) {
        empty += rows - cols[0].count_ones();
        if (cols[0] | cols[1]) == mask && !empty.is_multiple_of(4) {
            return false;
        }
    }
    true
}

// A full row removes five even-column and five odd-column cells. Their
// difference is invariant under clears, unlike a checkerboard colouring.
// In half-cell pairs, J/L contribute ±1, a vertical T ±1 and a vertical
// I ±2. Apply this necessary condition only when all pieces must be used.
fn balanced(board: Board, rows: u32, held: Option<Piece>, queue: &[Piece]) -> bool {
    let mut fixed = 0;
    let mut flexible = 0;
    let mut even = 0;
    for p in held.iter().chain(queue) {
        match p {
            Piece::I if rows >= 4 => even += 2,
            Piece::I => {}
            _ if rows == 1 => return false,
            Piece::J | Piece::L => fixed += 1,
            Piece::T if rows >= 3 => flexible += 1,
            _ => {}
        }
    }
    let half = board
        .0
        .chunks_exact(2)
        .map(|pair| pair[0].count_ones() as i32 - pair[1].count_ones() as i32)
        .sum::<i32>()
        .abs()
        / 2;
    half <= fixed + flexible + even && (flexible > 0 || (half - fixed) % 2 == 0)
}

// A clear removes one cell in every column. The remaining per-column
// demand is independent of clear order, even when the holes move down.
// Ignore gravity, Hold order and rotation access here. Only reject a
// rectangle if not even the relaxed sum of piece footprints can fill it.
fn fits_columns(
    board: Board,
    rows: u32,
    held: Option<Piece>,
    queue: &[Piece],
    left: usize,
) -> bool {
    debug_assert!(left <= 5 && rows <= 6);
    let mut need = 0u64;
    for &column in board.0.iter().rev() {
        need = (need << 4) | u64::from(rows - column.count_ones());
    }
    // At most one spare. There is no access to pieces beyond this window.
    let mut pieces = [Piece::I; 6];
    let mut n = 0;
    for piece in held.into_iter().chain(queue.iter().copied()).take(left + 1) {
        pieces[n] = piece;
        n += 1;
    }
    column_sum(need, rows, &mut pieces[..n])
}

fn column_sum(need: u64, rows: u32, pieces: &mut [Piece]) -> bool {
    use Piece::*;
    if need == 0 {
        return true;
    }
    // Some remaining piece must start at the first unfinished column.
    // Each nibble holds one column count. Its high bit prevents borrows
    // between columns and detects underflow on subtracting a footprint.
    const GUARD: u64 = 0x8888_8888_8888_8888;
    let need = need >> (need.trailing_zeros() & !3);
    for i in 0..pieces.len() {
        if pieces[..i].contains(&pieces[i]) {
            continue;
        }
        let shapes: &[u64] = match pieces[i] {
            I if rows >= 4 => &[0x1111, 4],
            I => &[0x1111],
            _ if rows == 1 => continue,
            O => &[0x22],
            S | Z if rows >= 3 => &[0x121, 0x22],
            S | Z => &[0x121],
            T if rows >= 3 => &[0x121, 0x13, 0x31],
            T => &[0x121],
            J | L if rows >= 3 => &[0x112, 0x211, 0x13, 0x31],
            J | L => &[0x112, 0x211],
        };
        let last = pieces.len() - 1;
        pieces.swap(i, last);
        for &shape in shapes {
            let next = (need | GUARD) - shape;
            if next & GUARD == GUARD && column_sum(next ^ GUARD, rows, &mut pieces[..last]) {
                return true;
            }
        }
        pieces.swap(i, last);
    }
    false
}

pub(super) fn targets(
    board: &Board,
    horizon: usize,
    ceiling: u32,
) -> impl Iterator<Item = (usize, u32)> {
    let height = board
        .0
        .iter()
        .map(|c| 64 - c.leading_zeros())
        .max()
        .unwrap();
    let area = board.0.iter().map(|c| c.count_ones()).sum::<u32>();
    (1..=horizon).filter_map(move |left| {
        let total = area + 4 * left as u32;
        let rows = total / 10;
        (total.is_multiple_of(10) && rows >= height && rows <= ceiling).then_some((left, rows))
    })
}

pub(super) fn first_target(board: &Board, horizon: usize) -> Option<usize> {
    targets(board, horizon, 4)
        .find(|&(_, rows)| fillable(*board, rows))
        .map(|(left, _)| left)
}

// Preserve the target bag phase. Try to keep B2B and convert the T
// within the PC, then relax that requirement if the two conflict.
pub(super) fn finish(
    board: Board,
    queue: &[Piece],
    held: Option<Piece>,
    left: usize,
    nodes: &mut usize,
    limits: Limits,
) -> Option<Decision> {
    let (_, rows) = targets(&board, left, limits.ceiling).find(|&(d, _)| d == left)?;
    let can_spin = rows >= 4 && (held == Some(Piece::T) || queue.contains(&Piece::T));
    // Try the high-value finishes first. Each search has a separate failure
    // set and a shared wall-clock deadline. Never lose a valid PC just
    // because the restricted version exhausted its node budget.
    for (enabled, preference, budget) in [
        (
            can_spin,
            FirstClear::Spin(2),
            if rows == 5 { 3000 } else { 680 },
        ),
        (
            can_spin,
            FirstClear::Spin(1),
            if rows == 5 { 900 } else { 620 },
        ),
        (rows == 4 && left >= 3, FirstClear::Multiple, 250),
    ] {
        if !enabled {
            continue;
        }
        let mut first = Solver::new(queue, left, Some(limits));
        first.exact = true;
        first.first_clear = Some((rows, preference));
        first.budget = budget;
        if let Some(d) = first.attempt(board, held, rows, nodes) {
            return Some(d);
        }
    }
    let mut last = Solver::new(queue, left, Some(limits));
    last.exact = true;
    last.budget = if rows == 4 && left == 7 { 4000 } else { 1600 };
    last.attempt(board, held, rows, nodes)
}

pub(super) fn bounded(
    board: &Board,
    queue: &[Piece],
    held: Option<Piece>,
    horizon: usize,
    nodes: &mut usize,
    limits: Option<Limits>,
) -> Option<Decision> {
    with_route(board, queue, held, horizon, nodes, limits, &mut Vec::new())
}

// Return a witness in lock order so the beam can keep the PC line alive
// without granting it an automatic win over the other tactics.
pub(super) fn with_route(
    board: &Board,
    queue: &[Piece],
    held: Option<Piece>,
    horizon: usize,
    nodes: &mut usize,
    limits: Option<Limits>,
    route: &mut Vec<Step>,
) -> Option<Decision> {
    route.clear();
    for (left, rows) in targets(board, horizon, limits.map_or(4, |l| l.ceiling)) {
        let mut solver = Solver::new(queue, left, limits);
        if let Some(d) = solver.attempt(*board, held, rows, nodes) {
            route.extend(solver.route.into_iter().rev());
            return Some(d);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use Piece::*;

    #[test]
    fn column_balance_accepts_all_one_and_two_piece_geometries() {
        // Construct the complement directly from actual orientations, with
        // no parity logic. A vertical translation never changes the sum.
        let mut placements = vec![];
        for p in [I, O, T, J, L, S, Z] {
            for m in moves::generate(&Board::default(), p) {
                let rows = m
                    .cells
                    .iter()
                    .map(|&(_, y)| u32::from(y) + 1)
                    .max()
                    .unwrap();
                let mut mask = Board::default();
                for (x, y) in m.cells {
                    mask.0[x as usize] |= 1 << y;
                }
                let mut alone = mask;
                for c in &mut alone.0 {
                    *c ^= (1 << rows) - 1;
                }
                assert!(balanced(alone, rows, None, &[p]));
                assert!(fits_columns(alone, rows, None, &[p], 1));
                assert!(fits_columns(alone, rows, Some(T), &[p], 1));
                placements.push((p, rows, mask));
            }
        }
        for &(p, a, left) in &placements {
            for &(q, b, right) in &placements {
                if left.0.iter().zip(right.0).any(|(&x, y)| x & y != 0) {
                    continue;
                }
                let rows = a.max(b);
                let board = Board(std::array::from_fn(|x| {
                    ((1 << rows) - 1) ^ left.0[x] ^ right.0[x]
                }));
                assert!(balanced(board, rows, Some(p), &[q]));
                assert!(fits_columns(board, rows, Some(p), &[q], 2));
                assert!(fits_columns(board, rows, Some(Z), &[p, q], 2));
            }
        }
        let shaft = Board([0, 15, 15, 15, 15, 15, 15, 15, 15, 15]);
        assert!(find(&shaft, &[], Some(I), 1, &mut 0).is_none());
        assert!(!balanced(shaft, 4, None, &[T]));
        assert!(balanced(shaft, 4, Some(I), &[]));
        assert!(fits_columns(shaft, 4, Some(I), &[], 1));
        assert!(!fits_columns(shaft, 4, Some(T), &[J, I], 1));
        assert!(fits_columns(shaft, 4, Some(T), &[I], 1));
        // With a spare piece, dropping the unsuitable one is optional.
        let d = finish(
            shaft,
            &[T, I],
            None,
            1,
            &mut 0,
            Limits {
                rotations: moves::Rotations::Quarter,
                deadline: None,
                ceiling: 4,
                clear_from: usize::MAX,
            },
        )
        .unwrap();
        assert!(d.action.starts_with('S'));
    }

    #[test]
    fn sealed_cuts_must_leave_whole_pieces_on_both_sides() {
        // 1 and 3 empty cells on opposite sides of a diagonal seal.
        let split = Board([1, 2, 0, 3, 3, 3, 3, 3, 3, 3]);
        assert_eq!(targets(&split, 1, 4).next(), Some((1, 2)));
        assert_eq!(first_target(&split, 1), None);
        // A full column can safely separate two O fits.
        let ok = Board([0, 0, 3, 0, 0, 3, 3, 3, 3, 3]);
        assert_eq!(first_target(&ok, 2), Some(2));
        let limits = Limits {
            rotations: moves::Rotations::Quarter,
            deadline: None,
            ceiling: 4,
            clear_from: usize::MAX,
        };
        assert!(bounded(&ok, &[O, O], None, 2, &mut 0, Some(limits)).is_some());
    }

    #[test]
    fn six_rows_open_after_two_lines_then_a_quad() {
        let b = Board([15, 15, 63, 63, 63, 63, 63, 63, 63, 48]);
        let solve = |ceiling| {
            bounded(
                &b,
                &[O, I],
                Some(T),
                2,
                &mut 0,
                Some(Limits {
                    rotations: moves::Rotations::Quarter,
                    ceiling,
                    clear_from: 0,
                    deadline: None,
                }),
            )
        };
        assert!(solve(4).is_none());
        let d = solve(6).unwrap();
        assert_eq!(d.depth, 2);
        let mut after = b;
        assert_eq!(
            after
                .judge(&moves::replay(&b, O, &d.action[1..]).unwrap())
                .unwrap(),
            2
        );
        let finish = find(&after, &[I], Some(T), 1, &mut 0).unwrap();
        let mv = moves::replay(&after, I, &finish.action[1..]).unwrap();
        assert_eq!(after.judge(&mv).unwrap(), 4);
        assert_eq!(after, Board::default());
    }

    #[test]
    fn two_piece_solution_is_legal_and_respects_preview() {
        let mut board = Board([3, 3, 3, 3, 3, 3, 0, 0, 0, 0]);
        let mut nodes = 0;
        assert!(find(&board, &[O], Some(I), 1, &mut nodes).is_none());
        for left in [2, 1] {
            let q = vec![O; left];
            let plan = find(&board, &q, Some(T), left, &mut nodes).unwrap();
            assert_eq!(plan.depth, left);
            assert!(plan.action.starts_with('P'));
            let mv = moves::replay(&board, O, &plan.action[1..]).unwrap();
            board.judge(&mv).unwrap();
        }
        assert_eq!(board, Board::default());
    }

    #[test]
    fn last_piece_can_come_from_hold() {
        let mut board = Board([15, 15, 15, 15, 15, 15, 15, 15, 15, 0]);
        let plan = find(&board, &[O], Some(I), 1, &mut 0).unwrap();
        assert!(plan.action.starts_with('S'));
        assert_eq!(
            board.judge(&moves::replay(&board, I, &plan.action[1..]).unwrap()),
            Ok(4)
        );
        assert_eq!(board, Board::default());
    }

    #[test]
    fn bag_end_can_spend_the_reserve_but_not_a_hidden_piece() {
        let board = Board([3, 3, 3, 3, 3, 3, 0, 0, 0, 0]);
        let d = find(&board, &[O], Some(O), 2, &mut 0).unwrap();
        assert_eq!(d.depth, 2);
        assert!(d.action.starts_with('P'));
        assert!(find(&board, &[O], None, 2, &mut 0).is_none());
        assert!(find(&board, &[], Some(O), 2, &mut 0).is_none());
    }
}
