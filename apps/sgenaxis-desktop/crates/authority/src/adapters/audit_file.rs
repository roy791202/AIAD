//! Append-only audit log, one JSON object per line.
use crate::core::contracts::{AuditEvent, FieldValue};
use crate::ports::{AuditStorePort, PortError};
use serde_json::Value;
use std::collections::hash_map::RandomState;
use std::collections::HashSet;
use std::fs::OpenOptions;
use std::hash::BuildHasher;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

/// One check-and-write at a time in this process, whatever number of stores is open.
/// Another process is not held back. Each event is a single appended write, and a mix-up
/// would make the file unreadable, which refuses every later event.
static WRITING: Mutex<()> = Mutex::new(());

/// Existing content is never changed. If any of it cannot be read back, a last line cut
/// short included, every call fails until a person has looked at the file.
/// Each call reads the whole file; index the IDs if the log ever gets large.
pub struct FileAuditStore {
    path: PathBuf,
}

impl FileAuditStore {
    /// Creates the file when there is none; its directory has to exist.
    pub fn open(path: impl Into<PathBuf>) -> Result<Self, PortError> {
        let path = path.into();
        let _guard = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
        let mut options = OpenOptions::new();
        let file = options.read(true).append(true).create(true).open(&path);
        recorded_ids(&mut file.map_err(|_| unavailable("cannot be opened"))?)?;
        Ok(Self { path })
    }
}

impl AuditStorePort for FileAuditStore {
    /// Random, so that an ID that was handed out but never written is not repeated either.
    fn next_decision_id(&mut self) -> Result<String, PortError> {
        // The standard library seeds these keys from the operating system.
        let random = || RandomState::new().hash_one(0);
        Ok(format!("decision-{:016x}{:016x}", random(), random()))
    }

    fn append(&mut self, event: &AuditEvent) -> Result<(), PortError> {
        let _guard = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
        // Not created again here: a file that vanished took its events with it.
        let file = OpenOptions::new().read(true).append(true).open(&self.path);
        let mut file = file.map_err(|_| unavailable("cannot be opened"))?;
        add(&mut file, event)?;
        file.sync_data()
            .map_err(|_| unavailable("may not have been written"))
    }
}

/// Reads all there is, then writes the event behind it.
fn add(file: &mut (impl Read + Write), event: &AuditEvent) -> Result<(), PortError> {
    let invalid = || PortError::Rejected("audit event is not valid".to_owned());
    event.validate().map_err(|_| invalid())?;
    let line = to_line(event).ok_or_else(invalid)?;
    if recorded_ids(file)?.contains(&event.decision_id) {
        return Err(PortError::Rejected(
            "decision ID is already recorded".to_owned(),
        ));
    }
    file.write_all(format!("{line}\n").as_bytes())
        .map_err(|_| unavailable("could not be written"))
}

fn unavailable(what: &str) -> PortError {
    PortError::Unavailable(format!("audit file {what}"))
}

fn recorded_ids(file: &mut impl Read) -> Result<HashSet<String>, PortError> {
    let mut text = String::new();
    file.read_to_string(&mut text)
        .map_err(|_| unavailable("cannot be read"))?;
    if !text.is_empty() && !text.ends_with('\n') {
        return Err(unavailable("ends in an incomplete line"));
    }
    let mut ids = HashSet::new();
    for line in text.split_terminator('\n') {
        let event = from_line(line).ok_or_else(|| unavailable("holds a damaged line"))?;
        if !ids.insert(event.decision_id) {
            return Err(unavailable("holds a decision ID twice"));
        }
    }
    Ok(ids)
}

/// Only a line exactly as [`to_line`] writes it. `serde_json` would silently keep the last
/// of two equal keys; the comparison refuses that and any other edit of the form.
fn from_line(line: &str) -> Option<AuditEvent> {
    let Value::Object(object) = serde_json::from_str(line).ok()? else {
        return None;
    };
    let fields: Vec<_> = object.into_iter().map(|(k, v)| (k, to_field(v))).collect();
    let event = AuditEvent::from_fields(&fields).ok()?;
    (to_line(&event)? == line).then_some(event)
}

