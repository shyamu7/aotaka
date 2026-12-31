//! Optional sampled-button constraints. No hardware or operating-system I/O.
use serde::{Deserialize, Serialize};

/// Frame counts are in game updates, including the first press in DAS.
/// None for DAS follows the current mode, style, speed section.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Controls {
    pub das: Option<u8>,
    pub arr: u8,
    /// Reserve the start of each entry delay for release and computation.
    pub lead: u8,
}

impl Default for Controls {
    fn default() -> Self {
        Self {
            das: None,
            arr: 1,
            lead: 1,
        }
    }
}

impl Controls {
    /// First absolute frame requiring a press, release or binding change.
    /// Samples start at any positive frame and must cover consecutive updates.
    /// Validate the entire schedule, even after the first change. The caller
    /// checks the first frame against its observation clock.
    pub fn first_change_frame(
        held: &[Button],
        future: &[ButtonFrame],
    ) -> Result<Option<u32>, String> {
        let initial = button_mask(held)?;
        let mut first = None;
        let mut previous = None;
        for sample in future {
            if sample.frame == 0 || previous.is_some_and(|frame| sample.frame - 1 != frame) {
                return Err(format!("invalid button timeline at frame {}", sample.frame));
            }
            previous = Some(sample.frame);
            if button_mask(&sample.down)? != initial && first.is_none() {
                first = Some(sample.frame);
            }
        }
        Ok(first)
    }

    /// After reserving transfer frames, delivery must precede the first
    /// change. An unchanged schedule remains valid through its last sample.
    pub fn can_deliver(
        held: &[Button],
        future: &[ButtonFrame],
        now: u32,
        reserve: u32,
    ) -> Result<bool, String> {
        let first = Self::first_change_frame(held, future)?;
        let Some(arrival) = now.checked_add(reserve) else {
            return Ok(false);
        };
        Ok(match first {
            Some(change) => arrival < change,
            None => future.last().is_some_and(|last| arrival <= last.frame),
        })
    }

    pub fn validate(self) -> Result<(), String> {
        if [self.das.unwrap_or(1), self.arr, self.lead]
            .iter()
            .any(|n| !(1..=32).contains(n))
        {
            return Err("DAS, ARR and lead must be 1..32 game frames".into());
        }
        Ok(())
    }
}

use super::{Drop, Entry, Input, Physics};

impl Entry {
    pub(super) fn held(self) -> Input {
        Input {
            x: self.x,
            turn: self.irs,
            drop: Drop::None,
        }
    }
}

impl Physics {
    // At a zero-ARE transition the last lock keys are still down. Mixed
    // rotations cannot be represented by decode's signed turn count.
    pub(super) fn accepts_first(self, held: &[Button], first: Input) -> bool {
        use Button::*;
        let rotations = held
            .iter()
            .filter(|b| matches!(b, Cw1 | Cw2 | Ccw1 | Ccw2))
            .count();
        rotations <= usize::from(self.rotation_keys()) && self.accepts(decode(held), first)
    }

    pub(super) fn entry_window(self) -> u8 {
        self.entry
            .saturating_sub(self.controls.map_or(0, |c| c.lead))
    }

    /// Conservative roots reserve a spare sample for horizontal DAS.
    /// A measured delay instead needs one remaining sample for the chord.
    /// Pure neutral has no edge to delay. Spawn still checks IRS eligibility.
    pub(super) fn entry_candidate(self, x: i8, irs: i8, partial_late: Option<u8>) -> Option<Entry> {
        if x == 0 && irs == 0 {
            return Some(Entry::default());
        }
        if let Some(late) = partial_late {
            return (late < self.entry_window()).then_some(Entry { x, irs, late });
        }
        if x != 0 && self.controls.is_some() && self.entry_window() < self.speed.das.max(3) {
            return None;
        }
        Some(Entry { x, irs, late: 0 })
    }

    pub(super) fn can_buffer(self) -> bool {
        self.controls.is_none() || self.entry_window() >= 2
    }

    pub(super) fn rotation_keys(self) -> u8 {
        1
    }

