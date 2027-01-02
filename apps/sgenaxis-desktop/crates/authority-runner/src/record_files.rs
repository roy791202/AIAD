//! Reads the six record files, and only reads them.
//!
//! What the engine has a reader for goes through that one first, so what it refuses is refused
//! here; the lines are then read once more for what the engine does not hand out. Nothing is
//! created, changed or repaired.
use crate::clock::SystemClock;
use crate::comparison::{Comparison, Mismatch};
use crate::request_log::RequestLog;
use crate::settlement::Settlement;
use eluslot_authority::adapters::idempotency_file::FileIdempotencyStore;
use eluslot_authority::adapters::registry::revocation::{RevocationRecord, Revocations};
use eluslot_authority::adapters::registry::FileRegistry;
use eluslot_authority::core::contracts::{
    AuditEvent, AuthorityRequest, ExecutorOutcome, FieldValue, Grant, IdentityStatus,
};
use eluslot_authority::ports::{IdentityPort, PortError};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RecordFile {
    Settlements,
    Operations,
    Requests,
    Audit,
    Revocations,
    Grants,
}

impl RecordFile {
    /// Each is read before those that were written before it, so that a line that another
    /// program adds meanwhile does not look as if something were missing.
    pub const ALL: [RecordFile; 6] = [
        RecordFile::Settlements,
        RecordFile::Operations,
        RecordFile::Requests,
        RecordFile::Audit,
        RecordFile::Revocations,
        RecordFile::Grants,
    ];
}

#[derive(Debug, Clone)]
pub struct RecordPaths {
    pub requests: PathBuf,
    pub operations: PathBuf,
    pub audit: PathBuf,
    pub grants: PathBuf,
    pub revocations: PathBuf,
    pub settlements: PathBuf,
}

impl RecordPaths {
    pub(crate) fn of(&self, file: RecordFile) -> &PathBuf {
        match file {
            RecordFile::Settlements => &self.settlements,
            RecordFile::Operations => &self.operations,
            RecordFile::Requests => &self.requests,
            RecordFile::Audit => &self.audit,
            RecordFile::Revocations => &self.revocations,
            RecordFile::Grants => &self.grants,
        }
    }
}

/// Keep one of these for as long as the program runs: it remembers what it has read, and each
/// file has to begin with that whenever it is read again.
pub struct RecordFiles {
    paths: RecordPaths,
    seen: RefCell<BTreeMap<RecordFile, String>>,
}

/// What the files hold, each in order.
pub(crate) struct Records {
    pub(crate) requests: Vec<AuthorityRequest>,
    pub(crate) operations: Operations,
    pub(crate) events: Vec<AuditEvent>,
    /// Without those that were never registered because another one came first.
    pub(crate) grants: Vec<Grant>,
    pub(crate) revocations: Vec<RevocationRecord>,
    pub(crate) settlements: Vec<Settlement>,
}

#[derive(Default)]
pub(crate) struct Operations {
    /// Key and grant version of every line that reserves one, also of those without effect.
    pub(crate) reserved: Vec<(String, u64)>,
    /// What counts at the end, by key.
    pub(crate) current: BTreeMap<String, Current>,
}

pub(crate) struct Current {
    pub(crate) version: u64,
    /// The result and the event that it names. `None` while it is in flight.
    pub(crate) result: Option<(ExecutorOutcome, String)>,
}

impl RecordFiles {
    pub fn new(paths: RecordPaths) -> Self {
        Self {
            paths,
            seen: RefCell::default(),
        }
    }

    pub(crate) fn path(&self, file: RecordFile) -> &PathBuf {
        self.paths.of(file)
    }

    /// The whole file as it was read last; empty if it was not.
    pub(crate) fn text(&self, file: RecordFile) -> String {
        self.seen.borrow().get(&file).cloned().unwrap_or_default()
    }

    /// The registry with these grants. It cannot register any: nobody vouches for them.
    pub(crate) fn registry(
        &self,
        repositories: impl IntoIterator<Item = String>,
        revocations: Revocations,
    ) -> Result<FileRegistry, PortError> {
        let nobody = Arc::new(Nobody);
        FileRegistry::open(&self.paths.grants, nobody, repositories, revocations)
    }

    pub(crate) fn read(&self) -> Result<Records, Mismatch> {
        for file in RecordFile::ALL {
            self.look_at(file)?;
        }
        let seen = self.seen.borrow();
        let text = |file: RecordFile| seen.get(&file).map_or("", String::as_str);
        let revocations = Revocations::open(&self.paths.revocations, Arc::new(|_, _| Ok(None)));
        let revocations = revocations.map_err(|_| unreadable(RecordFile::Revocations))?;
        let revocations = self
            .registry([], revocations)
            .and_then(|registry| registry.revocations())
            .map_err(|_| unreadable(RecordFile::Grants))?;
        Ok(Records {
            settlements: Settlement::all(text(RecordFile::Settlements))
                .ok_or_else(|| unreadable(RecordFile::Settlements))?,
            operations: FileIdempotencyStore::open(&self.paths.operations)
                .ok()
                .and_then(|_| operations_in(text(RecordFile::Operations)))
                .ok_or_else(|| unreadable(RecordFile::Operations))?,
            requests: RequestLog::open(&self.paths.requests, &SystemClock)
                .and_then(|log| log.requests())
                .map_err(|_| unreadable(RecordFile::Requests))?,
            events: events_in(text(RecordFile::Audit))
                .ok_or_else(|| unreadable(RecordFile::Audit))?,
            revocations,
            grants: grants_in(text(RecordFile::Grants))
                .ok_or_else(|| unreadable(RecordFile::Grants))?,
        })
    }

