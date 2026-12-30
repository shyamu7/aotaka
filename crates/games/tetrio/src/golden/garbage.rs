use super::*;
use crate::planner::rise;

fn number(v: &Value) -> u32 {
    v.as_u64().unwrap().try_into().unwrap()
}

// No network layer in Duel. Project the existing packet to a local, known
// arrival. The issuer and confirmation bit are outside this ordering check.
#[test]
fn same_frame_receipt_preserves_the_head() {
    let f = fixture!("garbage-receive-same-frame-fifo");
    let before = &f["input"]["state"]["garbage"]["packets"][0];
    let added = &f["input"]["action"]["packet"];
    let frame = number(&added["arrivalFrame"]);
    let mut duel = Duel::default();
    let original = Packet {
        frame: number(&before["arrivalFrame"]),
        index: 0,
        lines: before["amount"].as_u64().unwrap(),
    };
    assert_eq!(original.frame, frame);
    duel.players[0].queue.push_back(original);
    // A quad supplies the incoming four lines through the live sender.
    let quad = Lock {
        lines: 4,
        ..Lock::default()
    };
    let out = duel.step(frame, [None, Some(quad)]).unwrap();
    assert_eq!(added["amount"], out[1].as_ref().unwrap().sent[0]);
    let actual: Vec<_> = duel.players[0]
        .queue
        .iter()
        .map(|p| (p.frame, p.lines))
        .collect();
    let expected: Vec<_> = f["expected"]["nextState"]["garbage"]["packets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (number(&p["arrivalFrame"]), p["amount"].as_u64().unwrap()))
        .collect();
    assert_eq!(actual, expected);
}

#[test]
fn eligible_garbage_waits_for_a_non_clearing_lock() {
    let f = fixture!("tick-does-not-tank");
    let mut duel = Duel::default();
    duel.players[0].queue = packets(&f["input"]["state"]["garbage"]["packets"]);
    let after = packets(&f["expected"]["nextState"]["garbage"]["packets"]);
    // The source uses a virtual tank clock. Also cross the local activation
    // boundary without locking to make sure the queue really is eligible.
    let ready = after[0].frame + 20;
    for frame in [
        number(&f["input"]["action"]["fromFrame"]),
        number(&f["input"]["action"]["toFrame"]),
        ready,
    ] {
        assert_eq!(duel.step(frame, [None, None]).unwrap(), [None, None]);
        assert_eq!(duel.players[0].queue, after);
    }
    let out = duel.step(ready + 1, [Some(Lock::default()), None]).unwrap();
    assert_eq!(out[0].as_ref().unwrap().risen, Vec::from(after));
    assert_eq!(duel.pending(), [0, 0]);
}

fn check_tank(risen: &[Packet], tank: &Value) {
    let actual: Vec<_> = risen
        .iter()
        .flat_map(|p| std::iter::repeat_n((p.frame, p.index), p.lines as usize))
        .collect();
    let inserted = packets(&tank["inserted"]);
    let expected: Vec<_> = inserted
        .iter()
        .map(|p| {
            assert_eq!(p.lines, 1);
            (p.frame, p.index)
        })
        .collect();
    assert_eq!(actual, expected);
}

#[test]
fn tank_budget_spans_packet_boundaries() {
    let f = fixture!("garbage-tank");
    for c in f["cases"].as_array().unwrap() {
        let action = &c["input"]["action"];
        let mut player = Player {
            queue: packets(&c["input"]["garbage"]["packets"]),
            ..Default::default()
        };
        let mut risen = vec![];
        let used = player.consume(
            action["cap"].as_u64().unwrap(),
            number(&action["frame"]),
            |p| risen.push(p),
        );
        let expected = &c["expected"];
        check_tank(&risen, &expected["tankResult"]);
        assert_eq!(player.queue, packets(&expected["nextGarbage"]["packets"]));
        assert_eq!(
            expected["nextGarbage"]["capState"]["consumedThisTick"],
            used
        );
    }
}

#[test]
fn no_clear_lock_then_rise_with_supplied_holes() {
    for f in [
        fixture!("placement-no-clear-tank"),
        fixture!("placement-tank-cap-boundary"),
        fixture!("placement-messiness-hole-columns"),
    ] {
        let (lock, mut board) = resolve(&f);
        assert_eq!(lock.lines, 0);
        let state = &f["input"]["state"];
        let expected = &f["expected"];
        let tank = &expected["tankResult"];
        let mut duel = Duel::default();
        let input = packets(&state["garbage"]["packets"]);
        let frame = number(&state["time"]["logicalFrame"]);
        duel.players[0].queue = input.clone();
        // Upstream arrivals are eligible by 101. Local packets sent at 100
        // become eligible at 120. Test both sides of the actual boundary.
        let ready = input[0].frame + 20;
        for time in [frame, ready - 1] {
            let mut early = duel.clone();
            let result = early.step(time, [Some(lock), None]).unwrap();
            assert!(result[0].as_ref().unwrap().risen.is_empty());
            assert_eq!(early.players[0].queue, input);
        }
        let mut risen = duel.step(ready, [Some(lock), None]).unwrap()[0]
            .take()
            .unwrap()
            .risen;
        if f["id"] == "placement-tank-cap-boundary" {
            // This ruleset uses cap=2. Local cap=8 consumes all four.
            assert_eq!(risen, Vec::from(input.clone()));
            let player = &mut duel.players[0];
            player.queue = input;
            risen.clear();
            player.consume(2, ready, |p| risen.push(p));
        }
        check_tank(&risen, tank);
        assert_eq!(duel.players[0].queue, packets(&tank["deferred"]));
        assert_eq!(
            duel.players[0].queue,
            packets(&expected["nextState"]["garbage"]["packets"])
        );
        // Compare insertion order and final board independently of hole RNG.
        let rows = tank["inserted"].as_array().unwrap();
        let overflow = rise(&mut board, &risen, |p| {
            let mut holes = rows
                .iter()
                .filter(|r| r["packetId"] == p.index)
                .map(|r| number(&r["holeColumn"]) as usize);
            let hole = holes.next().unwrap();
            assert!(holes.all(|x| x == hole));
            hole
        })
        .is_none();
        assert_eq!(tank["toppedOut"], overflow);
        assert_eq!(field(&expected["nextState"]["board"]), board);
    }
}
