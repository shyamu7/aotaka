use std::time::{Duration, Instant};
use tgm::{
    Block, Button, Config, Controls, Mode, Piece, Position, Style,
    runtime::{Batch, DeliverySession, Observation, Outcome, Queue, Sample},
};

fn big() -> Position {
    let mut state = Position::new(Mode::Shirase, Style::Ars, 1300);
    state.controls = Some(Controls::default());
    state.frames = 10756;
    state.locks = 922;
    state
}

fn boundary<'a>(state: &'a Position, visible: &'a [Block]) -> Sample<'a> {
    Sample {
        observation: Observation {
            state,
            visible,
            held: &[Button::Cw1, Button::Down],
        },
        session: 8,
        frame: state.clock(),
        serial: 1,
        queue: Queue::Empty,
        history_epoch: 0,
    }
}

fn send(
    session: &mut DeliverySession,
    start: Sample<'_>,
    end: Sample<'_>,
    reserve: u32,
) -> Outcome<Batch> {
    session
        .deliver(
            Some(start),
            Config::adaptive(),
            Instant::now() + Duration::from_secs(2),
            reserve,
            || Some(end),
        )
        .unwrap()
}

#[test]
fn actual_neutral_sample_preserves_lock_and_failed_receipt_requires_drain() {
    let state = big();
    let visible = [Piece::J, Piece::Z, Piece::I, Piece::T].map(Block::from);
    let start = boundary(&state, &visible);
    let end = Sample { serial: 2, ..start };
    assert!(matches!(
        send(&mut DeliverySession::new(8), start, end, 0),
        Outcome::NoAction
    ));
    let mut session = DeliverySession::with_replan(8);
    let Outcome::Ready(batch) = send(&mut session, start, end, 0) else {
        panic!()
    };
    assert_eq!(batch.replaced, Some(batch.choice.event.lock));
    assert_eq!(batch.frames[0].frame, 10757);
    assert!(batch.frames[0].down.is_empty());
    assert!(batch.frames[1].down.contains(&Button::Cw1));
    let (next, event) = state.play(&visible, &batch.choice.action).unwrap();
    assert_eq!(event, batch.choice.event);
    assert!(batch.queued_release);
    let held = &batch.frames[batch.frames.len() - 2].down;
    let mut next_start = boundary(&next, &visible[1..]);
    next_start.queue = Queue::Accepted(batch.id);
    next_start.observation.held = held;
    next_start.serial = 3;
    let wrong = [Piece::O.into()];
    let mut bad = next_start;
    bad.observation.visible = &wrong;
    assert!(matches!(
        send(&mut session, bad, Sample { serial: 4, ..bad }, 0),
        Outcome::NoAction
    ));
    next_start.serial = 5;
    assert!(matches!(
        send(
            &mut session,
            next_start,
            Sample {
                serial: 6,
                ..next_start
            },
            0
        ),
        Outcome::NoAction
    ));
    next_start.serial = 7;
    next_start.queue = Queue::Empty;
    let Outcome::Ready(retry) = send(
        &mut session,
        next_start,
        Sample {
            serial: 8,
            ..next_start
        },
        0,
    ) else {
        panic!()
    };
    assert_eq!(retry.frames[0].frame, next.clock() + 1);
}

#[test]
fn reroute_does_not_bypass_observation_or_deadline() {
    let state = big();
    let visible = [Piece::J, Piece::Z, Piece::I, Piece::T].map(Block::from);
    let start = boundary(&state, &visible);
    let end = Sample { serial: 2, ..start };
    let mut keys = end;
    keys.observation.held = &[Button::Down];
    let mut short = end;
    short.observation.visible = &visible[..3];
    for bad in [
        keys,
        short,
        start,
        Sample {
            frame: end.frame + 1,
            ..end
        },
        Sample {
            history_epoch: 1,
            ..end
        },
    ] {
        assert!(matches!(
            send(&mut DeliverySession::with_replan(8), start, bad, 0),
            Outcome::NoAction
        ));
    }
    assert!(matches!(
        send(&mut DeliverySession::with_replan(8), start, end, 1),
        Outcome::NoAction
    ));
    let mut mixed = start;
    mixed.observation.held = &[Button::Cw1, Button::Ccw1];
    assert!(matches!(
        send(
            &mut DeliverySession::with_replan(8),
            mixed,
            Sample { serial: 2, ..mixed },
            0
        ),
        Outcome::NoAction
    ));
    assert!(matches!(
        DeliverySession::with_replan(8)
            .deliver(Some(start), Config::adaptive(), Instant::now(), 0, || Some(
                end
            ))
            .unwrap(),
        Outcome::Late
    ));
}

