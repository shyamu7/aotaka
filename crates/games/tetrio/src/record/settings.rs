//! Human-readable, bounded settings common to fresh runs and checked records.
use crate::{
    battle::Future,
    planner::{Pace, Policy, Projection, Search, Selection},
};
use serde_json::{Value, json};

#[derive(Clone)]
pub struct Settings {
    pub(super) seed: u32,
    pub(super) limit: u32,
    pub(super) names: [String; 2],
    pub(super) configs: [Search; 2],
    pub(super) modes: [Selection; 2],
    pub(super) budget: u64,
    pub(super) blind: bool,
    pub(super) future: Option<Future>,
}

pub(super) fn strategy(name: &str) -> Result<(Policy, Selection, Projection), String> {
    let (name, projection) = name.split_once('@').unwrap_or((name, "frame"));
    let projection = match projection {
        "frame" => Projection::Frame,
        "sample" => Projection::Sample,
        "median" => Projection::Median,
        _ => return Err(format!("unknown S2 projection {projection}")),
    };
    let (policy, mode) = name.split_once(':').unwrap_or((name, "base"));
    let policy = match policy {
        "immediate" => Policy::Immediate,
        "surge" => Policy::Surge,
        "free" => Policy::Free,
        "tactical" => Policy::Tactical,
        "triple" => Policy::Triple,
        _ => return Err(format!("unknown S2 policy {policy}")),
    };
    let mode = match mode {
        "base" => Selection::Base,
        "lanes" => Selection::Lanes,
        "bank" => Selection::Bank,
        "release" => Selection::Release,
        "dig" => Selection::Dig,
        "timing" => Selection::Timing,
        "cadence" => Selection::Cadence,
        "shelter" => Selection::Shelter,
        "horizon" => Selection::Horizon,
        "roof" => Selection::Roof,
        "allspin" => Selection::AllSpin,
        "horizon16" => Selection::EarlyHorizon,
        "swift" => Selection::Swift,
        "steady" => Selection::Steady,
        _ => return Err(format!("unknown S2 selection {mode}")),
    };
    Ok((policy, mode, projection))
}

impl Settings {
    pub(super) fn header(&self) -> Value {
        let [a, b] = self.configs;
        let mut settings = json!({"seed":self.seed,"limit":self.limit,"styles":self.names,
        "pps":[a.pace.pps(), b.pace.pps()],"workers":a.workers,"width":a.width,
        "depth":a.depth,"budget_us":self.budget,"blind":self.blind,
        "future":self.future.map(|f| [f.frame, f.seed])});
        if b.pace.phase() != 0 {
            settings["phase_frames"] = json!(b.pace.phase());
        }
        if a.pace.is_average() || b.pace.is_average() {
            settings["average"] = json!(self.configs.map(|c| c.pace.is_average()));
        }
        settings
    }

    pub fn read(v: &Value) -> Result<Self, String> {
        let names: [String; 2] =
            serde_json::from_value(v["styles"].clone()).map_err(|_| "invalid styles")?;
        let pps: [Option<f64>; 2] =
            serde_json::from_value(v["pps"].clone()).map_err(|_| "invalid rates")?;
        let average: [bool; 2] = v
            .get("average")
            .map(|a| serde_json::from_value(a.clone()))
            .transpose()
            .map_err(|_| "invalid pacing modes")?
            .unwrap_or_default();
        let num = |k: &str| -> Result<u32, String> {
            v[k].as_u64()
                .and_then(|x| x.try_into().ok())
                .ok_or_else(|| format!("invalid {k}"))
        };
        let seed = num("seed")?;
        let limit = num("limit")?;
        let workers = num("workers")? as usize;
        let width = num("width")? as usize;
        let depth = num("depth")? as usize;
        let budget = u64::from(num("budget_us")?);
        let blind = v["blind"].as_bool().ok_or("invalid visibility")?;
        if !(1..=108000).contains(&limit)
            || !(1..=8).contains(&workers)
            || !(1..=256).contains(&width)
            || !(1..=6).contains(&depth)
        {
            return Err("expected frames 1..108000, workers 1..8, width 1..256, depth 1..6".into());
        }
        let mut configs = [Search {
            width,
            depth,
            workers,
            ..Default::default()
        }; 2];
        let mut modes = [Selection::Base; 2];
        for i in 0..2 {
            // A replay needs only the movement clock for external decisions.
            // Do not accept an executable or a path in the record itself.
            if names[i] != "tbp" {
                (configs[i].policy, modes[i], configs[i].projection) = strategy(&names[i])?;
            }
            if let Some(rate) = pps[i] {
                configs[i].pace = Pace::new(rate)?;
            }
            if average[i] {
                configs[i].pace = configs[i].pace.with_average()?;
            }
        }
        if v.get("phase_frames").is_some() {
            configs[1].pace = configs[1].pace.with_phase(num("phase_frames")?)?;
        }
        let future = serde_json::from_value::<Option<[u32; 2]>>(v["future"].clone())
            .map_err(|_| "invalid future")?
            .map(|[frame, seed]| Future { frame, seed });
        Ok(Self {
            seed,
            limit,
            names,
            configs,
            modes,
            budget,
            blind,
            future,
        })
    }
}
