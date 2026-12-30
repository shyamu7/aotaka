//! Local TBP transport. A failed exchange permanently closes this session:
//! MVP has no way to associate a late reply with a new turn.
use crate::Validation;
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
    thread,
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(5);
const MAX_BYTES: u64 = 1 << 20;
type Reply = Result<(Instant, Vec<u8>), &'static str>;
type Request = (Vec<u8>, SyncSender<bool>);

struct Restart {
    path: String,
    args: Vec<String>,
    rules: Value,
    position: Option<Value>,
}

pub enum SyncPosition {
    Start,
    Reset,
    Advance {
        movement: Value,
        draws: Vec<crate::Piece>,
    },
}

pub struct Client {
    child: Child,
    trace: Option<fn(&str, Value)>,
    replies: Receiver<Reply>,
    requests: SyncSender<Request>,
    pub name: String,
    validation: Validation,
    tagged: bool,
    sequence: u64,
    failed: bool,
    disconnected: bool,
    restart: Option<Restart>,
    pub restarted: bool,
}

fn reader(stdout: impl Read, tx: SyncSender<Reply>) {
    let mut pipe = BufReader::new(stdout);
    loop {
        let mut bytes = Vec::new();
        match pipe
            .by_ref()
            .take(MAX_BYTES + 1)
            .read_until(b'\n', &mut bytes)
        {
            Ok(0) => break,
            Ok(n) if n as u64 > MAX_BYTES => {
                let _ = tx.send(Err("reply too large"));
                break;
            }
            Ok(_) if bytes.last() != Some(&b'\n') => {
                let _ = tx.send(Err("incomplete reply"));
                break;
            }
            Ok(_) => {
                if tx.send(Ok((Instant::now(), bytes))).is_err() {
                    break;
                }
            }
            Err(_) => {
                let _ = tx.send(Err("read failure"));
                break;
            }
        }
    }
}
fn writer(mut pipe: impl Write, rx: Receiver<Request>) {
    for (bytes, ack) in rx {
        let ok = pipe.write_all(&bytes).and_then(|_| pipe.flush()).is_ok();
        if ack.send(ok).is_err() || !ok {
            break;
        }
    }
}

impl Client {
    pub fn launch_with(path: &str, rules: Value, args: &[&str]) -> Result<Self, String> {
        Self::launch_traced(path, rules, args, None)
    }

