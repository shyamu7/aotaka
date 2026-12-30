//! One opt-in file per CLI invocation, independent of protocol stdout.
use serde_json::{Value, json};
use std::{
    fs::{File, OpenOptions},
    io::{self, Write},
    path::Path,
    sync::Mutex,
    time::Instant,
};

struct Log {
    start: Instant,
    file: File,
    next: u64,
    error: Option<io::Error>,
}
static LOG: Mutex<Option<Log>> = Mutex::new(None);

pub fn enabled() -> bool {
    LOG.lock().is_ok_and(|s| s.is_some())
}

pub fn event(kind: &str, data: Value) {
    let Ok(mut guard) = LOG.lock() else { return };
    let Some(log) = guard.as_mut() else { return };
    if log.error.is_some() {
        return;
    }
    let row = json!({"seq":log.next,"elapsed_us":log.start.elapsed().as_micros() as u64,
        "event":kind,"data":data});
    log.next += 1;
    let mut bytes = serde_json::to_vec(&row).expect("JSON event");
    bytes.push(b'\n');
    log.error = log.file.write_all(&bytes).err();
}

pub struct Session {
    active: bool,
}
pub fn start(path: &Path) -> io::Result<Session> {
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut guard = LOG.lock().map_err(|_| io::Error::other("日志不可用"))?;
    if guard.is_some() {
        return Err(io::Error::other("日志已经开启"));
    }
    *guard = Some(Log {
        file: options.open(path)?,
        start: Instant::now(),
        next: 0,
        error: None,
    });
    drop(guard);
    event("start", json!({"schema":1,"pid":std::process::id()}));
    Ok(Session { active: true })
}
impl Session {
    pub fn finish(mut self, ok: bool) -> io::Result<()> {
        event("stop", json!({"ok":ok}));
        let mut log = LOG
            .lock()
            .map_err(|_| io::Error::other("日志不可用"))?
            .take()
            .unwrap();
        self.active = false;
        if let Some(e) = log.error {
            return Err(e);
        }
        log.file.flush()
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        if self.active {
            event("aborted", Value::Null);
            if let Ok(mut guard) = LOG.lock() {
                *guard = None
            }
        }
    }
}
