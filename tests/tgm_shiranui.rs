#![cfg(not(target_arch = "wasm32"))]

use tetrisbot::{
    Board, Piece,
    tgm::{
        Action, Config, Mode, Motion, Phase, Position, Speed, Style, VsState,
        shiranui::{End, Rules, battle, paired},
    },
};

// Replay an actual vertical I from the current spawn rather than awarding a clear by fiat.
fn four(s: &mut Position, empty: bool) -> u8 {
    s.board = Board([15; 10]);
    s.board.0[4] = 0;
    if !empty {
        s.board.0[0] |= 16;
    }
    let block = Piece::I.into();
    let (_, path) = Motion::new(&s.board, block, s.physics())
        .landings()
        .into_iter()
        .find(|(lock, _)| lock.cells == [(4, 0), (4, 1), (4, 2), (4, 3)])
        .unwrap();
    let (next, event) = s
        .play(
            &[block],
            &Action {
                hold: false,
                pre_hold_irs: None,
                path,
            },
        )
        .unwrap();
    assert_eq!(event.lines, 4);
    *s = next;
    event.attack
}

#[test]
fn tgm_type_can_commit_directly_without_a_separate_sonic_drop() {
    use tetrisbot::tgm::Drop;
    let s = Position::new(Mode::Shiranui, Style::Ars, 0);
    let motion = Motion::new(&s.board, Piece::O.into(), s.physics());
    let (lock, path) = motion
        .landings()
        .into_iter()
        .find(|(lock, _)| lock.cells == [(4, 0), (4, 1), (5, 0), (5, 1)])
        .unwrap();
    assert_eq!(lock.active, 1);
    assert_eq!(path.inputs[0].drop, Drop::ExtraUp);
    assert_eq!(motion.replay(&path).unwrap(), lock);
}

#[test]
fn four_lines_score_by_style_and_remember_visible_incoming() {
    for (style, first) in [(Style::Srs, 4), (Style::Ars, 5)] {
        let mut s = Position::new(Mode::Shiranui, style, 98);
        s.vs.pending = 8;
        assert_eq!(four(&mut s, false), first);
        assert_eq!(s.level, 103);
        assert_eq!(s.entry, 37);
        assert_eq!(
            s.vs,
            VsState {
                pending: 8 - first as u16,
                combo: 1,
                b2b: true
            }
        );
        assert_eq!(four(&mut s, false), first + 1);
        assert_eq!(s.vs.pending, 0);
        assert_eq!(four(&mut s, true), 10);
        assert_eq!(s.vs.combo, 3);
        assert_eq!(
            serde_json::from_str::<Position>(&serde_json::to_string(&s).unwrap()).unwrap(),
            s
        );
    }
}

#[test]
fn timings_and_level_cap_apply_to_both_styles() {
    for style in [Style::Srs, Style::Ars] {
        let speed = Speed::shiranui(899, style);
        assert_eq!(
            (
                speed.are,
                speed.line_are,
                speed.das,
                speed.lock,
                speed.clear
            ),
            (7, 7, 9, 30, 30)
        );
        assert_eq!(Speed::shiranui(900, style).lock, 17);
        let mut s = Position::new(Mode::Shiranui, style, 998);
        assert_eq!(s.physics().speed, Speed::shiranui(s.level, style));
        four(&mut s, false);
        assert_eq!((s.level, s.phase), (999, Phase::Complete));
    }
}

fn configs() -> [Config; 2] {
    [Config {
        depth: 1,
        width: 1,
        ..Config::default()
    }; 2]
}

