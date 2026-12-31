//! Compare held direction samples eligible for DAS in the two Nullpo rules.
//! No inference about when the game actually starts repeating a direction.
use tgm::replay::Trace;

fn windows(clear: u8, are: u8, neutral: u8) -> (u8, u8) {
    // Classic3 excludes line clear and the final ARE sample. StandardGIZA
    // enables both. Count only the portion after the observed neutral prefix.
    let classic = are
        .saturating_sub(1)
        .saturating_sub(neutral.saturating_sub(clear));
    let standard = (clear + are).saturating_sub(neutral);
    (classic, standard)
}

fn main() -> Result<(), String> {
    let trace: Trace =
        serde_json::from_reader(std::io::stdin().lock()).map_err(|e| e.to_string())?;
    trace.verify()?;
    let mut state = trace.initial_position()?;
    let mut clear = 0;
    let mut held = 0;
    let mut different = 0;
    let mut classic = 0usize;
    let mut standard = 0usize;
    for turn in &trace.turns {
        let chord = turn.action.path.entry;
        if chord.x != 0 {
            let neutral = state.controls.ok_or("missing controls")?.lead + chord.late;
            let (a, b) = windows(clear, state.entry - clear, neutral);
            held += 1;
            different += usize::from(a != b);
            classic += usize::from(a);
            standard += usize::from(b);
        }
        let (after, event) = state.play(&turn.visible, &turn.action)?;
        clear = if event.lines == 0 {
            0
        } else {
            state.physics().speed.clear.min(after.entry)
        };
        state = after;
    }
    println!(
        "horizontal_entries={held} different_windows={different} classic3_samples={classic} standard_giza_samples={standard}"
    );
    Ok(())
}

#[test]
fn one_frame_are_and_delayed_press() {
    assert_eq!(windows(3, 1, 1), (0, 3));
    assert_eq!(windows(3, 5, 4), (3, 4));
    assert_eq!(windows(0, 6, 1), (4, 5));
    assert_eq!(windows(0, 0, 0), (0, 0));
}
