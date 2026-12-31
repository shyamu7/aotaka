//! Audit a verified Ti trace. Timing probes never drive the reference game.
use std::{
    env,
    fs::File,
    time::{Duration, Instant},
};
use tgm::{
    Button, ButtonFrame, Config, Controls,
    replay::Trace,
    runtime::{self, DeliverySession, Observation, Outcome, Queue, Sample},
};

const WINDOW: Duration = Duration::from_micros(16_667);

fn measure(obs: Observation<'_>, cfg: Config) -> Result<(&'static str, u128), String> {
    let start = Instant::now();
    let deadline = start + WINDOW;
    let status = match runtime::prepare(obs, cfg, deadline)? {
        Outcome::Ready(pending) => {
            if pending.release(obs, obs.state.clock(), 1)?.is_some() {
                "sent"
            } else if Instant::now() >= deadline {
                "late"
            } else {
                "blocked"
            }
        }
        Outcome::Late => "late",
        Outcome::NoAction => "empty",
    };
    Ok((status, start.elapsed().as_micros()))
}

fn batch_matches(frames: &[ButtonFrame], expected: &[ButtonFrame], receipt: bool) -> bool {
    let Some(extra) = frames.strip_prefix(expected) else {
        return false;
    };
    match (receipt, extra) {
        (false, []) => true,
        (true, [tail]) => {
            tail.down.is_empty()
                && expected.last().and_then(|lock| lock.frame.checked_add(1)) == Some(tail.frame)
        }
        _ => false,
    }
}

struct Chain {
    session: DeliverySession,
    queue: Queue,
    had_tail: bool,
    serial: u64,
}

fn send(
    obs: Observation<'_>,
    cfg: Config,
    prior: &mut Chain,
    window: Duration,
) -> Result<(Option<runtime::Batch>, u128), String> {
    let now = obs.state.clock();
    let reserve = u32::from(obs.state.entry > 0);

    let sample = Sample {
        observation: obs,
        session: 1,
        serial: prior.serial,
        frame: now,
        history_epoch: 0,
        queue: prior.queue,
    };
    prior.serial += 2;
    let start = Instant::now();
    let deadline = start + window;
    let result = prior
        .session
        .deliver(Some(sample), cfg, deadline, reserve, || {
            Some(Sample {
                serial: sample.serial + 1,
                ..sample
            })
        });
    let elapsed = start.elapsed();
    let us = elapsed.as_micros();
    if elapsed >= window {
        return Err(format!("late at {now} after {elapsed:?}"));
    }
    let batch = match result? {
        Outcome::Ready(batch) => Some(batch),
        Outcome::Late => return Err(format!("late at {now} after {elapsed:?}")),
        Outcome::NoAction => None,
    };
    Ok((batch, us))
}

fn accept(
    prior: &mut Chain,
    sent: &runtime::Batch,
    schedule: &[ButtonFrame],
) -> Result<(), String> {
    let expected = if prior.had_tail {
        let Some((lead, rest)) = schedule.split_first() else {
            return Err("missing queued frame".into());
        };
        if !lead.down.is_empty() {
            return Err("non-neutral queued frame".into());
        }
        rest
    } else {
        schedule
    };
    if !batch_matches(&sent.frames, expected, sent.queued_release) {
        return Err("input mismatch".into());
    }
    prior.queue = Queue::Accepted(sent.id);
    prior.had_tail = sent.queued_release;
    Ok(())
}

fn chain(
    obs: Observation<'_>,
    cfg: Config,
    prior: &mut Chain,
    window: Duration,
    turn: &tgm::replay::Turn,
    schedule: &[ButtonFrame],
) -> Result<(&'static str, u128), String> {
    let now = obs.state.clock();

    let had_tail = prior.had_tail;
    let (batch, us) = send(obs, cfg, prior, window)?;
    let sent = batch.ok_or_else(|| format!("refused at {now} after {us}us"))?;
    if sent.choice.action != turn.action || sent.choice.event != turn.event {
        return Err(format!("decision diverged at {now} after {us}us"));
    }
    accept(prior, &sent, schedule)?;
    Ok((if had_tail { "queued" } else { "local" }, us))
}

#[derive(Clone, Copy)]
enum Audit {
    Static,
    Timed,
    Chain(Duration),
}

fn audit(path: &str, mode: Audit) -> Result<(), String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let trace: Trace = serde_json::from_reader(file).map_err(|e| e.to_string())?;
    trace.verify()?;
    let mut state = trace.initial_position()?;
    let mut prior = new_chain();
    let mut held = Vec::<Button>::new();
    for (i, turn) in trace.turns.iter().enumerate() {
        let obs = Observation {
            state: &state,
            visible: &turn.visible,
            held: &held,
        };
        let schedule = state.button_schedule(obs.visible, &turn.action)?;
        let now = state.clock();
        let direct = Controls::can_deliver(&held, &schedule, now, 1)?;
        let zero = Controls::can_deliver(&held, &schedule, now, 0)?;
        let queued = match schedule.split_first() {
            Some((first, rest)) if state.entry > 0 && first.down.is_empty() => {
                Controls::can_deliver(&[], rest, now, 1)?
            }
            _ => direct,
        };
        let (result, us) = match mode {
            _ if turn.event.expired => ("skip", 0),
            Audit::Static => ("skip", 0),
            Audit::Timed => measure(obs, trace.config())?,
            Audit::Chain(window) => {
                chain(obs, trace.config(), &mut prior, window, turn, &schedule)?
            }
        };
        let gravity = state.physics().speed.gravity;
        println!(
            "{path},{i},{gravity},{},{zero},{direct},{queued},{result},{us}",
            state.entry
        );
        held = schedule.last().map(|f| f.down.clone()).unwrap_or_default();
        state = state.play(&turn.visible, &turn.action)?.0;
    }
    Ok(())
}

