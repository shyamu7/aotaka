use tgm::{Config, Controls, Mode, Policy, Position, Style, Supply, replay, suggest};

fn config(policy: Policy) -> Config {
    Config {
        policy,
        ..Config::adaptive()
    }
}

#[test]
fn preserves_master_and_big_decisions() -> Result<(), String> {
    assert_eq!(Config::default().policy, Policy::Quad);
    assert_eq!(
        serde_json::from_str::<Config>("{}")
            .map_err(|e| e.to_string())?
            .policy,
        Policy::Quad
    );
    let visible = Supply::new(42).visible(3);
    for style in [Style::Ars, Style::Srs] {
        for (mode, level) in [(Mode::TiMaster, 900), (Mode::Shirase, 1300)] {
            let mut state = Position::new(mode, style, level);
            state.controls = Some(Controls::default());
            let baseline = suggest(&state, &visible, config(Policy::Target))?.ok_or("no move")?;
            for policy in [Policy::Quad, Policy::MultiClear, Policy::Adaptive] {
                assert_eq!(
                    suggest(&state, &visible, config(policy))?.as_ref(),
                    Some(&baseline)
                );
            }
        }
    }
    Ok(())
}

fn counts(style: Style, policy: Policy) -> Result<[usize; 5], String> {
    let trace = replay::run(Mode::Shirase, style, 42, 80, false, config(policy))?;
    let bytes = serde_json::to_vec(&trace).map_err(|e| e.to_string())?;
    let decoded: replay::Trace = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    decoded.verify()?;
    assert_eq!(decoded.config().policy, policy);
    assert_eq!(decoded.turns.len(), 80);
    let mut clears = [0; 5];
    for t in decoded.turns {
        clears[t.event.lines as usize] += 1;
    }
    Ok(clears)
}

#[test]
fn distinct_opening_clear_preferences_replay_in_both_styles() -> Result<(), String> {
    for style in [Style::Ars, Style::Srs] {
        let target = counts(style, Policy::Target)?;
        let quad = counts(style, Policy::Quad)?;
        let multi = counts(style, Policy::MultiClear)?;
        let adaptive = counts(style, Policy::Adaptive)?;
        assert!(quad[4] > target[4] && quad[4] > multi[4]);
        assert!(multi[1] < target[1]);
        assert!(multi[2..].iter().sum::<usize>() > target[2..].iter().sum::<usize>());
        assert!(adaptive[4] > target[4]);
    }
    Ok(())
}
