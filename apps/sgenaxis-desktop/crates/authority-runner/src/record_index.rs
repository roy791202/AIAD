//! What the six record files held after the last write, in a file somewhere else, and the one
//! way to write to them.
//!
//! The records cannot show that whole lines are missing at their end, nor can they when all
//! of them are older together. The index can: one line after every write, with the length and
//! the digest of each file and the digest of the line before. So it must not be backed up or
//! restored together with them, and it is never in their folder.
//!
//! A write is one step: take the lock, compare, look again at whatever may have changed,
//! write one line, read it back, write the index. Only then is it a success. Nobody is asked
//! over the network meanwhile. Where it was cut off between the two, there is exactly one
//! line more than the index knows; if that contradicts nothing, the index is completed.
//! Anything else stops everything until the Owner has looked at it, and nothing is repaired.
//!
//! The index itself, held open, is the lock, so the system ends it with the program, however
//! that ends. [`assembly`](crate::assembly) writes to the records only through this.
use crate::alone::{is_taken, keep_others_from_writing};
use crate::assembly::{is_on_its_disk, real_path};
use crate::comparison::{can_settle, standings, Comparison, Mismatch};
use crate::own_file::{has_one_name, is_plain_file};
use crate::policy::digest;
use crate::record_files::{RecordFile, RecordFiles, RecordPaths};
use crate::request_log::RequestLog;
use crate::settlement::{is_time, Settlement};
use eluslot_authority::adapters::audit_file::FileAuditStore;
use eluslot_authority::adapters::idempotency_file::FileIdempotencyStore;
use eluslot_authority::adapters::registry::revocation::{
    Revocation, RevocationRecord, Revocations,
};
use eluslot_authority::adapters::registry::FileRegistry;
use eluslot_authority::app::execute::ExecutePorts;
use eluslot_authority::core::contracts::{
    Action, AuditEvent, AuthorityRequest, Decision, ExecutorOutcome, FieldValue, Grant,
    IdentityStatus, OperationKey, Refusal, RequestSnapshot,
};
use eluslot_authority::core::evaluator::evaluate_core;
use eluslot_authority::ports::{
    AuditStorePort, ClockPort, IdempotencyStorePort, IdentityPort, OperationRecord, PortError,
    RegistryPort,
};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// How long anybody waits for the lock.
const LONGEST_WAIT: Duration = Duration::from_secs(10);
const BETWEEN_TRIES: Duration = Duration::from_millis(20);

/// Before the first entry there is none.
const NO_DIGEST: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// Why it was not done. None of them repeats what the records say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// The index cannot be where it is said to be.
    Place(&'static str),
    /// Somebody else was writing all the time. Nothing was written; it can be done again.
    Busy,
    /// The files are not as the index says, or contradict each other. Nothing may be sent or
    /// written any more until the Owner has looked at it.
    Stopped(Mismatch),
    /// The record is written and counts, and the index does not know it yet. No success; if it
    /// is done again, the index is completed first.
    NotIndexed(RecordFile),
    /// It is not done, and that is certain. A refused revocation is on record all the same.
    Refused(PortError),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Place(why) => write!(f, "the record index {why}"),
            Self::Busy => f.write_str("another program is writing; nothing was written"),
            Self::Stopped(why) => why.fmt(f),
            Self::NotIndexed(file) => {
                write!(f, "written to {file:?}, but not to the record index")
            }
            Self::Refused(PortError::Rejected(why) | PortError::Unavailable(why)) => {
                write!(f, "refused: {why}")
            }
        }
    }
}

impl std::error::Error for Failure {}

/// For whoever only knows the ports of the engine.
fn to_port(failure: Failure) -> PortError {
    match failure {
        Failure::Refused(why) => why,
        other => PortError::Unavailable(other.to_string()),
    }
}

/// How the records and the index are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Found {
    Same,
    /// Cut off after this record was written. It contradicts nothing.
    OneMore(RecordFile),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Done {
    Now,
    /// The very same one is on record already, and nothing was written for it again.
    Before,
}

type Append = dyn Fn(&mut File, &str) -> io::Result<()> + Send + Sync;
type Approved = Result<Option<Vec<(String, FieldValue)>>, PortError>;

