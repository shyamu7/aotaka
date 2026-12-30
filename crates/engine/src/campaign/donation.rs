//! A future feeder is a geometric hypothesis. Only real search children may
//! confirm the line and receive attack credit. See Clys ccae45f eval.cpp:322.
use super::{Edge, field::Field, spins};
use crate::{Board, Piece, preview::draw};
use aotaka_core::srs::shapes;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub(super) struct Setup {
    feeder: char,
    hold: bool,
    cells: [(u8, u8); 4],
    lines: u8,
    spins: u8,
    pub units: i32,
}

// Count consecutive T draws that can *actually* be requested using Hold.
// In particular an empty Hold uses two queue entries on the first swap.
fn consecutive(visible: &[Piece], held: Option<Piece>, depth: u8) -> u8 {
    if depth == 0 {
        return 0;
    }
    [false, true]
        .into_iter()
        .filter_map(|hold| {
            let d = draw(visible, held, hold)?;
            if d.piece != Piece::T {
                return None;
            }
            Some(1 + consecutive(&visible[d.consumed..], d.stored, depth - 1))
        })
        .max()
        .unwrap_or(0)
}

fn landings(b: &Board, piece: Piece, mut visit: impl FnMut([(u8, u8); 4])) {
    use Piece::*;
    let n = match piece {
        O => 1,
        I | S | Z => 2,
        _ => 4,
    };
    let heights = b.0.map(|col| (64 - col.leading_zeros()) as i8);
    for form in shapes(piece).into_iter().take(n) {
        let min = form.iter().map(|p| p.0).min().unwrap();
        let max = form.iter().map(|p| p.0).max().unwrap();
        for x in -min..10 - max {
            let y = form
                .iter()
                .map(|&(dx, dy)| heights[(x + dx) as usize] - dy)
                .max()
                .unwrap();
            let cells = form.map(|(dx, dy)| ((x + dx) as u8, (y + dy) as u8));
            if cells.iter().all(|&(_, h)| h < 20) {
                visit(cells);
            }
        }
    }
}

