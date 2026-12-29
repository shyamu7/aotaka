use super::*;
use crate::Piece::{self, *};

fn position(seed: u64, turn: u32, rate: f64, cols: [u64; 10], held: Piece) -> Player {
    let mut p = Player::new(seed, 0, Cadence::from_pps(rate).unwrap());
    for i in 1..turn {
        p.supply.take(i == 1);
        p.locks += 1;
        p.next += p.cadence.advance();
    }
    p.supply.held = Some(held);
    p.board = Board(cols);
    p.chain.b2b = true;
    for y in 0..40 {
        p.cells[y] = std::array::from_fn(|x| p.board.occupied(x, y).then_some('G'));
    }
    p
}

pub(in crate::arena) fn roofed_j() -> Player {
    position(
        610500,
        767,
        5.,
        [63, 63, 63, 63, 159, 511, 511, 416, 511, 1023],
        J,
    )
}

#[test]
fn both_quarter_buttons_still_matter_when_half_turns_are_enabled() {
    let mut p = position(
        626503 ^ super::super::clock::SWAP,
        362,
        5.,
        [1023, 527, 240, 255, 255, 1023, 1023, 255, 255, 255],
        I,
    );
    p.chain.streak = 3;
    p.chain.b2b = false;
    p.meter.push(p.next - 500, 2, 4);
    assert_eq!(p.supply.visible(), [Z, S, O, L, I, Z]);
    let action = "SADDDDDDDDDDAFCH";
    let mv = moves::replay(&p.board, I, &action[1..]).unwrap();
    assert_eq!(
        rotations::essential(&p, action, &mv.cells, true),
        ("ACF".into(), "ACF".into())
    );
    let l = p.lock(p.next, action).unwrap();
    assert_eq!(
        (l.dug, l.raw, l.sent, l.rise, p.chain.streak),
        (4, 5, 3, 0, 4)
    );
}

#[test]
fn only_held_j_can_dig_and_keep_the_streak() {
    let mut p = roofed_j();
    p.chain.streak = 1;
    assert_eq!(p.supply.visible(), [O, Z, I, J, T, O]);
    let f = rotations::clear_probe(&p).unwrap().unwrap();
    assert_eq!(f.kind, "only-both");
    assert_eq!(f.alternatives.len(), 1);
    let (name, action, detail) = &f.alternatives[0];
    assert_eq!(name, "flip");
    assert_eq!(action, "SLLDDDDDDDDDDDDDDRFH");
    assert_eq!(detail["first"]["dug"], 1);
    assert_eq!(detail["first"]["attack"], 0);
    assert!(!rotations::same_placement(&p, action, "PLLLLH"));
    assert!(rotations::same_placement(&p, "SFH", "SCCH"));
    assert!(!rotations::same_placement(&p, "SFH", "PH"));
    let mut blank = p.clone();
    // Changing provenance may change only the post-hoc label.
    blank.cells = [[None; 10]; 40];
    let g = rotations::clear_probe(&blank).unwrap().unwrap();
    assert_eq!(g.kind, "only-ren");
    assert_eq!(&g.alternatives[0].1, action);
    p.lock(p.next, action).unwrap();
    assert_eq!(p.chain.streak, 2);
}

#[test]
#[cfg(not(feature = "attack"))]
fn rotation_gate_rechecks_the_current_piece_and_both_kinds_of_hold() {
    let mut p = roofed_j();
    p.chain.streak = 1;
    let mut gate = Planner::new(Style::Spin180Gate, Default::default());
    let mut me = p.view(true);
    // The O has no new placements. Only the held J can continue.
    let expected = "SLLDDDDDDDDDDDDDDRFH";
    assert_eq!(gate.choose(me.clone(), None, None).unwrap(), expected);
    let mut ordinary = Planner::new(Style::Spin, Default::default());
    let mut empty = me.clone();
    empty.board = Board::default();
    assert_eq!(
        gate.choose(empty.clone(), None, None),
        ordinary.choose(empty, None, None)
    );
    assert_eq!(gate.info, ordinary.info);
    me.held = None;
    me.queue.swap(1, 3);
    assert!(moves::half_adds_lock(&me.board, me.queue[1]));
    let mut full = Planner::new(Style::Spin180, Default::default());
    assert_eq!(
        gate.choose(me.clone(), None, None),
        full.choose(me.clone(), None, None)
    );
    assert_eq!(gate.info, full.info);
    me.queue.swap(0, 1);
    assert_eq!(
        gate.choose(me.clone(), None, None),
        full.choose(me, None, None)
    );
    assert_eq!(gate.info, full.info);
}