    /// An edge can use only buttons that were up on the previous update.
    /// A repeated quarter turn may alternate between two bindings.
    #[inline]
    pub(super) fn accepts(self, prev: Input, input: Input) -> bool {
        if self.controls.is_none() {
            return true;
        }
        if prev.x * input.x < 0 {
            return false;
        }
        if input.turn != 0 {
            let mut needed = input.turn.unsigned_abs();
            if prev.turn.signum() == input.turn.signum() {
                needed += prev.turn.unsigned_abs();
            }
            if needed > self.rotation_keys() {
                return false;
            }
        }
        match input.drop {
            Drop::None => true,
            Drop::Down => !matches!(prev.drop, Drop::Up),
            Drop::Up => prev.drop == Drop::None,
        }
    }
}

/// Full sampled levels, not OS key-repeat events. Map these to the
/// configured controller actions; Up is a drop, not the keyboard up arrow.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Button {
    Left,
    Right,
    Cw1,
    Cw2,
    Ccw1,
    Ccw2,
    Hold,
    Up,
    Down,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ButtonFrame {
    pub frame: u32,
    pub down: Vec<Button>,
}

fn button_mask(down: &[Button]) -> Result<u16, String> {
    let mut mask = 0;
    for &button in down {
        let bit = 1u16 << button as u8;
        if mask & bit != 0 {
            return Err(format!("duplicate button {button:?}"));
        }
        mask |= bit;
    }
    if (down.contains(&Button::Left) && down.contains(&Button::Right))
        || (down.contains(&Button::Up) && down.contains(&Button::Down))
    {
        return Err("opposing directions in button sample".into());
    }
    Ok(mask)
}

impl ButtonFrame {
    pub fn matches(&self, other: &Self) -> bool {
        self.frame == other.frame
            && self.down.len() == other.down.len()
            && self
                .down
                .iter()
                .enumerate()
                .all(|(i, key)| !self.down[..i].contains(key) && other.down.contains(key))
    }
}

fn levels(input: Input, hold: bool, prev: &[Button]) -> Vec<Button> {
    use Button::*;
    let mut down = Vec::new();
    match input.x {
        -1 => down.push(Left),
        1 => down.push(Right),
        _ => {}
    }
    let [first, second] = if input.turn > 0 {
        [Cw1, Cw2]
    } else {
        [Ccw1, Ccw2]
    };
    match input.turn.unsigned_abs() {
        1 => down.push(if prev.contains(&first) { second } else { first }),
        2 => down.extend([first, second]),
        _ => {}
    }
    if hold {
        down.push(Hold);
    }
    match input.drop {
        Drop::Up => down.push(Up),
        Drop::Down => down.push(Down),
        Drop::None => {}
    }
    down
}

impl super::Position {
    pub fn clock(&self) -> u32 {
        self.frames + self.roll
    }

    /// The last entry sample is the spawn frame, BEFORE active input 1.
    /// An expired proposal must never be scheduled, even in part.
    pub fn button_schedule(
        &self,
        visible: &[super::Block],
        action: &super::Action,
    ) -> Result<Vec<ButtonFrame>, String> {
        let controls = self.controls.ok_or("button schedule requires controls")?;
        if self.play(visible, action)?.1.expired {
            return Ok(Vec::new());
        }
        let mut frames = Vec::with_capacity(self.entry as usize + action.path.inputs.len());
        let mut frame = self.clock();
        for i in 1..=self.entry {
            frame += 1;
            let down = if i <= controls.lead.saturating_add(action.path.entry.late) {
                Vec::new()
            } else {
                levels(action.path.entry.held(), action.hold, &[])
            };
            frames.push(ButtonFrame { frame, down });
        }
        for &input in &action.path.inputs {
            frame += 1;
            let prev = frames.last().map_or(&[][..], |f| f.down.as_slice());
            let down = levels(input, false, prev);
            frames.push(ButtonFrame { frame, down });
        }
        Ok(frames)
    }
}

use super::{Action, Block, Config, Frame, Motion, Path, Position, Suggestion};

fn decode(down: &[Button]) -> Input {
    use Button::*;
    let has = |key| down.contains(&key);
    let x = i8::from(has(Right)) - i8::from(has(Left));
    let turn = i8::from(has(Cw1)) + i8::from(has(Cw2)) - i8::from(has(Ccw1)) - i8::from(has(Ccw2));
    let drop = if has(Up) {
        Drop::Up
    } else if has(Down) {
        Drop::Down
    } else {
        Drop::None
    };
    Input { x, turn, drop }
}