/// Keep one of these for as long as the program runs: it remembers what it has read.
pub struct RecordIndex {
    paths: RecordPaths,
    records: RecordFiles,
    folder: PathBuf,
    file: PathBuf,
    wait: Duration,
    write: Arc<Append>,
    /// The index as it was read last; the file only grows.
    seen: RefCell<String>,
}

/// The index, held open so that nobody else can write.
struct Lock(File);

impl RecordIndex {
    /// Never creates anything. `index` is the full path of the file, as the Owner names it.
    pub fn open(paths: &RecordPaths, index: &Path) -> Result<Self, Failure> {
        let write = |file: &mut File, line: &str| {
            file.write_all(line.as_bytes())?;
            file.sync_data()
        };
        Self::with(paths, index, LONGEST_WAIT, Arc::new(write))
    }

    /// Only the tests, which are not part of the program, wait for less or fail to write.
    pub(crate) fn with(
        paths: &RecordPaths,
        index: &Path,
        wait: Duration,
        write: Arc<Append>,
    ) -> Result<Self, Failure> {
        let folder = place(paths, index)?;
        let name = index.file_name().unwrap_or_default();
        Ok(Self {
            paths: paths.clone(),
            records: RecordFiles::new(paths.clone()),
            file: folder.join(name),
            folder,
            wait,
            write,
            seen: RefCell::default(),
        })
    }

    /// Compares the records with the index, and changes nothing.
    pub fn look(&self) -> Result<Found, Failure> {
        let mut lock = self.lock()?;
        self.compare(&mut lock)
    }

    /// Before every start, every merge and every periodic check: completes the index if that
    /// is all that is missing, and then asks whether the records agree, while nobody writes.
    pub fn checked<T>(
        &self,
        agree: impl FnOnce(&RecordFiles) -> Result<T, Mismatch>,
    ) -> Result<T, Failure> {
        let mut lock = self.lock()?;
        self.settle_index(&mut lock)?;
        agree(&self.records).map_err(Failure::Stopped)
    }

    /// As [`RecordIndex::checked`], but what is missing in the index stays missing: says
    /// so, and changes nothing.
    pub fn looked_at<T>(
        &self,
        agree: impl FnOnce(&RecordFiles) -> Result<T, Mismatch>,
    ) -> Result<(T, Found), Failure> {
        let mut lock = self.lock()?;
        let found = self.compare(&mut lock)?;
        let agreed = agree(&self.records).map_err(Failure::Stopped)?;
        Ok((agreed, found))
    }

