//! Fixed-width search over game-owned nodes. A layer may borrow its parents
//! while expanding, but only owned survivors cross the layer boundary.
use crate::SearchBudget;
use std::{collections::HashSet, hash::Hash};

#[derive(Clone, Copy)]
pub struct Layer {
    pub ply: usize,
    pub width: usize,
    pub remaining: usize,
}

pub enum Step {
    /// Publish the ranked survivors as the next frontier.
    Advance,
    /// Keep the last complete frontier (timeout or a game-specific early exit).
    Stop,
    /// A completed search with no legal continuation, even if a prefix survived.
    NoMoves,
}

/// Expand and select as one transaction. Games may stream scores directly
/// into a final decision instead of materializing the leaves.
pub fn search<N>(
    root: N,
    budget: SearchBudget,
    mut expand: impl FnMut(Layer, &[N], &mut Vec<N>) -> Step,
) -> Option<Vec<N>> {
    if budget.width == 0 || budget.depth == 0 {
        return None;
    }
    let mut parents = vec![root];
    let mut survivors = Vec::new();
    for ply in 0..budget.depth {
        survivors.clear();
        let layer = Layer {
            ply,
            width: budget.width,
            remaining: budget.depth - ply - 1,
        };
        match expand(layer, &parents, &mut survivors) {
            Step::Stop => break,
            Step::NoMoves => return None,
            Step::Advance => {
                survivors.truncate(layer.width);
                if survivors.is_empty() {
                    return None;
                }
                std::mem::swap(&mut parents, &mut survivors);
            }
        }
    }
    Some(parents)
}

/// Select in increasing rank order, preserving generation order on ties.
/// A rejected key terminates the ranked stream (e.g. the first top-out).
pub fn select_distinct<N: Copy, R: Ord, K: Eq + Hash>(
    candidates: &[N],
    beam: &mut Vec<N>,
    width: usize,
    rank: impl Fn(&N) -> R,
    key: impl Fn(&N) -> Option<K>,
) {
    beam.clear();
    if width == 0 {
        return;
    }
    let mut indices: Vec<_> = (0..candidates.len()).collect();
    let mut seen = HashSet::with_capacity(width);
    let order = |&i: &usize| (rank(&candidates[i]), i);
    let mut rest = &mut indices[..];
    while !rest.is_empty() {
        let n = width.saturating_mul(2).min(rest.len());
        if n < rest.len() {
            rest.select_nth_unstable_by_key(n, order);
        }
        let (top, tail) = rest.split_at_mut(n);
        top.sort_unstable_by_key(order);
        for &i in top.iter() {
            let c = &candidates[i];
            let Some(k) = key(c) else {
                return;
            };
            if seen.insert(k) {
                beam.push(*c);
                if beam.len() == width {
                    return;
                }
            }
        }
        rest = tail;
    }
}
