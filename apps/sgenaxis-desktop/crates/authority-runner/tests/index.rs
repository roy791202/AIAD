//! The index of the record files: every write goes through it, and whatever does not match
//! it stops everything. The files are made by the engine itself. Recorded answers and fakes
//! only: nothing here connects anywhere or merges anything.
//!
//! The sources of the crate are taken in here as they are, because nobody else may choose how
//! long it waits or put something in the place of the disk.
#![allow(dead_code)]
#[path = "../../authority/tests/support/mod.rs"]
mod support;

#[path = "../src/alone.rs"]
mod alone;
#[path = "../src/assembly.rs"]
mod assembly;
#[path = "../src/clock.rs"]
mod clock;
#[path = "../src/comparison.rs"]
mod comparison;
#[path = "../src/creation.rs"]
mod creation;
#[path = "../src/enablement.rs"]
mod enablement;
#[path = "../src/fingerprint.rs"]
mod fingerprint;
#[path = "../src/gh_runner.rs"]
mod gh_runner;
#[path = "../src/local_stop.rs"]
mod local_stop;
#[path = "../src/notice.rs"]
mod notice;
#[path = "../src/own_file.rs"]
mod own_file;
#[path = "../src/policy.rs"]
mod policy;
#[path = "../src/policy_file.rs"]
mod policy_file;
#[path = "../src/record_files.rs"]
mod record_files;
#[path = "../src/record_index.rs"]
mod record_index;
#[path = "../src/request_log.rs"]
mod request_log;
#[path = "../src/settlement.rs"]
mod settlement;
#[path = "../src/trusted_file.rs"]
mod trusted_file;

use comparison::{agree, standings, Comparison, Mismatch, Standing};
use eluslot_authority::adapters::audit_file::FileAuditStore;
use eluslot_authority::adapters::certification_fake::FakeCertification;
use eluslot_authority::adapters::clock_fixed::FixedClock;
use eluslot_authority::adapters::idempotency_file::FileIdempotencyStore;
use eluslot_authority::adapters::identity_mock::MockIdentity;
use eluslot_authority::adapters::merge_fake::{FakeMergeExecutor, MergeAnswer};
use eluslot_authority::adapters::platform_fake::FakePlatformStatus;
use eluslot_authority::adapters::policy_fake::FakePolicy;
use eluslot_authority::adapters::registry::revocation::{Revocation, Revocations};
use eluslot_authority::adapters::registry::FileRegistry;
use eluslot_authority::app::evaluate::EvaluatePorts;
use eluslot_authority::app::execute::ExecutePorts;
use eluslot_authority::core::contracts::*;
use eluslot_authority::ports::*;
use record_files::{RecordFile, RecordFiles, RecordPaths};
use record_index::{first_entry, Done, Failure, Found, OneAnswer, RecordIndex};
use request_log::RequestLog;
use serde_json::Value;
use settlement::{Settlement, SettlementKind, HEADER};
use sha2::{Digest, Sha256};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use support::{qualified_merge_snapshot, HEAD};

const NOW: &str = "2026-12-15T12:00:00Z";
/// Of every grant here.
const EXPIRES: &str = "2026-12-31T00:00:00Z";
const MERGED: &str = "0000000000000000000000000000000000000001";
const PROOF: &str = "pull/9/review/12/commit/1111111111111111111111111111111111111111";
const SHORT: Duration = Duration::from_millis(150);

// --- One set of files -----------------------------------------------------------------------

/// Six records in a folder, and their index in another one.
struct Site {
    folder: PathBuf,
}

type Content = BTreeMap<String, Option<Vec<u8>>>;

fn pull(number: u64) -> AuthorityRequest {
    AuthorityRequest {
        pr_number: Some(number),
        ..qualified_merge_snapshot().request
    }
}

fn key(number: u64) -> String {
    OperationKey::for_request(&pull(number)).as_str().to_owned()
}

fn version(version: u64) -> Grant {
    Grant {
        version,
        ..qualified_merge_snapshot().grant.unwrap()
    }
}

fn identity() -> MockIdentity {
    MockIdentity::default()
        .with_issuer("owner")
        .with_approval("owner", "approval-1")
}

fn repositories() -> Vec<String> {
    vec!["example/repo".to_owned()]
}

fn revocation(version: u64) -> Revocation {
    Revocation {
        grant_id: "grant-1".into(),
        version,
        reason: "no longer needed".into(),
        revoked_at: NOW.into(),
        approval_ref: PROOF.into(),
    }
}

/// The Owner approved to revoke this version.
fn approval(version: i64) -> Vec<(String, FieldValue)> {
    let text = |text: &str| FieldValue::Text(text.into());
    vec![
        ("grant_id".to_owned(), text("grant-1")),
        ("version".to_owned(), FieldValue::Integer(version)),
        ("reason".to_owned(), text("no longer needed")),
        ("revoked_at".to_owned(), text(NOW)),
    ]
}

fn settlement(number: u64, kind: SettlementKind) -> Settlement {
    Settlement {
        operation_key: key(number),
        grant_id: "grant-1".into(),
        version: 1,
        kind,
        conclusion: "not merged".into(),
        settled_at: NOW.into(),
        approval_ref: PROOF.into(),
    }
}

fn event(number: u64, decision: Decision) -> AuditEvent {
    let (request, sample) = (pull(number), qualified_merge_snapshot());
    let policy = sample.policy.unwrap();
    let is_allowed = matches!(decision, Decision::Allowed(_));
    AuditEvent {
        decision_id: String::new(),
        subject: request.subject.clone(),
        action: request.action.as_str().into(),
        resource: request.resource.clone(),
        target: request.target.clone(),
        decision,
        operation_key: OperationKey::for_request(&request),
        time: NOW.into(),
        grant_id: is_allowed.then(|| "grant-1".into()),
        grant_version: is_allowed.then_some(1),
        head_sha: request.head_sha.clone(),
        policy_digest: policy.policy_digest,
        loop_fingerprint: policy.loop_fingerprint,
        external_operation_id: None,
    }
}

fn why(reason: &str) -> Rationale {
    Rationale {
        reason: reason.into(),
        evidence_refs: vec!["test".into()],
    }
}

fn denied(number: u64) -> AuditEvent {
    event(number, Decision::Denied(why("not today")))
}

fn allowed(number: u64) -> AuditEvent {
    event(number, Decision::Allowed(why("all in order")))
}

fn append(audit: &mut dyn AuditStorePort, mut event: AuditEvent) -> Result<(), PortError> {
    event.decision_id = audit.next_decision_id()?;
    audit.append(&event)
}

type Writes = Arc<dyn Fn(&mut File, &str) -> io::Result<()> + Send + Sync>;

fn plainly() -> Writes {
    Arc::new(|file, line| {
        file.write_all(line.as_bytes())?;
        file.sync_data()
    })
}

impl Site {
    /// As the first start will make it, with one grant.
    fn new(name: &str) -> Self {
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join("authority_runner_index")
            .join(name);
        if folder.exists() {
            fs::remove_dir_all(&folder).unwrap();
        }
        fs::create_dir_all(folder.join("records")).unwrap();
        fs::create_dir_all(folder.join("index")).unwrap();
        let site = Self { folder };
        let paths = site.paths();
        RequestLog::create(&paths.requests, &FixedClock::new(NOW)).unwrap();
        FileIdempotencyStore::create(&paths.operations).unwrap();
        FileAuditStore::open(&paths.audit).unwrap();
        FileRegistry::create(&paths.grants).unwrap();
        Revocations::create(&paths.revocations).unwrap();
        fs::write(&paths.settlements, HEADER).unwrap();
        fs::write(site.index_file(), first_entry(&paths).unwrap()).unwrap();
        let done = site
            .index()
            .register(&identity(), &repositories(), version(1));
        assert_eq!(done, Ok(Done::Now));
        site
    }

    fn path(&self, file: RecordFile) -> PathBuf {
        self.folder.join("records").join(format!("{file:?}.jsonl"))
    }

    fn index_file(&self) -> PathBuf {
        self.folder.join("index").join("index.jsonl")
    }

    fn paths(&self) -> RecordPaths {
        RecordPaths {
            requests: self.path(RecordFile::Requests),
            operations: self.path(RecordFile::Operations),
            audit: self.path(RecordFile::Audit),
            grants: self.path(RecordFile::Grants),
            revocations: self.path(RecordFile::Revocations),
            settlements: self.path(RecordFile::Settlements),
        }
    }

