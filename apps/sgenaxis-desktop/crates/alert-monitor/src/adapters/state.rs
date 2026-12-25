//! `MonitorStatePort` adapters: a small JSON file, and an in-memory one for tests.
use crate::ports::{MonitorStatePort, PortError};
use serde_json::{json, Value};
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

/// Monitor liveness kept in its own file, never on a card. The board shows a copy.
#[derive(Debug, Clone)]
pub struct StateFile {
    path: PathBuf,
}

impl StateFile {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }
}

fn io_err(what: &str, e: std::io::Error) -> PortError {
    PortError::Unavailable(format!("{what}: {:?}", e.kind()))
}

/// What the board shows about the monitor (PD-ALERT-LIVENESS-01).
impl StateFile {
    /// What is saved, as the board shows it.
    pub fn for_board(&self) -> Result<Value, PortError> {
        Ok(self.load()?.to_json())
    }

    /// Note that `next` is about to replace `here` on the board. Until the next one, both
    /// are the monitor's: whether the board was written is not known for sure.
    pub fn note_shown(&self, here: Option<&Value>, next: &Value) -> Result<(), PortError> {
        self.update(|s| {
            s.shown.retain(|v| Some(v) == here && v != next);
            s.shown.push(next.clone());
        })
    }

    /// Whether the monitor put this on the board, or was about to.
    pub fn has_shown(&self, on_board: &Value) -> bool {
        self.load().is_ok_and(|s| s.shown.contains(on_board))
    }
}

impl StateFile {
    /// A file that does not exist yet is an empty state.
    fn load(&self) -> Result<MemoryState, PortError> {
        let text = match fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(MemoryState::default()),
            Err(e) => return Err(io_err("read monitor state", e)),
        };
        let v: Value = serde_json::from_str(&text)
            .map_err(|_| PortError::Unavailable("monitor state is not valid JSON".into()))?;
        let text_of = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).map(String::from);
        Ok(MemoryState {
            last_success: text_of(&v, "lastSuccessTick"),
            degraded: v
                .get("degraded")
                .and_then(|d| Some((text_of(d, "at")?, text_of(d, "reason")?))),
            shown: v["shown"].as_array().cloned().unwrap_or_default(),
        })
    }

    /// Apply `change` and replace the file. Damaged content is started over.
    fn update(&self, change: impl FnOnce(&mut MemoryState)) -> Result<(), PortError> {
        let mut state = self.load().unwrap_or_default();
        change(&mut state);
        let mut text = state.to_json();
        text["shown"] = json!(state.shown);
        let mut name = self.path.file_name().unwrap_or_default().to_os_string();
        name.push(format!(".{}.tmp", std::process::id()));
        let tmp = self.path.with_file_name(name);
        let result = fs::write(&tmp, text.to_string()).and_then(|()| fs::rename(&tmp, &self.path));
        result.map_err(|e| {
            let _ = fs::remove_file(&tmp);
            io_err("write monitor state", e)
        })
    }
}

impl MonitorStatePort for StateFile {
    fn last_success_tick(&self) -> Result<Option<String>, PortError> {
        Ok(self.load()?.last_success)
    }
    fn record_success_tick(&mut self, at: &str) -> Result<(), PortError> {
        self.update(|s| {
            // Cannot fail in memory.
            let _ = s.record_success_tick(at);
        })
    }
    fn record_degraded_tick(&mut self, at: &str, reason: &str) -> Result<(), PortError> {
        self.update(|s| {
            let _ = s.record_degraded_tick(at, reason);
        })
    }
    fn degraded(&self) -> Result<Option<(String, String)>, PortError> {
        Ok(self.load()?.degraded)
    }
}

#[derive(Debug, Clone, Default)]
pub struct MemoryState {
    last_success: Option<String>,
    degraded: Option<(String, String)>,
    /// What may be on the board, by [`StateFile::note_shown`].
    shown: Vec<Value>,
}

impl MemoryState {
    fn to_json(&self) -> Value {
        let degraded = self.degraded.as_ref();
        json!({
            "lastSuccessTick": self.last_success,
            "degraded": degraded.map(|(at, reason)| json!({ "at": at, "reason": reason })),
        })
    }
}

impl MonitorStatePort for MemoryState {
    fn last_success_tick(&self) -> Result<Option<String>, PortError> {
        Ok(self.last_success.clone())
    }
    fn record_success_tick(&mut self, at: &str) -> Result<(), PortError> {
        self.last_success = Some(at.into());
        self.degraded = None;
        Ok(())
    }
    fn record_degraded_tick(&mut self, at: &str, reason: &str) -> Result<(), PortError> {
        self.degraded = Some((at.into(), reason.into()));
        Ok(())
    }
    fn degraded(&self) -> Result<Option<(String, String)>, PortError> {
        Ok(self.degraded.clone())
    }
}
