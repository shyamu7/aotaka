//! Shared, advisory candidates. Each game still has to prove reachability, apply
//! the seat's permissions and simulate the real lock with its own referee.
use aotaka_core::{Board, Piece, supply::Bag};
use std::sync::atomic::{AtomicBool, Ordering};

type Cells = [(u8, u8); 4];
#[path = "../book_format.rs"]
mod book_format;
use book_format::{KEY, RECORD};
static BOOK: &[[u8; RECORD]] = include_bytes!(concat!(env!("OUT_DIR"), "/openers.bin"))
    .as_chunks::<RECORD>()
    .0;
pub const BOOK_RECORDS: usize = BOOK.len();
include!(concat!(env!("OUT_DIR"), "/openers.rs"));

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Hint {
    pub source: &'static str,
    pub piece: Piece,
    pub cells: Cells,
    pub hold: bool,
    pub locks: usize,
    pub pc: bool,
}

fn needs_hold(piece: Piece, held: Option<Piece>, visible: &[Piece]) -> Option<bool> {
    if *visible.first()? == piece {
        Some(false)
    } else {
        (held.or_else(|| visible.get(1).copied()) == Some(piece)).then_some(true)
    }
}

/// Rewind only the visible queue. An unknown bag must never match a book
/// position with a supply requirement, even on an otherwise identical field.
fn current_hand(held: Option<Piece>, visible: &[Piece], after: Bag) -> Option<[u8; 2]> {
    let mut bag = after.draws().fold(0u8, |mask, p| mask | (1 << p as u8));
    if bag == 0 {
        return None;
    }
    for &piece in visible.iter().rev() {
        if bag == book_format::ALL {
            bag = 0;
        }
        let bit = 1 << piece as u8;
        if bag & bit != 0 {
            return None;
        }
        bag |= bit;
    }
    let hold = held.map_or(0, |p| 1 << p as u8);
    Some(book_format::hand(bag | hold, bag & hold))
}

fn known_bag(visible: &[Piece], after: Bag) -> Bag {
    Bag::after_preview(visible, &after.draws().collect::<Vec<_>>())
}

// The two extensions share a bounded, deterministic supply model.
// Branching on a forced seventh piece opens a full bag for the next draw.
// Callers decide whether an unknown bag warrants visible-only evaluation.
fn suffixes(
    visible: &[Piece],
    after: Bag,
    missing: usize,
    mut visit: impl FnMut(&[Piece], Bag) -> Option<()>,
) -> Option<()> {
    if missing == 0 {
        return visit(visible, after);
    }
    if missing > 2 || after == Bag::default() {
        return None;
    }
    let mut q = visible.to_vec();
    for p in after.draws() {
        q.push(p);
        let mut next = after;
        next.reveal(p);
        if missing == 1 {
            visit(&q, next)?;
        } else {
            for r in next.draws() {
                let mut final_bag = next;
                final_bag.reveal(r);
                q.push(r);
                visit(&q, final_bag)?;
                q.pop();
            }
        }
        q.pop();
    }
    Some(())
}

mod boundary;
mod expectimax;
pub use expectimax::Expectation;
mod prefetch;
pub use boundary::{Boundary, jstris_chain_pc_routes};
mod four;
pub use four::FourLine;
mod worker;
pub use worker::{PcRequest, PcTask};
mod chain;
pub use chain::{Reset, chain_pc_routes};
mod ranking;
pub use ranking::{
    checked_opening_hints, checked_opening_lines, mirrored_opening_hints, ranked_opening_hints,
    valid_exclusion,
};

/// Imported positions do not provide an executable path. Verify occupancy,
/// any declared supply and availability through the current piece or Hold.
pub fn opening_hints(
    board: &Board,
    held: Option<Piece>,
    visible: &[Piece],
    after: Bag,
    allowed: Option<&[String]>,
) -> Vec<Hint> {
    ranked_opening_hints(board, held, visible, after, allowed, &[], 0)
}

