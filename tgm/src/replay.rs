//! Local Ti v1. Replay never asks the planner to choose a move.
use crate::{
    Action, Block, Button, Config, Controls, Event, Mode, Phase, Position, Style, Supply, suggest,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Turn {
    pub visible: Vec<Block>,
    pub action: Action,
    pub event: Event,
    pub first_change: Option<u32>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Trace {
    version: u8,
    gm_exam: bool,
    config: Config,
    mode: Mode,
    style: Style,
    seed: u64,
    pub turns: Vec<Turn>,
    pub end: Position,
}

struct Game {
    state: Position,
    supply: Supply,
    held: Vec<Button>,
}

impl Game {
    fn new(mode: Mode, style: Style, seed: u64, gm_exam: bool) -> Result<Self, String> {
        let mut state = Position::new(mode, style, 0);
        state.controls = Some(Controls::default());
        if gm_exam {
            if mode != Mode::TiMaster {
                return Err("GM exam requires Ti MASTER".into());
            }
            state.ti.qualified = 31;
            state.ti.exam = Some(32);
        }
        Ok(Self {
            state,
            supply: Supply::new(seed),
            held: Vec::new(),
        })
    }

    fn apply(&mut self, visible: Vec<Block>, action: Action) -> Result<Turn, String> {
        if self.state.expires_before_spawn() {
            return Err("action after pre-spawn expiry".into());
        }
        let (next, event) = self.state.play(&visible, &action)?;
        let frames = self.state.button_schedule(&visible, &action)?;
        let first_change = Controls::first_change_frame(&self.held, &frames)?;
        self.held = frames.last().map(|f| f.down.clone()).unwrap_or_default();
        self.supply.advance(event.consumed);
        self.state = next;
        Ok(Turn {
            visible,
            action,
            event,
            first_change,
        })
    }

    fn finish(&mut self) -> Result<(), String> {
        if self.state.phase.terminal() {
            return Ok(());
        }
        if self.state.expires_before_spawn() {
            self.state.expire();
        } else if !self.state.has_lock(&self.supply.visible(3)) {
            self.state.phase = Phase::TopOut;
        } else {
            return Err("unjustified terminal state".into());
        }
        Ok(())
    }
}

pub fn run(
    mode: Mode,
    style: Style,
    seed: u64,
    limit: usize,
    gm_exam: bool,
    cfg: Config,
) -> Result<Trace, String> {
    run_with(
        Scenario {
            mode,
            style,
            seed,
            gm_exam,
        },
        limit,
        cfg,
        |obs, config| suggest(obs.state, obs.visible, config),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scenario {
    pub mode: Mode,
    pub style: Style,
    pub seed: u64,
    pub gm_exam: bool,
}

/// Drive a fresh simulation from the chosen actions. The adapter sees only
/// the current observation. None requires independent proof of game end.
pub fn run_with(
    scenario: Scenario,
    limit: usize,
    cfg: Config,
    mut choose: impl FnMut(
        crate::runtime::Observation<'_>,
        Config,
    ) -> Result<Option<crate::Suggestion>, String>,
) -> Result<Trace, String> {
    let Scenario {
        mode,
        style,
        seed,
        gm_exam,
    } = scenario;
    cfg.validate()?;
    let mut game = Game::new(mode, style, seed, gm_exam)?;
    let mut turns = Vec::new();
    while turns.len() < limit && !game.state.phase.terminal() {
        let visible = game.supply.visible(3);
        let obs = crate::runtime::Observation {
            state: &game.state,
            visible: &visible,
            held: &game.held,
        };
        let Some(choice) = choose(obs, cfg)? else {
            game.finish()?;
            break;
        };
        let turn = game.apply(visible, choice.action)?;
        if choice.event != turn.event {
            return Err("prediction mismatch".into());
        }
        turns.push(turn);
    }
    Ok(Trace {
        version: 1,
        gm_exam,
        config: cfg,
        mode,
        style,
        seed,
        turns,
        end: game.state,
    })
}

impl Trace {
    /// Verify both traces before comparing. Policy may vary, search limits may not.
    /// Returns the length of the common prefix, including input timing and events.
    pub fn paired_prefix(&self, other: &Self) -> Result<usize, String> {
        let scenario = |t: &Self| Scenario {
            mode: t.mode,
            style: t.style,
            seed: t.seed,
            gm_exam: t.gm_exam,
        };
        if scenario(self) != scenario(other) {
            return Err("different replay scenarios".into());
        }
        let mut expected = self.config;
        expected.policy = other.config.policy;
        if expected != other.config {
            return Err("different search budgets".into());
        }
        self.verify()?;
        other.verify()?;
        Ok(self
            .turns
            .iter()
            .zip(&other.turns)
            .take_while(|(a, b)| a == b)
            .count())
    }

    /// Search options for a separate timing audit. Verification never searches.
    pub fn config(&self) -> Config {
        self.config
    }

    /// Rebuild the public starting position without exposing the supply.
    pub fn initial_position(&self) -> Result<Position, String> {
        Ok(Game::new(self.mode, self.style, self.seed, self.gm_exam)?.state)
    }

    pub fn verify(&self) -> Result<(), String> {
        if self.version != 1 {
            return Err("unsupported Ti trace version".into());
        }
        self.config.validate()?;
        let mut game = Game::new(self.mode, self.style, self.seed, self.gm_exam)?;
        for (i, record) in self.turns.iter().enumerate() {
            let visible = game.supply.visible(3);
            if visible != record.visible {
                return Err(format!("invalid observation at turn {i}"));
            }
            let replayed = game
                .apply(visible, record.action.clone())
                .map_err(|e| format!("turn {i}: {e}"))?;
            if replayed != *record {
                return Err(format!("turn {i} diverged"));
            }
        }
        if self.end.phase.terminal() {
            game.finish()?;
        }
        if game.state != self.end {
            return Err("final state diverged".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pre_spawn_expiry_rejects_even_a_legal_motion() -> Result<(), String> {
        let mut game = Game::new(Mode::Shirase, Style::Ars, 731058, false)?;
        game.state = Position::new(Mode::Shirase, Style::Ars, 1300);
        game.state.controls = Some(Controls::default());
        game.state.entry = 6;
        let visible = game.supply.visible(3);
        let action = suggest(&game.state, &visible, Config::adaptive())?
            .ok_or("no motion")?
            .action;
        game.state.roll = crate::position::ROLL_FRAMES - 6;
        let before = game.state.clone();
        assert!(game.state.play(&visible, &action)?.1.expired);
        assert_eq!(
            game.apply(visible.clone(), action).unwrap_err(),
            "action after pre-spawn expiry"
        );
        assert_eq!(game.state, before);
        assert_eq!(game.supply.visible(3), visible);
        game.finish()?;
        assert_eq!(game.state.phase, Phase::Complete);
        Ok(())
    }

    #[test]
    fn fresh_requires_evidence_for_end_and_checks_prediction() {
        let play = |lie: bool| {
            run_with(
                Scenario {
                    mode: Mode::Shirase,
                    style: Style::Ars,
                    seed: 731058,
                    gm_exam: false,
                },
                1,
                Config::adaptive(),
                |obs, cfg| {
                    assert_eq!(obs.visible.len(), 4);
                    if !lie {
                        return Ok(None);
                    }
                    let mut pick = suggest(obs.state, obs.visible, cfg)?.ok_or("no move")?;
                    pick.event.lines += 1;
                    Ok(Some(pick))
                },
            )
        };
        assert_eq!(play(false).unwrap_err(), "unjustified terminal state");
        assert_eq!(play(true).unwrap_err(), "prediction mismatch");
    }

    #[test]
    fn pairing_requires_matching_scenario_budget_and_verified_turns() {
        let play = |limit| {
            run(
                Mode::TiMaster,
                Style::Ars,
                47,
                limit,
                false,
                Config::default(),
            )
            .unwrap()
        };
        let a = play(2);
        let mut b = play(1);
        assert_eq!(a.paired_prefix(&b), Ok(1));
        b.config.policy = crate::Policy::Safe;
        assert_eq!(a.paired_prefix(&b), Ok(1));
        b.seed += 1;
        assert_eq!(
            a.paired_prefix(&b).unwrap_err(),
            "different replay scenarios"
        );
        b.seed -= 1;
        b.config.nodes += 1;
        assert_eq!(a.paired_prefix(&b).unwrap_err(), "different search budgets");
        b.config.nodes -= 1;
        b.turns[0].visible.clear();
        assert!(a.paired_prefix(&b).is_err());
        assert!(b.paired_prefix(&a).is_err());
    }

    #[test]
    fn timing_audit_uses_recorded_policy_and_exam() {
        let cfg = Config {
            policy: crate::Policy::Race,
            ..Config::adaptive()
        };
        let race = run(Mode::Shirase, Style::Ars, 101, 1, false, cfg).unwrap();
        let decoded: Trace = serde_json::from_slice(&serde_json::to_vec(&race).unwrap()).unwrap();
        assert_eq!(decoded.config(), cfg);
        let exam = run(Mode::TiMaster, Style::Srs, 101, 1, true, Config::default()).unwrap();
        let start = exam.initial_position().unwrap();
        assert_eq!((start.ti.qualified, start.ti.exam), (31, Some(32)));
        assert_eq!(start.clock(), 0);
    }

    #[test]
    fn round_trip_and_reject_corruption() {
        for mode in [Mode::Shirase, Mode::TiMaster] {
            for style in [Style::Ars, Style::Srs] {
                let raw = serde_json::to_vec(
                    &run(
                        mode,
                        style,
                        42,
                        8,
                        false,
                        Config {
                            depth: 1,
                            ..Config::default()
                        },
                    )
                    .unwrap(),
                )
                .unwrap();
                let mut t: Trace = serde_json::from_slice(&raw).unwrap();
                t.verify().unwrap();
                assert_eq!(t.end.locks, 8);
                let original = t.turns[1].first_change.replace(0);
                assert!(t.verify().is_err());
                t.turns[1].first_change = original;
                t.turns.pop();
                assert!(t.verify().is_err());
            }
        }
    }
}
