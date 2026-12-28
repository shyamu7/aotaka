//! Per-planner graph. Only the coordinator changes the maps. Workers fill
//! independent, immutable branches; beam pruning always sees the original order.
use super::*;
use std::{collections::HashMap, sync::OnceLock};

type Key = (State, Piece, bool, u32);
type Edge = (State, i32, i32, i32, u64, Spin);

fn key(mut s: State, p: Piece, t: bool, deferred: u32) -> Key {
    s.cursor = 0;
    (s, p, t, deferred.min(s.pending))
}

#[derive(Default)]
struct Branch {
    edges: OnceLock<Vec<Edge>>,
    // Same board, hold and chain imply the same network output, even
    // when this branch becomes an interior node on a later iteration.
    values: OnceLock<Vec<i32>>,
}
impl Branch {
    fn load(&self, (s, p, t, deferred): Key, w: &Weights, neural: u8) -> (&[Edge], Option<&[i32]>) {
        let edges = self.edges.get_or_init(|| {
            let mut edges = Vec::with_capacity(36);
            moves::for_each_lock(&s.board, p, |cells, spin| {
                let (state, gain, sent, rows) = transition_at(s, p, &cells, spin, w, deferred);
                edges.push((state, gain, evaluate(&state, t, w), sent, rows, spin));
            });
            edges
        });
        let values = (neural != 0).then(|| {
            self.values
                .get_or_init(|| {
                    if neural == 2 {
                        let base = nnue::Acc::new(s);
                        edges.iter().map(|e| base.update(e.0).eval()).collect()
                    } else {
                        edges.iter().map(|e| value::value(&e.0)).collect()
                    }
                })
                .as_slice()
        });
        (edges, values)
    }
}

#[derive(Default)]
pub(super) struct Graph {
    pub deferred: u32,
    previous: HashMap<Key, Branch>,
    current: HashMap<Key, Branch>,
    pub reused: usize,
    pub batches: usize,
}
impl Graph {
    pub fn reroot(&mut self) {
        self.previous.clear();
        std::mem::swap(&mut self.previous, &mut self.current);
    }
    fn branch(&mut self, k: Key) -> &Branch {
        self.current.entry(k).or_insert_with(|| {
            if let Some(v) = self.previous.remove(&k) {
                self.reused += 1;
                v
            } else {
                Branch::default()
            }
        })
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub fn prepare(
        &mut self,
        beam: &[Node],
        queue: &[Piece],
        w: &Weights,
        neural: u8,
        deadline: Option<std::time::Instant>,
    ) -> bool {
        use rayon::prelude::*;
        let mut jobs = Vec::with_capacity(beam.len() * 2);
        for parent in beam {
            for (_, s, p, t) in choices(parent.state, queue) {
                let k = key(s, p, t, self.deferred);
                let b = self.branch(k);
                if b.edges.get().is_none() || neural != 0 && b.values.get().is_none() {
                    jobs.push(k);
                }
            }
        }
        if jobs.len() < 8 {
            return true;
        }
        self.batches += 1;
        jobs.par_iter().with_min_len(3).all(|&k| {
            if deadline.is_some_and(|d| std::time::Instant::now() >= d) {
                return false;
            }
            self.current[&k].load(k, w, neural);
            true
        })
    }
    pub fn expand(
        &mut self,
        s: State,
        p: Piece,
        t: bool,
        w: &Weights,
        neural: u8,
        mut visit: impl FnMut(State, i32, i32, i32, u64, Spin),
    ) {
        let k = key(s, p, t, self.deferred);
        let (edges, values) = self.branch(k).load(k, w, neural);
        for (i, &(state, gain, terrain, sent, rows, spin)) in edges.iter().enumerate() {
            visit(
                State {
                    cursor: s.cursor,
                    ..state
                },
                gain,
                terrain + values.map_or(0, |v| v[i]),
                sent,
                rows,
                spin,
            );
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::supply::Bag;
    use live::{Planner, Style, View};
    use std::time::Instant;

    fn position() -> View {
        use Piece::*;
        View {
            board: Board([31, 7, 15, 3, 1, 3, 3, 3, 7, 0]),
            queue: [S, Z, J, T, O, L],
            held: Some(I),
            chain: Chain {
                streak: 3,
                b2b: true,
            },
            bag: Bag::remaining(&[I, T]),
            packets: vec![],
            period: 500,
            delayed: vec![],
        }
    }
    #[test]
    fn parallel_ranking_matches_serial_across_reveals() {
        let sequence = || {
            let mut p = Planner::new(Style::Bag, Weights::default());
            let mut v = position();
            let mut result = vec![];
            for i in 0..5 {
                match i {
                    1 => v.bag = Bag::remaining(&[Piece::I]),
                    2 => v.held = None,
                    3 => v.packets = vec![4, 3],
                    4 => v = position(),
                    _ => {}
                }
                let action = p.choose(v.clone(), None, None).unwrap();
                result.push((action, p.info));
            }
            assert!(p.graph.reused > 0);
            assert_eq!(p.graph.batches > 0, p.threads > 1);
            result
        };
        let expected = sequence();
        for n in [2, 4] {
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(n)
                .build()
                .unwrap();
            assert_eq!(expected, pool.install(sequence));
        }
    }
    #[test]
    fn expired_layer_is_not_committed_and_can_be_retried() {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(2)
            .build()
            .unwrap();
        pool.install(|| {
            let v = position();
            let mut p = Planner::new(Style::Bag, Weights::default());
            let action = p.choose(v.clone(), None, Some(Instant::now())).unwrap();
            let piece = if action.starts_with('S') {
                v.held.unwrap()
            } else {
                v.queue[0]
            };
            assert!(moves::replay(&v.board, piece, &action[1..]).is_some());
            assert_eq!(p.overruns, 1);
            assert_eq!(p.info.1, 1);
            let mut fresh = Planner::new(Style::Bag, Weights::default());
            assert_eq!(p.choose(v.clone(), None, None), fresh.choose(v, None, None));
            assert_eq!(p.info, fresh.info);
        });
    }
}
