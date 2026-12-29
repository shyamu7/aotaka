use tetrisbot::{
    Board, Piece, Spin,
    games::tetrio::{self, *},
};

fn clear(lines: u8) -> Lock {
    Lock {
        lines,
        ..Lock::default()
    }
}

fn mini(piece: Piece, n: u8) -> Lock {
    Lock {
        rotation: Some(Rotation {
            piece,
            immobile: true,
            t_spin: Spin::None,
        }),
        ..clear(n)
    }
}

#[test]
fn league_table_for_ordinary_mini_and_full_at_ren_zero_through_sixteen() {
    // The unscaled regular packet only. Rows are base values after applying
    // the B2B continuation bonus. See docs/tetrio-s2-allspin.md.
    const TABLE: [[u64; 17]; 8] = [
        [0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 3],
        [1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5],
        [2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10],
        [3, 3, 4, 5, 6, 6, 7, 8, 9, 9, 10, 11, 12, 12, 13, 14, 15],
        [4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20],
        [
            5, 6, 7, 8, 10, 11, 12, 13, 15, 16, 17, 18, 20, 21, 22, 23, 25,
        ],
        [
            6, 7, 9, 10, 12, 13, 15, 16, 18, 19, 21, 22, 24, 25, 27, 28, 30,
        ],
        [
            7, 8, 10, 12, 14, 15, 17, 19, 21, 22, 24, 26, 28, 29, 31, 33, 35,
        ],
    ];
    for (lock, initial, continued) in [
        (clear(1), 0, 0),
        (clear(2), 1, 1),
        (clear(3), 2, 2),
        (clear(4), 4, 5),
        (mini(Piece::S, 1), 0, 1),
        (mini(Piece::Z, 2), 1, 2),
        (mini(Piece::J, 1), 0, 1),
        (mini(Piece::L, 3), 2, 3),
        (mini(Piece::I, 2), 1, 2),
        (mini(Piece::T, 1), 0, 1),
        (full(1), 2, 3),
        (full(2), 4, 5),
        (full(3), 6, 7),
    ] {
        for (chained, row) in [(false, initial), (true, continued)] {
            for (ren, &damage) in TABLE[row].iter().enumerate() {
                let mut d = Duel::default();
                // Enter this lock with precisely REN previous clears. Only the
                // last is special, so a breaking clear cannot release a Surge.
                if ren == 0 && chained {
                    play(&mut d, 0, clear(4));
                    play(&mut d, 1, clear(0));
                }
                for i in 0..ren {
                    let n = if chained && i + 1 == ren { 4 } else { 1 };
                    play(&mut d, i as u32, clear(n));
                }
                let out = play(&mut d, 20, lock);
                assert_eq!(out.combo, Some(ren as u32));
                assert_eq!(
                    out.raw.iter().sum::<u64>(),
                    damage,
                    "{lock:?} ren={ren} chained={chained}"
                );
                assert_eq!(out.raw.len(), usize::from(damage > 0));
                assert_eq!(out.b2b, (continued > initial).then_some(u32::from(chained)));
            }
        }
    }
}

#[test]
fn recorded_choices_distinguish_surge_from_stored_charge_and_pc() {
    // Reconstruct counters only. No opponent means no assertion about net sends.
    let mut d = Duel::default();
    for i in 0..30 {
        play(&mut d, i * 2, mini(Piece::J, 1));
        play(&mut d, i * 2 + 1, clear(0));
        if i == 8 {
            let mut pc = mini(Piece::S, 2);
            pc.perfect_clear = true;
            let out = play(&mut d.clone(), 1411, pc);
            assert_eq!(out.raw, [2, 5]);
            assert_eq!(out.charge(), 9);
        }
    }
    let extend = play(&mut d.clone(), 2243, mini(Piece::S, 1));
    assert_eq!(extend.raw, [1]);
    assert_eq!(extend.charge(), 30);
    let spend = play(&mut d, 2243, clear(3));
    assert_eq!(spend.released, 29);
    assert_eq!(spend.raw, [10, 10, 9, 2]);
    assert_eq!(spend.b2b, None);
}

fn play(duel: &mut Duel, frame: u32, lock: Lock) -> Outcome {
    duel.step(frame, [Some(lock), None]).unwrap()[0]
        .take()
        .unwrap()
}

#[test]
fn charged_opening_counts_spins_through_empty_locks() {
    let mut duel = Duel::default();
    // Chargespin v3: TSS, LSS, TSS, SSS, TSD, with gaps between clears.
    for (i, (piece, lines, expected)) in [
        (Piece::T, 1, 2),
        (Piece::L, 1, 1),
        (Piece::T, 1, 3),
        (Piece::S, 1, 1),
        (Piece::T, 2, 5),
    ]
    .into_iter()
    .enumerate()
    {
        let frame = i as u32 * 3;
        let mut lock = clear(lines);
        lock.rotation = Some(Rotation {
            piece,
            immobile: true,
            t_spin: if piece == Piece::T {
                Spin::Full
            } else {
                Spin::None
            },
        });
        let out = play(&mut duel, frame, lock);
        assert_eq!(out.raw, [expected]);
        assert_eq!(out.b2b, Some(i as u32));
        assert_eq!(out.combo, Some(0));
        let idle = play(&mut duel, frame + 1, clear(0));
        assert_eq!(idle.b2b, out.b2b);
        assert_eq!(idle.combo, None);
        assert!(idle.raw.is_empty());
    }
    let release = play(&mut duel, 15, clear(2));
    assert_eq!(release.b2b, None);
    assert_eq!(release.raw, [1, 1, 2, 1]);
}

