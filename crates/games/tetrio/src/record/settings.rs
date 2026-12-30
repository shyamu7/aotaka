//! Human-readable, bounded settings common to fresh runs and checked records.
use crate::{
    battle::Future,
    planner::{Pace, Policy, Projection, Search, Selection},
};
use aotaka_engine::policy::{Policy as Seat, Rules};
use serde_json::{Value, json};

#[derive(Clone)]
pub struct Settings {
    season: crate::Season,
    pub(super) seed: u32,
    pub(super) limit: u32,
    pub(super) names: [String; 2],
    pub(super) configs: [Search; 2],
    pub(super) modes: [Selection; 2],
    pub(super) budget: u64,
    pub(super) blind: bool,
    pub(super) future: Option<Future>,
    pub(crate) policies: Option<[Seat; 2]>,
    book_sha256: Option<String>,
}

pub(crate) fn strategy(name: &str) -> Result<(Policy, Selection, Projection), String> {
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
    pub(super) fn season(&self) -> crate::Season {
        self.season
    }

    pub(super) fn blind_at(&self, side: usize) -> bool {
        self.policies
            .as_ref()
            .map_or(self.blind, |p| !p[side].binding().opponent)
    }

    pub(super) fn meter_at(&self, side: usize) -> bool {
        self.policies
            .as_ref()
            .is_none_or(|p| p[side].binding().meter)
    }

    /// Rebind only the seat being inspected. An external seat's recorded
    /// policy describes the host, not the strategy that produced its action.
    pub(super) fn probe_style(&mut self, side: usize, style: Option<&str>) -> Result<(), String> {
        let external = self.names[side] == "tbp";
        let Some(name) = style else {
            return if external {
                Err("probe needs an explicit local strategy for a tbp seat".into())
            } else {
                Ok(())
            };
        };
        let cfg = &mut self.configs[side];
        if let Some(seats) = &mut self.policies {
            if !external {
                return Err("configured probe keeps the recorded seat policy".into());
            }
            let host = &seats[side];
            let mut local = crate::configured::defaults(name, host.rules)?;
            local.offline = host.offline;
            local.visibility = host.visibility;
            local.opponent.enabled = host.binding().opponent;
            local.search.width = cfg.width;
            local.search.depth = cfg.depth;
            local.search.max_expansions = host.search.max_expansions;
            local.search.budget_us = 0;
            crate::configured::validate(&local)?;
            self.modes[side] = crate::configured::bind(&local, cfg)?;
            seats[side] = local;
        } else {
            if self.season == crate::Season::S1 {
                crate::configured::defaults(name, Rules::TetrioS1)?;
            }
            (cfg.policy, self.modes[side], cfg.projection) = strategy(name)?;
        }
        Ok(())
    }

    pub(super) fn header(&self) -> Value {
        let [a, b] = self.configs;
        let mut settings = json!({"seed":self.seed,"limit":self.limit,"styles":self.names,
        "pps":[a.pace.pps(), b.pace.pps()],"workers":a.workers,"width":a.width,
        "depth":a.depth,"budget_us":self.budget,"blind":self.blind,
        "future":self.future.map(|f| [f.frame, f.seed])});
        if self.season == crate::Season::S1 || self.policies.is_some() {
            settings["rules"] = match self.season() {
                crate::Season::S1 => json!("tetrio-s1"),
                crate::Season::S2 => json!("tetrio-s2"),
            };
        }
        if let Some(seats) = &self.policies {
            settings["policies"] = json!(seats);
            if let Some(id) = &self.book_sha256 {
                settings["book_sha256"] = json!(id);
            }
        }
        if b.pace.phase() != 0 {
            settings["phase_frames"] = json!(b.pace.phase());
        }
        if a.pace.is_average() || b.pace.is_average() {
            settings["average"] = json!(self.configs.map(|c| c.pace.is_average()));
        }
        settings
    }

    pub fn read(v: &Value) -> Result<Self, String> {
        Self::parse(v, false)
    }

    pub(super) fn for_replay(v: &Value) -> Result<Self, String> {
        Self::parse(v, true)
    }

    pub(super) fn check_resources(&self) -> Result<(), String> {
        if let Some(policies) = &self.policies {
            if policies.iter().any(|p| p.tactics.opening.enabled())
                && self.book_sha256.as_deref() != Some(aotaka_engine::resources::BOOK_SHA256)
            {
                return Err("定式库与记录不一致，仍可重放，重新搜索需使用录制时的资源".into());
            }
            for p in policies {
                crate::configured::validate(p)?;
            }
        }
        Ok(())
    }

    fn parse(v: &Value, replay: bool) -> Result<Self, String> {
        let policies: Option<[Seat; 2]> = v
            .get("policies")
            .map(|policies| serde_json::from_value(policies.clone()))
            .transpose()
            .map_err(|e| format!("invalid TETR.IO seats: {e}"))?;
        let book_sha256 = match v.get("book_sha256") {
            Some(Value::String(id))
                if policies.is_some()
                    && id.len() == 64
                    && id.bytes().all(|c| c.is_ascii_hexdigit()) =>
            {
                Some(id.clone())
            }
            Some(_) => return Err("invalid opening library digest".into()),
            None if !replay && policies.is_some() => {
                Some(aotaka_engine::resources::BOOK_SHA256.into())
            }
            None => None,
        };
        if let Some([a, b]) = &policies {
            for p in [a, b] {
                if replay {
                    crate::configured::validate_record(p)?;
                } else {
                    crate::configured::validate(p)?;
                }
            }
            if a.rules != b.rules {
                return Err("TETR.IO seats must agree on season".into());
            }
        }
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
            if let Some(p) = &policies {
                if p[i].base != names[i] && (names[i] != "tbp" || names[1 - i] == "tbp") {
                    return Err("base and seat name differ".into());
                }
                modes[i] = crate::configured::bind(&p[i], &mut configs[i])?;
            } else if names[i] != "tbp" {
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
        if let Some(p) = &policies
            && (budget != p[0].search.budget_us
                || width != p[0].search.width
                || depth != p[0].search.depth
                || blind != p.iter().all(|s| !s.binding().opponent))
        {
            return Err("inconsistent per-seat settings".into());
        }
        let declared = match v.get("rules").map(Value::as_str) {
            Some(Some("tetrio-s1")) => Some(crate::Season::S1),
            Some(Some("tetrio-s2")) => Some(crate::Season::S2),
            None => None,
            _ => return Err("unknown TETR.IO season".into()),
        };
        let bound = policies.as_ref().map(|p| {
            if p[0].rules == Rules::TetrioS1 {
                crate::Season::S1
            } else {
                crate::Season::S2
            }
        });
        if declared.zip(bound).is_some_and(|(a, b)| a != b) {
            return Err("declared season disagrees with seats".into());
        }
        let season = declared.or(bound).unwrap_or_default();
        if season == crate::Season::S1 && policies.is_none() {
            for i in 0..2 {
                if names[i] != "tbp" {
                    crate::configured::defaults(&names[i], Rules::TetrioS1)?;
                }
                configs[i].handling.fixed_gravity = Some(crate::s1::GRAVITY);
            }
        }
        Ok(Self {
            season,
            seed,
            limit,
            names,
            configs,
            modes,
            budget,
            blind,
            future,
            policies,
            book_sha256,
        })
    }
}
