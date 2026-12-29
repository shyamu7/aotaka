use crate::{Board, Piece, moves, rules::Chain};

/// No access to random streams, unrevealed pieces or future garbage holes.
pub(crate) fn choose(
    board: &Board,
    queue: [Piece; 6],
    held: Option<Piece>,
    chain: Chain,
) -> Option<String> {
    let mut best = None;
    for (key, piece) in [('P', queue[0]), ('S', held.unwrap_or(queue[1]))] {
        if key == 'S' && piece == queue[0] {
            continue;
        }
        for mv in moves::generate(board, piece) {
            let mut after = *board;
            let lines = after.lock(&mv);
            let mut next = chain;
            let attack = next
                .score(lines, mv.spin, after == Board::default())
                .total();
            let score = quality(&after) + 16 * i32::from(attack) + 3 * i32::from(next.b2b);
            let rank = (score, std::cmp::Reverse(mv.path.len()), key == 'P');
            if best.as_ref().is_none_or(|(prev, _)| rank > *prev) {
                best = Some((rank, format!("{key}{}", mv.path)));
            }
        }
    }
    best.map(|(_, action)| action)
}

fn quality(board: &Board) -> i32 {
    let heights = board.0.map(|v| 64 - v.leading_zeros() as i32);
    let max = *heights.iter().max().unwrap();
    let sum = heights.iter().sum::<i32>();
    let holes = sum - board.0.iter().map(|v| v.count_ones() as i32).sum::<i32>();
    let rough = heights.windows(2).map(|p| (p[0] - p[1]).abs()).sum::<i32>();
    -45 * holes - 4 * rough - sum - 3 * max - 12 * (max - 14).max(0)
}