fn entries(
    board: &Board,
    held: Option<Piece>,
    visible: &[Piece],
    after: Bag,
    allowed: Option<&[String]>,
) -> Vec<(usize, Hint)> {
    if visible.is_empty() || allowed.is_some_and(|a| a.is_empty()) {
        return Vec::new();
    }
    let Some(key) = book_format::position(&board.0) else {
        return Vec::new();
    };
    let hand = current_hand(held, visible, after);
    let start = BOOK.partition_point(|entry| entry[..KEY] < key[..]);
    let matches = BOOK[start..].iter().take_while(|entry| entry[..KEY] == key);
    let mut hints = Vec::new();
    for (offset, entry) in matches.enumerate() {
        let supply = [entry[KEY + 2], entry[KEY + 3]];
        if supply != [0, 0] && hand != Some(supply) {
            continue;
        }
        let source = FAMILIES[entry[KEY] as usize];
        let pc = entry[KEY + 1] & 128 != 0;
        let piece = match entry[KEY + 1] & 127 {
            b'I' => Piece::I,
            b'O' => Piece::O,
            b'T' => Piece::T,
            b'J' => Piece::J,
            b'L' => Piece::L,
            b'S' => Piece::S,
            b'Z' => Piece::Z,
            _ => unreachable!("validated at build time"),
        };
        let cells = std::array::from_fn(|i| {
            let cell = entry[KEY + 4 + i];
            (cell % 10, cell / 10)
        });
        let Some(hold) = needs_hold(piece, held, visible) else {
            continue;
        };
        if allowed.is_some_and(|names| !names.iter().any(|name| name == source)) {
            continue;
        }
        hints.push((
            start + offset,
            Hint {
                source,
                piece,
                cells,
                hold,
                locks: 1,
                pc,
            },
        ));
    }
    hints
}

fn external(piece: Piece) -> pcf::Piece {
    match piece {
        Piece::I => pcf::Piece::I,
        Piece::O => pcf::Piece::O,
        Piece::T => pcf::Piece::T,
        Piece::J => pcf::Piece::J,
        Piece::L => pcf::Piece::L,
        Piece::S => pcf::Piece::S,
        Piece::Z => pcf::Piece::Z,
    }
}

/// A PCF witness after each lock. Cursor is relative to the visible queue at
/// the root. Reachability and attacks still belong to the game's own search.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PcStep {
    pub hint: Hint,
    pub board: Board,
    pub held: Option<Piece>,
    pub cursor: usize,
    /// Advisory next-cycle evidence on the first edge only. Never carry it.
    pub reset: Option<Reset>,
}

/// PCF solves a rectangle in its original coordinates. A later placement
/// can span a previously cleared row. Translate every cell independently
/// before applying the local lock and the ordinary visible-queue policy.
fn witness(
    mut board: Board,
    mut field: pcf::BitBoard,
    mut held: Option<Piece>,
    visible: &[Piece],
    solution: &[pcf::Placement],
    fresh_hold_at: Option<usize>,
) -> Option<Vec<PcStep>> {
    let mut steps = Vec::with_capacity(solution.len());
    let mut cursor = 0;
    for &placement in solution {
        let remaining = visible.get(cursor..)?;
        let (hold, draw) = [false, true].into_iter().find_map(|hold| {
            // An empty Hold can store one of two equal visible pieces. The
            // occupancy is identical but the next cursor and reserve differ.
            if fresh_hold_at == Some(cursor) && (!hold || held.is_some()) {
                return None;
            }
            let d = crate::preview::draw(remaining, held, hold)?;
            (external(d.piece) == placement.kind.piece()).then_some((hold, d))
        })?;
        let mut mask = placement.board().0;
        let mut cells = [(0, 0); 4];
        for cell in &mut cells {
            let bit = mask.trailing_zeros() as usize;
            let (x, y) = (bit % 10, bit / 10);
            let below = (0..y).filter(|&row| field.line_filled(row)).count();
            if board.occupied(x, y - below) {
                return None;
            }
            *cell = (x as u8, (y - below) as u8);
            mask &= mask - 1;
        }
        cells.sort_unstable();
        field = field.combine(placement.board());
        board.lock_cells(&cells);
        held = draw.stored;
        cursor += draw.consumed;
        steps.push(PcStep {
            hint: Hint {
                source: "pcf",
                piece: draw.piece,
                cells,
                hold,
                locks: solution.len() - steps.len(),
                pc: true,
            },
            board,
            held,
            cursor,
            reset: None,
        });
    }
    (board == Board::default() && !steps.is_empty()).then_some(steps)
}

