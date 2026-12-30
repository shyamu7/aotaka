//! Local S2 projections. Actual two-player settlement stays with the match judge.
use super::{
    Field, Landing, Outcome, Packet, Piece, Position, RevealedHole, Search, Turn, projection,
};
use crate::movement::physics::MoveLimits;
use aotaka_core::supply::Bag;
use aotaka_engine::preview;

#[derive(Clone, Copy)]
pub(super) struct Draw {
    pub(super) piece: Piece,
    hold: bool,
    stored: Option<Piece>,
    pub(super) consumed: usize,
    start: u32,
}

// The same packet keeps its estimated hole if split across multiple rises.
// Overflow ends the game. Still shift every column of every packet so the
// final 40-row snapshot and the judge's risen count describe the same event.
pub(crate) fn rise(
    field: &mut Field,
    packets: &[Packet],
    mut hole_for: impl FnMut(&Packet) -> usize,
) -> Option<()> {
    const MASK: u64 = (1 << 40) - 1;
    let mut overflow = false;
    for packet in packets {
        let hole = hole_for(packet);
        // S1 may raise an entire meter at once. Keep a complete 40-row
        // snapshot even when the shift itself overflows the field.
        overflow |= packet.lines > 40;
        let n = packet.lines.min(40) as u32;
        if hole >= 10 {
            return None;
        }
        let fill = (1u64 << n) - 1;
        for (x, col) in field.board.0.iter_mut().enumerate() {
            overflow |= *col >> (40 - n) != 0;
            *col = ((*col << n) & MASK) | if x == hole { 0 } else { fill };
        }
        field.garbage = ((field.garbage << n) & MASK) | fill;
    }
    (!overflow).then_some(())
}

impl Position {
    pub fn locks(&self) -> u64 {
        self.duel.players[0].locks
    }

    /// The first use of Hold advances the draw cursor once more than the
    /// lock count. Six visible pieces cover every revealed member of the
    /// final partial bag. Nothing here depends on the order of hidden draws.
    pub(crate) fn bag_after_preview(&self, q: &[Piece]) -> Bag {
        use Piece::*;
        let Some(visible) = q.get(..6) else {
            return Bag::default();
        };
        let seen = (self.locks() as usize % 7 + usize::from(self.hold.is_some()) + 6) % 7;
        let mut bag = Bag::remaining(&[I, O, T, S, Z, J, L]);
        for &piece in &visible[6 - seen..] {
            bag.reveal(piece);
        }
        bag
    }

    pub fn incoming(&self) -> impl Iterator<Item = &Packet> {
        self.duel.players[0].queue.iter()
    }

    pub fn b2b(&self) -> Option<u32> {
        self.duel.players[0].b2b
    }

    pub(crate) fn moves(&self, piece: Piece, hold: bool, cfg: Search) -> Vec<Landing> {
        self.moves_until(piece, hold, cfg, None)
    }

    fn moves_until(
        &self,
        piece: Piece,
        hold: bool,
        cfg: Search,
        cancelled: Option<&dyn Fn() -> bool>,
    ) -> Vec<Landing> {
        let Some(start) = self.frame.checked_add(u32::from(hold)) else {
            return vec![];
        };
        self.field.paced_moves(
            piece,
            cfg.handling,
            start,
            self.last_clear,
            MoveLimits {
                actions: cfg.frame_budget,
                reset_wait: cfg.reset_wait,
                period: cfg
                    .pace
                    .interval_at(self.locks(), self.frame)
                    .saturating_sub(u32::from(hold)),
                deadline: cfg.deadline,
                cancelled,
            },
        )
    }

    pub(super) fn draw(&self, q: &[Piece], hold: bool) -> Option<Draw> {
        let preview::Draw {
            piece,
            stored,
            consumed,
        } = preview::draw(q, self.hold, hold)?;
        Some(Draw {
            piece,
            stored,
            consumed,
            hold,
            start: self.frame.checked_add(u32::from(hold))?,
        })
    }

