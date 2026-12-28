use tetrisbot::arena::{battle, verify};

#[test]
fn deterministic_and_corruption_detected() {
    let a = battle(42, 0).unwrap();
    let b = battle(42, 0).unwrap();
    assert_eq!(a.log, b.log);
    assert!(a.log.contains("rise="));
    assert!(a.log.contains("held=Some"));
    assert!(a.log.contains("dead=true"));
    let checked = verify(&a.log, Some(500)).unwrap();
    assert_eq!(checked.log, a.log);
    assert!(checked.frame.unwrap().contains("t=500ms"));
    let bad = a.log.replacen("500 ", "500 X", 1);
    assert!(verify(&bad, None).err().unwrap().contains("500ms"));
    for bad in [
        a.log.replacen("rise=0", "rise=9", 1),
        a.log.lines().take(5).collect::<Vec<_>>().join("\n"),
        format!("{}oops", a.log),
    ] {
        assert!(verify(&bad, None).is_err());
    }
}

#[test]
fn offset_clocks_and_bad_input() {
    assert!(battle(42, 500).is_err());
    for log in [
        "",
        "tm-local-v1 9 30\n500 🦀 -",
        "tm-local-v1 9 0\n500 P🦀 -",
        "unknown 1 2",
    ] {
        assert!(verify(log, None).is_err());
    }
    let game = battle(7, 125).unwrap();
    let mut times = game.log.lines().skip(1);
    assert!(times.next().unwrap().contains(" - |"));
    assert!(times.next().unwrap().starts_with("625 - "));
    let check = verify(&game.log, Some(624)).unwrap();
    assert_eq!(check.summary, game.summary);
    assert!(check.frame.unwrap().contains("t=500ms"));
}

#[test]
#[ignore = "release smoke test across timing offsets"]
fn replay_100_matches() {
    let mut cancellations = 0;
    let mut games = 0;
    for seed in 0..25 {
        for phase in [0, 125, 250, 499] {
            let report = battle(seed, phase).unwrap();
            let checked = verify(&report.log, None).unwrap();
            assert_eq!(report.log, checked.log);
            games += 1;
            cancellations += report
                .log
                .split_whitespace()
                .filter(|s| s.starts_with("cancel=") && *s != "cancel=0")
                .count();
        }
    }
    println!("{games} replays, {cancellations} cancellation events");
    assert!(cancellations > 0);
}

#[test]
#[ignore = "M2 paired release benchmark, 200 games"]
fn paired_greedy() {
    use tetrisbot::arena::duel;
    let workers: Vec<_> = (0..4)
        .map(|i| {
            std::thread::spawn(move || {
                let mut outcomes = [0usize; 3];
                let mut spins = 0;
                for seed in (i..100u64).step_by(4) {
                    // XOR swaps both the bag streams and holes without changing the clock.
                    for s in [seed, seed ^ 0xd1b54a32d192ed03] {
                        let report = duel(s, 12, 3, None).unwrap();
                        let checked = verify(&report.log, None).unwrap();
                        assert_eq!(report.log, checked.log);
                        let result = report.summary.split_whitespace().next().unwrap();
                        outcomes[match result {
                            "winner=P1" => 0,
                            "winner=P2" => 1,
                            _ => 2,
                        }] += 1;
                        spins += report
                            .log
                            .lines()
                            .filter(|line| line.contains("| P1 T/Full lines=2 "))
                            .count();
                    }
                }
                (outcomes, spins)
            })
        })
        .collect();
    let mut total = [0; 3];
    let mut tsd = 0;
    for w in workers {
        let (counts, spins) = w.join().unwrap();
        for i in 0..3 {
            total[i] += counts[i];
        }
        tsd += spins;
    }
    println!("beam vs greedy [W,L,D]={total:?} TSD={tsd}");
    assert_eq!(total.iter().sum::<usize>(), 200);
    assert!(tsd > 0);
}