// Bound the number of holes before entering PCF, whose abort flag is
// checked between combos, not within the permutations of one combo.
fn rectangle(
    board: &Board,
    held: Option<Piece>,
    visible: &[Piece],
    depth: usize,
) -> Option<(Vec<pcf::Piece>, pcf::BitBoard)> {
    visible.first()?;
    let high = board.0.iter().copied().max()?;
    if high >= 1 << 6 {
        return None;
    }
    let occupied = board
        .0
        .iter()
        .map(|c| c.count_ones() as usize)
        .sum::<usize>();
    let height = ((64 - high.leading_zeros()) as usize).max(1);
    let n = (height..=6)
        .map(|h| h * 10 - occupied)
        .find(|area| area % 4 == 0)?
        / 4;
    // Hold can change the order, but cannot replace the active piece a
    // future turn needs. Do not spend time solving an unplayable suffix.
    if n == 0 || n > depth.min(6) || n > visible.len() {
        return None;
    }
    let queue: Vec<_> = held
        .into_iter()
        .chain(visible.iter().copied())
        .take(n + 1)
        .map(external)
        .collect();
    let mut bits = 0;
    for (x, &column) in board.0.iter().enumerate() {
        for y in 0..height {
            if column & (1 << y) != 0 {
                bits |= 1u64 << (10 * y + x);
            }
        }
    }
    let field = pcf::BitBoard(bits);
    if (0..height).any(|y| field.line_filled(y)) {
        return None;
    }
    Some((queue, field))
}

/// The original first hard-drop witness. Do not pay for alternative orders
/// or spin checks in seats that leave multi-route selection disabled.
pub fn pc_route(
    board: &Board,
    held: Option<Piece>,
    visible: &[Piece],
    depth: usize,
) -> Option<Vec<PcStep>> {
    let (queue, field) = rectangle(board, held, visible, depth.min(4))?;
    first_hard_drop(board, held, visible, &queue, field)
}

fn first_hard_drop(
    board: &Board,
    held: Option<Piece>,
    visible: &[Piece],
    queue: &[pcf::Piece],
    field: pcf::BitBoard,
) -> Option<Vec<PcStep>> {
    let abort = AtomicBool::new(false);
    let mut result = None;
    pcf::solve_pc(
        queue,
        field,
        true,
        true,
        &abort,
        pcf::placeability::hard_drop_only,
        |route| {
            if result.is_none()
                && let Some(steps) = witness(*board, field, held, visible, route, None)
            {
                result = Some(steps);
                abort.store(true, Ordering::Relaxed);
            }
        },
    );
    result
}

/// Maximum number of full candidate paths returned for local validation.
pub const MAX_PC_ROUTES: usize = 16;

/// Collect alternative PCF witnesses, not certified inputs. Keep the original
/// hard-drop proposal first. Spend remaining slots on different root actions
/// before returning more continuations for an already represented root.
/// A game must still match every lock, including its Hold state and timing.
pub fn pc_routes(
    board: &Board,
    held: Option<Piece>,
    visible: &[Piece],
    depth: usize,
    limit: usize,
) -> Vec<Vec<PcStep>> {
    collect(board, held, visible, depth.min(4), limit)
}

fn collect(
    board: &Board,
    held: Option<Piece>,
    visible: &[Piece],
    depth: usize,
    limit: usize,
) -> Vec<Vec<PcStep>> {
    cancellable(board, held, visible, depth, limit, &AtomicBool::new(false))
}