    /// The audit, each event of which is put on the index.
    pub fn audit(&self) -> Result<IndexedAudit<'_>, Failure> {
        // With the lock, and only after the file was found: opening it would make it.
        let mut lock = self.lock()?;
        self.settle_index(&mut lock)?;
        let store = FileAuditStore::open(&self.paths.audit).map_err(Failure::Refused)?;
        Ok(IndexedAudit { index: self, store })
    }

    /// The operation records, each change of which is put on the index. `clock` tells whether
    /// a grant still counts when the operation is reserved.
    pub(crate) fn operations<'a>(
        &'a self,
        clock: &'a dyn ClockPort,
    ) -> Result<IndexedOperations<'a>, Failure> {
        let mut lock = self.lock()?;
        self.settle_index(&mut lock)?;
        let store = FileIdempotencyStore::open(&self.paths.operations);
        let store = store.map_err(Failure::Refused)?;
        Ok(IndexedOperations {
            index: self,
            clock,
            store,
        })
    }

    /// As [`RequestLog::send`], and the request is on the index before it is sent. `log` has to
    /// be that of these records, and the stores in `ports` have to come from here.
    pub fn send(
        &self,
        log: &RequestLog<'_>,
        ports: &mut ExecutePorts<'_>,
        request: &AuthorityRequest,
    ) -> Result<ExecutorOutcome, Refusal> {
        let key = OperationKey::for_request(request);
        log.send_by(ports, request, |store| {
            let stored = self.write(RecordFile::Requests, || {
                let records = self.records.read().map_err(changed)?;
                if records.operations.current.contains_key(key.as_str()) {
                    return Err(rejected("the operation is on record by now"));
                }
                store()
            });
            match stored.map_err(to_port)? {
                (day, true) => Ok(day),
                // Then it went somewhere else.
                (_, false) => Err(rejected("the request is not in these records")),
            }
        })
    }

    /// Registers one version of a grant, if the Owner approved it. `identity` is asked once,
    /// before anybody has to wait. `repositories` are those that the policy lists.
    pub fn register(
        &self,
        identity: &dyn IdentityPort,
        repositories: &[String],
        grant: Grant,
    ) -> Result<Done, Failure> {
        let status = identity.verify(&grant).map_err(Failure::Refused)?;
        let is_approved = status.verified_issuer && status.verified_approval;
        let is_listed = repositories.contains(&grant.resource);
        let answer = Arc::new(OneAnswer::new(grant.clone(), Ok(status)));
        let (_, is_new) = self.write(RecordFile::Grants, || {
            let records = self.records.read().map_err(changed)?;
            let is_revoked = is_revoked(&records.revocations, &grant.grant_id, grant.version);
            let is_known = records.grants.contains(&grant);
            if is_known && is_approved && is_listed && !is_revoked {
                return Ok(());
            }
            let names = repositories.to_vec();
            let revocations =
                Revocations::open(&self.paths.revocations, Arc::new(|_, _| Ok(None)))?;
            FileRegistry::open(&self.paths.grants, answer, names, revocations)?
                .register_verified(grant)
        })?;
        Ok(if is_new { Done::Now } else { Done::Before })
    }

    /// Takes one version of a grant back, if the Owner approved that. `approved` is asked once,
    /// as above, with the grant if it is registered. It counts as soon as it is on record,
    /// also when it does not get on the index.
    pub fn revoke(
        &self,
        approved: &dyn Fn(&str, Option<&Grant>) -> Approved,
        revocation: &Revocation,
    ) -> Result<Done, Failure> {
        let registered = |files: &RecordFiles| {
            let grants = files.read()?.grants;
            let is_ours =
                |g: &Grant| g.grant_id == revocation.grant_id && g.version == revocation.version;
            Ok(grants.into_iter().find(is_ours))
        };
        let grant = self.checked(registered)?;
        let reference = &revocation.approval_ref;
        let answer = Once::new(
            (reference.clone(), grant.clone()),
            approved(reference, grant.as_ref()),
        );
        let (_, is_new) = self.write(RecordFile::Revocations, move || {
            if registered(&self.records).map_err(changed)? != grant {
                return Err(rejected("it was registered in the meantime; do it again"));
            }
            let approved = move |reference: &str, grant: Option<&Grant>| {
                answer.to(&(reference.to_owned(), grant.cloned()))
            };
            let revocations = Revocations::open(&self.paths.revocations, Arc::new(approved))?;
            self.records
                .registry([], revocations)?
                .revoke_approved(revocation)
        })?;
        Ok(if is_new { Done::Now } else { Done::Before })
    }

    /// Writes down what the Owner settled, if it still fits the other records. Whoever calls
    /// this has checked the proof of the Owner before.
    pub fn settle(&self, settlement: &Settlement) -> Result<(), Failure> {
        let written = self.write(RecordFile::Settlements, || {
            let registry = self.own_registry().map_err(changed)?;
            can_settle(&self.records, &registry, settlement).map_err(|why| rejected(why.why))?;
            let after = self.records.text(RecordFile::Settlements).len();
            let line = settlement.to_line(after);
            let line = line.ok_or_else(|| rejected("the settlement is not valid"))?;
            add(&self.paths.settlements, &line)
        });
        written.map(|_| ())
    }

    // --- One step ---

    /// Lets `act` write one line to this file, or none. Says whether it did.
    pub(crate) fn write<T>(
        &self,
        file: RecordFile,
        act: impl FnOnce() -> Result<T, PortError>,
    ) -> Result<(T, bool), Failure> {
        let mut lock = self.lock()?;
        self.settle_index(&mut lock)?;
        let before = self.texts();
        let result = act();
        self.records.read().map_err(Failure::Stopped)?;
        for other in RecordFile::ALL {
            // That it begins with what was there before is sure: it was read like that.
            let more = &self.records.text(other)[before[&other].len()..];
            let most = usize::from(other == file);
            if more.matches('\n').count() > most {
                let why = "more was written than this program did";
                let mismatch = Mismatch::of(Comparison::RecordAndIndex(other), why);
                return Err(Failure::Stopped(mismatch));
            }
        }
        let is_written = self.records.text(file) != before[&file];
        if !is_written {
            let result = result.map_err(Failure::Refused)?;
            return Ok((result, false));
        }
        if let Err(PortError::Unavailable(_)) = result {
            // It is there, but perhaps not on the disk.
            return Err(Failure::NotIndexed(file));
        }
        self.add_entry(&mut lock, file)?;
        let result = result.map_err(Failure::Refused)?;
        Ok((result, true))
    }

    /// Waits for the others, but not for ever.
    fn lock(&self) -> Result<Lock, Failure> {
        let begin = Instant::now();
        let file = loop {
            let mut options = OpenOptions::new();
            let file = keep_others_from_writing(options.read(true).append(true))
                .and_then(|options| options.open(&self.file));
            match file {
                Ok(file) => break file,
                Err(why) if !is_taken(&why) => return stopped("it cannot be opened"),
                Err(_) if begin.elapsed() >= self.wait => return Err(Failure::Busy),
                Err(_) => thread::sleep(BETWEEN_TRIES),
            }
        };
        // As long as it is open, neither the file nor its folder can be exchanged.
        if real_path(&self.folder).as_ref() != Some(&self.folder) || !is_plain_file(&self.file) {
            return stopped("it is not where it was");
        }
        if !has_one_name(&self.file) {
            return stopped("it has another name as well");
        }
        Ok(Lock(file))
    }

    fn compare(&self, lock: &mut Lock) -> Result<Found, Failure> {
        let text = lock.read()?;
        let last = Entry::last_of(&text);
        let last = last.ok_or_else(|| index("it is not as it was written"))?;
        if !text.starts_with(self.seen.borrow().as_str()) {
            return stopped("it does not hold what was read from it before");
        }
        *self.seen.borrow_mut() = text;
        self.records.read().map_err(Failure::Stopped)?;

        let mut more = Vec::new();
        for file in RecordFile::ALL {
            let text = self.records.text(file);
            let State { length, sha256 } = &last.states[&file];
            let differs = |why| {
                let mismatch = Mismatch::of(Comparison::RecordAndIndex(file), why);
                Err(Failure::Stopped(mismatch))
            };
            let Some(known) = text.as_bytes().get(..*length) else {
                return differs("the file is shorter than the index says");
            };
            if digest(known) != *sha256 {
                return differs("the file is not what the index says");
            }
            let lines = text.as_bytes()[*length..].iter();
            more.extend(lines.filter(|b| **b == b'\n').map(|_| file));
            if more.len() > 1 {
                return differs("there is more than one line that the index does not know");
            }
        }
        let Some(file) = more.pop() else {
            return Ok(Found::Same);
        };
        // That something waits for the Owner contradicts nothing.
        let registry = self.own_registry().map_err(Failure::Stopped)?;
        standings(&self.records, &registry).map_err(Failure::Stopped)?;
        Ok(Found::OneMore(file))
    }

    /// Afterwards the records are what the last entry says.
    fn settle_index(&self, lock: &mut Lock) -> Result<(), Failure> {
        let Found::OneMore(file) = self.compare(lock)? else {
            return Ok(());
        };
        // Whoever wrote it may not have got as far as this.
        let record = OpenOptions::new()
            .append(true)
            .open(self.records.path(file));
        let synced = record.and_then(|record| record.sync_data());
        synced.map_err(|_| Failure::NotIndexed(file))?;
        self.add_entry(lock, file)
    }

    /// What the records hold now, as it was read last.
    fn add_entry(&self, lock: &mut Lock, file: RecordFile) -> Result<(), Failure> {
        let before = self.seen.borrow().clone();
        let last = Entry::last_of(&before).ok_or(Failure::NotIndexed(file))?;
        let line = last.next(&self.records).to_line();
        let written = (self.write)(&mut lock.0, &line);
        let after = before + &line;
        // A disk that says so is not enough.
        if written.is_err() || lock.read()? != after {
            return Err(Failure::NotIndexed(file));
        }
        *self.seen.borrow_mut() = after;
        Ok(())
    }

    fn texts(&self) -> BTreeMap<RecordFile, String> {
        let all = RecordFile::ALL.into_iter();
        all.map(|file| (file, self.records.text(file))).collect()
    }

    /// Gives the answers that the files give: every repository in them is listed.
    fn own_registry(&self) -> Result<FileRegistry, Mismatch> {
        let grants = self.records.read()?.grants.into_iter();
        let names: Vec<String> = grants.map(|grant| grant.resource).collect();
        let cannot = |_| Mismatch::of(Comparison::Readable(RecordFile::Grants), "it is gone");
        let revocations = Revocations::open(&self.paths.revocations, Arc::new(|_, _| Ok(None)));
        let revocations = revocations.map_err(cannot)?;
        self.records.registry(names, revocations).map_err(cannot)
    }

    /// Whether the grant that let the operation through still counts at this time. That is
    /// for the rules of the engine to say, so they are asked and not written down again here.
    fn is_still_granted(&self, key: &str, version: u64, now: &str) -> Result<bool, Mismatch> {
        let registry = self.own_registry()?;
        let events = self.records.read()?.events;
        let is_ours = |event: &&AuditEvent| {
            event.operation_key.as_str() == key && matches!(event.decision, Decision::Allowed(_))
        };
        let Some(event) = events.iter().rev().find(is_ours) else {
            return Ok(false);
        };
        let request = AuthorityRequest {
            subject: event.subject.clone(),
            action: Action::PrMerge,
            resource: event.resource.clone(),
            target: event.target.clone(),
            pr_number: None,
            head_sha: event.head_sha.clone(),
            asset: None,
        };
        // The latest one of its scope, and whether it is revoked.
        let Ok(Some(grant)) = registry.grant(&request) else {
            return Ok(false);
        };
        let is_named = event.grant_id.as_ref() == Some(&grant.grant_id)
            && event.grant_version == Some(version)
            && grant.version == version;
        Ok(is_named && counts(request, grant, now))
    }
}

