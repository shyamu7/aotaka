//! One event loop for interactive play, offline runs and strict replay.
//! A source supplies inputs only. The referee schedules both locks and commits
//! outgoing packets after both sides have settled.
use super::*;
use crate::{
    decision::{Input, Jstris},
    engine::{Arena, GameState},
};

#[derive(Clone, Copy, Default)]
pub struct MatchConfig {
    pub periods: [Cadence; 2],
    pub phase_ms: u32,
    pub rotations: [moves::Rotations; 2],
}

#[derive(Clone, Copy, Default)]
pub enum Visibility {
    #[default]
    Own,
    Meter,
    Both,
}

pub struct Seat<'a> {
    pub bot: &'a mut dyn Bot<Jstris>,
    pub budget: Budget,
    pub visibility: Visibility,
}

impl<'a> Seat<'a> {
    pub fn new(bot: &'a mut dyn Bot<Jstris>, budget: Budget) -> Self {
        Self {
            bot,
            budget,
            visibility: Visibility::Own,
        }
    }

    fn decide(&mut self, state: &State, side: Side) -> Result<Option<Input>, String> {
        if state.players[side as usize].next != state.now {
            return Ok(None);
        }
        let observation = state.observe((side, self.visibility));
        let answer = self.bot.decide(observation, self.budget)?;
        answer
            .plan
            .map(Some)
            .ok_or_else(|| format!("{} 没有可用落点", self.bot.name()))
    }
}