#[test]
fn ren_scales_the_finisher_and_single_floor_but_not_surge() {
    let mut duel = Duel::default();
    for (frame, expected) in [0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 3]
        .into_iter()
        .enumerate()
    {
        let out = play(&mut duel, frame as u32, clear(1));
        assert_eq!(out.raw.iter().sum::<u64>(), expected);
        assert_eq!(out.combo, Some(frame as u32));
    }
    let mut duel = Duel::default();
    for (frame, expected) in [4, 6, 7, 8, 10, 11, 12, 13, 15].into_iter().enumerate() {
        assert_eq!(play(&mut duel, frame as u32, clear(4)).raw, [expected]);
    }
    assert_eq!(play(&mut duel, 9, clear(2)).raw, [3, 3, 2, 3]);
    assert_eq!(play(&mut duel, 10, clear(4)).raw, [14]);
}

#[test]
fn pc_adds_its_own_packet_and_dig_bonus_is_flat() {
    let mut duel = Duel::default();
    let pc = Lock {
        perfect_clear: true,
        ..clear(2)
    };
    let first = play(&mut duel, 0, pc);
    assert_eq!(first.raw, [1, 5]);
    assert_eq!(first.b2b, Some(0));
    play(&mut duel, 1, clear(0));
    assert_eq!(play(&mut duel, 2, pc).raw, [2, 5]);
    // At 240s m=1.48. 5*1.25*1.48 -> 9, plus one even for four garbage lines.
    let out = play(
        &mut duel,
        14400,
        Lock {
            lines: 4,
            garbage_lines: 4,
            ..pc
        },
    );
    assert_eq!((out.raw, out.b2b), (vec![10, 7], Some(2)));
    let normal = play(
        &mut duel,
        14401,
        Lock {
            garbage_lines: 1,
            ..clear(2)
        },
    );
    assert_eq!(normal.raw, [2]);
    assert_eq!(normal.b2b, None);
}

fn full(lines: u8) -> Lock {
    Lock {
        rotation: Some(Rotation {
            piece: Piece::T,
            immobile: false,
            t_spin: Spin::Full,
        }),
        ..clear(lines)
    }
}

#[test]
fn zero_passthrough_offsets_matching_prefixes_without_repacking_pc() {
    let mut duel = Duel::default();
    let pc = Lock {
        perfect_clear: true,
        ..clear(2)
    };
    for (i, locks) in [[pc, full(2)], [full(2), pc]].into_iter().enumerate() {
        let [a, b] = duel.step(i as u32, locks.map(Some)).unwrap();
        let (a, b) = (a.unwrap(), b.unwrap());
        if i == 0 {
            assert_eq!(a.raw, [1, 5]);
            assert_eq!(a.sent, [2]);
            assert!(b.sent.is_empty());
            assert_eq!((a.crossed, b.crossed), (4, 4));
            assert_eq!(duel.pending(), [0, 2]);
        } else {
            // B's 2+5 consumes its old 2 first. A's TSD at REN1 sends 6.
            assert_eq!(b.cancelled, 2);
            assert_eq!(a.crossed, 5);
            assert_eq!(a.sent, [1]);
            assert_eq!(duel.pending(), [0, 1]);
        }
    }
}

fn send_to_first(duel: &mut Duel, frame: u32, lock: Lock) {
    duel.step(frame, [None, Some(lock)]).unwrap();
}

#[test]
fn fourteenth_lock_doubles_defense_only_and_can_cancel_before_activation() {
    for (turn, left) in [(14, 0), (15, 3)] {
        let mut duel = Duel::default();
        for frame in 1..turn {
            play(&mut duel, frame, clear(0));
        }
        // 2+5 from a Triple PC.
        send_to_first(
            &mut duel,
            turn,
            Lock {
                perfect_clear: true,
                ..clear(3)
            },
        );
        let out = play(&mut duel, turn + 1, clear(4));
        assert_eq!(duel.pending(), [left, 0]);
        assert_eq!(out.cancelled, 7 - left);
        assert_eq!(out.extra_cancelled, if turn == 14 { 3 } else { 0 });
        assert!(out.sent.is_empty());
    }
    let mut duel = Duel::default();
    send_to_first(&mut duel, 1, clear(3));
    let out = play(&mut duel, 2, clear(4));
    assert_eq!((out.sent, out.extra_cancelled), (vec![2], 0));
}

#[test]
fn equal_pending_and_sent_distinguishes_patch_notes_from_triangle() {
    for (equal, left) in [(false, 2), (true, 0)] {
        let mut duel = Duel::new(Assumptions {
            boost_on_equal: equal,
            ..Default::default()
        });
        play(&mut duel, 0, clear(4));
        send_to_first(&mut duel, 1, full(3)); // Six less four = two.
        send_to_first(&mut duel, 2, clear(0));
        send_to_first(&mut duel, 3, clear(3));
        assert_eq!(duel.pending(), [4, 0]);
        for frame in 4..16 {
            play(&mut duel, frame, clear(0));
        }
        play(&mut duel, 16, clear(3));
        assert_eq!(duel.pending(), [left, 0]);
    }
}

