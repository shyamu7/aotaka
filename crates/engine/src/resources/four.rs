//! Four-row PC candidates. Private draws exist only inside the enumerator.
//! At an information set we must choose ONE action before the next reveal.
//! Only a first action and aggregate estimates cross the game boundary.
use super::{Bag, Board, Hint, Piece};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
pub struct FourLine {
    #[serde(skip)]
    pub first: Hint,
    pub locks: usize,
    pub samples: usize,
    pub outcomes: usize,
    pub hits: usize,
    pub nodes: usize,
    pub reserve_mask: u8,
    pub dpc_hits: usize,
    pub dpc_permille: usize,
    pub next_pc_permille: usize,
    pub boundary_milli: u64,
    pub conditional: bool,
    pub selected: bool,
}

impl FourLine {
    // A bounded root prior in the host's native score units. A projection
    // never sets the forced-PC bit and never becomes a resumable PC tail.
    pub fn prior(&self) -> i32 {
        (240 * self.hits / self.samples + (self.dpc_permille + self.next_pc_permille) / 50) as i32
    }
}

pub(super) struct Options {
    pub samples: usize,
    pub dpc: bool,
    pub table: bool,
}

pub(super) fn target(b: &Board) -> Option<(usize, usize, pcf::BitBoard)> {
    let occupied =
        b.0.iter()
            .map(|col| col.count_ones() as usize)
            .sum::<usize>();
    let height = match occupied % 4 {
        0 => 4,
        2 => 3,
        _ => return None,
    };
    if b.0.iter().any(|x| *x >= 1 << height) {
        return None;
    }
    let mut field = pcf::BitBoard(0);
    for (x, c) in b.0.iter().enumerate() {
        for y in 0..height {
            field.0 |= ((c >> y) & 1) << (10 * y + x);
        }
    }
    if (0..height).any(|y| field.line_filled(y)) {
        return None;
    }
    let locks = (height * 10 - occupied) / 4;
    (locks >= 6).then_some((locks, height, field))
}

#[derive(Clone, Copy, Default)]
struct Score {
    hits: usize,
    dpc_hits: usize,
    dpc: usize,
    next: usize,
    boundary: u64,
    mask: u8,
}
impl Score {
    fn key(self) -> (usize, u64, usize, usize) {
        (self.hits, self.boundary, self.next, self.dpc)
    }
    fn add(&mut self, s: Self) {
        self.hits += s.hits;
        self.dpc_hits += s.dpc_hits;
        self.dpc += s.dpc;
        self.next += s.next;
        self.boundary += s.boundary;
        self.mask |= s.mask;
    }
}
struct Path {
    steps: Vec<(Hint, usize)>,
    queue: Vec<Piece>,
    score: Score,
}

// All paths here have the same action history, hence the same cursor.
// Split on public observations before maximizing over their possible moves.
// Duplicate tilings in a leaf never add mass to its draw.
fn backup(
    paths: &[&Path],
    ply: usize,
    window: usize,
    nodes: &mut usize,
    cancel: &AtomicBool,
) -> Score {
    if cancel.load(Ordering::Relaxed) {
        return Score::default();
    }
    *nodes += 1;
    let mut observations: Vec<(&[Piece], Vec<&Path>)> = vec![];
    for &path in paths {
        let cursor = path.steps[ply - 1].1;
        let prefix = &path.queue[..(cursor + window).min(path.queue.len())];
        if let Some((_, group)) = observations.iter_mut().find(|(k, _)| *k == prefix) {
            group.push(path)
        } else {
            observations.push((prefix, vec![path]));
        }
    }
    let mut total = Score::default();
    for (_, rows) in observations {
        if ply == rows[0].steps.len() {
            total.add(
                rows.iter()
                    .map(|p| p.score)
                    .max_by_key(|s| s.key())
                    .unwrap(),
            );
        } else {
            let best = actions(&rows, ply)
                .into_iter()
                .map(|(_, group)| backup(&group, ply + 1, window, nodes, cancel))
                .max_by_key(|s| s.key())
                .unwrap();
            total.add(best);
        }
    }
    total
}

fn actions<'a>(rows: &[&'a Path], ply: usize) -> Vec<(Hint, Vec<&'a Path>)> {
    let mut groups: Vec<(Hint, Vec<&Path>)> = vec![];
    for &path in rows {
        let first = path.steps[ply].0;
        if let Some((_, group)) = groups.iter_mut().find(|(k, _)| *k == first) {
            group.push(path);
        } else {
            groups.push((first, vec![path]));
        }
    }
    groups
}

