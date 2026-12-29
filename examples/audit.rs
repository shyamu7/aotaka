use goshawk::{Weights, arena};
use std::{env, fs};

fn main() -> Result<(), String> {
    let mut args = env::args().skip(1);
    let read = |path: String| fs::read_to_string(path).map_err(|e| e.to_string());
    let mut profile = || {
        Weights::parse(&read(
            args.next().ok_or("expected P1.json P2.json games...")?,
        )?)
    };
    let weights = [profile()?, profile()?];
    for file in args {
        println!("{}", arena::audit(&read(file)?, weights)?);
    }
    Ok(())
}