/// Whether the engine has nothing to say against this grant at this time. All the other
/// evidence was judged before and is left out here, so the answer is always a refusal, and
/// it has to be for nothing but what was left out.
///
/// The engine only tells the most severe reasons, and what is left out is denied. So a rule
/// about the grant that made a request wait, or blocked it, would not be seen here. There is
/// none; `s_p3_04_19_rules_about_the_grant_deny` fails if there ever is one.
fn counts(request: AuthorityRequest, grant: Grant, now: &str) -> bool {
    let snapshot = RequestSnapshot {
        request,
        now: Some(now.to_owned()),
        grant: Some(grant),
        identity: None,
        certification: None,
        policy: None,
        platform: None,
    };
    let Decision::Denied(why) = evaluate_core(&snapshot) else {
        return false;
    };
    let left_out = ["identity", "certification", "policy", "platform"];
    let left_out = left_out.map(|name| format!("{name} evidence is missing"));
    why.reason
        .split("; ")
        .all(|reason| left_out.iter().any(|r| r == reason))
}

impl Lock {
    fn read(&mut self) -> Result<String, Failure> {
        let mut text = String::new();
        let read = self.0.seek(SeekFrom::Start(0));
        let read = read.and_then(|_| self.0.read_to_string(&mut text));
        read.map_err(|_| index("it cannot be read"))?;
        Ok(text)
    }
}