    pub fn launch_traced(
        path: &str,
        rules: Value,
        args: &[&str],
        trace: Option<fn(&str, Value)>,
    ) -> Result<Self, String> {
        let mut cmd = Command::new(path);
        if path == "self" {
            cmd = Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
            cmd.arg("tbp");
        }
        if let Some(log) = trace {
            log("child_launch", Value::Null);
        }
        let mut child = cmd
            .env_remove("AOTAKA_DEBUG_LOG")
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| format!("无法启动 {path}: {e}"))?;
        let stdout = child.stdout.take().unwrap();
        let stdin = child.stdin.take().unwrap();
        let (tx, replies) = mpsc::sync_channel(16);
        let (requests, rx) = mpsc::sync_channel(1);
        thread::spawn(move || reader(stdout, tx));
        thread::spawn(move || writer(stdin, rx));
        let mut bot = Self {
            child,
            trace,
            replies,
            requests,
            name: String::new(),
            validation: Validation::First,
            tagged: false,
            sequence: 0,
            failed: false,
            disconnected: false,
            restart: None,
            restarted: false,
        };
        let info = bot.recv("info")?;
        bot.name = format!(
            "{} {}",
            info["name"].as_str().unwrap_or("?"),
            info["version"].as_str().unwrap_or("?")
        );
        let has = |feature: &str| {
            info["features"]
                .as_array()
                .is_some_and(|fs| fs.iter().any(|v| v == feature))
        };
        if rules["ruleset"] == "tetra-league-s1" && !has("aotaka_tetrio_s1") {
            return Err("S1 TBP requires aotaka_tetrio_s1 capability".into());
        }
        bot.tagged = has("aotaka_request_id");
        bot.validation = if has("aotaka_candidates_strict") {
            Validation::Strict
        } else if has("aotaka_candidates_all") {
            Validation::All
        } else {
            Validation::First
        };
        if has("aotaka_restart_once") {
            bot.restart = Some(Restart {
                path: path.to_owned(),
                args: args.iter().map(|s| s.to_string()).collect(),
                rules: rules.clone(),
                position: None,
            })
        }
        bot.send(rules)?;
        bot.recv("ready")?;
        if let Some(log) = trace {
            log("child_ready", json!({"pid":bot.child.id()}));
        }
        Ok(bot)
    }

    pub fn validation(&self) -> Validation {
        self.validation
    }

    /// Only negotiated clients receive extra fields. Legacy MVP replies can
    /// be checked for queued data, but cannot authenticate turn identity.
    pub fn suggest(&mut self) -> Result<Value, String> {
        match self.suggest_before(TIMEOUT) {
            Err(_) if self.reconnect()? => self.suggest_before(TIMEOUT),
            result => result,
        }
    }

    /// A fresh start is the only recovery message. Never replay a prefix
    /// of partially delivered Hold or preview events into a new process.
    pub fn synchronize(&mut self, start: Value, update: SyncPosition) -> Result<(), String> {
        if start["type"] != "start" {
            return Err("TBP expected public start snapshot".into());
        }
        if let Some(restart) = &mut self.restart {
            restart.position = Some(start.clone())
        }
        let sent = match update {
            SyncPosition::Start => self.send(start),
            SyncPosition::Reset => self
                .send(json!({"type":"stop"}))
                .and_then(|_| self.send(start)),
            SyncPosition::Advance { movement, draws } => self
                .send(json!({"type":"play","move":movement}))
                .and_then(|_| {
                    for p in draws {
                        self.send(json!({"type":"new_piece","piece":format!("{p:?}")}))?
                    }
                    Ok(())
                }),
        };
        if sent.is_err() && self.reconnect()? {
            return Ok(());
        }
        sent
    }

    /// Exactly one retry per match, only after a broken pipe or EOF and
    /// only for an explicitly opted-in peer. A timeout, invalid message,
    /// illegal placement or forfeit can never trigger another search.
    fn reconnect(&mut self) -> Result<bool, String> {
        if !self.disconnected {
            return Ok(false);
        }
        let Some(restart) = self.restart.take() else {
            return Ok(false);
        };
        let Some(start) = restart.position else {
            return Ok(false);
        };
        let _ = self.child.kill();
        let _ = self.child.wait();
        let args = restart.args.iter().map(String::as_str).collect::<Vec<_>>();
        let mut new = Self::launch_traced(&restart.path, restart.rules, &args, self.trace)?;
        if new.tagged != self.tagged
            || new.validation != self.validation
            || new.name != self.name
            || new.restart.is_none()
        {
            return Err("TBP identity or capabilities changed after restart".into());
        }
        new.restart = None;
        new.restarted = true;
        new.sequence = self.sequence;
        new.send(start)?;
        *self = new;
        if let Some(log) = self.trace {
            log("child_restarted", json!({"sequence":self.sequence}))
        }
        Ok(true)
    }

    fn suggest_before(&mut self, timeout: Duration) -> Result<Value, String> {
        let began = Instant::now();
        self.sequence = self
            .sequence
            .checked_add(1)
            .ok_or("TBP request number exhausted")?;
        let mut message = json!({"type":"suggest"});
        if self.tagged {
            message["tm_request_id"] = json!(self.sequence)
        }
        self.send(message)?;
        self.receive("suggestion", Some(began), began + timeout)
    }

    pub fn recv(&mut self, expected: &str) -> Result<Value, String> {
        self.receive(expected, None, Instant::now() + TIMEOUT)
    }

    fn receive(
        &mut self,
        expected: &str,
        began: Option<Instant>,
        deadline: Instant,
    ) -> Result<Value, String> {
        if self.failed {
            return Err("TBP session closed".into());
        }
        let result = self.wait_for(expected, began, deadline);
        if result.is_err() {
            self.failed = true;
            if let Some(log) = self.trace {
                log(
                    "child_reply_error",
                    json!({"stage":match expected {"info"=>"info","ready"=>"ready","suggestion"=>"suggestion",_=>"other"}}),
                );
            }
        }
        result
    }

    fn wait_for(
        &mut self,
        expected: &str,
        began: Option<Instant>,
        deadline: Instant,
    ) -> Result<Value, String> {
        loop {
            if Instant::now() >= deadline {
                return Err(format!("TBP {expected} timeout"));
            }
            let (received, bytes) = self
                .replies
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .map_err(|e| match e {
                    RecvTimeoutError::Timeout => format!("TBP {expected} timeout"),
                    RecvTimeoutError::Disconnected => {
                        self.disconnected = true;
                        format!("TBP child exited or closed stdout before {expected}")
                    }
                })?
                .map_err(|e| format!("TBP {e}"))?;
            if received > deadline {
                return Err(format!("TBP {expected} timeout"));
            }
            let msg: Value = serde_json::from_slice(&bytes).map_err(|_| "TBP invalid JSON")?;
            if msg["type"] == "error" {
                return Err(format!("TBP remote error during {expected}"));
            }
            if msg["type"] != expected {
                return Err(format!("TBP unexpected reply during {expected}"));
            }
            if let Some(start) = began {
                if self.tagged {
                    let id = msg["tm_request_id"]
                        .as_u64()
                        .ok_or("TBP missing request id")?;
                    if id < self.sequence {
                        if let Some(log) = self.trace {
                            log(
                                "child_stale_reply",
                                json!({"id":id,"expected":self.sequence}),
                            )
                        }
                        continue;
                    }
                    if id != self.sequence {
                        return Err("TBP unexpected request id".into());
                    }
                }
                if received < start {
                    return Err("TBP unsolicited suggestion".into());
                }
            }
            return Ok(msg);
        }
    }

    fn write(&mut self, value: Value, timeout: Duration) -> Result<(), String> {
        let (tx, rx) = mpsc::sync_channel(1);
        let mut bytes = serde_json::to_vec(&value).map_err(|_| "TBP invalid outbound message")?;
        bytes.push(b'\n');
        self.requests.try_send((bytes, tx)).map_err(|error| {
            self.disconnected = matches!(error, mpsc::TrySendError::Disconnected(_));
            "TBP write unavailable"
        })?;
        match rx.recv_timeout(timeout) {
            Ok(true) => Ok(()),
            Err(RecvTimeoutError::Timeout) => Err("TBP write timeout".into()),
            _ => {
                self.disconnected = true;
                Err("TBP child stdin closed".into())
            }
        }
    }

    pub fn send(&mut self, value: Value) -> Result<(), String> {
        if self.failed {
            return Err("TBP session closed".into());
        }
        let result = self.write(value, TIMEOUT);
        if result.is_err() {
            self.failed = true
        }
        result
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        if !self.failed {
            let _ = self.write(json!({"type":"stop"}), Duration::from_millis(10));
            let _ = self.write(json!({"type":"quit"}), Duration::from_millis(10));
        }
        for _ in 0..10 {
            if let Ok(Some(status)) = self.child.try_wait() {
                if let Some(log) = self.trace {
                    log(
                        "child_exit",
                        json!({"forced":false,"success":status.success()}),
                    );
                }
                return;
            }
            thread::sleep(Duration::from_millis(2));
        }
        let _ = self.child.kill();
        let waited = self.child.wait();
        if let Some(log) = self.trace {
            log("child_exit", json!({"forced":true,"reaped":waited.is_ok()}));
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    fn fixture(mode: &str) -> Result<Client, String> {
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/rival.py");
        let mut bot = Client::launch_with(
            "python3",
            json!({"type":"rules","ruleset":"tetra-league-s1"}),
            &[script, mode],
        )?;
        bot.send(json!({"type":"start","queue":["T","I"]}))?;
        Ok(bot)
    }

    #[test]
    fn tagged_exchange_ignores_stale_answers_without_restarting_the_clock() {
        let mut bot = fixture("stale").unwrap();
        assert_eq!(bot.validation(), Validation::All);
        for id in 1..=2 {
            let result = bot.suggest().unwrap();
            assert_eq!(result["tm_request_id"], id);
            assert_eq!(result["moves"].as_array().unwrap().len(), 3);
        }
        assert_eq!(fixture("strict").unwrap().validation(), Validation::Strict);
        assert!(
            fixture("legacy")
                .err()
                .unwrap()
                .contains("aotaka_tetrio_s1")
        );
    }

    #[test]
    fn exchange_failure_is_terminal_and_external_text_is_not_echoed() {
        for (mode, reason) in [
            ("error", "remote error"),
            ("oversize", "too large"),
            ("exit", "exited"),
            ("missing", "missing request id"),
            ("future", "unexpected request id"),
            ("malformed", "invalid JSON"),
            ("timeout", "timeout"),
        ] {
            let mut bot = fixture(mode).unwrap();
            let limit = if mode == "timeout" {
                Duration::from_millis(25)
            } else {
                TIMEOUT
            };
            let error = bot.suggest_before(limit).unwrap_err();
            assert!(error.contains(reason), "{mode}: {error}");
            assert!(!error.contains("never-log"));
            assert_eq!(bot.suggest().unwrap_err(), "TBP session closed");
        }
    }

    #[test]
    fn framing_requires_a_complete_bounded_line() {
        for bytes in [b"{}".as_slice(), b"{\"type\":\"ready\"}"] {
            let (tx, rx) = mpsc::sync_channel(1);
            reader(bytes, tx);
            assert_eq!(rx.recv().unwrap(), Err("incomplete reply"));
        }
    }

    #[test]
    fn opted_in_recovery_restarts_from_full_snapshot_exactly_once() {
        let mut bot = fixture("restart").unwrap();
        let before = bot.child.id();
        bot.synchronize(
            json!({"type":"start","queue":["J","L"]}),
            SyncPosition::Reset,
        )
        .unwrap();
        let reply = bot.suggest().unwrap();
        assert_ne!(bot.child.id(), before);
        assert_eq!(reply["tm_request_id"], 2);
        assert_eq!(reply["moves"][1]["location"]["type"], "J");
        assert!(bot.restarted);
        let next = bot.child.id();
        assert!(bot.suggest().is_err());
        assert_eq!(bot.child.id(), next);
    }
}
