//! Optional evidence from the actual search, separate from verified lock events.
use super::{Value, json};
use crate::{
    Spin,
    planner::{SearchObserver, Turn},
};
use std::collections::BTreeMap;

#[derive(Default)]
pub(crate) struct Routes {
    attempts: usize,
    layers: Vec<[Stage; 2]>,
    chosen: Vec<Value>,
}

#[derive(Default)]
struct Stage {
    total: usize,
    dig: usize,
    ren: usize,
    // Each entry counts one edge, not one distinct board or input.
    rotations: BTreeMap<char, [usize; 4]>,
    witnesses: BTreeMap<(char, bool, bool), Value>,
    // How far did each first move survive? The score is the maximum at
    // this depth, independent of any later protected-slot reordering.
    by_first: BTreeMap<String, (usize, i64)>,
    root: Vec<Value>,
}

fn input(t: &Turn) -> String {
    format!("{}{}", if t.hold { 'S' } else { 'P' }, t.landing.path)
}

fn detail(t: &Turn) -> Value {
    let m = &t.landing;
    let out = &t.outcome;
    json!({
        "input":input(t),"piece":format!("{:?}", t.piece),"frame":t.frame,
        "cells":m.cells,"rotation":m.rotation_input.map(|v|v.0),
        "kick":m.rotation_input.map(|v|v.1),"spin":format!("{:?}", m.lock.spin()),
        "lines":m.lock.lines,"dig":m.lock.garbage_lines,"combo":out.combo,
        "released":out.released,"raw":out.raw,"sent":out.sent,"cancelled":out.cancelled,
    })
}

/// A projection excludes future opponent locks. Its sent amount may be
/// crossed or cancelled differently by the actual simultaneous settlement.
pub(crate) fn plan_step(t: &Turn) -> Value {
    let mut step = detail(t);
    step["hold"] = json!(t.hold);
    step["pc"] = json!(t.landing.lock.perfect_clear);
    step["raw"] = json!(t.outcome.raw.iter().sum::<u64>());
    step["sent"] = json!(t.outcome.sent.iter().sum::<u64>());
    step["rise"] = json!(t.outcome.risen.iter().map(|p| p.lines).sum::<u64>());
    step["b2b"] = json!(t.outcome.b2b);
    step["before_rise"] = json!(t.landing.after.board.0);
    step
}

impl Stage {
    fn summary(&self) -> Value {
        let rotations: BTreeMap<_, _> = self
            .rotations
            .iter()
            .map(|(key, [all, dig, ren, both])| {
                (
                    *key,
                    json!({"clears":all,"dig":dig,"ren":ren,"dig_ren":both}),
                )
            })
            .collect();
        let by_first: BTreeMap<_, _> = self
            .by_first
            .iter()
            .map(|(input, (n, best))| (input, json!({"count":n, "best_score":best})))
            .collect();
        json!({"total":self.total,"dig":self.dig,"ren":self.ren,"by_first":by_first,
            "spin_clears":rotations,"witnesses":self.witnesses.values().collect::<Vec<_>>()})
    }
}

impl SearchObserver for Routes {
    fn begin(&mut self) {
        self.attempts += 1;
        self.layers.clear();
        self.chosen.clear();
    }

    fn candidate(&mut self, prefix: &[Turn], t: &Turn, score: i64, kept: bool) {
        let ply = prefix.len();
        if self.layers.len() <= ply {
            self.layers.resize_with(ply + 1, Default::default);
        }
        let stage = &mut self.layers[ply][usize::from(kept)];
        let dig = t.landing.lock.garbage_lines > 0;
        let ren = t.outcome.combo.is_some_and(|n| n > 0);
        stage.total += 1;
        stage.dig += usize::from(dig);
        stage.ren += usize::from(ren);
        if let Some(first) = prefix.first() {
            let entry = stage.by_first.entry(input(first)).or_insert((0, score));
            entry.0 += 1;
            entry.1 = entry.1.max(score);
        } else {
            let mut first = detail(t);
            first["score"] = json!(score);
            stage.root.push(first);
        }
        if t.landing.lock.lines == 0 || t.landing.lock.spin() == Spin::None {
            return;
        }
        let (key, _) = t.landing.rotation_input.expect("spin has a rotation");
        let counts = stage.rotations.entry(key).or_default();
        counts[0] += 1;
        counts[1] += usize::from(dig);
        counts[2] += usize::from(ren);
        counts[3] += usize::from(dig && ren);
        // Bound output even at maximum beam width. Include every input from
        // the root to the first example of each rotation / dig / REN class.
        if ply > 0 && (dig || ren) {
            stage.witnesses.entry((key, dig, ren)).or_insert_with(|| {
                let mut v = detail(t);
                v["prefix"] = json!(prefix.iter().map(input).collect::<Vec<_>>());
                v["score"] = json!(score);
                v
            });
        }
    }

    fn chosen(&mut self, turns: &[Turn]) {
        self.chosen = turns.iter().map(detail).collect();
    }
}

impl Routes {
    pub(crate) fn report(self) -> Value {
        let layers: Vec<_> = self
            .layers
            .iter()
            .map(|[all, kept]| json!({"generated":all.summary(),"kept":kept.summary()}))
            .collect();
        let [generated, kept] = self.layers.into_iter().next().unwrap_or_default();
        json!({"attempts":self.attempts,"root":generated.root,"kept_root":kept.root,
            "layers":layers,"chosen":self.chosen})
    }
}
