use super::Chain;
use crate::Spin;
use aotaka_core::attack::ClearTable;

/// The same preset is used by search, replay and the match referee.
pub(super) const JSTRIS: AttackRules = AttackRules {
    clears: ClearTable {
        normal: [0, 0, 1, 2, 4],
        mini: [0, 0, 1, 2, 4],
        full: [0, 2, 4, 6, 8],
    },
    b2b: 1,
    combo: &[0, 0, 1, 1, 1, 2, 2, 3, 3, 4, 4, 4, 5],
    perfect_clear: 10,
};

pub(super) struct AttackRules {
    clears: ClearTable,
    b2b: u8,
    /// Indexed by prior consecutive clears. The final entry repeats.
    combo: &'static [u8],
    pub(super) perfect_clear: u8,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Attack {
    pub base: u8,
    pub chain: u8,
    pub combo: u8,
    pub pc: bool,
    total: u8,
}

impl Attack {
    pub fn total(&self) -> u8 {
        self.total
    }
}

impl AttackRules {
    pub(super) fn score(&self, state: &mut Chain, lines: u8, spin: Spin, empty: bool) -> Attack {
        if lines == 0 {
            state.streak = 0;
            return Attack::default();
        }
        let base = self.clears.base(spin, lines);
        let difficult = lines == 4 || spin != Spin::None;
        let chain = if difficult && state.b2b { self.b2b } else { 0 };
        let combo = self.combo[(state.streak as usize).min(self.combo.len() - 1)];
        state.streak = state.streak.saturating_add(1);
        state.b2b = difficult;
        Attack {
            base,
            chain,
            combo,
            pc: empty,
            // PC replaces the sum, but keep the components for diagnostics.
            total: if empty {
                self.perfect_clear
            } else {
                base + chain + combo
            },
        }
    }
}
