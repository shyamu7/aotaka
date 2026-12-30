//! Compile the upstream Fumen inputs once for both native and WASM. Only
//! position, bag constraints and locks are imported from the books.
//! Optional local Jstris boundary values are independently pinned.
mod book_format;
mod kasugai;
use fumen::{CellColor, Fumen, Page};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    env, fs,
    io::Write,
    path::{Path, PathBuf},
};

fn files(root: &Path, out: &mut Vec<PathBuf>) {
    for child in fs::read_dir(root).unwrap() {
        let path = child.unwrap().path();
        if path.is_dir() {
            files(&path, out)
        } else if !path.file_name().unwrap().to_string_lossy().starts_with('.') {
            out.push(path)
        }
    }
}
fn columns(page: &Page) -> [u64; 10] {
    let mut cols = [0; 10];
    for (y, row) in page.field.iter().enumerate() {
        for (col, cell) in cols.iter_mut().zip(row) {
            if *cell != CellColor::Empty {
                *col |= 1 << y;
            }
        }
    }
    cols
}

fn letter(c: u8) -> u8 {
    b"IOTSZJL"
        .iter()
        .position(|&p| p == c)
        .map_or(0, |i| 1 << i)
}

// Cold Clear book-builder, opening-book/src/data.rs. Reuse the first
// page's declared bag. Comments after '/' refer to scores or PC targets.
fn initial_hand(comment: &str) -> [u8; 2] {
    let mut bag = 0;
    let mut extra = 0;
    for c in comment.bytes().take_while(|&c| c != b'/') {
        let bit = letter(c.to_ascii_uppercase());
        extra |= bag & bit;
        bag |= bit;
    }
    assert!(extra.count_ones() <= 1);
    book_format::hand(if bag == 0 { book_format::ALL } else { bag }, extra)
}

fn mirror_mask(mask: u8) -> u8 {
    (mask & 7) | ((mask & 0b0101000) << 1) | ((mask & 0b1010000) >> 1)
}

// Optional, user-supplied ZXCL L0Q12V1 data from a4964a36. Never fetch or
// silently fall back after a bad explicit input. Only the quantized body
// is needed for ranking. The pinned digest verifies its affine scale too.
fn boundary_values(out: &Path) -> Option<String> {
    println!("cargo:rerun-if-env-changed=AOTAKA_ZXCL_VALUES");
    let dest = out.join("boundary.bin");
    let Some(path) = env::var_os("AOTAKA_ZXCL_VALUES") else {
        fs::write(dest, []).unwrap();
        return None;
    };
    let file = PathBuf::from(path);
    assert!(
        file.is_absolute() && file.is_file(),
        "AOTAKA_ZXCL_VALUES must be an absolute regular file"
    );
    println!("cargo:rerun-if-changed={}", file.display());
    assert_eq!(
        file.metadata().unwrap().len(),
        1_680_234,
        "expected decompressed L0Q12V1 input"
    );
    let bytes = fs::read(file).unwrap();
    let digest = format!("{:x}", Sha256::digest(&bytes));
    assert_eq!(
        digest, "b85157a00da71ecd6cde5dd3b409bbd46165aa1920eb93941c75419c10604670",
        "unrecognized AOTAKA_ZXCL_VALUES"
    );
    fs::write(dest, &bytes[24..]).unwrap();
    Some(digest)
}

