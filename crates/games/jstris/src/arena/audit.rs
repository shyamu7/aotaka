//! Offline only. Reconstruct both players from a verified synchronous game.
//! The alternative gets the same public enemy views and incoming packets.
use super::*;
use crate::{Piece, Spin, Weights};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const KINDS: [&str; 6] = ["pc", "tsd", "ren", "dig", "burst", "escape"];
type Counts = BTreeMap<&'static str, u32>;
struct Probe {
    start: Player,
    original: String,
    alternative: String,
    kind: usize,
}

fn peak(b: Board) -> u32 {
    b.0.iter().map(|x| 64 - x.leading_zeros()).max().unwrap()
}

// A legal opportunity is not necessarily a mistake. Compare only moves
// surviving the next spawn, with exact row provenance (not surface shape).
fn inspect(
    p: &Player,
    action: &str,
    counts: &mut Counts,
    focus: usize,
    rotations: moves::Rotations,
) -> Result<Option<Probe>, String> {
    let mut after = p.clone();
    let sent = after.lock(p.next, action)?.sent;
    let garbage = p.cells.iter().enumerate().fold(0u64, |m, (y, row)| {
        m | (u64::from(row.contains(&Some('G'))) << y)
    });
    let mut supply = p.supply.clone();
    let piece = supply.take(action.starts_with('S'));
    let actual = moves::replay(&p.board, piece, &action[1..]).unwrap();
    let mut board = p.board;
    let rows = board.lock_rows(&actual.cells);
    let ren = p.chain.streak >= 4;
    let dig = peak(p.board) >= 12 && garbage != 0;
    let taken = [
        board == Board::default(),
        actual.spin == Spin::Full && rows.count_ones() == 2,
        ren && rows != 0,
        dig && rows & garbage != 0,
        sent >= 4,
        false,
    ];
    let mut best = [const { None }; 6];
    for (tag, hold) in [('P', false), ('S', true)] {
        let mut s = p.supply.clone();
        let piece = s.take(hold);
        let next = s.visible()[0];
        for mv in rotations.generate(&p.board, piece) {
            let mut b = p.board;
            let mask = b.lock_rows(&mv.cells);
            if mask == 0 && !after.dead {
                continue;
            }
            let lines = mask.count_ones() as u8;
            let mut chain = p.chain;
            let raw = chain.score(lines, mv.spin, b == Board::default()).total();
            let net = u32::from(raw).saturating_sub(p.meter.pending());
            let flags = [
                b == Board::default(),
                piece == Piece::T && mv.spin == Spin::Full && lines == 2,
                ren && lines > 0,
                dig && mask & garbage != 0,
                net >= 4,
                after.dead,
            ];
            if !flags.iter().any(|&v| v) || !moves::can_spawn(&b, next) {
                continue;
            }
            let path = format!("{tag}{}", mv.path);
            if lines == 0 {
                let mut copy = p.clone();
                copy.lock(p.next, &path)?;
                if copy.dead {
                    continue;
                }
            }
            let score = (raw, (mask & garbage).count_ones(), 40 - peak(b));
            for (i, yes) in flags.into_iter().enumerate() {
                if yes && best[i].as_ref().is_none_or(|(old, _)| score > *old) {
                    best[i] = Some((score, path.clone()));
                }
            }
        }
    }
    let mut probe = None;
    for offset in 0..6 {
        let i = (focus + offset) % 6;
        if let Some((_, path)) = best[i].take() {
            *counts.entry(KINDS[i]).or_default() += 1;
            if !taken[i] || after.dead {
                let miss = [
                    "skip_pc",
                    "skip_tsd",
                    "skip_ren",
                    "skip_dig",
                    "skip_burst",
                    "skip_escape",
                ];
                *counts.entry(miss[i]).or_default() += 1;
                if probe.is_none() {
                    probe = Some(Probe {
                        start: p.clone(),
                        original: action.into(),
                        alternative: path,
                        kind: i,
                    });
                }
            }
        }
    }
    if ren && rows == 0 {
        *counts.entry("ren_stops").or_default() += 1;
    }
    if after.dead {
        *counts.entry("deaths").or_default() += 1;
    }
    Ok(probe)
}

