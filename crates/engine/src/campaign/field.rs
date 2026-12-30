//! Surface reads are observations, never substitutes for a lock from the judge.
use crate::{
    Board, Piece,
    features::{Surface, heights, well_depth},
    strategy::Edge,
};
use serde::Serialize;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
pub(super) struct Field {
    pub well: Option<u8>,
    pub depth: u8,
    pub peak: u8,
    pub holes: u16,
    pub cover: u16,
    pub rough: u16,
    pub clean: u8,
    pub bends: u8,
    pub blocked: u8,
}

impl Field {
    pub fn read(b: &Board) -> Self {
        let h = heights(b);
        let (x, depth) = h
            .iter()
            .enumerate()
            .map(|(x, y)| (x, well_depth(b, x, *y as u32)))
            .max_by_key(|(_, n)| *n)
            .unwrap();
        let well = (depth > 0).then_some(x);
        let surface = Surface::measure(b, &h, well);
        let mut cover = 0;
        for &col in &b.0 {
            let above = col.checked_shr(col.trailing_ones()).unwrap_or(0);
            cover += above.count_ones() as u16;
        }
        let mut out = Field {
            well: well.map(|n| n as u8),
            depth: depth as u8,
            peak: surface.peak as u8,
            holes: surface.holes as u16,
            cover,
            rough: surface.roughness as u16,
            ..Default::default()
        };
        // Only count the contiguous one-hole base. An almost-full surface
        // is not itself proof of garbage provenance.
        let mut prev = None;
        for y in 0..surface.peak {
            let mut empty = b.0.iter().enumerate().filter(|(_, c)| *c & (1 << y) == 0);
            let Some((x, col)) = empty.next() else { break };
            if empty.next().is_some() {
                break;
            }
            out.bends += u8::from(prev.is_some_and(|p| p != x));
            if prev.is_none() || prev == Some(x) && out.bends == 0 {
                out.clean += 1
            }
            out.blocked += u8::from(*col >> y != 0);
            prev = Some(x);
        }
        out
    }

    pub fn formation(&self) -> &'static str {
        formation(self.well)
    }

    pub fn utility(&self, i: Option<u8>) -> i32 {
        let d = i32::from(self.depth);
        let ready = match i {
            Some(0 | 1) => d.min(4) * 2,
            Some(_) => d.min(4),
            None => -2 * (d - 2).max(0),
        };
        ready
            - (d - 5).max(0) * 2
            - i32::from(self.rough).min(20)
            - i32::from(self.holes).min(24) * 3
            - i32::from(self.cover).min(20)
            - i32::from(self.peak.saturating_sub(10)) * 2
    }

    pub fn buried(&self) -> i32 {
        i32::from(self.cover)
            + i32::from(self.holes) * 2
            + i32::from(self.blocked)
            + i32::from(self.bends)
    }
}

pub(super) fn wait(e: &Edge<'_>, p: Piece) -> Option<u8> {
    if e.held == Some(p) {
        Some(0)
    } else {
        e.remaining
            .iter()
            .position(|&x| x == p)
            .map(|i| (i + 1) as u8)
    }
}

/// A target can exist before the first complete row. Only the lowest
/// continuous walls count as prepared. An unsupported tower gives no credit.
pub(super) fn target(
    b: &Board,
    mode: super::Stacking,
    e: &Edge<'_>,
    i_wait: Option<u8>,
    prior: Option<u8>,
) -> (Option<u8>, i32) {
    use super::Stacking;
    if mode == Stacking::Off {
        return (None, 0);
    }
    let h = heights(b);
    let mut best = (None, 0);
    let mut tied = false;
    for x in [0usize, 9, 3, 6, 2, 7] {
        let distance = x.min(9 - x);
        if !matches!(
            (mode, distance),
            (Stacking::Auto, _)
                | (Stacking::Edge, 0)
                | (Stacking::SixThree, 3)
                | (Stacking::SevenTwo, 2)
        ) {
            continue;
        }
        let (mut built, mut low) = (0, i32::MAX);
        for (k, &column) in h.iter().enumerate() {
            if x == k {
                continue;
            }
            let wall = (b.0[k] >> h[x].min(63)).trailing_ones() as i32;
            built += wall.min(2);
            low = low.min(wall);
            if column < h[x] {
                built -= 3;
            }
        }
        if built < 6 || h[x] > 7 {
            continue;
        }
        let mut value = built / 6 + low.min(4);
        // Preserve a flat short wing for O (7-2) or a horizontal
        // three-column piece (6-3). Both wings are considered symmetrically.
        if distance == 0 {
            value += if matches!(i_wait, Some(0..=2)) { 2 } else { 0 };
        } else {
            let wing = if x < 5 { &h[..x] } else { &h[x + 1..] };
            let spread = wing.iter().max().unwrap() - wing.iter().min().unwrap();
            let fits = if distance == 2 {
                wait(e, Piece::O).is_some()
            } else {
                [Piece::J, Piece::L, Piece::T]
                    .iter()
                    .any(|&p| wait(e, p).is_some())
            };
            value += if spread == 0 && fits {
                2
            } else {
                -(spread - 1).clamp(0, 3)
            };
        }
        if i_wait.is_none() {
            value -= low.saturating_sub(1).max(0) * 2;
        }
        if prior == Some(x as u8) {
            value += 1;
        }
        if value > best.1 {
            best = (Some(x as u8), value);
            tied = false;
        } else if value == best.1 {
            tied = true;
        }
    }
    if tied { (None, best.1) } else { best }
}

pub(super) fn formation(x: Option<u8>) -> &'static str {
    match x {
        Some(0 | 9) => "9-0",
        Some(1 | 8) => "8-1",
        Some(2 | 7) => "7-2",
        Some(3 | 6) => "6-3",
        Some(_) => "5-4",
        None => "open",
    }
}
