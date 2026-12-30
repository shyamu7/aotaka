//! Extra tactical scoring in configured matches. Do not invent an opponent
//! action, clock or draw when comparing two candidate continuations.
use super::control::matches;
use super::{Position, Search, Turn};
use aotaka_engine::{
    Piece, Spin, resources,
    strategy::{Comparison, PcOrder, Previous},
};

pub(super) fn compare(
    pos: &Position,
    q: &[Piece],
    cfg: Search,
    control: &super::control::Control,
    ready: Option<Vec<Vec<resources::PcStep>>>,
) -> (Option<Vec<resources::PcStep>>, Comparison) {
    let routes =
        ready.unwrap_or_else(|| resources::pc_routes(&pos.field.board, pos.hold, q, cfg.depth, 8));
    let order = control.order();
    order.choose(routes, |route| {
        if !control.permitted_pc(pos, route) {
            return None;
        }
        let mut p = pos.clone();
        let mut cursor = 0;
        let mut raw = 0;
        for step in route {
            let mut best = None;
            p.successors(&q[cursor..], cfg, |next, t| {
                if !matches(&step.hint, &t)
                    || step.board != next.field.board
                    || step.held != next.hold
                    || cursor + t.consumed != step.cursor
                {
                    return;
                }
                let attack = t.outcome.raw.iter().sum::<u64>();
                let key = if order == PcOrder::Attack {
                    (u64::MAX - attack, u64::from(t.frame))
                } else {
                    (u64::from(t.frame), u64::MAX - attack)
                };
                if best.as_ref().is_none_or(|(k, _, _)| key < *k) {
                    best = Some((key, next, attack));
                }
            });
            let (_, next, attack) = best?;
            raw += attack;
            p = next;
            cursor = step.cursor;
        }
        (p.field.board == Default::default()).then_some((u64::from(p.frame - pos.frame), raw))
    })
}

pub(super) fn history(t: &Turn, after: &Position) -> Previous {
    let lock = t.landing.lock;
    let difficult = lock.lines > 0 && t.outcome.b2b.is_some();
    Previous {
        difficult,
        setup: difficult
            && (lock.spin() == Spin::Mini || lock.spin() == Spin::Full && lock.lines == 1),
        received: lock.lines == 0
            && !t.outcome.risen.is_empty()
            && after.field.board.0[3..7].iter().all(|v| *v < 1 << 15),
    }
}