    /// What a program that was just started finds.
    fn index(&self) -> RecordIndex {
        RecordIndex::open(&self.paths(), &self.index_file()).unwrap()
    }

    fn impatient(&self, writes: Writes) -> RecordIndex {
        RecordIndex::with(&self.paths(), &self.index_file(), SHORT, writes).unwrap()
    }

    fn registry(&self) -> FileRegistry {
        let revocations = self.path(RecordFile::Revocations);
        let revocations = Revocations::open(revocations, Arc::new(|_, _| Ok(None))).unwrap();
        let grants = self.path(RecordFile::Grants);
        FileRegistry::open(grants, Arc::new(identity()), repositories(), revocations).unwrap()
    }

    fn append(&self, event: AuditEvent) {
        append(&mut self.index().audit().unwrap(), event).unwrap();
    }

    /// Past the index, as when the program ended right after it.
    fn append_past(&self, event: AuditEvent) {
        let mut audit = FileAuditStore::open(self.path(RecordFile::Audit)).unwrap();
        append(&mut audit, event).unwrap();
    }

    fn look(&self) -> Result<Found, Failure> {
        let before = self.content();
        let found = self.index().look();
        assert_eq!(self.content(), before);
        found
    }

    /// The comparison that failed. Neither looking nor trying to write changes anything.
    fn mismatch(&self) -> Comparison {
        let before = self.content();
        let index = match RecordIndex::open(&self.paths(), &self.index_file()) {
            Ok(index) => index,
            Err(Failure::Stopped(why)) => return why.comparison,
            Err(other) => panic!("{other:?}"),
        };
        let Err(Failure::Stopped(why)) = index.look() else {
            panic!("it matches");
        };
        let same = || Err(Failure::Stopped(why.clone()));
        assert_eq!(index.checked(|_| Ok(())), same());
        let register = index.register(&identity(), &repositories(), version(9));
        assert_eq!(register, same().map(|()| Done::Now));
        let approved = |_: &str, _: Option<&Grant>| Ok(Some(approval(1)));
        let revoke = index.revoke(&approved, &revocation(1));
        assert_eq!(revoke, same().map(|()| Done::Now));
        let settled = index.settle(&settlement(7, SettlementKind::NotSent));
        assert_eq!(settled, same());
        assert!(index.audit().is_err() && index.operations(&FixedClock::new(NOW)).is_err());
        assert_eq!(self.content(), before);
        why.comparison
    }

    fn standing(&self, number: u64) -> Option<Standing> {
        let files = RecordFiles::new(self.paths());
        let found = standings(&files, &self.registry()).unwrap();
        let ours = found.iter().find(|o| o.operation_key == key(number));
        ours.map(|o| o.standing)
    }

    fn all_files(&self) -> Vec<PathBuf> {
        let records = RecordFile::ALL.into_iter().map(|file| self.path(file));
        records.chain([self.index_file()]).collect()
    }

    fn content(&self) -> Content {
        let files = self.all_files().into_iter();
        files
            .map(|f| (f.to_str().unwrap().to_owned(), fs::read(f).ok()))
            .collect()
    }

    fn records_only(&self) -> Content {
        let mut content = self.content();
        content.remove(self.index_file().to_str().unwrap());
        content
    }

    fn restore(&self, content: &Content) {
        for (file, content) in content {
            fs::write(file, content.as_ref().unwrap()).unwrap();
        }
    }

    fn lines(&self, file: &Path) -> Vec<String> {
        let text = fs::read_to_string(file).unwrap();
        text.split_inclusive('\n').map(str::to_owned).collect()
    }

    fn drop_lines(&self, file: &Path, count: usize) {
        let lines = self.lines(file);
        fs::write(file, lines[..lines.len() - count].concat()).unwrap();
    }

    fn entries(&self) -> usize {
        self.lines(&self.index_file()).len()
    }
}

// --- Sending, with somebody else writing at a certain moment --------------------------------

/// When somebody else takes the lock, for longer than anybody waits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum At {
    Never,
    Evaluate,
    /// Not that, but the grant has run out by the time that the lock is there.
    Expired,
    /// Not that, but the operation was reserved by somebody else since anybody looked.
    Late,
    Store,
    Judge,
    Reserve,
    Merge,
    Complete,
    Release,
}

/// Has the index file open, as another program that is writing.
fn held(file: &Path) -> File {
    let mut options = OpenOptions::new();
    options.append(true).share_mode(1).open(file).unwrap()
}

struct Other {
    file: PathBuf,
    at: At,
    lock: RefCell<Option<File>>,
}

impl Other {
    fn now(&self, moment: At) {
        if moment == self.at {
            *self.lock.borrow_mut() = Some(held(&self.file));
        }
    }
}

struct Platform<'a>(FakePlatformStatus, Cell<usize>, &'a Other);

impl PlatformStatusPort for Platform<'_> {
    fn status(&self, request: &AuthorityRequest) -> Result<PlatformStatus, PortError> {
        // Nobody waits for the platform while it has the lock.
        if self.2.lock.borrow().is_none() {
            drop(held(&self.2.file));
        }
        self.1.set(self.1.get() + 1);
        match self.1.get() {
            1 => self.2.now(At::Evaluate),
            2 => self.2.now(At::Judge),
            _ => {}
        }
        self.0.status(request)
    }
}

struct Merge<'a>(FakeMergeExecutor, &'a Other);

impl MergeExecutorPort for Merge<'_> {
    fn apply_merge(&mut self, operation: AuthorizedMerge) -> Result<MergeReceipt, PortError> {
        self.1.now(At::Merge);
        self.0.apply_merge(operation)
    }
}

struct Operations<'a>(&'a mut dyn IdempotencyStorePort, &'a Other);

impl IdempotencyStorePort for Operations<'_> {
    fn state(&self, key: &OperationKey) -> Result<Option<OperationRecord>, PortError> {
        if self.1.at == At::Late {
            return Ok(None);
        }
        if self.1.lock.borrow().is_none() {
            self.1.now(At::Store);
        }
        self.0.state(key)
    }
    fn reserve(
        &mut self,
        key: &OperationKey,
        version: u64,
        at: &str,
    ) -> Result<Option<OperationRecord>, PortError> {
        self.1.now(At::Reserve);
        self.0.reserve(key, version, at)
    }
    fn complete(
        &mut self,
        key: &OperationKey,
        version: u64,
        outcome: ExecutorOutcome,
        id: &str,
    ) -> Result<(), PortError> {
        self.1.now(At::Complete);
        self.0.complete(key, version, outcome, id)
    }
    fn release(&mut self, key: &OperationKey, version: u64) -> Result<(), PortError> {
        self.1.now(At::Release);
        self.0.release(key, version)
    }
    fn in_flight(&self) -> Result<Vec<(String, OperationRecord)>, PortError> {
        self.0.in_flight()
    }
}

fn open_pull() -> PlatformStatus {
    qualified_merge_snapshot().platform.unwrap()
}

fn merged() -> PlatformStatus {
    PlatformStatus {
        post_merge: GateState::Passed,
        remote: RemoteState::Applied {
            external_operation_id: "fake-merge-1".into(),
            result_ref: MERGED.into(),
            target: "develop".into(),
        },
        ..open_pull()
    }
}

/// The result, and how often the executor was called.
type Sent = (Result<ExecutorOutcome, Refusal>, usize);

/// Everything as in the program, but for the platform and the executor.
fn send(site: &Site, index: &RecordIndex, answer: MergeAnswer, at: At) -> Sent {
    send_from(&site.path(RecordFile::Requests), site, index, answer, at)
}