impl Position {
    /// Accept only an unbroken history representable by this scheduler.
    /// Unknown samples, duplicate buttons and noncanonical bindings require
    /// a fresh observation. Never infer an edge from a repeated key level.
    fn decode_history(&self, history: &[ButtonFrame]) -> Option<Action> {
        let controls = self.controls?;
        let entry = self.entry as usize;
        let active = history.len().checked_sub(entry)?;
        if active > 4096 {
            return None;
        }
        let mut path = Path::default();
        let mut hold = false;
        if entry > controls.lead as usize {
            let down = &history[entry - 1].down;
            let last = decode(down);
            // A later chord leaves fewer charged samples. Only a continuous
            // neutral prefix followed by one stable chord is representable.
            let start = history[..entry].iter().position(|s| !s.down.is_empty());
            path.entry = Entry {
                x: last.x,
                irs: last.turn,
                late: start.unwrap_or(0).saturating_sub(controls.lead as usize) as u8,
            };
            hold = down.contains(&Button::Hold);
        }
        let mut previous = &[][..];
        for (i, sample) in history.iter().enumerate() {
            let down = if i < controls.lead as usize + path.entry.late as usize && i < entry {
                Vec::new()
            } else if i < entry {
                levels(path.entry.held(), hold, &[])
            } else {
                let key = decode(&sample.down);
                path.inputs.push(key);
                levels(key, false, previous)
            };
            let expected = ButtonFrame {
                frame: self.clock() + i as u32 + 1,
                down,
            };
            if !expected.matches(sample) {
                return None;
            }
            previous = &sample.down;
        }
        Some(Action { hold, path })
    }
}

#[derive(Debug)]
pub enum Recovery {
    Mismatch,
    Locked,
    Expired,
    NoRoute,
    Replanned(Suggestion, ButtonFrame),
}

/// Recreate the in-flight state from samples since the last lock. The root
/// may not change hold, IRS, previous inputs or the time already consumed.
pub fn recover(
    state: &Position,
    visible: &[Block],
    cfg: Config,
    history: &[ButtonFrame],
    mut observed: Frame,
) -> Result<Recovery, String> {
    state.check_visible(visible)?;
    cfg.validate()?;
    if state.controls.is_none() {
        return Err("recover requires --controls".into());
    }
    if state.phase.terminal()
        || state.deadline().is_some_and(|limit| {
            state.roll + state.entry as u32 >= limit
                || history.len() as u64 + u64::from(state.roll) > u64::from(limit)
        })
    {
        return Ok(Recovery::Expired);
    }
    let Some(prefix) = state.decode_history(history) else {
        return Ok(Recovery::Mismatch);
    };
    let Some(c) = state.choose(visible, prefix.hold) else {
        return Ok(Recovery::Mismatch);
    };
    let motion = Motion::new(&state.board, c.block, state.physics());
    let Ok((from, mut pose)) = motion.prefix(&prefix.path) else {
        return Ok(Recovery::Mismatch);
    };
    pose.frame += state.clock() + state.entry as u32;
    observed.cells.sort_unstable();
    if pose != observed {
        return Ok(Recovery::Mismatch);
    }
    let Some(from) = from else {
        return Ok(Recovery::Locked);
    };
    if state
        .deadline()
        .is_some_and(|limit| state.roll + history.len() as u32 >= limit)
    {
        return Ok(Recovery::Expired);
    }
    let Some(plan) = super::search::search(state, visible, cfg, Some((&prefix, from)))? else {
        return Ok(Recovery::NoRoute);
    };
    let frames = state.button_schedule(visible, &plan.action)?;
    if frames.is_empty() {
        return Ok(Recovery::Expired);
    }
    if frames.len() <= history.len() || !frames.iter().zip(history).all(|(a, b)| a.matches(b)) {
        return Err("recovery changed executed samples".into());
    }
    Ok(Recovery::Replanned(plan, frames[history.len()].clone()))
}

#[cfg(test)]
mod tests {
    use super::Button::*;
    use super::{Button, ButtonFrame, Controls};
    #[test]
    fn lock_keys_constrain_the_next_active_edge() {
        use crate::{Mode, Position, Style};
        let mut state = Position::new(Mode::Shirase, Style::Srs, 1300);
        state.controls = Some(Controls::default());
        let p = state.physics();
        for (prev, next) in [
            (Cw1, Cw1),
            (Ccw1, Ccw1),
            (Right, Left),
            (Left, Right),
            (Up, Up),
            (Up, Down),
            (Down, Up),
        ] {
            assert!(!p.accepts_first(&[prev], super::decode(&[next])));
            assert!(p.accepts_first(&[], super::decode(&[next])));
        }
        assert!(!p.accepts_first(&[Cw1, Ccw1], super::decode(&[Cw1])));
        assert!(p.accepts_first(&[Down], super::decode(&[Down])));
        assert!(p.accepts_first(&[Cw1], super::decode(&[Ccw1])));
    }

