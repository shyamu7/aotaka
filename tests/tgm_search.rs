#![cfg(not(target_arch = "wasm32"))]

use tetrisbot::{
    Board, Piece,
    tgm::{Block, Config, Mode, Position, Style, Supply, suggest},
};

#[test]
fn decision_uses_only_visible_pieces_and_budget_returns_a_complete_layer() {
    let s = Position::new(Mode::Shirase, Style::Ars, 0);
    let blocks: Vec<Block> = [Piece::T, Piece::O, Piece::L, Piece::I]
        .into_iter()
        .map(Block::from)
        .collect();
    let cfg = Config {
        width: 6,
        depth: 3,
        ..Default::default()
    };
    let normal = suggest(&s, &blocks, cfg).unwrap().unwrap();
    assert_eq!(normal.depth, 3);
    assert_eq!(s.play(&blocks, &normal.action).unwrap().1, normal.event);
    let one = suggest(&s, &blocks, Config { depth: 1, ..cfg })
        .unwrap()
        .unwrap();
    let short = suggest(
        &s,
        &blocks,
        Config {
            nodes: one.nodes + 1,
            ..cfg
        },
    )
    .unwrap()
    .unwrap();
    assert!(short.truncated);
    assert_eq!(short.depth, 1);
    assert_eq!(short.action, one.action);
    let timed = suggest(
        &s,
        &blocks,
        Config {
            budget_us: 1,
            ..cfg
        },
    )
    .unwrap()
    .unwrap();
    assert!(timed.truncated);
    assert_eq!((timed.depth, timed.action), (1, one.action));
    assert!(suggest(&s, &[], cfg).is_err());
    let just = suggest(&s, &blocks[..1], cfg).unwrap().unwrap();
    assert!(!just.action.hold);
    assert_eq!(just.depth, 1);
}

#[test]
fn shirase_stuck_at_99_takes_a_visible_tetris_instead_of_filling_the_well() {
    let mut s = Position::new(Mode::Shirase, Style::Ars, 99);
    s.board = Board([15; 10]);
    s.board.0[5] = 0;
    let blocks = [Piece::O.into(), Piece::I.into(), Piece::S.into()];
    let plan = suggest(&s, &blocks, Config::default()).unwrap().unwrap();
    assert!(plan.action.hold);
    let (n, e) = s.play(&blocks, &plan.action).unwrap();
    assert_eq!(n.board, Board::default());
    assert_eq!(e.lines, 4);
}

#[test]
fn crossing_into_ice_is_better_than_blocking_the_only_well_at_1299() {
    // Two chances to escape at 1299 in STANDARD seed 12002. The old evaluator
    // suddenly penalized the entire stack on crossing 1300 and missed both.
    let mut s = Position::new(Mode::AeMaster, Style::Srs, 1299);
    s.entry = 12;
    s.ae.medals.quads = 55;
    s.ae.medals.pikii = 50;
    let mut blocks = [
        Piece::I,
        Piece::S,
        Piece::T,
        Piece::O,
        Piece::J,
        Piece::J,
        Piece::O,
    ]
    .map(Block::from);
    blocks[0].turn = 1;
    blocks[1].turn = 3;
    // One-ply fallback should take the single. With a preview it can also
    // consider building on the left to clear more lines on the next lock.
    s.hold = Some(Piece::O.into());
    s.board = Board([1, 1023, 8191, 8191, 8191, 8191, 8191, 127, 7, 0]);
    let one = suggest(&s, &blocks[..1], Config::adaptive())
        .unwrap()
        .unwrap();
    let (n, e) = s.play(&blocks[..1], &one.action).unwrap();
    assert_eq!(e.lines, 1);
    assert!(n.level >= 1300);
    // Deep search on a nearly topped-out board has a tetris available now.
    s.hold = Some(Block {
        piece: Piece::Z,
        turn: 3,
    });
    s.board = Board([
        65535, 32767, 262143, 262143, 262143, 524287, 65535, 1048575, 262143, 0,
    ]);
    let deep = suggest(&s, &blocks, Config::adaptive()).unwrap().unwrap();
    let (n, e) = s.play(&blocks, &deep.action).unwrap();
    assert_eq!((deep.depth, e.lines), (5, 4));
    assert!(n.level >= 1300);
}

