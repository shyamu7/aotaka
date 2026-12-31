use std::time::{Duration, Instant};
use tgm::{
    Block, Button, Config, Controls, Mode, Piece, Position, Style,
    runtime::{Batch, BatchId, DeliverySession, Observation, Outcome, Queue, Sample},
};

fn boundary() -> Position {
    let mut state = Position::new(Mode::Shirase, Style::Ars, 300);
    state.controls = Some(Controls::default());
    state.entry = 6;
    state.frames = 50;
    state
}

fn sample<'a>(state: &'a Position, visible: &'a [Block], serial: u64) -> Sample<'a> {
    Sample {
        observation: Observation {
            state,
            visible,
            held: &[],
        },
        session: 7,
        serial,
        frame: state.clock(),
        history_epoch: 0,
        queue: Queue::Empty,
    }
}

fn attempt(
    session: &mut DeliverySession,
    start: Sample<'_>,
    end: Option<Sample<'_>>,
) -> Outcome<Batch> {
    session
        .deliver(
            Some(start),
            Config {
                depth: 1,
                ..Config::default()
            },
            Instant::now() + Duration::from_secs(10),
            0,
            || end,
        )
        .unwrap()
}

fn send(session: &mut DeliverySession, s: Sample<'_>) -> Outcome<Batch> {
    attempt(
        session,
        s,
        Some(Sample {
            serial: s.serial + 1,
            ..s
        }),
    )
}

#[test]
fn wrong_game_piece_keys_history_queue_or_missing_refresh_consumes_attempt() {
    let state = boundary();
    let visible = [Piece::T.into(), Piece::I.into()];
    let start = sample(&state, &visible, 1);
    let end = Sample { serial: 2, ..start };
    let other = [Piece::O.into(), Piece::I.into()];
    for bad in [
        None,
        Some(start),
        Some(Sample { session: 8, ..end }),
        Some(Sample {
            history_epoch: 1,
            ..end
        }),
        Some(Sample {
            queue: Queue::Accepted(BatchId {
                session: 7,
                serial: 1,
            }),
            ..end
        }),
        Some(sample(&state, &other, 2)),
        Some(Sample {
            observation: Observation {
                held: &[Button::Left],
                ..start.observation
            },
            ..end
        }),
    ] {
        let mut session = DeliverySession::new(7);
        assert!(matches!(
            attempt(&mut session, start, bad),
            Outcome::NoAction
        ));
        assert!(matches!(send(&mut session, start), Outcome::NoAction));
        let fresh = Sample {
            history_epoch: 1,
            ..sample(&state, &other, 3)
        };
        let Outcome::Ready(batch) = send(&mut session, fresh) else {
            panic!()
        };
        assert_eq!(batch.id.serial, 3);
        assert_eq!(
            state.play(&other, &batch.choice.action).unwrap().1,
            batch.choice.event
        );
        assert!(matches!(
            send(&mut session, Sample { serial: 5, ..fresh }),
            Outcome::NoAction
        ));
    }
}

#[test]
fn expired_or_advanced_frame_cannot_be_reused() {
    let state = boundary();
    let visible = [Piece::I.into()];
    let s = sample(&state, &visible, 1);
    let mut session = DeliverySession::new(7);
    assert!(matches!(
        session
            .deliver(Some(s), Config::default(), Instant::now(), 0, || panic!())
            .unwrap(),
        Outcome::Late
    ));
    assert!(matches!(send(&mut session, s), Outcome::NoAction));
    let late = Sample {
        frame: 51,
        serial: 4,
        ..s
    };
    assert!(matches!(
        attempt(&mut session, Sample { serial: 3, ..s }, Some(late)),
        Outcome::NoAction
    ));
    assert!(matches!(
        send(&mut session, Sample { serial: 5, ..s }),
        Outcome::NoAction
    ));
}

