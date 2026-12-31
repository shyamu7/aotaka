use super::{Block, Goal, Phase, Position, danger};
use crate::Piece;

impl Goal {
    // Freeze the objective across the beam. Reconsider on the next real lock.
    pub(super) fn adaptive(s: &Position, visible: &[Block]) -> Self {
        if !s.sprint_window() {
            return Self::Shirase;
        }
        if s.level >= 1200 {
            return Self::Sprint;
        }
        let has_i = s.hold.iter().chain(visible).any(|b| b.piece == Piece::I);
        let open = s.board.0[9] == 0;
        if (500..1000).contains(&s.level) {
            return if open && has_i {
                Self::Quad
            } else {
                Self::SprintRace
            };
        }
        if s.level < 500 && open && has_i {
            return Self::Quad;
        }
        Self::MultiClear
    }

    pub(super) fn clear_reward(self, s: &Position, lines: u8) -> i32 {
        let normal = [0, 24, 54, 96, 196];
        let values = match self {
            Self::Quad | Self::MultiClear if s.phase != Phase::Playing || danger(s) => normal,
            Self::Quad => [0, -156, -116, -39, 606],
            Self::MultiClear => [0, -70, 115, 240, 380],
            _ => normal,
        };
        values[lines as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Mode, Policy, Style};

    #[test]
    fn switch_with_preview_hold_height_and_level() {
        let mut s = Position::new(Mode::Shirase, Style::Ars, 499);
        let pieces = [Piece::T.into(), Piece::I.into()];
        let pick = |s: &Position, v: &[Block]| Goal::select(s, Policy::Adaptive, v);
        assert_eq!(pick(&s, &pieces[..1]), Goal::MultiClear);
        assert_eq!(pick(&s, &pieces), Goal::Quad);
        s.level = 500;
        assert_eq!(pick(&s, &pieces[..1]), Goal::SprintRace);
        s.hold = Some(Piece::I.into());
        assert_eq!(pick(&s, &pieces[..1]), Goal::Quad);
        s.board.0[9] = 1;
        assert_eq!(pick(&s, &pieces), Goal::SprintRace);
        s.level = 1000;
        assert_eq!(pick(&s, &pieces), Goal::MultiClear);
        s.level = 1200;
        assert_eq!(pick(&s, &pieces), Goal::Sprint);
        s.board.0[4] = 511;
        assert_eq!(pick(&s, &pieces), Goal::Shirase);
        s.board.0[4] = 2;
        assert_eq!(pick(&s, &pieces), Goal::Shirase);
    }

    #[test]
    fn high_spawn_corridor_restores_single_clear_reward() {
        let mut s = Position::new(Mode::Shirase, Style::Srs, 800);
        for goal in [Goal::Quad, Goal::MultiClear] {
            s.board.0[4] = 0;
            assert!(goal.clear_reward(&s, 1) < 0);
            s.board.0[4] = (1 << 13) - 1;
            assert_eq!(goal.clear_reward(&s, 1), Goal::Shirase.clear_reward(&s, 1));
        }
    }
}