fn main() {
    let root = Path::new("../../third_party/cold-clear/openers");
    println!("cargo:rerun-if-changed={}", root.display());
    let mut paths = vec![];
    files(root, &mut paths);
    paths.sort();
    let mut entries = BTreeSet::new();

    for path in paths {
        let family = format!("cc-{}", path.file_name().unwrap().to_str().unwrap());
        for line in fs::read_to_string(&path).unwrap().lines() {
            let Some(code) = line
                .split_whitespace()
                .next()
                .filter(|v| v.starts_with("v115@"))
            else {
                continue;
            };
            let fumen = Fumen::decode(code)
                .unwrap_or_else(|_| panic!("invalid Fumen in {}", path.display()));
            let pc = matches!(family.as_str(), "cc-dpc" | "cc-pc-spin-okey")
                || fumen.pages.iter().any(|p| {
                    p.comment.as_deref().is_some_and(|c| c.contains("/PC"))
                        || (p.piece.is_some() && columns(&p.next_page()) == [0; 10])
                });
            let mut hand = initial_hand(fumen.pages[0].comment.as_deref().unwrap_or_default());
            for mut page in fumen.pages {
                let Some(piece) = page.piece else { continue };
                if page.mirror || page.rise || !page.lock {
                    continue;
                }
                let mut board = columns(&page);
                // Let fumen-rs apply the exact orientation, including I/O offsets.
                page.field = [[CellColor::Empty; 10]; 23];
                let mask = columns(&page.next_page());
                if board.iter().zip(mask).any(|(a, b)| a & b != 0) {
                    continue;
                }
                let mut cells = Vec::new();
                for (x, col) in mask.iter().enumerate() {
                    for y in 0..23 {
                        if col & (1 << y) != 0 {
                            cells.push((x, y))
                        }
                    }
                }
                assert_eq!(cells.len(), 4);
                let name = format!("{:?}", piece.kind);
                let bit = letter(name.as_bytes()[0]);
                // Never carry a page into a suffix incompatible with its bag.
                if hand[0] & bit == 0 {
                    break;
                }
                for mirror in [false, true] {
                    let kind = if mirror {
                        board.reverse();
                        for (x, _) in &mut cells {
                            *x = 9 - *x
                        }
                        cells.sort_unstable();
                        match name.as_str() {
                            "S" => "Z",
                            "Z" => "S",
                            "L" => "J",
                            "J" => "L",
                            p => p,
                        }
                    } else {
                        &name
                    };
                    let supply = if mirror { hand.map(mirror_mask) } else { hand };
                    entries.insert((
                        board,
                        family.clone(),
                        kind.to_string(),
                        cells.clone(),
                        pc,
                        supply,
                    ));
                }
                hand = if hand[1] == bit {
                    book_format::hand(hand[0], 0)
                } else {
                    book_format::hand(hand[0] & !bit, hand[1])
                };
            }
        }
    }
    let count = entries.len();
    // The upstream dataset refers to diagrams from a separate project.
    // Only read a local, explicitly supplied copy. Never fetch at build time.
    println!("cargo:rerun-if-env-changed=AOTAKA_KASUGAI_TEMPLATES");
    let mut kasugai_digest = None;
    let mut sections = vec![];
    let mut links = std::collections::BTreeMap::new();
    if let Some(file) = env::var_os("AOTAKA_KASUGAI_TEMPLATES") {
        let file = PathBuf::from(file);
        assert!(
            file.is_absolute() && file.is_file(),
            "AOTAKA_KASUGAI_TEMPLATES must be an absolute regular file"
        );
        println!("cargo:rerun-if-changed={}", file.display());
        assert!(
            file.metadata().unwrap().len() <= 1024 * 1024,
            "KasugAI file exceeds 1 MiB"
        );
        let data = fs::read(file).unwrap();
        sections = kasugai::import(&data, |board, name, kind, cells, pc, forms| {
            // TD diagrams declare occupancy but no extra bag condition.
            let key = (board, name, kind, cells, pc, [0, 0]);
            entries.insert(key.clone());
            links.insert(key, forms);
        })
        .expect("invalid KasugAI template file");
        kasugai_digest = Some(format!("{:x}", Sha256::digest(&data)));
    }
    let dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let families = entries
        .iter()
        .map(|e| e.1.as_str())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    assert!(families.len() <= u8::MAX as usize);
    let mut packed = Vec::with_capacity(entries.len() * book_format::RECORD);
    // Side table indexed by the sorted, deduplicated book. Keep old records and
    // their digest stable. The source JSON has its own SHA-256 in the receipt.
    let mut variants = Vec::new();
    for (idx, entry) in entries.iter().enumerate() {
        if let Some(forms) = links.get(entry) {
            for &(id, complete) in forms {
                variants.extend((idx as u32).to_be_bytes());
                variants.extend(id.to_be_bytes());
                variants.push(u8::from(complete));
            }
        }
        let (board, family, kind, cells, pc, supply) = entry;
        packed.extend(book_format::position(board).expect("unsupported opening height"));
        packed.push(families.binary_search(&family.as_str()).unwrap() as u8);
        assert!(matches!(
            kind.as_str(),
            "I" | "O" | "T" | "J" | "L" | "S" | "Z"
        ));
        packed.push(kind.as_bytes()[0] | (u8::from(*pc) << 7));
        packed.extend(supply);
        assert_eq!(cells.len(), 4);
        for &(x, y) in cells {
            assert!(x < 10 && y < 24);
            packed.push((y * 10 + x) as u8);
        }
    }
    let mut hash = Sha256::new();
    hash.update(families.join("\n"));
    hash.update(&packed);
    let zxcl = boundary_values(&dir);
    let id = format!("{:x}", hash.finalize());
    let mut out = fs::File::create(dir.join("openers.rs")).unwrap();
    writeln!(out, "pub const FAMILIES:&[&str]=&{families:?};").unwrap();
    writeln!(out, "pub const COLD_CLEAR_RECORDS:usize={count};").unwrap();
    writeln!(out, "pub const BOOK_SHA256:&str={id:?};").unwrap();
    writeln!(
        out,
        "pub const KASUGAI_SHA256:Option<&str>={kasugai_digest:?};"
    )
    .unwrap();
    writeln!(out, "pub const ZXCL_SHA256:Option<&str>={zxcl:?};").unwrap();
    writeln!(out, "const TD_SECTIONS:&[(&str,&str)]=&{sections:?};").unwrap();
    fs::write(dir.join("variants.bin"), variants).unwrap();
    fs::write(dir.join("openers.bin"), packed).unwrap();
}
