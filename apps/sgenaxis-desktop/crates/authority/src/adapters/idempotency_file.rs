//! Records of what was sent, in a file that outlives the program and that several processes
//! may use at once.
//!
//! Every change is one line at the end; nothing is ever rewritten. No lock is held, so none
//! can stay behind when a process ends: the order of the lines decides. A change is written,
//! then everything up to it is read back, and it took effect only if it was still possible
//! at its place. Of two reservations of one key, only the first one is.
//!
//! This needs a disk that appends a line as a whole, as a local one does; a network share may
//! not. Each call reads the whole file.
use crate::core::contracts::{is_clear_text, utc_instant, ExecutorOutcome, OperationKey};
use crate::ports::{IdempotencyStorePort, OperationRecord, OperationState, PortError};
use serde_json::{Map, Value};
use std::collections::hash_map::RandomState;
use std::collections::{BTreeMap, HashSet};
use std::fs::{File, OpenOptions};
use std::hash::BuildHasher;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

/// The first line. Without it the file was not made here, or lost its content.
const HEADER: &str = "{\"operation_records\":1}\n";

/// Content that is not in the form in which it is written is an error of every call, and never
/// "no record"; it stays as it is until a person has looked at it.
///
/// The file alone does not show every change that was made to it from outside. Two are not
/// noticed: one that leaves the form valid, such as another digit in a grant version, and
/// whole lines missing at the end, unless this store has seen them. So whoever starts the
/// engine has to compare each record with the audit first (PD-P3-DA-ASSEMBLY-01).
pub struct FileIdempotencyStore {
    path: PathBuf,
    /// The most that was ever read; the file only grows.
    seen: AtomicUsize,
    /// The disk; other functions only where it is tested what happens when it fails.
    load: fn(&Path) -> Result<String, PortError>,
    add: fn(&Path, &str) -> Result<(), PortError>,
}

impl FileIdempotencyStore {
    /// For the very first start only. Rejects when there is something at the path already.
    pub fn create(path: impl Into<PathBuf>) -> Result<Self, PortError> {
        let path = path.into();
        let file = OpenOptions::new().append(true).create_new(true).open(&path);
        let mut file = file.map_err(|e| match e.kind() {
            ErrorKind::AlreadyExists => rejected("there are operation records already"),
            _ => unavailable("cannot be created"),
        })?;
        write(&mut file, HEADER)?;
        synced(&file)?;
        Self::open(path)
    }

    /// Never creates the file: without it, nobody knows what was sent before.
    pub fn open(path: impl Into<PathBuf>) -> Result<Self, PortError> {
        let store = Self {
            path: path.into(),
            seen: AtomicUsize::new(0),
            load,
            add,
        };
        store.read()?.records()?;
        Ok(store)
    }

    fn read(&self) -> Result<Log, PortError> {
        let text = (self.load)(&self.path)?;
        if text.len() < self.seen.fetch_max(text.len(), Ordering::SeqCst) {
            return Err(unavailable("are fewer than before"));
        }
        Ok(Log { text })
    }

    /// Writes a change that `log` allows. `None` if another one came first and it had no
    /// effect; the records are those right after its place. An error leaves open whether it
    /// was written.
    fn append(&self, log: &Log, change: Change) -> Result<(Records, bool), PortError> {
        let entry = Entry {
            id: random_id(),
            after: log.text.len(),
            change,
        };
        (self.add)(&self.path, &entry.to_line())?;
        self.read()?.up_to(&entry.id)
    }
}

impl IdempotencyStorePort for FileIdempotencyStore {
    fn state(&self, operation_key: &OperationKey) -> Result<Option<OperationRecord>, PortError> {
        Ok(self.read()?.records()?.remove(operation_key.as_str()))
    }

    /// After an error the operation may be on record as in flight; it is not to be sent.
    fn reserve(
        &mut self,
        operation_key: &OperationKey,
        grant_version: u64,
        reserved_at: &str,
    ) -> Result<Option<OperationRecord>, PortError> {
        let log = self.read()?;
        let mut records = log.records()?;
        if utc_instant(reserved_at).is_none() {
            return Err(rejected("this is not a real time"));
        }
        let key = operation_key.as_str();
        if let Some(record) = records.remove(key) {
            return Ok(Some(record));
        }
        let step = Step::Reserve {
            reserved_at: reserved_at.to_owned(),
        };
        let (mut records, is_first) = self.append(&log, Change::of(key, grant_version, step))?;
        Ok(if is_first { None } else { records.remove(key) })
    }