/// The folder of the index, without any link on the way. It is neither that of a record nor
/// above or below it, so whoever puts one of them back does not put back both.
pub(crate) fn place(paths: &RecordPaths, index: &Path) -> Result<PathBuf, Failure> {
    let not = |why| Err(Failure::Place(why));
    if !index.is_absolute() {
        return not("is not named by its full path");
    }
    let (Some(folder), Some(name)) = (index.parent(), index.file_name()) else {
        return not("is not the name of a file");
    };
    // Behind a colon is a part of another file.
    if name.to_str().map_or(true, |name| name.contains(':')) {
        return not("has a name that cannot be used");
    }
    if !folder.is_dir() {
        return not("is in a folder that is not there");
    }
    if !is_on_its_disk(folder) {
        return not("is not on the local disk that its path names");
    }
    let Some(folder) = real_path(folder) else {
        return not("has a name that cannot be used");
    };
    for file in RecordFile::ALL {
        let of_record = paths.of(file).parent().and_then(real_path);
        let Some(of_record) = of_record else {
            return not("belongs to records whose folder is not there");
        };
        if folder.starts_with(&of_record) || of_record.starts_with(&folder) {
            return not("is in the folder of a record, or above or below it");
        }
    }
    Ok(folder)
}

// --- The lines ---

/// How one file was.
struct State {
    length: usize,
    sha256: String,
}

