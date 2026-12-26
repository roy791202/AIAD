//! The audit file with several real processes at it: this test program, started again.
//! The engine's own tests may not start a program, so these are here. The merge executor is
//! a fake: nothing is merged anywhere.
#![cfg(windows)]
#[path = "../../authority/tests/support/mod.rs"]
mod support;

use eluslot_authority::adapters::audit_file::FileAuditStore;
use eluslot_authority::adapters::certification_fake::FakeCertification;
use eluslot_authority::adapters::clock_fixed::FixedClock;
use eluslot_authority::adapters::idempotency_mem::InMemoryIdempotencyStore;
use eluslot_authority::adapters::identity_mock::MockIdentity;
use eluslot_authority::adapters::merge_fake::FakeMergeExecutor;
use eluslot_authority::adapters::platform_fake::FakePlatformStatus;
use eluslot_authority::adapters::policy_fake::FakePolicy;
use eluslot_authority::adapters::registry_mem::InMemoryRegistry;
use eluslot_authority::app::evaluate::{evaluate, EvaluatePorts};
use eluslot_authority::app::execute::{execute, ExecutePorts};
use eluslot_authority::core::contracts::*;
use eluslot_authority::ports::*;
use std::collections::{BTreeSet, HashSet};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::fs::{symlink_file, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::sleep;
use std::time::{Duration, Instant};
use support::{qualified_merge_snapshot, HEAD};

/// Set for a writer process: the file it writes to, and how many events.
const FILE: &str = "ELUSLOT_TEST_AUDIT_FILE";
const EVENTS: &str = "ELUSLOT_TEST_AUDIT_EVENTS";
/// No writer outlives this, even if nobody ends it.
const LONGEST: Duration = Duration::from_secs(100);
/// So many recorded events that checking them takes a noticeable time.
const MANY: usize = 500;

// --- The other process -----------------------------------------------------------------------

/// Not a test of its own: what a writer process runs. It says which events were kept.
#[test]
fn writer_process() {
    let Some(file) = std::env::var_os(FILE) else {
        return;
    };
    let events: usize = std::env::var(EVENTS).unwrap().parse().unwrap();
    let since = Instant::now();
    let mut store = FileAuditStore::open(&file).unwrap();
    println!("\nready");
    std::io::stdin().read_line(&mut String::new()).unwrap();
    let mut kept = 0;
    while kept < events && since.elapsed() < LONGEST {
        let event = event(&mut store);
        match store.append(&event) {
            Ok(()) => {
                kept += 1;
                println!("\nkept {}", event.decision_id);
            }
            Err(PortError::Unavailable(_)) => println!("\nrefused"),
            Err(error) => panic!("{error:?}"),
        }
        sleep(Duration::from_millis(3));
    }
}

/// Ended when the test ends, whatever its result.
struct Writer {
    process: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl Writer {
    /// Has opened the file, and waits.
    fn new(file: &Path, events: usize) -> Writer {
        let mut process = Command::new(std::env::current_exe().unwrap())
            .args(["writer_process", "--exact", "--nocapture"])
            .env(FILE, file)
            .env(EVENTS, events.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut writer = Writer {
            input: process.stdin.take().unwrap(),
            output: BufReader::new(process.stdout.take().unwrap()),
            process,
        };
        let mut line = String::new();
        while line != "ready\n" {
            line.clear();
            assert_ne!(writer.output.read_line(&mut line).unwrap(), 0, "ended");
        }
        writer
    }

    fn go(&mut self) {
        self.input.write_all(b"go\n").unwrap();
    }

    fn kill(&mut self) {
        self.process.kill().unwrap();
        assert!(!self.process.wait().unwrap().success());
    }

    /// Everything it said until its end: the IDs that were kept, and how often it was refused.
    fn said(&mut self) -> (Vec<String>, usize) {
        let lines: Vec<String> = self.output.by_ref().lines().map(Result::unwrap).collect();
        let kept = lines.iter().filter_map(|l| l.strip_prefix("kept "));
        let refused = lines.iter().filter(|l| *l == "refused").count();
        (kept.map(str::to_owned).collect(), refused)
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

// --- This process ----------------------------------------------------------------------------

/// One test at a time: the stores of this process wait for each other, and a test that waits
/// for another one would miss the moment it is after.
fn alone() -> MutexGuard<'static, ()> {
    static RUNNING: Mutex<()> = Mutex::new(());
    RUNNING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A folder of its own under the target directory, with nothing in it.
fn folder(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("audit_processes")
        .join(name);
    if folder.exists() {
        fs::remove_dir_all(&folder).unwrap();
    }
    fs::create_dir_all(&folder).unwrap();
    folder
}

fn is_unavailable<T>(result: Result<T, PortError>) -> bool {
    matches!(result, Err(PortError::Unavailable(_)))
}

fn event(store: &mut FileAuditStore) -> AuditEvent {
    let request = qualified_merge_snapshot().request;
    AuditEvent {
        decision_id: store.next_decision_id().unwrap(),
        subject: request.subject.clone(),
        action: request.action.as_str().into(),
        resource: request.resource.clone(),
        target: request.target.clone(),
        decision: Decision::Denied(Rationale {
            reason: "sample".into(),
            evidence_refs: vec!["missing:policy".into()],
        }),
        operation_key: OperationKey::for_request(&request),
        time: "2026-12-15T00:00:00Z".into(),
        grant_id: None,
        grant_version: None,
        head_sha: request.head_sha,
        policy_digest: AUDIT_DIGEST_PLACEHOLDER.into(),
        loop_fingerprint: AUDIT_DIGEST_PLACEHOLDER.into(),
        external_operation_id: None,
    }
}

fn append(store: &mut FileAuditStore) -> Result<(), PortError> {
    let event = event(store);
    store.append(&event)
}

/// A file with this many events in it.
fn filled(file: &Path, events: usize) {
    let mut store = FileAuditStore::open(file).unwrap();
    let event = event(&mut store);
    store.append(&event).unwrap();
    let line = fs::read_to_string(file).unwrap();
    let lines = (0..events).map(|n| line.replace(&event.decision_id, &format!("decision-{n}")));
    fs::write(file, lines.collect::<String>()).unwrap();
}

/// Every recorded ID, after a check that the store accepts the file as it is.
fn recorded(file: &Path) -> Vec<String> {
    assert!(FileAuditStore::open(file).is_ok());
    let text = fs::read_to_string(file).unwrap();
    let ids = text.lines().map(|line| {
        let event: serde_json::Value = serde_json::from_str(line).unwrap();
        event["decision_id"].as_str().unwrap().to_owned()
    });
    ids.collect()
}

/// Whether some process keeps others from writing at this moment.
fn is_held(file: &Path) -> bool {
    const ERROR_SHARING_VIOLATION: i32 = 32;
    match File::options().append(true).open(file) {
        Ok(_) => false,
        Err(e) => {
            assert_eq!(e.raw_os_error(), Some(ERROR_SHARING_VIOLATION), "{e}");
            true
        }
    }
}

fn wait_until_held(file: &Path) {
    let since = Instant::now();
    while !is_held(file) {
        assert!(since.elapsed() < LONGEST, "nobody ever held the file");
        sleep(Duration::from_millis(1));
    }
}

/// What `act` returned when it ran while the writer was inside one and the same append.
/// It may have run at other moments before, so its result is to be judged only afterwards.
fn during_an_append<T>(file: &Path, mut act: impl FnMut() -> T) -> T {
    let size = || fs::metadata(file).unwrap().len();
    for _ in 0..20 {
        wait_until_held(file);
        let before = size();
        let result = act();
        if is_held(file) && size() == before {
            return result;
        }
    }
    panic!("no append took long enough");
}

/// Judges the request, then merges with the fake: the decision, the outcome, and how often
/// the merge was sent.
fn run(audit: &mut FileAuditStore) -> (Decision, Result<ExecutorOutcome, Refusal>, usize) {
    let sample = qualified_merge_snapshot();
    let identity = || {
        MockIdentity::default()
            .with_issuer("owner")
            .with_approval("owner", "approval-1")
    };
    let mut registry = InMemoryRegistry::new(Arc::new(identity()));
    registry.register_verified(sample.grant.unwrap()).unwrap();
    let policy = FakePolicy::new("", "");
    policy.set_answer(Ok(sample.policy.unwrap()));
    let mut evidence = EvaluatePorts {
        registry: &registry,
        identity: &identity(),
        certification: &FakeCertification::new(sample.certification.unwrap()),
        clock: &FixedClock::new(sample.now.unwrap()),
        policy: &policy,
        platform: &FakePlatformStatus::new(sample.platform.unwrap()),
        audit,
    };
    let decision = evaluate(&mut evidence, &sample.request);
    let mut merge = FakeMergeExecutor::new(HEAD);
    // Asked for with a permission, as if it had been given before.
    let asked = Decision::Allowed(Rationale {
        reason: "asked for".into(),
        evidence_refs: vec!["sample".into()],
    });
    let mut ports = ExecutePorts {
        evidence,
        idempotency: &mut InMemoryIdempotencyStore::default(),
        merge: &mut merge,
        publish: None,
    };
    let outcome = execute(&mut ports, &sample.request, &asked);
    (decision, outcome, merge.calls().len())
}

/// Blocked for want of an audit, and nothing sent.
fn assert_nothing_allowed(
    (decision, outcome, sent): (Decision, Result<ExecutorOutcome, Refusal>, usize),
    why: &str,
) {
    let Decision::Blocked(rationale) = &decision else {
        panic!("{why}: {decision:?}");
    };
    let refs = &rationale.evidence_refs;
    assert!(
        refs.contains(&"missing:audit".to_owned()),
        "{why}: {refs:?}"
    );
    assert!(outcome.is_err(), "{why}: {outcome:?}");
    assert_eq!(sent, 0, "{why}");
}

fn assert_merges(audit: &mut FileAuditStore) {
    let (decision, outcome, sent) = run(audit);
    assert!(matches!(decision, Decision::Allowed(_)), "{decision:?}");
    assert!(outcome.is_ok(), "{outcome:?}");
    assert_eq!(sent, 1);
}

// --- 04-13 -----------------------------------------------------------------------------------

/// Both write as fast as they can. What was reported as kept is there, once and whole;
/// what was refused is not; and they did get into each other's way.
#[test]
fn s_p3_04_13_audit_single_writer() {
    let _alone = alone();
    const BEFORE: usize = 300;
    const EACH: usize = 15;
    let file = folder("race").join("audit.jsonl");
    filled(&file, BEFORE);
    let mut writers = [Writer::new(&file, EACH), Writer::new(&file, EACH)];
    writers.iter_mut().for_each(Writer::go);
    let [(one, refused_one), (two, refused_two)] = writers.each_mut().map(Writer::said);
    assert_eq!([one.len(), two.len()], [EACH, EACH]);
    assert!(refused_one + refused_two > 0, "nobody was ever refused");

    let now = recorded(&file);
    assert_eq!(now.len(), BEFORE + 2 * EACH);
    let added: HashSet<_> = now[BEFORE..].iter().collect();
    assert_eq!(added, one.iter().chain(&two).collect());
}

/// While another process writes, this one may not, and so nothing is allowed or sent. It
/// neither waits nor gets the file by other means, and can go on once the other has ended.
#[test]
fn s_p3_04_13_audit_in_use_allows_nothing() {
    let _alone = alone();
    let file = folder("in_use").join("audit.jsonl");
    filled(&file, MANY);
    let mut store = FileAuditStore::open(&file).unwrap();
    let mut writer = Writer::new(&file, usize::MAX);
    writer.go();
    let (appended, opened, ran, read) = during_an_append(&file, || {
        let opened = FileAuditStore::open(&file).map(|_| ());
        (append(&mut store), opened, run(&mut store), fs::read(&file))
    });
    writer.kill();
    assert!(is_unavailable(appended));
    assert!(is_unavailable(opened));
    assert_nothing_allowed(ran, "in use");
    assert!(read.is_ok(), "reading is still possible");
    assert_merges(&mut store);
}

/// Killed in the middle of an append, again and again. The file is free at once, nothing
/// that was reported as kept is missing, and there is nothing to clean up.
#[test]
fn s_p3_04_13_audit_killed_writer_leaves_no_lock() {
    let _alone = alone();
    let dir = folder("killed");
    let file = dir.join("audit.jsonl");
    filled(&file, MANY);
    let mut store = FileAuditStore::open(&file).unwrap();
    for round in 0..4 {
        let before = recorded(&file);
        let mut writer = Writer::new(&file, usize::MAX);
        writer.go();
        wait_until_held(&file);
        // At another point of the append each time.
        sleep(Duration::from_millis(round * 40));
        writer.kill();
        assert_eq!(append(&mut store), Ok(()), "round {round}");

        let now: BTreeSet<_> = recorded(&file).into_iter().collect();
        let (kept, _) = writer.said();
        assert!(before.iter().chain(&kept).all(|id| now.contains(id)));
        let files = fs::read_dir(&dir).unwrap();
        assert_eq!(files.count(), 1, "something was left behind");
    }
}

/// However the file is named, it is the same file.
#[test]
fn s_p3_04_13_audit_other_names_are_the_same_file() {
    let _alone = alone();
    let dir = folder("Names");
    let file = dir.join("audit.jsonl");
    filled(&file, MANY);

    let hard = dir.join("hard.jsonl");
    fs::hard_link(&file, &hard).unwrap();
    let junction = dir.join("junction");
    let made = Command::new("cmd")
        .args(["/C", "mklink", "/J", "junction", "."])
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
    let here = std::env::current_dir().unwrap();
    let up: PathBuf = here.ancestors().skip(1).map(|_| "..").collect();
    let without_drive: PathBuf = file.components().skip(2).collect();
    let mut names = vec![
        ("the same", file.clone()),
        ("capitals", file.to_str().unwrap().to_uppercase().into()),
        ("small", file.to_str().unwrap().to_lowercase().into()),
        (
            "other slashes",
            file.to_str().unwrap().replace('\\', "/").into(),
        ),
        ("way round", dir.join("junction/../.").join("audit.jsonl")),
        ("verbatim", fs::canonicalize(&file).unwrap()),
        ("hard link", hard),
        ("junction", junction.join("audit.jsonl")),
    ];
    // Only if both are on one drive is there a relative path.
    if here.components().next() == file.components().next() {
        names.push(("relative", up.join(without_drive)));
    }
    // Not every account may make one; the junction above needs no right.
    let symlink = dir.join("symlink.jsonl");
    match symlink_file(&file, &symlink) {
        Ok(()) => names.push(("symbolic link", symlink)),
        Err(e) => println!("NOT TESTED: symbolic link: {e}"),
    }
    println!("names: {:?}", names.iter().map(|n| n.0).collect::<Vec<_>>());

    let mut stores: Vec<_> = names
        .iter()
        .map(|(name, path)| (name, FileAuditStore::open(path).expect(name)))
        .collect();
    let mut writer = Writer::new(&file, usize::MAX);
    writer.go();
    let refused = during_an_append(&file, || {
        let results = stores
            .iter_mut()
            .map(|(name, store)| (*name, append(store)));
        results.collect::<Vec<_>>()
    });
    drop(writer);
    for (name, result) in refused {
        assert!(is_unavailable(result), "{name}");
    }

    // And the other way round: the writer has the other name.
    for (name, path) in &names[6..] {
        let mut writer = Writer::new(path, usize::MAX);
        writer.go();
        let refused = during_an_append(&file, || append(&mut stores[0].1));
        assert!(is_unavailable(refused), "{name}");
    }
    let before = recorded(&file).len();
    for (name, store) in &mut stores {
        assert_eq!(append(store), Ok(()), "{name}");
    }
    assert_eq!(recorded(&file).len(), before + names.len());
    fs::remove_dir(&junction).unwrap();
}

/// While it is written to, the file cannot be moved away, deleted or exchanged: the event
/// would end up in a file that nobody looks at.
#[test]
fn s_p3_04_13_audit_in_use_cannot_be_moved_or_replaced() {
    let _alone = alone();
    let dir = folder("moved");
    let file = dir.join("audit.jsonl");
    filled(&file, MANY);
    // Another name of the same file, to undo what succeeds between two appends.
    let same = dir.join("same.jsonl");
    fs::hard_link(&file, &same).unwrap();
    let (moved, other) = (dir.join("moved.jsonl"), dir.join("other.jsonl"));
    let mut writer = Writer::new(&file, usize::MAX);
    writer.go();
    let done = during_an_append(&file, || {
        let renamed = fs::rename(&file, &moved);
        if renamed.is_ok() {
            fs::rename(&moved, &file).unwrap();
        }
        let deleted = fs::remove_file(&file);
        if deleted.is_ok() {
            fs::hard_link(&same, &file).unwrap();
        }
        fs::write(&other, "").unwrap();
        let replaced = fs::rename(&other, &file);
        if replaced.is_ok() {
            fs::remove_file(&file).unwrap();
            fs::hard_link(&same, &file).unwrap();
        }
        [
            ("renamed", renamed.is_ok()),
            ("deleted", deleted.is_ok()),
            ("replaced", replaced.is_ok()),
        ]
    });
    writer.kill();
    for (name, is_done) in done {
        assert!(!is_done, "{name} while in use");
    }
    let now: HashSet<_> = recorded(&file).into_iter().collect();
    let (kept, _) = writer.said();
    assert!(kept.iter().all(|id| now.contains(id)));

    // Afterwards it is a file like any other.
    fs::rename(&file, &moved).unwrap();
    fs::rename(&moved, &file).unwrap();
}

/// A file that cannot be written is no reason to go without an audit.
#[test]
fn s_p3_04_13_audit_read_only_allows_nothing() {
    let _alone = alone();
    let file = folder("read_only").join("audit.jsonl");
    filled(&file, 3);
    let mut store = FileAuditStore::open(&file).unwrap();
    let before = fs::read(&file).unwrap();
    let writable = fs::metadata(&file).unwrap().permissions();
    let mut read_only = writable.clone();
    read_only.set_readonly(true);
    fs::set_permissions(&file, read_only).unwrap();
    let opened = FileAuditStore::open(&file).map(|_| ());
    let ran = run(&mut store);
    fs::set_permissions(&file, writable).unwrap();
    assert!(is_unavailable(opened));
    assert_nothing_allowed(ran, "read-only");
    assert_eq!(fs::read(&file).unwrap(), before);
    assert_merges(&mut store);

    // Somebody else has it open for writing, and would let others write too.
    let foreign = File::options()
        .append(true)
        .share_mode(7)
        .open(&file)
        .unwrap();
    assert_nothing_allowed(run(&mut store), "open elsewhere");
    drop(foreign);
    assert_merges(&mut store);
}
