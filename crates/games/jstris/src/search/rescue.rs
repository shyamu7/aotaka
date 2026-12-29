//! Short emergency lookahead. A move may depend on a hole only AFTER it rose.
use super::*;
use live::{Planner, View};

// Enumerate all ten holes for a single packet. For several packets use ten
// stratified samples: each packet sees every column once, in different orders.
fn rise(mut board: Board, packets: &[u8], left: u32, sample: usize) -> Option<Board> {
    if left > 20 {
        return None;
    }
    let mut skip = packets.iter().map(|&n| n as u32).sum::<u32>() - left;
    for (i, &n) in packets.iter().enumerate() {
        let cancel = skip.min(n as u32);
        skip -= cancel;
        let lines = n - cancel as u8;
        if lines == 0 {
            continue;
        }
        let hole = (sample * [1, 3, 7, 9][i % 4] + i * 7) % 10;
        if board.rise(lines, hole) {
            return None;
        }
    }
    Some(board)
}

fn robust(mut values: [i32; 10]) -> i32 {
    values.sort_unstable();
    let mean = values.iter().sum::<i32>() / 10;
    (3 * mean + values[0]) / 4
}

// The second piece can use hold, including an empty reserve. If this move
// triggers the rise, choose it before averaging unknown boards.
fn follow(s: State, me: &View, w: &Weights) -> i32 {
    let current = me.queue[s.cursor];
    if !moves::can_spawn(&s.board, current) {
        return TOP_OUT;
    }
    let mut best = TOP_OUT;
    for swap in [false, true] {
        let mut after = s;
        after.cursor += 1;
        let p = if swap {
            after.held.replace(current).unwrap_or_else(|| {
                after.cursor += 1;
                me.queue[s.cursor + 1]
            })
        } else {
            current
        };
        if swap && p == current {
            continue;
        }
        let next = me.queue[after.cursor];
        let t = after.held == Some(Piece::T) || me.queue[after.cursor..].contains(&Piece::T);
        moves::for_each_lock(&s.board, p, |cells, spin| {
            let (child, gain, _) = transition(after, p, &cells, spin, w);
            if blocked_after_rise(&child, s.pending, Some(next)) {
                return;
            }
            let terrain = if child.chain.streak == 0 && s.pending > 0 {
                robust(std::array::from_fn(|j| {
                    rise(child.board, &me.packets, s.pending, j)
                        .map_or(TOP_OUT, |board| evaluate(&State { board, ..child }, t, w))
                }))
            } else {
                evaluate(&child, t, w)
            };
            best = best.max(gain + terrain);
        });
    }
    best
}

fn score(root: &Node, me: &View, w: &Weights) -> i32 {
    let s = root.state;
    let reply = if s.chain.streak > 0 {
        follow(s, me, w)
    } else {
        robust(std::array::from_fn(|j| {
            rise(s.board, &me.packets, me.due(), j)
                .map_or(TOP_OUT, |board| follow(State { board, ..s }, me, w))
        }))
    };
    root.reward + reply
}

pub(super) fn pick(plan: &Planner, me: &View, original: &str, w: &Weights) -> Option<String> {
    let mut roots = plan.roots.iter().collect::<Vec<_>>();
    let baseline = roots.iter().find(|r| r.1 == original)?;
    // Preserve a planned clear or REN. Only veto a quiet move when the
    // resulting centre would enter the final three rows before spawn.
    let state = baseline.0.state;
    if state.chain.streak > 0 || heights(&state.board)[3..7].iter().max()? + (me.due() as i32) < 17
    {
        return None;
    }
    // The short evaluator may otherwise discard a viable long setup. Probe
    // the post-rise queue with a small beam; this is a survival witness,
    // not proof that a failed probe is unavoidable. The first move is fixed.
    let stable = (0..10).all(|j| {
        let Some(board) = rise(state.board, &me.packets, me.due(), j) else {
            return false;
        };
        search(
            &board,
            &me.queue[state.cursor..],
            state.held,
            state.chain,
            0,
            Config {
                width: 6,
                depth: 4,
                weights: *w,
            },
            Extra::default(),
        )
        .is_some_and(|d| d.depth == 4)
    });
    if stable {
        return Some(original.to_owned());
    }
    let mut best = (&baseline.1, score(&baseline.0, me, w));
    // Retain the deeper search unless the short defensive plan wins clearly.
    best.1 += 500;
    // Reserve room for clears even if the heuristic favours building.
    roots.sort_by_key(|r| r.0.rank());
    for clear in [true, false] {
        for (node, path) in roots
            .iter()
            .filter(|r| (r.0.state.chain.streak > 0) == clear && r.1 != original)
            .take(4)
        {
            if plan.expired() {
                return None;
            }
            let value = score(node, me, w);
            if value > best.1 {
                best = (path, value);
            }
        }
    }
    Some(best.0.clone())
}

#[test]
fn fifo_partial_cancel_and_packet_coverage() {
    let mut seen = [false; 10];
    for j in 0..10 {
        let b = rise(Board::default(), &[5, 3], 5, j).unwrap();
        let hole = (0..10).find(|&x| !b.occupied(x, 0)).unwrap();
        seen[hole] = true;
        assert_eq!(heights(&b).iter().max(), Some(&5));
        for x in 0..10 {
            assert_eq!(b.occupied(x, 4), x != j);
            assert_eq!(b.occupied(x, 1), x != hole);
        }
    }
    assert!(seen.into_iter().all(|v| v));
    assert!(rise(Board([1 << 39; 10]), &[2], 2, 0).is_none());
}
