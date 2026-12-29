//! Offline export only. The shipping engine has no fixtures or UI dependency.
use super::*;
use crate::supply::Supply;

fn opening(seed: u64) -> Scenario {
    let mut supply = Supply::new(seed);
    Scenario {
        board: Board::default(),
        held: None,
        queue: (0..42).map(|_| supply.take(false)).collect(),
        locks: 35,
        chain: Chain::default(),
        opening: true,
    }
}

fn export(id: &str, scenario: &Scenario, style: Style, seed: Option<u64>) {
    export_with_packet(id, scenario, style, seed, None)
}

fn export_with_packet(
    id: &str,
    scenario: &Scenario,
    style: Style,
    seed: Option<u64>,
    packet: Option<u8>,
) {
    for mirrored in [false, true] {
        for mode in [style, Style::Power] {
            let mut frames = vec![];
            scenario.replay(mode, mirrored, Some(&mut frames), packet);
            println!(
                "ATLAS {}",
                json!({
                    "id":id, "seed":seed, "packet":packet, "mirror":mirrored, "style":format!("{mode:?}"), "frames":frames
                })
            );
        }
    }
}

#[test]
#[ignore = "export verified examples for browser/patterns.py"]
fn export_atlas() {
    for c in cases() {
        export(&format!("{:?}", c.setup), &c.scenario(0), Style::Spin, None);
    }
    export("Icly", &icly(), Style::Spin, None);
    export("Syakegohan", &syakegohan(), Style::Spin, None);
    export("KazuTuck", &kazu_tuck(), Style::Spin, None);
    export("Kazu", &kazu(), Style::Spin, None);
    export_with_packet("KazuRush", &kazu(), Style::Spin, None, Some(6));
    export(
        "FourWide",
        &Scenario {
            board: Board([255, 255, 255, 31, 31, 31, 15, 255, 255, 240]),
            held: None,
            queue: vec![L, J, S, Z, I, T, O, J, L, Z, T, S, I],
            locks: 5,
            chain: Chain {
                streak: 4,
                b2b: false,
            },
            opening: false,
        },
        Style::Spin,
        None,
    );
    for (id, seed, style) in [
        ("Stray", 313012, Style::Tdpc),
        ("Honey", 313065, Style::Tdpc),
        ("HoneyTuck", 313003, Style::Tdpc),
        ("Sdpc", 307007, Style::Spin),
        ("Tki", 307004, Style::Spin),
        ("Fast", 307000, Style::Spin),
        ("Mko", 307045, Style::Spin),
        ("Castle", 307026, Style::Spin),
        ("Lst", 307080, Style::Spin),
    ] {
        export(id, &opening(seed), style, Some(seed));
    }
}