struct Entry {
    number: u64,
    previous: String,
    states: BTreeMap<RecordFile, State>,
}

const NAMES: [(RecordFile, &str); 6] = [
    (RecordFile::Requests, "requests"),
    (RecordFile::Operations, "operations"),
    (RecordFile::Audit, "audit"),
    (RecordFile::Grants, "grants"),
    (RecordFile::Revocations, "revocations"),
    (RecordFile::Settlements, "settlements"),
];

/// The first line of an index for these records, as they are now. Only for the very first
/// start, right after the six files were made, and refused if there is already something in
/// one of them; this makes no file. That there was none of the seven before is checked by
/// `creation`.
pub fn first_entry(paths: &RecordPaths) -> Result<String, Mismatch> {
    let records = RecordFiles::new(paths.clone());
    records.read()?;
    for file in RecordFile::ALL {
        // The audit has no first line of its own.
        let most = usize::from(file != RecordFile::Audit);
        if records.text(file).matches('\n').count() > most {
            let why = "there is something in it, so it was not just made";
            return Err(Mismatch::of(Comparison::RecordAndIndex(file), why));
        }
    }
    Ok(Entry::of(&records, 1, NO_DIGEST.to_owned()).to_line())
}

impl Entry {
    fn of(records: &RecordFiles, number: u64, previous: String) -> Self {
        let states = RecordFile::ALL.into_iter().map(|file| {
            let text = records.text(file);
            let (length, sha256) = (text.len(), digest(text.as_bytes()));
            (file, State { length, sha256 })
        });
        Self {
            number,
            previous,
            states: states.collect(),
        }
    }

    fn next(&self, records: &RecordFiles) -> Self {
        let previous = digest(self.to_line().as_bytes());
        Self::of(records, self.number + 1, previous)
    }

    /// In a fixed order: that of a `serde_json` object depends on how the library was built.
    fn to_line(&self) -> String {
        let states = NAMES.map(|(file, name)| {
            let State { length, sha256 } = &self.states[&file];
            format!("\"{name}\":{{\"length\":{length},\"sha256\":\"{sha256}\"}}")
        });
        let (number, previous) = (self.number, &self.previous);
        let states = states.join(",");
        format!("{{\"number\":{number},\"previous\":\"{previous}\",{states}}}\n")
    }

    /// Only a line exactly as [`Entry::to_line`] writes it, its end included.
    fn from_line(line: &str) -> Option<Self> {
        let value: Value = serde_json::from_str(line).ok()?;
        let mut states = BTreeMap::new();
        for (file, name) in NAMES {
            let state = value.get(name)?;
            let length = usize::try_from(state.get("length")?.as_u64()?).ok()?;
            let sha256 = state.get("sha256")?.as_str()?.to_owned();
            states.insert(file, State { length, sha256 });
        }
        let entry = Self {
            number: value.get("number")?.as_u64()?,
            previous: value.get("previous")?.as_str()?.to_owned(),
            states,
        };
        (entry.to_line() == line).then_some(entry)
    }

    /// `None` unless every line is whole and follows the one before.
    fn last_of(text: &str) -> Option<Self> {
        let (mut last, mut number, mut previous) = (None, 0, NO_DIGEST.to_owned());
        for line in text.split_inclusive('\n') {
            number += 1;
            let entry = Self::from_line(line)?;
            if entry.number != number || entry.previous != previous {
                return None;
            }
            previous = digest(line.as_bytes());
            last = Some(entry);
        }
        last
    }
}

// --- The stores of the engine, with the index ---

pub struct IndexedAudit<'a> {
    index: &'a RecordIndex,
    store: FileAuditStore,
}

impl AuditStorePort for IndexedAudit<'_> {
    fn next_decision_id(&mut self) -> Result<String, PortError> {
        self.store.next_decision_id()
    }

    fn append(&mut self, event: &AuditEvent) -> Result<(), PortError> {
        let written = self
            .index
            .write(RecordFile::Audit, || self.store.append(event));
        written.map(|_| ()).map_err(to_port)
    }
}

pub struct IndexedOperations<'a> {
    index: &'a RecordIndex,
    clock: &'a dyn ClockPort,
    store: FileIdempotencyStore,
}

