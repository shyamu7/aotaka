//! Only an explicit validated branch can switch from recorded input to planning.
use super::*;

pub(super) fn decode(code: &str) -> Result<Option<Input>, String> {
    if code == "-" {
        Ok(None)
    } else {
        Input::decode(code.to_owned()).map(Some)
    }
}

pub(super) fn playback_actions(line: &str) -> Result<[Option<Input>; 2], String> {
    let mut items = line.split_whitespace().skip(1);
    Ok([
        decode(items.next().ok_or("缺少 P1 动作")?)?,
        decode(items.next().ok_or("缺少 P2 动作")?)?,
    ])
}

impl<'a> Match<'a> {
    /// A recorded source has no bot or search budget. Every step checks the
    /// full recorded event against the state rebuilt by the same referee.
    pub fn replay(log: &'a str, at_ms: Option<u32>) -> Result<Self, String> {
        let mut lines = log.lines();
        let header = lines.next().ok_or("空回放")?;
        let (seed, clock) = Clock::parse(header)?;
        let input = Playback {
            lines,
            change: None,
        };
        Self::build(seed, clock, Source::Recorded, Some(input), at_ms)
    }
}

pub fn verify(log: &str, at_ms: Option<u32>) -> Result<Report, String> {
    Match::replay(log, at_ms)?.finish()
}

pub(super) struct Playback<'a> {
    pub(super) lines: std::str::Lines<'a>,
    // Only the explicit offline intervention command may resume the bots.
    // A normal replay must consume and validate its entire input.
    pub(super) change: Option<(u32, &'a str)>,
}

/// Change a single P1 action in a verified local recording. A simultaneous
/// P2 move is already committed. Both players re-plan every later lock with
/// the original strategies, using exactly the original supply and hole streams.
pub fn change_one(
    log: &str,
    styles: [Style; 2],
    turn: u32,
    action: &str,
) -> Result<Report, String> {
    verify(log, None)?;
    if log.contains(" forfeit ") || turn == 0 {
        return Err("需要无弃权的本地对局，手数从 1 开始".into());
    }
    let mut lines = log.lines();
    let (seed, clock) = Clock::parse(lines.next().unwrap())?;
    clock.check_styles(styles)?;
    let old = lines
        .clone()
        .take_while(|l| !l.starts_with("end "))
        .filter_map(|l| l.split_whitespace().nth(1).filter(|a| *a != "-"))
        .nth((turn - 1) as usize)
        .ok_or("指定落块超出对局")?;
    if action == old || !action.starts_with(['P', 'S']) || action.split_whitespace().count() != 1 {
        return Err("需要不同的合法 P1 动作".into());
    }
    let resume = |first: &str| {
        let mut timing = clock;
        if first.contains('F') {
            timing.half_turns |= 1;
        }
        let mut plans = styles.map(|s| Planner::new(s, Default::default()));
        let mut events = log.lines();
        events.next(); // already validated header
        let input = Playback {
            lines: events,
            change: Some((turn, first)),
        };
        Match::build(seed, timing, Source::Lab(&mut plans), Some(input), None)?.finish()
    };
    // Reject controls that cannot be reproduced from the decision onward.
    if !resume(old)?.log.lines().eq(log.lines()) {
        return Err("原策略无法重建换招后的对照分支".into());
    }
    let changed = resume(action)?;
    verify(&changed.log, None)?;
    Ok(changed)
}
