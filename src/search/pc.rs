//! Bounded perfect-clear search on a shallow board. Only use known pieces.
use super::*;

type Choice = (bool, [(u8, u8); 4], Spin);

#[derive(Clone, Copy)]
pub(super) struct Limits {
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
    failed: HashSet<(Board, Option<Piece>, usize, usize)>,
}

impl Solver<'_> {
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
        self.budget -= 1;
        let current = *self.queue.get(cursor)?;
        let swapped = held.or_else(|| self.queue.get(cursor + 1).copied());
        for (hold, piece) in [(false, Some(current)), (true, swapped)] {
            let Some(piece) = piece else { continue };
            if hold && current == piece {
                continue;
            }
            let next = cursor + 1 + usize::from(hold && held.is_none());
            let reserve = if hold { Some(current) } else { held };
            let mut found = None;
            moves::for_each_lock(&board, piece, |cells, spin| {
                self.nodes += 1;
                if found.is_some() || cells.iter().any(|&(_, y)| u32::from(y) >= rows) {
                    return;
                }
                let mut child = board;
                let lines = child.lock_cells(&cells);
                if lines == 0
                    && self
                        .limits
                        .is_some_and(|l| self.depth - left >= l.clear_from)
                {
                    return;
                }
                if child == Board::default()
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
fn fillable(board: Board, rows: u32) -> bool {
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

fn targets(board: &Board, horizon: usize, ceiling: u32) -> impl Iterator<Item = (usize, u32)> {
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
        let mut solver = Solver {
            route: Vec::new(),
            limits,
            depth: left,
            queue,
            budget: 700,
            nodes: 0,
            failed: HashSet::new(),
        };
        let result = solver.solve(*board, held, 0, left, rows);
        *nodes += solver.nodes;
        if let Some((hold, cells, spin)) = result {
            if limits
                .and_then(|l| l.deadline)
                .is_some_and(|end| std::time::Instant::now() >= end)
            {
                return None;
            }
            let piece = if hold {
                held.or_else(|| queue.get(1).copied())?
            } else {
                queue[0]
            };
            let mv = moves::generate(board, piece)
                .into_iter()
                .find(|m| m.cells == cells && m.spin == spin)?;
            route.extend(solver.route.into_iter().rev());
            return Some(Decision {
                action: format!("{}{}", if hold { 'S' } else { 'P' }, mv.path),
                depth: left,
                nodes: *nodes,
            });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use Piece::*;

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
}
