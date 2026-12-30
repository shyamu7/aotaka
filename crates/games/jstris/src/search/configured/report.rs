//! Explain the completed pass using the commands that will actually be issued.
use super::{Published, Root};
use serde_json::{Value, json};

impl Published {
    pub(super) fn reason(&self, fallback: bool, forced: bool, requested: bool) -> &'static str {
        match () {
            _ if fallback => "deadline_reserve",
            _ if forced => "force",
            _ if requested => "no_safe_proof",
            _ if self.explored => "exploration",
            _ if self.changed => "decision",
            _ if self.selected.first != self.ordinary.first => "prefer_tie",
            _ => "ordinary",
        }
    }
}

pub(super) fn decision_report(
    mut d: Value,
    actions: &[Root],
    suppressed_wide: bool,
    suppressed_opening: bool,
) -> Value {
    // Rank is local to the completed pass. Root indexes the actual
    // command, including any equivalent ergonomic refinement above.
    if let Some(rows) = d
        .pointer_mut("/adaptive/rows")
        .and_then(Value::as_array_mut)
    {
        for row in rows {
            let root = row["root"].as_u64().expect("ranked root");
            row["input"] = json!(actions[root as usize].input.command());
        }
    }
    d["suppressed_wide"] = json!(suppressed_wide);
    d["suppressed_opening"] = json!(suppressed_opening);
    d
}
