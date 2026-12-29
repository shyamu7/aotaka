//! Audit a two-placement setup. Labels from later records are read by the
//! observer only. The search gets the earlier board, queue and clock.
use super::{field, observed, piece};
use serde_json::{Value, json};
use tetrisbot::{
    Piece, Spin,
    games::tetrio::{
        Duel,
        planner::{Pace, Policy, Position, Search, SearchObserver, Selection, Turn},
    },
};

struct Label {
    piece: Piece,
    hold: bool,
    cells: [(u8, u8); 4],
    lines: u8,
    spin: Spin,
}

impl Label {
    fn read(m: &Value) -> Self {
        let piece = piece(m["piece"].as_str().unwrap());
        let lock = observed(m, piece);
        let mut cells: [(u8, u8); 4] = serde_json::from_value(m["cells"].clone()).unwrap();
        cells.sort_unstable();
        Self {
            piece,
            hold: m["swap"].as_bool().unwrap(),
            cells,
            lines: lock.lines,
            spin: lock.spin(),
        }
    }

    fn matches(&self, t: &Turn) -> bool {
        let mut c = t.landing.cells;
        c.sort_unstable();
        self.piece == t.piece
            && self.hold == t.hold
            && self.cells == c
            && self.lines == t.landing.lock.lines
            && (self.lines == 0 || self.spin == t.landing.lock.spin())
    }
}

#[derive(Default)]
struct Evidence {
    seen: [u32; 3],
    rank: [Option<u32>; 3],
    kept: [bool; 3],
    turns: Vec<Turn>,
}

struct Trace<'a> {
    labels: &'a [Label],
    evidence: Evidence,
}

impl SearchObserver for Trace<'_> {
    fn begin(&mut self) {
        self.evidence = Evidence::default();
    }

    fn candidate(&mut self, prefix: &[Turn], t: &Turn, _: i64, kept: bool) {
        let i = prefix.len();
        let e = &mut self.evidence;
        if !kept {
            e.seen[i] += 1;
        }
        // At layer three, measure survival of any continuation of the
        // same first two placements, regardless of the actual third move.
        if !prefix.iter().zip(self.labels).all(|(p, l)| l.matches(p))
            || (i < 2 && !self.labels[i].matches(t))
        {
            return;
        }
        if kept {
            e.kept[i] = true;
        } else {
            e.rank[i].get_or_insert(e.seen[i]);
        }
    }

    fn chosen(&mut self, turns: &[Turn]) {
        self.evidence.turns = turns.to_vec();
    }
}

fn plan(pos: &Position, q: &[Piece], cfg: Search, mode: Selection, labels: &[Label]) -> Value {
    let mut trace = Trace {
        labels,
        evidence: Evidence::default(),
    };
    let result = pos.decide_observed(q, cfg, mode, None, Some(&mut trace));
    assert_eq!(result.depth, 3);
    let e = trace.evidence;
    let mut prefix = 0;
    let mut cursor = 0;
    let mut check = pos.clone();
    let mut route = Vec::new();
    for (i, t) in e.turns.iter().enumerate() {
        let m = &t.landing;
        assert_eq!(
            check.play_path(&q[cursor..], t.hold, &m.path, cfg).as_ref(),
            Some(t)
        );
        cursor += t.consumed;
        if prefix == i && labels.get(i).is_some_and(|label| label.matches(t)) {
            prefix += 1;
        }
        route.push(json!({
            "piece": format!("{:?}",t.piece), "hold":t.hold, "path":m.path, "frame":t.frame,
            "cells":m.cells, "lines":m.lock.lines, "dig":m.lock.garbage_lines,
            "spin":format!("{:?}",m.lock.spin()), "raw":t.outcome.raw, "btb":t.outcome.b2b,
            "holes":m.after.board.0.iter().map(|c|64-c.leading_zeros()-c.count_ones()).sum::<u32>()
        }));
    }
    json!({"rank":e.rank,"kept":e.kept,"prefix":prefix,"route":route})
}

pub(super) fn compare(moves: &[Value], duel: &Duel, last_clear: bool, pace: Pace) -> Option<Value> {
    let m = &moves[0];
    let next = moves.get(1)?;
    if m["lines"] != 0
        || m["risen"] != 0
        || m["incoming"] != 0
        || m["board"].as_array()?.len() > 12
        || next["piece"] == "T"
        || next["lines"] == 0
        || next["spin"] == "none"
    {
        return None;
    }
    let initial = field(&m["board"]);
    let labels: Vec<_> = moves.iter().take(3).map(Label::read).collect();
    if labels[1]
        .cells
        .iter()
        .any(|&(x, y)| initial.board.0[usize::from(x)] & (2_u64 << y) != 0)
    {
        return None;
    }
    let pos = Position {
        field: initial,
        duel: duel.clone(),
        hold: m["held"].as_str().map(piece),
        frame: u32::try_from(m["frame"].as_u64()?).unwrap(),
        last_clear,
        revealed: None,
    };
    let visible = m["visible"].as_str()?;
    assert_eq!(visible.len(), 6);
    let q: Vec<_> = (0..6).map(|i| piece(&visible[i..=i])).collect();
    let cfg = Search {
        pace,
        policy: Policy::Free,
        width: 8,
        depth: 3,
        workers: 1,
        ..Search::default()
    };
    let inspect = |mode| plan(&pos, &q, cfg, mode, &labels);
    Some(
        json!({"pps":pace.pps(), "average":pace.is_average(), "start":pos.frame, "next_pending":next["incoming"],
        "base":inspect(Selection::Horizon), "roof":inspect(Selection::Roof),
        "allspin":inspect(Selection::AllSpin)}),
    )
}