/// Probe at most two choices of feeder (34 geometries each). After a
/// geometrically quiet lock, compare the visible recursive T projection
/// against the direct option and charge for any unhealed damage.
pub(super) fn probe(e: &Edge<'_>, depth: u8, direct: u8, danger: u8) -> Option<Setup> {
    let mut best = None;
    if depth == 0 || e.remaining.len() < 2 || e.virtual_rise != 0 {
        return None;
    }
    let before = Field::read(e.after);
    for hold in [false, true] {
        let Some(d) = draw(e.remaining, e.held, hold) else {
            continue;
        };
        if d.piece == Piece::T || (hold && d.piece == e.remaining[0] && e.held.is_some()) {
            continue;
        }
        let ts = consecutive(&e.remaining[d.consumed..], d.stored, depth.min(3));
        if ts == 0 {
            continue;
        }
        landings(e.after, d.piece, |cells| {
            if cells.iter().any(|&(_, y)| y + 1 >= danger) {
                return;
            }
            let mut next = *e.after;
            if next.lock_cells(&cells) != 0 {
                return;
            }
            let p = spins::simulate(&next, usize::from(ts));
            if p.lines < 2 || p.lines <= direct {
                return;
            }
            let damage = (-p.relief - before.buried()).max(0);
            let units = (2 * i32::from(p.lines - direct) + i32::from(p.count) - 1 - damage).min(10);
            if units <= 0 || best.is_some_and(|old: Setup| old.units >= units) {
                return;
            }
            let feeder = match d.piece {
                Piece::I => 'I',
                Piece::O => 'O',
                Piece::L => 'L',
                Piece::J => 'J',
                Piece::S => 'S',
                Piece::Z => 'Z',
                Piece::T => unreachable!(),
            };
            best = Some(Setup {
                feeder,
                hold,
                cells,
                lines: p.lines,
                spins: p.count,
                units,
            });
        });
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Piece::*,
        Spin,
        campaign::{Event, Options, Plan},
        policy::{Mode, Policy, Rules},
    };

    fn edge() -> Edge<'static> {
        Edge {
            before: &Board([1, 0, 5, 3, 3, 3, 0, 0, 0, 0]),
            after: &Board([1, 0, 5, 3, 3, 3, 3, 3, 0, 0]),
            cells: &[(6, 0), (7, 0), (6, 1), (7, 1)],
            remaining: &[O, T],
            held: None,
            bag: Default::default(),
            piece: O,
            spin: Spin::None,
            lines: 0,
            streak: 0,
            before_streak: 0,
            pending: 0,
            rise: 0,
            virtual_rise: 0,
            pc: false,
            b2b: false,
        }
    }
    fn plan(e: &Edge<'_>, o: &Options, a: Event) -> Plan {
        let p = Policy::new(Rules::Jstris);
        Plan::default().advance(o, p.rules, p.tactics, p.four_wide, e, a)
    }
    #[test]
    fn donor_requires_visible_order_no_hidden_t_and_an_undamaged_board() {
        let mut e = edge();
        let o = Options {
            enabled: true,
            donation: 3,
            ..Options::default()
        };
        let old = plan(&e, &Options { donation: 0, ..o }, Event::default());
        let result = plan(&e, &o, Event::default());
        let d = result.donation_plan.unwrap();
        assert_eq!((d.feeder, d.lines, d.spins), ('O', 2, 1));
        assert_eq!(result.gain, old.gain);
        assert_eq!(result.terrain - old.terrain, 3 * d.units);
        assert_eq!((result.raw, result.sent, result.cancelled), (0, 0, 0));
        let mut next = *e.after;
        assert_eq!(next.lock_cells(&d.cells), 0);
        assert_eq!(next.lock_cells(&[(0, 1), (1, 1), (2, 1), (1, 0)]), 2);
        e.remaining = &[O];
        e.held = Some(T);
        assert!(probe(&e, 3, 0, 15).is_none());
        e.remaining = &[O, I];
        assert!(probe(&e, 3, 0, 15).is_some());
        e.held = None;
        assert!(probe(&e, 3, 0, 15).is_none());
        e.remaining = &[O, T];
        e.pending = 1;
        assert!(plan(&e, &o, Event::default()).donation_plan.is_none());
        e.pending = 0;
        e.virtual_rise = 2;
        assert!(plan(&e, &o, Event::default()).donation_plan.is_none());
        assert_eq!(consecutive(&[I, T], None, 3), 1);
        assert_eq!(consecutive(&[T, I, T], Some(T), 3), 3);
    }

    #[test]
    fn vertical_feeder_can_reveal_a_second_visible_double() {
        // Three exposed levels from slots::tests::stack, minus an I at x=6.
        let board = Board([55, 51, 119, 31, 15, 95, 3, 61, 60, 125]);
        let e = Edge {
            after: &board,
            remaining: &[I, T, T],
            ..edge()
        };
        let setup = probe(&e, 3, 0, 15).unwrap();
        assert_eq!((setup.feeder, setup.lines, setup.spins), ('I', 4, 2));
        assert_eq!(probe(&e, 1, 0, 15).unwrap().lines, 2);
        assert!(probe(&e, 2, 4, 15).is_none());
    }

    #[test]
    fn conversion_ties_value_to_the_post_clear_board_only() {
        let o = Options {
            enabled: true,
            finisher: 4,
            ..Default::default()
        };
        let mut e = edge();
        e.before = &Board([1, 0, 5, 3, 3, 3, 3, 3, 3, 3]);
        e.after = &Board([0, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
        e.before_streak = 2;
        e.streak = 3;
        e.spin = Spin::Full;
        e.piece = T;
        e.lines = 2;
        e.cells = &[(0, 1), (1, 1), (2, 1), (1, 0)];
        let a = Event {
            sent: 5,
            raw: 5,
            ..Default::default()
        };
        let old = plan(&e, &Options { finisher: 0, ..o }, a);
        let new = plan(&e, &o, a);
        let f = new.ren_finish.unwrap();
        assert_eq!(f.kind, "bridge");
        assert!(f.units > 0);
        assert_eq!(
            (new.gain, new.terrain),
            (old.gain, old.terrain + 4 * f.units)
        );
        let mut p = Policy::new(Rules::Jstris);
        p.tactics.combo = Mode::Off;
        assert!(
            Plan::default()
                .advance(&o, p.rules, p.tactics, p.four_wide, &e, a)
                .ren_finish
                .is_none()
        );
        e.pc = true;
        assert!(
            plan(
                &e,
                &o,
                Event {
                    pc_exclusive: true,
                    ..a
                }
            )
            .ren_finish
            .is_none()
        );
        assert!(Options { donation: 101, ..o }.validate().is_err());
        assert!(Options { finisher: -1, ..o }.validate().is_err());
        let plain = Options::default();
        assert!(
            serde_json::to_value(plain)
                .unwrap()
                .get("finisher")
                .is_none()
        );
        assert_eq!(plain.expanded()["donation"], 0);
    }
}
