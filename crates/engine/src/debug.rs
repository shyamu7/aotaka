//! Public, post-selection diagnostics. No predicted line is referee evidence.
use serde_json::{Value, json};

/// KasugAI aim.rs separates intended play from available consecutive clears.
/// Here both are bounded by actually searched, visible continuations.
pub fn plan(source: &str, steps: Vec<Value>, available: u32) -> Value {
    let prefix = steps
        .iter()
        .take_while(|s| s["lines"].as_u64().unwrap_or(0) > 0)
        .count() as u32;
    let near = &steps[..steps.len().min(3)];
    let pc = steps.iter().position(|s| s["pc"] == true).map(|i| i + 1);
    let aim = if pc.is_some() {
        "pc"
    } else if source == "book" {
        "book"
    } else if near.iter().any(|s| s["dig"].as_u64().unwrap_or(0) > 0) {
        "dig"
    } else if prefix >= 2 {
        "chain"
    } else if near.iter().any(|s| s["sent"].as_u64().unwrap_or(0) > 0) {
        "attack"
    } else if near.iter().any(|s| s["lines"].as_u64().unwrap_or(0) > 0) {
        "clear"
    } else {
        "build"
    };
    json!({"source":source,"aim":aim,"target":prefix,"available":available.max(prefix),
           "pc_at":pc,"steps":steps})
}

/// Count admitted search work within one seat's unconfirmed input interval.
/// A cached answer is an observation, never another expansion.
#[derive(Clone, Debug, Default)]
pub struct Interval {
    unit: String,
    workers: usize,
    samples: u64,
    work: u64,
    cache_hits: u64,
    elapsed_us: Option<u64>,
}
impl Interval {
    pub fn sample(
        &mut self,
        unit: &str,
        workers: usize,
        work: u64,
        elapsed_us: Option<u64>,
        cached: bool,
    ) -> Value {
        if self.unit != unit || self.workers != workers {
            *self = Self {
                unit: unit.into(),
                workers,
                elapsed_us: Some(0),
                ..Self::default()
            };
        }
        if cached {
            self.cache_hits += 1;
        } else {
            self.samples += 1;
            self.work = self.work.saturating_add(work);
            self.elapsed_us = self
                .elapsed_us
                .zip(elapsed_us)
                .and_then(|(a, b)| a.checked_add(b));
        }
        self.report()
    }

    pub fn report(&self) -> Value {
        let nps = self
            .elapsed_us
            .filter(|&t| t > 0)
            .map(|t| self.work as f64 * 1e6 / t as f64);
        json!({"unit":self.unit,"workers":self.workers,"samples":self.samples,
            "work":self.work,"cache_hits":self.cache_hits,"elapsed_us":self.elapsed_us,"nps":nps})
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod journal;
#[cfg(not(target_arch = "wasm32"))]
pub use journal::{enabled, event, start};

#[cfg(target_arch = "wasm32")]
pub fn event(_: &str, _: Value) {}
#[cfg(target_arch = "wasm32")]
pub fn enabled() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn work_is_never_mixed_across_units_or_cached_responses() {
        let mut log = Interval::default();
        log.sample("beam_parents", 1, 3, Some(200), false);
        log.sample("beam_parents", 1, 3, Some(200), true);
        let a = log.sample("beam_parents", 1, 1, Some(200), false);
        assert_eq!(a["work"], 4);
        assert_eq!(a["samples"], 2);
        assert_eq!(a["cache_hits"], 1);
        assert_eq!(a["nps"], 10000.);
        assert!(log.sample("beam_parents", 1, 1, None, false)["nps"].is_null());
        let b = log.sample("roots", 2, 2, Some(0), false);
        assert_eq!(b["work"], 2);
        assert!(b["nps"].is_null());
    }
    #[test]
    fn planned_prefix_is_distinct_from_other_branches() {
        let p = plan(
            "ordinary",
            vec![
                json!({"lines":1,"dig":1}),
                json!({"lines":0}),
                json!({"lines":2}),
            ],
            3,
        );
        assert_eq!(p["aim"], "dig");
        assert_eq!(p["target"], 1);
        assert_eq!(p["available"], 3);
    }
}
