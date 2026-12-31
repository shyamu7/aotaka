use super::*;
use crate::{Mode, Piece, Style};
use std::cell::Cell;

#[test]
fn soft_cutoff_keeps_a_replayed_layer_but_never_extends_the_window() -> Result<(), String> {
    let mut state = Position::new(Mode::Shirase, Style::Ars, 300);
    state.controls = Some(Controls::default());
    state.entry = 6;
    let visible = [Piece::T.into(), Piece::I.into(), Piece::O.into()];
    let obs = Observation {
        state: &state,
        visible: &visible,
        held: &[],
    };
    let calls = Cell::new(0);
    let first = plan_with_clock(
        obs,
        Config {
            depth: 1,
            ..Config::default()
        },
        2000,
        || {
            calls.set(calls.get() + 1);
            16667
        },
    )
    .unwrap();
    let Outcome::Ready(first) = first else {
        return Err("missing root".into());
    };
    // Exclude the post-search and post-schedule checks. Enter the next layer
    // with only the reserve left, independent of route enumeration length.
    let through_root = calls.get() - 2;
    for (budget_us, cutoff) in [(0, 2000), (5000, 11667)] {
        let cfg = Config {
            depth: 2,
            budget_us,
            ..Config::default()
        };
        let run = |after| {
            let n = Cell::new(0);
            plan_with_clock(obs, cfg, 2000, || {
                n.set(n.get() + 1);
                if n.get() <= through_root {
                    16667
                } else if n.get() == through_root + 1 {
                    cutoff
                } else {
                    after
                }
            })
            .unwrap()
        };
        let Outcome::Ready(plan) = run(cutoff) else {
            return Err("lost fallback".into());
        };
        assert!(plan.choice.truncated);
        assert_eq!(plan.choice.depth, 1);
        assert_eq!(plan.choice.action, first.choice.action);
        assert_eq!(
            plan.choice.event,
            state.play(&visible, &plan.choice.action).unwrap().1
        );
        assert!(matches!(run(0), Outcome::Late));
    }
    assert!(matches!(
        plan_with_clock(obs, Config::default(), 2000, || 2000).unwrap(),
        Outcome::Late
    ));
    Ok(())
}

#[test]
fn no_settlement_cannot_become_a_plan() {
    let mut state = Position::new(Mode::TiMaster, Style::Srs, 0);
    state.controls = Some(Controls::default());
    let obs = Observation {
        state: &state,
        visible: &[Piece::O.into()],
        held: &[],
    };
    let left = Cell::new(16667);
    assert!(
        plan_with_clock(obs, Config::default(), 2000, || left.replace(2000))
            .unwrap_err()
            .contains("budget exhausted")
    );
}
