//! Offline input visualizer. With no arguments, replay the original 2 PPS demo.
//! cargo run --release --example s2_zen -- --pps 3.7 > zen.html
use serde_json::{Value, json};
use tetrisbot::{
    Piece,
    games::tetrio::{
        movement::physics::{Flight, Tick},
        planner::{Pace, Policy, Position, Search, Turn},
        solo,
    },
};

const DEMO_PERIOD: usize = 30;
const SEED: u32 = 101;
const LOCKS: usize = 120;

fn parse(args: &[String]) -> Result<Option<Pace>, &'static str> {
    match args {
        [] => Ok(None),
        [flag, value] if flag == "--pps" => value.parse().map(Some),
        _ => Err("usage: s2_zen [--pps <positive number|avg:positive number|raw>]"),
    }
}

// Only the historical example spreads taps for readability. If this would
// change a rotation, keep inputs together and wait before the hard drop.
fn demo_turn(pos: &Position, q: &[Piece], t: &Turn, cfg: Search) -> Option<(Position, Turn)> {
    let path = &t.landing.path;
    let slots = DEMO_PERIOD - usize::from(t.hold);
    let cfg = Search {
        frame_budget: DEMO_PERIOD as u16,
        ..cfg
    };
    for spread in [true, false] {
        let mut input = String::with_capacity(slots);
        for (i, c) in path.chars().enumerate() {
            if spread || c == 'H' {
                let until = (i + 1) * slots / path.len();
                while input.len() + 1 < until {
                    input.push('.');
                }
            }
            input.push(c);
        }
        let mut next = pos.clone();
        if let Some(a) = next.play_path(q, t.hold, &input, cfg)
            && a.frame == pos.frame + DEMO_PERIOD as u32
            && a.landing.cells == t.landing.cells
            && a.landing.lock == t.landing.lock
            && a.landing.after == t.landing.after
            && a.outcome == t.outcome
        {
            return Some((next, a));
        }
    }
    None
}

fn trace(count: usize, pace: Option<Pace>) -> Value {
    let mut cfg = Search {
        policy: Policy::Tactical,
        pace: pace.unwrap_or_default(),
        ..Search::default()
    };
    if pace.is_none() {
        cfg.frame_budget = DEMO_PERIOD as u16 - 1;
    }
    let queue = solo::bags(SEED, count + 7);
    let mut pos = Position::default();
    let mut cursor = 0;
    let mut result = vec![];
    let mut stopped = None;
    let name = |p: Piece| format!("{p:?}");
    for i in 0..count {
        let q = &queue[cursor..cursor + 6];
        let short = Search { depth: 1, ..cfg };
        let Some(plan) = pos
            .plan(q, cfg)
            .or_else(|| pos.plan(q, short))
            .or_else(|| pos.plan(&q[..1], short))
        else {
            // Keep the recorded prefix if the run ends before the requested count.
            let spawn = Flight::new(pos.field, q[0], cfg.handling, pos.frame, pos.last_clear);
            stopped = Some(if spawn.is_none() {
                "block_out"
            } else {
                "no_plan"
            });
            break;
        };
        let t = &plan.turns[0];
        let (next, actual) = if pace.is_none() {
            demo_turn(&pos, q, t, cfg)
                .unwrap_or_else(|| panic!("timing changed landing at lock {}", i + 1))
        } else {
            let mut next = pos.clone();
            let actual = next.play_path(q, t.hold, &t.landing.path, cfg).unwrap();
            assert_eq!(actual, *t, "path changed at lock {}", i + 1);
            (next, actual)
        };
        let hold = usize::from(t.hold);
        let path = &actual.landing.path;
        let spawn =
            |p, start| Flight::new(pos.field, p, cfg.handling, start, pos.last_clear).unwrap();
        let mut frames = Vec::with_capacity(path.len() + hold);
        if t.hold {
            frames.push(spawn(q[0], pos.frame).cells());
        }
        let mut flight = spawn(t.piece, pos.frame + hold as u32);
        for (j, key) in path.bytes().enumerate() {
            frames.push(flight.cells());
            match flight.tick(key).unwrap() {
                Tick::Falling => assert!(j + 1 < path.len()),
                Tick::Locked(landing) => {
                    assert_eq!(j + 1, path.len());
                    assert_eq!(landing, actual.landing);
                }
            }
        }
        assert_eq!(frames.len() as u32, actual.frame - pos.frame);
        cursor += t.consumed;
        let o = &actual.outcome;
        let lock = actual.landing.lock;
        let keys = if t.hold {
            format!("X{path}")
        } else {
            path.to_owned()
        };
        result.push(
            json!({"lock":actual.frame,"piece":name(t.piece),"current":name(q[0]),
            "hold":pos.hold.map(name),"stored":next.hold.map(name),"swap":t.hold,
            "preview":q[1..].iter().copied().map(name).collect::<String>(),
            "next":queue[cursor..cursor+5].iter().copied().map(name).collect::<String>(),
            "frames":frames,"keys":keys,"cells":actual.landing.cells,"board":next.field.board.0,
            "lines":lock.lines,"spin":format!("{:?}",lock.spin()),"pc":lock.perfect_clear,
            "sent":o.sent.iter().sum::<u64>(),"b2b":o.b2b,"ren":o.combo,"surge":o.released}),
        );
        pos = next;
    }
    let target = pace.map_or(Some(60.0 / DEMO_PERIOD as f64), Pace::pps);
    json!({"seed":SEED,"fps":60,"target":target,"average":pace.is_some_and(Pace::is_average),"stopped":stopped,"moves":result})
}