// Every remaining-bag permutation has equal probability, even across
// a refill. Unrank stratified midpoints without allocating all completions.
fn supply(
    visible: &[Piece],
    after: Bag,
    need: usize,
    limit: usize,
) -> (usize, Vec<(Vec<Piece>, Bag)>) {
    let mut remaining = after.draws().count();
    let mut count = 1;
    for _ in visible.len()..need {
        count *= remaining;
        remaining = if remaining == 1 { 7 } else { remaining - 1 };
    }
    let samples = limit.min(count);
    let mut result = vec![];
    for i in 0..samples {
        let mut rank = ((2 * i + 1) * count) / (2 * samples);
        let mut stride = count;
        let mut bag = after;
        let mut q = visible.to_vec();
        while q.len() < need {
            stride /= bag.draws().count();
            let p = bag.draws().nth(rank / stride).unwrap();
            rank %= stride;
            q.push(p);
            bag.reveal(p);
        }
        result.push((q, bag));
    }
    (count, result)
}

pub(super) fn plan(
    board: &Board,
    held: Option<Piece>,
    visible: &[Piece],
    after: Bag,
    cfg: Options,
    cancel: &AtomicBool,
) -> Vec<FourLine> {
    let Some((locks, height, field)) = target(board) else {
        return vec![];
    };
    let after = super::known_bag(visible, after);
    if !(6..=7).contains(&visible.len()) || after == Bag::default() || cfg.samples == 0 {
        return vec![];
    }
    let need = locks + usize::from(held.is_none());
    let (outcomes, draws) = supply(visible, after, need, cfg.samples.min(5040));
    let samples = draws.len();
    let mut paths = vec![];
    let mut nodes = 0;
    let mut cache = vec![];
    let mut future = super::expectimax::Future::default();
    for (q, rest) in draws {
        if cancel.load(Ordering::Relaxed) {
            return vec![];
        }
        let queue: Vec<_> = held
            .into_iter()
            .chain(q.iter().copied())
            .take(locks + 1)
            .map(super::external)
            .collect();
        let done = AtomicBool::new(false);
        let (mut combos, mut accepted) = (0, 0);
        pcf::find_combinations(
            queue.iter().copied().collect(),
            field,
            &done,
            height,
            |combo| {
                combos += 1;
                if cancel.load(Ordering::Relaxed) || combos > 1024 || accepted >= 24 {
                    done.store(true, Ordering::Relaxed);
                    return;
                }
                pcf::solve_placement_combination(
                    &queue,
                    field,
                    combo,
                    true,
                    true,
                    &done,
                    |b, m| {
                        !cancel.load(Ordering::Relaxed) && pcf::placeability::simple_srs_spins(b, m)
                    },
                    |moves| {
                        if done.load(Ordering::Relaxed) {
                            return;
                        }
                        let Some(steps) = super::witness(*board, field, held, &q, moves, None)
                        else {
                            return;
                        };
                        if steps.len() != locks
                            || steps[..locks - 1]
                                .iter()
                                .any(|s| s.board == Board::default())
                        {
                            return;
                        }
                        let last = &steps[locks - 1];
                        let suffix = &q[last.cursor..];
                        let key = (last.held, suffix.to_vec(), rest);
                        let score = if let Some((_, s)) = cache.iter().find(|(k, _)| *k == key) {
                            *s
                        } else {
                            let reset =
                                super::chain::evaluate(last.held, suffix, rest, cfg.dpc, cancel);
                            let boundary = if cfg.table {
                                super::boundary::evaluate(last.held, suffix, rest)
                                    .map_or(0, |b| u64::from(b.mean_q12_milli))
                            } else {
                                0
                            };
                            let score = Score {
                                hits: 1,
                                dpc_hits: usize::from(reset.dpc_hits > 0),
                                dpc: 1000 * reset.dpc_hits / reset.dpc_total.max(1),
                                next: future
                                    .evaluate(last.held, suffix, rest, cancel)
                                    .map_or(0, |v| (1000 * v.hits / v.outcomes) as usize),
                                mask: last
                                    .held
                                    .or_else(|| suffix.first().copied())
                                    .map_or(0, |p| 1 << p as u8),
                                boundary,
                            };
                            cache.push((key, score));
                            score
                        };
                        paths.push(Path {
                            steps: steps.into_iter().map(|s| (s.hint, s.cursor)).collect(),
                            queue: q.clone(),
                            score,
                        });
                        accepted += 1;
                        if accepted >= 24 {
                            done.store(true, Ordering::Relaxed)
                        }
                    },
                );
            },
        );
        nodes += combos;
    }
    if cancel.load(Ordering::Relaxed) {
        return vec![];
    }
    let mut plans = actions(&paths.iter().collect::<Vec<_>>(), 0)
        .into_iter()
        .filter_map(|(mut first, rows)| {
            first.source = "pcf-four";
            first.pc = false;
            let score = backup(&rows, 1, 6, &mut nodes, cancel);
            if score.hits == 0 || cancel.load(Ordering::Relaxed) {
                return None;
            }
            Some(FourLine {
                first,
                locks,
                samples,
                outcomes,
                hits: score.hits,
                nodes: 0,
                reserve_mask: score.mask,
                dpc_hits: score.dpc_hits,
                dpc_permille: score.dpc / score.hits,
                next_pc_permille: score.next / score.hits,
                boundary_milli: score.boundary / score.hits as u64,
                conditional: need > visible.len(),
                selected: false,
            })
        })
        .collect::<Vec<_>>();
    if cancel.load(Ordering::Relaxed) {
        return vec![];
    }
    plans.sort_by_key(|p| {
        std::cmp::Reverse((p.hits, p.boundary_milli, p.next_pc_permille, p.dpc_permille))
    });
    for p in &mut plans {
        p.nodes = nodes;
    }
    plans
}

