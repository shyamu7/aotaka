//! Four-wide planning keeps the identity of the well. A height pattern is
//! useful for allocating work, but only a legal clear in this well is proof.
use super::*;

#[derive(Clone, Copy, Default)]
pub(super) struct Channel {
    pub left: Option<u8>,
    pub clears: u8,
    pub builds: u8,
    pub progress: i32,
    pub floor: u16,
}

#[derive(Clone, Copy)]
struct Shape {
    depth: i32,
    floor: u16,
    progress: i32,
}

fn shape(board: &Board, x: usize) -> Shape {
    let h = heights(board);
    let inner = &h[x..x + 4];
    let low = *inner.iter().min().unwrap();
    let high = *inner.iter().max().unwrap();
    let walls = h[..x].iter().chain(&h[x + 4..]);
    let wall = *walls.clone().min().unwrap();
    let depth = if high - low <= 3 && wall > high {
        (wall - low).min(6)
    } else {
        0
    };
    let floor = (0..4).fold(0, |bits, i| {
        bits | ((((board.0[x + i] >> low) & 15) as u16) << (4 * i))
    });
    // Prefer extending the shortest wall before piling onto the highest one.
    let progress = walls.map(|&y| (y - low).clamp(0, 4)).sum::<i32>() + 4 * depth
        - (high - low - 3).max(0) * 4;
    Shape {
        depth,
        floor,
        progress,
    }
}

pub(super) fn safe(ctx: &Turn<'_>, after: &State) -> bool {
    let peak = heights(&after.board).into_iter().max().unwrap() as u32;
    after.pending.saturating_add(peak) < ctx.danger()
}

impl Channel {
    pub fn advance(
        self,
        ctx: &Turn<'_>,
        before: &State,
        after: &State,
        cells: &[(u8, u8); 4],
        lines: u32,
    ) -> Self {
        if !ctx.wide || !safe(ctx, after) {
            return Self::default();
        }
        let mut best = Self::default();
        let existing = aotaka_engine::policy::four_wide(&before.board, ctx.policy.four_wide);
        let prior = self
            .left
            .or(ctx.progress.wide)
            .or_else(|| existing.map(|w| w.start as u8));
        for left in 0..=6 {
            if prior.is_some_and(|x| x != left) {
                continue;
            }
            let side = left == 0 || left == 6;
            let allowed = ctx.policy.four_wide;
            if !(if side {
                allowed.allow_side
            } else {
                allowed.allow_center
            }) {
                continue;
            }
            let x = usize::from(left);
            let old = shape(&before.board, x);
            let new = shape(&after.board, x);
            let clears = if lines > 0 {
                if existing.is_none_or(|w| w.start != x)
                    || old.depth < 1
                    || !cells
                        .iter()
                        .all(|&(col, _)| (left..left + 4).contains(&col))
                {
                    continue;
                }
                self.clears + 1
            } else {
                if self.clears > 0
                    || new.progress <= old.progress
                    || cells
                        .iter()
                        .any(|&(col, _)| (left..left + 4).contains(&col))
                {
                    continue;
                }
                0
            };
            let progress = new.progress + 10 * i32::from(clears);
            if progress > best.progress {
                best = Self {
                    left: Some(left),
                    clears,
                    builds: self.builds + u8::from(clears == 0),
                    progress,
                    floor: new.floor,
                };
            }
        }
        best
    }
}