#[test]
fn rising_keeps_packet_identity_and_respects_delay_blocking_and_cap() {
    let mut duel = Duel::default();
    send_to_first(&mut duel, 0, full(3));
    send_to_first(&mut duel, 1, clear(4)); // 6+6
    assert!(play(&mut duel, 19, clear(0)).risen.is_empty());
    let mut exact = duel.clone();
    assert_eq!(
        play(&mut exact, 20, clear(0)).risen,
        [Packet {
            frame: 0,
            index: 0,
            lines: 6
        }]
    );
    assert!(play(&mut duel, 20, clear(1)).risen.is_empty());
    assert_eq!(duel.pending(), [12, 0]);
    assert_eq!(
        play(&mut duel, 21, clear(0)).risen,
        [
            Packet {
                frame: 0,
                index: 0,
                lines: 6
            },
            Packet {
                frame: 1,
                index: 0,
                lines: 2
            }
        ]
    );
    assert_eq!(duel.pending(), [4, 0]);
    assert_eq!(
        play(&mut duel, 22, clear(0)).risen,
        [Packet {
            frame: 1,
            index: 0,
            lines: 4
        }]
    );
    let mut late = Duel::new(Assumptions {
        activate_after_boundary: true,
        ..Default::default()
    });
    send_to_first(&mut late, 0, clear(2));
    assert!(play(&mut late, 20, clear(0)).risen.is_empty());
    assert_eq!(play(&mut late, 21, clear(0)).risen[0].lines, 1);
}

#[test]
fn invalid_or_repeated_frame_never_advances_either_side() {
    let mut duel = Duel::default();
    for bad in [
        clear(5),
        Lock {
            garbage_lines: 2,
            ..clear(1)
        },
        Lock {
            perfect_clear: true,
            ..clear(0)
        },
        full(4),
    ] {
        assert_eq!(
            duel.step(10, [Some(clear(4)), Some(bad)]),
            Err(Error::InvalidLock)
        );
        assert_eq!(duel.pending(), [0, 0]);
    }
    assert_eq!(play(&mut duel, 10, clear(4)).raw, [4]);
    for frame in [10, 9] {
        assert_eq!(
            duel.step(frame, [None, Some(full(3))]),
            Err(Error::FrameOrder)
        );
    }
    assert_eq!(duel.pending(), [0, 4]);
    assert_eq!(play(&mut duel, 11, clear(4)).raw, [6]);
}

#[test]
fn all_mini_plus_falls_back_only_for_immobile_rotations() {
    for (piece, immobile, t_spin, expected, damage) in [
        (Piece::T, false, Spin::Full, Spin::Full, 5),
        (Piece::T, true, Spin::Full, Spin::Full, 5),
        (Piece::T, false, Spin::Mini, Spin::Mini, 2),
        (Piece::T, true, Spin::None, Spin::Mini, 2),
        (Piece::T, false, Spin::None, Spin::None, 1),
        (Piece::J, true, Spin::None, Spin::Mini, 2),
        (Piece::Z, false, Spin::None, Spin::None, 1),
        (Piece::I, true, Spin::None, Spin::Mini, 2),
    ] {
        let event = Lock {
            garbage_lines: 2,
            rotation: Some(Rotation {
                piece,
                immobile,
                t_spin,
            }),
            ..clear(2)
        };
        assert_eq!(event.spin(), expected);
        assert_eq!(play(&mut Duel::default(), 0, event).raw, [damage]);
    }
    let mut duel = Duel::default();
    for frame in 0..6 {
        let out = play(&mut duel, frame, clear(4));
        assert_eq!(out.charge(), [0, 0, 0, 0, 4, 5][frame as usize]);
    }
    let zero = play(&mut duel, 6, full(0));
    assert_eq!(zero.charge(), 5);
    let release = play(&mut duel, 7, clear(1));
    assert_eq!(release.released, 5);
    assert_eq!(release.raw, [2, 2, 1]);
    assert_eq!(release.charge(), 0);
    assert_eq!(play(&mut duel, 8, clear(1)).released, 0);
}

#[test]
fn opener_comparison_can_be_rechecked_between_regular_and_pc_packets() {
    for (once, left) in [(false, 1), (true, 0)] {
        let mut duel = Duel::new(Assumptions {
            boost_once_per_lock: once,
            ..Default::default()
        });
        play(
            &mut duel,
            0,
            Lock {
                perfect_clear: true,
                ..clear(3)
            },
        ); // sent 7
        send_to_first(
            &mut duel,
            1,
            Lock {
                perfect_clear: true,
                ..full(3)
            },
        ); // TST absorbs 7 with credit, PC sends 5
        send_to_first(&mut duel, 2, clear(0));
        send_to_first(&mut duel, 3, clear(4)); // +5
        assert_eq!(duel.pending(), [10, 0]);
        let out = play(
            &mut duel,
            4,
            Lock {
                perfect_clear: true,
                ..clear(2)
            },
        );
        assert_eq!(out.raw, [2, 5]); // 10 > 7 before first packet, 6 < 7 after
        assert_eq!(duel.pending(), [left, 0]);
    }
}

#[test]
fn synthetic_immobile_i_quad_uses_reference_spin_quad_entry() {
    // Triangle has a special spin-quad row. This is a scorer input, not a
    // claim that this exact lock can be reached with SRS+.
    let lock = Lock {
        rotation: Some(Rotation {
            piece: Piece::I,
            immobile: true,
            t_spin: Spin::None,
        }),
        ..clear(4)
    };
    assert_eq!(play(&mut Duel::default(), 0, lock).raw, [10]);
}

#[test]
fn three_packet_surge_keeps_distinct_indices_and_scales_before_splitting() {
    let mut duel = Duel::default();
    for frame in 0..5 {
        play(&mut duel, frame, clear(4));
    }
    play(&mut duel, 5, clear(0));
    let mut later = duel.clone();
    let out = play(&mut duel, 6, clear(2));
    assert_eq!(out.sent, [1, 1, 2, 1]);
    // Clear old attacks with zero-line locks; the four new packets are not yet active.
    for frame in 20..=25 {
        send_to_first(&mut duel, frame, clear(0));
    }
    assert_eq!(duel.pending(), [0, 5]);
    let out = duel.step(26, [None, Some(clear(0))]).unwrap()[1]
        .take()
        .unwrap();
    assert_eq!(
        out.risen
            .iter()
            .map(|p| (p.frame, p.index, p.lines))
            .collect::<Vec<_>>(),
        [(6, 0, 1), (6, 1, 1), (6, 2, 2), (6, 3, 1)]
    );
    assert_eq!(play(&mut later, 14400, clear(2)).raw, [2, 2, 1, 1]);
}

