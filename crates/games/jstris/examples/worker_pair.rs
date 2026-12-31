//! Replay-verified, equal-cadence browser strategy comparison. Run from workspace root.
use aotaka_jstris::{
    Board, Budget, Cadence, Input, Jstris, Observation, View, arena,
    engine::{Bot, Decision},
    moves,
};
use aotaka_protocol_tbp::{Client, hold_for, target};
use serde_json::{Value, json};
use std::{fs::File, io::Write, time::Instant};

struct Worker {
    client: Client,
    label: &'static str,
    expected: Option<Board>,
    draws: usize,
    locks: u32,
    garbage: Vec<bool>,
}

fn snapshot(v: &View, garbage: &[bool]) -> Value {
    let board: Vec<_> = (0..40)
        .map(|y| {
            let cell = if garbage.get(y) == Some(&true) {
                "G"
            } else {
                "T"
            };
            (0..10)
                .map(|x| v.board.occupied(x, y).then_some(cell))
                .collect::<Vec<_>>()
        })
        .collect();
    json!({"board":board,"queue":v.queue.map(|p|format!("{p:?}")),
        "hold":v.held.map(|p|format!("{p:?}")),"combo":v.chain.streak,
        "back_to_back":v.chain.b2b,"tm_due":v.due(),"tm_packets":v.packets,
        "tm_delayed":v.delayed,"tm_period_ms":333})
}

impl Worker {
    fn launch(spin: bool) -> Result<Self, String> {
        let label = if spin { "spin_max" } else { "adaptive_max" };
        let mut args = vec!["browser/test-adaptive.cjs", "--tbp"];
        if spin {
            args.push("--spin");
        }
        let client = Client::launch_with(
            "node",
            json!({"type":"rules","randomizer":"seven_bag"}),
            &args,
        )?;
        Ok(Self {
            client,
            label,
            expected: None,
            locks: 0,
            draws: 0,
            garbage: vec![false; 40],
        })
    }
    fn sync(&mut self, v: &View) -> Result<(), String> {
        if self.expected == Some(v.board) {
            for p in &v.queue[6 - self.draws..] {
                self.client
                    .send(json!({"type":"new_piece","piece":format!("{p:?}")}))?;
            }
            return Ok(());
        }
        if let Some(b) = self.expected {
            // The only unmodelled operation between two locks is garbage rise.
            let rise = (1..=40)
                .find(|&n| (0..10).all(|x| v.board.0[x] >> n == b.0[x]))
                .ok_or("board diverged from legal lock")?;
            self.garbage.rotate_right(rise);
            self.garbage[..rise].fill(true);
        }
        let mut start = snapshot(v, &self.garbage);
        start["type"] = json!("start");
        start["tm_lock_index"] = json!(self.locks + 1);
        start["randomizer"] = json!({"type":"seven_bag","bag_state":v.bag.draws().map(|p|format!("{p:?}")).collect::<Vec<_>>()});
        self.client.send(start)
    }
    fn accept(&mut self, v: &View, mv: &Value) -> Result<Input, String> {
        let shape = target(mv).ok_or("bad target")?;
        let hold = hold_for(mv, shape.piece, &v.queue, v.held)?;
        let landing = moves::generate(&v.board, shape.piece)
            .into_iter()
            .find(|m| m.cells == shape.cells && m.spin == shape.spin)
            .ok_or("unreachable suggestion")?;
        let mut board = v.board;
        let cleared = board.lock_rows(&landing.cells);
        for y in (0..40).rev().filter(|y| cleared & (1 << y) != 0) {
            self.garbage.remove(y);
            self.garbage.push(false);
        }
        self.expected = Some(board);
        self.draws = 1 + usize::from(hold && v.held.is_none());
        self.locks += 1;
        self.client.send(json!({"type":"play","move":mv}))?;
        Ok(Input {
            hold,
            path: landing.path,
        })
    }
}
impl Bot<Jstris> for Worker {
    fn name(&self) -> &str {
        self.label
    }
    fn decide(&mut self, obs: Observation, _: Budget) -> Result<Decision<Jstris>, String> {
        let v = &obs.me;
        self.sync(v)?;
        let enemy = obs.opponent.as_ref().map(|e| snapshot(e, &[]));
        let began = Instant::now();
        self.client.send(
            json!({"type":"suggest","tm_due":v.due(),"tm_packets":v.packets,
            "tm_delayed":v.delayed,"tm_enemy":enemy}),
        )?;
        let reply = self.client.recv("suggestion")?;
        let us = began.elapsed().as_micros();
        let info = &reply["move_info"];
        let plan = self.accept(v, &reply["moves"][0])?;
        eprintln!(
            "{} {} {} {} {}",
            self.label, self.locks, us, info["workers"], info["plan"]
        );
        Ok(Decision {
            plan: Some(plan),
            diagnostics: Default::default(),
            analysis: (),
        })
    }
}
fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let seed = args.next().and_then(|s| s.parse().ok()).ok_or("seed")?;
    let prefix = args.next().ok_or("output prefix")?;
    for swap in [false, true] {
        let mut file = File::create_new(format!("{prefix}-{}.tmr", u8::from(swap)))
            .map_err(|e| e.to_string())?;
        let (mut a, mut b) = (Worker::launch(swap)?, Worker::launch(!swap)?);
        let seats = [&mut a, &mut b].map(|w| arena::Seat {
            bot: w,
            budget: Budget::Policy,
            visibility: arena::Visibility::Both,
        });
        let config = arena::MatchConfig {
            periods: [Cadence::from_pps(3.0)?; 2],
            ..Default::default()
        };
        let result = arena::Match::new(seed, config, seats)?.finish()?;
        arena::verify(&result.log, None)?;
        file.write_all(result.log.as_bytes())
            .map_err(|e| e.to_string())?;
        println!("P1={} {}", a.label, result.summary);
    }
    Ok(())
}
