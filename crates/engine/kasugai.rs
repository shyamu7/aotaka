//! Build-time import of an explicitly supplied KasugAI td_templates.json.
//! Adapted from KasugAI 15b8bae crates/engine/src/opening.rs (MIT,
//! Copyright (c) 2026 fiss-vinbows). The separate TBA diagrams are not bundled.
//! A supported lock is only a hint. The game still checks Hold, movement,
//! rotation, the observed board and tactical permissions on every turn.

use aotaka_core::{Piece, srs};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

type Columns = [u64; 10];
type Cell = (usize, usize);
type Entry = (Columns, &'static str, Piece, [Cell; 4], bool);
// One lock may belong to multiple diagrams (including identical sections).
// Keep the form identity and whether the edge finished all items.
type Memberships = BTreeMap<Entry, BTreeSet<(u16, bool)>>;
pub type Sections = Vec<(&'static str, String)>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Template {
    name: String,
    forms: Vec<Form>,
    #[serde(default)]
    pc_after_tst: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Form {
    section: String,
    existing: Vec<Cell>,
    items: Vec<Item>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Item {
    piece: Piece,
    cells: [Cell; 4],
    last: bool,
    #[serde(default)]
    gap_rows: Vec<usize>,
}

fn family(name: &str) -> Result<&'static str, String> {
    // Import the eight named resources, without adopting KasugAI's strategy
    // defaults, priority order or its environment-specific skip lists.
    Ok(match name {
        "ホットケーキ積み" => "ka-hotcake",
        "くろみつ砲" => "ka-kuromitsu",
        "PC-Spin" => "ka-pc-spin",
        "皐月積み" => "ka-satsuki",
        "ベーカリーTD" => "ka-bakery-td",
        "タンドリーチキン積み" => "ka-tandoori",
        "迷走砲" => "ka-meisou",
        "はちみつ砲" => "ka-hachimitsu",
        _ => return Err("unknown KasugAI family".into()),
    })
}

fn add(board: &mut Columns, cells: &[Cell]) -> Result<(), String> {
    for &(x, y) in cells {
        if x >= 10 || y >= 24 || board[x] & (1 << y) != 0 {
            return Err("invalid or overlapping KasugAI coordinates".into());
        }
        board[x] |= 1 << y;
    }
    Ok(())
}

fn full(board: &Columns) -> u64 {
    board.iter().fold(u64::MAX, |rows, c| rows & c)
}

// KasugAI firing_t. A unique unmarked firing T must wait if completing
// at least two of its rows also requires pieces from this same diagram.
fn mark_last(items: &mut [Item], rows: u64) {
    if items.iter().any(|i| i.last) {
        return;
    }
    let ts = items.iter().position(|i| i.piece == Piece::T);
    let Some(t) = ts else {
        return;
    };
    if items[t + 1..].iter().any(|i| i.piece == Piece::T) {
        return;
    }
    let touched = |i: &Item| i.cells.iter().fold(0u64, |mask, &(_, y)| mask | (1 << y));
    let lines = rows & touched(&items[t]);
    items[t].last = lines.count_ones() >= 2
        && items
            .iter()
            .enumerate()
            .any(|(idx, i)| idx != t && touched(i) & lines != 0);
}

fn shape(piece: Piece, cells: [Cell; 4]) -> bool {
    // A diagram may show pieces split across rows that have yet to clear.
    // Validate *after* compression. In particular, two upstream kuromitsu
    // diagrams have an O-shaped S/Z, never relabel these as executable.
    srs::shapes(piece).into_iter().any(|mut points| {
        points.sort_unstable();
        let dx = cells[0].0 as i8 - points[0].0;
        let dy = cells[0].1 as i8 - points[0].1;
        points
            .into_iter()
            .zip(cells)
            .all(|((x, y), (a, b))| (x + dx, y + dy) == (a as i8, b as i8))
    })
}

struct Graph<'a> {
    family: &'static str,
    pc: bool,
    items: &'a [Item],
    feasible: Vec<Option<bool>>,
    entries: &'a mut Memberships,
    id: u16,
}

impl Graph<'_> {
    // Keep the uncompressed diagram coordinates in the recursion. The set of
    // occupied cells and all removed rows then depend only on the subset of
    // placed items. At most 2^8 states per form, never permutations of bags.
    fn visit(&mut self, placed: usize, raw: Columns) -> bool {
        if placed + 1 == self.feasible.len() {
            return true;
        }
        if let Some(result) = self.feasible[placed] {
            return result;
        }
        let removed = full(&raw);
        // Form::collapsed expressed in the original coordinate system.
        let board = raw.map(|mut col| {
            let mut rows = removed;
            while rows != 0 {
                let y = 63 - rows.leading_zeros();
                col = (col & ((1 << y) - 1)) | ((col >> (y + 1)) << y);
                rows ^= 1 << y;
            }
            col
        });
        let ready = |idx: usize, item: &Item| {
            placed & (1 << idx) == 0 && item.gap_rows.iter().all(|y| removed & (1 << y) != 0)
        };
        let wait = self
            .items
            .iter()
            .enumerate()
            .any(|(idx, item)| !item.last && ready(idx, item));
        let mut found = false;
        for (idx, item) in self.items.iter().enumerate() {
            if !ready(idx, item) || item.last && wait {
                continue;
            }
            let mut cells = item
                .cells
                .map(|(x, y)| (x, y - (removed & ((1 << y) - 1)).count_ones() as usize));
            cells.sort_unstable();
            if !cells
                .iter()
                .any(|&(x, y)| y == 0 || board[x] & (1 << (y - 1)) != 0)
                || !shape(item.piece, cells)
            {
                continue;
            }
            let mut next = raw;
            for (x, y) in item.cells {
                next[x] |= 1 << y;
            }
            if self.visit(placed | (1 << idx), next) {
                let pc = self.pc || next.iter().all(|c| *c == next[0]);
                self.entries
                    .entry((board, self.family, item.piece, cells, pc))
                    .or_default()
                    .insert((self.id, (placed | (1 << idx)) + 1 == self.feasible.len()));
                found = true;
            }
        }
        self.feasible[placed] = Some(found);
        found
    }
}