fn send_from(
    requests: &Path,
    site: &Site,
    index: &RecordIndex,
    answer: MergeAnswer,
    at: At,
) -> Sent {
    let sample = qualified_merge_snapshot();
    let other = Other {
        file: site.index_file(),
        at,
        lock: RefCell::default(),
    };
    let (platform, mut merge) = (
        FakePlatformStatus::new(open_pull()),
        FakeMergeExecutor::new(HEAD),
    );
    let after = match answer {
        MergeAnswer::Merge => merged(),
        _ => open_pull(),
    };
    platform.set_answers(vec![Ok(open_pull()), Ok(open_pull()), Ok(after)]);
    merge.set_answer(answer);
    let mut merge = Merge(merge, &other);
    let policy = FakePolicy::new("", "");
    policy.set_answer(Ok(sample.policy.unwrap()));
    let now = match at {
        At::Expired => EXPIRES,
        _ => NOW,
    };
    let in_lock = FixedClock::new(now);
    let (mut audit, mut operations) = match (index.audit(), index.operations(&in_lock)) {
        (Ok(audit), Ok(operations)) => (audit, operations),
        _ => return (Ok(ExecutorOutcome::Reconcile), 0),
    };
    let clock = FixedClock::new(NOW);
    let log = RequestLog::open(requests, &clock).unwrap();
    let mut ports = ExecutePorts {
        evidence: EvaluatePorts {
            registry: &site.registry(),
            identity: &identity(),
            certification: &FakeCertification::new(sample.certification.unwrap()),
            clock: &clock,
            policy: &policy,
            platform: &Platform(platform, Cell::new(0), &other),
            audit: &mut audit,
        },
        idempotency: &mut Operations(&mut operations, &other),
        merge: &mut merge,
        publish: None,
    };
    let result = index.send(&log, &mut ports, &pull(7));
    (result, merge.0.calls().len())
}

/// As the program will do it: only if all records agree. How often the executor was called.
fn send_if_all_agree(site: &Site) -> usize {
    let index = site.index();
    match index.checked(|files| agree(files, &site.registry())) {
        Ok(_) => send(site, &index, MergeAnswer::Merge, At::Never).1,
        Err(_) => 0,
    }
}

// --- 04-18: how the index looks -------------------------------------------------------------

#[test]
fn s_p3_04_18_index_says_what_the_records_hold() {
    let site = Site::new("looks");
    let (result, calls) = send(&site, &site.index(), MergeAnswer::Merge, At::Never);
    assert_eq!(
        (result, calls),
        (Ok(ExecutorOutcome::CompleteAndTrigger), 1)
    );
    let lines = site.lines(&site.index_file());
    // The files as they were made, the grant, and the six writes of a merge.
    assert_eq!(lines.len(), 2 + 6);
    let sha = |bytes: &[u8]| -> String {
        let hash = Sha256::digest(bytes);
        hash.iter().map(|b| format!("{b:02x}")).collect()
    };
    let mut previous = "0".repeat(64);
    for (i, line) in lines.iter().enumerate() {
        let entry: Value = serde_json::from_str(line).unwrap();
        assert_eq!(entry.as_object().unwrap().len(), 8, "{line}");
        assert_eq!(
            (&entry["number"], &entry["previous"]),
            (&(i + 1).into(), &previous.into())
        );
        previous = sha(line.as_bytes());
    }
    let last: Value = serde_json::from_str(lines.last().unwrap()).unwrap();
    for file in RecordFile::ALL {
        let bytes = fs::read(site.path(file)).unwrap();
        let said = &last[format!("{file:?}").to_lowercase()];
        assert_eq!(said["length"], bytes.len(), "{file:?}");
        assert_eq!(said["sha256"], sha(&bytes), "{file:?}");
    }
    assert_eq!(site.look(), Ok(Found::Same));
    assert_eq!(site.standing(7), Some(Standing::Passed));
    // It is not sent again, and nothing is written for that but the event.
    assert_eq!(
        send(&site, &site.index(), MergeAnswer::Merge, At::Never).1,
        0
    );
}

#[test]
fn s_p3_04_18_index_has_a_place_of_its_own() {
    let site = Site::new("place");
    let text = fs::read(site.index_file()).unwrap();
    let records = site.folder.join("records");
    fs::create_dir_all(records.join("below")).unwrap();
    let open = |index: &Path| RecordIndex::open(&site.paths(), index).err();
    for place in [
        records.join("index.jsonl"),
        records.join("below/index.jsonl"),
        site.folder.join("index.jsonl"),
        site.folder.join("index/../records/index.jsonl"),
    ] {
        fs::write(&place, &text).unwrap();
        let why = open(&place);
        assert!(matches!(why, Some(Failure::Place(_))), "{place:?} {why:?}");
        fs::remove_file(&place).unwrap();
    }
    let other_part = format!("{}:more", site.index_file().display());
    let places = [
        "index.jsonl",
        r"C:index.jsonl",
        r"\index.jsonl",
        "",
        &other_part,
    ];
    for place in places {
        let why = open(Path::new(place));
        assert!(matches!(why, Some(Failure::Place(_))), "{place:?} {why:?}");
    }
    // On this disk, but by a name that could lead to another computer.
    let path = site.index_file().to_str().unwrap().replace('/', "\\");
    let share = format!(r"\\localhost\{}$\{}", &path[..1], &path[3..]);
    let pipe = r"\\.\pipe\index.jsonl".to_owned();
    for place in [share, pipe] {
        let why = open(Path::new(&place));
        assert!(matches!(why, Some(Failure::Place(_))), "{place:?} {why:?}");
    }
    // Another name for the folder of the records is the same folder.
    let link = site.folder.join("link");
    let plain = |path: &Path| path.to_str().unwrap().replace('/', "\\");
    let made = Command::new("cmd")
        .args(["/d", "/c", "mklink", "/J", &plain(&link), &plain(&records)])
        .output()
        .unwrap();
    assert!(made.status.success());
    fs::write(link.join("index.jsonl"), &text).unwrap();
    assert!(matches!(
        open(&link.join("index.jsonl")),
        Some(Failure::Place(_))
    ));
    fs::remove_file(link.join("index.jsonl")).unwrap();
    fs::remove_dir(&link).unwrap();
    // One of the records is somewhere else, and there is the index too.
    let mut paths = site.paths();
    let elsewhere = site.folder.join("index/audit.jsonl");
    fs::copy(&paths.audit, &elsewhere).unwrap();
    paths.audit = elsewhere;
    let why = RecordIndex::open(&paths, &site.index_file()).err();
    assert!(matches!(why, Some(Failure::Place(_))), "{why:?}");
    fs::remove_file(&paths.audit).unwrap();
    assert_eq!(site.look(), Ok(Found::Same));
}

// --- 04-18: whatever does not match ---------------------------------------------------------

/// Something in every one of the six files.
fn filled(name: &str) -> Site {
    let site = Site::new(name);
    assert_eq!(
        send(&site, &site.index(), MergeAnswer::Merge, At::Never).1,
        1
    );
    site.append(allowed(8));
    let index = site.index();
    let settled = index.settle(&settlement(8, SettlementKind::NotSent));
    assert_eq!(settled, Ok(()));
    let done = index.register(&identity(), &repositories(), version(2));
    assert_eq!(done, Ok(Done::Now));
    let approved = |_: &str, _: Option<&Grant>| Ok(Some(approval(2)));
    assert_eq!(index.revoke(&approved, &revocation(2)), Ok(Done::Now));
    assert_eq!(site.look(), Ok(Found::Same));
    site
}

#[test]
fn s_p3_04_18_index_does_not_match() {
    let site = filled("lost");
    let whole = site.content();
    for file in RecordFile::ALL {
        let path = site.path(file);
        // A whole line less; without the index nobody would notice.
        site.drop_lines(&path, 1);
        assert_eq!(site.mismatch(), Comparison::RecordAndIndex(file));
        site.restore(&whole);
        // The last line is not complete.
        let bytes = fs::read(&path).unwrap();
        for less in [1, 9] {
            fs::write(&path, &bytes[..bytes.len() - less]).unwrap();
            let found = site.mismatch();
            assert_eq!(found, Comparison::Readable(file), "{less}");
        }
        fs::remove_file(&path).unwrap();
        assert_eq!(site.mismatch(), Comparison::Readable(file));
        site.restore(&whole);
    }
    assert_eq!(site.look(), Ok(Found::Same));
}

/// All of them together are as they once were, so they agree with each other.
#[test]
fn s_p3_04_18_older_records_stop_everything() {
    let site = Site::new("older");
    let before = site.records_only();
    assert_eq!(
        send(&site, &site.index(), MergeAnswer::Merge, At::Never).1,
        1
    );
    let index = fs::read(site.index_file()).unwrap();
    site.restore(&before);
    let files = RecordFiles::new(site.paths());
    assert!(agree(&files, &site.registry()).is_ok());
    assert!(matches!(site.mismatch(), Comparison::RecordAndIndex(_)));
    assert_eq!(send_if_all_agree(&site), 0);
    assert_eq!(fs::read(site.index_file()).unwrap(), index);
}

