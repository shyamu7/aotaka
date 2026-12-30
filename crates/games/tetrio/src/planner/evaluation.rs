//! S2-specific weights shared by leaf scoring and median garbage projection.
use super::{Outcome, Policy, Position, Turn};
use aotaka_engine::features::{Surface, heights};

impl Turn {
    pub(super) fn gain(&self, start: u32) -> i64 {
        let sent = self.outcome.sent.iter().sum::<u64>() as i64;
        let risen = self.outcome.risen.iter().map(|p| p.lines).sum::<u64>() as i64;
        let elapsed = i64::from(self.frame - start);
        100 * sent + 125 * self.outcome.cancelled as i64 - 145 * risen - 2 * elapsed
    }
}

pub(super) fn terrain_cost(surface: Surface) -> i64 {
    i64::from(38 * surface.holes + 4 * surface.roughness + 6 * surface.peak)
}

pub(super) fn evaluate(p: &Position, out: &Outcome, policy: Policy) -> i64 {
    let surface = Surface::measure(&p.field.board, &heights(&p.field.board), None);
    let top = i64::from(surface.peak);
    let pending = p.duel.pending()[0].min(40) as i64;
    let danger = (top + pending - 13).max(0);
    let board = -terrain_cost(surface) - 10 * danger * danger;
    if policy == Policy::Immediate {
        return board;
    }
    // A stored line cannot cancel now. Count a discounted reserve only once,
    // not a reward at each intermediate node. Devalue it near the ceiling.
    let chain = out.b2b.map_or(0, |n| 38 * (1 + i64::from(n.min(3))));
    // In S1 only future difficult clears benefit from the chain. There is
    // no accumulated Surge to cash out on a single.
    let reserve = match out.season {
        crate::Season::S1 => out.b2b.map_or(0, |n| 38 * crate::s1::bonus(n + 1) as i64),
        crate::Season::S2 => chain + 85 * i64::from(out.charge()),
    };
    let safety = (100 - 9 * pending - 12 * danger).clamp(0, 100);
    board + reserve * safety / 100
}