fn main() -> Result<(), &'static str> {
    let data = trace(LOCKS, parse(&std::env::args().skip(1).collect::<Vec<_>>())?);
    let moves = data["moves"].as_array().unwrap();
    if moves.is_empty() {
        return Err("no playable input");
    }
    if let Some(reason) = data["stopped"].as_str() {
        eprintln!("{reason} after {} locks", moves.len());
    }
    print!(
        "{}",
        include_str!("../browser/s2-zen.html").replace("__TRACE__", &data.to_string())
    );
    Ok(())
}

#[test]
fn fixed_rate_inputs_including_swaps_and_spins() {
    let data = trace(LOCKS, None);
    assert_eq!(data["target"], 2.0);
    assert!(data["stopped"].is_null());
    let turns = data["moves"].as_array().unwrap();
    assert_eq!(turns.len(), LOCKS);
    assert_eq!(turns[24]["pc"], true);
    assert_eq!(turns[46]["surge"], 11);
    assert!(turns.iter().any(|t| t["swap"] == true));
    assert!(turns.iter().any(|t| t["spin"] == "Full" && t["lines"] == 2));
    for (i, t) in turns.iter().enumerate() {
        assert_eq!(t["lock"], (i + 1) * 30);
        assert_eq!(t["frames"].as_array().unwrap().len(), 30);
        assert_eq!(t["keys"].as_str().unwrap().len(), 30);
    }
}

#[test]
fn only_no_args_selects_the_historical_example() {
    assert_eq!(parse(&[]), Ok(None));
    let pps = |value: &str| parse(&["--pps".to_owned(), value.to_owned()]);
    assert_eq!(pps("2"), Ok(Some(Pace::new(2.0).unwrap())));
    assert_eq!(pps("raw"), Ok(Some(Pace::default())));
    for invalid in ["", "0", "-1", "NaN", "inf", "2,5"] {
        assert!(pps(invalid).is_err());
    }
    assert!(parse(&["--pps".to_owned()]).is_err());
}

#[test]
fn fractional_intervals_include_hold_and_track_the_lock_clock() {
    let data = trace(10, Some(Pace::new(3.7).unwrap()));
    let turns = data["moves"].as_array().unwrap();
    assert_eq!(turns.len(), 10);
    assert!(turns.iter().any(|t| t["swap"] == true));
    let mut start = 0;
    for (i, t) in turns.iter().enumerate() {
        let end = (600 * (i + 1)).div_ceil(37);
        assert_eq!(t["lock"], end);
        assert_eq!(t["frames"].as_array().unwrap().len(), end - start);
        let keys = t["keys"].as_str().unwrap();
        assert_eq!(keys.len(), end - start);
        assert_eq!(t["swap"], keys.starts_with('X'));
        start = end;
    }
}

#[test]
fn physical_limits_preempt_slow_and_fast_targets() {
    let slow = trace(2, Some(Pace::new(1e-7).unwrap()));
    assert_eq!(slow["moves"].as_array().unwrap().len(), 2);
    for t in slow["moves"].as_array().unwrap() {
        assert!(!t["keys"].as_str().unwrap().ends_with('H'));
        assert!(t["lock"].as_u64().unwrap() < 108_001);
    }
    let fast = trace(5, Some(Pace::new(1e6).unwrap()));
    let raw = trace(5, Some(Pace::default()));
    assert!(raw["target"].is_null());
    assert_eq!(fast["moves"], raw["moves"]);
    assert!(fast["moves"][4]["lock"].as_u64().unwrap() > 5);
}