pub(super) enum Challenger<'a> {
    Local(Seat<'a>),
    Configured(&'a mut crate::configured::Seat, usize),
}

pub(super) enum Source<'a> {
    Recorded,
    Local([Seat<'a>; 2]),
    Lab(&'a mut [Planner; 2]),
    Configured(&'a mut [crate::configured::Seat; 2]),
    External(Challenger<'a>, &'a mut Opponent),
}

#[derive(Clone, Copy)]
enum Side {
    First,
    Second,
}

struct State {
    players: [Player; 2],
    clock: Clock,
    now: u32,
}

impl GameState<Jstris> for State {
    type Seat = (Side, Visibility);
    fn observe(&self, (side, visibility): Self::Seat) -> Observation {
        let i = side as usize;
        let other = &self.players[1 - i];
        let both = matches!(visibility, Visibility::Both);
        Observation {
            me: self.players[i].view(!matches!(visibility, Visibility::Own)),
            opponent: both.then(|| other.opponent_view()),
            opponent_offset_ms: both.then(|| other.next.saturating_sub(self.now)),
        }
    }
}

impl State {
    fn configured(
        &self,
        i: usize,
        seat: &mut crate::configured::Seat,
        reserved: usize,
    ) -> Result<Input, String> {
        let visibility = match seat.policy.visibility {
            aotaka_engine::policy::Visibility::Own => Visibility::Own,
            aotaka_engine::policy::Visibility::Meter => Visibility::Meter,
            aotaka_engine::policy::Visibility::Both => Visibility::Both,
        };
        let side = if i == 0 { Side::First } else { Side::Second };
        let obs = self.observe((side, visibility));
        // Only the visible, already inserted G cells carry provenance.
        let garbage = self.players[i]
            .cells
            .iter()
            .enumerate()
            .fold(0_u64, |mask, (i, row)| {
                mask | (u64::from(row.contains(&Some('G'))) << i)
            });
        seat.decide_sharing(obs, garbage, reserved)
    }
}

pub struct Snapshot {
    pub time_ms: u32,
    pub boards: [Board; 2],
    pub locks: [u32; 2],
    pub pending: [u32; 2],
    pub attack: [u32; 2],
    pub sent: [u32; 2],
}

pub enum Event {
    Locks {
        time_ms: u32,
        actions: [Option<Input>; 2],
        outcomes: [Lock; 2],
    },
    Forfeit {
        time_ms: u32,
    },
}

pub struct Match<'a> {
    state: State,
    source: Source<'a>,
    playback: Option<Playback<'a>>,
    at_ms: Option<u32>,
    timings: [Timing; 2],
    report: Report,
    failed: bool,
}

impl<'a> Match<'a> {
    /// Only explicit live matches take bots. Verification has no fallback engine.
    pub fn new(seed: u64, config: MatchConfig, seats: [Seat<'a>; 2]) -> Result<Self, String> {
        let [a, b] = config
            .rotations
            .map(|r| u8::from(r == moves::Rotations::Jstris180));
        let clock = Clock {
            periods: config.periods,
            phase: config.phase_ms,
            budget_ms: None,
            half_turns: a | b << 1,
        };
        Self::build(seed, clock, Source::Local(seats), None, None)
    }

    pub(super) fn build(
        seed: u64,
        clock: Clock,
        mut source: Source<'a>,
        playback: Option<Playback<'a>>,
        at_ms: Option<u32>,
    ) -> Result<Self, String> {
        let players = clock.players(seed)?;
        if let Source::Local(seats) = &mut source {
            for seat in seats {
                seat.bot.reset();
            }
        }
        let report = Report {
            log: clock.header(seed),
            summary: String::new(),
            frame: at_ms.map(|_| render(&players, 0, "开局")),
        };
        Ok(Self {
            state: State {
                players,
                clock,
                now: 0,
            },
            source,
            playback,
            at_ms,
            timings: Default::default(),
            report,
            failed: false,
        })
    }

    pub(super) fn players(&self) -> &[Player; 2] {
        &self.state.players
    }

    pub fn finish(mut self) -> Result<Report, String> {
        while self.step()?.is_some() {}
        Ok(self.report)
    }

    fn close(&mut self, winner: &str) -> Result<(), String> {
        let mut summary = format!("winner={winner} time={}ms", self.state.now);
        for (i, p) in self.state.players.iter().enumerate() {
            self.timings[i].report(i + 1);
            write!(
                summary,
                " | P{} locks={} attack={} sent={}",
                i + 1,
                p.locks,
                p.raw,
                p.sent
            )
            .unwrap();
        }
        let footer = format!("end {summary}");
        if let Some(playback) = &mut self.playback
            && (playback.change.is_some()
                || playback.lines.next() != Some(footer.as_str())
                || playback.lines.next().is_some())
        {
            return Err("结束记录缺失、不一致或含额外数据".into());
        }
        writeln!(self.report.log, "{footer}").unwrap();
        self.report.summary = summary;
        Ok(())
    }

    fn live(&mut self) -> Result<Option<[Option<Input>; 2]>, String> {
        let State {
            players,
            clock,
            now,
        } = &self.state;
        match &mut self.source {
            Source::Recorded => Err("回放不能重新选招".into()),
            Source::Local([a, b]) => Ok(Some([
                a.decide(&self.state, Side::First)?,
                b.decide(&self.state, Side::Second)?,
            ])),
            Source::Configured(seats) => {
                let mut actions = [None, None];
                for (i, player) in players.iter().enumerate() {
                    if player.next != *now {
                        continue;
                    }
                    let reserved = seats[1 - i].reserved();
                    actions[i] = Some(self.state.configured(i, &mut seats[i], reserved)?);
                }
                Ok(Some(actions))
            }
            Source::Lab(plans) => {
                let mut out = [None, None];
                for i in 0..2 {
                    if players[i].next == *now {
                        out[i] = Some(self.timings[i].plan(
                            &mut plans[i],
                            &players[i],
                            &players[1 - i],
                            clock.budget_ms,
                        )?);
                    }
                }
                Ok(Some(out))
            }
            Source::External(first, remote) => {
                let local = match first {
                    Challenger::Local(_) => 0,
                    Challenger::Configured(_, index) => *index,
                };
                let p = &players[1 - local];
                remote.prepare(
                    &p.board,
                    p.supply.visible(),
                    p.supply.held,
                    p.supply.bag,
                    p.chain,
                    &p.cells,
                )?;
                let a = match first {
                    Challenger::Local(first) => {
                        if let Some(end) = remote.deadline() {
                            first.budget = Budget::Until(end);
                        }
                        first.decide(&self.state, Side::First)?
                    }
                    Challenger::Configured(seat, _) => Some(self.state.configured(local, seat, 0)?),
                };
                let b = remote
                    .choose(&p.board, p.supply.visible(), p.supply.held)
                    .map_err(|e| format!("{now}ms {e}"))?;
                // The legacy TMR format can only encode P2 forfeits.
                if local == 1 && b.is_none() {
                    return Err(format!("{now}ms P1 TBP forfeit"));
                }
                Ok(b.map(|b| {
                    if local == 0 {
                        [a, Some(b)]
                    } else {
                        [Some(b), a]
                    }
                }))
            }
        }
    }

    fn forfeit(&mut self) -> Result<Option<Event>, String> {
        let now = self.state.now;
        if !self.state.clock.synchronous() || self.state.players[1].next != now {
            return Err(format!("{now}ms 非法弃权事件"));
        }
        writeln!(self.report.log, "{now} forfeit P2").unwrap();
        self.close("P1 reason=P2-forfeit")?;
        Ok(Some(Event::Forfeit { time_ms: now }))
    }

    fn tick(&mut self) -> Result<Option<Event>, String> {
        if self.result().is_some() {
            return Ok(None);
        }
        let now = self.state.players[0].next.min(self.state.players[1].next);
        if now > LIMIT {
            self.close("draw-limit")?;
            return Ok(None);
        }
        self.state.now = now;
        let mut expected = None;
        let actions = if let Some(input) = &mut self.playback {
            let line = input
                .lines
                .next()
                .ok_or_else(|| format!("{now}ms 回放缺失"))?;
            if line == format!("{now} forfeit P2") {
                return self.forfeit();
            }
            let mut actions = playback_actions(line).map_err(|e| format!("{now}ms {e}"))?;
            let players = &self.state.players;
            if let Some((turn, action)) = input.change
                && players[0].next == now
                && players[0].locks + 1 == turn
            {
                let Source::Lab(plans) = &mut self.source else {
                    return Err("缺少分支策略".into());
                };
                for (i, plan) in plans.iter_mut().enumerate() {
                    plan.turns = players[i].locks as usize;
                    if players[i].next == now
                        && Some(self.timings[i].plan(plan, &players[i], &players[1 - i], None)?)
                            != actions[i]
                    {
                        return Err(format!("{now}ms P{} 与原策略的首招不符", i + 1));
                    }
                }
                actions[0] = Some(Input::decode(action.to_owned())?);
                self.playback = None;
            } else {
                expected = Some(line);
            }
            actions
        } else if let Some(actions) = self.live()? {
            actions
        } else {
            return self.forfeit();
        };

        let state = &mut self.state;
        for (i, action) in actions.iter().enumerate() {
            if state.clock.rotations(i) == moves::Rotations::Quarter
                && action.as_ref().is_some_and(|a| a.path.contains('F'))
            {
                return Err(format!("{now}ms P{} 未启用 180° 旋转", i + 1));
            }
        }
        let players = &mut state.players;
        let locks = settle(players, now, actions.each_ref().map(Option::as_ref))?;
        if let Source::Configured(seats) = &mut self.source {
            for i in 0..2 {
                if let Some(actual) = &actions[i] {
                    seats[i].record(now, actual, &locks[i]);
                }
            }
        }
        if let Source::External(Challenger::Configured(seat, i), _) = &mut self.source
            && let Some(actual) = &actions[*i]
        {
            seat.record(now, actual, &locks[*i]);
        }
        if let Source::Lab(plans) = &mut self.source {
            for i in 0..2 {
                plans[i].observe(
                    actions[i].is_some() && !self.timings[i].used_reserve,
                    actions[1 - i].as_ref().map(|_| locks[1 - i].sent),
                );
            }
        }
        let wait =
            |i: usize| actions[i].is_none() && state.clock.periods[0] != state.clock.periods[1];
        let line = format!(
            "{now} {} {} | P1 {} {} | P2 {} {}",
            command(&actions[0]),
            command(&actions[1]),
            locks[0].detail,
            players[0].snapshot(wait(0)),
            locks[1].detail,
            players[1].snapshot(wait(1))
        );
        if expected.is_some_and(|e| e != line) {
            return Err(format!("{now}ms 事件或盘面与回放不符"));
        }
        writeln!(self.report.log, "{line}").unwrap();
        if self.at_ms.is_some_and(|t| t >= now) {
            self.report.frame = Some(render(
                players,
                now,
                &format!(
                    "P1 {} {}\nP2 {} {}",
                    command(&actions[0]),
                    locks[0].detail,
                    command(&actions[1]),
                    locks[1].detail
                ),
            ));
        }
        match (players[0].dead, players[1].dead) {
            (true, true) => self.close("draw-double")?,
            (false, true) => self.close("P1")?,
            (true, false) => self.close("P2")?,
            _ => {}
        }
        Ok(Some(Event::Locks {
            time_ms: now,
            actions,
            outcomes: locks,
        }))
    }
}

impl Arena for Match<'_> {
    type Snapshot = Snapshot;
    type Event = Event;
    type Result = Report;

    fn snapshot(&self) -> Snapshot {
        let players = self.state.players.each_ref();
        Snapshot {
            time_ms: self.state.now,
            boards: players.map(|p| p.board),
            locks: players.map(|p| p.locks),
            pending: players.map(|p| p.meter.pending()),
            attack: players.map(|p| p.raw),
            sent: players.map(|p| p.sent),
        }
    }
    fn step(&mut self) -> Result<Option<Event>, String> {
        if self.failed {
            return Err("对局已因错误终止".into());
        }
        let result = self.tick();
        self.failed = result.is_err();
        result
    }
    fn result(&self) -> Option<&Report> {
        (!self.report.summary.is_empty()).then_some(&self.report)
    }
}

fn command(input: &Option<Input>) -> String {
    input.as_ref().map_or_else(|| "-".into(), Input::command)
}
