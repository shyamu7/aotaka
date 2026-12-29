//! Reuse evaluated branches, never a root action or a discounted path score.
use super::*;
use std::cell::RefCell;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Key {
    board: Board,
    chain: Chain,
    pending: u32,
    piece: Piece,
    has_t: bool,
    weights: Weights,
}

#[derive(Clone, Copy)]
struct Edge {
    board: Board,
    chain: Chain,
    pending: u32,
    gain: i32,
    terrain: i32,
}

#[derive(Default)]
struct Slot {
    key: Option<Key>,
    edges: Vec<Edge>,
}

const SIZE: usize = 512;
thread_local! {
    static TABLE: RefCell<Vec<Slot>>=RefCell::new((0..SIZE).map(|_|Slot::default()).collect());
}

// Cursor and hold affect future choices, not the lock or terrain once
// piece and T availability are fixed. Restore them from the caller.
pub(super) fn expand(
    s: State,
    piece: Piece,
    has_t: bool,
    w: &Weights,
    mut visit: impl FnMut(State, i32, i32),
) {
    let key = Key {
        board: s.board,
        chain: s.chain,
        pending: s.pending,
        piece,
        has_t,
        weights: *w,
    };
    let hash = s.board.0.iter().fold(piece as u64, |h, c| {
        (h ^ c).wrapping_mul(0x9e3779b97f4a7c15)
    });
    let index = (hash >> (64 - SIZE.ilog2())) as usize;
    TABLE.with_borrow_mut(|slots| {
        let slot = &mut slots[index];
        if slot.key != Some(key) {
            slot.key = None;
            slot.edges.clear();
            moves::for_each_lock(&s.board, piece, |cells, spin| {
                let (child, gain) = advance(s, piece, &cells, spin, w);
                let terrain = evaluate(&child, has_t, w);
                visit(child, gain, terrain);
                slot.edges.push(Edge {
                    board: child.board,
                    chain: child.chain,
                    pending: child.pending,
                    gain,
                    terrain,
                });
            });
            slot.key = Some(key);
            return;
        }
        for edge in &slot.edges {
            visit(
                State {
                    board: edge.board,
                    chain: edge.chain,
                    pending: edge.pending,
                    ..s
                },
                edge.gain,
                edge.terrain,
            );
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use Piece::*;

    #[test]
    fn cached_transitions_match_fresh_locks_across_contexts() {
        let mut s = State {
            board: Board([7, 7, 7, 7, 5, 0, 1, 1, 3, 3]),
            held: None,
            cursor: 2,
            chain: Chain::default(),
            pending: 0,
        };
        let mut w = Weights::default();
        let mut has_t = false;
        for step in 0..7 {
            match step {
                1 => {
                    s.held = Some(I);
                    s.cursor = 5;
                }
                2 => s.pending = 5,
                3 => s.chain.streak = 8,
                4 => has_t = true,
                5 => w.height += 20,
                6 => s.chain.b2b = true,
                _ => {}
            }
            let mut reference = vec![];
            moves::for_each_lock(&s.board, T, |cells, spin| {
                let (c, g) = advance(s, T, &cells, spin, &w);
                reference.push((c, g, evaluate(&c, has_t, &w)));
            });
            assert!(!reference.is_empty());
            for _ in 0..2 {
                let mut got = vec![];
                expand(s, T, has_t, &w, |c, g, t| got.push((c, g, t)));
                assert!(got == reference, "cached branch diverged at step {step}");
            }
        }
    }
}