impl IndexedOperations<'_> {
    fn end(
        &mut self,
        act: impl FnOnce(&mut FileIdempotencyStore) -> Result<(), PortError>,
    ) -> Result<(), PortError> {
        let store = &mut self.store;
        let written = self.index.write(RecordFile::Operations, || act(store));
        written.map(|_| ()).map_err(to_port)
    }
}

impl IdempotencyStorePort for IndexedOperations<'_> {
    fn state(&self, key: &OperationKey) -> Result<Option<OperationRecord>, PortError> {
        self.store.state(key)
    }

    /// After an error it is not to be sent, whether or not it is on record as in flight.
    fn reserve(
        &mut self,
        key: &OperationKey,
        version: u64,
        reserved_at: &str,
    ) -> Result<Option<OperationRecord>, PortError> {
        let (index, clock, store) = (self.index, self.clock, &mut self.store);
        let written = index.write(RecordFile::Operations, || {
            if store.state(key)?.is_none() {
                // It may have been taken back or have run out since it was let through, also
                // while this program was waiting for the others.
                let now = clock.now_utc()?;
                let are_times = is_time(&now) && is_time(reserved_at);
                // Times that are written like this sort by time.
                if !are_times || *now < *reserved_at {
                    return Err(rejected("it is not known what time it is"));
                }
                let is_granted = index.is_still_granted(key.as_str(), version, &now);
                if !is_granted.map_err(changed)? {
                    return Err(rejected("the grant does not count any more"));
                }
            }
            store.reserve(key, version, reserved_at)
        });
        written.map(|(record, _)| record).map_err(to_port)
    }

    fn complete(
        &mut self,
        key: &OperationKey,
        version: u64,
        outcome: ExecutorOutcome,
        decision_id: &str,
    ) -> Result<(), PortError> {
        self.end(|store| store.complete(key, version, outcome, decision_id))
    }

    fn release(&mut self, key: &OperationKey, version: u64) -> Result<(), PortError> {
        self.end(|store| store.release(key, version))
    }

    fn in_flight(&self) -> Result<Vec<(String, OperationRecord)>, PortError> {
        self.store.in_flight()
    }
}

// --- What was asked before ---

/// One answer to one question. Whatever is asked first uses it up.
struct Once<Q, A> {
    question: Q,
    answer: Mutex<Option<Result<A, PortError>>>,
}

impl<Q: PartialEq, A> Once<Q, A> {
    fn new(question: Q, answer: Result<A, PortError>) -> Self {
        let answer = Mutex::new(Some(answer));
        Self { question, answer }
    }

    fn to(&self, question: &Q) -> Result<A, PortError> {
        let answer = self.answer.lock();
        let answer = answer.unwrap_or_else(PoisonError::into_inner).take();
        let unknown = || Err(PortError::Unavailable("this was not asked".to_owned()));
        answer
            .filter(|_| *question == self.question)
            .unwrap_or_else(unknown)
    }
}

/// What the platform said of one grant, for the registry, which asks while it writes.
pub struct OneAnswer(Once<Grant, IdentityStatus>);

impl OneAnswer {
    pub fn new(grant: Grant, answer: Result<IdentityStatus, PortError>) -> Self {
        Self(Once::new(grant, answer))
    }
}

impl IdentityPort for OneAnswer {
    fn verify(&self, grant: &Grant) -> Result<IdentityStatus, PortError> {
        self.0.to(grant)
    }
}

// --- Small things ---

fn is_revoked(records: &[RevocationRecord], grant_id: &str, version: u64) -> bool {
    records.iter().any(|record| {
        matches!(record, RevocationRecord::Revoked(it)
            if it.grant_id == grant_id && it.version == version)
    })
}

fn add(path: &Path, line: &str) -> Result<(), PortError> {
    let file = OpenOptions::new().append(true).open(path);
    let written = file.and_then(|mut file| {
        file.write_all(line.as_bytes())?;
        file.sync_data()
    });
    written.map_err(|_| PortError::Unavailable("may not have been written".to_owned()))
}

fn index(why: &'static str) -> Failure {
    Failure::Stopped(Mismatch::of(Comparison::Index, why))
}

fn stopped<T>(why: &'static str) -> Result<T, Failure> {
    Err(index(why))
}

fn changed(_: Mismatch) -> PortError {
    PortError::Unavailable("the records changed meanwhile".to_owned())
}

fn rejected(why: &str) -> PortError {
    PortError::Rejected(why.to_owned())
}
