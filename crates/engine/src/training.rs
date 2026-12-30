//! Local fixed-work traces. As in s2-bot-lab's convert.rs, index only moves
//! backed by a reachable witness. Here the key is a complete executable input
//! (including Hold). Distinct paths may have different frame costs.
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Debug, Default)]
pub struct Roots {
    entries: BTreeMap<String, (u32, Option<(i64, i64)>)>,
    immediate: BTreeMap<String, i64>,
    merged: usize,
    unmapped: usize,
}

impl Roots {
    pub fn insert(
        &mut self,
        input: String,
        visits: u32,
        score: Option<(i64, i64)>,
        immediate: i64,
    ) {
        use std::collections::btree_map::Entry;
        self.immediate.insert(input.clone(), immediate);
        match self.entries.entry(input) {
            Entry::Vacant(v) => {
                v.insert((visits, score));
            }
            Entry::Occupied(mut v) => {
                self.merged += 1;
                let (n, s) = v.get_mut();
                *n += visits;
                *s = (*s).max(score);
            }
        }
    }

    /// Discard older scores, retaining cumulative visits in this width pass.
    /// A root pruned before the final layer has no comparable score.
    pub fn layer(&mut self, children: impl Iterator<Item = (String, (i64, i64))>) {
        for (_, s) in self.entries.values_mut() {
            *s = None;
        }
        for (input, value) in children {
            if let Some((n, s)) = self.entries.get_mut(&input) {
                *n += 1;
                *s = (*s).max(Some(value));
            } else {
                self.unmapped += 1;
            }
        }
    }

    pub fn report(
        &self,
        chosen: &str,
        score: (i64, i64),
        features: Value,
        depth: usize,
        truncated: bool,
    ) -> Option<Value> {
        let selected = self.entries.keys().position(|input| input == chosen)?;
        self.entries[chosen].1?;
        let candidates: Vec<_> = self
            .entries
            .iter()
            .enumerate()
            .map(|(index, (input, (visits, best)))| {
                // A tactical selector may legitimately select a lower-scoring
                // sibling. Keep the exact chosen continuation's score.
                let value = if index == selected {
                    Some(score)
                } else {
                    *best
                };
                json!({"index":index,"input":input,"score":value.map(|v|v.0),"visits":visits,
                       "immediate":self.immediate[input],"hold":input.starts_with('S'),"gain":value.map(|v|v.1),
                       "position":value.map(|(total,gain)|total-gain)})
            })
            .collect();
        Some(
            json!({"schema_version":1,"depth":depth,"truncated":truncated,
            "merged":self.merged,"unmapped":self.unmapped,"selected":selected,
            "candidates":candidates,"features":features,"score_unit":"native_integer","scale":1}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_legal_inputs_get_indices_and_only_final_layer_gets_scores() {
        let mut roots = Roots::default();
        for key in ["SH", "PH", "PH", "PLH"] {
            roots.insert(key.to_string(), 0, None, 1)
        }
        roots.layer(
            [
                ("SH".into(), (2, 1)),
                ("PH".into(), (1, 2)),
                ("PLH".into(), (4, 0)),
            ]
            .into_iter(),
        );
        roots.layer(
            [
                ("SH".into(), (8, 2)),
                ("SH".into(), (7, 3)),
                ("PH".into(), (-2, 4)),
                ("bad".into(), (1, 0)),
            ]
            .into_iter(),
        );
        assert!(roots.report("PLH", (4, 0), Value::Null, 2, false).is_none());
        let trace = roots.report("SH", (7, 3), Value::Null, 2, false).unwrap();
        assert_eq!(trace["merged"], 1);
        assert_eq!(trace["unmapped"], 1);
        assert_eq!(trace["selected"], 2);
        assert_eq!(trace["candidates"][2]["immediate"], 1);
        assert_eq!(trace["candidates"][1]["score"], Value::Null);
        assert_eq!(trace["candidates"][2]["visits"], 3);
        assert_eq!(trace["candidates"][2]["score"], 7);
        assert_eq!(trace["candidates"][2]["gain"], 3);
        assert_eq!(trace["candidates"][2]["position"], 4);
        assert_eq!(trace["candidates"][2]["hold"], true);
        assert_eq!(trace["candidates"][0]["position"], -6);
        assert!(trace["candidates"][1]["gain"].is_null());
    }
}