#[test]
fn both_sides_conserve_lines_across_asynchronous_locks_and_margin_time() {
    let mut duel = Duel::default();
    let mut mirrored = duel.clone();
    let events = [
        None,
        Some(clear(0)),
        Some(clear(1)),
        Some(clear(2)),
        Some(full(3)),
        Some(clear(4)),
        Some(Lock {
            perfect_clear: true,
            ..clear(2)
        }),
        Some(clear(0)),
        Some(full(1)),
    ];
    for i in 0..1024 {
        let a = events[i % events.len()];
        let b = events[(i / 9 + i * 5) % events.len()];
        let before = duel.pending();
        let frame = i as u32 * 23;
        let outcomes = duel.step(frame, [a, b]).unwrap();
        let [right, left] = mirrored.step(frame, [b, a]).unwrap();
        assert_eq!(outcomes, [left, right]);
        let out = outcomes.map(Option::unwrap_or_default);
        for side in 0..2 {
            let player = &out[side];
            let risen = player.risen.iter().map(|p| p.lines).sum::<u64>();
            assert!(risen <= 8);
            assert_eq!(
                player.raw.iter().sum::<u64>() + player.extra_cancelled,
                player.cancelled + player.crossed + player.sent.iter().sum::<u64>()
            );
            assert_eq!(
                before[side] + out[1 - side].sent.iter().sum::<u64>(),
                duel.pending()[side] + player.cancelled + risen
            );
        }
    }
}

use tetrio::movement::{Field, Timing};

fn field(rows: &[&str]) -> Field {
    let mut board = Board::default();
    for (y, row) in rows.iter().rev().enumerate() {
        assert_eq!(row.len(), 10);
        for (x, v) in row.bytes().enumerate() {
            if v == b'#' {
                board.0[x] |= 1 << y;
            }
        }
    }
    Field { board, garbage: 0 }
}

#[test]
fn zen_soft_drop_then_rotation_is_a_full_single_but_straight_drop_misses() {
    let f = field(&[
        ".#........",
        "####......",
        "#.#.##....",
        "#####....#",
        "######.###",
    ]);
    let timing = Timing::default();
    let turn = f.replay(Piece::T, "CRRSCH", timing).unwrap();
    assert_eq!(turn.cells, [(5, 1), (6, 0), (6, 1), (7, 1)]);
    assert_eq!((turn.lock.lines, turn.lock.spin()), (1, Spin::Full));
    assert_eq!(play(&mut Duel::default(), turn.frames, turn.lock).raw, [2]);
    let direct = f.replay(Piece::T, "CRRCH", timing).unwrap();
    assert_eq!(direct.cells, [(5, 3), (6, 2), (6, 3), (7, 3)]);
    assert_eq!((direct.lock.lines, direct.lock.spin()), (0, Spin::None));
}

#[test]
fn immobile_mini_with_two_corners_or_a_non_t_survives_replay() {
    let t = Timing {
        soft_cell_frames: 1,
        ..Timing::default()
    };
    let mut a = field(&["....#.....", "..........", "..........", "####.#####"]);
    a.garbage = 1;
    let m = a
        .replay(Piece::T, &format!("LL{}RDAH", "D".repeat(18)), t)
        .unwrap();
    assert_eq!(m.cells, [(3, 1), (4, 0), (4, 1), (4, 2)]);
    let r = m.lock.rotation.unwrap();
    assert_eq!(r.t_spin, Spin::None);
    assert!(r.immobile);
    assert_eq!(m.lock.spin(), Spin::Mini);
    assert_eq!(m.after.garbage, 0);
    assert_eq!(play(&mut Duel::default(), m.frames, m.lock).raw, [1]);
    let b = field(&["...#......", "..........", "####.#####"]);
    let j = b
        .replay(Piece::J, &format!("L{}CDCH", "D".repeat(17)), t)
        .unwrap();
    assert_eq!(j.cells, [(2, 1), (3, 1), (4, 0), (4, 1)]);
    assert_eq!(j.kicks, 2);
    assert_eq!((j.lock.spin(), j.lock.lines), (Spin::Mini, 1));
}

#[test]
fn half_turn_reaches_slots_missing_from_both_quarter_turns() {
    let t = Timing {
        soft_cell_frames: 1,
        ..Timing::default()
    };
    for (piece, rows, path, expected) in [
        (
            Piece::J,
            ["..#.......", "..........", "####.#####"],
            format!("{}ALCFH", "D".repeat(18)),
            [(2, 1), (3, 1), (4, 0), (4, 1)],
        ),
        (
            Piece::T,
            [".....#....", "..........", "####...###"],
            format!("{}ADDARFH", "D".repeat(17)),
            [(4, 0), (5, 0), (5, 1), (6, 0)],
        ),
    ] {
        let f = field(&rows);
        let m = f.replay(piece, &path, t).unwrap();
        assert_eq!(m.cells, expected);
        assert_eq!(m.lock.spin(), Spin::Mini);
        let quarter = Timing {
            allow_180: false,
            ..t
        };
        assert!(f.replay(piece, &path, quarter).is_none());
        assert!(
            !f.generate(piece, quarter)
                .iter()
                .any(|m| m.cells == expected)
        );
        let moves = f.generate(piece, t);
        let found = moves
            .iter()
            .find(|m| m.cells == expected && m.lock.spin() == Spin::Mini)
            .unwrap();
        assert!(found.path.contains('F'));
        assert!(found.frames <= m.frames);
    }
}

