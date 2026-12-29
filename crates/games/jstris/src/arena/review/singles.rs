//! Identify actual garbage from the replay's cell history. A nine-cell row
//! alone cannot tell a self-built well from an incoming packet.
use super::*;

struct Observation {
    now: u32,
    peak: u32,
    pending: u32,
    due: u32,
    chain: Chain,
    event: Lock,
}

impl Observation {
    fn new(p: &Player) -> Self {
        Self {
            now: p.next,
            peak: height(&p.board),
            pending: p.meter.pending(),
            due: p.meter.due(p.next),
            chain: p.chain,
            event: Lock::default(),
        }
    }
}

fn category(frame: &Observation, blocked: u32, bonus: u32, end_open: bool) -> &'static str {
    let e = &frame.event;
    if e.pc {
        "pc"
    } else if e.spin == Some(crate::Spin::Full) {
        "Full"
    } else if e.spin == Some(crate::Spin::Mini) {
        "Mini"
    } else if !e.dry_single() {
        "combo"
    } else if e.dug != 0 {
        "dig"
    } else if blocked > 0 {
        "block"
    } else if bonus > 0 {
        "follow"
    } else if end_open {
        "censored"
    } else if frame.pending > 0 || frame.peak > 8 {
        "other"
    } else {
        "quiet"
    }
}

struct Single<'a> {
    turn: u32,
    frame: &'a Observation,
    blocked: u32,
    follow: u32,
    bonus: u32,
    pc_after: bool,
    attack_after: u32,
    open: bool,
    kind: &'static str,
}

fn singles(rows: &[Observation]) -> impl Iterator<Item = Single<'_>> {
    let mut follow = 0;
    let mut bonus = 0;
    let mut pc_after = false;
    let mut attack_after = 0;
    let mut open = true;
    // "bonus" is a realized combo in the uninterrupted suffix, never a
    // causal estimate. Several single clears can share that suffix.
    rows.iter().enumerate().rev().filter_map(move |(i, frame)| {
        let e = &frame.event;
        if e.lines == 0 {
            follow = 0;
            bonus = 0;
            pc_after = false;
            attack_after = 0;
            open = false;
            return None;
        }
        let single = (e.lines == 1).then(|| {
            let blocked = frame.due.saturating_sub(u32::from(e.raw - e.sent));
            Single {
                turn: i as u32 + 1,
                frame,
                blocked,
                follow,
                bonus,
                pc_after,
                attack_after,
                open,
                kind: category(frame, blocked, bonus, open),
            }
        });
        follow += 1;
        bonus += u32::from(e.combo);
        attack_after += u32::from(e.raw);
        pc_after |= e.pc;
        single
    })
}

fn report(rows: Vec<Observation>) -> Value {
    let mut events = singles(&rows).map(|s| {
        let frame = s.frame;
        let e = &frame.event;
        json!({
            "turn":s.turn, "piece":e.piece.map(|p|format!("{p:?}")),
            "at_ms":frame.now, "peak":frame.peak, "pending":frame.pending,
            "due":frame.due, "blocked":s.blocked, "b2b":frame.chain.b2b, "streak":frame.chain.streak,
            "kind":s.kind, "spin":e.spin.map(|s|format!("{s:?}")), "pc":e.pc, "dry":e.dry_single(),
            "dug":e.dug, "attack":e.raw, "sent":e.sent, "follow":s.follow, "combo_after":s.bonus,
            "pc_after":s.pc_after,"attack_after":s.attack_after,"open":s.open
        })
    }).collect::<Vec<_>>();
    events.reverse();
    let sum = |get: fn(&Lock) -> u8| rows.iter().map(|r| u32::from(get(&r.event))).sum::<u32>();
    json!({"locks":rows.len(), "clears":sum(|e|u8::from(e.lines>0)), "lines":sum(|e|e.lines),
           "dug":sum(|e|e.dug), "attack":sum(|e|e.raw), "sent":sum(|e|e.sent),"events":events})
}

fn observe<'a>(
    mut players: [Player; 2],
    events: impl Iterator<Item = &'a str>,
) -> Result<[Vec<Observation>; 2], String> {
    let mut rows = [vec![], vec![]];
    for line in events.take_while(|l| !l.starts_with("end ")) {
        let now = players[0].next.min(players[1].next);
        let before = players
            .each_ref()
            .map(|p| (p.next == now).then(|| Observation::new(p)));
        let locks = advance(&mut players, now, recorded_actions(line))?;
        for (i, (frame, event)) in before.into_iter().zip(locks).enumerate() {
            if let Some(mut frame) = frame {
                frame.event = event;
                rows[i].push(frame);
            }
        }
    }
    Ok(rows)
}

/// Count actual clearing locks and tag follow-up combos, regardless of the
/// other player's clock. No replay-only tags are passed to either planner.
pub fn single_windows(log: &str) -> Result<Value, String> {
    let (seed, clock, events) = recorded(log)?;
    let rows = observe(clock.players(seed)?, events)?;
    Ok(
        json!({"mode":"singles","seed":seed,"periods":clock.periods_ms(),"phase_ms":clock.phase,"sides":rows.map(report)}),
    )
}

