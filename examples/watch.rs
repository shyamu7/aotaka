use tetrisbot::{SearchConfig, arena};
fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let seed = args
        .next()
        .ok_or("缺少种子")?
        .parse()
        .map_err(|_| "种子无效")?;
    let opponent = args.next().ok_or("缺少 TBP 对手")?;
    let config = SearchConfig::default();
    let period = args
        .next()
        .map_or(Ok(500), |ms| ms.parse())
        .map_err(|_| "周期无效")?;
    let report = arena::duel_at(
        seed,
        config.width,
        config.depth,
        Some(&opponent),
        config.weights,
        period,
    )?;
    println!("{}", arena::watch(&report.log)?);
    Ok(())
}