#[test]
fn i_uses_mirrored_srs_plus_order_and_a_floor_half_kick() {
    let t = Timing::default();
    for (row, path, x) in [(".....#....", "SCH", 6), ("....#.....", "SAH", 3)] {
        let a = field(&[row, ".........."])
            .replay(Piece::I, path, t)
            .unwrap();
        assert_eq!(a.cells, [(x, 0), (x, 1), (x, 2), (x, 3)]);
        assert_eq!(a.kicks, 1);
    }
    let a = Field::default().replay(Piece::I, "SFH", t).unwrap();
    assert_eq!(a.cells, [(3, 0), (4, 0), (5, 0), (6, 0)]);
    assert_eq!(a.kicks, 1);
}

#[test]
fn quad_compacts_row_flags_and_scores_dig_before_pc() {
    let t = Timing::default();
    let mut f = field(&["####.#####"; 4]);
    f.garbage = 15;
    let a = f.replay(Piece::I, "AH", t).unwrap();
    assert_eq!(a.after, Field::default());
    assert_eq!(play(&mut Duel::default(), 1, a.lock).raw, [5, 5]);
    f.board.0[1] |= 1 << 7;
    f.garbage |= 1 << 7;
    let b = f.replay(Piece::I, "AH", t).unwrap();
    assert_eq!(b.after.garbage, 1 << 3);
    assert_eq!(b.after.board.0[1], 1 << 3);
    assert_eq!(play(&mut Duel::default(), 1, b.lock).raw, [5]);
}

#[test]
fn blocked_spawn_and_unresolved_rows_are_rejected() {
    let mut f = Field::default();
    f.board.0[4] = 1 << 20;
    assert!(f.generate(Piece::I, Timing::default()).is_empty());
    assert!(f.replay(Piece::I, "H", Timing::default()).is_none());
    let f = field(&["##########"]);
    assert!(f.generate(Piece::T, Timing::default()).is_empty());
    for path in ["", "C", "HH", "LHCH", "DH", "SSCH", "LLLLLH"] {
        assert!(
            Field::default()
                .replay(Piece::T, path, Timing::default())
                .is_none()
        );
    }
}

const PIECES: [Piece; 7] = [
    Piece::I,
    Piece::O,
    Piece::T,
    Piece::J,
    Piece::L,
    Piece::S,
    Piece::Z,
];

#[test]
fn batch_is_ordered_with_all_pieces_and_replayable_across_threads() {
    use tetrio::movement::generate_batch;
    let mut jobs = vec![];
    let mut seed = 2026u32;
    for height in [0, 1, 3, 7, 10, 13, 16, 19] {
        let mut f = Field::default();
        for y in 0..height {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let row = (seed >> 12) % 1023;
            for x in 0..10 {
                f.board.0[x] |= u64::from((row >> x) & 1) << y;
            }
        }
        jobs.extend(PIECES.map(|piece| (f, piece)));
    }
    assert!(generate_batch(&[], Timing::default(), 0).is_empty());
    for soft_cell_frames in [0, 2] {
        let t = Timing {
            soft_cell_frames,
            tap_frames: 3,
            ..Timing::default()
        };
        let seq = generate_batch(&jobs, t, 1);
        assert_eq!(seq, generate_batch(&jobs, t, 4));
        for (i, (&(f, piece), moves)) in jobs.iter().zip(&seq).enumerate() {
            if i < 7 {
                assert_eq!(moves.len(), [17, 9, 34, 34, 34, 17, 17][i]);
            }
            let mut seen = std::collections::BTreeSet::new();
            for m in moves {
                assert!(seen.insert((m.cells, m.lock.spin())));
                assert_eq!(f.replay(piece, &m.path, t).as_ref(), Some(m));
            }
        }
    }
}

#[test]
fn repeated_soft_drops_and_kicks_reach_a_j_mini() {
    let f = Field {
        board: Board([3, 15, 26, 1, 19, 19, 15, 11, 3, 19]),
        garbage: 0,
    };
    let t = Timing::default();
    let m = f.replay(Piece::J, "LCSASCFH", t).unwrap();
    assert_eq!(m.kicks, 3);
    assert_eq!(m.cells, [(2, 2), (3, 2), (3, 3), (3, 4)]);
    assert_eq!(m.lock.spin(), Spin::Mini);
    assert!(f.generate(Piece::J, t).contains(&m));
}

#[test]
fn revisiting_a_pose_preserves_the_non_spin_and_mini_alternatives() {
    let f = Field {
        board: Board([27, 15, 31, 19, 31, 2, 1, 11, 11, 11]),
        garbage: 0,
    };
    let moves = f.generate(Piece::T, Timing::default());
    let matching = moves
        .iter()
        .filter(|m| m.cells == [(5, 2), (6, 1), (6, 2), (6, 3)])
        .collect::<Vec<_>>();
    assert_eq!(matching.len(), 2);
    assert_eq!(matching[0].after, matching[1].after);
    assert!(matching.iter().any(|m| m.lock.spin() == Spin::None));
    assert!(matching.iter().any(|m| m.lock.spin() == Spin::Mini));
}