#[test]
fn s_p3_04_18_changed_record_stops_everything() {
    let site = filled("changed");
    let whole = site.content();
    for file in RecordFile::ALL {
        let path = site.path(file);
        let text = fs::read_to_string(&path).unwrap();
        let (from, to) = match file {
            RecordFile::Requests => ("T12:00:00Z", "T12:00:01Z"),
            RecordFile::Settlements => ("not merged", "was merged"),
            RecordFile::Audit => ("2026-12-15", "2026-12-14"),
            _ => ("\"version\":2,", "\"version\":3,"),
        };
        let changed = match file {
            // The ID of a line may be anything.
            RecordFile::Operations => {
                let at = text.find("\"id\":\"").unwrap() + 6;
                let new = if text.as_bytes()[at] == b'0' {
                    "1"
                } else {
                    "0"
                };
                format!("{}{new}{}", &text[..at], &text[at + 1..])
            }
            _ => text.replacen(from, to, 1),
        };
        assert_ne!(changed, text, "{file:?}");
        assert_eq!(changed.len(), text.len());
        fs::write(&path, changed).unwrap();
        assert_eq!(site.mismatch(), Comparison::RecordAndIndex(file));
        site.restore(&whole);
    }
}

#[test]
fn s_p3_04_18_damaged_index_stops_everything() {
    let site = filled("damaged");
    let whole = site.content();
    let file = site.index_file();
    let lines = site.lines(&file);
    let count = lines.len();
    let text = lines.concat();
    let with = |at: usize, line: String| {
        let mut lines = lines.clone();
        lines[at] = line;
        lines.concat()
    };
    let mut gap = lines.clone();
    gap.remove(count / 2);
    let mut first = lines.clone();
    first.remove(0);
    let mut swapped = lines.clone();
    swapped.swap(2, 3);
    let last = &lines[count - 1];
    let cases = [
        ("empty", String::new()),
        ("half a line", text[..text.len() - 20].to_owned()),
        ("no end", text[..text.len() - 1].to_owned()),
        ("a gap", gap.concat()),
        ("without the first", first.concat()),
        ("another order", swapped.concat()),
        ("the last one twice", format!("{text}{last}")),
        ("an empty line", format!("{text}\n")),
        ("no entry", format!("{text}{{}}\n")),
        (
            "another number",
            with(
                count - 1,
                last.replacen(
                    &format!("\"number\":{count}"),
                    &format!("\"number\":{}", count + 1),
                    1,
                ),
            ),
        ),
        ("a space", with(count - 1, last.replacen(',', ", ", 1))),
        (
            "a field more",
            with(count - 1, last.replacen('{', "{\"more\":1,", 1)),
        ),
        // What an earlier entry says is part of the chain.
        (
            "an earlier one",
            with(1, lines[1].replacen("\"length\":", "\"length\":1", 1)),
        ),
        ("other line ends", text.replace('\n', "\r\n")),
    ];
    for (case, text) in cases {
        assert_ne!(text, lines.concat(), "{case}");
        fs::write(&file, text).unwrap();
        assert_eq!(site.mismatch(), Comparison::Index, "{case}");
    }
    fs::write(&file, b"\xff\xfe\n").unwrap();
    assert_eq!(site.mismatch(), Comparison::Index);
    fs::remove_file(&file).unwrap();
    assert_eq!(site.mismatch(), Comparison::Index);
    assert!(!file.exists());
    fs::create_dir(&file).unwrap();
    assert_eq!(site.mismatch(), Comparison::Index);
    fs::remove_dir(&file).unwrap();
    site.restore(&whole);
    // Two names for the same file: it could be written past the lock of this one.
    let extra = site.folder.join("index/extra");
    fs::hard_link(&file, &extra).unwrap();
    assert_eq!(site.mismatch(), Comparison::Index);
    fs::remove_file(&extra).unwrap();
    assert_eq!(site.look(), Ok(Found::Same));
}

/// Another folder took the place of the one that was named.
#[test]
fn s_p3_04_18_index_that_was_moved_stops_everything() {
    let site = Site::new("moved");
    let index = site.index();
    assert_eq!(index.look(), Ok(Found::Same));
    let (folder, moved) = (site.folder.join("index"), site.folder.join("elsewhere"));
    fs::rename(&folder, &moved).unwrap();
    let plain = |path: &Path| path.to_str().unwrap().replace('/', "\\");
    let made = Command::new("cmd")
        .args(["/d", "/c", "mklink", "/J", &plain(&folder), &plain(&moved)])
        .output()
        .unwrap();
    assert!(made.status.success());
    let found = index.look();
    fs::remove_dir(&folder).unwrap();
    let Err(Failure::Stopped(why)) = found else {
        panic!("{found:?}");
    };
    assert_eq!(why.comparison, Comparison::Index);
}

/// In itself it is fine, but it is about other files, or about another time.
#[test]
fn s_p3_04_18_index_of_something_else_stops_everything() {
    let (site, other) = (filled("this_one"), filled("other_one"));
    let whole = site.content();
    fs::copy(other.index_file(), site.index_file()).unwrap();
    assert!(matches!(site.mismatch(), Comparison::RecordAndIndex(_)));
    site.restore(&whole);
    // Older by more than one write.
    for less in 2..site.entries() {
        site.drop_lines(&site.index_file(), less);
        let found = site.mismatch();
        assert!(matches!(found, Comparison::RecordAndIndex(_)), "{less}");
        site.restore(&whole);
    }
    // Longer: it has seen more than there is.
    site.append(denied(9));
    let longer = fs::read(site.index_file()).unwrap();
    site.restore(&whole);
    fs::write(site.index_file(), longer).unwrap();
    assert_eq!(
        site.mismatch(),
        Comparison::RecordAndIndex(RecordFile::Audit)
    );
}

/// A program that runs has seen what there was.
#[test]
fn s_p3_04_18_running_program_notices_what_went_back() {
    let site = Site::new("went_back");
    let index = site.index();
    let before = site.content();
    let mut audit = index.audit().unwrap();
    append(&mut audit, denied(7)).unwrap();
    let whole = site.content();
    // Only the index: a new program would take it for an interruption.
    fs::write(
        site.index_file(),
        before[site.index_file().to_str().unwrap()]
            .as_ref()
            .unwrap(),
    )
    .unwrap();
    let Err(Failure::Stopped(why)) = index.look() else {
        panic!("not noticed");
    };
    assert_eq!(why.comparison, Comparison::Index);
    assert!(append(&mut audit, denied(8)).is_err());
    // And all together.
    site.restore(&before);
    assert!(matches!(index.look(), Err(Failure::Stopped(_))));
    assert!(append(&mut audit, denied(8)).is_err());
    assert_eq!(site.content(), before);
    site.restore(&whole);
    assert_eq!(index.look(), Ok(Found::Same));
    assert!(append(&mut audit, denied(8)).is_ok());
}

// --- 04-19: cut off between the two ---------------------------------------------------------

/// What all files held right before each entry of the index was written.
fn every_moment(name: &str, answer: MergeAnswer) -> (Site, Vec<Content>) {
    let site = Arc::new(Site::new(name));
    let moments = Arc::new(Mutex::new(Vec::new()));
    let (of_site, of_moments) = (site.clone(), moments.clone());
    let write = plainly();
    let writes: Writes = Arc::new(move |file, line| {
        of_moments.lock().unwrap().push(of_site.content());
        write(file, line)
    });
    let index = RecordIndex::with(&site.paths(), &site.index_file(), SHORT, writes).unwrap();
    let _ = send(&site, &index, answer, At::Never);
    drop(index);
    let moments = moments.lock().unwrap().clone();
    let folder = site.folder.clone();
    (Site { folder }, moments)
}