fn cancellable(
    board: &Board,
    held: Option<Piece>,
    visible: &[Piece],
    depth: usize,
    limit: usize,
    cancel: &AtomicBool,
) -> Vec<Vec<PcStep>> {
    let limit = limit.min(MAX_PC_ROUTES);
    if limit == 0 || cancel.load(Ordering::Relaxed) {
        return Vec::new();
    }
    let Some((queue, field)) = rectangle(board, held, visible, depth) else {
        return Vec::new();
    };
    // Consult a pre-solved hand only after observing the empty board and
    // proving the current depth/visibility can still execute the full PC.
    let prepared = if *board == Board::default() {
        prefetch::prepared(held, visible)
    } else {
        None
    };
    let mut roots: Vec<_> = prepared
        .or_else(|| first_hard_drop(board, held, visible, &queue, field))
        .into_iter()
        .collect();
    if limit == 1 || cancel.load(Ordering::Relaxed) {
        return roots;
    }

    // unique=false is essential: PCF otherwise reports just one ordering of
    // a tiling. Bound reconstruction separately from the returned route count.
    let abort = AtomicBool::new(false);
    let mut examined = 0;
    let mut continuations = Vec::new();
    pcf::solve_pc(
        &queue,
        field,
        true,
        false,
        &abort,
        pcf::placeability::simple_srs_spins,
        |route| {
            if cancel.load(Ordering::Relaxed) {
                abort.store(true, Ordering::Relaxed);
                return;
            }
            if abort.load(Ordering::Relaxed) {
                return;
            }
            examined += 1;
            let alternatives = visible
                .windows(2)
                .take(route.len())
                .enumerate()
                .filter(|(_, pair)| held.is_none() && pair[0] == pair[1])
                .map(|(index, _)| Some(index));
            for swap in std::iter::once(None).chain(alternatives) {
                let Some(steps) = witness(*board, field, held, visible, route, swap) else {
                    continue;
                };
                if !roots.iter().any(|r| r[0] == steps[0]) {
                    roots.push(steps);
                    if roots.len() == limit {
                        break;
                    }
                } else if continuations.len() < limit - 1
                    && !roots.contains(&steps)
                    && !continuations.contains(&steps)
                {
                    continuations.push(steps);
                }
            }
            if roots.len() == limit || examined >= 64 {
                abort.store(true, Ordering::Relaxed);
            }
        },
    );
    roots.extend(continuations.into_iter().take(limit - roots.len()));
    roots
}

#[cfg(test)]
mod tests {
    use super::*;
    use Piece::*;

    #[test]
    fn packed_books_preserve_positions_and_ownership() {
        assert_eq!(
            FAMILIES
                .iter()
                .filter(|name| name.starts_with("cc-"))
                .count(),
            20
        );
        assert_eq!(COLD_CLEAR_RECORDS, 3650);
        assert_eq!(BOOK_RECORDS > COLD_CLEAR_RECORDS, KASUGAI_SHA256.is_some());
        assert!(BOOK.windows(2).all(|pair| pair[0][..KEY] <= pair[1][..KEY]));
        assert_eq!(BOOK_SHA256.len(), 64);
        for entry in BOOK {
            let family = FAMILIES[entry[KEY] as usize];
            assert!(!family.is_empty());
            assert_eq!(family.starts_with("cc-"), entry[KEY + 2] != 0);
            assert!(entry[KEY + 3].count_ones() <= 1);
            assert_eq!(entry[KEY + 3] & !entry[KEY + 2], 0);
            let cells = &entry[KEY + 4..];
            assert_eq!(cells.len(), 4);
            for (i, &cell) in cells.iter().enumerate() {
                assert!(cell < 240 && !cells[..i].contains(&cell));
                let (x, y) = (usize::from(cell % 10), usize::from(cell / 10));
                assert_eq!(entry[x * 3 + 2 - y / 8] & (1 << (y % 8)), 0, "{family}");
            }
        }
    }