#[cfg(test)]
mod tests {
    use super::*;
    use Piece::*;
    #[test]
    fn ten_locks_public_root_and_four_row_completions() {
        let visible = [I, L, O, S, Z, T];
        let after = Bag::remaining(&[J]);
        let req =
            super::super::PcRequest::new(&Board::default(), None, &visible, after, 6, 8, true)
                .four_line(true, 12);
        let (exact, plans) = req.advice(None);

        assert!(exact.is_empty());
        assert!(!plans.is_empty());
        let p = plans[0];
        assert_eq!((p.outcomes, p.samples, p.locks), (840, 12, 10));
        assert!(p.hits <= p.samples && p.hits > 0 && !p.first.pc);
        assert_eq!(p.first.piece, visible[usize::from(p.first.hold)]);
        let task = req.launch(2);
        assert_eq!(req.advice(task).1, plans);
    }

    #[test]
    fn information_sets_do_not_choose_after_seeing_the_next_reveal() {
        let mut a = Hint {
            source: "fixture",
            hold: false,
            piece: I,
            cells: [(0, 0); 4],
            pc: false,
            locks: 10,
        };
        let mut b = a;
        b.hold = true;
        a.locks = 9;
        let make = |goal, x| Path {
            steps: vec![(a, 1), (goal, 2)],
            queue: vec![I, O, S, J, T, L, Z, x],
            score: Score {
                hits: 1,
                ..Default::default()
            },
        };
        let left = make(a, I);
        let right = make(b, O);
        let cancel = AtomicBool::new(false);
        // Before the eighth draw only one of two competing choices works.
        assert_eq!(
            backup(&[&left, &right, &left], 1, 6, &mut 0, &cancel).hits,
            1
        );
        // At a larger preview the two continuations can now diverge.
        assert_eq!(
            backup(&[&left, &right, &left], 1, 7, &mut 0, &cancel).hits,
            2
        );
    }
    #[test]
    fn reveal_counts_and_early_exit() {
        let visible = [I, L, O, S, Z, T];
        let after = Bag::remaining(&[J]);
        let (n, draws) = supply(&visible, after, 11, 5040);
        assert_eq!(n, 840);
        assert_eq!(draws.len(), 840);
        assert_eq!(
            draws
                .iter()
                .map(|(q, _)| q)
                .collect::<std::collections::HashSet<_>>()
                .len(),
            840
        );
        assert!(
            draws
                .iter()
                .all(|(q, r)| q[6] == J && r.draws().count() == 3)
        );
        let cfg = || Options {
            samples: 4,
            dpc: true,
            table: false,
        };
        let empty = Board::default();
        assert!(plan(&empty, None, &visible, after, cfg(), &AtomicBool::new(true)).is_empty());
        assert!(
            plan(
                &empty,
                None,
                &visible,
                Bag::default(),
                cfg(),
                &AtomicBool::new(false)
            )
            .is_empty()
        );
        let req = super::super::PcRequest::new(&empty, None, &visible, after, 6, 8, true);
        assert!(req.advice(None).1.is_empty());
        let task = req.clone().four_line(true, 12).launch(2);
        if let Some(task) = task {
            assert!(task.take(&req).is_none());
        }
    }
    #[test]
    fn full_small_bag_with_occupied_hold_and_revealed_draws() {
        let visible = [Z, T, J, I, T, J];
        let bag = Bag::remaining(&[L, O, S, Z]);
        let board = Board([1, 3, 2, 0, 0, 0, 1, 7, 7, 1]);
        let plans = plan(
            &board,
            Some(L),
            &visible,
            bag,
            Options {
                samples: 5040,
                dpc: true,
                table: false,
            },
            &AtomicBool::new(false),
        );
        assert!(!plans.is_empty());
        assert!(
            plans
                .iter()
                .all(|p| p.outcomes == 4 && p.samples == 4 && p.hits <= 4 && p.locks == 7)
        );
    }
}
