//! Tells the Owner what will not go on by itself. During the test period that is a line in a
//! file (D-P3-10), and nothing is sent to anybody.
//!
//! A line says which operation it is about only by the SHA-256 of its key, and nothing of
//! the request: `operation_sha256`, `time`, `state`, and `waited_seconds`, which is `null` if
//! nothing was waited for.
use crate::own_file::{has_one_name, is_plain_file};
use crate::policy::digest;
use eluslot_authority::ports::ClockPort;
use serde_json::{json, Value};
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::Path;

/// What the Owner has to look at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Turned down for certain as often as it may be sent.
    RetriesUsedUp,
}

impl State {
    fn text(self) -> &'static str {
        match self {
            State::RetriesUsedUp => "retries_used_up",
        }
    }
}

/// The Owner was not told. Whoever gets this has to end its program as failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotWritten;

impl fmt::Display for NotWritten {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the notice to the Owner could not be written")
    }
}

impl std::error::Error for NotWritten {}

/// Once for each operation and state: nothing is written if it is in the file already. Only
/// for the program that is alone. The file is made if it is not there.
pub fn notify(
    file: &Path,
    clock: &dyn ClockPort,
    operation_key: &str,
    state: State,
    waited_seconds: Option<u64>,
) -> Result<(), NotWritten> {
    let (operation, state) = (digest(operation_key.as_bytes()), state.text());
    let is_missing = fs::symlink_metadata(file).is_err_and(|e| e.kind() == ErrorKind::NotFound);
    if !is_missing && !(is_plain_file(file) && has_one_name(file)) {
        return Err(NotWritten);
    }
    let before = match is_missing {
        true => Vec::new(),
        false => fs::read(file).map_err(|_| NotWritten)?,
    };
    // A line that was cut off is none.
    let mut notices = before.split(|byte| *byte == b'\n');
    let is_told = notices.any(|line| {
        serde_json::from_slice(line).is_ok_and(|notice: Value| {
            notice["operation_sha256"] == *operation && notice["state"] == *state
        })
    });
    if is_told {
        return Ok(());
    }
    let notice = json!({
        "operation_sha256": operation,
        "time": clock.now_utc().map_err(|_| NotWritten)?,
        "state": state,
        "waited_seconds": waited_seconds,
    });
    let end = match before.last() {
        None | Some(b'\n') => "",
        Some(_) => "\n",
    };
    let mut options = OpenOptions::new();
    let written = options.append(true).create(true).open(file);
    let written = written.and_then(|mut file| {
        file.write_all(format!("{end}{notice}\n").as_bytes())?;
        file.sync_all()
    });
    written.map_err(|_| NotWritten)
}
