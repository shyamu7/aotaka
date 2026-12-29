//! Paired match traces contain decisions and checkpoints after both players
//! have settled at a tick. Verification follows the same event clock without
//! consulting either planner, including for plans still pending at timeout.
use super::{Block, Config, Match, Plan, Player, Position, Rules, Style, VsState, pair, validate};
use crate::{Action, Board, Event, bot::Observation, trace};
use serde::{Deserialize, Serialize};
use std::{
    io::{BufRead, Write},
    time::Instant,
};
use tetrisbot_engine::Bot;

const VERSION: &str = "tgm-versus-v1";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    version: String,
    seed: u64,
    styles: [Style; 2],
    configs: [Config; 2],
    rules: Rules,
}

#[derive(Serialize)]
struct Checkpoint {
    tick: u32,
    boards: [Board; 2],
    meters: [VsState; 2],
    levels: [u16; 2],
    // Raw, cancelled, sent and raised in seat order.
    attacks: [[u32; 4]; 2],
}

#[derive(Serialize)]
struct Footer<'a> {
    checksum: u64,
    end: &'a [Match; 2],
}

/// Only produced after an entire paired trace has passed verification.
/// Unfinished actions at the round limit have no corresponding lock.
#[derive(Serialize)]
pub struct Frame {
    #[serde(flatten)]
    checkpoint: Checkpoint,
    locks: [Option<(Action, Event)>; 2],
}

pub(super) enum Tape<'a> {
    Live,
    Write(&'a mut dyn Write, u64),
    Read(&'a mut dyn BufRead, u64, usize, Option<&'a mut Vec<Frame>>),
}

impl Tape<'_> {
    pub(super) fn plan(
        &mut self,
        seat: usize,
        s: &Position,
        visible: Vec<Block>,
        cfg: Config,
    ) -> Result<Plan, String> {
        let entry = s.frames + s.entry as u32;
        if let Self::Read(input, sum, line, _) = self {
            *line += 1;
            let error = |why: String| format!("line {line}: {why}");
            let plan: Plan = trace::read(input, sum).map_err(error)?;
            if plan.seat != seat || plan.visible != visible {
                return Err(error("seat or visible supply mismatch".into()));
            }
            let active = match &plan.action {
                Some(action) => s.play(&visible, action).map_err(error)?.1.lock.active,
                None if s.has_lock(&visible) => return Err(error("invalid top-out".into())),
                None => 0,
            };
            if plan.at != entry + active as u32 {
                return Err(error("scheduled lock time mismatch".into()));
            }
            return Ok(plan);
        }
        let start = Instant::now();
        let (mut planner, budget) = cfg.split();
        let decision = planner.decide(
            Observation {
                position: s,
                visible: &visible,
            },
            budget,
        )?;
        let latency_us = start.elapsed().as_micros() as u64;
        // A blocked spawn takes effect after entry, never before an earlier opponent lock.
        let plan = Plan {
            seat,
            latency_us,
            visible,
            truncated: decision.diagnostics.truncated,
            at: entry
                + decision
                    .analysis
                    .map_or(0, |event| event.lock.active as u32),
            action: decision.plan,
        };
        if let Self::Write(out, sum) = self {
            trace::write(out, sum, &plan)?;
        }
        Ok(plan)
    }

    pub(super) fn checkpoint(
        &mut self,
        tick: u32,
        players: &[Player; 2],
        plans: &[Plan; 2],
        locks: [Option<Event>; 2],
    ) -> Result<(), String> {
        if matches!(self, Self::Live) {
            return Ok(());
        }
        let cp = Checkpoint {
            tick,
            boards: players.each_ref().map(|p| p.position.board),
            meters: players.each_ref().map(|p| p.position.vs),
            levels: players.each_ref().map(|p| p.position.level),
            attacks: players
                .each_ref()
                .map(|p| [p.stats.raw, p.stats.cancelled, p.stats.sent, p.stats.raised]),
        };
        match self {
            Self::Write(out, sum) => trace::write(out, sum, &cp),
            Self::Read(input, sum, line, frames) => {
                *line += 1;
                let row = trace::read_line(input).map_err(|e| format!("line {line}: {e}"))?;
                if row != trace::encode(&cp)? {
                    return Err(format!("line {line}: settlement mismatch at frame {tick}"));
                }
                trace::update(sum, &row);
                if let Some(frames) = frames {
                    frames.push(Frame {
                        checkpoint: cp,
                        locks: std::array::from_fn(|i| {
                            locks[i].and_then(|event| {
                                plans[i].action.clone().map(|action| (action, event))
                            })
                        }),
                    });
                }
                Ok(())
            }
            Self::Live => unreachable!(),
        }
    }
}

pub fn record(
    seed: u64,
    styles: [Style; 2],
    configs: [Config; 2],
    rules: Rules,
    out: &mut dyn Write,
) -> Result<[Match; 2], String> {
    validate(rules, configs)?;
    let mut sum = trace::OFFSET;
    trace::write(
        out,
        &mut sum,
        &Header {
            version: VERSION.into(),
            seed,
            styles,
            configs,
            rules,
        },
    )?;
    let mut tape = Tape::Write(out, sum);
    let result = pair(seed, styles, configs, rules, &mut tape)?;
    let Tape::Write(out, checksum) = tape else {
        unreachable!()
    };
    out.write_all(&trace::encode(&Footer {
        checksum,
        end: &result,
    })?)
    .and_then(|()| out.flush())
    .map_err(|e| e.to_string())?;
    Ok(result)
}

pub fn verify(input: impl BufRead) -> Result<[Match; 2], String> {
    replay(input, None)
}

pub fn timeline(input: impl BufRead) -> Result<([Match; 2], Vec<Frame>), String> {
    let mut frames = Vec::new();
    let result = replay(input, Some(&mut frames))?;
    Ok((result, frames))
}

fn replay(mut input: impl BufRead, frames: Option<&mut Vec<Frame>>) -> Result<[Match; 2], String> {
    let mut sum = trace::OFFSET;
    let h: Header = trace::read(&mut input, &mut sum).map_err(|e| format!("line 1: {e}"))?;
    if h.version != VERSION {
        return Err("line 1: unsupported SHIRANUI trace version".into());
    }
    let mut tape = Tape::Read(&mut input, sum, 1, frames);
    let result = pair(h.seed, h.styles, h.configs, h.rules, &mut tape)?;
    let Tape::Read(mut input, checksum, line, _) = tape else {
        unreachable!()
    };
    let footer = trace::read_line(&mut input).map_err(|e| format!("line {}: {e}", line + 1))?;
    if footer
        != trace::encode(&Footer {
            checksum,
            end: &result,
        })?
    {
        return Err(format!("line {}: result or checksum mismatch", line + 1));
    }
    if !input.fill_buf().map_err(|e| e.to_string())?.is_empty() {
        return Err(format!("line {}: trailing data", line + 2));
    }
    Ok(result)
}