#[test]
fn a_reusable_bottom_row_needs_rewind_margin_only_on_the_first_pass() {
    let mut s = Position::new(Mode::AeMaster, Style::Srs, 2000);
    s.entry = 12;
    s.ae.medals.quads = 55;
    s.ae.medals.pikii = 50;
    s.board = Board([1, 1, 1, 1, 1, 1, 1, 1, 1, 0]);
    s.ae.ice = s.board;
    let visible = [Block {
        piece: Piece::I,
        turn: 1,
    }];
    let lock = |s: &Position| {
        let plan = suggest(s, &visible, Config::adaptive()).unwrap().unwrap();
        s.play(&visible, &plan.action).unwrap().1.lock
    };
    let first = lock(&s);
    s.ae.practice = true;
    let fast = lock(&s);
    assert_eq!(first.cells, fast.cells);
    assert!(first.active > fast.active);
    s.ae.practice = false;
    s.frames = 25_900;
    assert_eq!(lock(&s), fast);
    s.frames = 0;
    s.ae.rewind_level = Some(1700);
    s.phase = tetrisbot::tgm::Phase::Encore;
    assert_eq!(lock(&s), fast);
}

#[test]
fn seeds_are_reproducible_and_preview_length_cannot_change_supply() {
    for style in [Style::Ars, Style::Srs] {
        for seed in 0..16 {
            let s = Position::new(Mode::Shirase, style, 0);
            let (mut a, mut b) = (Supply::new(&s, seed), Supply::new(&s, seed));
            assert!(matches!(
                a.visible(&s, 0)[0].piece,
                Piece::J | Piece::L | Piece::T | Piece::I
            ));
            for _ in 0..128 {
                assert_eq!(a.visible(&s, 3)[0], b.visible(&s, 0)[0]);
                a.advance(1);
                b.advance(1);
            }
        }
    }
}

#[test]
fn versus_banks_an_i_on_a_safe_board_and_cancels_under_pressure() {
    let mut s = Position::new(Mode::Shiranui, Style::Srs, 0);
    let q = [Piece::I.into(), Piece::O.into()];
    s.board = Board([1, 1, 1, 1, 1, 1, 1, 1, 1, 0]);
    let calm = suggest(&s, &q, Config::default()).unwrap().unwrap();
    assert!(calm.action.hold);
    s.board = Board([15, 15, 15, 15, 15, 15, 15, 15, 31, 0]);
    s.vs.pending = 6;
    s.vs.b2b = true;
    let hit = suggest(&s, &q, Config::default()).unwrap().unwrap();
    let (n, e) = s.play(&q, &hit.action).unwrap();
    assert_eq!((e.lines, e.attack, n.vs.pending), (4, 5, 1));
}

#[test]
fn ars_shiranui_opens_buried_garbage_before_the_centre_reaches_spawn() {
    // Observed at frame 2788 in the seed 12000 direct-drop comparison.
    let mut s = Position::new(Mode::Shiranui, Style::Ars, 231);
    s.board = Board([63, 65, 1023, 1023, 1023, 4095, 510, 511, 511, 255]);
    s.hold = Some(Piece::Z.into());
    s.entry = 7;
    let q = [
        Piece::T,
        Piece::O,
        Piece::I,
        Piece::S,
        Piece::J,
        Piece::L,
        Piece::Z,
    ]
    .map(Block::from);
    let suggestion = suggest(&s, &q, Config::default()).unwrap().unwrap();
    let (n, e) = s.play(&q, &suggestion.action).unwrap();
    assert_eq!(e.lines, 2);
    assert!(n.board.0.iter().all(|&column| column < 1 << 10));
    assert_eq!(n.board.0[1], 1);
}

#[test]
fn standard_can_soft_drop_a_t_into_a_ground_level_spin() {
    let mut s = Position::new(Mode::Shiranui, Style::Srs, 0);
    // T down at (4,1). Two rows and a left overhang. Must rotate at the bottom.
    s.board = Board([3, 3, 3, 5, 0, 1, 3, 3, 3, 3]);
    let q = [Piece::T.into()];
    let action = suggest(&s, &q, Config::default()).unwrap().unwrap().action;
    let (_, e) = s.play(&q, &action).unwrap();
    assert_eq!(
        (e.lines, e.lock.spin, e.attack),
        (2, tetrisbot::Spin::Full, 4)
    );
}