#[test]
fn input_time_changes_the_best_attack_without_advancing_the_duel() {
    use tetrio::movement::choose_attack;
    let mut duel = Duel::default();
    play(&mut duel, 1, clear(1));
    play(&mut duel, 2, clear(1));
    let f = field(&["...#......", "..........", "####.#####"]);
    let moves = f.generate(
        Piece::T,
        Timing {
            soft_cell_frames: 1,
            ..Timing::default()
        },
    );
    let fast = choose_attack(&moves, &duel, 2, 0).unwrap().unwrap();
    let strong = choose_attack(&moves, &duel, 2, 60).unwrap().unwrap();
    assert_eq!(fast.landing.path, "CH");
    assert_eq!(fast.outcome.sent, [1]);
    assert_eq!(strong.landing.lock.spin(), Spin::Full);
    assert_eq!(strong.outcome.sent, [3]);
    assert_eq!(strong.frame, 62 + strong.landing.frames);
    assert_eq!(duel.pending(), [0, 0]);
    assert_eq!(play(&mut duel, 3, clear(1)).combo, Some(2));
}

#[test]
fn zen_bag_reproduces_six_setups_then_selects_the_t_spin() {
    use tetrio::movement::choose_attack;
    let t = Timing::default();
    let mut f = Field::default();
    let mut duel = Duel::default();
    let mut frame = 0;
    for (piece, path) in [
        (Piece::I, "LH"),
        (Piece::S, "H"),
        (Piece::O, "LLLLH"),
        (Piece::Z, "CLLLLH"),
        (Piece::J, "CLLH"),
        (Piece::L, "RRRRH"),
    ] {
        let a = f.replay(piece, path, t).unwrap();
        frame += a.frames;
        assert!(play(&mut duel, frame, a.lock).raw.is_empty());
        f = a.after;
    }
    assert_eq!(
        f,
        field(&[
            ".#........",
            "####......",
            "#.#.##....",
            "#####....#",
            "######.###"
        ])
    );
    let moves = f.generate(Piece::T, t);
    let best = choose_attack(&moves, &duel, frame, 0).unwrap().unwrap();
    println!(
        "Zen {:?} → {:?}, {} frames, {:?}, attack {:?}",
        best.landing.path,
        best.landing.cells,
        best.landing.frames,
        best.landing.lock.spin(),
        best.outcome.sent
    );
    // The Zen quarter-turn and a different 180° slot tie for best rate.
    for target in [
        [(5, 1), (6, 0), (6, 1), (7, 1)],
        [(5, 1), (6, 0), (6, 1), (6, 2)],
    ] {
        let m = moves
            .iter()
            .find(|m| m.cells == target && m.lock.spin() == Spin::Full)
            .unwrap();
        assert_eq!((m.frames, m.lock.lines), (6, 1));
        assert_eq!(
            play(&mut duel.clone(), frame + m.frames, m.lock),
            best.outcome
        );
    }
    assert_eq!(best.landing.frames, 6);
    assert_eq!(best.landing.lock.spin(), Spin::Full);
    assert_eq!(best.outcome, play(&mut duel, best.frame, best.landing.lock));
    assert_eq!(duel.pending(), [0, 2]);
}

use tetrio::movement::physics::{Flight, Handling, Tick};

#[test]
fn s2_gravity_accumulates_and_increases_after_the_margin() {
    let h = Handling::default();
    assert_eq!(
        [0, 7200, 7260, 10800].map(|t| h.gravity_units(t)),
        [12000, 12000, 14100, 138000]
    );
    let mut flight = Flight::new(Field::default(), Piece::T, h, 0, false).unwrap();
    assert_eq!(flight.anchor(), (4, 21));
    assert!(matches!(flight.tick(b'.'), Some(Tick::Falling)));
    assert_eq!(flight.anchor(), (4, 21));
    flight.tick(b'.').unwrap();
    assert_eq!(flight.anchor(), (4, 20));
    for _ in 0..49 {
        flight.tick(b'.').unwrap();
    }
    assert_eq!(flight.anchor(), (4, 20));
    flight.tick(b'.').unwrap();
    assert_eq!(flight.anchor(), (4, 19));
}

#[test]
fn das_arr_tenths_repeat_and_release() {
    let mut h = Handling {
        das: 25,
        arr: 15,
        ..Handling::default()
    };
    let xs = |h| {
        let mut f = Flight::new(Field::default(), Piece::T, h, 0, false).unwrap();
        b"rrrr.ll".map(|k| {
            f.tick(k).unwrap();
            f.anchor().0
        })
    };
    assert_eq!(xs(h), [5, 5, 6, 7, 7, 6, 6]);
    h.arr = 0;
    assert_eq!(xs(h), [5, 5, 8, 8, 8, 7, 7]);
    h.arr = 1;
    assert_eq!(xs(h), [5, 5, 8, 8, 8, 7, 7]);
}

#[test]
fn lock_timer_counts_contact_resets_and_rejects_late_input() {
    let h = Handling {
        lock_delay: 3,
        reset_limit: 2,
        ..Handling::default()
    };
    let f = Field::default();
    let replay = |p| f.replay_timed(Piece::T, p, h, 0, false);
    assert!(replay("S..").is_none());
    assert!(replay("S...").is_some());
    assert!(replay("S...H").is_none());
    assert!(replay("S..L").is_none());
    assert!(replay("S..L..R").is_some());
    assert!(replay("S..L..RH").is_none());
    assert!(replay("S..L...").is_some());
    assert!(replay("S..L..").is_none());
}

#[test]
fn timed_search_uses_wall_charge_and_keeps_spin_paths() {
    let f = Field::default();
    let h = Handling {
        das: 20,
        ..Handling::default()
    };
    let moves = f.timed_moves(Piece::O, h, 0, false, 14);
    assert_eq!(moves.len(), 9);
    let wall = moves.iter().find(|a| a.cells[0].0 == 8).unwrap();
    assert_eq!(wall.path, "rrH");
    let zen = field(&[
        ".#........",
        "####......",
        "#.#.##....",
        "#####....#",
        "######.###",
    ]);
    for (start, sdf) in [(0, 41), (9700, 8), (19000, 20)] {
        let h = Handling { sdf, ..h };
        let moves = zen.timed_moves(Piece::T, h, start, false, 80);
        assert!(
            moves
                .iter()
                .any(|m| m.lock.spin() == Spin::Full && m.lock.lines == 1)
        );
        for m in moves {
            assert_eq!(
                zen.replay_timed(Piece::T, &m.path, h, start, false),
                Some(m)
            );
        }
    }
}

