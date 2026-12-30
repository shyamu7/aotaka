//! Local S1 reference. Attack order follows ShakTrisLib d8093fa:
//! src/engine/modes/TetrioS1.hpp, with Nana's T-only spin labels and
//! zero-turn garbage delay. Counters here store the first clear as Some(0).
//! This is a local model, not a claim of server parity. Input frames order
//! locks; no time ramp, opener credit, crossed garbage or Surge applies.

use crate::{Lock, Outcome, Packet, Piece, Player, Season, Spin};

pub(crate) const PERFECT_CLEAR: u64 = 10;
pub(crate) const GRAVITY: u16 = 20;

pub(crate) fn normalize(mut lock: Lock) -> Lock {
    lock.rotation = lock.rotation.filter(|r| r.piece == Piece::T);
    if let Some(rotation) = &mut lock.rotation {
        // A T must pass the corner/kick check. Immobility alone is not enough.
        rotation.immobile = false;
    }
    lock
}

pub(crate) fn bonus(index: u32) -> u64 {
    if index == 0 {
        return 0;
    }
    let log = (0.8 * index as f32).ln_1p();
    let extra = if index == 1 {
        0.0
    } else {
        (1.0 + log.fract()) / 3.0
    };
    (1.0 + log + extra) as u64
}

fn next(counter: Option<u32>) -> u32 {
    counter.map_or(0, |n| n + 1)
}

pub(crate) fn lock(player: &mut Player, frame: u32, lock: Lock) -> Outcome {
    let mut out = Outcome {
        season: Season::S1,
        ..Outcome::default()
    };
    player.locks += 1;
    if lock.lines == 0 {
        player.combo = None;
        // A non-clear accepts the entire current meter in one same-hole rise.
        let rows = player.consume(u64::MAX, frame, |_| {});
        if rows != 0 {
            out.risen.push(Packet {
                frame,
                index: 0,
                lines: rows,
            });
        }
    } else {
        let spin = normalize(lock).spin();
        let hard = spin != Spin::None || lock.lines == 4;
        let chain = hard.then(|| next(player.b2b));
        let base = match spin {
            Spin::Full => [0, 2, 4, 6, 10],
            Spin::Mini => [0, 0, 1, 6, 10],
            Spin::None => [0, 0, 1, 2, 4],
        }[usize::from(lock.lines)];
        let combo = next(player.combo);
        let mut raw = (base + chain.map_or(0, bonus)) * (4 + u64::from(combo)) / 4;
        if combo >= 2 {
            raw = raw.max((1.25 * combo as f32).ln_1p() as u64);
        }
        if lock.perfect_clear {
            raw += PERFECT_CLEAR;
        }
        player.combo = Some(combo);
        player.b2b = chain;
        if raw > 0 {
            out.raw.push(raw);
            out.cancelled = player.consume(raw, frame, |_| {});
            if out.cancelled < raw {
                out.sent.push(raw - out.cancelled);
            }
        }
    }
    out.combo = player.combo;
    out.b2b = player.b2b;
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Duel, Rotation};

    fn clear(lines: u8) -> Lock {
        Lock {
            lines,
            ..Lock::default()
        }
    }

    fn spin(piece: Piece, t_spin: Spin) -> Lock {
        Lock {
            rotation: Some(Rotation {
                piece,
                t_spin,
                immobile: true,
            }),
            ..clear(2)
        }
    }

    #[test]
    fn only_corner_t_qualifies_and_plain_pc_breaks_the_chain() {
        let mut p = Player::default();
        assert_eq!(lock(&mut p, 1, spin(Piece::J, Spin::None)).raw, [1]);
        assert_eq!(p.b2b, None);
        assert_eq!(lock(&mut p, 2, spin(Piece::T, Spin::None)).b2b, None);
        assert_eq!(lock(&mut p, 3, spin(Piece::T, Spin::Mini)).b2b, Some(0));
        let zero = lock(&mut p, 4, clear(0));
        assert_eq!((zero.combo, zero.b2b), (None, Some(0)));
        let next = lock(&mut p, 5, spin(Piece::T, Spin::Full));
        assert_eq!(next.raw, [5]);
        let pc = lock(
            &mut p,
            6,
            Lock {
                perfect_clear: true,
                ..clear(2)
            },
        );
        assert_eq!(pc.raw, [11]);
        assert_eq!((pc.combo, pc.b2b), (Some(1), None));
    }

    #[test]
    fn chain_bonus_and_combo_round_in_order_even_after_s2_ramp() {
        let mut p = Player::default();
        let attacks: Vec<_> = (0..5)
            .map(|i| lock(&mut p, 19000 + i, clear(4)).raw[0])
            .collect();
        // b2b bonuses 0,1,2,2,2 before the REN multiplier.
        assert_eq!(attacks, [4, 6, 9, 10, 12]);
        let single = lock(&mut p, 20000, clear(1));
        assert_eq!(single.raw, [1]);
        assert_eq!((single.charge(), single.released), (0, 0));
    }

    #[test]
    fn simultaneous_send_and_old_meter_are_separate() {
        let mut d = Duel::for_season(Season::S1);
        d.step(1, [Some(clear(4)), Some(clear(2))]).unwrap();
        assert_eq!(d.pending(), [1, 4]);
        let second = d.step(2, [Some(clear(1)), Some(clear(2))]).unwrap();
        let out = second[1].as_ref().unwrap();
        assert_eq!((out.cancelled, out.extra_cancelled), (1, 0));
        assert_eq!(d.pending(), [1, 3]);
        for frame in 3..6 {
            d.step(frame, [Some(clear(4)), None]).unwrap();
        }
        let pending = d.pending()[1];
        assert!(pending > 8);
        let raised = d.step(6, [None, Some(clear(0))]).unwrap();
        assert_eq!(
            raised[1].as_ref().unwrap().risen,
            [Packet {
                frame: 6,
                index: 0,
                lines: pending
            }]
        );
        assert_eq!(d.pending(), [0, 0]);
        let mut field = crate::movement::Field::default();
        crate::planner::rise(&mut field, &raised[1].as_ref().unwrap().risen, |_| 3).unwrap();
        assert_eq!(field.board.0[3], 0);
        assert_eq!(field.board.0[4].count_ones() as u64, pending);
    }
}
