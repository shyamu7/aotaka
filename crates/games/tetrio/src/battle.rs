//! Local match clock. The judge owns real packets and each side plans
//! against a private snapshot taken at the start of its current piece.
use super::{
    Duel, Packet,
    movement::{Field, physics::Flight},
    planner::{Position, RevealedHole, Search, Selection, Turn, rise},
    solo::bags,
};
use crate::{Board, Piece};

mod cadence;

/// Public information after the opponent's last completed lock. Never
/// exposes their in-flight inputs, hidden rows, future queue or hole stream.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Opponent {
    pub board: Board,
    pub b2b: Option<u32>,
    pub combo: Option<u32>,
    pub pending: u64,
    pub locks: u64,
    pub last_frame: u32,
    pub last_interval: u32,
    /// Optional next two lock estimates from completed, public timestamps.
    pub estimated_locks: Option<[u32; 2]>,
}

impl Opponent {
    pub fn recent_locks(&self, now: u32) -> [u32; 2] {
        let gap = self.last_interval.max(1);
        let next = self
            .last_frame
            .saturating_add(gap)
            .max(now.saturating_add(1));
        [next, next.saturating_add(gap)]
    }
}

#[derive(Clone, Copy)]
pub struct Observation<'a> {
    pub side: usize,
    pub position: &'a Position,
    pub visible: &'a [Piece],
    pub opponent: Opponent,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Input {
    pub hold: bool,
    pub path: String,
}

