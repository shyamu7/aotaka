//! Public-bag setup search. Store only target occupancies, never input strings.
//! A target is a hint. Each turn needs a new reachable route from the current
//! board and Hold through the end of this stage, including the final rotation.
use super::*;
use live::View;
use std::time::Instant;

mod patterns;
use patterns::*;

fn reflected(p: Piece) -> Piece {
    use Piece::*;
    match p {
        J => L,
        L => J,
        S => Z,
        Z => S,
        other => other,
    }
}

// A restart can reset the local lock counter. Only an explicit bag remainder
// after the preview, plus Hold occupancy, determines this phase.
fn phase(v: &View) -> Option<usize> {
    let unseen = v.bag.draws().count();
    (unseen != 0).then(|| (14 - unseen - v.queue.len() - usize::from(v.held.is_some())) % 7)
}

fn oriented(mut board: Board, mirror: bool) -> Board {
    if mirror {
        board.0.reverse();
    }
    board
}

fn contains(a: Board, b: Board) -> bool {
    a.0.into_iter().zip(b.0).all(|(mask, x)| mask & x == x)
}

// No clears until the finishing spin. Each disconnected component of the
// unfilled target must be tileable by whole pieces. A zero separator above
// each of the ten columns prevents a vertical step from wrapping.
fn divisible(goal: Board, board: Board) -> bool {
    let mut empty = 0u128;
    for (&a, &b) in goal.0.iter().zip(&board.0) {
        empty = (empty << 9) | u128::from(a ^ b);
    }
    while empty != 0 {
        let mut part = empty & empty.wrapping_neg();
        loop {
            let area = (part << 1) | (part >> 1) | (part << 9) | (part >> 9);
            let grown = part | (area & empty);
            if part == grown {
                break;
            }
            part = grown;
        }
        if !part.count_ones().is_multiple_of(4) {
            return false;
        }
        empty ^= part;
    }
    true
}

type Placement = (bool, Piece, [(u8, u8); 4], Spin);

struct Search<'a> {
    rotations: moves::Rotations,
    queue: &'a [Piece],
    deadline: Option<Instant>,
    budget: usize,
    nodes: usize,
    visited: HashSet<(Board, Option<Piece>, usize)>,
}

impl Search<'_> {
    fn prove(
        &mut self,
        goal: Board,
        finish: u8,
        board: Board,
        held: Option<Piece>,
        queue: &[Piece],
    ) -> Option<Placement> {
        if self.budget == 0
            || self.deadline.is_some_and(|d| Instant::now() >= d)
            || !self.visited.insert((board, held, queue.len()))
        {
            return None;
        }
        self.budget -= 1;
        let current = queue.first().copied();
        // If the very last piece is reserved, we can always release it:
        // the next spawn is above this low board. Do not guess its type.
        let swapped = held.or_else(|| queue.get(1).copied());
        for (swap, piece) in [(false, current), (true, swapped)] {
            let Some(p) = piece else { continue };
            if swap && Some(p) == current || (goal == board && p != Piece::T) {
                continue;
            }
            let mut answer = None;
            self.rotations.for_each_lock(&board, p, |cells, spin| {
                self.nodes += 1;
                if answer.is_some() {
                    return;
                }
                let mut after = board;
                let done = if goal == board {
                    spin == Spin::Full
                        && after.lock_cells(&cells) == finish
                        && (finish != 1
                            || after == AFTER_SINGLE
                            || after == oriented(AFTER_SINGLE, true))
                } else {
                    if !cells
                        .iter()
                        .all(|&(x, y)| goal.occupied(x as usize, y as usize))
                        || after.lock_cells(&cells) != 0
                        || !divisible(goal, after)
                    {
                        return;
                    }
                    (finish == 0 && after == goal)
                        || (current.is_some()
                            && self
                                .prove(
                                    goal,
                                    finish,
                                    after,
                                    if swap { current } else { held },
                                    &queue[1 + usize::from(swap && held.is_none())..],
                                )
                                .is_some())
                };
                if done {
                    answer = Some((swap, p, cells, spin));
                }
            });
            if answer.is_some() {
                return answer;
            }
        }
        None
    }

    fn series(
        &mut self,
        v: &View,
        base: Board,
        goals: &[Board],
        finish: u8,
        first: usize,
        placed: usize,
    ) -> Option<Decision> {
        for mirror in [false, true] {
            let base = oriented(base, mirror);
            if placed < first {
                if let Some(d) = self.target(v, base, 0, first - placed) {
                    return Some(d);
                }
            } else if contains(v.board, base) {
                for &goal in goals {
                    if let Some(d) =
                        self.target(v, oriented(goal, mirror), finish, first + 7 - placed)
                    {
                        return Some(d);
                    }
                }
            }
        }
        None
    }

    fn target(&mut self, v: &View, goal: Board, finish: u8, depth: usize) -> Option<Decision> {
        if !contains(goal, v.board) || !divisible(goal, v.board) {
            return None;
        }
        // Bag-dependent targets must not take a convenient later piece
        // across a boundary. A short visible double needs no bag assumption.
        let needed = phase(v).map_or(self.queue.len(), |phase| {
            depth.max(7 - phase) - usize::from(v.held.is_some())
        });
        let known = self.queue;
        let mut solve = |q: &[Piece]| {
            self.visited.clear();
            self.prove(goal, finish, v.board, v.held, q)
        };
        let (swap, piece, cells, spin) = if let Some(q) = known.get(..needed) {
            solve(q)?
        } else {
            // Empty Hold after a PC. The current piece is the carry, and
            // only five members of the next bag are visible. Certify the
            // SAME first move for both possible orders of the last two.
            if needed != 8 || v.held.is_some() || v.bag.draws().count() != 2 {
                return None;
            }
            let mut q = [Piece::T; 8];
            q[..6].copy_from_slice(&v.queue);
            for (dst, p) in q[6..].iter_mut().zip(v.bag.draws()) {
                *dst = p;
            }
            let first = solve(&q)?;
            q.swap(6, 7);
            if first != solve(&q)? {
                return None;
            }
            first
        };
        let m = self
            .rotations
            .generate(&v.board, piece)
            .into_iter()
            .find(|m| m.cells == cells && m.spin == spin)?;
        let swap = swap && v.queue[0] != piece;
        Some(Decision {
            action: format!("{}{}", if swap { 'S' } else { 'P' }, m.path),
            nodes: self.nodes,
            depth,
        })
    }
}

