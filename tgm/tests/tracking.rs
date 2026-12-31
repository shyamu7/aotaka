use std::time::{Duration, Instant};
use tgm::{
    Block, Config, Controls, Mode, Piece, Policy, Position, Style,
    runtime::{Observation, Outcome, Tracking},
};

fn deadline() -> Instant {
    Instant::now() + Duration::from_secs(3)
}

fn start<'a>(s: &'a Position, v: &'a [Block]) -> Tracking<'a> {
    let obs = Observation {
        state: s,
        visible: v,
        held: &[],
    };
    let cfg = Config {
        policy: Policy::Poochy,
        ..Config::default()
    };
    let Outcome::Ready(plan) = Tracking::start(obs, cfg, deadline()).unwrap() else {
        panic!()
    };
    plan
}

#[test]
fn missed_inputs_replace_only_future_frames() {
    for style in [Style::Ars, Style::Srs] {
        let mut s = Position::new(Mode::Shirase, style, 1200);
        s.entry = 6;
        s.controls = Some(Controls::default());
        let v = [Piece::T, Piece::J, Piece::S, Piece::I].map(Block::from);
        let plan = start(&s, &v);
        let original = plan.choice().action.clone();
        let (_, _, frames) = s.play_with_frames(&v, &original).unwrap();
        let entry = plan.pending()[..6].to_vec();
        let Outcome::Ready(plan) = plan.update(&entry, frames[0], deadline()).unwrap() else {
            panic!()
        };
        assert_eq!(plan.choice().action, original);
        assert_eq!(plan.pending()[0].frame, 7);
        let mut actual = entry;
        let mut alternate = original.clone();
        alternate.path.inputs = vec![Default::default(); s.physics().speed.lock as usize];
        if plan.pending()[0].down.is_empty() {
            alternate.path.inputs[0].x = 1;
        }
        let (_, _, poses) = s.play_with_frames(&v, &alternate).unwrap();
        actual.push(s.button_schedule(&v, &alternate).unwrap()[6].clone());
        assert!(!plan.pending()[0].matches(&actual[6]));
        let Outcome::Ready(next) = plan.update(&actual, poses[1], deadline()).unwrap() else {
            panic!()
        };
        assert_ne!(original, next.choice().action);
        let schedule = s.button_schedule(&v, &next.choice().action).unwrap();
        assert_eq!(&schedule[..7], actual);
        assert_eq!(next.pending(), &schedule[7..]);
        assert_eq!(
            s.play(&v, &next.choice().action).unwrap().1,
            next.choice().event
        );
        actual[0].frame = 2;
        assert!(matches!(
            next.update(&actual, poses[1], deadline()).unwrap(),
            Outcome::NoAction
        ));
    }
}

#[test]
fn unexplained_pose_or_expired_deadline_stops_delivery() {
    let mut s = Position::new(Mode::TiMaster, Style::Ars, 0);
    s.controls = Some(Controls::default());
    let v = [Piece::T, Piece::L, Piece::J, Piece::I].map(Block::from);
    let plan = start(&s, &v);
    let mut pose = s.play_with_frames(&v, &plan.choice().action).unwrap().2[0];
    pose.cells[0].0 += 1;
    assert!(matches!(
        plan.update(&[], pose, deadline()).unwrap(),
        Outcome::NoAction
    ));
    assert!(matches!(
        start(&s, &v).update(&[], pose, Instant::now()).unwrap(),
        Outcome::Late
    ));
}

#[test]
fn zero_entry_does_not_repress_a_held_drop() {
    let mut s = Position::new(Mode::Shirase, Style::Srs, 0);
    s.controls = Some(Controls::default());
    s.board = tgm::Board([3, 3, 3, 3, 0, 0, 3, 3, 3, 3]);
    let v = [Piece::O.into()];
    let obs = Observation {
        state: &s,
        visible: &v,
        held: &[tgm::Button::Up],
    };
    let cfg = Config {
        depth: 1,
        ..Config::default()
    };
    let action = tgm::suggest(&s, &v, cfg).unwrap().unwrap().action;
    assert_eq!(action.path.inputs[0].drop, tgm::Drop::Up);
    assert!(matches!(
        Tracking::start(obs, cfg, deadline()).unwrap(),
        Outcome::NoAction
    ));
}

#[test]
fn missed_hard_drop_replans_from_the_unlocked_piece() {
    let mut s = Position::new(Mode::Shirase, Style::Srs, 1200);
    s.controls = Some(Controls::default());
    s.board = tgm::Board([3, 3, 3, 3, 0, 0, 3, 3, 3, 3]);
    let v = [Piece::O.into()];
    let initial = start(&s, &v);
    assert_eq!(initial.pending().len(), 1);
    let mut idle = initial.choice().action.clone();
    idle.path.inputs = vec![Default::default(); s.physics().speed.lock as usize];
    let pose = s.play_with_frames(&v, &idle).unwrap().2[1];
    let history = [tgm::ButtonFrame {
        frame: 1,
        down: vec![],
    }];
    let Outcome::Ready(next) = initial.update(&history, pose, deadline()).unwrap() else {
        panic!()
    };
    assert_eq!(next.pending()[0].frame, 2);
    assert_eq!(next.choice().event.lines, 2);
    assert_eq!(next.choice().action.path.inputs[0], Default::default());
}
