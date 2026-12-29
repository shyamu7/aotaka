//! Practice locally on anonymized positions. The labels and subsequent
//! actions from the source game are never available to the search.
use super::*;

fn piece(c: char) -> Piece {
    match c {
        'I' => I,
        'J' => J,
        'L' => L,
        'O' => O,
        'S' => S,
        'T' => T,
        'Z' => Z,
        _ => panic!("bad piece {c}"),
    }
}

fn scenario(v: &Value) -> Scenario {
    let held = v["hold"].as_str().unwrap();
    let queue = v["queue"].as_str().unwrap();
    assert_eq!((held.len(), queue.len()), (1, 11));
    Scenario {
        board: Board(serde_json::from_value(v["board"].clone()).unwrap()),
        held: held.chars().next().map(piece),
        queue: queue.chars().map(piece).collect(),
        locks: 6,
        chain: Chain {
            b2b: v["b2b"].as_bool().unwrap(),
            streak: v["streak"].as_u64().unwrap().try_into().unwrap(),
        },
        opening: false,
    }
}

// Did a TSD open an existing four-row well and the very next clear
// use a vertical I there? An unrelated B2B quad is not a conversion.
fn converted(frames: &[Value]) -> bool {
    let mut well = None;
    for frame in frames {
        let lines = frame["lines"].as_u64().unwrap();
        if lines == 0 {
            continue;
        }
        if lines == 4
            && frame["piece"] == "I"
            && well.is_some_and(|x: usize| {
                frame["cells"].as_array().unwrap().iter().all(|c| c[0] == x)
            })
        {
            return true;
        }
        well = None;
        if lines == 2 && frame["spin"] == "Full" {
            let before = Board(serde_json::from_value(frame["before"].clone()).unwrap());
            let after = Board(serde_json::from_value(frame["after"].clone()).unwrap());
            if reopened(&before, &after) == 4 {
                well = (0..10).min_by_key(|&x| after.0[x]);
            }
        }
    }
    false
}

#[test]
#[ignore = "supply DONATION_DRILLS from scripts/s1_terrain.py --drills"]
fn donation_drills() {
    let Some(path) = std::env::var_os("DONATION_DRILLS") else {
        eprintln!("no DONATION_DRILLS supplied");
        return;
    };
    let records = std::fs::read_to_string(path).unwrap();
    for style in [Style::Power, Style::Spin] {
        let mut counts = [[0u32; 6]; 2];
        for (index, line) in records.lines().enumerate() {
            let record: Value = serde_json::from_str(line).unwrap();
            let case = scenario(&record);
            let mut frames = Vec::new();
            let o = case.play(style, false, Some(&mut frames));
            let metrics = [
                1,
                u32::from(o.doubles > 0),
                u32::from(o.opened >= 4),
                u32::from(converted(&frames)),
                u32::from(o.raw >= 9),
                o.raw,
            ];
            for sums in &mut counts[..=usize::from(record["quad"] == true)] {
                for (total, n) in sums.iter_mut().zip(metrics) {
                    *total += n;
                }
            }
            if std::env::var_os("DRILL_TRACE").is_some() {
                println!("{style:?} {index} {metrics:?} {}", Value::Array(frames));
            }
        }
        println!(
            "{style:?} [cases, doubles, opened, converted, 9+, raw] all {:?}, subset {:?}",
            counts[0], counts[1]
        );
    }
}
