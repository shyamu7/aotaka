//! Compatibility entry point for the offline S2 policy comparison.
use tetrisbot::games::tetrio::solo;

fn main() -> std::io::Result<()> {
    let mut args = std::env::args().skip(1);
    let mut value = |default: u32| {
        args.next()
            .map_or(default, |a| a.parse().expect("expected unsigned number"))
    };
    let seed = value(42);
    let length = value(70).clamp(1, 10000) as usize;
    let workers = value(4) as usize;
    solo::compare(seed, length, workers, std::io::stdout().lock())
}
