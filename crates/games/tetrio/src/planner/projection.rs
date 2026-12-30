//! Unknown holes are forecasts. Use only packet identity and already revealed
//! cells. Each candidate sees the same scenarios regardless of worker count.
use super::{Field, Packet, Search, rise};
use aotaka_core::supply::Stream;
use aotaka_engine::features::{Surface, heights};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Projection {
    /// Historical estimate retained for identical baseline decisions.
    #[default]
    Frame,
    /// A deterministic public sample per packet, independent of live RNG.
    Sample,
    /// Continue with a lower-median board over ten common shifts of the sample.
    Median,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RevealedHole {
    pub(super) frame: u32,
    pub(super) index: u8,
    pub(super) column: usize,
}

impl RevealedHole {
    pub(crate) fn after_rise(
        field: Field,
        last: Option<&Packet>,
        next: Option<&Packet>,
    ) -> Option<Self> {
        let last = last?;
        let next = next?;
        if (last.frame, last.index) != (next.frame, next.index) {
            return None;
        }
        // FIFO: the last inserted row is at y=0. Its hole is visible now.
        let column = field.board.0.iter().position(|c| c & 1 == 0)?;
        Some(Self {
            frame: last.frame,
            index: last.index,
            column,
        })
    }
}

fn estimate(packet: &Packet, cfg: Search, revealed: Option<RevealedHole>, shift: usize) -> usize {
    if cfg
        .revealed_first
        .unwrap_or(cfg.projection != Projection::Frame)
        && let Some(h) = revealed
        && (h.frame, h.index) == (packet.frame, packet.index)
    {
        return h.column;
    }
    if cfg.projection == Projection::Frame {
        return (packet
            .frame
            .wrapping_add(cfg.scenario)
            .wrapping_add(3 * u32::from(packet.index))
            % 10) as usize;
    }
    let key = (u64::from(packet.frame) << 8) | u64::from(packet.index);
    let public_seed =
        0x9498_763a_2dc6_0135 ^ u64::from(cfg.scenario).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    (Stream(key ^ public_seed).below(10) + shift) % 10
}

pub(super) fn project(
    base: Field,
    packets: &[Packet],
    cfg: Search,
    revealed: Option<RevealedHole>,
) -> Option<Field> {
    if packets.is_empty() {
        return Some(base);
    }
    let board = |shift| {
        let mut field = base;
        rise(&mut field, packets, |p| estimate(p, cfg, revealed, shift))?;
        Some(field)
    };
    if cfg.projection != Projection::Median {
        return board(0);
    }
    // All holes have the same overflow outcome. Evaluate each shifted
    // layout before lookahead, so the beam cannot cherry-pick an open well.
    let mut samples = [(0, base); 10];
    for (shift, item) in samples.iter_mut().enumerate() {
        let field = board(shift)?;
        let surface = Surface::measure(&field.board, &heights(&field.board), None);
        *item = (super::evaluation::terrain_cost(surface), field);
    }
    samples.sort_by_key(|(cost, _)| *cost);
    Some(samples[5].1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_hole_precedence_is_independent_of_the_frame_formula() {
        let mut cfg = Search {
            revealed_first: Some(true),
            ..Default::default()
        };
        let packet = Packet {
            frame: 21,
            index: 2,
            lines: 2,
        };
        let hole = Some(RevealedHole {
            frame: 21,
            index: 2,
            column: 3,
        });
        assert_eq!(estimate(&packet, cfg, hole, 0), 3);
        assert_eq!(estimate(&packet, cfg, None, 0), 7);
        cfg.revealed_first = Some(false);
        assert_eq!(estimate(&packet, cfg, hole, 0), 7);
    }

    #[test]
    fn sampling_avoids_clock_aliasing_without_changing_a_split_packet() {
        let mut cfg = Search::default();
        for period in [12, 30, 60, 120] {
            let mut visits = [0; 10];
            for n in 0..2000 {
                let p = Packet {
                    frame: n * period,
                    index: 0,
                    lines: 3,
                };
                cfg.projection = Projection::Frame;
                assert_eq!(estimate(&p, cfg, None, 0), (p.frame % 10) as usize);
                cfg.projection = Projection::Sample;
                let x = estimate(&p, cfg, None, 0);
                visits[x] += 1;
                assert_eq!(x, estimate(&Packet { lines: 1, ..p }, cfg, None, 0));
            }
            assert!(
                visits.iter().all(|&n| n > 120 && n < 280),
                "{period} {visits:?}"
            );
        }
    }
    #[test]
    fn already_visible_split_holes_override_all_new_scenarios() {
        let p = Packet {
            frame: 60,
            index: 1,
            lines: 2,
        };
        let mut field = Field::default();
        rise(&mut field, &[p], |_| 7).unwrap();
        let q = Packet { lines: 1, ..p };
        let known = RevealedHole::after_rise(field, Some(&p), Some(&q));
        assert!(known.is_some());
        assert!(
            RevealedHole::after_rise(field, Some(&p), Some(&Packet { index: 2, ..q })).is_none()
        );
        for projection in [Projection::Sample, Projection::Median] {
            for scenario in 0..10 {
                let cfg = Search {
                    projection,
                    scenario,
                    ..Default::default()
                };
                let next = project(field, &[q], cfg, known).unwrap();
                assert_eq!(next.board.0[7], 0);
                assert_eq!(next.board.0[0], 7);
            }
        }
    }
}
