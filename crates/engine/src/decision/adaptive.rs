//! Optional final comparison. All witnesses come from one completed layer.
//! The original order remains the tie breaker, including two lines of one root.
use super::{Candidate, Pick, Read, Safety, Settings};
use crate::{
    Board,
    features::{Surface, heights, well_depth},
};
use serde_json::{Value, json};

fn cap(n: u32) -> i32 {
    n.min(32) as i32
}

fn terrain(board: &Board, rise: u32) -> i32 {
    let h = heights(board);
    let low = *h.iter().min().unwrap();
    let well = h.iter().position(|&v| v == low).unwrap();
    let depth = well_depth(board, well, low as u32).min(4) as i32;
    // A real shaft is useful. A mere height minimum is not a free well.
    let f = Surface::measure(board, &h, (depth > 0).then_some(well));
    let peak = f.peak + cap(rise);
    (depth - 3 * f.holes - f.roughness / 3 - (peak - 8).max(0) - (peak - 15).max(0) * 2)
        .clamp(-60, 4)
}

fn mode(s: &Settings, r: &Read, c: &Candidate) -> &'static str {
    let due = cap(c.line.due);
    // Turning on estimation alone must not reactivate style heuristics.
    let scout = r.profile.filter(|_| s.scouting > 0);
    if r.height + due >= s.danger
        || s.topout && c.topout
        || s.solvency && c.solvency.is_some_and(|v| v < 0)
    {
        "survival"
    } else if due > 0 {
        "counter"
    } else if let Some(e) = scout
        && e.headroom <= 4
        && e.exposure >= 8
    {
        "finish"
    } else if let Some(e) = scout
        && e.style == "wide"
    {
        "rush"
    } else if c.incoming > 0 || scout.is_some_and(|e| e.pressure * e.confidence >= 7500) {
        "defend"
    } else if r.height <= 6 {
        "build"
    } else {
        "balance"
    }
}

#[derive(Default)]
struct Mark {
    veto: Option<&'static str>,
    position: i32,
    offense: i32,
    relief: i32,
    tempo: i32,
    horizon: i32,
    reserve: i32,
    scouting: i32,
    prediction: i32,
    bonus: i32,
    total: i64,
}