// For an ordinary T single, also inspect the decision two locks earlier.
// Require the same first T, not another T spent between the two choices.
fn setup(rows: &[Observation], single: &Single<'_>) -> Option<(u32, &'static str)> {
    let i = (single.turn as usize).checked_sub(3)?;
    let earlier = &rows[i..i + 2];
    if single.frame.event.spin.is_some()
        || earlier
            .iter()
            .any(|f| f.event.piece == Some(crate::Piece::T))
    {
        return None;
    }
    let start = &earlier[0];
    let kind = if start.peak + start.pending >= 13 {
        "high"
    } else if start.pending > 0 {
        "packet"
    } else if start.chain.streak > 0 {
        "combo"
    } else {
        "clear"
    };
    Some((single.turn - 2, kind))
}

// Post-hoc strata are used only for sampling. No labels or future frames
// enter the decision or the alternative futures.
pub(super) fn strata(
    pair: [Player; 2],
    frames: &[&str],
    mode: &str,
) -> Result<std::collections::HashMap<u32, &'static str>, String> {
    let [p1, _] = observe(pair, frames.iter().copied())?;
    Ok(singles(&p1)
        .filter_map(|s| {
            let e = &s.frame.event;
            match mode {
                "singles" => (e.dry_single() && s.kind != "censored").then_some((s.turn, s.kind)),
                _ if e.piece != Some(crate::Piece::T) || e.pc => None,
                "t-setup" => setup(&p1, &s),
                _ => Some((
                    s.turn,
                    match e.spin {
                        Some(crate::Spin::Full) => "t-full",
                        Some(crate::Spin::Mini) => "t-mini",
                        _ => "t-normal",
                    },
                )),
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_samples_require_two_prior_locks_without_a_t() {
        let p = Player::new(42, 0, 500);
        let mut frames = [
            Observation::new(&p),
            Observation::new(&p),
            Observation::new(&p),
        ];
        frames[2].event.lines = 1;
        frames[2].event.piece = Some(crate::Piece::T);
        let label = |rows: &[Observation]| setup(rows, &singles(rows).next().unwrap());
        assert_eq!(label(&frames), Some((1, "clear")));
        assert_eq!(label(&frames[1..]), None);
        frames[0].pending = 3;
        assert_eq!(label(&frames), Some((1, "packet")));
        frames[1].event.piece = Some(crate::Piece::T);
        assert_eq!(label(&frames), None);
    }

    #[test]
    fn a_self_built_well_is_not_real_garbage_and_due_is_exact() {
        let mut p = Player::new(610200, 0, 500);
        assert_eq!(p.supply.visible()[0], crate::Piece::I);
        p.board.rise(1, 5);
        p.cells[0] = std::array::from_fn(|i| (i != 5).then_some('L'));
        let mv = moves::generate(&p.board, crate::Piece::I)
            .into_iter()
            .find(|m| m.cells.iter().all(|&(x, _)| x == 5))
            .unwrap();
        let path = format!("P{}", mv.path);
        let sample = |mut p: Player| {
            let mut obs = Observation::new(&p);
            obs.event = p.lock(p.next, &path).unwrap();
            assert!(obs.event.dry_single());
            report(vec![obs, Observation::new(&p)])["events"][0].clone()
        };
        assert_eq!(sample(p.clone())["kind"], "quiet");
        p.meter.push(0, 4, 8);
        p.meter.push(1, 3, 9);
        let blocked = sample(p.clone());
        assert_eq!(blocked["kind"], "block");
        assert_eq!(blocked["blocked"], 4);
        assert_eq!(blocked["pending"], 7);
        p.cells[0] = std::array::from_fn(|i| (i != 5).then_some('G'));
        assert_eq!(sample(p)["kind"], "dig");
    }

    #[test]
    fn an_interrupted_pair_of_singles_is_not_a_paid_combo() {
        let p = Player::new(5, 0, 500);
        let step = |lines, raw| {
            let mut obs = Observation::new(&p);
            obs.event = Lock {
                lines,
                raw,
                combo: raw,
                ..Default::default()
            };
            obs
        };
        let result = report(vec![
            step(1, 0),
            step(1, 0),
            step(0, 0),
            step(1, 0),
            step(1, 0),
            step(1, 1),
            step(0, 0),
            step(1, 0),
        ]);
        let kinds = result["events"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["kind"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            kinds,
            ["quiet", "quiet", "follow", "follow", "combo", "censored"]
        );
        assert_eq!(result["events"][0]["follow"], 1);
        assert_eq!(result["events"][2]["combo_after"], 1);
        let mut pc = step(1, 0);
        pc.event.pc = true;
        pc.event.raw = 10;
        let pc_chain = report(vec![step(1, 0), pc, step(0, 0)]);
        assert_eq!(pc_chain["events"][0]["pc_after"], true);
        assert_eq!(pc_chain["events"][0]["attack_after"], 10);
        assert_eq!(pc_chain["events"][0]["combo_after"], 0);
        assert_eq!(
            (result["clears"].as_u64(), result["locks"].as_u64()),
            (Some(6), Some(8))
        );
    }
}
