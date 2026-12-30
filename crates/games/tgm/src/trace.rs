//! Offline solo runs and their versioned JSONL traces. Only the recorder asks
//! for suggestions. Verification rebuilds the supply and judges the given paths.
//! The checksum detects accidental changes, including edits to search telemetry.
//! It is not an authenticity check. No search measurements are recomputed.
use super::{
    Action, Block, Config, Event, Mode, Phase, Position, Supply, ae::ENCORE, bot::Observation,
};
use aotaka_engine::Bot;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::VecDeque,
    io::{BufRead, Read, Write},
    time::Instant,
};

const VERSION: &str = "tgm-trace-v1";
const ENCORE_STREAM: u64 = 0x454e_434f_5245_0001;

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Section {
    pub level: u16,
    /// First passage on the main clock, before any rewind.
    pub frames: u32,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub enum Start {
    Fresh,
    Scenario,
    Practice,
}

impl Start {
    fn classify(s: &Position) -> Self {
        if s.ae.practice {
            return Self::Practice;
        }
        // Account eligibility and input settings do not give board progress.
        let mut initial = Position::new(s.mode, s.style, 0);
        initial.ti.enrolled = s.ti.enrolled;
        initial.ti.qualified = s.ti.qualified;
        initial.ti.exam = s.ti.exam;
        initial.legacy = s.legacy;
        initial.diagonals = s.diagonals;
        initial.no_hold = s.no_hold;
        initial.controls = s.controls;
        if s == &initial {
            Self::Fresh
        } else {
            Self::Scenario
        }
    }
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Report {
    pub seed: u64,
    pub start: Start,
    pub position: Position,
    pub grade: String,
    /// Counts exclude locks from the supplied initial state.
    pub locks: u32,
    /// A final timed-out decision need not place a piece.
    pub decisions: u32,
    /// Time spent proving there was no legal lock. Legacy traces omitted this sample.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub no_action_us: Option<u64>,
    /// Decisions per completed depth, index zero is a single ply.
    pub depths: [u32; 7],
    pub quads: u32,
    pub sections: Vec<Section>,
    pub roll_kind: Option<Phase>,
    /// Ti requires surviving the roll. AE requires reaching 2600 again in time.
    pub roll_survived: bool,
    pub nodes: u64,
    pub truncated: u32,
    pub p50_us: u64,
    pub p95_us: u64,
    pub p99_us: u64,
    /// In decision order, for pooling across runs.
    #[serde(skip)]
    pub latencies_us: Vec<u64>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    version: String,
    initial: Position,
    seed: u64,
    previews: u8,
    config: Config,
    max_locks: u32,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Search {
    // Distinguish a real zero-microsecond sample from an old all-zero placeholder.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    measured_no_action: bool,
    latency_us: u64,
    nodes: u64,
    depth: usize,
    truncated: bool,
}

impl Report {
    fn top_out(
        &mut self,
        visible: &[Block],
        event: Option<Event>,
        search: &Search,
    ) -> Result<(), String> {
        self.position.check_visible(visible)?;
        if event.is_some() || self.position.has_lock(visible) {
            return Err("invalid top-out".into());
        }
        if search.measured_no_action {
            self.no_action_us = Some(search.latency_us);
            self.record_search(search)?;
        }
        self.position.phase = Phase::TopOut;
        Ok(())
    }

    fn record_search(&mut self, search: &Search) -> Result<(), String> {
        self.nodes = self
            .nodes
            .checked_add(search.nodes)
            .ok_or("node count overflow")?;
        self.decisions += 1;
        self.latencies_us.push(search.latency_us);
        self.truncated += u32::from(search.truncated);
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Turn {
    visible: Vec<Block>,
    // Both absent exactly when no legal lock is available.
    action: Option<Action>,
    event: Option<Event>,
    search: Search,
    rewind_from: Option<u32>,
    position: Position,
}

#[derive(Serialize)]
struct Footer<'a> {
    checksum: u64,
    end: &'a Report,
}

fn roll(phase: Phase) -> Option<Phase> {
    matches!(
        phase,
        Phase::Big | Phase::Invisible | Phase::Fading | Phase::Encore
    )
    .then_some(phase)
}

struct Game {
    report: Report,
    source: Supply,
    history: VecDeque<Position>,
    start_locks: u32,
}

impl Game {
    fn new(header: &Header) -> Result<Self, String> {
        if header.version != VERSION {
            return Err("unsupported TGM trace version".into());
        }
        let s = &header.initial;
        s.validate()?;
        header.config.validate()?;
        if s.mode == Mode::Shiranui || s.phase.terminal() {
            return Err("expected a playable solo position".into());
        }
        if header.previews > if s.mode.ti() { 3 } else { 6 } {
            return Err("too many NEXT slots for this mode".into());
        }
        if !(1..=1_000_000).contains(&header.max_locks) {
            return Err("max_locks must be 1..1000000".into());
        }
        Ok(Self {
            report: Report {
                seed: header.seed,
                start: Start::classify(s),
                position: s.clone(),
                grade: String::new(),
                locks: 0,
                decisions: 0,
                no_action_us: None,
                depths: [0; 7],
                quads: 0,
                sections: Vec::new(),
                roll_kind: roll(s.phase),
                roll_survived: false,
                nodes: 0,
                truncated: 0,
                p50_us: 0,
                p95_us: 0,
                p99_us: 0,
                latencies_us: Vec::new(),
            },
            source: Supply::new(s, header.seed),
            history: VecDeque::new(),
            start_locks: s.locks,
        })
    }

    fn next(&mut self, header: &Header) -> Option<Vec<Block>> {
        let r = &mut self.report;
        if r.locks < header.max_locks && r.position.expires_before_spawn() {
            r.position.expire();
        }
        (r.locks < header.max_locks && !r.position.phase.terminal())
            .then(|| self.source.visible(&r.position, header.previews))
    }

    fn apply(
        &mut self,
        visible: &[Block],
        action: Option<&Action>,
        event: Option<Event>,
        search: &Search,
    ) -> Result<Option<u32>, String> {
        let r = &mut self.report;
        let s = &r.position;
        let Some(action) = action else {
            r.top_out(visible, event, search)?;
            return Ok(None);
        };
        if search.measured_no_action {
            return Err("unexpected no-action sample for a lock".into());
        }
        let (mut next, actual) = s.play(visible, action)?;
        if Some(actual) != event {
            return Err("lock or event mismatch".into());
        }
        r.record_search(search)?;
        let s = &r.position;
        if !(1..=r.depths.len()).contains(&search.depth) {
            return Err("invalid completed depth".into());
        }
        r.depths[search.depth - 1] += 1;
        r.quads += u32::from(actual.lines == 4);
        r.locks = next.locks - self.start_locks;
        if s.phase == Phase::Playing {
            for section in s.level / 100 + 1..=next.level / 100 {
                r.sections.push(Section {
                    level: section * 100,
                    frames: next.frames,
                });
            }
            if s.mode == Mode::TiMaster && s.level < 999 && next.level == 999 {
                r.sections.push(Section {
                    level: 999,
                    frames: next.frames,
                });
            }
        }
        self.source.advance(actual.consumed);
        let mut rewind_from = None;
        if s.mode == Mode::AeMaster && s.phase == Phase::Playing && !s.ae.practice {
            // Keep the last snapshot at or before the moving cutoff, plus the
            // newer locks. A later scenario cannot supply missing history.
            self.history.push_back(s.clone());
            let cutoff = next.frames.saturating_sub(ENCORE);
            while self.history.get(1).is_some_and(|p| p.frames <= cutoff) {
                self.history.pop_front();
            }
            if next.phase == Phase::Rewind
                && let Some(past) = self
                    .history
                    .front()
                    .filter(|p| next.frames - p.frames >= ENCORE)
            {
                rewind_from = Some(past.frames);
                next = next.rewind(past)?;
                self.history.clear();
                // Never reuse a preview from the discarded timeline.
                self.source = Supply::new(&next, r.seed ^ ENCORE_STREAM);
            }
        }
        r.roll_kind = r.roll_kind.or(roll(next.phase));
        r.position = next;
        Ok(rewind_from)
    }

    fn finish(self) -> Report {
        let mut r = self.report;
        r.grade = r.position.grade();
        r.roll_survived = match r.roll_kind {
            Some(Phase::Encore) => r.position.phase == Phase::Rounds,
            Some(_) => r.position.phase == Phase::Complete,
            None => false,
        };
        let mut sorted = r.latencies_us.clone();
        if !sorted.is_empty() {
            sorted.sort_unstable();
            let percentile = |p: usize| sorted[(sorted.len() * p).div_ceil(100) - 1];
            r.p50_us = percentile(50);
            r.p95_us = percentile(95);
            r.p99_us = percentile(99);
        }
        r
    }
}

// FNV-1a over every byte before the footer, including record delimiters.
pub(super) const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
pub(super) fn update(checksum: &mut u64, bytes: &[u8]) {
    for &b in bytes {
        *checksum = (*checksum ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
    }
}

pub(super) fn encode(value: &impl Serialize) -> Result<Vec<u8>, String> {
    let mut bytes = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    bytes.push(b'\n');
    Ok(bytes)
}

pub(super) fn write(
    out: &mut dyn Write,
    sum: &mut u64,
    value: &impl Serialize,
) -> Result<(), String> {
    let bytes = encode(value)?;
    out.write_all(&bytes).map_err(|e| e.to_string())?;
    update(sum, &bytes);
    Ok(())
}

/// Run a solo experiment, optionally recording it to a fresh writer.
pub fn run(
    initial: Position,
    seed: u64,
    previews: u8,
    config: Config,
    max_locks: u32,
    mut writer: Option<&mut dyn Write>,
) -> Result<Report, String> {
    let header = Header {
        version: VERSION.into(),
        initial,
        seed,
        previews,
        config,
        max_locks,
    };
    let mut game = Game::new(&header)?;
    let mut checksum = OFFSET;
    if let Some(out) = writer.as_deref_mut() {
        write(out, &mut checksum, &header)?;
    }
    let (mut planner, budget) = config.split();
    while let Some(visible) = game.next(&header) {
        let start = Instant::now();
        let decision = planner.decide(
            Observation {
                position: &game.report.position,
                visible: &visible,
            },
            budget,
        )?;
        let action = decision.plan;
        let event = decision.analysis;
        let search = Search {
            measured_no_action: action.is_none(),
            latency_us: start.elapsed().as_micros() as u64,
            nodes: decision.diagnostics.nodes as u64,
            depth: decision.diagnostics.depth,
            truncated: decision.diagnostics.truncated,
        };
        let rewind_from = game.apply(&visible, action.as_ref(), event, &search)?;
        if let Some(out) = writer.as_deref_mut() {
            let turn = Turn {
                visible,
                action,
                event,
                search,
                rewind_from,
                position: game.report.position.clone(),
            };
            write(out, &mut checksum, &turn)?;
        }
    }
    let end = game.finish();
    if let Some(out) = writer {
        let bytes = encode(&Footer {
            checksum,
            end: &end,
        })?;
        out.write_all(&bytes)
            .and_then(|()| out.flush())
            .map_err(|e| e.to_string())?;
    }
    Ok(end)
}

pub(super) fn read_line(reader: &mut impl BufRead) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    // Even a maximal u16-length timed input path fits in this bound.
    reader
        .take(4 * 1024 * 1024)
        .read_until(b'\n', &mut bytes)
        .map_err(|e| e.to_string())?;
    if !bytes.ends_with(b"\n") {
        return Err("truncated or oversized record".into());
    }
    Ok(bytes)
}

/// Read the version even when the header spans multiple pipe writes. Return
/// the original stream, including the exact header bytes used by the checksum.
pub fn inspect(mut reader: impl BufRead) -> Result<(String, impl BufRead), String> {
    #[derive(Deserialize)]
    struct Version {
        version: String,
    }
    let bytes = read_line(&mut reader).map_err(|e| format!("line 1: {e}"))?;
    let v: Version = serde_json::from_slice(&bytes).map_err(|e| format!("line 1: {e}"))?;
    Ok((v.version, std::io::Cursor::new(bytes).chain(reader)))
}

pub(super) fn read<T: DeserializeOwned>(
    reader: &mut impl BufRead,
    sum: &mut u64,
) -> Result<T, String> {
    let bytes = read_line(reader)?;
    update(sum, &bytes);
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}

/// Verify a complete trace without asking the planner to select any moves.
pub fn verify(mut reader: impl BufRead) -> Result<Report, String> {
    let mut checksum = OFFSET;
    let header: Header = read(&mut reader, &mut checksum).map_err(|e| format!("line 1: {e}"))?;
    let mut game = Game::new(&header).map_err(|e| format!("line 1: {e}"))?;
    let mut line = 2;
    while let Some(visible) = game.next(&header) {
        let turn: Turn =
            read(&mut reader, &mut checksum).map_err(|e| format!("line {line}: {e}"))?;
        if turn.visible != visible {
            return Err(format!("line {line}: visible supply mismatch"));
        }
        let rewind_from = game
            .apply(&visible, turn.action.as_ref(), turn.event, &turn.search)
            .map_err(|e| format!("line {line}: {e}"))?;
        if turn.rewind_from != rewind_from || turn.position != game.report.position {
            return Err(format!("line {line}: position or rewind mismatch"));
        }
        line += 1;
    }
    let end = game.finish();
    let bytes = read_line(&mut reader).map_err(|e| format!("line {line}: {e}"))?;
    if bytes
        != encode(&Footer {
            checksum,
            end: &end,
        })?
    {
        return Err(format!("line {line}: result or checksum mismatch"));
    }
    if !reader.fill_buf().map_err(|e| e.to_string())?.is_empty() {
        return Err(format!("line {}: trailing data", line + 1));
    }
    Ok(end)
}
