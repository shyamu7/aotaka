use super::*;
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::RwLock;

const SHARDS: usize = 16;
pub(super) type Row<S> = Arc<[Edge<S>]>;
type Entry<S> = (Key, Row<S>);
type Shard<S> = RwLock<HashMap<Key, Row<S>>>;

#[derive(Clone, Hash, PartialEq, Eq)]
pub(super) struct Key(Vec<u8>, [Option<Piece>; 2]);
impl Key {
    pub(super) fn new(state: Vec<u8>, q: &[Piece]) -> Self {
        Self(state, [q.first().copied(), q.get(1).copied()])
    }
    /// Used only for routing. The table checks structural equality as well.
    pub(super) fn fingerprint(&self) -> u64 {
        let mut h = DefaultHasher::new();
        self.hash(&mut h);
        h.finish()
    }
    pub(super) fn draws_match(&self, q: &[Piece]) -> bool {
        self.1 == [q.first().copied(), q.get(1).copied()]
    }
    pub(super) fn heap(&self) -> usize {
        self.0.capacity()
    }
    fn shard(&self) -> usize {
        self.fingerprint() as usize % SHARDS
    }
}

#[derive(Clone, Copy)]
struct Budget {
    edges: usize,
    bytes: usize,
    limit: usize,
}
impl Budget {
    // Estimate retained payload, without transient search buffers or allocator
    // metadata. Charge four hash slots plus a control group for sparse shards.
    // Shared allocations in states are conservatively counted once per edge.
    fn admit<D: Domain>(
        &mut self,
        game: &D,
        key: &Key,
        row: &Row<D::State>,
        capacity: usize,
    ) -> bool {
        let Some(edges) = self
            .edges
            .checked_add(row.len().max(1))
            .filter(|&n| n <= capacity)
        else {
            return false;
        };
        let fixed = 4 * (size_of::<Entry<D::State>>() + 1) + 16 + 2 * size_of::<usize>();
        let Some(bytes) = self
            .bytes
            .checked_add(fixed)
            .and_then(|n| n.checked_add(key.0.capacity()))
            .and_then(|n| n.checked_add(size_of_val(row.as_ref())))
            .and_then(|n| {
                row.iter().try_fold(n, |n, e| {
                    n.checked_add(e.command.capacity())?
                        .checked_add(game.heap_bytes(&e.state))
                })
            })
            .filter(|&n| n <= self.limit)
        else {
            return false;
        };
        self.edges = edges;
        self.bytes = bytes;
        true
    }
}