    pub(super) fn resolve(
        &self,
        draw: Draw,
        mut landing: Landing,
        cfg: Search,
    ) -> Option<(Position, Turn)> {
        landing.lock = self.duel.season.normalize(landing.lock);
        let frame = draw.start.checked_add(landing.frames)?;
        let mut duel = self.duel.clone();
        let outcome = duel.step(frame, [Some(landing.lock), None]).ok()?[0].take()?;
        let field = projection::project(landing.after, &outcome.risen, cfg, self.revealed)?;
        let revealed = if outcome.risen.is_empty() {
            self.revealed
        } else {
            RevealedHole::after_rise(field, outcome.risen.last(), duel.players[0].queue.front())
        };
        let after = Self {
            frame,
            duel,
            field,
            hold: draw.stored,
            last_clear: landing.lock.lines > 0,
            revealed,
        };
        let turn = Turn {
            frame,
            landing,
            outcome,
            piece: draw.piece,
            hold: draw.hold,
            consumed: draw.consumed,
        };
        Some((after, turn))
    }

    /// Advance transactionally, with a one-frame Hold before the input string.
    pub fn play_path(&mut self, q: &[Piece], hold: bool, path: &str, cfg: Search) -> Option<Turn> {
        let (draw, landing) = self.replay_input(q, hold, path, cfg)?;
        let (next, turn) = self.resolve(draw, landing, cfg)?;
        *self = next;
        Some(turn)
    }

    fn replay_input(
        &self,
        q: &[Piece],
        hold: bool,
        path: &str,
        cfg: Search,
    ) -> Option<(Draw, Landing)> {
        let interval = cfg
            .pace
            .interval_at(self.locks(), self.frame)
            .saturating_sub(u32::from(hold)) as usize;
        if path.len() > usize::from(cfg.frame_budget) + interval
            || path.bytes().filter(|&k| k != b'.').count() > usize::from(cfg.frame_budget)
            || (path.ends_with('H') && path.len() < interval)
            || !self.valid_start(q, cfg)
        {
            return None;
        }
        let draw = self.draw(q, hold)?;
        let landing =
            self.field
                .replay_timed(draw.piece, path, cfg.handling, draw.start, self.last_clear)?;
        Some((draw, landing))
    }

    /// The match judge, never the hypothetical hole model, resolves this lock.
    pub(crate) fn schedule(
        &self,
        q: &[Piece],
        hold: bool,
        path: &str,
        cfg: Search,
    ) -> Option<Turn> {
        let (draw, mut landing) = self.replay_input(q, hold, path, cfg)?;
        landing.lock = self.duel.season.normalize(landing.lock);
        Some(Turn {
            piece: draw.piece,
            hold,
            consumed: draw.consumed,
            frame: draw.start.checked_add(landing.frames)?,
            landing,
            outcome: Outcome::default(),
        })
    }

    pub(super) fn valid_start(&self, q: &[Piece], cfg: Search) -> bool {
        self.duel.last_frame.is_none_or(|t| t <= self.frame)
            && q.first()
                .is_some_and(|&piece| self.field.can_spawn(piece, cfg.handling, self.last_clear))
    }

    fn playable_successor(
        &self,
        draw: Draw,
        landing: Landing,
        cfg: Search,
        remaining: &[Piece],
    ) -> Option<(Position, Turn)> {
        let (next, turn) = self.resolve(draw, landing, cfg)?;
        let queue = &remaining[draw.consumed..];
        (queue.is_empty() || next.valid_start(queue, cfg)).then_some((next, turn))
    }

    /// Enumerate legal, timed successors before any scoring or tactical bias.
    pub(super) fn successors(
        &self,
        remaining: &[Piece],
        cfg: Search,
        emit: impl FnMut(Position, Turn),
    ) {
        self.successors_until(remaining, cfg, None, emit);
    }

    pub(super) fn successors_until(
        &self,
        remaining: &[Piece],
        cfg: Search,
        cancelled: Option<&dyn Fn() -> bool>,
        mut emit: impl FnMut(Position, Turn),
    ) {
        let stopped = || cancelled.is_some_and(|stop| stop());
        if !self.valid_start(remaining, cfg) {
            return;
        }
        for hold in [false, true] {
            if stopped() || cfg.expired() {
                break;
            }
            let Some(draw) = self.draw(remaining, hold) else {
                continue;
            };
            if hold && self.hold == Some(remaining[0]) {
                continue;
            }
            let moves = self.moves_until(draw.piece, hold, cfg, cancelled);
            for (i, m) in moves.into_iter().enumerate() {
                if stopped() || (i.is_multiple_of(8) && cfg.expired()) {
                    return;
                }
                if let Some((pos, turn)) = self.playable_successor(draw, m, cfg, remaining) {
                    emit(pos, turn);
                }
            }
        }
    }
}
