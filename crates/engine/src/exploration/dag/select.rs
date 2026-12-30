use super::*;

fn sample(scores: &[(usize, i64)], mode: Sampling, rng: &mut Stream) -> usize {
    let n = scores.len();
    match mode {
        Sampling::Best => 0,
        // Discrete exponential rank with rate ln(2), folded into the
        // available ranks. Integer selection stays identical on WASM.
        Sampling::Ranked => rng.word().leading_zeros() as usize % n,
        Sampling::Weighted => {
            // Relative value and rank, after excluding dead/closed targets.
            // The cap leaves headroom for 64 squared weights in a u64.
            let floor = scores[n - 1].1;
            let weight = |i: usize| {
                let gap = scores[i].1.saturating_sub(floor).min(100_000_000) as u64 + 10;
                gap * gap / (1 + (i * i) as u64)
            };
            // A weight sum may exceed usize on WASM.
            let sum: u64 = (0..n).map(weight).sum();
            let mut pick = loop {
                let word = rng.word();
                if word >= sum.wrapping_neg() % sum {
                    break word % sum;
                }
            };
            for i in 0..n {
                let w = weight(i);
                if pick < w {
                    return i;
                }
                pick -= w
            }
            unreachable!()
        }
    }
}
impl<S: Send + Sync> Arena<S> {
    fn choose(&self, node: Id, rng: &mut Stream) -> Id {
        let arms = &self.nodes[node].children;
        let mut order: Vec<_> = (0..arms.len())
            .filter_map(|i| {
                let v = self.arm(node, i);
                v.score.filter(|_| v.open).map(|s| (i, s))
            })
            .collect();
        order.sort_by_key(|&(_, s)| std::cmp::Reverse(s));
        let rank = order[sample(&order, self.settings.sampling, rng)].0;
        let mut bits = arms[rank]
            .iter()
            .filter(|&&i| self.nodes[i].value.open)
            .fold(0u16, |m, &i| m | self.nodes[i].mask);
        let mut skip = rng.below(u64::from(bits.count_ones()));
        while skip > 0 {
            bits &= bits - 1;
            skip -= 1
        }
        let bit = 1u16 << bits.trailing_zeros();
        *arms[rank]
            .iter()
            .find(|&&i| self.nodes[i].mask & bit != 0)
            .unwrap()
    }

    pub(super) fn select(&mut self, count: usize, rng: &mut Stream) -> Vec<Id> {
        let mut jobs: Vec<_> = (0..count).map(|_| (0, Stream(rng.word()))).collect();
        let mut leaves = vec![];
        while !jobs.is_empty() {
            let owners = jobs
                .iter()
                .map(|&(i, _)| self.nodes[i].key.fingerprint())
                .collect::<Vec<_>>();
            let (next, moved) = owner::map(&jobs, self.workers, &owners, |(id, stream)| {
                let mut s = stream.clone();
                (self.choose(*id, &mut s), s)
            });
            self.stats.migrations += moved;
            self.stats.draws += jobs.len();
            jobs.clear();
            for (i, s) in next {
                if self.nodes[i].row.is_some() {
                    jobs.push((i, s))
                } else if !leaves.contains(&i) {
                    leaves.push(i)
                }
            }
        }
        leaves
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn weighted_and_ranked_follow_distinct_priors() {
        let scores = [(0, 500), (1, 490), (2, 0)];
        let mut results = vec![];
        for mode in [Sampling::Best, Sampling::Ranked, Sampling::Weighted] {
            let mut rng = Stream(0);
            let mut counts = [0; 3];
            for _ in 0..4096 {
                counts[sample(&scores, mode, &mut rng)] += 1
            }
            results.push(counts);
        }
        assert_eq!(results[0], [4096, 0, 0]);
        assert!(results[1][0] > results[1][1] && results[1][1] > results[1][2]);
        assert!(results[1][2] > results[2][2] && results[2][1] > 0);
        assert!(
            sample(
                &[(0, i64::MAX), (1, i64::MIN)],
                Sampling::Weighted,
                &mut Stream(0)
            ) < 2
        );
    }
}
