//! Optional sampled-button constraints. No hardware or operating-system I/O.
use serde::{Deserialize, Serialize};

/// Frame counts are in game updates, including the first press in DAS.
/// None for DAS follows the current mode, style, speed section and Legacy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Controls {
    pub das: Option<u8>,
    pub arr: u8,
    /// Reserve the start of each entry delay for release and computation.
    pub lead: u8,
    /// Only one binding per direction. Ti always uses this conservative subset.
    pub single: bool,
}

impl Default for Controls {
    fn default() -> Self {
        Self {
            das: None,
            arr: 1,
            lead: 1,
            single: false,
        }
    }
}

impl Controls {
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
    pub(super) fn entry_window(self) -> u8 {
        self.entry
            .saturating_sub(self.controls.map_or(0, |c| c.lead))
    }

    pub(super) fn can_buffer(self) -> bool {
        self.controls.is_none() || self.entry_window() >= 2
    }

    pub(super) fn rotation_keys(self) -> u8 {
        if self.mode.ti() || self.controls.is_some_and(|c| c.single) {
            1
        } else {
            2
        }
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
            Drop::Down | Drop::ExtraDown => !matches!(prev.drop, Drop::Up | Drop::ExtraUp),
            Drop::Up | Drop::ExtraUp => prev.drop == Drop::None,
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
    Extra,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ButtonFrame {
    pub frame: u32,
    pub down: Vec<Button>,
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
        Drop::ExtraUp => down.extend([Up, Extra]),
        Drop::ExtraDown => down.extend([Down, Extra]),
        Drop::None => {}
    }
    down
}

impl super::Position {
    pub fn clock(&self) -> u32 {
        self.frames + if self.mode.ti() { self.roll } else { 0 }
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
    let drop = match (has(Up), has(Down), has(Extra)) {
        (true, _, false) => Drop::Up,
        (true, _, true) => Drop::ExtraUp,
        (false, true, false) => Drop::Down,
        (false, true, true) => Drop::ExtraDown,
        _ => Drop::None,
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
        Some(Action {
            hold,
            pre_hold_irs: None,
            path,
        })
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