pub(super) fn choose(
    v: &View,
    style: live::Style,
    deadline: Option<Instant>,
) -> Option<(&'static str, Decision)> {
    choose_family(v, style, deadline, None)
}

// Filter before the proof, so a disabled template cannot consume the budget
// or hide the first admissible template. None preserves the original order.
pub(super) fn choose_family(
    v: &View,
    style: live::Style,
    deadline: Option<Instant>,
    family: Option<&str>,
) -> Option<(&'static str, Decision)> {
    let allows = |name: &str| family.is_none_or(|f| f == name);
    let td = style == live::Style::Tdpc;
    if !v.packets.is_empty() || !v.delayed.is_empty() || v.board.0.iter().any(|&col| col >= 256) {
        return None;
    }
    let count = v
        .board
        .0
        .iter()
        .map(|c| c.count_ones() as usize)
        .sum::<usize>();
    let mut known = [Piece::T; 7];
    known[..6].copy_from_slice(&v.queue);
    let queue = if let Some(last) = v.bag.forced() {
        known[6] = last;
        &known[..]
    } else {
        &v.queue[..]
    };
    let mut search = Search {
        rotations: style.rotations(),
        queue,
        deadline,
        budget: 1450,
        nodes: 0,
        visited: HashSet::new(),
    };
    let placed = count / 4;
    let Some(phase) = phase(v) else {
        // A frontend may omit the randomizer, even on a resync. A
        // six-lock double can still be proven with only public pieces.
        // The count measures filled target cells, not a guessed phase.
        if allows("fast")
            && count.is_multiple_of(4)
            && placed < 6
            && v.chain.streak < 3
            && (v.held == Some(Piece::T) || v.queue.contains(&Piece::T))
        {
            for goal in FAST {
                for mirror in [false, true] {
                    if let Some(d) = search.target(v, oriented(goal, mirror), 2, 6 - placed) {
                        return Some(("fast", d));
                    }
                }
            }
        }
        return None;
    };
    // The ideal TST leaves a ready double. Its T must really be accessible
    // now. A later T can also be used by ordinary search or the PC solver.
    if family.is_none()
        && (td && count == 26 || count == 22)
        && phase == 0
        && v.chain.b2b
        && (v.queue[0] == Piece::T || v.held.unwrap_or(v.queue[1]) == Piece::T)
    {
        let moves = moves::generate(&v.board, Piece::T);
        if let Some(m) = moves.iter().find(|m| {
            let mut b = v.board;
            m.spin == Spin::Full && b.lock(m) == 2
        }) {
            let tag = if v.queue[0] == Piece::T { 'P' } else { 'S' };
            return Some((
                "double",
                Decision {
                    action: format!("{tag}{}", m.path),
                    nodes: moves.len(),
                    depth: 1,
                },
            ));
        }
    }
    // A PC can end a whole bag, leave one carry for DPC (20 locks),
    // or use the first piece of the next bag for TPC (15 locks).
    // Only enter a finish when the final piece is actually available.
    if family.is_none() && count != 0 {
        let to_end = 7 - phase;
        let dd = if phase == 0 && count == 16 {
            1
        } else {
            to_end + 1
        };
        let exits = [
            // Four-line finish on lock ten, including the last three
            // observations with an intervening bag rollover or a skim.
            ((10 - phase) % 7, !td && (phase == 6 || phase < 3)),
            (to_end - 1, true),
            (to_end, true),
            // A skim on the way to a six-line PC can break B2B.
            // Re-prove the remaining moves even after that skim.
            (dd, !td && count <= 8 + phase * 4 || dd == 1),
        ];
        for (left, viable) in exits {
            if !viable || left == 0 || left > queue.len() + usize::from(v.held.is_some()) {
                continue;
            }
            let total = count + 4 * left;
            if !total.is_multiple_of(10)
                || total > 50 && !(total == 60 && v.chain.b2b && left == to_end)
            {
                continue;
            }
            let limits = pc::Limits {
                rotations: style.rotations(),
                deadline,
                ceiling: (total / 10) as u32,
                clear_from: if v.chain.streak >= 3 { 0 } else { usize::MAX },
            };
            // On a bag boundary, keep the next full bag intact when possible.
            // A later observation can expose a tempting extra piece. Using
            // it for this PC can leave the next opener with duplicate pieces.
            let mut finish =
                |q: &[Piece]| pc::finish(v.board, q, v.held, left, &mut search.nodes, limits);
            let needed = left - usize::from(v.held.is_some());
            if left == to_end
                && left > 1
                && needed < queue.len()
                && let Some(d) = finish(&queue[..needed])
            {
                return Some(("finish", d));
            }
            if let Some(d) = finish(queue) {
                return Some(("finish", d));
            }
        }
    }
    if count > 0 && v.chain.streak >= 3 {
        return None;
    }
    if allows("tpc") && count.is_multiple_of(4) && placed < 13 && phase == (placed + 1) % 7 {
        for &(base, goals, finish) in TPC {
            if let Some(d) = search.series(v, base, goals, finish, 6, placed) {
                return Some((if placed < 6 { "tpc" } else { "tpc_spin" }, d));
            }
        }
    }
    if allows("dpc") && count.is_multiple_of(4) && placed < 8 && (phase + 1) % 7 == placed % 7 {
        let carry = v.held.unwrap_or(v.queue[0]);
        // Eight locks and multiple exits make DPC the longest proof.
        // With empty Hold the two possible tails need separate proofs.
        search.budget = if placed == 0 && v.held.is_none() {
            5600
        } else {
            2800
        };
        for &(carries, goal) in DPC {
            for mirror in [false, true] {
                if placed == 0 && !carries.contains(&if mirror { reflected(carry) } else { carry })
                {
                    continue;
                }
                if let Some(d) = search.target(v, oriented(goal, mirror), 2, 8 - placed) {
                    return Some(("dpc", d));
                }
            }
        }
    }
    // Reconstruct the stage from the observed field. A garbage insertion
    // or an incompatible move must not leave an old plan running.
    if td && count.is_multiple_of(4) && placed < 14 && phase == placed % 7 {
        for (name, base, goals) in [
            ("honey_tuck", HONEY_TUCK, HONEY_TUCK_TRIPLES),
            ("honey", HONEY, &HONEY_TRIPLES[..]),
            ("stray", STRAY, &TRIPLES[..]),
        ] {
            if allows(name)
                && let Some(d) = search.series(v, base, goals, 3, 7, placed)
            {
                return Some((if placed < 7 { name } else { "triple" }, d));
            }
        }
    }
    if !td && count == phase * 4 {
        for (name, goal, finish, length) in FAST
            .into_iter()
            .map(|goal| ("fast", goal, 2, 6))
            .chain([
                ("tki", TKI, 2, 7),
                ("single", SINGLE, 1, 7),
                ("mko", MKO, 0, 6),
            ])
            .chain(LATE.into_iter().map(|goal| ("late", goal, 2, 7)))
            .chain([("pco", PCO, 0, 6), ("pco_i", PCO_I, 0, 7)])
        {
            if allows(name) && phase < length {
                for mirror in [false, true] {
                    if let Some(d) =
                        search.target(v, oriented(goal, mirror), finish, length - phase)
                    {
                        return Some((name, d));
                    }
                }
            }
        }
    }
    if family.is_none() && !td {
        // These shapes are fallback targets. Do not bet on a particular
        // unseen piece to finish DD6. A proven clear already won above.
        let (next, depth) = if v.chain.b2b && count == 4 && phase == 6 {
            (DOUBLES, 8)
        } else if v.chain.b2b && count == 8 + 4 * phase {
            (DOUBLES, 7 - phase)
        } else if count == 24 && phase == 6 || count == 28 && phase == 0 {
            (&[("mko_double", MKO_DOUBLE)][..], 8 - placed)
        } else {
            (&[][..], 0)
        };
        for &(name, goal) in next {
            for mirror in [false, true] {
                if name == "mko_double" && !contains(v.board, oriented(MKO, mirror)) {
                    continue;
                }
                if let Some(d) = search.target(v, oriented(goal, mirror), 2, depth) {
                    return Some((name, d));
                }
            }
        }
    }
    if family.is_none() && !td && v.chain.b2b && count == 18 + phase * 4 {
        for mirror in [false, true] {
            if contains(v.board, oriented(AFTER_SINGLE, mirror))
                && let Some(d) = search.target(v, oriented(SD_DOUBLE, mirror), 2, 7 - phase)
            {
                return Some(("sd", d));
            }
        }
    }
    None
}

#[cfg(all(test, not(feature = "attack")))]
mod tests;