    fn complete(
        &mut self,
        operation_key: &OperationKey,
        grant_version: u64,
        outcome: ExecutorOutcome,
        decision_id: &str,
    ) -> Result<(), PortError> {
        let decision_id = decision_id.to_owned();
        let step = Step::Complete {
            outcome,
            decision_id,
        };
        self.end(Change::of(operation_key.as_str(), grant_version, step))
    }

    fn release(
        &mut self,
        operation_key: &OperationKey,
        grant_version: u64,
    ) -> Result<(), PortError> {
        self.end(Change::of(
            operation_key.as_str(),
            grant_version,
            Step::Release,
        ))
    }

    /// Sorted by key.
    fn in_flight(&self) -> Result<Vec<(String, OperationRecord)>, PortError> {
        let records = self.read()?.records()?.into_iter();
        Ok(records
            .filter(|(_, record)| record.state == OperationState::InFlight)
            .collect())
    }
}

impl FileIdempotencyStore {
    /// Makes a change that only an operation in flight allows.
    fn end(&self, change: Change) -> Result<(), PortError> {
        let log = self.read()?;
        let mut records = log.records()?;
        if !change.is_valid() {
            return Err(rejected("this does not end an operation"));
        }
        let not_in_flight = || rejected("the operation is not in flight for this grant version");
        if !change.apply(&mut records) {
            return Err(not_in_flight());
        }
        let (_, took_effect) = self.append(&log, change)?;
        took_effect.then_some(()).ok_or_else(not_in_flight)
    }
}

type Records = BTreeMap<String, OperationRecord>;

struct Log {
    text: String,
}

impl Log {
    fn records(&self) -> Result<Records, PortError> {
        Ok(self.replay(None)?.0)
    }

    /// The records right after the entry with this ID, and whether it took effect. What
    /// comes behind it is not looked at: another process may still be writing there.
    fn up_to(&self, id: &str) -> Result<(Records, bool), PortError> {
        let (records, last) = self.replay(Some(id))?;
        let took_effect = last.ok_or_else(|| unavailable("have lost what was written"))?;
        Ok((records, took_effect))
    }

    fn replay(&self, last_id: Option<&str>) -> Result<(Records, Option<bool>), PortError> {
        let damaged = || unavailable("hold a damaged line");
        let entries = self.text.strip_prefix(HEADER).ok_or_else(damaged)?;
        let (mut records, mut ids) = (Records::new(), HashSet::new());
        let mut at = HEADER.len();
        for line in entries.split_inclusive('\n') {
            let entry = Entry::from_line(line).ok_or_else(damaged)?;
            // Its writer had read more than there is before it, so something is gone.
            if entry.after > at || !ids.insert(entry.id.clone()) {
                return Err(damaged());
            }
            at += line.len();
            let took_effect = entry.change.apply(&mut records);
            if last_id == Some(entry.id.as_str()) {
                return Ok((records, Some(took_effect)));
            }
        }
        Ok((records, None))
    }
}

/// One line.
struct Entry {
    /// Tells the line of one call from an equal one of another.
    id: String,
    /// How long the file was when its writer decided on the change.
    after: usize,
    change: Change,
}

struct Change {
    key: String,
    grant_version: u64,
    step: Step,
}

enum Step {
    Reserve {
        reserved_at: String,
    },
    /// Both in one line, so never one without the other.
    Complete {
        outcome: ExecutorOutcome,
        decision_id: String,
    },
    Release,
}

impl Change {
    fn of(key: &str, grant_version: u64, step: Step) -> Self {
        Self {
            key: key.to_owned(),
            grant_version,
            step,
        }
    }

    fn is_valid(&self) -> bool {
        match &self.step {
            Step::Reserve { reserved_at } => utc_instant(reserved_at).is_some(),
            Step::Complete {
                outcome,
                decision_id,
            } => outcome_name(*outcome).is_some() && is_clear_text(decision_id),
            Step::Release => true,
        }
    }

    /// Whether it is possible with these records; if not, they stay as they are.
    fn apply(&self, records: &mut Records) -> bool {
        let record = records.get_mut(&self.key);
        if let Step::Reserve { reserved_at } = &self.step {
            let is_free = record.is_none();
            if is_free {
                let record = OperationRecord {
                    grant_version: self.grant_version,
                    reserved_at: reserved_at.clone(),
                    state: OperationState::InFlight,
                };
                records.insert(self.key.clone(), record);
            }
            return is_free;
        }
        let ours = record.filter(|r| {
            r.grant_version == self.grant_version && r.state == OperationState::InFlight
        });
        let Some(record) = ours else {
            return false;
        };
        if let Step::Complete {
            outcome,
            decision_id,
        } = &self.step
        {
            record.state = OperationState::Completed {
                outcome: *outcome,
                decision_id: decision_id.clone(),
            };
        } else {
            records.remove(&self.key);
        }
        true
    }
}

