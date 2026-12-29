use super::{Board, Piece};

// Low bit at the bottom, final spinning T excluded. Geometry references and
// limitations of the selected variants are in docs/jstris-spin.md.
// Six-lock doubles. Enumerate a bottom-facing T with a one-sided roof,
// both bottom rows otherwise filled, and four cells in the next two
// rows. Keep the seven mirror classes tileable by five distinct non-Ts
// with no hole outside the slot. Actual reachability still depends on order.
pub(super) const FAST: [Board; 7] = [
    Board([7, 1, 0, 5, 7, 3, 7, 3, 3, 3]),
    Board([3, 3, 7, 1, 0, 5, 7, 3, 7, 3]),
    Board([3, 3, 7, 1, 0, 13, 7, 3, 3, 3]),
    Board([3, 7, 13, 0, 1, 3, 3, 3, 3, 7]),
    Board([3, 7, 13, 0, 1, 3, 3, 7, 3, 3]),
    Board([7, 1, 0, 13, 7, 3, 3, 3, 3, 3]),
    Board([7, 3, 3, 1, 0, 13, 7, 3, 3, 3]),
];
pub(super) const TKI: Board = Board([7, 1, 0, 13, 15, 15, 7, 3, 3, 3]);
pub(super) const MECHANICAL: Board = Board([7, 6, 15, 31, 31, 27, 1, 3, 7, 7]);
pub(super) const LST: Board = Board([7, 3, 0, 11, 15, 7, 31, 15, 15, 15]);
// Four additional mirror classes with a seven-lock double for
// orders without a six-lock route or a horizontal SDPC.
pub(super) const LATE: [Board; 4] = [
    Board([7, 3, 3, 1, 0, 13, 15, 3, 7, 15]),
    Board([7, 1, 0, 13, 15, 15, 3, 3, 7, 3]),
    Board([3, 7, 13, 0, 1, 3, 15, 15, 3, 7]),
    Board([3, 7, 13, 0, 1, 7, 7, 7, 7, 7]),
];
pub(super) const PCO_I: Board = Board([15, 15, 15, 15, 0, 0, 2, 7, 15, 15]);
pub(super) const PCO: Board = Board([15, 15, 15, 0, 0, 0, 2, 7, 15, 15]);
pub(super) const MKO: Board = Board([15, 7, 1, 0, 1, 7, 15, 3, 3, 15]);
pub(super) const MKO_DOUBLE: Board = Board([15, 31, 13, 0, 1, 7, 15, 3, 3, 15]);
pub(super) const CASTLE: Board = Board([15, 15, 15, 15, 13, 0, 1, 15, 15, 15]);
// Complementary double targets after a six- or seven-lock opening.
// Each relay leaves a hole-free surface at most three rows high.
pub(super) const DOUBLES: &[(&str, Board)] = &[
    ("mechanical", MECHANICAL),
    ("castle", CASTLE),
    ("lst", LST),
    ("relay", Board([6, 7, 31, 31, 27, 1, 3, 7, 7, 15])),
    ("relay", Board([6, 31, 27, 0, 3, 7, 15, 15, 15, 15])),
    ("relay", Board([15, 15, 11, 1, 3, 6, 6, 15, 31, 31])),
    ("relay", Board([6, 15, 31, 27, 1, 3, 6, 15, 15, 15])),
    ("relay", Board([7, 7, 3, 1, 27, 31, 31, 15, 6, 7])),
    ("relay", Board([15, 13, 13, 7, 3, 23, 31, 12, 12, 15])),
];
pub(super) const SINGLE: Board = Board([15, 27, 1, 3, 2, 2, 2, 7, 7, 15]);
pub(super) const AFTER_SINGLE: Board = Board([7, 15, 3, 3, 0, 0, 0, 3, 3, 7]);
pub(super) const SD_DOUBLE: Board = Board([127, 63, 63, 27, 1, 3, 6, 23, 31, 31]);
// Honey Cup variant with a tuck. It leaves more second bags able
// to build the first target, which has a high TSD + PC rate.
pub(super) const HONEY_TUCK: Board = Board([3, 3, 7, 3, 3, 2, 1, 15, 47, 63]);
pub(super) const HONEY_TUCK_TRIPLES: &[Board] = &[
    Board([31, 31, 63, 63, 15, 10, 97, 127, 127, 127]),
    Board([255, 127, 127, 15, 15, 10, 33, 63, 63, 63]),
    Board([31, 127, 15, 63, 15, 10, 33, 63, 255, 255]),
    Board([63, 31, 127, 15, 15, 10, 33, 63, 255, 255]),
    Board([127, 31, 63, 15, 15, 10, 33, 63, 255, 255]),
];
pub(super) const HONEY: Board = Board([7, 15, 15, 1, 2, 3, 3, 7, 7, 31]);
pub(super) const HONEY_TRIPLES: [Board; 4] = [
    Board([127, 127, 127, 97, 10, 15, 63, 63, 31, 31]),
    Board([127, 31, 63, 33, 10, 15, 63, 63, 63, 255]),
    Board([127, 127, 127, 97, 10, 15, 15, 15, 127, 127]),
    Board([127, 31, 63, 33, 10, 15, 63, 15, 255, 255]),
];
pub(super) const STRAY: Board = Board([15, 7, 7, 3, 7, 2, 1, 15, 15, 7]);
pub(super) const TRIPLES: [Board; 5] = [
    Board([63, 31, 31, 63, 15, 10, 97, 127, 127, 127]),
    Board([31, 31, 15, 15, 15, 10, 225, 255, 255, 255]),
    Board([15, 31, 127, 63, 15, 10, 33, 63, 255, 255]),
    Board([15, 255, 255, 63, 15, 10, 33, 63, 31, 127]),
    Board([31, 127, 127, 127, 15, 10, 33, 63, 31, 127]),
];
// Six pieces remain after a six-line PC. Build the base now, then
// choose a roof from the revealed fourth bag. Missing I, J/L, S/Z, O
// and T respectively. The last variant finishes with a double.
pub(super) const TPC: &[(Board, &[Board], u8)] = &[
    (
        Board([15, 7, 1, 2, 3, 3, 7, 3, 7, 7]),
        &[
            Board([255, 63, 33, 10, 15, 15, 31, 31, 63, 63]),
            Board([255, 255, 225, 10, 15, 15, 31, 31, 15, 15]),
        ],
        3,
    ),
    (
        Board([15, 15, 7, 1, 2, 3, 3, 7, 7, 1]),
        &[
            Board([63, 63, 63, 33, 10, 15, 63, 63, 31, 31]),
            Board([127, 127, 127, 97, 10, 15, 15, 15, 31, 31]),
        ],
        3,
    ),
    (
        Board([7, 1, 2, 3, 3, 7, 15, 15, 7, 1]),
        &[Board([63, 33, 10, 15, 63, 63, 63, 63, 31, 31])],
        3,
    ),
    (
        Board([7, 7, 3, 7, 2, 0, 0, 1, 31, 63]),
        &[Board([63, 63, 15, 15, 14, 14, 10, 225, 255, 255])],
        3,
    ),
    (
        Board([3, 1, 1, 3, 3, 7, 2, 1, 127, 15]),
        &[Board([15, 31, 31, 15, 15, 15, 10, 225, 255, 255])],
        3,
    ),
    (
        Board([15, 7, 1, 7, 1, 2, 3, 3, 7, 15]),
        &[Board([63, 31, 31, 63, 33, 10, 15, 63, 63, 63])],
        3,
    ),
    (
        Board([63, 31, 1, 0, 0, 2, 7, 3, 7, 7]),
        &[Board([255, 255, 225, 10, 14, 14, 15, 15, 63, 63])],
        3,
    ),
    (
        Board([15, 15, 15, 7, 1, 0, 0, 4, 13, 15]),
        &[Board([63, 63, 127, 31, 13, 4, 1, 23, 127, 255])],
        2,
    ),
];
// Prefer exits that can score another spin in the following four-line
// PC, then fall back to targets for difficult orders.
// A carry and a whole bag. Reflection also covers the L and Z carries.
pub(super) const DPC: &[(&[Piece], Board)] = {
    use Piece::*;
    &[
        (&[S, O], Board([15, 7, 7, 6, 7, 6, 3, 1, 27, 15])),
        (&[I], Board([7, 3, 3, 1, 0, 13, 31, 15, 15, 15])),
        (&[J], Board([63, 31, 7, 7, 13, 0, 1, 3, 3, 7])),
        (&[T], Board([6, 15, 7, 7, 6, 3, 1, 11, 15, 15])),
        (&[S], Board([15, 3, 1, 27, 31, 7, 6, 6, 6, 7])),
        (&[O], Board([3, 15, 15, 7, 15, 15, 13, 0, 1, 7])),
        (&[I], Board([7, 3, 3, 1, 0, 13, 7, 3, 63, 63])),
        (&[J], Board([7, 6, 6, 6, 3, 1, 27, 15, 15, 15])),
        (&[T], Board([7, 3, 3, 1, 0, 5, 31, 15, 15, 31])),
        (&[O], Board([7, 7, 7, 7, 6, 3, 0, 11, 15, 31])),
        (&[I], Board([7, 1, 0, 13, 15, 15, 7, 3, 3, 63])),
        (&[J], Board([63, 63, 7, 1, 0, 5, 7, 3, 7, 3])),
        (&[T], Board([7, 3, 3, 1, 0, 5, 15, 15, 31, 31])),
        (&[O, I], Board([3, 7, 15, 15, 13, 0, 1, 7, 15, 15])),
        (&[J], Board([15, 15, 7, 15, 11, 1, 3, 6, 7, 6])),
        (&[T], Board([6, 15, 15, 11, 1, 3, 6, 7, 7, 15])),
        (&[O], Board([6, 15, 7, 6, 2, 0, 11, 15, 7, 63])),
        (&[I], Board([7, 7, 7, 13, 0, 1, 7, 7, 7, 63])),
        (&[J], Board([7, 15, 11, 1, 3, 6, 7, 6, 15, 15])),
        (&[T], Board([15, 11, 1, 3, 6, 6, 7, 7, 15, 15])),
        (&[I], Board([3, 7, 15, 3, 1, 0, 13, 31, 15, 15])),
        (&[J], Board([3, 7, 13, 0, 1, 7, 31, 15, 15, 7])),
        (&[T], Board([7, 7, 6, 6, 7, 6, 2, 1, 59, 63])),
        (&[J], Board([15, 7, 6, 6, 6, 3, 1, 11, 15, 31])),
        (&[J], Board([7, 1, 0, 13, 15, 15, 7, 3, 7, 31])),
        (&[J], Board([6, 7, 6, 2, 0, 27, 15, 15, 7, 31])),
        (&[J], Board([7, 15, 15, 31, 27, 0, 2, 6, 7, 6])),
        (&[J], Board([6, 7, 7, 7, 15, 27, 1, 3, 7, 7])),
        (&[J], Board([15, 15, 27, 0, 2, 6, 7, 31, 7, 6])),
        (&[J], Board([31, 15, 11, 1, 3, 6, 6, 6, 7, 15])),
        (&[J], Board([7, 31, 15, 15, 3, 7, 13, 0, 1, 7])),
        (&[S], Board([6, 7, 7, 3, 1, 27, 15, 7, 6, 15])),
        (&[T], Board([15, 7, 6, 6, 6, 15, 27, 1, 3, 15])),
        // A double is still possible here, even though some fifth bags
        // cannot be finished as a clean PC under our rotation rules.
        (&[J], Board([15, 7, 7, 15, 15, 7, 13, 0, 1, 7])),
        (&[T], Board([7, 1, 0, 5, 7, 7, 7, 7, 31, 31])),
        (&[J], Board([7, 31, 6, 7, 6, 2, 0, 11, 15, 31])),
        (&[J], Board([6, 3, 0, 11, 15, 7, 15, 7, 7, 15])),
    ]
};