    /// Reads the file and remembers it, if it still begins with all that was read before.
    fn look_at(&self, file: RecordFile) -> Result<(), Mismatch> {
        let text = fs::read_to_string(self.path(file)).map_err(|_| unreadable(file))?;
        let mut seen = self.seen.borrow_mut();
        let before = seen.entry(file).or_default();
        if !text.starts_with(before.as_str()) {
            return Err(Mismatch::of(
                Comparison::Continuity(file),
                "the file does not hold what was read from it before",
            ));
        }
        *before = text;
        Ok(())
    }
}

fn unreadable(file: RecordFile) -> Mismatch {
    Mismatch::of(
        Comparison::Readable(file),
        "the file is missing or not as it was written",
    )
}

/// Vouches for nobody. Reading the registry never asks.
struct Nobody;

impl IdentityPort for Nobody {
    fn verify(&self, _: &Grant) -> Result<IdentityStatus, PortError> {
        Err(PortError::Unavailable("nobody is asked here".to_owned()))
    }
}

/// The lines behind the first one; `None` if the last one is cut short.
fn lines_of(text: &str) -> Option<impl Iterator<Item = Value> + '_> {
    let text = text.strip_suffix('\n')?;
    // The engine has looked at the form. A line that is none all the same becomes `Null`, in
    // which no field is found.
    let lines = text.split('\n').skip(1);
    Some(lines.map(|line| serde_json::from_str(line).unwrap_or_default()))
}

/// By the rules of the engine: of several changes the first one that is possible counts.
fn operations_in(text: &str) -> Option<Operations> {
    let mut found = Operations::default();
    for line in lines_of(text)? {
        let key = line["operation_key"].as_str()?.to_owned();
        let version = line["grant_version"].as_u64()?;
        if line["reserved_at"].is_string() {
            found.reserved.push((key.clone(), version));
            let result = None;
            let new = Current { version, result };
            found.current.entry(key).or_insert(new);
            continue;
        }
        let in_flight = |c: &&mut Current| c.version == version && c.result.is_none();
        let Some(current) = found.current.get_mut(&key).filter(in_flight) else {
            continue;
        };
        if line["released"] == true {
            found.current.remove(&key);
            continue;
        }
        let outcome = match line["outcome"].as_str()? {
            "COMPLETE_AND_TRIGGER" => ExecutorOutcome::CompleteAndTrigger,
            "BLOCK_DOWNSTREAM_AND_ESCALATE" => ExecutorOutcome::BlockDownstreamAndEscalate,
            _ => return None,
        };
        current.result = Some((outcome, line["decision_id"].as_str()?.to_owned()));
    }
    Some(found)
}

/// By the rules of the engine: one that came second was not registered.
fn grants_in(text: &str) -> Option<Vec<Grant>> {
    let mut found: Vec<Grant> = Vec::new();
    for line in lines_of(text)? {
        let fields = line["grant"].as_object()?.iter();
        let fields: Vec<_> = fields
            .map(|(name, value)| (name.clone(), field(value)))
            .collect();
        let new = Grant::from_fields(&fields).ok()?;
        let is_same_target = |g: &Grant| g.resource == new.resource && g.target == new.target;
        let is_in_the_way = |g: &Grant| {
            let is_moved = g.subject != new.subject || !is_same_target(g);
            (g.grant_id == new.grant_id && is_moved)
                || (is_same_target(g) && g.version >= new.version)
        };
        if !found.iter().any(is_in_the_way) {
            found.push(new);
        }
    }
    Some(found)
}

/// Every event. `None` unless each line is exactly as the engine writes it: its own reader
/// makes the file if there is none, so it is not used.
fn events_in(text: &str) -> Option<Vec<AuditEvent>> {
    if !text.is_empty() && !text.ends_with('\n') {
        return None;
    }
    let (mut events, mut ids) = (Vec::new(), HashSet::new());
    for line in text.split_terminator('\n') {
        let value: Value = serde_json::from_str(line).ok()?;
        let fields = value.as_object()?.iter();
        let fields: Vec<_> = fields
            .map(|(name, value)| (name.clone(), field(value)))
            .collect();
        let event = AuditEvent::from_fields(&fields).ok()?;
        // In the order of the engine; two equal fields or another spelling do not pass.
        let names = event.to_fields().into_iter().map(|(name, _)| name);
        let written: Vec<String> = names
            .map(|name| format!("\"{name}\":{}", value[&name]))
            .collect();
        if format!("{{{}}}", written.join(",")) != line || !ids.insert(event.decision_id.clone()) {
            return None;
        }
        events.push(event);
    }
    Some(events)
}

fn field(value: &Value) -> FieldValue {
    match value {
        Value::Null => FieldValue::Null,
        Value::Bool(value) => FieldValue::Bool(*value),
        Value::Number(number) => number
            .as_i64()
            .map_or(FieldValue::Other, FieldValue::Integer),
        Value::String(text) => FieldValue::Text(text.clone()),
        Value::Array(items) => FieldValue::List(items.iter().map(field).collect()),
        Value::Object(_) => FieldValue::Other,
    }
}