#[test]
fn without_pacing_searches_after_real_neutral_step() {
    let state = big();
    let visible = [Piece::J, Piece::Z, Piece::I, Piece::T].map(Block::from);
    let start = boundary(&state, &visible);
    let cfg = Config {
        policy: tgm::Policy::Safe,
        ..Config::adaptive()
    };
    let result = DeliverySession::with_replan(8)
        .deliver(
            Some(start),
            cfg,
            Instant::now() + Duration::from_secs(2),
            0,
            || Some(Sample { serial: 2, ..start }),
        )
        .unwrap();
    let Outcome::Ready(batch) = result else {
        panic!()
    };
    assert!(batch.replaced.is_some());
    assert_eq!(batch.choice.depth, 1);
    assert!(batch.frames[0].down.is_empty());
    assert_eq!(
        state.play(&visible, &batch.choice.action).unwrap().1,
        batch.choice.event
    );
}

// Rebuild each development boundary by replay only. Never infer a full chain
// from these independent probes, or use the reference action to guide search.
#[test]
#[ignore = "set TGM_R15 to the directory containing tgm-9176203*"]
fn probe_edges() -> Result<(), String> {
    let root = std::env::var_os("TGM_R15")
        .ok_or("set TGM_R15 to R15/00 before running the external trace regression")?;
    for (name, seed, index) in [
        ("shirase-srs", 91762031, 923),
        ("exam-srs", 91762032, 643),
        ("normal-srs", 91762032, 643),
        ("shirase-ars", 91762032, 922),
        ("shirase-srs", 91762032, 922),
    ] {
        let path = std::path::PathBuf::from(&root).join(format!("tgm-{seed}/{name}-{seed}.json"));
        let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
        let trace: tgm::replay::Trace = serde_json::from_reader(file).map_err(|e| e.to_string())?;
        trace.verify()?;
        let mut state = trace.initial_position()?;
        let mut held = vec![];
        for t in &trace.turns[..index] {
            held = state
                .button_schedule(&t.visible, &t.action)?
                .pop()
                .ok_or("missing lock")?
                .down;
            state = state.play(&t.visible, &t.action)?.0;
        }
        let turn = &trace.turns[index];
        let mut start = boundary(&state, &turn.visible);
        start.observation.held = &held;
        assert_eq!(state.entry, 0);
        let refreshed = Sample { serial: 2, ..start };
        assert!(matches!(
            send(&mut DeliverySession::new(8), start, refreshed, 0),
            Outcome::NoAction
        ));
        let Outcome::Ready(recovered) =
            send(&mut DeliverySession::with_replan(8), start, refreshed, 0)
        else {
            return Err(format!("logical recovery failed at {name}-{seed}:{index}"));
        };
        assert_eq!(recovered.replaced, Some(turn.event.lock));
        assert_eq!(recovered.choice.event.lock.cells, turn.event.lock.cells);
        assert_eq!(
            state.play(&turn.visible, &recovered.choice.action)?.1,
            recovered.choice.event
        );
        for n in 0..10 {
            for enabled in [n % 2 == 0, n % 2 != 0] {
                let mut session = if enabled {
                    DeliverySession::with_replan(8)
                } else {
                    DeliverySession::new(8)
                };
                let now = Instant::now();
                let outcome = session.deliver(
                    Some(start),
                    trace.config(),
                    now + Duration::from_micros(16667),
                    0,
                    || Some(Sample { serial: 2, ..start }),
                )?;
                let us = now.elapsed().as_micros();
                let status = match outcome {
                    _ if us >= 16_667 => "late",
                    Outcome::Late => "late",
                    Outcome::NoAction => {
                        assert!(!enabled);
                        "stop"
                    }
                    Outcome::Ready(batch) => {
                        assert!(enabled);
                        assert_eq!(batch.replaced, Some(turn.event.lock));
                        assert_eq!(batch.choice.event.lock.cells, turn.event.lock.cells);
                        assert_ne!(batch.choice.action, turn.action);
                        assert_eq!(batch.frames[0].frame, state.clock() + 1);
                        for button in &held {
                            assert!(!batch.frames[0].down.contains(button));
                        }
                        if batch.choice.event == turn.event {
                            "exact"
                        } else {
                            "cells"
                        }
                    }
                };
                println!("PROBE,{name}-{seed},{index},{enabled},{status},{us}");
            }
        }
    }
    Ok(())
}

#[test]
fn expiry_is_diagnostic_only_and_never_survives_a_rejected_sample() -> Result<(), String> {
    let mut state = big();
    state.roll = 3237;
    let visible = [Piece::J, Piece::Z, Piece::I, Piece::T].map(Block::from);
    let start = boundary(&state, &visible);
    let mut session = DeliverySession::with_replan(8);
    for serial in [1, 3] {
        let source = Sample { serial, ..start };
        assert!(matches!(
            send(
                &mut session,
                source,
                Sample {
                    serial: serial + 1,
                    ..start
                },
                0
            ),
            Outcome::NoAction
        ));
        if serial == 1 {
            let proposal = session.take_expired().ok_or("missing expiry")?;
            assert!(proposal.event.expired);
            assert_eq!(proposal.event.consumed, 0);
            assert!(
                state
                    .button_schedule(&visible, &proposal.action)?
                    .is_empty()
            );
            assert!(session.take_expired().is_none());
        }
    }
    assert!(matches!(
        send(&mut session, start, start, 0),
        Outcome::NoAction
    ));
    assert!(session.take_expired().is_none());
    Ok(())
}
