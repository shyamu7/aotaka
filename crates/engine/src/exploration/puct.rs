use super::*;

struct Arm<S> {
    edge: Edge<S>,
    prior: f64,
    visits: usize,
    pending: usize,
    total: f64,
    child: Option<usize>,
}
struct Node<S> {
    arms: Vec<Arm<S>>,
    visits: usize,
    cursor: usize,
}
impl<S: Clone> Node<S> {
    fn new(row: &Row<S>, cursor: usize, width: usize) -> Self {
        // Rank prior avoids mixing raw score units from different games.
        let count = width.min(row.len());
        let z: f64 = (1..=count).map(|n| 1. / n as f64).sum();
        let arms = row
            .iter()
            .take(count)
            .enumerate()
            .map(|(i, e)| Arm {
                edge: e.clone(),
                prior: 1. / ((i + 1) as f64 * z),
                visits: 0,
                pending: 0,
                total: 0.,
                child: None,
            })
            .collect();
        Self {
            arms,
            visits: 0,
            cursor,
        }
    }
}
struct Path {
    steps: Vec<(usize, usize)>,
    cursor: usize,
    expand: bool,
}
fn select<S>(tree: &mut [Node<S>], visible: usize, horizon: usize) -> Option<Path> {
    let mut steps = vec![];
    let mut n = 0;
    loop {
        let node = &tree[n];
        let mut choice = None;
        let mut best = f64::NEG_INFINITY;
        for (i, arm) in node.arms.iter().enumerate() {
            if arm.pending > 0 && arm.child.is_none() {
                continue;
            }
            let visits = (arm.visits + arm.pending) as f64;
            let mean = (arm.total - arm.pending as f64) / visits.max(1.);
            let u = 1.5 * arm.prior * ((1 + node.visits) as f64).sqrt() / (1. + visits);
            if mean + u > best {
                best = mean + u;
                choice = Some(i)
            }
        }
        let Some(i) = choice else {
            for &(k, a) in &steps[..] {
                let parent: &mut Node<S> = &mut tree[k];
                let arm: &mut Arm<S> = &mut parent.arms[a];
                arm.pending -= 1;
            }
            return None;
        };
        steps.push((n, i));
        let cursor = node.cursor + node.arms[i].edge.consumed;
        let arm = &mut tree[n].arms[i];
        arm.pending += 1;
        let can_extend = cursor < visible && steps.len() < horizon;
        if can_extend
            && let Some(child) = arm.child
            && !tree[child].arms.is_empty()
        {
            n = child;
            continue;
        }
        return Some(Path {
            steps,
            cursor,
            expand: can_extend && tree[n].arms[i].child.is_none(),
        });
    }
}
pub(super) fn run<D: Domain>(work: &mut Work<'_, D>, root: Row<D::State>) -> ResultSet {
    let cfg = work.req.settings;
    let q = &work.req.visible;
    let mut tree = vec![Node::new(&root, 0, cfg.width)];
    let mut result = ResultSet {
        command: None,
        depth: 1,
        branches: 1,
        width: cfg.width.min(root.len()),
        ..Default::default()
    };
    while result.simulations < cfg.simulations && !work.stop.cancelled() {
        // Fixed virtual batch independent of hardware and worker count.
        let mut paths = vec![];
        let mut need = 0;
        for _ in 0..4.min(cfg.simulations - result.simulations) {
            let Some(path) = select(&mut tree, q.len(), cfg.horizon) else {
                break;
            };
            if path.expand {
                if need == work.limit - work.used {
                    work.exhausted = true;
                    break;
                }
                need += 1;
            }
            paths.push(path);
            if need > 0 && need == work.limit - work.used {
                break;
            }
        }
        if paths.is_empty() {
            break;
        }
        let jobs = paths
            .iter()
            .filter(|p| p.expand)
            .map(|p| {
                let &(n, i) = p.steps.last().unwrap();
                (&tree[n].arms[i].edge.state, &q[p.cursor..])
            })
            .collect::<Vec<_>>();
        let Some(rows) = work.batch(&jobs) else { break };
        let mut rows = rows.into_iter();
        for path in paths {
            let &(n, i) = path.steps.last().unwrap();
            if path.expand {
                let child = Node::new(&rows.next().unwrap(), path.cursor, cfg.width);
                tree[n].arms[i].child = Some(tree.len());
                tree.push(child);
            }
            let leaf = &tree[n].arms[i];
            let dead = leaf.child.is_some_and(|j| tree[j].arms.is_empty());
            let mut raw = leaf.edge.terrain;
            result.depth = result.depth.max(path.steps.len());
            for (k, a) in path.steps.into_iter().rev() {
                tree[k].visits += 1;
                let arm = &mut tree[k].arms[a];
                arm.pending -= 1;
                arm.visits += 1;
                raw = raw.saturating_add(arm.edge.gain);
                let score = raw as f64;
                arm.total += if dead {
                    -1.
                } else {
                    score / (1000. + score.abs())
                };
            }
            result.simulations += 1;
        }
        result.passes += 1;
    }
    let mut order = tree[0]
        .arms
        .iter()
        .filter(|a| a.visits > 0)
        .collect::<Vec<_>>();
    order.sort_by(|a, b| {
        b.visits
            .cmp(&a.visits)
            .then_with(|| b.total.total_cmp(&a.total))
    });
    if let Some(arm) = order.first() {
        result.command = Some(arm.edge.command.clone())
    }
    result.ranking = order
        .into_iter()
        .take(5)
        .map(|a| {
            json!({"command":a.edge.command,
        "visits":a.visits,"value":a.total/a.visits as f64,"prior":a.prior})
        })
        .collect();
    result
}
