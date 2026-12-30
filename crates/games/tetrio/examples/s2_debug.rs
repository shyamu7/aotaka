//! Offline, single-worker S2 diagnostics. No live entry point.
//! The four named fixtures follow Cold Clear 2 ed8b193 benches/movegen.rs.
//! MIT (Mark Carlson), see tools/s2-debug/LICENSE-cc2.
use aotaka_core::{Board, Piece};
use aotaka_tetrio::{
    movement::Field,
    planner::{Position, Search, Selection},
};
use serde_json::{Value, json};

const BOARDS: [(&str, [u64; 10]); 4] = [
    ("empty", [0; 10]),
    ("tspin", [63, 63, 31, 7, 1, 0, 13, 31, 63, 255]),
    ("dtd", [511, 511, 255, 255, 63, 38, 129, 247, 255, 255]),
    (
        "terrible",
        [255, 192, 3264, 3276, 3276, 3276, 3276, 3084, 3084, 4092],
    ),
];

fn field(cols: [u64; 10]) -> Field {
    Field {
        board: Board(cols),
        garbage: 0,
    }
}

// Compare the actual local beam on both targets. The separate upstream test
// uses its own requests and synthetic leaf oracle, never the local planner.
fn parity() -> Value {
    use Piece::*;
    let cfg = Search {
        width: 6,
        depth: 2,
        workers: 1,
        ..Search::default()
    };
    let mut cases = vec![];
    for (name, cols) in BOARDS {
        for (hold, queue) in [(None, [T, I, O, L, J, S]), (Some(T), [Z, S, J, I, O, L])] {
            let pos = Position {
                field: field(cols),
                hold,
                ..Position::default()
            };
            let d = pos.decide(&queue, cfg, Selection::Base, None);
            assert_eq!(d.depth, cfg.depth);
            assert!(!d.fallback && !d.expired);
            let input = d.input.unwrap();
            let selected = &d.alternatives[d.selected].first;
            assert_eq!(
                (input.hold, &input.path),
                (selected.hold, &selected.landing.path)
            );
            let alternatives: Vec<_> = d
                .alternatives
                .iter()
                .map(|a| {
                    let t = &a.first;
                    let m = &t.landing;
                    let replayed = pos.clone().play_path(&queue, t.hold, &m.path, cfg);
                    assert_eq!(replayed.as_ref(), Some(t));
                    json!({"hold":t.hold, "path":m.path, "cells":m.cells, "frame":t.frame,
                       "spin":format!("{:?}", m.lock.spin()), "lines":m.lock.lines,
                       "score":a.score, "gain":a.gain})
                })
                .collect();
            cases.push(
                json!({"board":name, "initial_hold":hold.map(|p|format!("{p:?}")),
                              "visible":queue.map(|p|format!("{p:?}")),
                              "depth":d.depth, "expanded":d.expanded, "selected":d.selected,
                              "alternatives":alternatives}),
            );
        }
    }
    json!({"rules":"tetrio-s2","width":cfg.width,"workers":cfg.workers,"cases":cases})
}

#[cfg(target_arch = "wasm32")]
mod wasm {
    // A read-only result kept alive for the lifetime of this instance.
    fn report() -> &'static [u8] {
        static DATA: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
        DATA.get_or_init(|| serde_json::to_vec(&super::parity()).unwrap())
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn parity_len() -> usize {
        report().len()
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn parity_ptr() -> *const u8 {
        report().as_ptr()
    }
}

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn bench(repeat: u32) {
    use Piece::*;
    use aotaka_tetrio::movement::{Timing, physics::Handling};
    use std::{hint::black_box, time::Instant};

    const BUDGET: u16 = 48;
    for (board, cols) in BOARDS {
        let field = field(cols);
        for piece in [I, O, T, L, J, S, Z] {
            for timed in [false, true] {
                let generate = || {
                    let f = black_box(&field);
                    let p = black_box(piece);
                    if timed {
                        f.timed_moves(p, Handling::default(), 0, false, BUDGET)
                    } else {
                        f.generate(p, Timing::default())
                    }
                };
                // Warm up and replay every path outside the measured region.
                let reference = generate();
                assert!(!reference.is_empty());
                for m in &reference {
                    let played = if timed {
                        field.replay_timed(piece, &m.path, Handling::default(), 0, false)
                    } else {
                        field.replay(piece, &m.path, Timing::default())
                    };
                    assert_eq!(played.as_ref(), Some(m));
                }
                let mut samples = [0u64; 7];
                for ns in &mut samples {
                    let start = Instant::now();
                    for _ in 0..repeat {
                        black_box(generate());
                    }
                    *ns = (start.elapsed().as_nanos() / u128::from(repeat)) as u64;
                }
                assert_eq!(generate(), reference);
                samples.sort_unstable();
                println!(
                    "{}",
                    json!({
                        "board":board, "piece":format!("{piece:?}"), "rules":"tetrio-s2",
                        "mode":if timed {"timed"} else {"geometry"},
                        "budget":timed.then_some(BUDGET), "workers":1,
                        "landings":reference.len(), "calls_per_sample":repeat,
                        "ns_per_call":samples, "median_ns_per_call":samples[3],
                    })
                );
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [] => println!("{}", parity()),
        [flag, count] if flag == "--bench" => {
            if let Some(n) = count.parse().ok().filter(|v| (1..=10000).contains(v)) {
                return bench(n);
            }
            eprintln!("calls per sample must be in 1..=10000");
            std::process::exit(2);
        }
        _ => {
            eprintln!("usage: s2_debug [--bench CALLS_PER_SAMPLE]");
            std::process::exit(2);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_board_and_hold_replays_selected_and_alternate_routes() {
        let result = super::parity();
        let cases = result["cases"].as_array().unwrap();
        assert_eq!(cases.len(), 8);
        assert!(cases.iter().all(|c| c["expanded"].as_u64().unwrap() > 0));
    }
}