impl From<&Turn> for Input {
    fn from(t: &Turn) -> Self {
        Self {
            hold: t.hold,
            path: t.landing.path.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub side: usize,
    /// Outcome is authoritative, after cross-cancellation.
    pub turn: Turn,
    pub field: Field,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    Limit,
    BlockOut,
    Overflow,
    NoPlan,
}
#[derive(Debug, PartialEq, Eq)]
pub struct Match {
    pub events: Vec<Event>,
    pub frame: u32,
    pub stopped: [Option<Stop>; 2],
}

struct Holes {
    rng: aotaka_core::supply::Stream,
    last: Option<(u32, u8, usize)>,
}
impl Holes {
    fn for_packet(&mut self, p: &Packet) -> usize {
        // FIFO means only the last packet can appear again on another lock.
        if let Some((frame, index, hole)) = self.last
            && (frame, index) == (p.frame, p.index)
        {
            return hole;
        }
        let hole = self.rng.below(10);
        self.last = Some((p.frame, p.index, hole));
        hole
    }
}

#[derive(Default)]
struct Side {
    field: Field,
    hold: Option<Piece>,
    cursor: usize,
    cleared: bool,
    moving: Option<Turn>,
    last_event: Option<usize>,
    revealed: Option<RevealedHole>,
    last_frame: u32,
    last_interval: u32,
    cadence: cadence::Cadence,
}
impl Side {
    fn public(&self, judge: &Duel, i: usize, now: u32) -> Opponent {
        let player = &judge.players[i];
        let mut public = Opponent {
            board: Board(self.field.board.0.map(|col| col & 0xF_FFFF)),
            b2b: player.b2b,
            combo: player.combo,
            pending: player.pending(),
            locks: player.locks,
            last_frame: self.last_frame,
            last_interval: self.last_interval,
            estimated_locks: None,
        };
        public.estimated_locks = self
            .cadence
            .forecast(player.locks, now, public.recent_locks(now));
        public
    }

    fn view(&self, judge: &Duel, side: usize, frame: u32) -> Position {
        let mut duel = judge.clone();
        duel.players.swap(0, side);
        duel.players[1] = Default::default();
        Position {
            duel,
            field: self.field,
            frame,
            hold: self.hold,
            last_clear: self.cleared,
            revealed: self.revealed,
        }
    }
}

/// Identical bag order, independent cursors and separate random hole streams.
/// Time is measured in input frames, not the host's search latency.
/// A configured deadline is absolute. For a new budget each turn use
/// `conduct` and set the deadline on each call to `Position::decide`.
pub fn play(seed: u32, limit: u32, configs: [Search; 2]) -> Result<Match, String> {
    let [mut first, mut second] = configs.map(|c| c.split(Selection::Base, true).0);
    play_with(seed, limit, configs, [&mut first, &mut second])
}

/// Two independent controllers, bound to the same event clock and input judge.
pub fn play_with(
    seed: u32,
    limit: u32,
    configs: [Search; 2],
    mut bots: [&mut dyn aotaka_engine::Bot<super::bot::Tetrio>; 2],
) -> Result<Match, String> {
    for bot in &mut bots {
        bot.reset();
    }
    conduct(seed, limit, configs, |obs| {
        Ok(bots[obs.side].decide(obs, configs[obs.side].budget())?.plan)
    })
}

/// The same clock accepts live decisions or recorded commands. The provider
/// is called at spawn, including a final move still in flight at the cutoff.
pub fn conduct(
    seed: u32,
    limit: u32,
    configs: [Search; 2],
    choose: impl FnMut(Observation<'_>) -> Result<Option<Input>, String>,
) -> Result<Match, String> {
    simulate(seed, limit, configs, None, choose)
}

/// For a counterfactual, retain both players' observed prefixes. Reshuffle
/// only the still-hidden suffix of each bag and redraw unrevealed holes.
#[derive(Clone, Copy, Debug)]
pub struct Future {
    pub frame: u32,
    pub seed: u32,
}

pub fn simulate(
    seed: u32,
    limit: u32,
    configs: [Search; 2],
    future: Option<Future>,
    mut choose: impl FnMut(Observation<'_>) -> Result<Option<Input>, String>,
) -> Result<Match, String> {
    simulate_season(crate::Season::S2, seed, limit, configs, future, |o, _| {
        choose(o)
    })
}

pub(crate) fn simulate_season(
    season: crate::Season,
    seed: u32,
    limit: u32,
    configs: [Search; 2],
    mut future: Option<Future>,
    mut choose: impl FnMut(Observation<'_>, Option<(bool, &str)>) -> Result<Option<Input>, String>,
) -> Result<Match, String> {
    if !(1..=108_000).contains(&limit) {
        return Err("frame limit outside 1..108000".into());
    }
    if configs.iter().any(|c| {
        c.depth == 0 || c.width == 0 || c.frame_budget == 0 || !(1..=41).contains(&c.handling.sdf)
    }) {
        return Err("invalid search or handling settings".into());
    }
    let mut queue = bags(seed, limit as usize + 8);
    let mut holes: [Holes; 2] = std::array::from_fn(|i| Holes {
        rng: aotaka_core::supply::Stream(
            u64::from(seed) ^ [0x4A5D_71EA_3526_974B, 0x9D0C_A2B9_D9E3_A543][i],
        ),
        last: None,
    });
    let mut sides = [Side::default(), Side::default()];
    let mut judge = Duel::for_season(season);
    let mut game = Match {
        events: vec![],
        frame: 0,
        stopped: [None; 2],
    };
    loop {
        // Check both spawns before deciding either move, even on the
        // same frame as an overflow by the other player.
        for (i, side) in sides.iter().enumerate() {
            if game.stopped[i].is_none()
                && side.moving.is_none()
                && Flight::new(
                    side.field,
                    queue[side.cursor],
                    configs[i].handling,
                    game.frame,
                    side.cleared,
                )
                .is_none()
            {
                game.stopped[i] = Some(Stop::BlockOut);
            }
        }
        if game.stopped.iter().any(Option::is_some) {
            break;
        }
        if let Some(f) = future
            && game.frame >= f.frame
        {
            if game.frame != f.frame || f.frame >= limit {
                return Err("future must start on a decision frame".into());
            }
            let visible = sides[0].cursor.max(sides[1].cursor) + 6;
            let mut rng = aotaka_core::supply::Stream(u64::from(f.seed));
            for (n, bag) in queue.chunks_mut(7).enumerate().skip(visible / 7) {
                let hidden = &mut bag[visible.saturating_sub(n * 7)..];
                for i in (1..hidden.len()).rev() {
                    hidden.swap(i, rng.below(i as u64 + 1));
                }
            }
            for (h, salt) in holes
                .iter_mut()
                .zip([0x6930_AE2C_7346_7B38, 0x3B11_6004_DFD1_F39B])
            {
                // A partially risen packet keeps its already observed hole.
                h.rng = aotaka_core::supply::Stream(u64::from(f.seed) ^ salt);
            }
            future = None;
        }
        let public = [0, 1].map(|i| sides[i].public(&judge, i, game.frame));
        for (i, side) in sides.iter_mut().enumerate() {
            if side.moving.is_some() || game.frame == limit {
                continue;
            }
            let visible = &queue[side.cursor..side.cursor + 6];
            let view = side.view(&judge, i, game.frame);
            let Some(input) = choose(
                Observation {
                    side: i,
                    position: &view,
                    visible,
                    opponent: public[1 - i],
                },
                // Only the previous input is exposed for confirmation. The
                // lock outcome can include details hidden by the seat policy.
                side.last_event.map(|n| {
                    let t = &game.events[n].turn;
                    (t.hold, t.landing.path.as_str())
                }),
            )?
            else {
                game.stopped[i] = Some(Stop::NoPlan);
                continue;
            };
            side.moving = Some(
                view.schedule(visible, input.hold, &input.path, configs[i])
                    .ok_or_else(|| format!("invalid P{} input at frame {}", i + 1, game.frame))?,
            );
        }
        if game.stopped.iter().any(Option::is_some) {
            break;
        }
        let next = sides
            .iter()
            .filter_map(|s| s.moving.as_ref().map(|t| t.frame))
            .min();
        let Some(frame) = next.filter(|&f| f <= limit) else {
            game.frame = limit;
            game.stopped = [Some(Stop::Limit); 2];
            break;
        };
        game.frame = frame;
        let locks = sides.each_ref().map(|s| {
            s.moving
                .as_ref()
                .filter(|t| t.frame == frame)
                .map(|t| t.landing.lock)
        });
        let outcomes = judge
            .step(frame, locks)
            .map_err(|e| format!("invalid lock at {frame}: {e:?}"))?;
        for (i, out) in outcomes.into_iter().enumerate() {
            let Some(out) = out else {
                continue;
            };
            let side = &mut sides[i];
            if out.raw.iter().sum::<u64>() + out.extra_cancelled
                != out.cancelled + out.crossed + out.sent.iter().sum::<u64>()
            {
                return Err(format!("P{} attack mismatch at frame {frame}", i + 1));
            }
            let mut turn = side.moving.take().unwrap();
            side.cadence
                .observe(judge.players[i].locks, side.last_frame, frame);
            side.last_interval = frame - side.last_frame;
            side.last_frame = frame;
            if turn.hold {
                side.hold = Some(queue[side.cursor]);
            }
            side.cursor += turn.consumed;
            side.cleared = turn.landing.lock.lines > 0;
            side.field = turn.landing.after;
            if rise(&mut side.field, &out.risen, |p| holes[i].for_packet(p)).is_none() {
                game.stopped[i] = Some(Stop::Overflow);
            }
            if !out.risen.is_empty() {
                side.revealed = RevealedHole::after_rise(
                    side.field,
                    out.risen.last(),
                    judge.players[i].queue.front(),
                );
            }
            turn.outcome = out;
            side.last_event = Some(game.events.len());
            game.events.push(Event {
                side: i,
                turn,
                field: side.field,
            });
        }
    }
    if future.is_some() {
        return Err("future decision was not reached".into());
    }
    Ok(game)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overflow_still_records_all_rising_rows() {
        let mut field = Field::default();
        field.board.0[9] = (1 << 39) | 1;
        field.garbage = 1;
        let packet = Packet {
            frame: 10,
            index: 0,
            lines: 1,
        };
        let result = rise(
            &mut field,
            &[
                packet,
                Packet {
                    index: 1,
                    lines: 2,
                    ..packet
                },
            ],
            |p| 1 + usize::from(p.index),
        );
        assert!(result.is_none());
        assert_eq!(field.board.0, [7, 3, 4, 7, 7, 7, 7, 7, 7, 15]);
        assert_eq!(field.garbage, 15);
    }
    #[test]
    fn split_packet_reuses_one_draw() {
        let mut holes = Holes {
            rng: aotaka_core::supply::Stream(17),
            last: None,
        };
        let p = Packet {
            frame: 39,
            index: 0,
            lines: 8,
        };
        let first = holes.for_packet(&p);
        let state = holes.rng.0;
        assert_eq!(holes.for_packet(&Packet { lines: 2, ..p }), first);
        assert_eq!(holes.rng.0, state);
        holes.for_packet(&Packet { index: 1, ..p });
        assert_ne!(holes.rng.0, state);
    }
}