fn new_chain() -> Chain {
    Chain {
        session: DeliverySession::new(1),
        queue: Queue::Empty,
        had_tail: false,
        serial: 1,
    }
}

fn step(
    obs: Observation<'_>,
    cfg: Config,
    prior: &mut Chain,
    window: Duration,
) -> Result<Option<tgm::Suggestion>, String> {
    let (batch, us) = send(obs, cfg, prior, window)?;
    let Some(sent) = batch else {
        // Only the actual rejected, expired proposal may end a roll without a batch.
        // Otherwise Game::finish must prove a pre-spawn timeout or top-out.
        let end = prior.session.take_expired();
        let kind = if end.is_some() { "expired" } else { "none" };
        eprintln!("{},{},{kind},{us}", obs.state.locks, obs.state.clock());
        return Ok(end);
    };
    let schedule = obs
        .state
        .button_schedule(obs.visible, &sent.choice.action)?;
    accept(prior, &sent, &schedule)?;
    let change = match sent.replaced {
        None => "direct",
        Some(old) if old == sent.choice.event.lock => "equal",
        Some(old)
            if old
                .cells
                .iter()
                .all(|c| sent.choice.event.lock.cells.contains(c)) =>
        {
            "cells"
        }
        Some(_) => "alternate",
    };
    eprintln!(
        "{},{},{},{us},{change}",
        obs.state.locks,
        obs.state.clock(),
        sent.choice.truncated
    );
    Ok(Some(sent.choice))
}

fn profile(scenario: &str, options: &[String]) -> Result<(Config, Chain), String> {
    use tgm::Policy;
    let mut cfg = Config::adaptive();
    if scenario == "race" {
        cfg.policy = Policy::Race;
    }
    let mut prior = new_chain();
    match options {
        [] => {}
        [profile, reserve] => {
            let session = match profile.as_str() {
                "strict" => DeliverySession::new(1),
                "replan" | "sprint" => DeliverySession::with_replan(1),
                _ => return Err("expected strict|replan|sprint and search reserve in us".into()),
            };
            if profile == "sprint" {
                cfg.policy = if scenario == "race" {
                    Policy::SprintRace
                } else {
                    Policy::Sprint
                };
            }
            prior.session =
                session.with_search_reserve_us(reserve.parse().map_err(|_| "invalid reserve")?);
        }
        _ => return Err("expected profile and reserve".into()),
    }
    Ok((cfg, prior))
}

/// One independent game per process. No recorded future turns are loaded.
fn fresh(args: &[String], window: Duration) -> Result<(), String> {
    use tgm::{Mode, Style};
    let [scenario, style, seed, options @ ..] = args else {
        return Err("expected normal|exam|shirase|race ars|srs seed".into());
    };
    let mode = match scenario.as_str() {
        "normal" | "exam" => Mode::TiMaster,
        "shirase" | "race" => Mode::Shirase,
        _ => return Err("invalid scenario".into()),
    };
    let style = match style.as_str() {
        "ars" => Style::Ars,
        "srs" => Style::Srs,
        _ => return Err("invalid style".into()),
    };
    let (cfg, mut prior) = profile(scenario, options)?;
    let trace = tgm::replay::run_with(
        tgm::replay::Scenario {
            mode,
            style,
            seed: seed.parse().map_err(|_| "invalid seed")?,
            gm_exam: scenario == "exam",
        },
        3000,
        cfg,
        |obs, cfg| step(obs, cfg, &mut prior, window),
    )?;
    trace.verify()?;
    if !trace.end.phase.terminal() {
        return Err("turn limit".into());
    }
    serde_json::to_writer(std::io::stdout().lock(), &trace).map_err(|e| e.to_string())
}

fn main() -> Result<(), String> {
    let mut args = env::args().skip(1).peekable();
    let mode = match args.peek().map(String::as_str) {
        Some("--fresh" | "--check-fresh") => {
            let window = if args.next().as_deref() == Some("--fresh") {
                WINDOW
            } else {
                Duration::from_secs(30)
            };
            return fresh(&args.collect::<Vec<_>>(), window);
        }
        Some("--timed") => {
            args.next();
            Audit::Timed
        }
        Some("--chain") => {
            args.next();
            Audit::Chain(WINDOW)
        }
        Some("--check-chain") => {
            args.next();
            // Logical consistency only. Keep scheduler stalls out of timing results.
            Audit::Chain(Duration::from_secs(30))
        }
        _ => Audit::Static,
    };
    if args.peek().is_none() {
        return Err("delivery [--timed | --chain | --check-chain] <trace.json> ...".into());
    }
    for path in args {
        if path.starts_with("--") {
            return Err(format!("unexpected argument {path}"));
        }
        audit(&path, mode).map_err(|err| format!("{path}: {err}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_immediate_neutral_tail_matches_a_receipt() {
        let lock = ButtonFrame {
            frame: 77,
            down: vec![Button::Down],
        };
        let expected = std::slice::from_ref(&lock);
        let mut frames = vec![
            lock.clone(),
            ButtonFrame {
                frame: 78,
                down: vec![],
            },
        ];
        assert!(batch_matches(&frames, expected, true));
        assert!(!batch_matches(&frames, expected, false));
        assert!(!batch_matches(expected, expected, true));
        assert!(batch_matches(expected, expected, false));
        frames[1].frame = 79;
        assert!(!batch_matches(&frames, expected, true));
        frames[1].frame = 78;
        frames[1].down.push(Button::Left);
        assert!(!batch_matches(&frames, expected, true));
    }
}
