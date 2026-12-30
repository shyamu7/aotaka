use super::*;
use aotaka_core::supply::Stream;
use std::cmp::Reverse;
use std::collections::HashMap;

// Independent, reproducible draws. A supplied bag starts *after* the
// preview. Never invent a second piece to make Hold legal at the root.
pub(super) fn futures(visible: &[Piece], bag: Bag, cfg: Settings, multi: bool) -> Vec<Vec<Piece>> {
    if !multi || bag == Bag::default() || cfg.horizon < visible.len() {
        return vec![visible.to_vec()];
    }
    let mut rng = Stream(0x5175_6575_6542_6167);
    let mut out = vec![];
    for _ in 0..cfg.branches * 4 {
        let mut q = visible.to_vec();
        let mut left = bag;
        while q.len() <= cfg.horizon {
            let choices = left.draws().collect::<Vec<_>>();
            let p = choices[rng.below(choices.len() as u64)];
            q.push(p);
            left.reveal(p);
        }
        if !out.contains(&q) {
            out.push(q)
        }
        if out.len() == cfg.branches {
            break;
        }
    }
    out
}
struct Line<S> {
    state: S,
    first: usize,
    cursor: usize,
    gain: i64,
    score: i64,
}
fn extend<S: Clone>(parent: Option<&Line<S>>, moves: &[Edge<S>], out: &mut Vec<Line<S>>) {
    for (i, m) in moves.iter().enumerate() {
        let gain = parent.map_or(0, |p| p.gain).saturating_add(m.gain);
        out.push(Line {
            state: m.state.clone(),
            first: parent.map_or(i, |p| p.first),
            cursor: parent.map_or(0, |p| p.cursor) + m.consumed,
            gain,
            score: gain.saturating_add(m.terrain),
        });
    }
}
fn prune<D: Domain>(game: &D, lines: &mut Vec<Line<D::State>>, width: usize) {
    lines.sort_by_key(|p| Reverse(p.score));
    let mut seen = std::collections::HashSet::new();
    lines.retain(|p| seen.len() < width && seen.insert((p.first, p.cursor, game.key(&p.state))));
}
fn vote<S>(root: &Row<S>, beams: &[Vec<Line<S>>], result: &mut ResultSet, depth: usize) {
    let mut counts = HashMap::<usize, (usize, usize, i128)>::new();
    for beam in beams {
        let mut seen = std::collections::HashSet::new();
        for (rank, line) in beam.iter().enumerate() {
            if seen.insert(line.first) {
                let v = counts.entry(line.first).or_default();
                v.0 += usize::from(rank == 0);
                v.1 += 1;
                v.2 += i128::from(line.score);
            }
        }
    }
    let mut order = counts.into_iter().collect::<Vec<_>>();
    order.sort_by_key(|&(i, v)| (Reverse(v), i));
    if let Some(&(i, _)) = order.first() {
        result.command = Some(root[i].command.clone());
        result.depth = depth;
        result.ranking = order
            .iter()
            .take(5)
            .map(|&(i, (votes, survived, total))| {
                json!({"command":root[i].command,"votes":votes,"survived":survived,
                "mean":(total/survived as i128) as i64})
            })
            .collect();
    }
}
pub(super) fn run<D: Domain>(
    work: &mut Work<'_, D>,
    root: Row<D::State>,
    multi: bool,
) -> ResultSet {
    let req = work.req;
    let cfg = req.settings;
    let queues = futures(&req.visible, req.bag, cfg, multi);
    let branches = queues.len();
    let mut best = ResultSet {
        branches,
        ..Default::default()
    };
    let target = cfg.horizon.min(queues[0].len());
    // With one empty Hold, at most depth+2 draws are needed for
    // depth's expansion. Identical prefix jobs merge before admission.
    let layers = target.saturating_sub(1);
    let shared = req.visible.len().saturating_sub(3).min(layers);
    let per_line = (shared + (layers - shared) * branches).max(1);
    let affordable = ((work.limit - work.used) / per_line).max(1);
    let mut width = if cfg.adaptive {
        cfg.width.min(affordable.min(2))
    } else if branches > 1 {
        cfg.width.min(affordable)
    } else {
        cfg.width
    };
    loop {
        let mut beams: Vec<_> = queues
            .iter()
            .map(|_| {
                let mut lines = vec![];
                extend(None, &root, &mut lines);
                prune(&req.game, &mut lines, width);
                lines
            })
            .collect();
        best.passes += 1;
        if best.depth <= 1 {
            best.width = width;
            vote(&root, &beams, &mut best, 1)
        }
        for depth in 2..=target {
            // An empty Hold may exhaust the preview one lock earlier.
            // Do not score that frontier as a loss against a longer line.
            if beams
                .iter()
                .flatten()
                .any(|line| line.cursor >= queues[0].len())
            {
                break;
            }
            let mut jobs = vec![];
            let mut parents = vec![];
            for (b, lines) in beams.iter().enumerate() {
                for line in lines {
                    jobs.push((&line.state, &queues[b][line.cursor..]));
                    parents.push((b, line));
                }
            }
            if jobs.is_empty() {
                break;
            }
            let Some(rows) = work.batch(&jobs) else {
                return best;
            };
            let mut next: Vec<Vec<_>> = queues.iter().map(|_| vec![]).collect();
            for ((b, parent), moves) in parents.into_iter().zip(rows) {
                extend(Some(parent), &moves, &mut next[b]);
            }
            for lines in &mut next {
                prune(&req.game, lines, width)
            }
            if work.stop.cancelled() {
                return best;
            }
            if next.iter().all(Vec::is_empty) {
                break;
            }
            beams = next;
            if depth >= best.depth {
                best.width = width;
                best.sampled = beams.iter().flatten().any(|p| p.cursor > req.visible.len());
                vote(&root, &beams, &mut best, depth)
            }
        }
        if !cfg.adaptive || width >= cfg.width || target == 1 || work.stop.cancelled() {
            break;
        }
        width = (width * 2).min(cfg.width);
    }
    best
}
