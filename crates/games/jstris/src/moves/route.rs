//! Refine only the selected root input. Never change the searcher's lock order,
//! Hold choice, occupied cells or spin credit. See KasugAI core/movegen.rs
//! (15b8bae) for stop/section/input priority and CC2 movegen.rs (ed8b193)
//! for the final soft-drop distance tie-break.
use super::*;
use std::{cmp::Reverse, collections::BinaryHeap, time::Instant};

// Every edge increases at least one field. Even a simple path visiting
// every (pose, holding down) state uses at most 4 * 11 * 41 * 2 edges.
pub(super) const STATES: usize = 4 * 11 * 41 * 2;
pub(super) type Cost = [u16; 4];

pub(super) fn add(mut cost: Cost, dropping: bool, airborne: bool, key: u8) -> Cost {
    if key == b'D' {
        cost[1] += u16::from(!dropping);
        cost[3] += 1;
    } else {
        cost[0] += u16::from(dropping && airborne);
        cost[2] += 1;
    }
    cost
}

pub(super) fn index(p: Pose, dropping: bool) -> usize {
    ((p.r * 11 + (p.x + 1) as usize) * 41 + p.y as usize) * 2 + usize::from(dropping)
}

impl Rotations {
    /// Dijkstra to a single, already legal target. If the budget expires,
    /// the caller keeps the shortest input that established reachability.
    pub(crate) fn easier_path(
        self,
        board: &Board,
        piece: Piece,
        original: &str,
        end: Option<Instant>,
    ) -> Option<String> {
        // With no soft drops the BFS witness already wins the tuple.
        let expired = || end.is_some_and(|t| Instant::now() >= t);
        if !original.contains('D') || expired() {
            return None;
        }
        let target = replay(board, piece, original)?;
        let forms = shapes(piece);
        let map = masks(board, &forms);
        let fits = |p: Pose| (0..=40).contains(&p.y) && (column(&map, p) >> p.y) & 1 != 0;
        let mut bound = [0; 4];
        let mut p = SPAWN;
        let mut down = false;
        for key in original.strip_suffix('H')?.bytes() {
            bound = add(bound, down, fits(p.offset(0, -1)), key);
            down = key == b'D';
            p = step(piece, p, key, fits)?.0;
        }
        let mut best = vec![[u16::MAX; 4]; STATES];
        best[index(SPAWN, false)] = [0; 4];
        let mut nodes = vec![Node {
            pose: SPAWN,
            parent: 0,
            key: 0,
        }];
        let mut queue = BinaryHeap::from([Reverse(([0; 4], 0usize))]);
        let mut solution = None;
        let mut work = 0;
        while let Some(Reverse((cost, i))) = queue.pop() {
            if cost >= bound {
                break;
            }
            if work % 32 == 0 && expired() {
                return None;
            }
            work += 1;
            let pose = nodes[i].pose;
            let down = nodes[i].key == b'D';
            if best[index(pose, down)] != cost {
                continue;
            }
            let airborne = fits(pose.offset(0, -1));
            for &key in self.actions() {
                let next = add(cost, down, airborne, key);
                if next >= bound {
                    continue;
                }
                let Some((to, kick)) = step(piece, pose, key, fits) else {
                    continue;
                };
                let slot = &mut best[index(to, key == b'D')];
                // Check incoming T rotations before discarding duplicate poses.
                // The last kick changes a lock, but not the next movement edge.
                if next < *slot || piece == Piece::T && !fits(to.offset(0, -1)) {
                    let result = lock_result(board, piece, &forms, &map, to, spin_kick(key, kick));
                    if result == (target.cells, target.spin) {
                        bound = next;
                        solution = Some((i, key));
                        continue;
                    }
                }
                if next < *slot {
                    *slot = next;
                    queue.push(Reverse((next, nodes.len())));
                    nodes.push(Node {
                        pose: to,
                        parent: i,
                        key,
                    });
                }
            }
        }
        let (i, key) = solution?;
        let candidate = path(&nodes, i, key);
        let lock = replay(board, piece, &candidate)?;
        (!expired() && lock.cells == target.cells && lock.spin == target.spin).then_some(candidate)
    }
}
