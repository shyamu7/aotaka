//! Empty-field attack benchmark. No opponent, incoming garbage or cancellation.
use crate::{Board, Piece, SearchConfig, Spin, moves, rules::Chain, search, supply::Supply};
use search::live::{Planner, Style, View};
use serde_json::{Value, json};

pub fn run(seed: u64, limit: u32, config: SearchConfig) -> Result<Value, String> {
    simulate(seed, limit, config, None)
}

/// Use the same per-player planner as lab, with no enemy or incoming meter.
pub fn with_style(
    seed: u64,
    limit: u32,
    weights: crate::Weights,
    style: Style,
) -> Result<Value, String> {
    let config = SearchConfig {
        weights,
        ..SearchConfig::default()
    };
    simulate(seed, limit, config, Some(Planner::new(style, weights)))
}

fn simulate(
    seed: u64,
    limit: u32,
    config: SearchConfig,
    mut planner: Option<Planner>,
) -> Result<Value, String> {
    if !(1..=100000).contains(&limit)
        || !(1..=256).contains(&config.width)
        || !(1..=6).contains(&config.depth)
    {
        return Err("落块上限 1–100000，束宽 1–256，深度 1–6".into());
    }
    let mut supply = Supply::new(seed);
    let mut board = Board::default();
    let mut chain = Chain::default();
    let mut locks = 0;
    let mut lines = 0;
    let mut attack = 0;
    let mut spins = [0; 4];
    let (mut quad, mut pc, mut zero, mut b2b, mut combo, mut t, mut consecutive) =
        (0, 0, 0, 0, 0, 0, 0);
    let mut double_triple = 0;
    let mut last_tsd = false;
    while locks < limit && moves::can_spawn(&board, supply.visible()[0]) {
        let action = if let Some(p) = planner.as_mut() {
            p.choose(
                View {
                    rotations: Default::default(),
                    board,
                    queue: supply.visible(),
                    held: supply.held,
                    chain,
                    bag: supply.bag,
                    packets: vec![],
                    delayed: vec![],
                    cadence: 500u32.into(),
                },
                None,
                None,
            )?
        } else {
            search::with_bag(
                supply.bag,
                &board,
                &supply.visible(),
                supply.held,
                chain,
                0,
                config,
            )
            .map(|plan| plan.action)
            .ok_or("没有可执行落点")?
        };
        let piece = supply.take(action.starts_with('S'));
        let mv = moves::replay(&board, piece, &action[1..]).ok_or("无法重放落点")?;
        let n = board.judge(&mv)?;
        let a = chain.score(n, mv.spin, board == Board::default());
        locks += 1;
        lines += u32::from(n);
        attack += u32::from(a.total());
        t += i32::from(piece == Piece::T);
        if mv.spin == Spin::Full {
            spins[n as usize] += 1;
        }
        if n > 0 {
            let tsd = mv.spin == Spin::Full && n == 2;
            consecutive += i32::from(last_tsd && tsd);
            double_triple += i32::from(last_tsd && mv.spin == Spin::Full && n == 3);
            last_tsd = tsd;
            zero += i32::from(a.total() == 0);
        }
        quad += i32::from(n == 4);
        pc += i32::from(a.pc);
        if !a.pc {
            b2b += u32::from(a.chain);
            combo += u32::from(a.combo);
        }
    }
    let remaining = board.0.iter().map(|c| c.count_ones()).sum::<u32>();
    if locks * 4 != lines * 10 + remaining {
        return Err("方格数不守恒".into());
    }
    Ok(
        json!({"seed":seed,"locks":locks,"lines":lines,"attack":attack,"remaining":remaining,
        "topout":!moves::can_spawn(&board,supply.visible()[0]),"quad":quad,"pc":pc,"zero":zero,
        "t":t,"tss":spins[1],"tsd":spins[2],"tst":spins[3],"tsd_pairs":consecutive,"tsd_tst":double_triple,
        "b2b_bonus":b2b,"combo_bonus":combo,"app":attack as f64/locks as f64,
        "apl":(lines>0).then(||attack as f64/lines as f64)}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(not(feature = "attack"))]
    #[test]
    fn named_policy_uses_the_opening_and_real_attack_table() {
        let v = with_style(307004, 14, crate::Weights::default(), Style::Tdpc).unwrap();
        assert_eq!(v["locks"], 14);
        assert_eq!(v["lines"], 3);
        assert_eq!(v["tst"], 1);
        assert_eq!(v["attack"], 6);
        assert_eq!(v["remaining"], 26);
    }
    #[cfg(not(feature = "attack"))]
    #[test]
    fn fifth_bag_converts_an_extra_double_before_the_second_pc() {
        let v = with_style(313003, 35, crate::Weights::default(), Style::Tdpc).unwrap();
        assert_eq!(v["tst"], 1);
        assert_eq!(v["tsd"], 3);
        assert_eq!(v["pc"], 2);
        assert_eq!(v["remaining"], 0);
        // 6 + 5 + 10, followed by 4 + 5 + 10. PCs replace the
        // ordinary line and combo bonus on that lock.
        assert_eq!(v["attack"], 40);
    }
    #[test]
    fn one_piece_has_no_lines() {
        let v = run(5, 1, SearchConfig::default()).unwrap();
        assert_eq!(v["remaining"], 4);
        assert!(v["apl"].is_null());
        assert_eq!(v["attack"], 0);
        assert!(run(5, 0, SearchConfig::default()).is_err());
    }
}
