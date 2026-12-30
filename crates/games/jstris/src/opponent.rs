//! Local TBP child process. The arena remains authoritative on reachability.
use crate::{Board, Piece, decision::Input, moves, rules::Chain, supply::Bag};
use aotaka_engine::debug;
use aotaka_protocol_tbp::{self as tbp, Client, Validation};
use serde_json::{Value, json};
use std::{
    thread,
    time::{Duration, Instant},
};

// TBP describes the unordered remainder *after* the visible preview. This
// order is fixed by Piece, not the order in which the supply will deliver it.
fn randomizer(bag: Bag) -> Result<Value, String> {
    let remaining = bag.draws().map(|p| format!("{p:?}")).collect::<Vec<_>>();
    if remaining.is_empty() {
        return Err("缺少可推断的 7-bag 状态".into());
    }
    Ok(json!({"type":"seven_bag","bag_state":remaining}))
}

/// The offline position exporter and live TBP resync expose exactly the
/// same fields. Neither can serialize the future queue or garbage stream.
pub(crate) fn start_message(
    queue: [Piece; 6],
    held: Option<Piece>,
    bag: Bag,
    chain: Chain,
    rows: &[[Option<char>; 10]],
) -> Result<Value, String> {
    let name = |p: Piece| format!("{p:?}");
    Ok(
        json!({"type":"start","queue":queue.map(name),"hold":held.map(name),
        "combo":chain.streak,"back_to_back":chain.b2b,"board":rows,
        "randomizer":randomizer(bag)?}),
    )
}

struct Prediction {
    action: Value,
    board: Board,
    suffix: Vec<Piece>,
    held: Option<Piece>,
    bag: Bag,
    chain: Chain,
}
impl Prediction {
    fn matches(
        &self,
        board: &Board,
        queue: &[Piece; 6],
        held: Option<Piece>,
        bag: Bag,
        chain: Chain,
    ) -> bool {
        if &self.board != board
            || self.held != held
            || self.chain != chain
            || !queue.starts_with(&self.suffix)
        {
            return false;
        }
        let mut expected = self.bag;
        for &piece in &queue[self.suffix.len()..] {
            expected.reveal(piece)
        }
        expected == bag
    }
}

// Reuse each legal move set only within a single, immutable observation.
struct Verification<'a> {
    board: &'a Board,
    queue: [Piece; 6],
    held: Option<Piece>,
    routes: [Option<Vec<moves::Landing>>; 2],
}
impl Verification<'_> {
    fn check(&mut self, mv: &Value) -> Result<(Input, bool), &'static str> {
        let t = tbp::target(mv).ok_or("invalid target")?;
        let hold = tbp::hold_for(mv, t.piece, &self.queue, self.held)?;
        if !moves::can_spawn(self.board, self.queue[0]) {
            return Err("blocked spawn");
        }
        let routes = self.routes[usize::from(hold)]
            .get_or_insert_with(|| moves::Rotations::Quarter.generate(self.board, t.piece));
        let mut cells = routes.iter().filter(|m| m.cells == t.cells).peekable();
        if cells.peek().is_none() {
            return Err("unreachable target");
        }
        let m = cells.find(|m| m.spin == t.spin).ok_or("spin mismatch")?;
        let replay = moves::replay(self.board, t.piece, &m.path).ok_or("invalid input")?;
        if replay.cells != t.cells || replay.spin != t.spin {
            return Err("replay mismatch");
        }
        Ok((
            Input {
                hold,
                path: m.path.clone(),
            },
            false,
        ))
    }
}

struct Prepared {
    board: Board,
    queue: [Piece; 6],
    held: Option<Piece>,
    bag: Bag,
    chain: Chain,
}

pub(crate) struct Opponent {
    client: Client,
    ready_at: Option<Instant>,
    last_was_start: bool,
    pub window: Option<Duration>,
    // From the final preview write to P1 returning, to requesting P2's
    // suggestion, and from that request to receiving its JSON. No CPU claims.
    timings: Vec<[u64; 3]>,
    last: Option<Prediction>,
    state: Option<Prepared>,
    pub name: String,
    pub resets: usize,
    requests: u64,
}

