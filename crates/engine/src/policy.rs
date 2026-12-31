//! Resolved decision settings. File access, overrides and host permissions live outside
//! the engine. A policy never changes lock settlement or grants additional visibility.
use aotaka_core::Board;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Rules {
    Jstris,
    TetrioS1,
    TetrioS2,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Visibility {
    Own,
    Meter,
    Both,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Off,
    Auto,
    Prefer,
    Force,
}

impl Mode {
    pub const fn enabled(self) -> bool {
        !matches!(self, Self::Off)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tactic {
    Pc,
    Opening,
    FourWide,
    Tspin,
    Combo,
    Dig,
}

impl Tactic {
    pub const ALL: [Self; 6] = [
        Self::Pc,
        Self::Opening,
        Self::FourWide,
        Self::Tspin,
        Self::Combo,
        Self::Dig,
    ];
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pc => "pc",
            Self::Opening => "opening",
            Self::FourWide => "four_wide",
            Self::Tspin => "tspin",
            Self::Combo => "combo",
            Self::Dig => "dig",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tactics {
    pub pc: Mode,
    pub opening: Mode,
    pub four_wide: Mode,
    pub tspin: Mode,
    pub combo: Mode,
    pub dig: Mode,
}
impl Tactics {
    pub const fn get(self, tag: Tactic) -> Mode {
        match tag {
            Tactic::Pc => self.pc,
            Tactic::Opening => self.opening,
            Tactic::FourWide => self.four_wide,
            Tactic::Tspin => self.tspin,
            Tactic::Combo => self.combo,
            Tactic::Dig => self.dig,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pc {
    pub allow_opening: bool,
    pub allow_midgame: bool,
    pub allow_continuation: bool,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FourWide {
    pub allow_center: bool,
    pub allow_side: bool,
    pub allow_midgame: bool,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Opening {
    pub allowed: Option<Vec<String>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Response {
    Off,
    Timing,
    Cadence,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Opponent {
    pub enabled: bool,
    pub response: Response,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Search {
    pub width: usize,
    pub depth: usize,
    pub budget_us: u64,
    /// Zero preserves the fixed-width schedule and legacy replay headers.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub initial_width: usize,
    /// Main beam parent slots per request, summed across widening passes.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub max_expansions: u64,
}

fn is_zero<T: PartialEq + Default>(n: &T) -> bool {
    *n == T::default()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Holes {
    Frame,
    Sample,
    Median,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Forecast {
    pub holes: Holes,
    pub revealed_first: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    // Local recording request only. Never part of a configuration, replay
    // policy or digest, and never supplied by a match file.
    #[serde(skip)]
    pub training_trace: bool,
    pub base: String,
    pub rules: Rules,
    pub offline: bool,
    pub visibility: Visibility,
    pub tactics: Tactics,
    pub pc: Pc,
    pub opening: Opening,
    pub four_wide: FourWide,
    pub opponent: Opponent,
    pub search: Search,
    #[serde(
        default,
        skip_serializing_if = "crate::exploration::Settings::is_default"
    )]
    pub exploration: crate::exploration::Settings,
    #[serde(default, skip_serializing_if = "crate::scoring::Scoring::is_default")]
    pub scoring: crate::scoring::Scoring,
    #[serde(default, skip_serializing_if = "crate::strategy::Strategy::is_default")]
    pub strategy: crate::strategy::Strategy,
    #[serde(default, skip_serializing_if = "crate::decision::Settings::is_default")]
    pub decision: crate::decision::Settings,
    pub forecast: Forecast,
}
impl Policy {
    pub fn new(rules: Rules) -> Self {
        let (width, depth) = if rules == Rules::Jstris {
            (12, 3)
        } else {
            (6, 2)
        };
        Self {
            training_trace: false,
            base: "native".into(),
            rules,
            offline: false,
            visibility: Visibility::Meter,
            tactics: Tactics {
                pc: Mode::Auto,
                opening: Mode::Auto,
                four_wide: Mode::Off,
                tspin: Mode::Auto,
                combo: Mode::Auto,
                dig: Mode::Auto,
            },
            pc: Pc {
                allow_opening: true,
                allow_midgame: true,
                allow_continuation: false,
            },
            opening: Opening { allowed: None },
            four_wide: FourWide {
                allow_center: true,
                allow_side: false,
                allow_midgame: false,
            },
            opponent: Opponent {
                enabled: false,
                response: Response::Off,
            },
            exploration: Default::default(),
            scoring: Default::default(),
            strategy: Default::default(),
            decision: Default::default(),
            search: Search {
                width,
                depth,
                budget_us: 0,
                initial_width: 0,
                max_expansions: 0,
            },
            forecast: Forecast {
                holes: Holes::Frame,
                revealed_first: true,
            },
        }
    }
    fn validate_strategy(&self) -> Result<(), String> {
        if self.strategy.campaign.headroom != 0 && self.rules != Rules::Jstris {
            return Err("campaign.headroom 仅适用于 Jstris".into());
        }
        self.strategy.validate()
    }

    pub fn validate(&self) -> Result<(), String> {
        self.exploration.validate()?;
        if self.exploration.background
            && self.rules != Rules::Jstris
            && !(self.offline && self.exploration.persistent)
        {
            return Err("exploration.background 需要原生 Jstris TBP 或两季离线驻留 DAG".into());
        }
        self.scoring.validate()?;
        self.validate_strategy()?;
        self.decision.validate(self.rules)?;
        let forced = Tactic::ALL
            .into_iter()
            .filter(|&tag| self.tactics.get(tag) == Mode::Force)
            .count();
        if forced > 1 {
            return Err("同一席位只能有一项 tactics 为 force".into());
        }
        if forced > 0 && !self.offline {
            return Err("force 仅允许用于本地 offline 对局".into());
        }
        if self.search.max_expansions > u64::from(u32::MAX) {
            return Err("search.max_expansions 超出范围".into());
        }
        if self.search.initial_width > self.search.width {
            return Err("search.initial_width 不能超过 search.width".into());
        }
        if self.search.width == 0 || self.search.depth == 0 || self.search.budget_us > 60_000_000 {
            return Err("search.width 与 depth 必须为正，budget_us 不超过 60000000".into());
        }
        if self.tactics.pc.enabled()
            && !(self.pc.allow_opening || self.pc.allow_midgame || self.pc.allow_continuation)
        {
            return Err("tactics.pc 开启时至少允许一个 PC 阶段".into());
        }
        if self.tactics.four_wide.enabled()
            && (!self.tactics.combo.enabled()
                || !(self.four_wide.allow_center || self.four_wide.allow_side))
        {
            return Err("tactics.four_wide 需要开启 combo 并允许至少一种通道".into());
        }
        if let Some(names) = &self.opening.allowed {
            if names.is_empty() && self.tactics.opening.enabled() {
                return Err("opening.allowed 为空时须关闭 tactics.opening".into());
            }
            if names.len() > 128
                || names
                    .iter()
                    .enumerate()
                    .any(|(i, name)| name.is_empty() || names[..i].contains(name))
            {
                return Err("opening.allowed 不能含空名称或重复项，最多 128 项".into());
            }
        }
        if self.opponent.enabled && self.visibility != Visibility::Both {
            return Err("opponent.enabled 需要 game.visibility = both".into());
        }
        if self.opponent.response != Response::Off
            && (!self.opponent.enabled || self.rules != Rules::TetrioS2)
        {
            return Err("opponent.response 需要 tetrio-s2 和公开敌情".into());
        }
        if !self.forecast.revealed_first && self.forecast.holes != Holes::Frame {
            return Err("forecast.revealed_first = false 仅适用于 frame".into());
        }
        if self.rules != Rules::TetrioS2
            && (self.forecast.holes != Holes::Frame || !self.forecast.revealed_first)
        {
            return Err("forecast 仅适用于 tetrio-s2".into());
        }
        Ok(())
    }
}

/// An observed four-column well. A potential row count is a search prior only.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Window {
    pub start: usize,
    pub depth: u32,
    pub residue: u32,
    pub potential: u32,
}

// Adapted from KasugAI 15b8bae, crates/engine/src/shape.rs (center_mask,
// center_well_rows_connected, seed_below and ren_rows). MIT notice in
// third_party/kasugai/LICENSE. Generalize the center window to all offsets.
fn window(board: &Board, start: usize) -> Option<Window> {
    let end = start + 4;
    let inner = &board.0[start..end];
    let occupied = inner.iter().fold(0, |bits, &col| bits | col);
    let walls = board.0[..start]
        .iter()
        .chain(&board.0[end..])
        .fold(u64::MAX, |bits, &col| bits & col);
    // Ignore a sealed cavity below an overhang. All six outer columns have
    // to participate, two disconnected towers do not make a ready well.
    let floor = 64 - occupied.leading_zeros();
    let clear = (walls & !occupied).checked_shr(floor)?;
    let depth = clear.trailing_ones();
    if depth == 0 {
        return None;
    }
    let (mut residue, mut rows) = (0, depth);
    for y in (0..floor).rev().take(2) {
        let bit = 1u64 << y;
        let n = inner.iter().filter(|&&column| column & bit != 0).count() as u32;
        if walls & bit == 0 || n == 0 || n == 4 {
            break;
        }
        residue += n;
        rows += 1;
    }
    let potential = match residue % 4 {
        3 => rows,
        0 => rows / 2,
        _ => rows * 3 / 4,
    };
    Some(Window {
        start,
        depth,
        residue,
        potential,
    })
}

pub fn four_wide(board: &Board, settings: FourWide) -> Option<Window> {
    (0..=6)
        .filter(|&s| {
            if s == 0 || s == 6 {
                settings.allow_side
            } else {
                settings.allow_center
            }
        })
        .filter_map(|s| window(board, s))
        .max_by_key(|w| (w.potential, w.depth, std::cmp::Reverse(w.start.abs_diff(3))))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separate_wall_gaps_from_playable_channels() {
        let mut cfg = Policy::new(Rules::Jstris).four_wide;
        let plain = Board([15, 15, 15, 0, 0, 0, 0, 15, 15, 15]);
        let well = four_wide(&plain, cfg).unwrap();
        assert_eq!(
            (well.start, well.depth, well.residue, well.potential),
            (3, 4, 0, 2)
        );
        let seeded = Board([31, 31, 31, 1, 1, 1, 0, 31, 31, 31]);
        let well = four_wide(&seeded, cfg).unwrap();
        assert_eq!((well.depth, well.residue, well.potential), (4, 3, 5));
        let detached = Board([0, 0, 7, 0, 0, 0, 0, 7, 0, 0]);
        assert!(four_wide(&detached, cfg).is_none());
        assert!(four_wide(&Board([u64::MAX; 10]), cfg).is_none());
        let side = Board([0, 0, 0, 0, 7, 7, 7, 7, 7, 7]);
        assert!(four_wide(&side, cfg).is_none());
        cfg.allow_side = true;
        assert_eq!(four_wide(&side, cfg).unwrap().start, 0);
    }

    #[test]
    fn headroom_is_an_optional_jstris_campaign_weight() {
        let mut p = Policy::new(Rules::Jstris);
        let campaign = &mut p.strategy.campaign;
        assert!(serde_json::json!(campaign).get("headroom").is_none());
        assert_eq!(campaign.expanded()["headroom"], 0);
        campaign.enabled = true;
        campaign.headroom = 101;
        assert!(p.validate().is_err());
        p.strategy.campaign.headroom = 40;
        assert!(p.validate().is_ok());
        p.rules = Rules::TetrioS2;
        assert!(p.validate().unwrap_err().contains("headroom"));
    }

    #[test]
    fn permissions_cannot_be_raised_by_child_flags() {
        let mut p = Policy::new(Rules::Jstris);
        p.tactics.pc = Mode::Off;
        assert!(p.pc.allow_midgame && !p.tactics.get(Tactic::Pc).enabled());
        assert!(p.validate().is_ok());
        p.tactics.combo = Mode::Force;
        assert!(p.validate().is_err());
        p.offline = true;
        assert!(p.validate().is_ok());
        p.tactics.dig = Mode::Force;
        assert!(p.validate().is_err());
        p.tactics.dig = Mode::Auto;
        p.opponent.enabled = true;
        assert!(p.validate().is_err());
        p.visibility = Visibility::Both;
        assert!(p.validate().is_ok());
        p.opponent.response = Response::Timing;
        assert!(p.validate().is_err());
        p.rules = Rules::TetrioS2;
        assert!(p.validate().is_ok());
    }
}
