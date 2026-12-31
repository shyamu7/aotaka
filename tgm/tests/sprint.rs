use tgm::{Config, Controls, Mode, Phase, Policy, Position, Style, Supply, suggest};

#[test]
fn sprint_requires_clean_low_shirase_stack() {
    for style in [Style::Ars, Style::Srs] {
        let mut state = Position::new(Mode::Shirase, style, 500);
        state.board.0[0] = 255;
        assert!(state.sprint_window());
        state.board.0[0] = 511;
        assert!(!state.sprint_window());
        state.board.0[0] = 2;
        assert!(!state.sprint_window());
        state.board.0[0] = 0;
        state.phase = Phase::Big;
        assert!(!state.sprint_window());
        assert!(!Position::new(Mode::TiMaster, style, 500).sprint_window());
    }
}

#[test]
fn sprint_replays_distinct_opening_and_preserves_defaults() -> Result<(), String> {
    let mut state = Position::new(Mode::Shirase, Style::Srs, 0);
    state.controls = Some(Controls::default());
    let visible = Supply::new(731058).visible(3);
    let choose = |policy| {
        let config = Config {
            policy,
            ..Config::adaptive()
        };
        suggest(&state, &visible, config)?.ok_or_else(|| String::from("no path"))
    };
    assert_eq!(Config::adaptive().policy, Policy::Target);
    let target = choose(Policy::Target)?;
    let sprint = choose(Policy::Sprint)?;
    assert_ne!(target.action, sprint.action);
    assert_eq!(state.play(&visible, &sprint.action)?.1, sprint.event);
    assert_eq!(choose(Policy::SprintRace)?, sprint);
    assert_eq!((target.event.lock.active, sprint.event.lock.active), (4, 2));
    Ok(())
}
