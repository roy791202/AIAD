//! `MonitorStatePort` adapters: a small JSON file, and an in-memory one for tests.
use crate::ports::{MonitorStatePort, PortError};
use serde_json::{json, Value};
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

/// Monitor liveness kept in its own file, never on a card. The board can show a copy.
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

impl StateFile {
    /// What is saved, as the board shows it (PD-ALERT-LIVENESS-01).
    pub fn to_json(&self) -> Result<Value, PortError> {
        Ok(self.load()?.to_json())
    }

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
        })
    }

    /// Apply `change` and replace the file. Damaged content is started over.
    fn update(&self, change: impl FnOnce(&mut MemoryState)) -> Result<(), PortError> {
        let mut state = self.load().unwrap_or_default();
        change(&mut state);
        let text = state.to_json();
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