    #[test]
    fn exact_hint_only_uses_current_or_reachable_hold() {
        let board = Board::default();
        let pieces = [I, O, T, J, L, S, Z];
        let rest = |seen: &[Piece]| {
            Bag::remaining(
                &pieces
                    .into_iter()
                    .filter(|p| !seen.contains(p))
                    .collect::<Vec<_>>(),
            )
        };
        let hint = pieces
            .into_iter()
            .flat_map(|p| opening_hints(&board, None, &[p], rest(&[p]), None))
            .find(|h| h.source == "cc-mko")
            .unwrap();
        let other = if hint.piece == I { T } else { I };
        let only = vec![hint.source.to_string()];
        let hints = |held: Option<Piece>, visible: &[Piece]| {
            let mut seen = visible.to_vec();
            seen.extend(held);
            opening_hints(&board, held, visible, rest(&seen), Some(&only))
        };
        assert!(!hint.hold);
        assert!(hints(None, &[]).is_empty());
        assert!(
            hints(Some(hint.piece), &[other])
                .iter()
                .any(|h| h.hold && h.cells == hint.cells)
        );
        assert!(
            hints(None, &[other, hint.piece])
                .iter()
                .any(|h| h.hold && h.cells == hint.cells)
        );
        assert!(
            hints(Some(other), &[other, hint.piece])
                .iter()
                .all(|h| h.piece == other)
        );
        assert!(opening_hints(&Board([1 << 24; 10]), None, &pieces, Bag::FULL, None).is_empty());
        assert!(opening_hints(&board, None, &pieces, Bag::FULL, Some(&[])).is_empty());
        assert!(opening_hints(&board, None, &pieces, Bag::default(), Some(&only)).is_empty());
    }

    #[test]
    fn dpc_needs_an_extra_piece_and_known_bag_phase() {
        let q = [I, O, T, J, L, S];
        let only = ["cc-dpc".to_string()];
        let probe = |hold, left: &[Piece]| {
            opening_hints(
                &Board::default(),
                hold,
                &q,
                Bag::remaining(left),
                Some(&only),
            )
        };
        assert!(probe(None, &[Z]).is_empty());
        assert!(probe(Some(I), &[]).is_empty());
        assert!(probe(Some(I), &[O]).is_empty());
        assert!(probe(Some(I), &[Z]).iter().any(|h| h.piece == I));
        // The last piece of one bag can also be the active piece without Hold.
        assert!(probe(None, &[I, Z]).iter().any(|h| h.piece == I));
    }

    #[test]
    fn pcf_is_bounded_and_never_uses_an_unknown_piece() {
        let mut board = Board([1, 1, 1, 0, 0, 0, 0, 1, 1, 1]);
        assert!(pc_route(&board, Some(I), &[], 2).is_none());
        assert!(pc_route(&board, None, &[O], 2).is_none());
        assert!(pc_route(&board, None, &[I], 0).is_none());
        assert!(pc_route(&Board([1 << 6; 10]), None, &[I], 1).is_none());
        let held = pc_route(&board, Some(I), &[O], 1).unwrap()[0].hint;
        assert!(held.hold && held.pc);
        assert_eq!(held.locks, 1);
        let fresh = pc_route(&board, None, &[O, I], 1).unwrap()[0].hint;
        assert_eq!(held, fresh);
        assert_eq!(held.cells, [(3, 0), (4, 0), (5, 0), (6, 0)]);
        assert_eq!(board.lock_cells(&held.cells), 1);
        assert_eq!(board, Board::default());
    }

    #[test]
    fn pc_routes_diversify_roots_then_retain_distinct_continuations() {
        // One tiling. The three O placements can be made in all six orders.
        let board = Board([3, 3, 3, 3, 0, 0, 0, 0, 0, 0]);
        let routes = |n| pc_routes(&board, None, &[O, O, O], 3, n);
        assert!(routes(0).is_empty());
        let first = pc_route(&board, None, &[O, O, O], 3).unwrap();
        assert_eq!(routes(1), [first.clone()]);
        let all = routes(usize::MAX);
        assert_eq!(all.len(), 6);
        assert_eq!(all[0], first);
        assert_eq!(routes(3), all[..3]);
        for (i, r) in all.iter().enumerate() {
            assert!(!all[..i].contains(r));
            if i < 3 {
                assert!(!all[..i].iter().any(|other| other[0] == r[0]));
            }
            let mut b = board;
            for (index, step) in r.iter().enumerate() {
                assert_eq!(step.cursor, index + 1);
                assert!(!step.hint.hold);
                b.lock_cells(&step.hint.cells);
                assert_eq!(b, step.board);
            }
            assert_eq!(b, Board::default());
        }
    }