#[test]
fn tbp_forfeit_is_not_a_topout() {
    let log = "tm-local-v1 1 0\n500 forfeit P2\nend winner=P1 reason=P2-forfeit time=500ms | P1 locks=0 attack=0 sent=0 | P2 locks=0 attack=0 sent=0\n";
    assert_eq!(verify(log, None).unwrap().log, log);
    assert!(verify(&log.replace("500 forfeit", "600 forfeit"), None).is_err());
}

#[test]
#[ignore = "spawn release TBP subprocess"]
fn subprocess_duel() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_tetrisbot"))
        .args(["duel", "self", "42"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{:?}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("winner="));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("P2=Tetrisbot") && !stderr.contains("resync=0"));
}

#[test]
#[ignore = "paired full-depth self-play"]
fn swapped_profiles_and_supplies_swap_the_trace() {
    use tetrisbot::{Weights, arena::selfplay};
    let baseline = Weights::default();
    let mut json = baseline.json();
    json["combo"] = 225.into();
    let variant = Weights::parse(&json.to_string()).unwrap();
    let a = selfplay(53, [baseline, variant]).unwrap();
    let b = selfplay(53 ^ 0xd1b54a32d192ed03, [variant, baseline]).unwrap();
    for report in [&a, &b] {
        assert_eq!(verify(&report.log, None).unwrap().log, report.log);
    }
    assert_eq!(a.log.lines().count(), b.log.lines().count());
    for (x, y) in a.log.lines().zip(b.log.lines()).skip(1) {
        let x: Vec<_> = x.split(" | ").collect();
        let y: Vec<_> = y.split(" | ").collect();
        assert_eq!(&x[1][3..], &y[2][3..]);
        assert_eq!(&x[2][3..], &y[1][3..]);
    }
}

#[test]
fn defence_drills_require_verified_normal_losses() {
    use tetrisbot::arena::diagnose;
    let game = battle(42, 0).unwrap();
    assert!(diagnose(&game.log, 0).is_err());
    assert!(diagnose(&game.log.replacen("send=0", "send=1", 1), 3).is_err());
    assert!(diagnose(&battle(42, 100).unwrap().log, 3).is_err());
    let result = diagnose(&game.log, 3).unwrap();
    assert_eq!(result["seed"], 42);
    for (w, n) in result["windows"]
        .as_array()
        .unwrap()
        .iter()
        .zip([1, 5, 10, 20])
    {
        assert_eq!(w["back"], n);
        assert_eq!(w["original"].as_array().unwrap().len(), n);
        for m in ["blind", "meter", "bag", "rescue", "tactics"] {
            let count = w[m]["actions"].as_array().unwrap().len();
            assert!((1..=n).contains(&count));
            if w[m]["alive"] == true {
                assert_eq!(count, n);
            }
        }
    }
    assert_eq!(result["windows"].as_array().unwrap().len(), 4);
}

#[test]
fn custom_match_clock_survives_replay_and_watch() {
    use tetrisbot::arena::{duel_at, watch};
    for period in [2000, 500, 308, 200] {
        let report = duel_at(42, 1, 1, None, Default::default(), period).unwrap();
        let log = &report.log;
        assert!(log.starts_with(if period == 500 {
            "tm-local-v1 "
        } else {
            "tm-local-v2 "
        }));
        assert_eq!(verify(log, None).unwrap().log, *log);
        assert_eq!(watch(log).unwrap()["period"], period);
        for (i, line) in log
            .lines()
            .skip(1)
            .take_while(|line| !line.starts_with("end "))
            .enumerate()
        {
            assert_eq!(
                line.split_whitespace()
                    .next()
                    .unwrap()
                    .parse::<u32>()
                    .unwrap(),
                (i as u32 + 1) * period
            );
        }
        if period != 500 {
            assert!(
                verify(
                    &log.replacen(&format!(" 0 {period}\n"), " 0 501\n", 1),
                    None
                )
                .is_err()
            );
        }
    }
}