/// After the record and before the index, at every write of a merge and of one that the
/// executor turned down: it goes on, and nothing is sent twice.
#[test]
fn s_p3_04_19_interrupted_before_the_index() {
    use RecordFile::{Audit, Operations, Requests};
    let result = [Audit, Requests, Audit, Operations, Audit, Operations];
    let rejected = [Audit, Requests, Audit, Operations, Operations, Audit];
    for (answer, files, name) in [
        (MergeAnswer::Merge, result, "cut_merged"),
        (MergeAnswer::Reject, rejected, "cut_rejected"),
    ] {
        let (site, moments) = every_moment(name, answer);
        assert_eq!(moments.len(), files.len());
        for (i, (moment, file)) in moments.iter().zip(files).enumerate() {
            let case = format!("{name} {i}");
            site.restore(moment);
            let records = site.records_only();
            let entries = site.entries();
            // Looking changes nothing.
            assert_eq!(site.look(), Ok(Found::OneMore(file)), "{case}");
            assert_eq!(site.index().checked(|_| Ok(())), Ok(()), "{case}");
            assert_eq!(site.records_only(), records, "{case}");
            assert_eq!(site.entries(), entries + 1, "{case}");
            assert_eq!(site.look(), Ok(Found::Same), "{case}");
            // The same when the next one writes.
            site.restore(moment);
            site.append(denied(9));
            assert_eq!(site.entries(), entries + 2, "{case}");

            site.restore(moment);
            // Turned down for certain and on record: that may be sent once more.
            let is_over = name == "cut_rejected" && i == 5;
            assert_eq!(send_if_all_agree(&site), usize::from(is_over), "{case}");
            if i >= 3 && !(name == "cut_rejected" && i >= 4) {
                // From the reservation on, not even without asking the records.
                site.restore(moment);
                let index = site.index();
                let (_, calls) = send(&site, &index, MergeAnswer::Merge, At::Never);
                assert_eq!(calls, 0, "{case}");
            }

            // Half of the entry, and half of the record.
            site.restore(moment);
            site.index().checked(|_| Ok(())).unwrap();
            let index = fs::read(site.index_file()).unwrap();
            fs::write(site.index_file(), &index[..index.len() - 30]).unwrap();
            assert_eq!(site.mismatch(), Comparison::Index, "{case}");
            site.restore(moment);
            let record = fs::read(site.path(file)).unwrap();
            fs::write(site.path(file), &record[..record.len() - 30]).unwrap();
            assert_eq!(site.mismatch(), Comparison::Readable(file), "{case}");
        }
    }
}

#[test]
fn s_p3_04_19_contradiction_is_not_put_on_the_index() {
    let site = Site::new("contradiction");
    let whole = site.content();
    // Reserved without having been let through.
    let mut operations = FileIdempotencyStore::open(site.path(RecordFile::Operations)).unwrap();
    let ours = OperationKey::for_request(&pull(7));
    assert_eq!(operations.reserve(&ours, 1, NOW), Ok(None));
    assert_eq!(site.mismatch(), Comparison::OperationsAndAudit);
    site.restore(&whole);
    // More than one line: in one file, or one each in two.
    site.append_past(denied(7));
    assert_eq!(site.look(), Ok(Found::OneMore(RecordFile::Audit)));
    let one = site.content();
    site.append_past(denied(8));
    assert_eq!(
        site.mismatch(),
        Comparison::RecordAndIndex(RecordFile::Audit)
    );
    site.restore(&one);
    site.registry().register_verified(version(2)).unwrap();
    assert!(matches!(site.mismatch(), Comparison::RecordAndIndex(_)));
    site.restore(&one);
    // A whole line that is none of this file.
    for line in ["{}\n", "\n"] {
        site.restore(&whole);
        let path = site.path(RecordFile::Audit);
        fs::write(
            &path,
            [&fs::read(&path).unwrap()[..], line.as_bytes()].concat(),
        )
        .unwrap();
        assert_eq!(site.mismatch(), Comparison::Readable(RecordFile::Audit));
    }
    // One line more, but what was before it is not the same.
    site.restore(&whole);
    site.append(denied(7));
    site.append_past(denied(8));
    let path = site.path(RecordFile::Audit);
    let text = fs::read_to_string(&path)
        .unwrap()
        .replacen("not today", "not ever", 1);
    fs::write(&path, text.replacen("not ever", "not  now ", 1)).unwrap();
    assert_eq!(
        site.mismatch(),
        Comparison::RecordAndIndex(RecordFile::Audit)
    );
}

/// While the Owner has to settle something, the index goes on, and so does what the Owner
/// does; but nothing is sent.
#[test]
fn s_p3_04_19_waiting_for_the_owner_is_no_contradiction() {
    let site = Site::new("waiting");
    site.append_past(allowed(8));
    assert_eq!(site.standing(8), Some(Standing::Unresolved));
    assert_eq!(send_if_all_agree(&site), 0);
    let index = site.index();
    let done = index.register(&identity(), &repositories(), version(2));
    assert_eq!(done, Ok(Done::Now));
    let approved = |_: &str, _: Option<&Grant>| Ok(Some(approval(2)));
    assert_eq!(index.revoke(&approved, &revocation(2)), Ok(Done::Now));
    assert_eq!(send_if_all_agree(&site), 0);
    assert_eq!(
        index.settle(&settlement(8, SettlementKind::NotSent)),
        Ok(())
    );
    let agreed = index.checked(|files| agree(files, &site.registry()));
    assert!(agreed.is_ok());
    assert_eq!(site.look(), Ok(Found::Same));
}

/// The record is written and its entry is not. Nothing is sent after that, and nothing is
/// called a success.
#[test]
fn s_p3_04_19_entry_that_cannot_be_written_sends_nothing() {
    for half in [false, true] {
        for fails_at in 1..=6 {
            let case = format!("{fails_at} {half}");
            let site = Site::new("no_entry");
            let count = AtomicUsize::new(0);
            let write = plainly();
            let writes: Writes = Arc::new(move |file, line| {
                if count.fetch_add(1, Ordering::SeqCst) + 1 != fails_at {
                    return write(file, line);
                }
                if half {
                    write(file, &line[..line.len() / 2])?;
                }
                Err(io::Error::other("disk is full"))
            });
            let index = site.impatient(writes);
            let (result, calls) = send(&site, &index, MergeAnswer::Merge, At::Never);
            assert_eq!(calls, usize::from(fails_at > 4), "{case}");
            assert_ne!(result, Ok(ExecutorOutcome::CompleteAndTrigger), "{case}");
            if half {
                assert_eq!(site.mismatch(), Comparison::Index, "{case}");
            } else {
                assert_eq!(site.index().checked(|_| Ok(())), Ok(()), "{case}");
            }
            assert_eq!(send_if_all_agree(&site), 0, "{case}");
        }
    }
}

/// Whether there is a record is looked at once more before the request is stored.
#[test]
fn s_p3_04_19_request_on_record_is_not_stored_again() {
    let site = Site::new("on_record");
    let (index, merge) = (site.index(), MergeAnswer::Merge);
    assert_eq!(send(&site, &index, merge.clone(), At::Never).1, 1);
    let requests = || fs::read(site.path(RecordFile::Requests)).unwrap();
    let before = requests();
    let late = send(&site, &index, merge, At::Late);
    assert!(matches!(late, (Err(Refusal::Blocked(_)), 0)), "{late:?}");
    assert_eq!(requests(), before);
}

/// The record itself is not written as it should be.
#[test]
fn s_p3_04_19_step_that_goes_wrong_is_not_put_on_the_index() {
    use RecordFile::{Audit, Requests};
    let site = Site::new("wrong");
    let whole = site.content();
    let path = site.path(Audit);
    site.append_past(denied(7));
    let line = fs::read_to_string(&path).unwrap();
    site.append_past(denied(8));
    let two = fs::read_to_string(&path).unwrap();
    site.restore(&whole);
    let failed = || PortError::Unavailable("disk".into());
    let index = || fs::read(site.index_file()).unwrap();
    let (before, is_shown) = (index(), |f: &Failure| !f.to_string().contains("example"));
    let write = |file: RecordFile, text: &str, result: Result<(), PortError>| {
        site.restore(&whole);
        let now = site.index();
        let done = now.write(file, || {
            fs::write(&path, text).unwrap();
            result
        });
        assert!(done.as_ref().err().map_or(true, is_shown));
        done.map(|(_, is_written)| is_written)
    };
    // Certainly not written.
    assert_eq!(
        write(Audit, "", Err(failed())),
        Err(Failure::Refused(failed()))
    );
    assert_eq!(write(Audit, "", Ok(())), Ok(false));
    // It is there, but the disk said that it may not be.
    let result = write(Audit, &line, Err(failed()));
    assert_eq!(result, Err(Failure::NotIndexed(Audit)));
    assert_eq!(site.look(), Ok(Found::OneMore(Audit)));
    assert_eq!(index(), before);
    // Half of it, more than it, or in the wrong file.
    for (file, text, comparison) in [
        (Audit, &line[..line.len() - 9], Comparison::Readable(Audit)),
        (Audit, &two, Comparison::RecordAndIndex(Audit)),
        (Requests, &line, Comparison::RecordAndIndex(Audit)),
    ] {
        for result in [Ok(()), Err(failed())] {
            let Err(Failure::Stopped(why)) = write(file, text, result) else {
                panic!("{file:?}");
            };
            assert_eq!(why.comparison, comparison);
            assert_eq!(index(), before);
        }
    }
    assert_eq!(write(Audit, &line, Ok(())), Ok(true));
    assert_eq!(site.look(), Ok(Found::Same));
    // What was there before is not any more.
    let done = site.index().write(Audit, || {
        fs::write(&path, "").unwrap();
        Ok(())
    });
    let Err(Failure::Stopped(why)) = done else {
        panic!("not noticed");
    };
    assert_eq!(why.comparison, Comparison::Continuity(Audit));
}