impl Entry {
    /// In a fixed order: that of a `serde_json` object depends on how the library was built.
    fn to_line(&self) -> String {
        let quoted = |text: &str| Value::from(text).to_string();
        let step = match &self.change.step {
            Step::Reserve { reserved_at } => format!("\"reserved_at\":{}", quoted(reserved_at)),
            Step::Complete {
                outcome,
                decision_id,
            } => format!(
                "\"outcome\":{},\"decision_id\":{}",
                quoted(outcome_name(*outcome).unwrap_or_default()),
                quoted(decision_id)
            ),
            Step::Release => "\"released\":true".to_owned(),
        };
        format!(
            "{{\"id\":{},\"after\":{},\"operation_key\":{},\"grant_version\":{},{step}}}\n",
            quoted(&self.id),
            self.after,
            quoted(&self.change.key),
            self.change.grant_version,
        )
    }

    /// Only a line exactly as [`Entry::to_line`] writes it, its end included. `serde_json` would silently keep
    /// the last of two equal fields; the comparison refuses that and every other field.
    fn from_line(line: &str) -> Option<Self> {
        let Value::Object(fields) = serde_json::from_str(line).ok()? else {
            return None;
        };
        let text = |name: &str| text_of(&fields, name);
        let step = if let Some(reserved_at) = text("reserved_at") {
            Step::Reserve { reserved_at }
        } else if let Some(name) = text("outcome") {
            Step::Complete {
                outcome: outcome_named(&name)?,
                decision_id: text("decision_id")?,
            }
        } else {
            Step::Release
        };
        let entry = Self {
            id: text("id")?,
            after: usize::try_from(fields.get("after")?.as_u64()?).ok()?,
            change: Change {
                key: text("operation_key")?,
                grant_version: fields.get("grant_version")?.as_u64()?,
                step,
            },
        };
        (entry.change.is_valid() && entry.to_line() == line).then_some(entry)
    }
}

fn text_of(fields: &Map<String, Value>, name: &str) -> Option<String> {
    fields.get(name)?.as_str().map(str::to_owned)
}

/// The outcomes that end an operation.
const RESULTS: [(ExecutorOutcome, &str); 2] = [
    (ExecutorOutcome::CompleteAndTrigger, "COMPLETE_AND_TRIGGER"),
    (
        ExecutorOutcome::BlockDownstreamAndEscalate,
        "BLOCK_DOWNSTREAM_AND_ESCALATE",
    ),
];

fn outcome_name(outcome: ExecutorOutcome) -> Option<&'static str> {
    let found = RESULTS.iter().find(|(result, _)| *result == outcome);
    found.map(|(_, name)| *name)
}

fn outcome_named(name: &str) -> Option<ExecutorOutcome> {
    let found = RESULTS.iter().find(|(_, known)| *known == name);
    found.map(|(result, _)| *result)
}

/// The standard library seeds these keys from the operating system.
fn random_id() -> String {
    let random = || RandomState::new().hash_one(0);
    format!("{:016x}{:016x}", random(), random())
}

fn load(path: &Path) -> Result<String, PortError> {
    let mut file = File::open(path).map_err(|_| unavailable("cannot be opened"))?;
    let mut text = String::new();
    file.read_to_string(&mut text)
        .map_err(|_| unavailable("cannot be read"))?;
    Ok(text)
}

fn add(path: &Path, line: &str) -> Result<(), PortError> {
    let file = OpenOptions::new().append(true).open(path);
    let mut file = file.map_err(|_| unavailable("cannot be opened"))?;
    write(&mut file, line)?;
    synced(&file)
}

fn write(file: &mut impl Write, line: &str) -> Result<(), PortError> {
    file.write_all(line.as_bytes())
        .map_err(|_| unavailable("could not be written"))
}

fn synced(file: &File) -> Result<(), PortError> {
    file.sync_data()
        .map_err(|_| unavailable("may not have been written"))
}

fn unavailable(what: &str) -> PortError {
    PortError::Unavailable(format!("operation records {what}"))
}