#[test]
fn timed_search_respects_autolock_clutch_and_deadline() {
    let h = Handling {
        fixed_gravity: Some(20000),
        lock_delay: 1,
        inclusive_delay: true,
        ..Handling::default()
    };
    let f = Field::default();
    assert!(
        f.timed_moves(Piece::T, h, 0, false, 1)
            .iter()
            .all(|m| m.frames == 1)
    );
    assert!(
        f.timed_moves(Piece::T, h, 0, false, 4)
            .iter()
            .all(|m| m.frames == 1)
    );
    let mut blocked = f;
    blocked.board.0[4] = 1 << 21;
    assert!(blocked.timed_moves(Piece::T, h, 0, false, 5).is_empty());
    assert!(!blocked.timed_moves(Piece::T, h, 0, true, 5).is_empty());
    assert!(f.timed_moves(Piece::T, h, u32::MAX, false, 10).is_empty());
}

use tetrio::planner::{Policy, Position, Search};

fn charged_position(n: u32) -> Position {
    let mut p = Position {
        field: field(&["#.........", "####.#####"]),
        ..Position::default()
    };
    for _ in 0..=n {
        p.frame += 1;
        play(
            &mut p.duel,
            p.frame,
            Lock {
                lines: 1,
                rotation: Some(Rotation {
                    piece: Piece::J,
                    immobile: true,
                    t_spin: Spin::None,
                }),
                ..Lock::default()
            },
        );
        p.frame += 1;
        play(&mut p.duel, p.frame, Lock::default());
    }
    p
}

#[test]
fn surge_policy_banks_in_safety_and_breaks_under_pressure() {
    let mut p = charged_position(4);
    let mut cfg = Search::default();
    let q = [Piece::I];
    let first = |p: &Position, cfg| p.plan(&q, cfg).unwrap().turns.remove(0);
    let bank = first(&p, cfg);
    assert_eq!((bank.outcome.charge(), bank.outcome.released), (4, 0));
    cfg.policy = Policy::Immediate;
    let cash = first(&p, cfg);
    assert_eq!(cash.outcome.released, 4);
    assert_eq!(cash.outcome.raw, [1, 1, 2]);
    cfg.policy = Policy::Surge;
    p.frame += 1;
    p.duel
        .step(
            p.frame,
            [
                None,
                Some(Lock {
                    lines: 4,
                    perfect_clear: true,
                    ..Lock::default()
                }),
            ],
        )
        .unwrap();
    assert_eq!(p.duel.pending()[0], 5);
    let save = first(&p, cfg);
    assert_eq!((save.outcome.released, save.outcome.cancelled), (4, 5));
    assert_eq!(p.duel.pending()[0], 5);
}

#[test]
fn hold_and_timed_plans_replay_without_observing_hidden_queue() {
    let p = Position {
        field: field(&["####.#####"; 4]),
        ..Position::default()
    };
    let mut cfg = Search {
        width: 8,
        depth: 4,
        workers: 1,
        ..Search::default()
    };
    let q = [
        Piece::O,
        Piece::I,
        Piece::L,
        Piece::Z,
        Piece::T,
        Piece::J,
        Piece::S,
    ];
    let plan = p.plan(&q, cfg).unwrap();
    assert_eq!(plan.turns.len(), 4);
    assert!(plan.turns[0].hold);
    assert_eq!(plan.turns[0].outcome.sent, [4, 5]);
    cfg.workers = 4;
    let parallel = p.plan(&q[..6], cfg).unwrap();
    assert_eq!(parallel.score, plan.score);
    assert_eq!(parallel.turns, plan.turns);
    let mut state = p.clone();
    let mut n = 0;
    for turn in &plan.turns {
        let got = state
            .play_path(&q[n..], turn.hold, &turn.landing.path, cfg)
            .unwrap();
        assert_eq!(&got, turn);
        n += got.consumed;
    }
    assert_eq!(plan.after.field, state.field);
    assert_eq!(plan.after.duel.pending(), state.duel.pending());
    assert_eq!(plan.after.frame, state.frame);
    assert_eq!(plan.after.hold, state.hold);
    assert_eq!(p.frame, 0);
}

use tetrio::movement::physics::Segment;

#[test]
fn fractional_replay_resolves_the_das_boundary_and_mixed_inputs() {
    let h = Handling {
        das: 55,
        arr: 1,
        ..Handling::default()
    };
    let f = Field::default();
    // Key times from a public league sample. Positions are analytical expectations.
    let x = |held| {
        f.observe(
            Piece::J,
            h,
            0,
            false,
            &[
                Segment::wait(71),
                Segment {
                    direction: -1,
                    ..Segment::wait(held)
                },
            ],
        )
        .unwrap()
        .anchor
        .0
    };
    assert_eq!([54, 55, 56, 112].map(x), [3, 2, 1, 1]);
    let trace = [
        Segment::wait(71),
        Segment {
            direction: -1,
            ..Segment::wait(112)
        },
        Segment::wait(42),
        Segment {
            tap: b'H',
            ..Segment::wait(1)
        },
    ];
    let lock = f.observe(Piece::J, h, 0, false, &trace).unwrap();
    assert_eq!(lock.tenths, 225);
    assert_eq!(lock.cells, [(0, 0), (0, 1), (1, 0), (2, 0)]);
    assert_eq!(lock.lock.unwrap().lines, 0);
    let mixed = Segment {
        direction: 1,
        soft: true,
        tap: b'C',
        tenths: 10,
    };
    let m = f.observe(Piece::T, h, 0, false, &[mixed]).unwrap();
    assert_eq!(m.anchor, (5, 1));
}

