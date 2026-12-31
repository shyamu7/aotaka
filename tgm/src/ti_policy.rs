//! Optional SHIRASE racing heuristic. Only the judge decides when a row rises.
use crate::{Event, Mode, Phase, Position};

impl Position {
    /// Root eligibility for Sprint. Keep the usual priorities for recovery and BIG.
    pub fn sprint_window(&self) -> bool {
        self.mode == Mode::Shirase
            && self.phase == Phase::Playing
            && self
                .board
                .0
                .iter()
                .all(|&col| col < 1 << 8 && col & (col + 1) == 0)
    }
}

/// Replace the flat rise penalty. Scores are provisional, in search reward units.
/// A straight shaft is a geometric opportunity, not proof of a reachable I.
pub(crate) fn rise_adjustment(before: &Position, after: &Position, event: &Event) -> i32 {
    if before.mode != Mode::Shirase || !event.raised || event.expired {
        return 0;
    }
    let columns = &after.board.0;
    // Protect the spawn area before giving credit for a clean bottom.
    if after.phase != Phase::Playing || columns.iter().any(|&col| col >> 12 != 0) {
        return -140;
    }

    // Exactly one bottom gap, open all the way up. Count consecutive full
    // rows around it, capped at the four rows one vertical I could clear.
    let mut open = false;
    let mut depth = 4;
    for &col in columns {
        if col & 1 != 0 {
            depth = depth.min(col.trailing_ones());
        } else if open || col != 0 {
            return -70;
        } else {
            open = true;
        }
    }
    match (open, depth) {
        (true, 4) => 24,
        (true, 2..=3) => 0,
        _ => -70,
    }
}

/// Three empty cells below both shoulders make a one-wide shaft.
/// This is a surface risk indicator, not a claim about legal kicks.
pub(crate) fn multiple_shafts(board: &crate::Board) -> bool {
    let h = board.0.map(|c| 64 - c.leading_zeros());
    let mut seen = false;
    for (x, &height) in h.iter().enumerate() {
        if (x == 0 || h[x - 1] >= height + 3) && (x == 9 || h[x + 1] >= height + 3) {
            if seen {
                return true;
            }
            seen = true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Action, Controls, Drop, Entry, Input, Motion, Path, Piece, Style};

    fn setup(rows: u32) -> Position {
        let mut state = Position::new(Mode::Shirase, Style::Ars, 550);
        state.rise = 19;
        state.board.0[..9].fill((1 << rows) - 1);
        state
    }

    fn lock_o(state: &Position) -> (Position, Event) {
        let action = Action {
            hold: false,
            path: Path {
                entry: Entry {
                    x: 0,
                    irs: 0,
                    late: 0,
                },
                inputs: vec![Input {
                    x: 0,
                    turn: 0,
                    drop: if state.style == Style::Ars {
                        Drop::Down
                    } else {
                        Drop::Up
                    },
                }],
            },
        };
        state.play(&[Piece::O.into()], &action).unwrap()
    }

    #[test]
    fn two_shafts_require_three_cells_below_each_shoulder() {
        for style in [Style::Ars, Style::Srs] {
            let mut state = setup(2);
            state.style = style;
            state.board.0[0] = 0;
            assert!(!multiple_shafts(&state.board));
            let (after, event) = lock_o(&state);
            assert!(event.raised);
            assert!(multiple_shafts(&after.board));
            state.board.0[0] = 3;
            assert!(!multiple_shafts(&lock_o(&state).0.board));
            state.board.0[2] = 0;
            assert!(multiple_shafts(&lock_o(&state).0.board));
            state.board.0[3] = 0;
            assert!(!multiple_shafts(&lock_o(&state).0.board));
        }
    }

    fn score(state: &Position) -> i32 {
        let (next, event) = lock_o(state);
        assert!(event.raised);
        rise_adjustment(state, &next, &event)
    }

    #[test]
    fn credits_only_a_complete_open_well() {
        assert!(score(&setup(3)) > 0);
        assert_eq!(score(&setup(2)), 0);
        let mut dirty = setup(3);
        dirty.board.0[0] = 0;
        assert!(score(&dirty) < 0);
        let mut capped = setup(3);
        capped.board.0[9] = 1 << 4;
        assert!(score(&capped) < 0);
    }

    #[test]
    fn danger_and_clipped_top_out_override_a_clean_well() {
        let mut high = setup(3);
        high.board.0[0] |= 1 << 11;
        assert!(score(&high) < score(&setup(2)));
        let mut overflow = setup(3);
        overflow.board.0[0] |= 1 << 20;
        let (next, event) = lock_o(&overflow);
        assert!(event.raised);
        assert_eq!(next.phase, Phase::TopOut);
        assert!(rise_adjustment(&overflow, &next, &event) < 0);
    }

    #[test]
    fn ignores_non_rises_and_other_modes() {
        let mut state = setup(3);
        state.rise = 18;
        let (next, event) = lock_o(&state);
        assert!(!event.raised);
        assert_eq!(rise_adjustment(&state, &next, &event), 0);
        state.rise = 19;
        let (next, event) = lock_o(&state);
        state.mode = Mode::TiMaster;
        assert_eq!(rise_adjustment(&state, &next, &event), 0);
    }

    fn raised_well(style: Style, column: usize, height: u32) -> Position {
        let mut before = setup(3);
        before.style = style;
        before.controls = Some(Controls::default());
        before.board.0[column] = (1 << height) - 1;
        let (after, event) = lock_o(&before);
        assert!(event.raised);
        assert_eq!(event.lines, 0);
        assert_eq!(after.board.0[9], 0);
        assert!(after.board.0[..9].iter().all(|col| col & 15 == 15));
        assert!(rise_adjustment(&before, &after, &event) > 0);
        after
    }

    // Replay every retained landing. No hit only describes this bounded enumerator.
    fn well_actions(state: &Position) -> Vec<Action> {
        let block = Piece::I.into();
        let routes = Motion::new(&state.board, block, state.physics()).landings();
        assert!(!routes.is_empty());
        let mut hits = Vec::new();
        for (lock, path) in routes {
            let action = Action { hold: false, path };
            let (_, event) = state.play(&[block], &action).unwrap();
            assert_eq!(event.lock, lock);
            let in_well = event.lock.cells == [(9, 0), (9, 1), (9, 2), (9, 3)];
            assert_eq!(in_well, event.lines == 4);
            if in_well {
                hits.push(action);
            }
        }
        hits
    }

    #[test]
    fn raised_well_landings_depend_on_the_adjacent_stack() {
        // Heights before the rise. Both styles clear the flat well.
        for (style, last_hit) in [(Style::Ars, 5), (Style::Srs, 4)] {
            assert!(!well_actions(&raised_well(style, 8, 3)).is_empty());
            assert!(!well_actions(&raised_well(style, 8, last_hit)).is_empty());
            assert!(well_actions(&raised_well(style, 8, last_hit + 1)).is_empty());
        }
    }

    #[test]
    fn raised_well_behind_a_ridge_loses_irs_at_one_entry_frame() {
        for style in [Style::Ars, Style::Srs] {
            let mut state = raised_well(style, 7, 7);
            assert_eq!(state.entry, 6);
            let hits = well_actions(&state);
            assert!(!hits.is_empty());
            state.controls.as_mut().unwrap().lead = 4;
            assert!(!well_actions(&state).is_empty());
            state.controls.as_mut().unwrap().lead = 5;
            for action in hits {
                assert_ne!(action.path.entry.irs, 0);
                assert!(state.play(&[Piece::I.into()], &action).is_err());
            }
            assert!(well_actions(&state).is_empty());
        }
    }
}