fn diagram(
    name: &'static str,
    pc: bool,
    mut form: Form,
    id: u16,
    out: &mut Memberships,
) -> Result<(), String> {
    if !(1..=8).contains(&form.items.len()) || form.section.len() > 512 {
        return Err("invalid KasugAI diagram size".into());
    }
    let mut existing = [0; 10];
    add(&mut existing, &form.existing)?;
    if full(&existing) != 0 {
        return Err("pre-existing complete row in KasugAI diagram".into());
    }
    let mut target = existing;
    for item in &form.items {
        add(&mut target, &item.cells)?;
    }
    let rows = full(&target);
    for item in &form.items {
        let mut seen = 0u64;
        for &y in &item.gap_rows {
            if y >= 24
                || rows & (1 << y) == 0
                || seen & (1 << y) != 0
                || item.cells.iter().any(|&(_, iy)| iy == y)
            {
                return Err("invalid KasugAI gap_rows".into());
            }
            seen |= 1 << y;
        }
    }
    mark_last(&mut form.items, rows);
    let pc = pc
        || target.iter().all(|c| *c == rows)
        || ["pc", "パフェ", "パーフェクト", "全消"]
            .iter()
            .any(|s| form.section.to_ascii_lowercase().contains(s));
    Graph {
        family: name,
        pc,
        items: &form.items,
        feasible: vec![None; 1 << form.items.len()],
        entries: out,
        id,
    }
    .visit(0, existing);
    Ok(())
}

pub fn import(
    data: &[u8],
    mut emit: impl FnMut([u64; 10], String, String, Vec<Cell>, bool, BTreeSet<(u16, bool)>),
) -> Result<Sections, String> {
    if data.len() > 1_048_576 {
        return Err("KasugAI template file exceeds 1 MiB".into());
    }
    let templates: Vec<Template> =
        serde_json::from_slice(data).map_err(|e| format!("invalid KasugAI JSON: {e}"))?;
    if !(1..=8).contains(&templates.len()) {
        return Err("invalid KasugAI family count".into());
    }
    let mut seen = BTreeSet::new();
    let mut entries = Memberships::new();
    let mut sections = vec![];
    for t in templates {
        let name = family(&t.name)?;
        if !seen.insert(name) || !(1..=160).contains(&t.forms.len()) {
            return Err(format!("duplicate family or invalid form count for {name}"));
        }
        let before = entries.len();
        for f in t.forms {
            let id = sections.len() as u16; // 8 families × 160 forms
            sections.push((name, f.section.clone()));
            diagram(
                name,
                t.pc_after_tst || name == "ka-pc-spin",
                f,
                id,
                &mut entries,
            )?;
            if entries.len() > 65536 {
                return Err("too many KasugAI hints".into());
            }
        }
        if entries.len() == before {
            return Err(format!("no supported locks for {name}"));
        }
    }
    // Nothing escapes if a later family fails validation.
    for ((board, name, piece, cells, pc), forms) in entries {
        emit(
            board,
            name.to_string(),
            format!("{piece:?}"),
            cells.to_vec(),
            pc,
            forms,
        );
    }
    Ok(sections)
}