fn branch(
    start: &Player,
    first: &str,
    history: &[(View, u8)],
    weights: Weights,
) -> Result<Value, String> {
    let mut p = start.clone();
    let mut plan = Planner::new(Style::Tactics, weights);
    plan.turns = start.locks as usize + 1;
    let mut actions = vec![];
    for (i, (enemy, sent)) in history.iter().take(4).enumerate() {
        let now = p.next;
        let action = if i == 0 {
            first.into()
        } else {
            plan.choose(p.view(true), Some(enemy.clone()), None)?
        };
        p.lock(now, &action)?;
        actions.push(action);
        if *sent > 0 {
            p.meter.push(now, *sent, p.holes.below(10));
        }
        if p.dead {
            break;
        }
    }
    Ok(
        json!({"alive":!p.dead,"actions":actions,"attack":p.raw-start.raw,
        "sent":p.sent-start.sent,"exposure":peak(p.board)+p.meter.pending()}),
    )
}

pub fn audit(log: &str, weights: [Weights; 2]) -> Result<Value, String> {
    let (seed, clock, events) = review::synchronized(log)?;
    let mut players = clock.players(seed)?;
    let mut counts = [Counts::new(), Counts::new()];
    let mut probes: [Option<Probe>; 2] = [None, None];
    let mut history = [vec![], vec![]];
    for event in events.take_while(|l| !l.starts_with("end ")) {
        let mut a = event.split_whitespace().skip(1);
        let actions = [a.next().unwrap(), a.next().unwrap()];
        let now = players[0].next;
        let views = players.each_ref().map(|p| p.view(true));
        let mut sends = [0; 2];
        for i in 0..2 {
            let focus = (seed as usize % 6 + i * 3) % 6;
            if let Some(q) = inspect(
                &players[i],
                actions[i],
                &mut counts[i],
                focus,
                clock.rotations(i),
            )? {
                let priority =
                    |q: &Probe| (q.kind == 5, q.kind == focus, q.kind < 2, q.start.locks);
                if probes[i]
                    .as_ref()
                    .is_none_or(|old| priority(&q) > priority(old))
                {
                    probes[i] = Some(q);
                }
            }
            sends[i] = players[i].lock(now, actions[i])?.sent;
        }
        for (i, p) in players.iter_mut().enumerate() {
            let lines = sends[1 - i];
            history[i].push((views[1 - i].clone(), lines));
            if lines > 0 {
                p.meter.push(now, lines, p.holes.below(10));
            }
        }
    }
    let mut tests = vec![];
    for (i, q) in probes.into_iter().enumerate() {
        if let Some(q) = q {
            let suffix = &history[i][q.start.locks as usize..];
            tests.push(
                json!({"seat":i+1,"turn":q.start.locks+1,"kind":KINDS[q.kind],
                "control":branch(&q.start,&q.original,suffix,weights[i])?,
                "alternative":branch(&q.start,&q.alternative,suffix,weights[i])?}),
            );
        }
    }
    Ok(
        json!({"seed":seed,"half_turns":clock.half_turns,"follow_style":"tactics","counts":counts,"tests":tests}),
    )
}

#[test]
fn audit_finds_a_skipped_combo_only_with_the_allowed_flip() {
    let mut p = review::tests::roofed_j();
    p.chain.streak = 4;
    let (_, clock) = Clock::parse("tm-local-v4 610500 200 200 0 2").unwrap();
    for i in 0..2 {
        let mut counts = Counts::new();
        let probe = inspect(&p, "PLLLLH", &mut counts, 2, clock.rotations(i)).unwrap();
        assert_eq!(counts.get("ren").copied().unwrap_or_default(), i as u32);
        assert_eq!(
            counts.get("skip_ren").copied().unwrap_or_default(),
            i as u32
        );
        assert_eq!(probe.is_some_and(|q| q.alternative.contains('F')), i == 1);
    }
}

/// Evaluate rolling predictions against recorded sends, never replace a logged action.
pub fn forecast_errors(log: &str) -> Result<Value, String> {
    let (seed, clock, events) = review::synchronized(log)?;
    let period = clock.periods[0].rounded();
    let mut players = clock.players(seed)?;
    let mut models = [
        search::tree::coach::Coach::default(),
        search::tree::coach::Coach::default(),
    ];
    let mut history = [vec![], vec![]];
    let weights = Weights::default();
    for event in events.take_while(|l| !l.starts_with("end ")) {
        let now = players[0].next;
        let mut actions = event.split_whitespace().skip(1);
        let mut sent = [0; 2];
        for (i, p) in players.iter_mut().enumerate() {
            let v = p.view(true).public_opponent();
            let old = search::tree::predict(&v, &weights);
            let new = models[i].predict(Some(&v), period, &weights);
            sent[i] = p.lock(now, actions.next().unwrap())?.sent;
            history[i].push((old, new, sent[i]));
        }
        for (i, p) in players.iter_mut().enumerate() {
            let n = sent[1 - i];
            if n > 0 {
                p.meter.push(now, n, p.holes.below(10));
            }
        }
    }
    let mut totals = [0u64; 6];
    for window in history.iter().flat_map(|s| s.windows(3)) {
        totals[0] += 1;
        let actual = window.iter().map(|r| u64::from(r.2)).sum::<u64>();
        totals[1] += actual;
        for (i, pred) in [window[0].0, window[0].1].into_iter().enumerate() {
            totals[2 + i] += pred
                .iter()
                .copied()
                .map(u64::from)
                .sum::<u64>()
                .abs_diff(actual);
            totals[4 + i] += pred
                .iter()
                .zip(window)
                .map(|(a, r)| u64::from(a.abs_diff(r.2)))
                .sum::<u64>();
        }
    }
    Ok(json!({"seed":seed,"totals":totals}))
}

