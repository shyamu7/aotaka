use tetrisbot::arena;
fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let mut next = || args.next().ok_or("expected style1 style2 span replay...");
    let styles = [next()?.parse()?, next()?.parse()?];
    let span = next()?.parse().map_err(|_| "invalid span")?;
    let mut args = args.peekable();
    let width = if args.peek().is_some_and(|v| v == "--width") {
        args.next();
        Some(
            args.next()
                .ok_or("missing width")?
                .parse()
                .map_err(|_| "invalid width")?,
        )
    } else {
        None
    };
    for path in args {
        let log = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        println!("{}", arena::app_windows(&log, span, styles, width)?);
    }
    Ok(())
}
