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
    let report = arena::duel(seed, config.width, config.depth, Some(&opponent))?;
    println!("{}", arena::watch(&report.log)?);
    Ok(())
}