#[test]
fn lock_boundary_at_subframes_and_das_cut_delay() {
    let f = Field::default();
    let h = Handling {
        das: 40,
        dcd: 20,
        ..Handling::default()
    };
    let right = Segment {
        direction: 1,
        ..Segment::wait(39)
    };
    let rotate = Segment {
        tap: b'C',
        tenths: 10,
        ..right
    };
    let observe = |h| {
        f.observe(Piece::T, h, 0, false, &[right, rotate])
            .unwrap()
            .anchor
            .0
    };
    assert_eq!(observe(h), 5);
    assert_eq!(observe(Handling { dcd: 0, ..h }), 8);
    let drop = Segment {
        soft: true,
        ..Segment::wait(300)
    };
    assert!(
        f.observe(Piece::T, h, 0, false, &[drop])
            .unwrap()
            .lock
            .is_none()
    );
    assert!(
        f.observe(Piece::T, h, 0, false, &[drop, Segment::wait(1)])
            .unwrap()
            .lock
            .is_some()
    );
    assert!(
        f.observe(
            Piece::T,
            Handling {
                inclusive_delay: true,
                ..h
            },
            0,
            false,
            &[drop]
        )
        .unwrap()
        .lock
        .is_some()
    );
}

#[test]
fn timed_paths_replay_at_gravity_and_lock_extremes() {
    for (gravity, sdf, arr) in [(0, 41, 0), (20000, 40, 1), (1000, 8, 10), (40, 20, 0)] {
        let h = Handling {
            fixed_gravity: Some(gravity),
            sdf,
            arr,
            das: 15,
            lock_delay: 2,
            reset_limit: 3,
            ..Handling::default()
        };
        let f = field(&["#........#", "##....#..#", "###..###.#"]);
        for piece in PIECES {
            let moves = f.timed_moves(piece, h, 10805, false, 32);
            assert!(!moves.is_empty());
            for m in moves {
                assert_eq!(
                    f.replay_timed(piece, &m.path, h, 10805, false).as_ref(),
                    Some(&m)
                );
            }
        }
    }
}

#[test]
fn plan_advances_pending_garbage_by_actual_time_and_keeps_split_hole() {
    let mut p = Position::default();
    p.duel
        .step(
            0,
            [
                None,
                Some(Lock {
                    lines: 4,
                    perfect_clear: true,
                    ..Lock::default()
                }),
            ],
        )
        .unwrap();
    let c = Search::default();
    let q = [Piece::O, Piece::L];
    let a = p
        .play_path(&q, false, &format!("{}H", ".".repeat(18)), c)
        .unwrap();
    assert!(a.outcome.risen.is_empty());
    assert_eq!(p.duel.pending()[0], 9);
    let b = p.play_path(&q, false, "H", c).unwrap();
    assert_eq!(b.frame, 20);
    assert_eq!(p.field.garbage, 255);
    assert_eq!(p.duel.pending()[0], 1);
    let hole = (0..10).find(|&x| p.field.board.0[x] & 1 == 0).unwrap();
    p.play_path(&q, false, "H", c).unwrap();
    assert_eq!(p.field.garbage, 511);
    assert_eq!(p.field.board.0[hole] & 31, 0);
    assert_eq!(p.duel.pending()[0], 0);
    let before = p.clone();
    assert!(p.play_path(&q, true, "HH", c).is_none());
    assert_eq!(p.field, before.field);
    assert_eq!(p.hold, before.hold);
    assert_eq!(p.frame, before.frame);
    assert_eq!(p.duel.pending(), before.duel.pending());
}

#[test]
fn search_extends_b2b_across_multiple_locks_without_double_counting() {
    let mut p = charged_position(3);
    // Synthetic drill: three quads above an ordinary row, no perfect clear.
    let mut rows = vec!["####.#####"; 12];
    rows.push("#####..###");
    p.field = field(&rows);
    p.hold = Some(Piece::I);
    let q = [Piece::I; 3];
    let cfg = Search {
        workers: 1,
        width: 6,
        depth: 3,
        ..Search::default()
    };
    let plan = p.plan(&q, cfg).unwrap();
    let out = plan
        .turns
        .iter()
        .map(|m| (m.outcome.charge(), m.outcome.sent.clone()))
        .collect::<Vec<_>>();
    assert_eq!(out, [(4, vec![5]), (5, vec![6]), (6, vec![7])]);
    assert_eq!(plan.after.duel.pending()[1] - p.duel.pending()[1], 18);
    let mut next = plan.after;
    let release = next.play_path(&[Piece::O], false, "RH", cfg).unwrap();
    assert_eq!(release.outcome.released, 6);
    assert_eq!(release.outcome.raw, [2, 2, 2, 1]);
    assert_eq!(release.outcome.b2b, None);
}

#[test]
fn default_reset_limit_and_blocked_taps() {
    let h = Handling::default();
    let f = Field::default();
    let path = format!("S{}L", "LR".repeat(7));
    assert!(f.replay_timed(Piece::O, &path, h, 0, false).is_some());
    assert!(
        f.replay_timed(Piece::O, &path[..path.len() - 1], h, 0, false)
            .is_none()
    );
    let blocked = format!("LLLLS{}L", ".".repeat(29));
    assert!(f.replay_timed(Piece::O, &blocked, h, 0, false).is_some());
}