fn rejected(reason: &str) -> PortError {
    PortError::Rejected(reason.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::contracts::{Action, AuthorityRequest};
    use std::io;

    const NOW: &str = "2026-12-15T00:00:00Z";

    /// A change by someone who had read as much as `seen`.
    fn line(id: &str, seen: &str, grant_version: u64, step: Step) -> String {
        let entry = Entry {
            id: id.to_owned(),
            after: seen.len(),
            change: Change::of("key", grant_version, step),
        };
        entry.to_line()
    }

    fn reserve() -> Step {
        Step::Reserve {
            reserved_at: NOW.to_owned(),
        }
    }

    fn complete(decision_id: &str) -> Step {
        Step::Complete {
            outcome: ExecutorOutcome::CompleteAndTrigger,
            decision_id: decision_id.to_owned(),
        }
    }

    fn took_effect(text: &str, id: &str) -> bool {
        let log = Log {
            text: text.to_owned(),
        };
        log.up_to(id).unwrap().1
    }

    /// Two processes found the key free, and both wrote. Which one looks first, and whether
    /// the other line is there by then, makes no difference.
    #[test]
    fn s_p3_04_9_first_line_wins() {
        let first = format!("{HEADER}{}", line("a", HEADER, 1, reserve()));
        let both = format!("{first}{}", line("b", HEADER, 2, reserve()));
        for text in [&first, &both] {
            assert!(took_effect(text, "a"));
        }
        assert!(!took_effect(&both, "b"));
        let (records, _) = Log { text: both }.up_to("b").unwrap();
        assert_eq!(records["key"].grant_version, 1);

        // The same for two that end it.
        let ended = format!("{first}{}", line("c", &first, 1, complete("decision-1")));
        for step in [complete("decision-2"), Step::Release] {
            let late = format!("{ended}{}", line("d", &first, 1, step));
            assert!(took_effect(&late, "c") && !took_effect(&late, "d"));
            let records = Log { text: late }.records().unwrap();
            assert_eq!(
                records["key"],
                Log {
                    text: ended.clone()
                }
                .records()
                .unwrap()["key"]
            );
        }
    }

    /// Another process may be in the middle of its line when this one looks for its own.
    #[test]
    fn s_p3_04_9_unfinished_line_behind_does_not_matter() {
        let text = format!("{HEADER}{}{{\"id\":", line("a", HEADER, 1, reserve()));
        assert!(took_effect(&text, "a"));
        let log = Log { text };
        assert!(matches!(log.records(), Err(PortError::Unavailable(_))));
        assert!(matches!(log.up_to("b"), Err(PortError::Unavailable(_))));
    }

    /// The disk says that the line is written, but it is not there afterwards. No call may
    /// take that for success: what was reserved like this is not to be sent.
    #[test]
    fn s_p3_04_8_own_line_not_found_is_no_success() {
        let request = AuthorityRequest {
            subject: "agent-x".into(),
            action: Action::PrMerge,
            resource: "example/repo".into(),
            target: "develop".into(),
            pr_number: Some(7),
            head_sha: Some("1".repeat(40)),
            asset: None,
        };
        let key = &OperationKey::for_request(&request);
        let step = Change::of(key.as_str(), 1, reserve());
        let (id, after) = ("a".to_owned(), HEADER.len());
        let first = Entry {
            id,
            after,
            change: step,
        }
        .to_line();
        let in_flight = format!("{HEADER}{first}");
        // The path stands for the content, so whatever is added is lost.
        let store = |content: &str| FileIdempotencyStore {
            path: content.into(),
            seen: AtomicUsize::new(0),
            load: |path| Ok(path.to_str().unwrap().to_owned()),
            add: |_, _| Ok(()),
        };
        let outcome = ExecutorOutcome::CompleteAndTrigger;
        let lost = || unavailable("have lost what was written");
        let mut empty = store(HEADER);
        assert_eq!(empty.reserve(key, 1, NOW), Err(lost()));
        let mut open = store(&in_flight);
        assert_eq!(open.complete(key, 1, outcome, "decision-1"), Err(lost()));
        assert_eq!(open.release(key, 1), Err(lost()));

        // The same change is there, but it is that of another process.
        let log = Log { text: in_flight };
        assert_eq!(log.up_to("a").map(|(_, first)| first), Ok(true));
        assert_eq!(log.up_to("b").map(|_| ()), Err(lost()));
    }

    /// A disk with only so much room left.
    struct Disk {
        content: Vec<u8>,
        room: usize,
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

    #[test]
    fn s_p3_04_8_full_disk_is_an_error_and_stays_one() {
        let line = line("a", HEADER, 1, reserve());
        for room in [0, 1, line.len() - 1] {
            let content = HEADER.as_bytes().to_vec();
            let mut disk = Disk { content, room };
            let full = write(&mut disk, &line);
            assert!(matches!(full, Err(PortError::Unavailable(_))), "{room}");
            let text = String::from_utf8(disk.content).unwrap();
            // Fine if nothing was written, refused after a part.
            assert_eq!(Log { text }.records().is_ok(), room == 0, "{room}");
        }
    }
}
