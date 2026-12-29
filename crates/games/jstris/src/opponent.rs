//! Local TBP child process. The arena remains authoritative on reachability.
use crate::{Board, Piece, decision::Input, rules::Chain, supply::Bag, tbp};
use serde_json::{Value, json};
use std::{
    thread,
    time::{Duration, Instant},
};
use tetrisbot_protocol_tbp::Client;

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

pub(crate) struct Opponent {
    client: Client,
    ready_at: Option<Instant>,
    last_was_start: bool,
    pub window: Option<Duration>,
    // From the final preview write to P1 returning, to requesting P2's
    // suggestion, and from that request to receiving its JSON. No CPU claims.
    timings: Vec<[u64; 3]>,
    last: Option<(Value, Board, usize)>,
    pub name: String,
    pub resets: usize,
}

impl Opponent {
    pub fn launch(path: &str) -> Result<Self, String> {
        let client =
            Client::launch_with(path, json!({"type":"rules","randomizer":"seven_bag"}), &[])?;
        Ok(Self {
            name: client.name.clone(),
            client,
            last: None,
            ready_at: None,
            last_was_start: true,
            window: None,
            timings: vec![],
            resets: 0,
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
        if let Some((action, predicted, consumed)) = self.last.take() {
            if predicted == *board {
                self.client.send(json!({"type":"play","move":action}))?;
                for p in &queue[6 - consumed..] {
                    self.client
                        .send(json!({"type":"new_piece","piece":format!("{p:?}")}))?;
                }
                self.last_was_start = false;
                self.ready_at = Some(Instant::now());
                return Ok(());
            }
            // A garbage insertion has no incremental representation in MVP.
            self.client.send(json!({"type":"stop"}))?;
            self.resets += 1;
        }
        self.client
            .send(start_message(queue, held, bag, chain, rows)?)?;
        self.last_was_start = true;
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
        self.client.send(json!({"type":"suggest"}))?;
        let response = self.client.recv("suggestion")?;
        if self.window.is_some() {
            self.timings.push([
                elapsed.as_micros() as u64,
                (request - ready).as_micros() as u64,
                request.elapsed().as_micros() as u64,
            ]);
        }
        let moves = response["moves"].as_array().ok_or("TBP 缺失候选")?;
        for mv in moves {
            if let Some(action) = tbp::decode(mv, board, &queue, held) {
                let swap = action.starts_with('S');
                let piece = if swap {
                    held.unwrap_or(queue[1])
                } else {
                    queue[0]
                };
                let mut predicted = *board;
                let lock =
                    crate::moves::replay(board, piece, &action[1..]).ok_or("候选路径不可重放")?;
                predicted.lock(&lock);
                self.last = Some((
                    mv.clone(),
                    predicted,
                    1 + usize::from(swap && held.is_none()),
                ));
                return Ok(Some(Input::decode(action)?));
            }
        }
        // TBP MVP defines an empty or entirely illegal suggestion as forfeiture.
        eprintln!("{} 无可用候选 {moves:?}", self.name);
        Ok(None)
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
