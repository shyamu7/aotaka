//! Two-line PCF cache. Preserve input order and Hold occupancy. The board
//! is always empty, the horizon is five locks, and the only placement
//! policy is hard drop. All other observations require a new query.
use super::{Board, PcStep, Piece, first_hard_drop, rectangle};
use std::{cell::RefCell, collections::HashMap};

#[derive(Hash, PartialEq, Eq, Clone, Copy)]
struct Supply {
    held: bool,
    pieces: [Piece; 6],
}
impl Supply {
    fn new(held: Option<Piece>, visible: &[Piece]) -> Option<Self> {
        let mut supply = held.into_iter().chain(visible.iter().copied());
        let mut pieces = [Piece::I; 6];
        for p in &mut pieces {
            *p = supply.next()?;
        }
        Some(Self {
            held: held.is_some(),
            pieces,
        })
    }
}

#[derive(Default)]
struct Table {
    // Only visible hands retain actions. Conditional draws contribute a
    // single terminal value per ordered supply and never a playable route.
    routes: HashMap<Supply, Vec<PcStep>>,
    values: HashMap<Supply, bool>,
}
thread_local! {
    static TABLE: RefCell<Table> = RefCell::new(Table::default());
}

pub(super) fn prepared(held: Option<Piece>, visible: &[Piece]) -> Option<Vec<PcStep>> {
    let key = Supply::new(held, visible)?;
    TABLE.with(|t| t.borrow().routes.get(&key).cloned())
}

pub(super) fn evaluate(held: Option<Piece>, visible: &[Piece], known: bool) -> bool {
    let Some(key) = Supply::new(held, visible) else {
        return false;
    };
    TABLE.with(|t| {
        let mut table = t.borrow_mut();
        if let Some(&hit) = table.values.get(&key)
            && (!hit || !known || table.routes.contains_key(&key))
        {
            return hit;
        }
        let empty = Board::default();
        let plan = rectangle(&empty, held, visible, 5)
            .and_then(|(pieces, field)| first_hard_drop(&empty, held, visible, &pieces, field));
        let hit = plan.is_some();
        if known && let Some(route) = plan {
            if table.routes.len() >= 64 {
                table.routes.clear();
            }
            table.routes.insert(key, route);
        }
        if table.values.len() >= 4096 {
            table.values.clear();
        }
        table.values.insert(key, hit);
        hit
    })
}

#[cfg(test)]
mod tests {
    use super::super::{Bag, chain_pc_routes};
    use super::*;
    use Piece::*;
    #[test]
    fn a_real_reset_and_the_same_order_are_required_before_replay() {
        TABLE.with(|t| *t.borrow_mut() = Table::default());
        let q = [L, J, T, O, L, J];
        assert!(evaluate(None, &q, false));
        assert!(prepared(None, &q).is_none());
        // One visible I cashes the well. The remaining six pieces can be
        // solved early, but this route ends at the FIRST empty board.
        let mut current = vec![I];
        current.extend(q);
        let b = Board([1, 1, 1, 0, 0, 0, 0, 1, 1, 1]);
        let plans = chain_pc_routes(&b, None, &current, Bag::default(), 1, 8, false);
        assert_eq!(plans[0].len(), 1);
        assert!(plans[0][0].reset.unwrap().next_pc_ready);
        let early = prepared(None, &q).unwrap();
        assert_eq!(early.len(), 5);
        assert!(prepared(None, &q[..5]).is_none());
        assert!(prepared(Some(L), &q[1..]).is_none());
        assert!(prepared(None, &[J, L, T, O, L, J]).is_none());
        assert!(
            chain_pc_routes(&Board::default(), None, &q, Bag::default(), 4, 8, false).is_empty()
        );
        let play = chain_pc_routes(&Board::default(), None, &q, Bag::default(), 5, 16, false);
        assert!(
            play.iter()
                .any(|r| r.iter().map(|s| s.hint).eq(early.iter().map(|s| s.hint)))
        );
        let mut board = Board::default();
        let mut held = None;
        let mut cursor = 0;
        for step in early {
            let draw = crate::preview::draw(&q[cursor..], held, step.hint.hold).unwrap();
            assert_eq!(draw.piece, step.hint.piece);
            cursor += draw.consumed;
            held = draw.stored;
            board.lock_cells(&step.hint.cells);
            assert_eq!((step.board, step.held, step.cursor), (board, held, cursor));
        }
        assert_eq!(board, Board::default());

        // Ordinary six-piece observation. Burn a held I and retain the
        // active L. The post-lock draw may append a new piece without
        // invalidating the exact five inputs this preview already proved.
        let bag = Bag::remaining(&[I, T, O, S, Z]);
        let current = chain_pc_routes(&b, Some(I), &q, bag, 1, 8, false);
        assert!(current[0][0].hint.hold);
        assert_eq!(current[0][0].held, Some(L));
        assert!(current[0][0].reset.unwrap().next_pc_ready);
        let next = [J, T, O, L, J, Z];
        let plan = prepared(Some(L), &next).unwrap();
        let mut after = bag;
        after.reveal(Z);
        let replayed = chain_pc_routes(&board, Some(L), &next, after, 5, 16, false);
        assert!(
            replayed
                .iter()
                .any(|r| r.iter().map(|s| s.hint).eq(plan.iter().map(|s| s.hint)))
        );
    }
}
