use super::*;
use aotaka_engine::resources::PcStep;

fn request(v: &View, queue: &[Piece], horizon: usize, allow_dpc: bool) -> resources::PcRequest {
    let r = resources::PcRequest::new(
        &v.board,
        v.held,
        queue,
        super::after_queue(v, queue),
        horizon,
        8,
        allow_dpc,
    );
    match v.rotations {
        moves::Rotations::Quarter => r,
        moves::Rotations::Jstris180 => r.jstris180(),
    }
}

pub(super) fn prefetch(ctx: &Turn<'_>, queue: &[Piece], depth: usize) -> Option<resources::PcTask> {
    let workers = ctx.progress.pc_workers;
    if workers < 2
        || !ctx.policy.offline
        || !ctx.pc
        || !ctx.extra_resources()
        || !ctx.policy.strategy.pc_chain
        || !ctx.policy.pc.allow_continuation
        || ctx.me.due() > 0
        || !ctx.me.delayed.is_empty()
        || ctx.policy.strategy.pc_reuse && ctx.progress.pc_tail.is_some()
    {
        return None;
    }
    request(ctx.me, queue, ctx.pc_horizon(depth), ctx.allow_dpc())
        .expectimax(ctx.policy.strategy.pc_expectimax)
        .four_line(
            ctx.policy.strategy.pc_four_line,
            ctx.policy.strategy.pc_samples,
        )
        .launch(workers)
}

/// Rebuild a continuous line of legal commands before using its cost or attack.
/// PCF coordinates are never themselves an input path.
pub(super) fn compare(
    v: &View,
    queue: &[Piece],
    horizon: usize,
    strategy: &aotaka_engine::strategy::Strategy,
    chain: bool,
    allow_dpc: bool,
    task: Option<resources::PcTask>,
) -> (Option<Vec<PcStep>>, Comparison, Vec<resources::FourLine>) {
    let (routes, plans) = if chain {
        // The sole possible seventh piece was appended at the root. Its
        // draw consumes the end of the current bag, not an unknown supply.
        request(v, queue, horizon, allow_dpc)
            .expectimax(strategy.pc_expectimax)
            .four_line(strategy.pc_four_line, strategy.pc_samples)
            .advice(task)
    } else {
        (
            resources::pc_routes(&v.board, v.held, queue, horizon, 8),
            vec![],
        )
    };
    let order = strategy.pc_order;
    let (route, comparison) = order.choose(routes, |route| {
        let mut s = State {
            board: v.board,
            held: v.held,
            chain: v.chain,
            cursor: 0,
            pending: 0,
        };
        let (mut cost, mut raw) = (0, 0);
        for step in route {
            let h = &step.hint;
            let (_, draw, _, _) = choices(s, queue)
                .find(|&(hold, _, piece, _)| hold == h.hold && piece == h.piece)?;
            let (result, inputs) = v
                .rotations
                .generate(&s.board, h.piece)
                .into_iter()
                .filter(|m| m.cells == h.cells)
                .map(|m| {
                    (
                        simulation::lock(draw, &m.cells, m.spin, 0, 0),
                        m.path.len() as u64 + u64::from(h.hold),
                    )
                })
                .min_by_key(|(r, n)| match order {
                    PcOrder::Attack => (u64::from(u8::MAX - r.attack.total()), *n),
                    _ => (*n, u64::from(u8::MAX - r.attack.total())),
                })?;
            s = result.after;
            if (s.board, s.held, s.cursor) != (step.board, step.held, step.cursor)
                || blocked_at_height(&s, 0, queue.get(s.cursor).copied())
            {
                return None;
            }
            cost += inputs;
            raw += u64::from(result.attack.total());
        }
        (s.board == Board::default()).then_some((cost, raw))
    });
    (route, comparison, plans)
}