#[test]
#[cfg(not(feature = "attack"))]
fn flip_probes_toggle_only_the_first_lock_and_require_the_recorded_rules() {
    for (base, other, alternative) in [
        (Style::Spin, Style::Spin180, "spin-180"),
        (Style::Spin180, Style::Spin, "spin"),
    ] {
        let styles = [base, Style::Tactics];
        let game = lab_at(23, styles, Default::default(), 180000).unwrap();
        let check = |players| rematches(&game.log, players, "flips", 1, 0, None);
        assert_eq!(
            check(styles).unwrap()["strategies"],
            json!([alternative, "flip"])
        );
        assert!(check([other, Style::Tactics]).is_err());
    }
}

#[test]
fn input_forks_require_one_real_turn_and_the_recorded_rotation_set() {
    let styles = [Style::Tactics; 2];
    let log = lab_at(42, styles, Default::default(), 60000).unwrap().log;
    let trial = |mode, turn| rematches(&log, styles, mode, 3, 2, turn);
    assert!(trial("input=PH", None).is_err());
    assert!(trial("input=PFH", Some(1)).is_err());
    assert!(trial("input=PLLLLLLLLLH", Some(1)).is_err());
    let [first, opponent] = recorded_actions(log.lines().nth(1).unwrap());
    let action = if first == "PH" { "PLH" } else { "PH" };
    let data = trial(&format!("input={action}"), Some(1)).unwrap();
    assert_eq!(data["strategies"], json!(["input"]));
    let runs = data["cases"][0]["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 3);
    for sample in runs {
        assert_eq!(
            sample["original"]["trace"][0],
            json!([60000, first, opponent])
        );
        assert_eq!(
            sample["input"]["trace"][0],
            json!([60000, action, opponent])
        );
    }
}

#[test]
#[cfg(not(feature = "attack"))]
fn pc_cover_reserves_the_attack_only_with_a_known_exposed_pc() {
    // 626202-1. The ordinary 180° beam loses PRRRAH after depth three.
    let mut me = position(
        626202 ^ super::super::clock::SWAP,
        339,
        2.,
        [
            65055, 32767, 98303, 124896, 131071, 40959, 65535, 63999, 262143, 524287,
        ],
        L,
    );
    me.chain = Chain {
        streak: 1,
        b2b: false,
    };
    let enemy = position(626202, 339, 2., [3, 3, 3, 3, 7, 7, 7, 1, 0, 0], I);
    assert_eq!(me.supply.visible(), [J, I, Z, O, Z, O]);
    assert_eq!(enemy.supply.visible(), [L, S, T, O, I, Z]);
    let mut p = Planner::new(Style::Spin180Cover, Default::default());
    p.turns = 338;
    p.trace = Some(vec![]);
    let choose = |p: &mut Planner, offset| {
        p.choose_at(me.view(true), Some(enemy.opponent_view()), offset, None)
            .unwrap()
    };
    assert_eq!(choose(&mut p, Some(0)), "PRRRAH");
    let trace = p.trace.as_ref().unwrap().last().unwrap();
    assert_eq!(trace["best"], "SLLLADDDDFH");
    // The beam protects available attack. Spending more on the predicted
    // PC can reduce how much we would send against that particular reply.
    for (route, cancelled, sent) in [
        (&trace["chosen_route"], 1, 2),
        (&trace["cover_check"]["route"], 3, 0),
    ] {
        assert_eq!(route["net"], 3);
        assert_eq!(route["cover_cancel"], cancelled);
        assert_eq!(route["net"].as_u64().unwrap() - cancelled, sent);
    }
    assert_eq!(trace["cover_check"]["chosen"], true);
    assert_eq!(p.route.report()["prefix"], 0);
    assert!(!p.avoid_dry_root);
    assert_eq!(choose(&mut p, None), "SLLLADDDDFH");
    assert_eq!(p.alert_report()["active"], false);
    assert_eq!((p.rescored, p.switched), (1, 1));
}

#[test]
fn delaying_a_double_can_keep_the_same_field_and_group_ten_lines() {
    // 610204-0, turn 71. Isolate the two legal orders before adding
    // opponent responses in the paired fork runner.
    let mut wait = position(610204, 71, 2., [31, 31, 31, 15, 4, 3, 119, 31, 31, 31], T);
    assert_eq!(wait.supply.visible(), [I, S, T, O, L, Z]);
    assert!(ready_double(&wait.view(true), moves::Rotations::Quarter));
    let mut now = wait.clone();
    let spin = format!("SRA{}AH", "D".repeat(17));
    let follow = format!("PRA{}AH", "D".repeat(17));
    assert_eq!(wait.lock(wait.next, "PLLLH").unwrap().raw, 0);
    assert_eq!(wait.lock(wait.next, &spin).unwrap().sent, 5);
    assert_eq!(now.lock(now.next, &spin).unwrap().sent, 5);
    assert_eq!(now.lock(now.next, "SLLLH").unwrap().raw, 0);
    assert_eq!(wait.board, now.board);
    assert_eq!(wait.supply.held, now.supply.held);
    assert_eq!(wait.supply.visible(), now.supply.visible());
    assert_eq!(wait.chain.b2b, now.chain.b2b);
    for p in [&mut wait, &mut now] {
        let second = p.lock(p.next, &follow).unwrap();
        assert!(second.double);
        assert_eq!(second.sent, 5);
    }
    assert_eq!((wait.chain.streak, now.chain.streak), (2, 1));
}

#[test]
fn waiting_a_lock_fails_on_a_due_packet_but_not_one_ms_earlier() {
    // 612282-0, turn 265, 2.75 vs 3.025 PPS, opponent sent at 95537.
    let base = position(
        612282,
        265,
        2.75,
        [1023, 1023, 2047, 4095, 1023, 511, 159, 127, 3808, 4095],
        L,
    );
    assert_eq!(base.next, 96364);
    assert_eq!(base.supply.visible(), [T, I, T, J, O, L]);
    assert!(ready_double(&base.view(true), moves::Rotations::Quarter));
    let mut now = base.clone();
    now.meter.push(95537, 5, 5);
    let mut wait = now.clone();
    let double = format!("PRRRA{}AH", "D".repeat(12));
    let first = now.lock(now.next, &double).unwrap();
    assert!(first.double);
    assert_eq!((first.raw, first.sent, first.rise), (5, 0, 0));
    assert_eq!(wait.lock(wait.next, "SCH").unwrap().rise, 5);
    let mut delayed = base;
    delayed.meter.push(delayed.next - 499, 5, 5);
    assert_eq!(delayed.lock(delayed.next, "SCH").unwrap().rise, 0);
    let next = delayed
        .lock(delayed.next, &double.replacen('P', "S", 1))
        .unwrap();
    assert!(next.double);
    assert_eq!((next.raw, next.sent, next.rise), (5, 0, 0));
}

#[test]
fn large_meters_are_compact_only_on_waits_and_the_judge_is_complete() {
    let mut p = Player::new(421, 0, 180000);
    for i in 0..500 {
        p.meter.push(i, 3, 2);
    }
    assert!(p.snapshot(true).contains("pending=1500 packets=carry"));
    assert!(p.snapshot(false).contains("(3, 999)"));
    assert_eq!(p.opponent_view().packets.len(), 128);
    assert_eq!(p.view(true).due(), 1500);
    assert_eq!(p.lock(180000, "PH").unwrap().rise, 1500);
    assert_eq!(p.meter.pending(), 0);
    assert!(p.dead);
}

#[cfg(not(feature = "attack"))]
#[test]
fn a_real_second_single_pc_survives_but_an_exposed_fifth_lock_pc_is_discounted() {
    // Both decisions are from 614213-0. Retain only public enemy cells and
    // the known six pieces on either side. Neither future is a planner input.
    let seed = 614213;
    let foe = seed ^ clock::SWAP;
    let a = position(seed, 237, 2., [0, 0, 0, 0, 3, 3, 3, 3, 3, 3], O);
    let mut b = position(
        foe,
        237,
        2.,
        [511, 1023, 511, 388, 507, 255, 127, 255, 255, 255],
        Z,
    );
    b.chain = Chain {
        streak: 4,
        b2b: false,
    };
    b.meter.push(b.next - 500, 4, 1);
    let pair = [a, b];
    for style in [
        Style::Spin,
        Style::SpinFlow,
        Style::PcRisk,
        Style::SpinCheck,
        Style::SpinTie,
    ] {
        let (action, detail) = decide(&pair, style, "original").unwrap();
        assert_eq!(action, "PLLLH");
        assert_eq!(detail["route"]["pc_at"], 2);
        assert!(
            detail["trace"]
                .as_array()
                .unwrap()
                .iter()
                .all(|v| v.get("single_check").is_none())
        );
    }
    let mut play = pair[0].clone();
    assert!(play.lock(play.next, "PLLLH").unwrap().dry_single());
    let second = play.lock(play.next, "PLLLH").unwrap();
    assert!(second.pc);
    assert_eq!(second.sent, 10);

    let mut a = position(seed, 244, 2., [7, 7, 6, 0, 0, 2, 3, 7, 7, 7], T);
    let mut b = position(
        foe,
        244,
        2.,
        [
            1048575, 1048575, 524287, 136191, 258047, 131071, 131071, 262143, 262143, 261120,
        ],
        S,
    );
    a.chain.b2b = false;
    b.chain.b2b = false;
    assert_eq!(a.supply.visible(), [S, J, I, T, L, S]);
    assert_eq!(b.supply.visible(), [I, I, T, O, L, Z]);
    let pair = [a, b];
    let (old, detail) = decide(&pair, Style::Spin, "original").unwrap();
    assert_eq!(old, "PAH");
    assert_eq!(detail["enemy"], json!([0, 4, 1]));
    assert_eq!(detail["route"]["pc_at"], 5);
    assert_eq!(detail["route"]["pc_risk"], 5);
    let (new, detail) = decide(&pair, Style::PcRisk, "original").unwrap();
    assert_eq!(new, "PRCH");
    assert_eq!(detail["route"]["doubles"][0], 3);
    let (checked, detail) = decide(&pair, Style::SpinCheck, "original").unwrap();
    let last = detail["trace"].as_array().unwrap().last().unwrap();
    let check = &last["single_check"];
    assert_eq!(checked, new);
    assert_eq!(check["original"], old);
    assert_eq!(check["alternate"], new);
    assert_eq!(check["chosen"], true);
    assert_eq!(check["comparison"][1], check["alternative_score"][1]);
    assert!(
        check["alternative_score"][0].as_i64().unwrap()
            >= check["comparison"][0].as_i64().unwrap() + 250
    );
    let mut pressure = pair.clone();
    pressure[0].meter.push(pressure[0].next - 1, 1, 2);
    let (control, _) = decide(&pressure, Style::Spin, "original").unwrap();
    assert_eq!(
        decide(&pressure, Style::SpinTie, "original").unwrap().0,
        control
    );
    let (checked, detail) = decide(&pressure, Style::SpinCheck, "original").unwrap();
    assert_eq!(control, checked);
    assert!(
        detail["trace"]
            .as_array()
            .unwrap()
            .iter()
            .all(|v| v.get("single_check").is_none())
    );
    let mut planner = Planner::new(Style::PcRisk, Default::default());
    let unknown = planner
        .choose_at(
            pair[0].view(true),
            Some(pair[1].opponent_view()),
            None,
            None,
        )
        .unwrap();
    assert_eq!(unknown, old);
    let mut play = pair[0].clone();
    assert!(play.lock(play.next, &old).unwrap().dry_single());
    assert!(play.lock(play.next, "SRCCH").unwrap().dry_single());
    play.meter.push(play.next - 500, 4, 3);
    assert_eq!(play.lock(play.next, "SLLLCCH").unwrap().rise, 4);
}