/// Matched prefixes under frozen public pressure. Restart at recorded checkpoints
/// so an early topout cannot remove unfavorable later positions from the sample.
pub fn app_windows(
    log: &str,
    span: usize,
    styles: [Style; 2],
    width: Option<usize>,
) -> Result<Value, String> {
    if width.is_some_and(|n| !(1..=256).contains(&n)) {
        return Err("束宽应为 1..256".into());
    }
    if !(1..=360).contains(&span) {
        return Err("窗口应为 1..360".into());
    }
    let (seed, clock, events) = review::synchronized(log)?;
    let period = clock.periods[0].millis();
    let mut original = clock.players(seed)?;
    let mut trials = [original[0].clone(), original[0].clone()];
    let mut plans = styles.map(|s| Planner::new(s, Weights::default()));
    let mut totals = [[0u32; 7]; 2];
    let mut t_usage = [[0u32; 7]; 2];
    let mut windows = 0;
    let mut locks = 0;
    for (index, event) in events.take_while(|l| !l.starts_with("end ")).enumerate() {
        if index % span == 0 {
            trials = [original[0].clone(), original[0].clone()];
            plans = styles.map(|style| {
                let mut p = Planner::new(style, Weights::default());
                p.turns = index;
                p.width_override = width;
                p
            });
            windows += 1;
        }
        let now = original[0].next;
        let enemy = original[1].view(true);
        let mut words = event.split_whitespace().skip(1);
        let a = original[0].lock(now, words.next().unwrap())?.sent;
        let b = original[1].lock(now, words.next().unwrap())?.sent;
        for (p, n) in original.iter_mut().zip([b, a]) {
            if n > 0 {
                p.meter.push(now, n, p.holes.below(10));
            }
        }
        if trials.iter().any(|p| p.dead) {
            continue;
        }
        locks += 1;
        for i in 0..2 {
            let p = &mut trials[i];
            let action = plans[i].choose(p.view(true), Some(enemy.clone()), None)?;
            let before = p.raw;
            let chain = p.chain.b2b;
            let collision = p.supply.held == Some(Piece::T) && p.supply.visible()[0] == Piece::T;
            let Lock { sent, detail, .. } = p.lock(now, &action)?;
            let gain = p.raw - before;
            let row = &mut totals[i];
            row[0] += gain;
            row[1] += u32::from(sent);
            row[2] += u32::from(p.dead);
            row[3] += u32::from(detail.starts_with("T/Full lines=2 "));
            row[4] += u32::from(p.chain.streak > 0 && gain == 0);
            row[5] += u32::from(chain && !p.chain.b2b);
            row[6] += u32::from(detail.contains("pc=true"));
            if detail.starts_with("T/") {
                let counts = &mut t_usage[i];
                counts[0] += 1;
                counts[1] += u32::from(detail.starts_with("T/Full lines=1 "));
                counts[2] += u32::from(detail.starts_with("T/Full lines=3 "));
                counts[3] += u32::from(p.chain.streak == 0);
                counts[4] += u32::from(collision);
                counts[5] += u32::from(collision && p.chain.streak == 0);
                counts[6] += u32::from(detail.starts_with("T/Mini ") && p.chain.streak > 0);
            }
            if b > 0 {
                p.meter.push(now, b, p.holes.below(10));
            }
        }
    }
    Ok(
        json!({"seed":seed,"period":period,"windows":windows,"locks":locks,"sides":totals,
        "t_usage":t_usage.map(|[t,tss,tst,no_clear,tt,tt_no_clear,mini]| json!({
            "t":t,"tss":tss,"tst":tst,"no_clear":no_clear,"tt":tt,"tt_no_clear":tt_no_clear,"mini":mini
        }))}),
    )
}