    #[test]
    fn pc_routes_keep_different_clear_schedules() {
        let board = Board([3, 3, 3, 3, 0, 0, 0, 0, 0, 0]);
        let routes = pc_routes(&board, None, &[O, I, I, J], 3, 8);
        let schedules: Vec<Vec<_>> = routes
            .iter()
            .map(|r| {
                let mut b = board;
                r.iter().map(|s| b.lock_cells(&s.hint.cells)).collect()
            })
            .collect();
        assert!(schedules.contains(&vec![0, 1, 1]));
        assert!(schedules.contains(&vec![0, 0, 2]));
    }

    #[test]
    fn pc_routes_keep_explicit_and_fresh_hold_choices() {
        let board = Board([0, 0, 3, 3, 3, 3, 1, 1, 1, 1]);
        let options = pc_routes(&board, Some(I), &[O, I], 2, 4);
        assert!(
            options
                .iter()
                .any(|r| r[0].hint.piece == I && r[0].hint.hold)
        );
        assert!(
            options
                .iter()
                .any(|r| r[0].hint.piece == O && !r[0].hint.hold)
        );
        assert!(pc_routes(&board, None, &[I], 2, 4).is_empty());
        let board = Board([1, 1, 1, 0, 0, 0, 0, 1, 1, 1]);
        let options = pc_routes(&board, None, &[I, I], 1, 4);
        assert_eq!(options.len(), 2);
        assert_eq!(options[0][0].hint.cells, options[1][0].hint.cells);
        assert_eq!((options[0][0].cursor, options[0][0].held), (1, None));
        assert_eq!((options[1][0].cursor, options[1][0].held), (2, Some(I)));
        assert!(options[1][0].hint.hold);
    }

    #[test]
    fn pc_routes_include_tucks_only_in_multi_route_mode() {
        // Tuck O under the two-cell roof before blocking the entry.
        let board = Board([7, 4, 4, 0, 0, 3, 3, 7, 7, 7]);
        assert!(pc_routes(&board, None, &[O, O, I], 3, 1).is_empty());
        let routes = pc_routes(&board, None, &[O, O, I], 3, 8);
        assert!(!routes.is_empty());
        assert_eq!(routes[0][0].hint.cells, [(1, 0), (1, 1), (2, 0), (2, 1)]);
        assert_eq!(routes[0][2].board, Board::default());
    }

    #[test]
    fn pcf_preserves_the_whole_visible_route_across_intermediate_clears() {
        let board = Board([15, 15, 15, 15, 15, 15, 15, 15, 0, 0]);
        let route = pc_route(&board, Some(O), &[I, O, J], 2).unwrap();
        assert_eq!(route.len(), 2);
        assert_eq!(route[0].hint.locks, 2);
        assert!(route[0].hint.hold);
        assert_eq!(route[0].board, Board([3, 3, 3, 3, 3, 3, 3, 3, 0, 0]));
        assert_eq!(route[1].hint.cells, route[0].hint.cells);
        assert_eq!(route[1].hint.locks, 1);
        assert!(!route[1].hint.hold);
        assert_eq!(route[1].held, Some(I));
        assert_eq!(route[1].cursor, 2);
        assert_eq!(route[1].board, Board::default());
        assert!(pc_route(&board, Some(O), &[I, O, J], 1).is_none());
        // PCF can permute the reserve into a final lock. Without a known
        // active piece at that turn it is not an executable local sequence.
        assert!(pc_route(&board, Some(O), &[O], 2).is_none());
    }
}