#[test]
fn only_correct_batch_and_visible_suffix_can_skip_release() {
    let state = boundary();
    let visible = [
        Piece::T.into(),
        Piece::I.into(),
        Piece::O.into(),
        Piece::S.into(),
    ];
    for fault in 0..6 {
        let mut session = DeliverySession::new(7);
        let Outcome::Ready(first) = send(&mut session, sample(&state, &visible, 1)) else {
            panic!()
        };
        assert!(first.queued_release);
        let (next, event) = state.play(&visible, &first.choice.action).unwrap();
        let mut preview = visible[event.consumed as usize..].to_vec();
        if fault == 1 {
            preview[0] = Piece::Z.into();
        }
        let mut s = sample(&next, &preview, 3);
        s.observation.held = &first.frames[first.frames.len() - 2].down;
        s.queue = match fault {
            2 => Queue::Accepted(BatchId {
                serial: 99,
                ..first.id
            }),
            3 => Queue::Empty,
            5 => Queue::Accepted(BatchId {
                session: 8,
                ..first.id
            }),
            _ => Queue::Accepted(first.id),
        };
        if fault == 4 {
            s.history_epoch += 1;
        }
        let result = send(&mut session, s);
        if fault == 0 {
            let Outcome::Ready(second) = result else {
                panic!()
            };
            assert_eq!(second.frames[0].frame, next.clock() + 2);
        } else {
            assert!(matches!(result, Outcome::NoAction));
            s.serial = 5;
            s.queue = Queue::Accepted(first.id);
            assert!(matches!(send(&mut session, s), Outcome::NoAction));
            s.serial = 7;
            s.queue = Queue::Empty;
            let Outcome::Ready(replanned) = send(&mut session, s) else {
                panic!()
            };
            assert_eq!(replanned.frames[0].frame, next.clock() + 1);
        }
    }
}

#[test]
fn big_transition_checks_prediction_even_without_release() {
    let mut state = boundary();
    state.level = 1299;
    state.board.0 = [15; 10];
    state.board.0[5] = 0;
    let visible = [Piece::I.into()];
    let big = [Piece::O.into()];
    for fault in 0..3 {
        let mut session = DeliverySession::new(7);
        let Outcome::Ready(first) = send(&mut session, sample(&state, &visible, 1)) else {
            panic!()
        };
        let (mut next, _) = state.play(&visible, &first.choice.action).unwrap();
        assert_eq!(next.phase, tgm::Phase::Big);
        assert!(!first.queued_release);
        if fault == 1 {
            next.regrets += 1;
        }
        let mut s = sample(&next, &big, 3);
        s.queue = Queue::Accepted(first.id);
        s.observation.held = if fault == 2 {
            &[Button::Hold]
        } else {
            &first.frames.last().unwrap().down
        };
        assert_eq!(
            matches!(send(&mut session, s), Outcome::Ready(_)),
            fault == 0
        );
    }
}

#[test]
fn big_first_rotation_needs_a_new_edge() {
    // ARS 91762032, lock 922. BIG clears the board without a release frame.
    let mut state = Position::new(Mode::Shirase, Style::Ars, 1300);
    state.controls = Some(Controls::default());
    state.frames = 10756;
    state.locks = 922;
    let visible = [Piece::J, Piece::Z, Piece::I, Piece::T].map(Block::from);
    for held in [&[Button::Cw1, Button::Down][..], &[Button::Down][..]] {
        let mut s = sample(&state, &visible, 1);
        s.observation.held = held;
        let result = DeliverySession::new(7)
            .deliver(
                Some(s),
                Config::adaptive(),
                Instant::now() + Duration::from_secs(10),
                0,
                || Some(Sample { serial: 2, ..s }),
            )
            .unwrap();
        if held.contains(&Button::Cw1) {
            assert!(matches!(result, Outcome::NoAction));
        } else {
            let Outcome::Ready(batch) = result else {
                panic!()
            };
            assert_eq!(batch.frames[0].down, [Button::Cw1]);
        }
    }
}