impl Opponent {
    pub fn launch(path: &str) -> Result<Self, String> {
        let client = Client::launch_traced(
            path,
            json!({"type":"rules","randomizer":"seven_bag"}),
            &[],
            debug::enabled().then_some(debug::event),
        )?;
        Ok(Self {
            name: client.name.clone(),
            client,
            last: None,
            state: None,
            ready_at: None,
            last_was_start: true,
            window: None,
            timings: vec![],
            resets: 0,
            requests: 0,
        })
    }

    pub fn prepare(
        &mut self,
        board: &Board,
        queue: [Piece; 6],
        held: Option<Piece>,
        bag: Bag,
        chain: Chain,
        rows: &[[Option<char>; 10]],
    ) -> Result<(), String> {
        let before = self.client.restarted;
        let update = match self.last.take() {
            Some(prediction) if prediction.matches(board, &queue, held, bag, chain) => {
                tbp::SyncPosition::Advance {
                    movement: prediction.action,
                    draws: queue[prediction.suffix.len()..].to_vec(),
                }
            }
            Some(_) => {
                self.resets += 1;
                tbp::SyncPosition::Reset
            }
            None => tbp::SyncPosition::Start,
        };
        self.last_was_start = !matches!(update, tbp::SyncPosition::Advance { .. });
        self.client
            .synchronize(start_message(queue, held, bag, chain, rows)?, update)?;
        if self.client.restarted != before {
            self.last_was_start = true;
            self.resets += 1
        }
        self.state = Some(Prepared {
            board: *board,
            queue,
            held,
            bag,
            chain,
        });
        self.ready_at = Some(Instant::now());
        Ok(())
    }

    pub fn deadline(&self) -> Option<Instant> {
        Some(self.ready_at? + self.window?)
    }

    pub fn report_window(&self) {
        if let Some(budget) = self.window
            && !self.timings.is_empty()
        {
            eprintln!(
                "{}",
                timing_summary(&self.timings, budget.as_micros() as u64)
            );
        }
    }

    pub fn choose(
        &mut self,
        board: &Board,
        queue: [Piece; 6],
        held: Option<Piece>,
    ) -> Result<Option<Input>, String> {
        // Background-search engines need a scheduling window after start/play.
        let ready = self.ready_at.take().ok_or("未同步 TBP")?;
        let Prepared {
            board: prepared,
            queue: preview,
            held: reserve,
            bag,
            mut chain,
        } = self.state.take().ok_or("未同步 TBP")?;
        if prepared != *board || preview != queue || reserve != held {
            return Err("TBP observation changed after prepare".into());
        }
        let elapsed = ready.elapsed();
        // A full restart discards the search tree. Give the worker time to
        // expand a fresh root before its first suggestion.
        let window = self
            .window
            .unwrap_or_else(|| Duration::from_millis(if self.last_was_start { 30 } else { 3 }));
        if self.window.is_some() {
            wait_for_request(ready + window);
        } else if elapsed < window {
            thread::sleep(window - elapsed);
        }
        let request = Instant::now();
        let restarted = self.client.restarted;
        let response = self.client.suggest()?;
        self.resets += usize::from(self.client.restarted != restarted);
        if self.window.is_some() {
            self.timings.push([
                elapsed.as_micros() as u64,
                (request - ready).as_micros() as u64,
                request.elapsed().as_micros() as u64,
            ]);
        }
        self.requests += 1;
        let choices = response["moves"].as_array();
        let moves = choices.map_or(&[][..], Vec::as_slice);
        let rejected = |count: usize, audit: Value| {
            if !debug::enabled() {
                return;
            }
            let candidates: Vec<_> = moves.iter().take(count.min(8)).map(|m|{
                let loc=&m["location"];
                let piece=loc["type"].as_str().filter(|v|v.len()==1 && "IJLOSTZ".contains(v));
                let orientation=loc["orientation"].as_str().filter(|v|matches!(*v,"north"|"south"|"east"|"west"));
                json!({"piece":piece,"orientation":orientation,"x":loc["x"].as_i64(),"y":loc["y"].as_i64(),
                       "geometry":aotaka_protocol_tbp::target(m).is_some()})
            }).collect();
            debug::event(
                "invalid_suggestion",
                json!({"rules":"jstris","seat":1,"ply":self.requests,
                "board":board.0,"visible":queue.map(|p|format!("{p:?}")),"hold":held.map(|p|format!("{p:?}")),
                "rejected":count,"candidate_audit":audit,"candidate_count":moves.len(),"candidates":candidates,
                "root_visits":response["move_info"]["root_visits"].as_u64(),
                "nodes":response["move_info"]["nodes"].as_u64(),"missing":choices.is_none()}),
            );
        };
        let mode = self.client.validation();
        let mut check = Verification {
            board,
            queue,
            held,
            routes: [None, None],
        };
        let batch = tbp::verify_candidates(moves, mode, |mv| check.check(mv))
            .inspect_err(|_| rejected(moves.len(), json!({"reason":"candidate limit exceeded"})))?;
        if choices.is_none() || moves.is_empty() || !batch.rejected.is_empty() {
            rejected(batch.rejected.len(), batch.audit())
        } else if mode != Validation::First && debug::enabled() {
            debug::event(
                "candidate_audit",
                json!({"rules":"jstris","ply":self.requests,"candidate_audit":batch.audit()}),
            )
        }
        choices.ok_or("TBP 缺失候选")?;
        let Some(choice) = batch.selected()? else {
            eprintln!("TBP 无可用候选，共 {} 项", moves.len());
            return Ok(None);
        };
        let input = choice.input.clone();
        let piece = if input.hold {
            held.unwrap_or(queue[1])
        } else {
            queue[0]
        };
        let mut predicted = *board;
        let lock = moves::replay(board, piece, &input.path).ok_or("候选路径不可重放")?;
        let lines = predicted.judge(&lock).map_err(|_| "候选锁定失败")?;
        chain.score(lines, lock.spin, predicted == Board::default());
        let used = 1 + usize::from(input.hold && held.is_none());
        self.last = Some(Prediction {
            action: moves[choice.rank].clone(),
            board: predicted,
            suffix: queue[used..].to_vec(),
            held: if input.hold { Some(queue[0]) } else { held },
            bag,
            chain,
        });
        Ok(Some(input))
    }
}

