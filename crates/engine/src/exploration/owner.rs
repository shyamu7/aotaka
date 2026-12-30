//! Batch-local ownership for DAG work. Fingerprints route jobs only. State
//! equality, result merging and publication remain the caller's responsibility.

/// Return results in input order and the number of distinct fingerprints
/// transferred from their home lane. Jobs for one fingerprint run sequentially
/// in input order, even for non-adjacent occurrences or hash collisions.
pub(super) fn map<T: Sync, R: Send>(
    items: &[T],
    workers: usize,
    owners: &[u64],
    f: impl Fn(&T) -> R + Sync,
) -> (Vec<R>, usize) {
    assert_eq!(items.len(), owners.len());
    #[cfg(not(target_arch = "wasm32"))]
    if workers > 1 && items.len() > 1 {
        let (lanes, moved) = assign(owners, workers.min(8));
        // Lend each job exactly one output slot. No shared writes, locks or
        // sorting by completion time, and R need not be Clone or Sync.
        let mut output: Vec<Option<R>> = (0..items.len()).map(|_| None).collect();
        let mut queues: [Vec<_>; 8] = Default::default();
        for ((item, slot), lane) in items.iter().zip(&mut output).zip(lanes) {
            queues[lane].push((item, slot));
        }
        let mut active = queues.into_iter().filter(|q| !q.is_empty());
        let local = active.next().expect("nonempty batch");
        let run = |queue: Vec<(&T, &mut Option<R>)>| {
            for (item, slot) in queue {
                *slot = Some(f(item));
            }
        };
        std::thread::scope(|scope| {
            for queue in active {
                let run = &run;
                scope.spawn(move || run(queue));
            }
            run(local);
        });
        return (output.into_iter().map(Option::unwrap).collect(), moved);
    }
    let _ = workers;
    (items.iter().map(f).collect(), 0)
}

#[cfg(not(target_arch = "wasm32"))]
fn assign(owners: &[u64], workers: usize) -> (Vec<usize>, usize) {
    use std::collections::HashMap;
    // Home lanes follow Nana's hash ownership. Balance before dispatch so
    // the chosen transfers do not depend on thread timing or map iteration.
    let mut groups = HashMap::with_capacity(owners.len());
    let mut order = Vec::new();
    let mut load = [0usize; 8];
    for &key in owners {
        let (lane, size) = groups.entry(key).or_insert_with(|| {
            order.push(key);
            ((key % workers as u64) as usize, 0usize)
        });
        *size += 1;
        load[*lane] += 1;
    }

    let mut moved = 0;
    for key in order.into_iter().rev() {
        let (lane, size) = groups.get_mut(&key).unwrap();
        let target = (0..workers).min_by_key(|&i| load[i]).unwrap();
        // Only transfer a whole pending group if the larger of the two
        // loads strictly decreases. Early items preferentially stay home.
        if load[*lane] - *size > load[target] {
            load[*lane] -= *size;
            load[target] += *size;
            *lane = target;
            moved += 1;
        }
    }
    (owners.iter().map(|key| groups[key].0).collect(), moved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_and_serial_batches_never_transfer() {
        assert_eq!(map::<u8, u8>(&[], 8, &[], |&v| v), (vec![], 0));
        for workers in [0, 1] {
            assert_eq!(
                map(&[3, 2, 1], workers, &[8, 0, 8], |&x| x + 1),
                (vec![4, 3, 2], 0)
            );
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn transfers_are_deterministic_and_count_nodes_not_jobs() {
        assert_eq!(assign(&[1, 2, 3, 0], 4), (vec![1, 2, 3, 0], 0));
        let keys = [1, 5, 9, 13, 13, 9, 5, 1];
        assert_eq!(assign(&keys, 4), (vec![1, 3, 2, 0, 0, 2, 3, 1], 3));
        assert_eq!(assign(&[7; 6], 4), (vec![3; 6], 0));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn repeated_node_jobs_stay_ordered_on_one_thread() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::thread;
        let caller = thread::current().id();
        let owners = [8, 16, 24, 32, 32, 24, 16, 8];
        let counts = [const { AtomicUsize::new(0) }; 4];
        let (result, moved) = map(&owners, 4, &owners, |&key| {
            let n = counts[key as usize / 8 - 1].fetch_add(1, Ordering::Relaxed);
            (key, n, thread::current().id())
        });
        assert_eq!(moved, 3);
        for i in 0..4 {
            let (key, n, thread) = result[i];
            assert_eq!((key, n), (owners[i], 0));
            assert_eq!(result[7 - i], (key, 1, thread));
            assert!(result[..i].iter().all(|r| r.2 != thread));
        }
        assert!(result.iter().any(|r| r.2 == caller));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn skewed_batch_uses_at_most_eight_threads_including_the_caller() {
        use std::{collections::HashSet, thread};
        let keys: Vec<_> = (0..128).map(|i| i * 8).collect();
        let (results, moved) = map(&keys, usize::MAX, &keys, |&x| (x, thread::current().id()));
        assert!(results.iter().map(|r| r.0).eq(keys));
        let threads: HashSet<_> = results.iter().map(|r| r.1).collect();
        assert_eq!(threads.len(), 8);
        assert!(threads.contains(&thread::current().id()));
        assert_eq!(moved, 128 - 16);
    }
}