/// Batch admission is deterministic. Each worker takes only one shard lock
/// at a time, and readers clone the Arc before doing any expansion work.
pub(super) struct Graph<S> {
    shards: [Shard<S>; SHARDS],
    budget: Budget,
}
impl<S> Default for Graph<S> {
    fn default() -> Self {
        Self {
            shards: Default::default(),
            budget: Budget {
                edges: 0,
                bytes: 0,
                limit: usize::MAX,
            },
        }
    }
}
impl<S: Send + Sync> Graph<S> {
    pub(super) fn size(&self) -> usize {
        self.budget.edges
    }
    pub(super) fn bytes(&self) -> usize {
        self.budget.bytes
    }
    pub(super) fn set_memory(&mut self, kib: usize) {
        let limit = kib.saturating_mul(1024);
        if self.bytes() > limit {
            *self = Self::default();
        }
        self.budget.limit = limit;
    }
    pub(super) fn contains(&self, key: &Key) -> bool {
        self.shards[key.shard()].read().unwrap().contains_key(key)
    }
    pub(super) fn get(&self, key: &Key) -> Option<Row<S>> {
        self.shards[key.shard()].read().unwrap().get(key).cloned()
    }
    // Preflight in parent order. Skip oversized rows without preventing a
    // later, smaller row from fitting. A duplicate can never replace a hit.
    pub(super) fn publish<D: Domain<State = S>>(
        &mut self,
        game: &D,
        rows: Vec<Entry<S>>,
        capacity: usize,
        workers: usize,
    ) {
        if rows.is_empty() || self.size() >= capacity || self.bytes() >= self.budget.limit {
            return;
        }
        let mut budget = self.budget;
        let mut seen = HashSet::with_capacity(rows.len());
        let accepted: Vec<_> = rows
            .iter()
            .map(|(key, row)| {
                seen.insert(key) && !self.contains(key) && budget.admit(game, key, row, capacity)
            })
            .collect();
        let mut groups: [Vec<Entry<S>>; SHARDS] = Default::default();
        for ((key, row), take) in rows.into_iter().zip(accepted) {
            if take {
                groups[key.shard()].push((key, row))
            }
        }
        // Assign each nonempty shard once. No worker can observe another
        // worker's write order when choosing which rows to admit.
        let mut jobs: Vec<_> = self
            .shards
            .iter()
            .zip(groups)
            .filter(|(_, v)| !v.is_empty())
            .collect();
        if jobs.is_empty() {
            return;
        }
        let write = |jobs: &mut [(&Shard<S>, Vec<Entry<S>>)]| {
            for (shard, entries) in jobs {
                shard.write().unwrap().extend(entries.drain(..));
            }
        };
        #[cfg(not(target_arch = "wasm32"))]
        if workers > 1 && jobs.len() > 1 {
            let chunk = jobs.len().div_ceil(workers.min(8));
            std::thread::scope(|scope| {
                let mut chunks = jobs.chunks_mut(chunk);
                let first = chunks.next().unwrap();
                for rest in chunks {
                    scope.spawn(move || write(rest));
                }
                write(first)
            });
        } else {
            write(&mut jobs)
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = workers;
            write(&mut jobs)
        }
        self.budget = budget;
    }
    // Move only existing, reachable rows into the new generation. Removing
    // on discovery bounds the queue by old resident rows even for a diamond
    // DAG with many repeated edges pointing to the same child.
    pub(super) fn promote<D: Domain<State = S>>(
        &mut self,
        game: &D,
        q: &[Piece],
        capacity: usize,
        stop: &Stop,
        root: Key,
    ) {
        let mut old = std::mem::take(self);
        self.budget.limit = old.budget.limit;
        let mut take = |key: Key| {
            old.shards[key.shard()]
                .get_mut()
                .unwrap()
                .remove_entry(&key)
        };
        let Some(entry) = take(root) else { return };
        let mut pending = VecDeque::from([(entry, 0)]);
        while let Some(((key, row), cursor)) = pending.pop_front() {
            if stop.cancelled() || self.size() >= capacity || self.bytes() >= self.budget.limit {
                break;
            }
            if !self.budget.admit(game, &key, &row, capacity) {
                continue;
            }
            for edge in row.iter() {
                if stop.cancelled() || self.size() >= capacity {
                    break;
                }
                let next = cursor + edge.consumed;
                if next < q.len()
                    && let Some(child) = take(Key::new(game.key(&edge.state), &q[next..]))
                {
                    pending.push_back((child, next));
                }
            }
            self.shards[key.shard()].get_mut().unwrap().insert(key, row);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Piece::*;

    struct Game;
    impl Domain for Game {
        type State = u32;
        fn key(&self, state: &u32) -> Vec<u8> {
            state.to_le_bytes().to_vec()
        }
        fn heap_bytes(&self, state: &u32) -> usize {
            if *state == u32::MAX {
                usize::MAX
            } else {
                *state as usize
            }
        }
        fn expand(&self, _: &u32, _: &[Piece], _: &Stop) -> Vec<Edge<u32>> {
            unreachable!()
        }
    }
    fn key(state: u32, q: &[Piece]) -> Key {
        Key::new(Game.key(&state), q)
    }
    fn row(next: &[u32]) -> Row<u32> {
        next.iter()
            .map(|&state| Edge {
                state,
                command: "PH".into(),
                consumed: 1,
                gain: 0,
                terrain: 0,
            })
            .collect()
    }

    #[test]
    fn competing_rows_have_stable_admission_and_full_keys() {
        let q = [T, J, I];
        let mut previous = None;
        for workers in [1, 2, 8] {
            let mut table = Graph::default();
            let mut rows = vec![(key(0, &q), row(&[1])), (key(0, &q), row(&[80]))];
            rows.extend((1..80).map(|n| (key(n, &q), row(&[n + 1]))));
            table.publish(&Game, rows, 40, workers);
            assert_eq!(table.size(), 40);
            // More live keys than shards, including collisions with different payloads.
            for n in 0..40 {
                assert_eq!(table.get(&key(n, &q)).unwrap()[0].state, n + 1);
            }
            assert!(!table.contains(&key(40, &q)));
            assert!(!table.contains(&key(0, &[T, L, I])));
            assert!(table.contains(&key(0, &[T, J, L])));
            let bytes = table.bytes();
            table.publish(&Game, vec![(key(0, &q), row(&[30]))], 80, workers);
            assert_eq!(table.bytes(), bytes);
            assert_eq!(table.get(&key(0, &q)).unwrap()[0].state, 1);
            if let Some(last) = previous {
                assert_eq!(last, bytes)
            }
            previous = Some(bytes);
        }
    }

    #[test]
    fn edge_and_heap_limits_admit_only_whole_rows() {
        let mut table = Graph::default();
        table.set_memory(1);
        let k = |s| key(s, &[L]);
        let mut large_command = row(&[1]);
        Arc::get_mut(&mut large_command).unwrap()[0]
            .command
            .reserve(2048);
        table.publish(
            &Game,
            vec![
                (k(0), row(&[u32::MAX])),
                (k(1), row(&[1024])),
                (k(2), row(&[1, 2, 3])),
                (k(3), large_command),
                (k(4), row(&[4])),
                (k(5), row(&[])),
            ],
            2,
            4,
        );
        for i in 0..4 {
            assert!(!table.contains(&k(i)))
        }
        assert!(table.contains(&k(4)));
        assert!(table.get(&k(5)).unwrap().is_empty());
        assert_eq!(table.size(), 2);
        assert!((1..=1024).contains(&table.bytes()));
        table.set_memory(0);
        table.publish(&Game, vec![(k(6), row(&[]))], 10, 2);
        assert_eq!((table.size(), table.bytes()), (0, 0));
        table.set_memory(4);
        table.publish(&Game, vec![(k(7), row(&[1]))], 0, 2);
        assert_eq!(table.size(), 0);
    }

    #[test]
    fn reroot_discards_unreachable_rows_and_reuses_their_budget() {
        let q = [T, J, Z, L];
        let root = key(0, &q);
        let child = key(1, &q[1..]);
        let shared = key(2, &q[2..]);
        let wrong = key(2, &[Z, I]);
        let mut table = Graph::default();
        table.set_memory(8);
        table.publish(
            &Game,
            vec![
                (root.clone(), row(&[1, 1])),
                (child.clone(), row(&[2, 2])),
                (shared.clone(), row(&[])),
                (wrong.clone(), row(&[3])),
            ],
            6,
            4,
        );
        let before = table.bytes();
        table.promote(&Game, &q, 6, &Stop::default(), root.clone());
        assert_eq!(table.size(), 5);
        assert!(table.bytes() < before);
        assert!(!table.contains(&wrong));
        assert!(table.contains(&shared));
        table.publish(&Game, vec![(wrong, row(&[3]))], 6, 2);
        assert_eq!(table.bytes(), before);
        table.promote(&Game, &q[1..], 2, &Stop::default(), child.clone());
        assert!(table.contains(&child));
        assert!(!table.contains(&shared));
        assert!(!table.contains(&root));
        assert_eq!(table.size(), 2);
        assert_eq!(table.budget.limit, 8192);
    }
}
