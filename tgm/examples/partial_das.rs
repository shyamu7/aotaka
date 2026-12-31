//! Development fixtures. Timings cover enumeration only, not verification.
use std::{collections::BTreeMap, time::Instant};
use tgm::{Board, Controls, Lock, Mode, Motion, Path, Piece, Position, Spin, Style};

type Targets = BTreeMap<([(u8, u8); 4], Spin), u16>;

fn verify(m: &Motion, paths: &[(Lock, Path)]) -> Targets {
    let mut targets = Targets::new();
    for (l, p) in paths {
        assert_eq!(m.replay(p), Ok(*l));
        let mut cells = l.cells;
        cells.sort_unstable();
        assert!(targets.insert((cells, l.spin), l.active).is_none());
    }
    targets
}

fn measure(m: &Motion, skip: u8, arm: usize) -> Result<(Targets, u128, usize, usize), String> {
    let start = Instant::now();
    let paths = match arm {
        0 => m.landings(),
        1 => m.partial_landings(skip, false)?,
        _ => m.partial_landings(skip, true)?,
    };
    let ns = start.elapsed().as_nanos();
    let targets = verify(m, &paths);
    let mut charged = 0;
    let mut changed = 0;
    for (l, mut p) in paths {
        if p.entry.x == 0 {
            continue;
        }
        charged += 1;
        p.entry.late += 1;
        changed += usize::from(m.replay(&p) != Ok(l));
    }
    Ok((targets, ns, charged, changed))
}

fn compare(m: &Motion, skip: u8, id: &str, offset: usize) -> Result<(), String> {
    let mut results = Vec::new();
    for i in 0..3 {
        let arm = (offset + i) % 3;
        results.push((arm, measure(m, skip, arm)?));
    }
    results.sort_by_key(|v| v.0);
    let base = &results[0].1.0;
    for (arm, (t, ns, charged, changed)) in &results {
        let shared: Vec<_> = t
            .iter()
            .filter_map(|(k, v)| base.get(k).map(|b| (*b, *v)))
            .collect();
        let saved: i32 = shared
            .iter()
            .map(|&(b, v)| i32::from(b) - i32::from(v))
            .sum();
        let faster = shared.iter().filter(|(b, v)| v < b).count();
        let slower = shared.iter().filter(|(b, v)| v > b).count();
        let frames: u32 = t.values().copied().map(u32::from).sum();
        println!(
            "{id},{arm},{},{},{},{faster},{slower},{saved},{frames},{charged},{changed},{ns}",
            t.len(),
            t.len() - shared.len(),
            base.len() - shared.len()
        );
    }
    Ok(())
}

fn cases(mode: Mode, style: Style, level: u16, cools: u8, case: usize) -> Result<(), String> {
    let mut s = Position::new(mode, style, level);
    s.ti.cools = cools;
    s.controls = Some(Controls::default());
    let speed = s.physics().speed;
    s.entry = if case == 0 {
        speed.are
    } else {
        speed.clear + speed.line_are
    };
    let skip = if case == 2 { speed.clear } else { 0 };
    // Apply the same unavailable prefix to R14 too, so both arms have
    // identical opportunities to charge during line clears.
    s.controls = Some(Controls {
        lead: skip.max(1),
        ..Default::default()
    });
    for i in 0..24usize {
        s.board = Board(std::array::from_fn(|x| {
            (1u64 << ((i * (x + 3) + x * x * (i % 5)) % 7)) - 1
        }));
        s.board.0[i % 10] = 0;
        for piece in [
            Piece::I,
            Piece::O,
            Piece::T,
            Piece::S,
            Piece::Z,
            Piece::J,
            Piece::L,
        ] {
            let m = Motion::new(&s.board, piece.into(), s.physics());
            let id = format!("{mode:?},{style:?},{level},{cools},{case},{i},{piece:?}");
            compare(&m, skip, &id, i)?;
        }
    }
    Ok(())
}

fn main() -> Result<(), String> {
    println!(
        "mode,style,level,cools,window,board,piece,arm,locks,added,lost,faster,slower,saved,active,charged,changed,ns"
    );
    for style in [Style::Ars, Style::Srs] {
        for (mode, level, cools) in [
            (Mode::TiMaster, 900, 1),
            (Mode::TiMaster, 900, 3),
            (Mode::Shirase, 300, 0),
            (Mode::Shirase, 1200, 0),
            (Mode::Shirase, 1300, 0),
        ] {
            for case in 0..3 {
                cases(mode, style, level, cools, case)?;
            }
        }
    }
    Ok(())
}