fn to_field(value: Value) -> FieldValue {
    match value {
        Value::Null => FieldValue::Null,
        Value::Bool(value) => FieldValue::Bool(value),
        Value::Number(number) => number
            .as_i64()
            .map_or(FieldValue::Other, FieldValue::Integer),
        Value::String(text) => FieldValue::Text(text),
        Value::Array(items) => FieldValue::List(items.into_iter().map(to_field).collect()),
        // No field of an audit event is an object.
        Value::Object(_) => FieldValue::Other,
    }
}

/// In the order of `to_fields`: the order of a `serde_json` object depends on how the
/// library was built.
fn to_line(event: &AuditEvent) -> Option<String> {
    let fields = event.to_fields();
    let fields = fields.iter().map(|(name, value)| {
        Some(format!(
            "{}:{}",
            Value::from(name.as_str()),
            to_json(value)?
        ))
    });
    let fields: Vec<String> = fields.collect::<Option<_>>()?;
    Some(format!("{{{}}}", fields.join(",")))
}

fn to_json(value: &FieldValue) -> Option<Value> {
    Some(match value {
        FieldValue::Null => Value::Null,
        FieldValue::Bool(value) => Value::from(*value),
        FieldValue::Integer(number) => Value::from(*number),
        FieldValue::Text(text) => Value::from(text.as_str()),
        FieldValue::List(items) => Value::Array(items.iter().map(to_json).collect::<Option<_>>()?),
        FieldValue::Object(_) | FieldValue::Other => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::contracts::{
        Action, AuthorityRequest, Decision, OperationKey, Rationale, AUDIT_DIGEST_PLACEHOLDER,
    };
    use std::io;

    /// A file on a disk with only so much room left.
    struct Disk {
        content: Vec<u8>,
        read_to: usize,
        room: usize,
    }

    impl Disk {
        fn reopen(&mut self, room: usize) {
            (self.read_to, self.room) = (0, room);
        }
    }

    impl Read for Disk {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            let count = (&self.content[self.read_to..]).read(buffer)?;
            self.read_to += count;
            Ok(count)
        }
    }

    impl Write for Disk {
        fn write(&mut self, text: &[u8]) -> io::Result<usize> {
            if self.room == 0 {
                return Err(io::Error::other("disk is full"));
            }
            let count = text.len().min(self.room);
            self.room -= count;
            self.content.extend(&text[..count]);
            Ok(count)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn event(decision_id: &str) -> AuditEvent {
        let request = AuthorityRequest {
            subject: "agent-x".to_owned(),
            action: Action::PrMerge,
            resource: "example/repo".to_owned(),
            target: "develop".to_owned(),
            pr_number: Some(7),
            head_sha: None,
            asset: None,
        };
        AuditEvent {
            decision_id: decision_id.to_owned(),
            subject: request.subject.clone(),
            action: request.action.as_str().to_owned(),
            resource: request.resource.clone(),
            target: request.target.clone(),
            decision: Decision::Denied(Rationale {
                reason: "sample".to_owned(),
                evidence_refs: vec!["missing:policy".to_owned()],
            }),
            operation_key: OperationKey::for_request(&request),
            time: "2026-12-15T00:00:00Z".to_owned(),
            grant_id: None,
            grant_version: None,
            head_sha: None,
            policy_digest: AUDIT_DIGEST_PLACEHOLDER.to_owned(),
            loop_fingerprint: AUDIT_DIGEST_PLACEHOLDER.to_owned(),
            external_operation_id: None,
        }
    }

    #[test]
    fn s_da_01_2_full_disk_is_an_error_and_stays_one() {
        let mut disk = Disk {
            content: Vec::new(),
            read_to: 0,
            room: usize::MAX,
        };
        assert_eq!(add(&mut disk, &event("one")), Ok(()));
        let first = disk.content.clone();
        for room in [0, 1, first.len() - 1] {
            disk.content.clone_from(&first);
            disk.reopen(room);
            let full = add(&mut disk, &event("two"));
            assert!(matches!(full, Err(PortError::Unavailable(_))), "{room}");
            // What did get written stays, and so does what was there before.
            assert_eq!(disk.content.len(), first.len() + room);
            assert!(disk.content.starts_with(&first));

            // With room again: fine if nothing was written, refused after a part.
            let left = disk.content.clone();
            disk.reopen(usize::MAX);
            let next = add(&mut disk, &event("three"));
            assert_eq!(next.is_ok(), room == 0, "{room}");
            assert!(room == 0 || disk.content == left, "{room}");
        }
    }
}