impl Mark {
    fn extra(&self) -> i64 {
        [
            self.position,
            self.offense,
            self.relief,
            self.tempo,
            self.horizon,
            self.reserve,
            self.scouting,
            self.bonus,
        ]
        .into_iter()
        .map(i64::from)
        .sum()
    }
    fn score(s: &Settings, r: &Read, c: &Candidate, mode: &str) -> Self {
        let l = c.line;
        let terrain_now = terrain(&c.board, c.rise);
        let sent = cap(c.sent);
        // Measure actual height change. Pending rows have already been
        // priced through cancellation and are checked separately by safety.
        let center = heights(&c.board)[3..7].iter().max().unwrap() + cap(c.rise);
        let drop = (r.height - center).clamp(-6, 6);
        let cancel = cap(c.cancelled);
        let due = cap(l.due);
        let blocked = cancel.min(due);
        let defense = blocked * 2 + (cancel - blocked) + cap(l.dug) + drop;
        let emergency = matches!(mode, "survival" | "counter");
        let under_fire = emergency || mode == "defend";
        let quick = matches!(mode, "rush" | "finish");
        // Counterfactual deltas attribute existing attack, never add those
        // rows to sent/cancelled again. Only unspent resources earn credit.
        let stock = if l.exclusive || c.pc {
            0
        } else {
            let ren = (cap(l.ren) - 1).clamp(0, 5);
            let chain = if l.released == 0 {
                cap(l.bank).min(6)
            } else {
                0
            };
            (ren + chain + cap(l.slots).min(4)).min(10)
        };
        let tail = if l.depth > 1 {
            let change = l.tail.map_or(0, |b| {
                (terrain(&b, l.future_rise) - terrain_now).clamp(-10, 10)
            });
            let next = cap(l.future_sent) + cap(l.future_cancelled);
            // Future attacks cannot pay for an immediate deficit.
            (next.min(12) + change).min(if emergency { 0 } else { 16 })
        } else {
            0
        };
        // The second and third attacks belong exclusively to horizon.
        let scout = r.profile.map_or(0, |e| {
            // Pressure on us and exposure of the opponent are separate axes.
            let protect = defense.clamp(-6, 10) * e.pressure;
            let press = sent * e.exposure;
            let close = if !emergency && sent > 0 && sent > e.headroom {
                48
            } else {
                0
            };
            (protect + press + close) * e.confidence / 16000
        });
        // Use the projected *clear cadence*, not hypothetical attack rows.
        // Fast incoming chains reward freeing height and leaving a defensive
        // reserve. A slow opponent gives our witnessed burst time to land.
        let prediction = r
            .profile
            .and_then(|e| e.forecast.map(|f| (e, f)))
            .map_or(0, |(e, f)| {
                let before_lock = f.interval_ms.is_some_and(|ms| l.timing_ms >= ms);
                let imminent = f.next_clear_permille
                    + if before_lock {
                        f.repeat_clear_permille
                    } else {
                        0
                    };
                let crowded = (center + c.pending.min(20) as i32 - s.danger + 3).clamp(0, 8);
                let cover = drop + blocked.min(4) + cap(l.dug).min(3) - crowded;
                let strike = if emergency {
                    0
                } else {
                    sent.min(8) + i32::from(sent > 0 && sent > e.headroom) * 3
                };
                let chance = (1000 - f.next_clear_permille) / (1 + i32::from(before_lock));
                let pressure = (cover * imminent + strike * chance).clamp(-16000, 16000);
                let certainty = e.confidence.min(f.transitions.min(8) as i32 * 125);
                s.prediction * pressure * certainty / 1_000_000
            });
        let mut value = Self {
            position: s.position * terrain_now,
            offense: s.offense * sent * (1 + i32::from(quick)),
            relief: s.relief * defense * (1 + i32::from(under_fire)),
            tempo: -s.tempo
                * (cap(l.inputs) + cap(l.timing_ms / 100))
                * (1 + i32::from(emergency || quick)),
            horizon: s.horizon * tail,
            reserve: if under_fire || quick {
                0
            } else {
                s.reserve * stock * (1 + i32::from(mode == "build"))
            },
            scouting: s.scouting * scout + prediction,
            prediction,
            bonus: r.bonus(s, c),
            ..Default::default()
        };
        value.total = c.score.saturating_add(value.extra());
        value
    }
    fn row(&self, c: &Candidate, rank: usize, chosen: usize, safety: Safety) -> Value {
        let l = c.line;
        let kind = if !l.kind.is_empty() {
            l.kind
        } else if c.pc {
            "pc"
        } else if c.opening {
            "opening"
        } else if c.wide {
            "four_wide"
        } else if l.spin > 0 {
            "spin"
        } else if l.dug > 0 {
            "dig"
        } else {
            "normal"
        };
        let mut row = json!({
            "rank":rank,"root":c.root,"kind":kind,"selected":rank==chosen,"eligible":self.veto.is_none(),"veto":self.veto,
            "score":c.score,"bonus":self.bonus,"total":self.total,"position":self.position,"offense":self.offense,
            "relief":self.relief,"tempo":self.tempo,"horizon":self.horizon,"reserve":self.reserve,"scouting":self.scouting,
            "sent":c.sent,"cancelled":c.cancelled,"center":c.center(safety),"visits":c.visits,"forced":c.forced,
            "opening":c.opening,"risk":c.risk,"tail_risk":c.tail_risk,
            "pending":c.pending,"raw":c.raw,"solvency":c.solvency,"topout":c.topout
        });
        if self.prediction != 0 {
            row["prediction"] = json!(self.prediction);
        }
        if let Value::Object(fields) = json!(l) {
            row.as_object_mut().unwrap().extend(fields);
        }
        row
    }
}

struct Pool<'a> {
    rows: &'a [Candidate],
    marks: Vec<Mark>,
    left: Vec<usize>,
}
impl Pool<'_> {
    // Every hard filter needs a surviving witness. Record the first veto.
    fn keep(&mut self, why: &'static str, pass: impl Fn(&Candidate) -> bool) {
        if self.left.iter().any(|&i| pass(&self.rows[i])) {
            self.left.retain(|&i| {
                if pass(&self.rows[i]) {
                    true
                } else {
                    self.marks[i].veto = Some(why);
                    false
                }
            });
        }
    }
}

