//! Local TBP child process. The arena remains authoritative on reachability.
use crate::{Board, Piece, rules::Chain, tbp};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

pub(crate) struct Opponent {
    child: Child,
    replies: Receiver<String>,
    ready_at: Option<Instant>,
    last_was_start: bool,
    pub window: Option<Duration>,
    last: Option<(Value, Board, usize)>,
    pub name: String,
    pub resets: usize,
}

impl Opponent {
    pub fn launch(path: &str) -> Result<Self, String> {
        let mut cmd = Command::new(path);
        if path == "self" {
            cmd = Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
            cmd.arg("tbp");
        }
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| format!("无法启动 {path}: {e}"))?;
        let stdout = child.stdout.take().unwrap();
        let (tx, replies) = mpsc::sync_channel(16);
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut bot = Self {
            child,
            replies,
            last: None,
            ready_at: None,
            last_was_start: true,
            window: None,
            name: String::new(),
            resets: 0,
        };
        let info = bot.recv("info")?;
        bot.name = format!(
            "{} {}",
            info["name"].as_str().unwrap_or("?"),
            info["version"].as_str().unwrap_or("?")
        );
        bot.send(json!({"type":"rules"}))?;
        bot.recv("ready")?;
        Ok(bot)
    }

    fn recv(&self, expected: &str) -> Result<Value, String> {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let text = self
                .replies
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .map_err(|e| format!("等待 TBP {expected}: {e}"))?;
            let msg: Value = serde_json::from_str(&text).map_err(|e| format!("TBP JSON: {e}"))?;
            if msg["type"] == expected {
                return Ok(msg);
            }
            if msg["type"] == "error" || Instant::now() >= deadline {
                return Err(format!("TBP {msg}"));
            }
        }
    }

    fn send(&mut self, value: Value) -> Result<(), String> {
        let pipe = self.child.stdin.as_mut().unwrap();
        writeln!(pipe, "{value}")
            .and_then(|_| pipe.flush())
            .map_err(|e| format!("TBP 写入失败 {e}"))
    }

    pub fn prepare(
        &mut self,
        board: &Board,
        queue: [Piece; 6],
        held: Option<Piece>,
        chain: Chain,
        rows: &[[Option<char>; 10]],
    ) -> Result<(), String> {
        let name = |p: Piece| format!("{p:?}");
        if let Some((action, predicted, consumed)) = self.last.take() {
            if predicted == *board {
                self.send(json!({"type":"play","move":action}))?;
                for p in &queue[6 - consumed..] {
                    self.send(json!({"type":"new_piece","piece":name(*p)}))?;
                }
                self.last_was_start = false;
                self.ready_at = Some(Instant::now());
                return Ok(());
            }
            // A garbage insertion has no incremental representation in MVP.
            self.send(json!({"type":"stop"}))?;
            self.resets += 1;
        }
        self.send(
            json!({"type":"start","queue":queue.map(name),"hold":held.map(name),
            "combo":chain.streak,"back_to_back":chain.b2b,"board":rows}),
        )?;
        self.last_was_start = true;
        self.ready_at = Some(Instant::now());
        Ok(())
    }

    pub fn deadline(&self) -> Option<Instant> {
        Some(self.ready_at? + self.window?)
    }

    pub fn choose(
        &mut self,
        board: &Board,
        queue: [Piece; 6],
        held: Option<Piece>,
    ) -> Result<Option<String>, String> {
        // Background-search engines need a scheduling window after start/play.
        let elapsed = self.ready_at.take().ok_or("未同步 TBP")?.elapsed();
        // A full restart discards the search tree. Give the worker time to
        // expand a fresh root before its first suggestion.
        let window = self
            .window
            .unwrap_or_else(|| Duration::from_millis(if self.last_was_start { 30 } else { 3 }));
        if elapsed < window {
            thread::sleep(window - elapsed);
        }
        self.send(json!({"type":"suggest"}))?;
        let response = self.recv("suggestion")?;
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
                return Ok(Some(action));
            }
        }
        // TBP MVP defines an empty or entirely illegal suggestion as forfeiture.
        eprintln!("{} 无可用候选 {moves:?}", self.name);
        Ok(None)
    }
}

impl Drop for Opponent {
    fn drop(&mut self) {
        let _ = self.send(json!({"type":"stop"}));
        let _ = self.send(json!({"type":"quit"}));
        for _ in 0..10 {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            thread::sleep(Duration::from_millis(2));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
