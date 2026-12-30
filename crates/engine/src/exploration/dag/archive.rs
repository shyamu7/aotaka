use super::*;
use std::collections::VecDeque;

// Store only expanded, table-resident nodes. Child indices are local to
// this archive. A new root never keeps links to discarded parents.
struct Saved {
    key: Key,
    links: Vec<(usize, Id)>,
    score: Option<i64>,
    exact: bool,
}
#[derive(Default)]
pub(in crate::exploration) struct Book {
    nodes: Vec<Saved>,
    width: usize,
    pub(in crate::exploration) chosen: Option<usize>,
}
impl Book {
    pub(in crate::exploration) fn bytes(&self) -> usize {
        self.nodes.capacity() * size_of::<Saved>()
            + self
                .nodes
                .iter()
                .map(|n| n.key.heap() + n.links.capacity() * size_of::<(usize, Id)>())
                .sum::<usize>()
    }
}

impl<S: Send + Sync> Arena<S> {
    pub(super) fn save(&self, table: &Graph<S>, stop: &Stop) -> Book {
        let available = self.settings.memory_kib * 1024 - table.bytes();
        if stop.cancelled()
            || table.size() == 0
            || available == 0
            || !table.contains(&self.nodes[0].key)
        {
            return Book::default();
        }
        let mut indices = HashMap::new();
        let mut book = Book {
            width: self.settings.width,
            ..Default::default()
        };
        for (id, node) in self.nodes.iter().enumerate() {
            if node.row.is_some() && table.contains(&node.key) {
                if stop.cancelled() {
                    return Book::default();
                }
                indices.insert(id, book.nodes.len());
                book.nodes.push(Saved {
                    key: node.key.clone(),
                    links: vec![],
                    score: node.value.score,
                    exact: true,
                });
            }
        }
        for (&id, &old) in &indices {
            let saved = &mut book.nodes[old];
            for (rank, children) in self.nodes[id].children.iter().enumerate() {
                for &child in children {
                    if self.nodes[child].row.is_none() {
                        continue;
                    }
                    if let Some(&i) = indices.get(&child) {
                        saved.links.push((rank, i))
                    }
                    // A partially known chance distribution must be backed up
                    // again even when one of its child keys survives.
                    if children.len() != 1 || !indices.contains_key(&child) {
                        saved.exact = false
                    }
                }
            }
        }
        if book.bytes() > available {
            Book::default()
        } else {
            book
        }
    }

    pub(super) fn restore<D: Domain<State = S>>(&mut self, work: &mut Work<'_, D>, book: Book) {
        let Some(rank) = book.chosen else { return };
        if book.width != self.settings.width || book.nodes.is_empty() {
            return;
        }
        let Some(&(_, start)) = book.nodes[0]
            .links
            .iter()
            .find(|&&(r, i)| r == rank && book.nodes[i].key == self.nodes[0].key)
        else {
            return;
        };
        let mut pending = VecDeque::from([(0, start)]);
        let mut restored = Vec::new();
        let mut seen = HashSet::from([0]);
        while let Some((id, old)) = pending.pop_front() {
            if work.stop.cancelled() {
                break;
            }
            if id != 0 {
                let Some(row) = work.graph.get(&self.nodes[id].key) else {
                    continue;
                };
                // A retained expansion consumes one logical parent too.
                if work.used >= work.limit || !self.fits(&[id]) {
                    break;
                }
                work.used += 1;
                work.hits += 1;
                self.attach(&work.req.game, id, row)
            }
            restored.push((id, old));
            for &(r, prev) in &book.nodes[old].links {
                let Some(children) = self.nodes[id].children.get(r) else {
                    continue;
                };
                for &child in children {
                    if self.nodes[child].key == book.nodes[prev].key && seen.insert(child) {
                        pending.push_back((child, prev))
                    }
                }
            }
        }
        self.stats.reused = restored.len();
        restored.sort_by_key(|&(i, _)| std::cmp::Reverse(self.nodes[i].depth));
        let mut valid = HashMap::new();
        for (id, old) in restored {
            let saved = &book.nodes[old];
            let mut exact = saved.exact;
            let mut count = 0;
            let mut open = false;
            for (rank, children) in self.nodes[id].children.iter().enumerate() {
                for &child in children {
                    open |= self.nodes[child].value.open;
                    if self.nodes[child].row.is_some() {
                        count += 1;
                        exact &= children.len() == 1
                            && valid
                                .get(&child)
                                .is_some_and(|&prev| saved.links.contains(&(rank, prev)));
                    }
                }
            }
            if exact && count == saved.links.len() {
                valid.insert(id, old);
                self.stats.retained_values += 1;
                self.nodes[id].value = Estimate {
                    score: saved.score,
                    open,
                }
            } else {
                self.stats.backups += 1;
                self.nodes[id].value = self.evaluate(id)
            }
        }
    }
}