#[test]
fn equal_bots_on_swapped_supplies_mirror_each_other() {
    let pair = paired(
        42,
        [Style::Srs; 2],
        configs(),
        Rules {
            round_frames: 720,
            delay_frames: 12,
            ..Rules::default()
        },
    )
    .unwrap();
    let [a, b] = &pair;
    assert_eq!(a.rounds.len(), b.rounds.len());
    assert!((2..=3).contains(&a.rounds.len()));
    assert_eq!(a.wins, [b.wins[1], b.wins[0]]);
    assert_eq!(a.winner, b.winner.map(|side| 1 - side));
    let mut score = [0; 2];
    for (x, y) in a.rounds.iter().zip(&b.rounds) {
        assert_ne!(x.seeds[0], x.seeds[1]);
        assert_eq!(x.seeds, [y.seeds[1], y.seeds[0]]);
        assert_eq!((x.frames, x.end), (y.frames, y.end));
        assert_eq!(x.winner, y.winner.map(|side| 1 - side));
        if let Some(i) = x.winner {
            score[i] += 1;
        }
        for (i, p) in x.players.iter().enumerate() {
            let q = &y.players[1 - i];
            assert_eq!(
                (p.raw, p.sent, p.level, p.locks),
                (q.raw, q.sent, q.level, q.locks)
            );
            assert_eq!(p.raw, p.sent + p.cancelled);
            assert_eq!(
                x.players[1 - i].sent,
                p.raised + p.cancelled + p.pending as u32
            );
            assert!(p.decisions >= p.locks && p.max_us >= p.p95_us);
            assert_eq!(p.mean_us, p.total_us / p.decisions as u64);
            assert_eq!(p.overrun, 0);
        }
    }
    assert_eq!(a.wins, score);
    assert!(serde_json::to_value(&pair).unwrap().is_array());
}

#[test]
fn a_deadline_never_plays_an_action_from_the_future() {
    use tetrisbot::tgm::{Supply, suggest};
    let rules = Rules {
        round_frames: 1,
        ..Rules::default()
    };
    let game = battle(23, [Style::Ars; 2], configs(), rules).unwrap();
    let mut at_limit = 0;
    let mut later = 0;
    for round in game.rounds {
        assert_eq!((round.frames, round.end), (1, End::Timeout));
        let state = Position::new(Mode::Shiranui, Style::Ars, 0);
        let mut levels = [0; 2];
        for (seat, p) in round.players.iter().enumerate() {
            let visible = Supply::new(&state, round.seeds[seat]).visible(&state, rules.previews);
            let plan = suggest(&state, &visible, configs()[seat]).unwrap().unwrap();
            if plan.event.lock.active == 1 {
                at_limit += 1;
                levels[seat] = 1;
            } else {
                later += 1;
            }
            assert_eq!(
                (p.level, p.locks, p.decisions),
                (levels[seat], u32::from(levels[seat]), 1)
            );
        }
        assert_eq!(
            round.winner,
            (levels[0] != levels[1]).then_some(usize::from(levels[1] > levels[0]))
        );
    }
    assert!(at_limit > 0 && later > 0);
}

#[test]
fn invalid_config_and_windows_fail_before_play() {
    for rules in [
        Rules {
            round_frames: 0,
            ..Rules::default()
        },
        Rules {
            round_frames: 7201,
            ..Rules::default()
        },
        Rules {
            previews: 7,
            ..Rules::default()
        },
    ] {
        assert!(battle(1, [Style::Srs; 2], configs(), rules).is_err());
    }
    let mut broken = configs();
    broken[1].depth = 0;
    assert!(battle(1, [Style::Ars; 2], broken, Rules::default()).is_err());
}

#[test]
fn shiranui_keeps_row_22_but_loses_on_overflow() {
    // Direct IRS down to row 22, then an ARS floor kick above the buffer.
    for (style, support, top, phase) in [
        (Style::Srs, 17, 21, Phase::Playing),
        (Style::Ars, 19, 23, Phase::TopOut),
    ] {
        let mut s = Position::new(Mode::Shiranui, style, 0);
        s.board.0[5] = 1 << support;
        let i = Piece::I.into();
        let (_, path) = Motion::new(&s.board, i, s.physics())
            .landings()
            .into_iter()
            .find(|(lock, _)| lock.cells.iter().map(|&(_, y)| y).max() == Some(top))
            .unwrap();
        let (after, _) = s
            .play(
                &[i],
                &Action {
                    hold: false,
                    pre_hold_irs: None,
                    path,
                },
            )
            .unwrap();
        assert_eq!(after.phase, phase);
        assert!(after.board.0.iter().any(|&col| col & (1 << 21) != 0));
        after.validate().unwrap();
    }
}

#[test]
fn adjacent_experiment_seeds_do_not_reuse_a_player_supply() {
    let rules = Rules {
        round_frames: 1,
        ..Rules::default()
    };
    let a = battle(42, [Style::Ars; 2], configs(), rules).unwrap();
    let b = battle(43, [Style::Ars; 2], configs(), rules).unwrap();
    let mut seeds = std::collections::HashSet::new();
    for round in a.rounds.iter().chain(&b.rounds) {
        for seed in round.seeds {
            assert!(seeds.insert(seed));
        }
    }
}