pub(super) fn pick(s: &Settings, r: &Read, cs: &[Candidate]) -> Option<Pick> {
    let first = cs.first()?;
    let intent = mode(s, r, first);
    let mut p = Pool {
        rows: cs,
        marks: cs.iter().map(|c| Mark::score(s, r, c, intent)).collect(),
        left: (0..cs.len()).collect(),
    };
    if s.topout || s.solvency {
        p.keep("topout", |c| !c.topout);
    }
    if s.solvency {
        p.keep("solvency", |c| c.solvency.is_some_and(|v| v >= 0));
    }
    let mut safe = None;
    if s.safety != Safety::Off {
        let count = p
            .left
            .iter()
            .filter(|&&i| cs[i].center(s.safety) <= 20)
            .count();
        safe = Some(count);
        if count > 0 {
            p.keep("center", |c| c.center(s.safety) <= 20);
        } else {
            // Cold Clear changed.rs: if every safe path failed, consider a spike.
            // Keep mandatory evidence and immediate survival first. Never pay
            // for a future burst when there is no outgoing attack on lock one.
            if s.last_stand {
                p.keep("topout", |c| !c.topout);
                if first.forced {
                    p.keep("forced", |c| c.forced);
                }
                let attack = |c: &Candidate| {
                    if c.topout || c.sent == 0 {
                        (0, 0)
                    } else {
                        (c.spike.max(c.sent), c.sent)
                    }
                };
                let best = p.left.iter().map(|&i| attack(&cs[i])).max()?;
                if best.0 > 0 {
                    p.keep("last_stand", |c| attack(c) == best);
                }
            }
            let lowest = p.left.iter().map(|&i| cs[i].center(s.safety)).min()?;
            p.keep("center", |c| c.center(s.safety) == lowest);
        }
    }
    let anchor = cs[p.left[0]];
    p.keep("risk", |c| {
        c.risk <= anchor.risk && c.tail_risk <= anchor.tail_risk
    });
    if first.forced {
        p.keep("forced", |c| c.forced);
    }
    if !first.forced {
        p.keep("switch", |c| {
            !(r.avoid_wide() && c.wide || r.avoid_book() && c.opening)
        });
    }
    if s.book_first && !r.avoid_book() && !matches!(intent, "survival" | "counter") {
        p.keep("book", |c| c.opening);
    }
    if s.safety == Safety::Visits {
        let visits = p.left.iter().map(|&i| cs[i].visits).max()?;
        p.keep("visits", |c| c.visits == visits);
    }
    let anchor = p.left[0];
    // A non-additive native preference (e.g. DAG visits) cannot be
    // reversed by the old scalar score alone. Show that veto explicitly.
    let base = p.marks[anchor].extra();
    p.left.retain(|&i| {
        if i != anchor && p.marks[i].extra() <= base && p.marks[i].total > p.marks[anchor].total {
            p.marks[i].veto = Some("priority");
            false
        } else {
            true
        }
    });
    let mut index = anchor;
    for &i in &p.left {
        if p.marks[i].total > p.marks[index].total {
            index = i;
        }
    }
    let reason = p.marks[0]
        .veto
        .unwrap_or(if index == 0 { "stable" } else { "score" });
    let mut shown = vec![0];
    if index != 0 {
        shown.push(index);
    }
    // Include the best alternatives without sorting or logging the whole beam.
    while shown.len() < 4 {
        let Some(i) = (0..cs.len())
            .filter(|i| !shown.contains(i))
            .max_by_key(|&i| {
                let m = &p.marks[i];
                (m.veto.is_none(), m.total, std::cmp::Reverse(i))
            })
        else {
            break;
        };
        shown.push(i);
    }
    let rows: Vec<_> = shown
        .into_iter()
        .map(|i| p.marks[i].row(&cs[i], i, index, s.safety))
        .collect();
    let c = &cs[index];
    Some(Pick {
        index,
        trace: json!({
            "reason":if index==0 {"original"} else {"adaptive"},"changed":index!=0,"action_changed":first.root!=c.root,
            "rank":index,"candidates":cs.len(),"eligible":p.left.len(),"safe":safe,
            "safety":s.safety,"incoming":first.incoming,"model":r,
            "original":first.summary(s,p.marks[0].bonus),"chosen":c.summary(s,p.marks[index].bonus),
            "adaptive":{"mode":intent,"reason":reason,"enemy":r.profile,"rows":rows}
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        decision::{Enemy, Observation, Tracker},
        policy::Rules,
    };

    fn option() -> Settings {
        Settings {
            adaptive: true,
            last_stand: true,
            safety: Safety::Center,
            scouting: 0,
            position: 0,
            offense: 0,
            relief: 0,
            tempo: 0,
            horizon: 0,
            reserve: 0,
            ..Default::default()
        }
    }

    fn contender(root: usize, height: u32, sent: u32) -> Candidate {
        let mut c = Candidate {
            root,
            sent,
            spike: sent,
            ..Default::default()
        };
        c.board.0[3] = (1 << height) - 1;
        c
    }

    #[test]
    fn adaptive_counterattack_needs_immediate_fire_and_all_unsafe() {
        let s = option();
        let read = Read::default();
        let high = contender(1, 23, 6);
        let mut quiet = contender(0, 21, 0);
        quiet.spike = 12;
        let rows = [quiet, high];
        let x = pick(&s, &read, &rows).unwrap();
        assert_eq!(x.index, 1);
        assert_eq!(x.trace["adaptive"]["reason"], "last_stand");
        assert_eq!(
            pick(
                &Settings {
                    last_stand: false,
                    ..s
                },
                &read,
                &rows
            )
            .unwrap()
            .index,
            0
        );
        assert_eq!(
            pick(&s, &read, &[quiet, high, contender(2, 20, 0)])
                .unwrap()
                .index,
            2
        );
        for (a, b) in [
            (
                Candidate {
                    forced: true,
                    ..quiet
                },
                high,
            ),
            (
                quiet,
                Candidate {
                    topout: true,
                    ..high
                },
            ),
            (quiet, Candidate { sent: 0, ..high }),
        ] {
            assert_eq!(pick(&s, &read, &[a, b]).unwrap().index, 0);
        }
        let a = Candidate {
            solvency: Some(0),
            ..quiet
        };
        let b = Candidate {
            solvency: Some(-1),
            ..high
        };
        assert_eq!(
            pick(
                &Settings {
                    solvency: true,
                    ..s
                },
                &read,
                &[a, b]
            )
            .unwrap()
            .index,
            0
        );
    }

    fn enemy(i: u64, ren: u32) -> Observation {
        Observation {
            enemy: Some(Enemy {
                locks: Some(i),
                at_ms: Some(i * 400),
                ren,
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn forecast_updates_only_on_observed_consecutive_locks() {
        let s = Settings {
            prediction: 7,
            ..option()
        };
        let mut tracker = Tracker::default();
        for n in 0..4 {
            assert!(
                tracker
                    .observe(&s, &enemy(n, 1))
                    .profile
                    .unwrap()
                    .forecast
                    .is_none()
            );
        }
        let mut obs = enemy(4, 1);
        for _ in 0..2 {
            let p = tracker.observe(&s, &obs).profile.unwrap();
            let f = p.forecast.unwrap();
            assert_eq!(
                (
                    f.next_clear_permille,
                    f.repeat_clear_permille,
                    f.interval_ms
                ),
                (800, 640, Some(400))
            );
            obs.enemy.as_mut().unwrap().pending = 4;
        }
        for n in [6, 7, 2] {
            assert!(
                tracker
                    .observe(&s, &enemy(n, 0))
                    .profile
                    .unwrap()
                    .forecast
                    .is_none()
            );
        }
        for n in 3..80 {
            if let Some(f) = tracker.observe(&s, &enemy(n, 0)).profile.unwrap().forecast {
                assert!(f.transitions <= 32);
            }
        }
        assert!(
            tracker
                .observe(&s, &Observation::default())
                .profile
                .is_none()
        );
        assert!(
            tracker
                .observe(&s, &enemy(81, 1))
                .profile
                .unwrap()
                .forecast
                .is_none()
        );
    }

    #[test]
    fn attack_cadence_changes_choice_but_does_not_create_garbage() {
        let s = Settings {
            prediction: 5,
            ..option()
        };
        let rows = [contender(0, 13, 5), contender(1, 8, 0)];
        for (ren, winner) in [(0, 0), (1, 1)] {
            let mut tracker = Tracker::default();
            for n in 1..9 {
                tracker.observe(&s, &enemy(n, ren));
            }
            let read = tracker.observe(&s, &enemy(9, ren));
            let result = pick(&s, &read, &rows).unwrap();
            assert_eq!(result.index, winner);
            assert_eq!(result.trace["incoming"], 0);
            assert_eq!(result.trace["chosen"]["cancelled"], 0);
            let public = &result.trace["adaptive"]["enemy"];
            assert_eq!(public["transitions"], 8);
            assert_eq!(public["interval_ms"], 400);
            assert_eq!(pick(&option(), &read, &rows).unwrap().index, 0);
        }
    }

    #[test]
    fn new_fields_do_not_change_legacy_snapshots() {
        let s = Settings::default();
        let trace = json!(s);
        for key in ["prediction", "last_stand"] {
            assert!(trace.get(key).is_none());
            assert!(s.expanded().get(key).is_some());
        }
        assert!(
            Settings {
                prediction: 101,
                ..s
            }
            .validate(Rules::Jstris)
            .is_err()
        );
    }
}