// A single long sleep can overshoot a 50 ms suggestion window by 10 ms.
// Keep some slack for wake-up latency and re-read the same absolute deadline.
// Short final waits still sleep, leaving the CPU available to the opponent.
fn request_sleep(left: Duration) -> Duration {
    if left > Duration::from_micros(500) {
        left - left / 3
    } else {
        left
    }
}

fn wait_for_request(deadline: Instant) {
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return;
        }
        thread::sleep(request_sleep(left));
    }
}

fn timing_summary(rows: &[[u64; 3]], budget: u64) -> String {
    use std::fmt::Write;
    let n = rows.len();
    let mut text = format!(
        "tbp_clock samples={n} local_late={} request_extra_1ms={}",
        rows.iter().filter(|r| r[0] >= budget).count(),
        rows.iter().filter(|r| r[1] >= budget + 1000).count(),
    );
    for (i, name) in ["local", "request", "response"].into_iter().enumerate() {
        let mut times: Vec<_> = rows.iter().map(|r| r[i]).collect();
        times.sort_unstable();
        let q = |p| times[(p * n - 1) / 100];
        write!(
            text,
            " {name}_p50_us={} {name}_p95_us={} {name}_p99_us={} {name}_us={}",
            q(50),
            q(95),
            q(99),
            times.iter().sum::<u64>()
        )
        .unwrap();
    }
    text
}

#[test]
fn common_window_rechecks_the_deadline_after_slow_wakeups() {
    // Model a timer that consistently wakes 25% late. Do not rely on
    // scheduling precision of the host executing the unit tests.
    for ms in [1, 25, 50, 200, 180_000] {
        let window = Duration::from_millis(ms);
        let mut waited = Duration::ZERO;
        let mut sleeps = 0;
        while waited < window {
            let chunk = request_sleep(window - waited);
            assert!(!chunk.is_zero() && chunk <= window - waited);
            waited += chunk + chunk / 4;
            sleeps += 1;
            assert!(sleeps <= 20);
        }
        assert!(waited - window <= Duration::from_micros(125));
    }
    let deadline = Instant::now() + Duration::from_millis(2);
    wait_for_request(deadline);
    assert!(Instant::now() >= deadline);
    wait_for_request(deadline);
}