/// It is said to be written, and it is not.
#[test]
fn s_p3_04_19_entry_is_read_back() {
    let site = Site::new("read_back");
    let index = site.impatient(Arc::new(|_, _| Ok(())));
    let done = index.register(&identity(), &repositories(), version(2));
    assert_eq!(done, Err(Failure::NotIndexed(RecordFile::Grants)));
}

/// A request that is stored in another file is not in these records, so it is not sent.
#[test]
fn s_p3_04_19_request_of_other_records_is_not_sent() {
    let (site, other) = (Site::new("ours"), Site::new("theirs"));
    let requests = other.path(RecordFile::Requests);
    let merge = MergeAnswer::Merge;
    let (_, calls) = send_from(&requests, &site, &site.index(), merge, At::Never);
    assert_eq!(calls, 0);
}

// --- 04-19: the lock ------------------------------------------------------------------------

/// Somebody else is writing for too long, at each moment of a merge.
#[test]
fn s_p3_04_19_lock_that_cannot_be_had_sends_nothing_more() {
    use Standing::{InFlight, Unresolved};
    let (merge, reject) = (MergeAnswer::Merge, MergeAnswer::Reject);
    for (at, answer, calls, standing) in [
        (At::Evaluate, &merge, 0, None),
        (At::Store, &merge, 0, Some(Unresolved)),
        (At::Judge, &merge, 0, Some(Unresolved)),
        (At::Reserve, &merge, 0, Some(Unresolved)),
        (At::Merge, &merge, 1, Some(InFlight)),
        (At::Complete, &merge, 1, Some(InFlight)),
        (At::Release, &reject, 1, Some(InFlight)),
    ] {
        let site = Site::new("held");
        let index = site.impatient(plainly());
        let before = site.content();
        let (result, called) = send(&site, &index, answer.clone(), at);
        assert_eq!(called, calls, "{at:?} {result:?}");
        assert_ne!(result, Ok(ExecutorOutcome::CompleteAndTrigger), "{at:?}");
        if at == At::Evaluate {
            assert_eq!(site.content(), before);
        }
        // What was written is on the index.
        assert_eq!(site.look(), Ok(Found::Same), "{at:?}");
        assert_eq!(site.standing(7), standing, "{at:?}");
        if calls == 1 {
            assert_eq!(send(&site, &index, merge.clone(), At::Never).1, 0, "{at:?}");
        }
        if at != At::Evaluate {
            assert_eq!(send_if_all_agree(&site), 0, "{at:?}");
        }
    }
}

/// None of them writes anything, and each can be done again.
#[test]
fn s_p3_04_19_lock_that_cannot_be_had_writes_nothing() {
    let site = Site::new("busy");
    site.append(allowed(8));
    let index = site.impatient(plainly());
    let clock = FixedClock::new(NOW);
    let (mut audit, mut operations) = (index.audit().unwrap(), index.operations(&clock).unwrap());
    let before = site.content();
    let approved = |_: &str, _: Option<&Grant>| Ok(Some(approval(1)));
    let not_sent = settlement(8, SettlementKind::NotSent);
    let ours = OperationKey::for_request(&pull(8));
    let other = held(&site.index_file());
    assert_eq!(index.look(), Err(Failure::Busy));
    assert_eq!(index.checked(|_| Ok(())), Err(Failure::Busy));
    let register = || index.register(&identity(), &repositories(), version(2));
    assert_eq!(register(), Err(Failure::Busy));
    assert_eq!(index.revoke(&approved, &revocation(1)), Err(Failure::Busy));
    assert_eq!(index.settle(&not_sent), Err(Failure::Busy));
    assert!(append(&mut audit, denied(9)).is_err());
    assert!(operations.reserve(&ours, 1, NOW).is_err());
    assert!(operations.release(&ours, 1).is_err());
    let completed = ExecutorOutcome::CompleteAndTrigger;
    assert!(operations.complete(&ours, 1, completed, "x").is_err());
    assert_eq!(site.content(), before);
    drop(other);
    assert_eq!(register(), Ok(Done::Now));
    assert_eq!(index.settle(&not_sent), Ok(()));
    assert_eq!(index.revoke(&approved, &revocation(1)), Ok(Done::Now));
}

/// Waits for somebody who is done soon, and for ten seconds at most.
#[test]
fn s_p3_04_19_waits_ten_seconds_at_most() {
    let site = Site::new("ten");
    let index = site.index();
    let other = held(&site.index_file());
    let begin = Instant::now();
    let later = thread::spawn(move || {
        thread::sleep(Duration::from_millis(400));
        drop(other);
    });
    assert_eq!(index.look(), Ok(Found::Same));
    assert!(begin.elapsed() >= Duration::from_millis(400));
    later.join().unwrap();

    let other = held(&site.index_file());
    let begin = Instant::now();
    assert_eq!(index.look(), Err(Failure::Busy));
    let waited = begin.elapsed();
    assert!(waited >= Duration::from_secs(10), "{waited:?}");
    assert!(waited < Duration::from_secs(13), "{waited:?}");
    drop(other);
    // That it cannot be opened at all is another thing, and nobody waits for it.
    let mut rights = fs::metadata(site.index_file()).unwrap().permissions();
    rights.set_readonly(true);
    fs::set_permissions(site.index_file(), rights.clone()).unwrap();
    let begin = Instant::now();
    let found = index.look();
    #[allow(clippy::permissions_set_readonly_false)]
    rights.set_readonly(false);
    fs::set_permissions(site.index_file(), rights).unwrap();
    let Err(Failure::Stopped(why)) = found else {
        panic!("{found:?}");
    };
    assert_eq!(why.comparison, Comparison::Index);
    assert!(begin.elapsed() < Duration::from_secs(5));
}

const CASE: &str = "ELUSLOT_TEST_INDEX_CASE";
const ACTION: &str = "ELUSLOT_TEST_INDEX_ACTION";

/// This test program once more, as another program with the same files.
fn another(site: &Site, action: &str) -> Child {
    Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "s_p3_04_19_plays_the_other_program"])
        .env(CASE, &site.folder)
        .env(ACTION, action)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}

/// Not a test by itself: does nothing unless it is started by one.
#[test]
fn s_p3_04_19_plays_the_other_program() {
    let Some(folder) = std::env::var_os(CASE).map(PathBuf::from) else {
        return;
    };
    let site = Site { folder };
    let index = site.index();
    match std::env::var(ACTION).unwrap().as_str() {
        "stay" => {
            let _ = index.checked(|_| {
                fs::write(site.folder.join("started.txt"), "").unwrap();
                thread::sleep(Duration::from_secs(120));
                Ok(())
            });
        }
        // Ends at once, with the record written and the lock not given back.
        "abort" => {
            let _ = index.checked(|_| -> Result<(), Mismatch> {
                site.append_past(denied(7));
                std::process::abort()
            });
        }
        number => {
            let number: u64 = number.parse().unwrap();
            let mut audit = index.audit().unwrap();
            for i in 0..WRITES {
                append(&mut audit, denied(number * 100 + i)).unwrap();
            }
        }
    }
}

const WRITES: u64 = 8;

#[test]
fn s_p3_04_19_two_programs_write_one_after_the_other() {
    let site = Site::new("two");
    let entries = site.entries();
    let others: Vec<Child> = ["1", "2", "3"].map(|n| another(&site, n)).into();
    let index = site.index();
    for number in 2..6 {
        let done = index.register(&identity(), &repositories(), version(number));
        assert_eq!(done, Ok(Done::Now));
    }
    for mut other in others {
        assert!(other.wait().unwrap().success());
    }
    assert_eq!(site.look(), Ok(Found::Same));
    let events = site.lines(&site.path(RecordFile::Audit)).len();
    assert_eq!(events, 3 * WRITES as usize);
    assert_eq!(site.entries(), entries + 4 + events);
}

