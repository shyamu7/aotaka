use super::*;
use Piece::*;
#[test]
fn five_historical_topouts() {
    let cases = [
        // duel-fast/128526-0
        (
            Board([
                131039, 65528, 262143, 262079, 131071, 131071, 262143, 63743, 1895, 131071,
            ]),
            [O, T, S, L, J, I],
            Some(Z),
            Chain {
                streak: 1,
                b2b: true,
            },
            1,
            true,
        ),
        // check-fast/130023-0
        (
            Board([
                131071, 130951, 4095, 65528, 131071, 63487, 131071, 131071, 129151, 131071,
            ]),
            [Z, T, J, S, J, Z],
            Some(I),
            Chain {
                streak: 1,
                b2b: false,
            },
            4,
            true,
        ),
        // check-fast/130023-1
        (
            Board([
                8134652, 8388607, 8388483, 15728639, 13106815, 4980735, 2097151, 2097151, 2097151,
                516607,
            ]),
            [S, I, T, S, J, I],
            Some(L),
            Chain {
                streak: 0,
                b2b: true,
            },
            1,
            false,
        ),
        // check-fast/130025-1
        (
            Board([255, 511, 511, 511, 1023, 511, 1023, 1023, 511, 0]),
            [J, I, O, T, S, L],
            Some(Z),
            Chain {
                streak: 0,
                b2b: false,
            },
            10,
            true,
        ),
        // check-fast/130029-0
        (
            Board([8191, 8191, 16383, 8191, 8191, 16368, 8191, 2047, 511, 1551]),
            [O, Z, T, I, J, T],
            Some(L),
            Chain {
                streak: 0,
                b2b: true,
            },
            8,
            true,
        ),
    ];
    for (board, queue, held, chain, due, possible) in cases {
        let plan = suggest(&board, &queue, held, chain, due, Config::default()).unwrap();
        let piece = if plan.action.starts_with('S') {
            held.unwrap()
        } else {
            queue[0]
        };
        let mv = moves::replay(&board, piece, &plan.action[1..]).unwrap();
        for hole in 0..10 {
            let mut after = board;
            let clear = after.judge(&mv).unwrap() > 0;
            let overflow = !clear && after.rise(due as u8, hole);
            assert_eq!(
                !overflow && moves::can_spawn(&after, queue[1]),
                possible,
                "{board:?} {}",
                plan.action
            );
        }
    }
}