#[test]
fn common_window_keeps_request_jitter_separate_from_reply_latency() {
    let stats = timing_summary(
        &[[50101, 50103, 900], [43000, 51000, 40], [19000, 50999, 77]],
        50000,
    );
    assert!(stats.starts_with("tbp_clock samples=3 local_late=1 request_extra_1ms=1 "));
    assert!(stats.contains("local_p50_us=43000 local_p95_us=50101"));
    assert!(stats.contains("request_p50_us=50999 request_p95_us=51000"));
    assert!(
        stats.ends_with(
            "response_p50_us=77 response_p95_us=900 response_p99_us=900 response_us=1017"
        )
    );
}

#[test]
fn randomizer_after_preview_and_hold_resync() {
    use crate::supply::Supply;
    let start = Supply::new(42);
    let remaining = randomizer(start.bag).unwrap();
    assert_eq!(remaining["type"], "seven_bag");
    let last = start.bag.forced().unwrap();
    assert!(!start.visible().contains(&last));
    assert_eq!(remaining["bag_state"], json!([format!("{last:?}")]));
    let mut normal = start.clone();
    normal.take(false);
    let mut full = json!(["I", "O", "T", "S", "Z", "J", "L"]);
    assert_eq!(randomizer(normal.bag).unwrap()["bag_state"], full);
    let mut swapped = start;
    swapped.take(true);
    let revealed = format!("{:?}", swapped.visible()[5]);
    full.as_array_mut().unwrap().retain(|p| p != &revealed);
    assert_eq!(randomizer(swapped.bag).unwrap()["bag_state"], full);
    assert!(randomizer(Bag::default()).is_err());
}

#[test]
fn legal_witness_uses_explicit_hold_and_reports_all_bad_ranks() {
    use Piece::*;
    let board = Board::default();
    let mut check = Verification {
        board: &board,
        queue: [T, T, I, J, Z, L],
        held: None,
        routes: [None, None],
    };
    let shape = moves::Rotations::Quarter.generate(&board, T).remove(0);
    let plain = tbp::encode(T, &shape);
    let mut swapped = plain.clone();
    swapped["hold"] = json!(true);
    let mut wrong = plain.clone();
    wrong["hold"] = json!("true");
    let moves = [plain.clone(), wrong, swapped, plain];
    let all = tbp::verify_candidates(&moves, Validation::All, |m| check.check(m)).unwrap();
    assert_eq!(all.rejected, [(1, "invalid hold"), (3, "duplicate input")]);
    assert!(!all.accepted[0].input.hold);
    assert!(all.accepted[1].input.hold);
    assert_eq!(all.accepted[0].input.path, all.accepted[1].input.path);
    let strict = tbp::verify_candidates(&moves, Validation::Strict, |m| check.check(m)).unwrap();
    assert!(strict.selected().is_err());
}
#[test]
fn incremental_sync_checks_more_than_the_board() {
    use crate::supply::Supply;
    for swap in [false, true] {
        let mut supply = Supply::new(42);
        let before = supply.visible();
        let chain = Chain::default();
        let board = Board::default();
        let expected = Prediction {
            action: Value::Null,
            board,
            suffix: before[1 + usize::from(swap)..].to_vec(),
            held: swap.then_some(before[0]),
            bag: supply.bag,
            chain,
        };
        supply.take(swap);
        let q = supply.visible();
        assert!(expected.matches(&board, &q, supply.held, supply.bag, chain));
        assert!(!expected.matches(&board, &q, Some(before[1]), supply.bag, chain));
        assert!(!expected.matches(&board, &q, supply.held, Bag::default(), chain));
        assert!(!expected.matches(
            &board,
            &q,
            supply.held,
            supply.bag,
            Chain {
                streak: 1,
                b2b: false
            }
        ));
        let mut reordered = q;
        reordered.swap(0, 1);
        assert!(!expected.matches(&board, &reordered, supply.held, supply.bag, chain));
    }
}