/// However it ends, nothing has to be cleaned up by hand.
#[test]
fn s_p3_04_19_lock_ends_with_its_program() {
    let site = Site::new("ends");
    let mut other = another(&site, "stay");
    let end = Instant::now() + Duration::from_secs(100);
    while !site.folder.join("started.txt").exists() {
        assert!(other.try_wait().unwrap().is_none() && Instant::now() < end);
        thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(site.impatient(plainly()).look(), Err(Failure::Busy));
    other.kill().unwrap();
    other.wait().unwrap();
    assert_eq!(site.look(), Ok(Found::Same));
    let status = another(&site, "abort").wait().unwrap();
    assert!(!status.success());
    assert_eq!(site.look(), Ok(Found::OneMore(RecordFile::Audit)));
    site.append(denied(8));
    assert_eq!(site.look(), Ok(Found::Same));
}

/// Between being let through and being sent, a grant may stop counting.
#[test]
fn s_p3_04_19_reservation_looks_at_the_grant_again() {
    let approved = |_: &str, _: Option<&Grant>| Ok(Some(approval(1)));
    let ours = OperationKey::for_request(&pull(8));
    for change in [
        "revoked",
        "replaced",
        "never let through",
        "of another version",
        "let through by another version",
        "let through by another grant",
        "not active",
    ] {
        let site = Site::new("looks_again");
        let index = site.index();
        let clock = FixedClock::new(NOW);
        let mut operations = index.operations(&clock).unwrap();
        if change == "not active" {
            let draft = Grant {
                status: GrantStatus::Draft,
                ..version(2)
            };
            let done = index.register(&identity(), &repositories(), draft);
            assert_eq!(done, Ok(Done::Now));
            let mut event = allowed(8);
            event.grant_version = Some(2);
            site.append(event);
        } else if change == "let through by another grant" {
            let mut event = allowed(8);
            event.grant_id = Some("another-grant".into());
            site.append(event);
        } else if change != "never let through" {
            site.append(allowed(8));
        }
        let done = match change {
            "revoked" => index.revoke(&approved, &revocation(1)),
            "replaced" | "let through by another version" => {
                index.register(&identity(), &repositories(), version(2))
            }
            _ => Ok(Done::Now),
        };
        assert_eq!(done, Ok(Done::Now));
        let before = site.content();
        let is_second = change.ends_with("version") || change == "not active";
        let number = if is_second { 2 } else { 1 };
        let reserved = operations.reserve(&ours, number, NOW);
        assert!(reserved.is_err(), "{change}");
        assert_eq!(site.content(), before, "{change}");
    }
}

/// What the clock says when it is asked, or that it says nothing.
struct Says(Mutex<Option<&'static str>>, AtomicUsize);

impl Says {
    fn new(now: Option<&'static str>) -> Self {
        Self(Mutex::new(now), AtomicUsize::new(0))
    }
}

impl ClockPort for Says {
    fn now_utc(&self) -> Result<String, PortError> {
        self.1.fetch_add(1, Ordering::SeqCst);
        let now = self.0.lock().unwrap().map(str::to_owned);
        now.ok_or_else(|| PortError::Unavailable("no time".into()))
    }
}

/// Whether the operation can still be reserved at this time, having been judged at `before`.
fn reserves(site: &Site, now: Option<&'static str>, before: &str) -> bool {
    let (index, clock) = (site.index(), Says::new(now));
    let whole = site.content();
    let ours = OperationKey::for_request(&pull(8));
    let reserved = index.operations(&clock).unwrap().reserve(&ours, 1, before);
    if reserved.is_err() {
        assert_eq!(site.content(), whole, "{now:?}");
    } else {
        assert_eq!(reserved, Ok(None));
        site.restore(&whole);
    }
    assert_eq!(clock.1.load(Ordering::SeqCst), 1);
    reserved.is_ok()
}

/// The time is the one in the lock, and the limits are those of the engine.
#[test]
fn s_p3_04_19_reservation_looks_at_the_time_again() {
    let site = Site::new("time");
    site.append(allowed(8));
    let early = "2026-11-30T00:00:00Z";
    for (now, before, is_reserved) in [
        ("2026-11-30T23:59:59Z", early, false),
        ("2026-12-01T00:00:00Z", early, true),
        ("2026-12-01T00:00:01Z", early, true),
        ("2026-12-30T23:59:59Z", NOW, true),
        (EXPIRES, NOW, false),
        ("2026-12-31T00:00:01Z", NOW, false),
        // The clock went back, so nobody knows what time it is.
        ("2026-12-15T11:59:59Z", NOW, false),
        (NOW, NOW, true),
        // Not as the clock of this program writes it.
        ("2026-12-15T12:00:01.5Z", NOW, false),
        ("soon", NOW, false),
        ("", NOW, false),
    ] {
        assert_eq!(reserves(&site, Some(now), before), is_reserved, "{now}");
    }
    assert!(!reserves(&site, None, NOW));
    for before in ["before", "2026-12-15", ""] {
        assert!(!reserves(&site, Some(NOW), before), "{before}");
    }
}

/// It counts when the wait begins, and no longer when it ends.
#[test]
fn s_p3_04_19_grant_that_runs_out_while_waiting_reserves_nothing() {
    let site = Site::new("runs_out");
    site.append(allowed(8));
    let clock = Says::new(Some("2026-12-30T23:59:59Z"));
    let index = site.index();
    let mut operations = index.operations(&clock).unwrap();
    let before = site.content();
    let other = held(&site.index_file());
    let ours = OperationKey::for_request(&pull(8));
    thread::scope(|scope| {
        scope.spawn(|| {
            thread::sleep(Duration::from_millis(300));
            *clock.0.lock().unwrap() = Some(EXPIRES);
            drop(other);
        });
        let reserved = operations.reserve(&ours, 1, "2026-12-30T23:59:58Z");
        assert!(
            matches!(reserved, Err(PortError::Rejected(_))),
            "{reserved:?}"
        );
    });
    assert_eq!(site.content(), before);

    // And then nothing is sent, and the audit says so.
    let site = Site::new("runs_out_and_is_not_sent");
    let (result, calls) = send(&site, &site.index(), MergeAnswer::Merge, At::Expired);
    assert!(matches!(result, Err(Refusal::Blocked(_))), "{result:?}");
    assert_eq!(calls, 0);
    assert_eq!(site.standing(7), Some(Standing::NotSent));
    assert_eq!(site.look(), Ok(Found::Same));
}

/// Only for files that were just made, and only if all of them are fine.
#[test]
fn s_p3_04_18_first_entry_is_for_new_records_only() {
    let site = filled("first");
    let whole = site.content();
    for file in RecordFile::ALL {
        let why = first_entry(&site.paths()).unwrap_err();
        assert!(matches!(why.comparison, Comparison::RecordAndIndex(_)));
        let path = site.path(file);
        let text = fs::read(&path).unwrap();
        fs::write(&path, &text[..text.len() - 1]).unwrap();
        let why = first_entry(&site.paths()).unwrap_err();
        assert_eq!(why.comparison, Comparison::Readable(file));
        fs::remove_file(&path).unwrap();
        let why = first_entry(&site.paths()).unwrap_err();
        assert_eq!(why.comparison, Comparison::Readable(file));
        assert!(!path.exists());
        site.restore(&whole);
    }
    // Only one of them has something in it.
    let new = |file: RecordFile| match file {
        RecordFile::Audit => 0,
        _ => 1,
    };
    for filled in RecordFile::ALL {
        for file in RecordFile::ALL.into_iter().filter(|file| *file != filled) {
            let path = site.path(file);
            site.drop_lines(&path, site.lines(&path).len() - new(file));
        }
        let why = first_entry(&site.paths()).unwrap_err();
        assert_eq!(why.comparison, Comparison::RecordAndIndex(filled));
        // One line is enough.
        let path = site.path(filled);
        site.drop_lines(&path, site.lines(&path).len() - new(filled) - 1);
        let why = first_entry(&site.paths()).unwrap_err();
        assert_eq!(why.comparison, Comparison::RecordAndIndex(filled));
        site.drop_lines(&path, 1);
        assert!(first_entry(&site.paths()).is_ok());
        site.restore(&whole);
    }
    assert_eq!(site.content(), whole);
}

// --- What the Owner does --------------------------------------------------------------------

/// Notes whether the lock was free whenever somebody was asked.
struct Asked<'a>(MockIdentity, &'a Site, Cell<usize>);

impl IdentityPort for Asked<'_> {
    fn verify(&self, grant: &Grant) -> Result<IdentityStatus, PortError> {
        drop(held(&self.1.index_file()));
        self.2.set(self.2.get() + 1);
        self.0.verify(grant)
    }
}