    fn sample(frame: u32, down: &[Button]) -> ButtonFrame {
        ButtonFrame {
            frame,
            down: down.to_vec(),
        }
    }

    #[test]
    fn delivery_must_precede_release_or_binding_swap() {
        for (held, next) in [(Left, vec![]), (Ccw1, vec![Ccw2]), (Cw1, vec![Cw2])] {
            let plan = [sample(8, &[held]), sample(9, &next), sample(10, &next)];
            assert_eq!(Controls::can_deliver(&[held], &plan, 7, 1), Ok(true));
            assert_eq!(Controls::can_deliver(&[held], &plan, 7, 2), Ok(false));
            assert_eq!(Controls::can_deliver(&[held], &plan, 10, 0), Ok(false));
        }
    }

    #[test]
    fn unchanged_delivery_includes_only_through_the_last_sample() {
        let held = [Left, Hold];
        let plan = [sample(8, &[Hold, Left]), sample(9, &held)];
        assert_eq!(Controls::can_deliver(&held, &plan, 7, 2), Ok(true));
        assert_eq!(Controls::can_deliver(&held, &plan, 7, 3), Ok(false));
        assert_eq!(Controls::can_deliver(&held, &plan, 10, 0), Ok(false));
        assert_eq!(Controls::can_deliver(&held, &[], 0, 0), Ok(false));
    }

    #[test]
    fn delivery_rejects_overflow_even_at_the_last_possible_frame() {
        let plan = [sample(u32::MAX, &[])];
        assert_eq!(Controls::can_deliver(&[], &plan, u32::MAX, 0), Ok(true));
        assert_eq!(Controls::can_deliver(&[], &plan, u32::MAX, 1), Ok(false));
        assert_eq!(
            Controls::can_deliver(&[Left], &plan, u32::MAX, 1),
            Ok(false)
        );
    }

    #[test]
    fn delivery_validates_even_when_already_late() {
        assert!(Controls::can_deliver(&[Left, Left], &[], 0, 0).is_err());
        for tail in [sample(3, &[Hold, Hold]), sample(4, &[])] {
            let plan = [sample(2, &[Left]), tail];
            assert!(Controls::can_deliver(&[], &plan, 0, 1).is_err());
            assert!(Controls::can_deliver(&[], &plan, u32::MAX, 1).is_err());
        }
    }

    #[test]
    fn first_change_includes_release_and_binding_swap() {
        let plan = [sample(2, &[Left]), sample(3, &[Left]), sample(4, &[])];
        assert_eq!(Controls::first_change_frame(&[Left], &plan), Ok(Some(4)));
        assert_eq!(Controls::first_change_frame(&[], &plan), Ok(Some(2)));
        assert_eq!(
            Controls::first_change_frame(&[Cw1], &[sample(91, &[Cw2])]),
            Ok(Some(91))
        );
    }

    #[test]
    fn unchanged_sets_have_no_deadline() {
        let plan = [sample(u32::MAX, &[Hold, Left])];
        assert_eq!(Controls::first_change_frame(&[Left, Hold], &plan), Ok(None));
        assert_eq!(Controls::first_change_frame(&[Left], &[]), Ok(None));
    }

    #[test]
    fn rejects_dirty_samples_even_after_a_change() {
        assert!(Controls::first_change_frame(&[Left, Left], &[]).is_err());
        for invalid in [vec![Hold, Hold], vec![Left, Right], vec![Up, Down]] {
            let plan = [sample(1, &[Left]), sample(2, &invalid)];
            assert!(Controls::first_change_frame(&[], &plan).is_err());
        }
    }

    #[test]
    fn rejects_missing_repeated_reversed_or_wrapped_frames() {
        for (a, b) in [(1, 3), (2, 2), (2, 1), (u32::MAX, 0), (0, 1)] {
            let plan = [sample(a, &[Left]), sample(b, &[])];
            assert!(Controls::first_change_frame(&[], &plan).is_err());
        }
    }
}
