//! Bounded perfect-clear search on a shallow board. Only use known pieces.
use super::*;

type Choice = (bool, [(u8, u8); 4], Spin);

struct Solver<'a> {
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
        if self.budget == 0 || self.failed.contains(&(board, held, cursor, left)) {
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
                if child == Board::default()
                    || (left > 1
                        && self
                            .solve(child, reserve, next, left - 1, rows - u32::from(lines))
                            .is_some())
                {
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
    let height = board.0.iter().map(|c| 64 - c.leading_zeros()).max()?;
    if height > 4 {
        return None;
    }
    let area = board.0.iter().map(|c| c.count_ones()).sum::<u32>();
    for left in 1..=horizon {
        let total = area + 4 * left as u32;
        let rows = total / 10;
        if !total.is_multiple_of(10) || rows < height || rows > 4 {
            continue;
        }
        let mut solver = Solver {
            queue,
            budget: 700,
            nodes: 0,
            failed: HashSet::new(),
        };
        let result = solver.solve(*board, held, 0, left, rows);
        *nodes += solver.nodes;
        if let Some((hold, cells, spin)) = result {
            let piece = if hold {
                held.or_else(|| queue.get(1).copied())?
            } else {
                queue[0]
            };
            let mv = moves::generate(board, piece)
                .into_iter()
                .find(|m| m.cells == cells && m.spin == spin)?;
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