/// The platform is asked once, and not while anybody has to wait for it.
#[test]
fn s_p3_04_19_owner_is_asked_about_outside_of_the_lock() {
    let site = Site::new("asked");
    let index = site.index();
    let asked = Asked(identity(), &site, Cell::new(0));
    let done = index.register(&asked, &repositories(), version(2));
    assert_eq!((done, asked.2.get()), (Ok(Done::Now), 1));
    let count = Cell::new(0);
    let approved = |reference: &str, grant: Option<&Grant>| {
        drop(held(&site.index_file()));
        count.set(count.get() + 1);
        assert_eq!((reference, grant), (PROOF, Some(&version(2))));
        Ok(Some(approval(2)))
    };
    let done = index.revoke(&approved, &revocation(2));
    assert_eq!((done, count.get()), (Ok(Done::Now), 1));
}

#[test]
fn s_p3_04_19_answer_counts_once_and_for_the_same() {
    let verified = || {
        Ok(IdentityStatus {
            verified_issuer: true,
            verified_approval: true,
        })
    };
    let answer = OneAnswer::new(version(2), verified());
    let other = Grant {
        target: "main".into(),
        ..version(2)
    };
    assert!(answer.verify(&other).is_err());
    // The other question used it up as well.
    assert!(answer.verify(&version(2)).is_err());
    let answer = OneAnswer::new(version(2), verified());
    assert_eq!(answer.verify(&version(2)), verified());
    assert!(answer.verify(&version(2)).is_err());
}

/// What is not accepted is not written, and what was refused is on the index as well.
#[test]
fn s_p3_04_19_refused_is_no_success() {
    let site = Site::new("refused");
    let index = site.index();
    let before = site.content();
    let refused = |result: Result<Done, Failure>| {
        assert!(matches!(result, Err(Failure::Refused(_))), "{result:?}");
    };
    let nobody = MockIdentity::default();
    refused(index.register(&nobody, &repositories(), version(2)));
    refused(index.register(&identity(), &[], version(2)));
    refused(index.register(&nobody, &repositories(), version(1)));
    refused(index.register(&identity(), &[], version(1)));
    let other = Grant {
        mode: GrantMode::A5,
        ..version(1)
    };
    refused(index.register(&identity(), &repositories(), other));
    assert_eq!(site.content(), before);
    // The registry keeps every attempt to revoke something.
    let not_approved = |_: &str, _: Option<&Grant>| Ok(None);
    refused(index.revoke(&not_approved, &revocation(1)));
    let unknown = |_: &str, _: Option<&Grant>| Err(PortError::Unavailable("no answer".to_owned()));
    refused(index.revoke(&unknown, &revocation(1)));
    assert_eq!(site.entries(), 4);
    assert_eq!(site.look(), Ok(Found::Same));
    let request = pull(7);
    let status = |site: &Site| site.registry().grant(&request).unwrap().unwrap().status;
    assert_eq!(status(&site), GrantStatus::Active);
    let approved = |_: &str, _: Option<&Grant>| Ok(Some(approval(1)));
    assert_eq!(index.revoke(&approved, &revocation(1)), Ok(Done::Now));
    assert_eq!(status(&site), GrantStatus::Revoked);
    refused(index.register(&identity(), &repositories(), version(1)));
}

/// It is registered between the question and the write. Then it was another question.
#[test]
fn s_p3_04_19_changed_meanwhile_is_not_written() {
    let site = Site::new("meanwhile");
    let index = site.index();
    let approved = |_: &str, grant: Option<&Grant>| {
        assert_eq!(grant, None);
        let done = site
            .index()
            .register(&identity(), &repositories(), version(2));
        assert_eq!(done, Ok(Done::Now));
        Ok(Some(approval(2)))
    };
    let revocations = || fs::read(site.path(RecordFile::Revocations)).unwrap();
    let before = revocations();
    let refused = index.revoke(&approved, &revocation(2));
    assert!(matches!(refused, Err(Failure::Refused(_))), "{refused:?}");
    assert_eq!(revocations(), before);
    assert_eq!(site.look(), Ok(Found::Same));
}

/// The record is there and its entry is not: no success, but it counts, and doing it again
/// finds the same one.
#[test]
fn s_p3_04_19_done_again_is_the_same_one() {
    let site = Site::new("again");
    let fails = || -> Writes { Arc::new(|_, _| Err(io::Error::other("disk is full"))) };
    let approved = |_: &str, _: Option<&Grant>| Ok(Some(approval(2)));
    let register = |index: RecordIndex| index.register(&identity(), &repositories(), version(2));
    let revoke = |index: RecordIndex| index.revoke(&approved, &revocation(2));
    let not_indexed = |file| Err(Failure::NotIndexed(file));
    assert_eq!(
        register(site.impatient(fails())),
        not_indexed(RecordFile::Grants)
    );
    assert_eq!(site.look(), Ok(Found::OneMore(RecordFile::Grants)));
    let records = site.records_only();
    assert_eq!(register(site.index()), Ok(Done::Before));
    assert_eq!(register(site.index()), Ok(Done::Before));
    assert_eq!(site.records_only(), records);
    assert_eq!(site.look(), Ok(Found::Same));

    assert_eq!(
        revoke(site.impatient(fails())),
        not_indexed(RecordFile::Revocations)
    );
    // In force at once all the same.
    let status = site.registry().grant(&pull(7)).unwrap().unwrap().status;
    assert_eq!(status, GrantStatus::Revoked);
    let records = site.records_only();
    assert_eq!(revoke(site.index()), Ok(Done::Before));
    assert_eq!(site.records_only(), records);
    assert_eq!(site.look(), Ok(Found::Same));
}

/// Looked at once more with the lock: whatever would contradict the others is not written.
#[test]
fn s_p3_04_19_settlement_has_to_fit() {
    let site = Site::new("settle");
    site.append(allowed(8));
    assert_eq!(
        send(
            &site,
            &site.index(),
            MergeAnswer::UnavailableNotMerged,
            At::Never
        )
        .1,
        1
    );
    assert_eq!(site.standing(7), Some(Standing::InFlight));
    let index = site.index();
    let before = site.content();
    let of = |number, kind| settlement(number, kind);
    let not_valid = Settlement {
        conclusion: String::new(),
        ..of(8, SettlementKind::NotSent)
    };
    let other_version = Settlement {
        version: 2,
        ..of(8, SettlementKind::NotSent)
    };
    for bad in [
        of(8, SettlementKind::Merged),
        of(7, SettlementKind::NotSent),
        of(7, SettlementKind::FailedCheck),
        of(9, SettlementKind::NotSent),
        not_valid,
        other_version,
    ] {
        let result = index.settle(&bad);
        assert!(matches!(result, Err(Failure::Refused(_))), "{result:?}");
        assert_eq!(site.content(), before);
    }
    assert_eq!(index.settle(&of(8, SettlementKind::NotSent)), Ok(()));
    assert_eq!(index.settle(&of(7, SettlementKind::NotMerged)), Ok(()));
    let before = site.content();
    let twice = index.settle(&of(8, SettlementKind::NotSent));
    assert!(matches!(twice, Err(Failure::Refused(_))));
    assert_eq!(site.content(), before);
}

/// A failure of the disk that says nothing about what is there.
#[test]
fn s_p3_04_19_failures_name_no_content() {
    let site = filled("texts");
    site.drop_lines(&site.path(RecordFile::Audit), 1);
    let Err(failure) = site.index().look() else {
        panic!("it matches");
    };
    let text = failure.to_string();
    assert!(text.contains("Audit"), "{text}");
    for part in ["example", "agent", "develop", HEAD, "grant-1"] {
        assert!(!format!("{text}{failure:?}").contains(part), "{part}");
    }
    let Failure::Stopped(Mismatch { operation_key, .. }) = failure else {
        panic!("{text}");
    };
    assert_eq!(operation_key, None);
}
