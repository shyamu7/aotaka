//! Retain only the parent links and geometry of beam survivors. Re-project
//! the published witness, never concatenate independently ranked moves.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Leg {
    pub plan: aotaka_engine::campaign::Plan,
    pub parent: u8,
    pub hold: bool,
    pub cells: [(u8, u8); 4],
    pub spin: Spin,
}

#[derive(Default)]
pub(super) struct Paths(Vec<Vec<Leg>>);

impl Paths {
    pub fn retain(&mut self, parents: &[Branch]) {
        self.0.push(
            parents
                .iter()
                .map(|b| b.leg.expect("non-root branch"))
                .collect(),
        );
    }

    pub fn first(&self, b: &Branch) -> (u32, aotaka_engine::campaign::Plan) {
        let mut leg = b.leg.as_ref().expect("non-root branch");
        for layer in self.0.iter().rev() {
            leg = &layer[usize::from(leg.parent)];
        }
        (self.0.len() as u32 + 1, leg.plan)
    }

    pub fn route(&self, selected: Branch) -> Vec<Leg> {
        let mut path = Vec::with_capacity(self.0.len() + 1);
        let mut current = selected.leg.expect("selected branch");
        path.push(current);
        for layer in self.0.iter().rev() {
            current = layer[usize::from(current.parent)];
            path.push(current);
        }
        path.reverse();
        path
    }
}

pub(super) fn steps(
    ctx: &Turn<'_>,
    mut state: State,
    queue: &[Piece],
    mut garbage: u64,
    path: &[Leg],
) -> Vec<Value> {
    let mut steps = Vec::with_capacity(path.len());
    let mut risen = 0;
    for (ply, leg) in path.iter().enumerate() {
        let (_, drawn, piece, _) = choices(state, queue)
            .find(|(hold, ..)| *hold == leg.hold)
            .expect("selected edge must use a visible draw");
        let outcome = simulation::lock(drawn, &leg.cells, leg.spin, ctx.deferred(ply), risen);
        let lock = ScoredLock::new(piece, leg.spin, &outcome);
        // Positions refer to the real floor. The projected board omits
        // unknown garbage holes, with its height offset given separately.
        let cells = leg.cells.map(|(x, y)| (x, y + risen));
        risen += outcome.rise as u8;
        state = outcome.after;
        steps.push(json!({
            "piece":format!("{piece:?}"),"hold":leg.hold,"cells":cells,
            "spin":format!("{:?}", leg.spin).to_ascii_lowercase(),
            "lines":lock.lines,"dig":(garbage & outcome.rows).count_ones(),
            "pc":lock.pc,"raw":lock.raw,"sent":lock.sent(),"cancelled":lock.cancelled,
            "rise":lock.rise,"virtual_rise":risen,"board":state.board.0,
            "streak":state.chain.streak
        }));
        garbage = remaining_garbage(garbage, outcome.rows);
    }
    steps
}
