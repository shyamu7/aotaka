//! A single trusted local engine. Its game-specific client supplies the rules.
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

pub struct Client {
    child: Child,
    replies: Receiver<String>,
    pub name: String,
}

impl Client {
    pub fn launch_with(path: &str, rules: Value, args: &[&str]) -> Result<Self, String> {
        let mut cmd = Command::new(path);
        if path == "self" {
            cmd = Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
            cmd.arg("tbp");
        }
        let mut child = cmd
            .args(args)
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
            name: String::new(),
        };
        let info = bot.recv("info")?;
        bot.name = format!(
            "{} {}",
            info["name"].as_str().unwrap_or("?"),
            info["version"].as_str().unwrap_or("?")
        );
        bot.send(rules)?;
        bot.recv("ready")?;
        Ok(bot)
    }

    pub fn recv(&self, expected: &str) -> Result<Value, String> {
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

    pub fn send(&mut self, value: Value) -> Result<(), String> {
        let pipe = self.child.stdin.as_mut().unwrap();
        writeln!(pipe, "{value}")
            .and_then(|_| pipe.flush())
            .map_err(|e| format!("TBP 写入失败 {e}"))
    }
}

impl Drop for Client {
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
