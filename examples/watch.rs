use tetrisbot::{Cadence, SearchConfig, Weights, arena};

// Like the existing duel entry point, durations here are in milliseconds.
// No path arguments, external executables or output files in lab mode.
fn lab(args: &[String]) -> Result<(), String> {
    let [seed, first, second, a, b] = args else {
        return Err("--lab 需要种子、双方策略和双方周期".into());
    };
    let period = |s: &str| Cadence::from_ms(s.parse().map_err(|_| "周期无效")?);
    let report = arena::lab_with_clock(
        seed.parse().map_err(|_| "种子无效")?,
        [first.parse()?, second.parse()?],
        [Weights::default(); 2],
        [period(a)?, period(b)?],
        None,
    )?;
    let mut data = arena::watch(&report.log)?;
    data["styles"] = serde_json::json!([first, second]);
    println!("{data}");
    Ok(())
}

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let first = args.next().ok_or("缺少种子、--replay 或 --lab")?;
    if first == "--lab" {
        return lab(&args.collect::<Vec<_>>());
    }
    if first == "--replay" {
        let path = args.next().ok_or("缺少回放路径")?;
        if args.next().is_some() {
            return Err("--replay 仅接受一个回放文件".into());
        }
        let log = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let mut recording = arena::watch(&log)?;
        // A .tmr identifies seats but does not authenticate engine names.
        recording["replay"] = true.into();
        println!("{recording}");
        return Ok(());
    }
    let seed = first.parse().map_err(|_| "种子无效")?;
    let opponent = args.next().ok_or("缺少 TBP 对手")?;
    let config = SearchConfig::default();
    let period = args
        .next()
        .map_or(Ok(500.0), |ms| ms.parse())
        .map_err(|_| "周期无效")?;
    let style = args.next().unwrap_or_else(|| "duel".to_owned());
    if args.next().is_some() {
        return Err("多余的观战参数".into());
    }
    let period = Cadence::from_ms(period)?;
    let budget = u64::from(period.floor()).min(25);
    let report = if style == "duel" {
        arena::duel_at(
            seed,
            config.width,
            config.depth,
            Some(&opponent),
            config.weights,
            period,
        )?
    } else {
        arena::timed_at(
            seed,
            &opponent,
            style.parse()?,
            budget,
            config.weights,
            period,
        )?
    };
    let mut data = arena::watch(&report.log)?;
    if style != "duel" {
        data["budget_ms"] = budget.into();
    }
    data["style"] = style.into();
    println!("{data}");
    Ok(())
}
