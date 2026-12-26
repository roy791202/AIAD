//! The operation records in a file, alone and behind the engine. A restart is a store that is
//! opened anew; two processes are two stores that share nothing but the file. The merge
//! adapter is the real one, the program it runs is not: nothing is merged anywhere.
mod support;

use eluslot_authority::adapters::certification_fake::FakeCertification;
use eluslot_authority::adapters::clock_fixed::FixedClock;
use eluslot_authority::adapters::github::merge::GitHubMergeExecutor;
use eluslot_authority::adapters::idempotency_file::FileIdempotencyStore;
use eluslot_authority::adapters::idempotency_mem::InMemoryIdempotencyStore;
use eluslot_authority::adapters::identity_mock::MockIdentity;
use eluslot_authority::adapters::policy_fake::FakePolicy;
use eluslot_authority::adapters::registry_mem::InMemoryRegistry;
use eluslot_authority::adapters::seam::{CommandOutput, CommandRunner, Secret};
use eluslot_authority::adapters::secret_fake::FakeSecretSource;
use eluslot_authority::app::evaluate::EvaluatePorts;
use eluslot_authority::app::execute::{execute, ExecutePorts};
use eluslot_authority::app::reconcile::{reconcile, ReconcilePorts};
use eluslot_authority::core::contracts::*;
use eluslot_authority::ports::*;
use serde_json::json;
use std::cell::Cell;
use std::fs;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex, MutexGuard, PoisonError};
use support::{qualified_merge_snapshot, HEAD};

const OTHER_HEAD: &str = "2222222222222222222222222222222222222222";
/// The commit that a merge makes.
const MERGED: &str = "5555555555555555555555555555555555555555";
const NOW: &str = "2026-12-15T00:00:00Z";
const LATER: &str = "2026-12-15T00:01:00Z";
const COMPLETE: ExecutorOutcome = ExecutorOutcome::CompleteAndTrigger;
const ESCALATE: ExecutorOutcome = ExecutorOutcome::BlockDownstreamAndEscalate;

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A path of its own under the target directory, with nothing there.
fn no_file(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("idempotency_file");
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("{name}.jsonl"));
    if file.exists() {
        fs::remove_file(&file).unwrap();
    }
    file
}

/// Records with nothing in them.
fn new_file(name: &str) -> PathBuf {
    let file = no_file(name);
    FileIdempotencyStore::create(&file).unwrap();
    file
}

fn open(file: &Path) -> FileIdempotencyStore {
    FileIdempotencyStore::open(file).unwrap()
}

fn request(head: &str) -> AuthorityRequest {
    let mut request = qualified_merge_snapshot().request;
    request.head_sha = Some(head.into());
    request
}

fn key(head: &str) -> OperationKey {
    OperationKey::for_request(&request(head))
}

fn in_flight(grant_version: u64) -> OperationRecord {
    OperationRecord {
        grant_version,
        reserved_at: NOW.into(),
        state: OperationState::InFlight,
    }
}

fn settled(outcome: ExecutorOutcome, decision_id: &str) -> OperationRecord {
    let decision_id = decision_id.into();
    OperationRecord {
        state: OperationState::Completed {
            outcome,
            decision_id,
        },
        ..in_flight(1)
    }
}

fn is_rejected<T>(result: Result<T, PortError>) -> bool {
    matches!(result, Err(PortError::Rejected(_)))
}

/// Unavailable, and the text says nothing of what is in the file or where it is.
fn assert_unavailable<T: std::fmt::Debug>(result: Result<T, PortError>, why: &str) {
    let Err(PortError::Unavailable(text)) = &result else {
        panic!("{why}: {result:?}");
    };
    for foreign in ["idempotency_file", "example", HEAD, "decision", "Error"] {
        assert!(!text.contains(foreign), "{why}: {text}");
    }
}

// --- Behind the engine -------------------------------------------------------------------

type Outcome = Result<ExecutorOutcome, Refusal>;

/// Thrown where the process is to end.
struct Stopped;

/// GitHub as `gh` shows it: one pull request. It stays when a process ends.
struct Remote {
    head: Mutex<String>,
    is_merged: Mutex<bool>,
    sent: AtomicUsize,
}

impl Remote {
    fn new() -> Remote {
        Remote {
            head: Mutex::new(HEAD.into()),
            is_merged: Mutex::new(false),
            sent: AtomicUsize::new(0),
        }
    }

    /// Pushes a commit; the pull request is open.
    fn push(&self, head: &str) {
        *lock(&self.head) = head.into();
        *lock(&self.is_merged) = false;
    }

    fn sent(&self) -> usize {
        self.sent.load(Ordering::SeqCst)
    }

    fn pull(&self) -> String {
        let is_merged = *lock(&self.is_merged);
        json!({
            "number": 7, "state": if is_merged { "closed" } else { "open" },
            "merged": is_merged, "draft": false,
            "mergeable": if is_merged { None } else { Some(true) },
            "mergeable_state": if is_merged { "unknown" } else { "clean" },
            "merge_commit_sha": MERGED, "changed_files": 1,
            "head": { "sha": *lock(&self.head) },
            "base": { "ref": "develop", "sha": OTHER_HEAD, "repo": { "full_name": "example/repo" } },
        })
        .to_string()
    }
}

/// One process: its own connection to GitHub and its own store, both gone with it.
struct Process<'a> {
    remote: &'a Remote,
    store: FileIdempotencyStore,
    /// Waited for once, when the evidence was read and nothing is reserved yet.
    preflight: Cell<Option<&'a Barrier>>,
    /// What happens right after the merge, before its answer arrives.
    after_merge: &'a dyn Fn(),
    has_sent: Cell<bool>,
}

struct Runner<'a, 'b>(&'a Process<'b>);

impl CommandRunner for Runner<'_, '_> {
    fn run(&self, _: &str, args: &[&str], _: Option<&Secret>) -> Result<CommandOutput, PortError> {
        let program = self.0;
        if args.starts_with(&["pr", "merge"]) {
            program.remote.sent.fetch_add(1, Ordering::SeqCst);
            program.has_sent.set(true);
            *lock(&program.remote.is_merged) = true;
            (program.after_merge)();
        }
        Ok(CommandOutput {
            exit_code: Some(0),
            stdout: program.remote.pull(),
            stderr: String::new(),
        })
    }
}

struct Platform<'a, 'b>(&'a Process<'b>);

impl PlatformStatusPort for Platform<'_, '_> {
    fn status(&self, request: &AuthorityRequest) -> Result<PlatformStatus, PortError> {
        let mut status = qualified_merge_snapshot().platform.unwrap();
        let head = Some(lock(&self.0.remote.head).clone());
        for gate in [
            &mut status.ci,
            &mut status.acceptance,
            &mut status.review,
            &mut status.security,
            &mut status.protection,
            &mut status.no_conflicts,
        ] {
            gate.head_sha = head.clone();
        }
        status.head_sha = head;
        if *lock(&self.0.remote.is_merged) {
            status.post_merge = GateState::Passed;
            status.remote = RemoteState::Applied {
                external_operation_id: "platform-1".into(),
                result_ref: MERGED.into(),
                target: request.target.clone(),
            };
        }
        if let Some(preflight) = self.0.preflight.take() {
            preflight.wait();
        }
        Ok(status)
    }
}

/// IDs that are not repeated, whichever process asks.
struct Audit;

impl AuditStorePort for Audit {
    fn next_decision_id(&mut self) -> Result<String, PortError> {
        static BEFORE: AtomicUsize = AtomicUsize::new(0);
        let before = BEFORE.fetch_add(1, Ordering::SeqCst);
        Ok(format!("decision-{before}"))
    }
    fn append(&mut self, event: &AuditEvent) -> Result<(), PortError> {
        assert_eq!(event.validate(), Ok(()));
        Ok(())
    }
}

/// Says that the request is granted.
struct Evidence {
    registry: InMemoryRegistry,
    identity: MockIdentity,
    certification: FakeCertification,
    clock: FixedClock,
    policy: FakePolicy,
}

impl Evidence {
    fn new() -> Evidence {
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
        Evidence {
            registry,
            identity: identity(),
            certification: FakeCertification::new(sample.certification.unwrap()),
            clock: FixedClock::new(NOW),
            policy,
        }
    }

    fn ports<'a>(
        &'a self,
        platform: &'a Platform<'_, '_>,
        audit: &'a mut Audit,
    ) -> EvaluatePorts<'a> {
        EvaluatePorts {
            registry: &self.registry,
            identity: &self.identity,
            certification: &self.certification,
            clock: &self.clock,
            policy: &self.policy,
            platform,
            audit,
        }
    }
}

impl<'a> Process<'a> {
    fn start(remote: &'a Remote, file: &Path) -> Process<'a> {
        Process {
            remote,
            store: open(file),
            preflight: Cell::new(None),
            after_merge: &|| (),
            has_sent: Cell::new(false),
        }
    }

    /// With a store of its own that was opened just now.
    fn execute(&self, file: &Path, head: &str) -> Outcome {
        self.execute_with(&mut open(file), head)
    }

    fn execute_with(&self, store: &mut FileIdempotencyStore, head: &str) -> Outcome {
        let asked = Decision::Allowed(Rationale {
            reason: "asked for".into(),
            evidence_refs: vec!["sample".into()],
        });
        let secrets = FakeSecretSource::with_secret("github_pat_FAKE_TEST");
        let (evidence, platform, runner) = (Evidence::new(), Platform(self), Runner(self));
        let mut merge = GitHubMergeExecutor::new(&runner, &secrets);
        let mut audit = Audit;
        let mut ports = ExecutePorts {
            evidence: evidence.ports(&platform, &mut audit),
            idempotency: store,
            merge: &mut merge,
            publish: None,
        };
        execute(&mut ports, &request(head), &asked)
    }

    fn reconcile(&self, file: &Path, head: &str) -> Outcome {
        let (evidence, platform) = (Evidence::new(), Platform(self));
        let (mut audit, mut store) = (Audit, open(file));
        let mut ports = ReconcilePorts {
            evidence: evidence.ports(&platform, &mut audit),
            idempotency: &mut store,
        };
        reconcile(&mut ports, &request(head))
    }

    fn state(&self, head: &str) -> Option<OperationState> {
        self.store.state(&key(head)).unwrap().map(|r| r.state)
    }
}

/// Runs until the process ends.
fn ends(run: impl FnOnce() -> Outcome) {
    match catch_unwind(AssertUnwindSafe(run)) {
        Ok(outcome) => panic!("went on: {outcome:?}"),
        Err(cause) if cause.is::<Stopped>() => {}
        Err(cause) => resume_unwind(cause),
    }
}

/// Unlike `panic!`, this prints nothing.
fn stop() {
    resume_unwind(Box::new(Stopped));
}

#[test]
fn s_p3_04_1_duplicate_noop() {
    let (remote, file) = (Remote::new(), new_file("duplicate"));
    let first = Process::start(&remote, &file).execute(&file, HEAD);
    assert_eq!(first, Ok(COMPLETE));
    for _ in 0..3 {
        let again = Process::start(&remote, &file).execute(&file, HEAD);
        assert_eq!(again, Ok(ExecutorOutcome::NoDuplicateEffect));
    }
    assert_eq!(remote.sent(), 1);
}

#[test]
fn s_p3_04_2_different_head_new_op() {
    let (remote, file) = (Remote::new(), new_file("different_head"));
    assert_ne!(key(HEAD), key(OTHER_HEAD));
    let program = Process::start(&remote, &file);
    assert_eq!(program.execute(&file, HEAD), Ok(COMPLETE));
    remote.push(OTHER_HEAD);
    assert_eq!(program.state(OTHER_HEAD), None);
    assert_eq!(program.execute(&file, OTHER_HEAD), Ok(COMPLETE));
    assert_eq!(remote.sent(), 2);
    // Each has a record of its own.
    for head in [HEAD, OTHER_HEAD] {
        let again = program.execute(&file, head);
        assert_eq!(again, Ok(ExecutorOutcome::NoDuplicateEffect));
    }
    assert_eq!(remote.sent(), 2);
}

#[test]
fn s_p3_04_8_inflight_survives_restart() {
    let (remote, file) = (Remote::new(), new_file("restart"));
    let mut first = Process::start(&remote, &file);
    first.after_merge = &stop;
    ends(|| first.execute(&file, HEAD));
    drop(first);
    assert_eq!(remote.sent(), 1);

    let second = Process::start(&remote, &file);
    let stuck = vec![(key(HEAD).as_str().to_owned(), in_flight(1))];
    assert_eq!(second.store.in_flight(), Ok(stuck));
    let again = second.execute(&file, HEAD);
    assert_eq!(again, Ok(ExecutorOutcome::Reconcile));
    assert_eq!(second.state(HEAD), Some(OperationState::InFlight));
    assert_eq!(second.reconcile(&file, HEAD), Ok(COMPLETE));
    assert_eq!(second.store.in_flight(), Ok(Vec::new()));

    // The result survives as well.
    let third = Process::start(&remote, &file);
    for answer in [third.execute(&file, HEAD), third.reconcile(&file, HEAD)] {
        assert_eq!(answer, Ok(ExecutorOutcome::NoDuplicateEffect));
    }
    assert_eq!(remote.sent(), 1);
}

/// The platform does not show the merge: it may still arrive, so nothing is sent again.
#[test]
fn s_p3_04_8_not_shown_after_restart_stays_in_flight() {
    let (remote, file) = (Remote::new(), new_file("restart_not_shown"));
    let stop_unseen = || {
        *lock(&remote.is_merged) = false;
        stop();
    };
    let mut first = Process::start(&remote, &file);
    first.after_merge = &stop_unseen;
    ends(|| first.execute(&file, HEAD));
    for _ in 0..3 {
        let program = Process::start(&remote, &file);
        for answer in [program.execute(&file, HEAD), program.reconcile(&file, HEAD)] {
            assert_eq!(answer, Ok(ExecutorOutcome::Reconcile));
        }
        assert_eq!(program.state(HEAD), Some(OperationState::InFlight));
    }
    assert_eq!(remote.sent(), 1);
}

/// Without readable records nothing is sent, whatever was in them.
#[test]
fn s_p3_04_8_lost_or_damaged_records_send_nothing() {
    let (remote, file) = (Remote::new(), new_file("engine_damaged"));
    let mut store = open(&file);
    store.reserve(&key(HEAD), 1, NOW).unwrap();
    let program = Process::start(&remote, &file);
    let text = fs::read(&file).unwrap();
    fs::write(&file, &text[..text.len() - 1]).unwrap();
    let cut = program.execute_with(&mut store, HEAD);
    assert!(matches!(cut, Err(Refusal::Blocked(_))), "{cut:?}");
    fs::remove_file(&file).unwrap();
    let gone = program.execute_with(&mut store, HEAD);
    assert!(matches!(gone, Err(Refusal::Blocked(_))), "{gone:?}");
    assert!(!file.exists());
    assert_eq!(remote.sent(), 0);
}

/// Both have found no record and hold evidence that allows the merge. The one that sends
/// gets no answer before the other one is through.
#[test]
fn s_p3_04_9_two_processes_one_send() {
    for round in 0..20 {
        let (remote, file) = (Remote::new(), new_file(&format!("two_{}", round % 2)));
        let (preflight, other_is_through) = (Barrier::new(2), Barrier::new(2));
        let run = || {
            let wait = || {
                other_is_through.wait();
            };
            let mut program = Process::start(&remote, &file);
            program.preflight = Cell::new(Some(&preflight));
            program.after_merge = &wait;
            let outcome = program.execute(&file, HEAD);
            if !program.has_sent.get() {
                other_is_through.wait();
            }
            (program.has_sent.get(), outcome)
        };
        let mut answers = std::thread::scope(|scope| {
            let threads = [scope.spawn(run), scope.spawn(run)];
            threads.map(|t| t.join().unwrap())
        });
        answers.sort_by_key(|(has_sent, _)| *has_sent);
        assert_eq!(remote.sent(), 1);
        let expected = [
            (false, Ok(ExecutorOutcome::Reconcile)),
            (true, Ok(COMPLETE)),
        ];
        assert_eq!(answers, expected);
    }
}

// --- The store alone -----------------------------------------------------------------------

/// Many stores at once, each with a grant version, a result and a decision of its own.
#[test]
fn s_p3_04_9_one_store_wins_each_step() {
    const STORES: u64 = 6;
    let file = new_file("one_wins");
    let race = |step: &(dyn Fn(&mut FileIdempotencyStore, u64) -> bool + Sync)| {
        let start = Barrier::new(STORES as usize);
        let won: Vec<u64> = std::thread::scope(|scope| {
            let threads: Vec<_> = (1..=STORES)
                .map(|n| {
                    let (file, start) = (&file, &start);
                    scope.spawn(move || {
                        let mut store = open(file);
                        start.wait();
                        step(&mut store, n).then_some(n)
                    })
                })
                .collect();
            let won = threads.into_iter().map(|t| t.join().unwrap());
            won.flatten().collect()
        });
        assert_eq!(won.len(), 1, "{won:?}");
        won[0]
    };
    for round in 0..20 {
        let key = key(&format!("{round:040x}"));
        let version = race(&|store, n| store.reserve(&key, n, NOW).unwrap().is_none());
        assert_eq!(open(&file).state(&key), Ok(Some(in_flight(version))));
        if round % 3 == 0 {
            race(&|store, _| store.release(&key, version).is_ok());
            assert_eq!(open(&file).state(&key), Ok(None));
            continue;
        }
        let result = |n: u64| if n % 2 == 0 { COMPLETE } else { ESCALATE };
        let id = |n: u64| format!("decision-{n}");
        let n = race(&|store, n| store.complete(&key, version, result(n), &id(n)).is_ok());
        let kept = OperationRecord {
            grant_version: version,
            ..settled(result(n), &id(n))
        };
        assert_eq!(open(&file).state(&key), Ok(Some(kept)));
    }
}

/// The same calls get the same answers as from the store in memory, with a restart before
/// each of them.
#[test]
fn s_p3_04_8_answers_as_the_store_in_memory() {
    let file = new_file("as_in_memory");
    let mut memory = InMemoryIdempotencyStore::default();
    let mut keys: Vec<_> = (0..29).map(|n| key(&format!("{n:040x}"))).collect();
    keys.push(key("引號 \" \\ \n \u{2028}"));
    let mut seed: u32 = 7;
    let mut pick = |count: u32| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        ((seed >> 16) % count) as usize
    };
    let mut accepted = 0;
    let kind = |result: Result<(), PortError>| result.map_err(|e| is_rejected::<()>(Err(e)));
    for _ in 0..400 {
        let key = &keys[pick(30)];
        let version = [1, u64::MAX][pick(2)];
        let mut store = open(&file);
        match pick(5) {
            0 | 1 => {
                let at = [
                    NOW,
                    LATER,
                    "2026-12-15T00:00:00.5Z",
                    "",
                    AUDIT_TIME_PLACEHOLDER,
                ];
                let at = at[pick(5)];
                let answer = store.reserve(key, version, at);
                let expected = memory.reserve(key, version, at);
                accepted += usize::from(expected == Ok(None));
                assert_eq!(is_rejected(answer.clone()), is_rejected(expected.clone()));
                assert_eq!(answer.ok(), expected.ok());
            }
            2 => {
                let outcome = [
                    COMPLETE,
                    ESCALATE,
                    ExecutorOutcome::Reconcile,
                    ExecutorOutcome::NoDuplicateEffect,
                ][pick(4)];
                let id = ["decision-1", "\"引號\"", " ", "a\u{200b}"][pick(4)];
                let expected = memory.complete(key, version, outcome, id);
                accepted += usize::from(expected.is_ok());
                let answer = store.complete(key, version, outcome, id);
                assert_eq!(kind(answer), kind(expected));
            }
            3 => {
                let expected = memory.release(key, version);
                accepted += usize::from(expected.is_ok());
                assert_eq!(kind(store.release(key, version)), kind(expected));
            }
            _ => {}
        }
        assert_eq!(store.state(key), memory.state(key));
        assert_eq!(open(&file).in_flight(), memory.in_flight());
    }
    let store = open(&file);
    for key in &keys {
        assert_eq!(store.state(key), memory.state(key));
    }
    assert!(accepted > 40, "{accepted}");
}

/// A refused call leaves nothing behind.
#[test]
fn s_p3_04_8_refused_calls_write_nothing() {
    let file = new_file("refused");
    let mut store = open(&file);
    let (settled_key, open_key) = (key(HEAD), key(OTHER_HEAD));
    store.reserve(&settled_key, 1, NOW).unwrap();
    store
        .complete(&settled_key, 1, COMPLETE, "decision-1")
        .unwrap();
    store.reserve(&open_key, 1, NOW).unwrap();
    let before = fs::read(&file).unwrap();
    assert_eq!(
        store.reserve(&settled_key, 2, LATER),
        Ok(Some(settled(COMPLETE, "decision-1")))
    );
    assert_eq!(store.reserve(&open_key, 2, LATER), Ok(Some(in_flight(1))));
    assert!(is_rejected(store.reserve(&open_key, 2, "")));
    assert!(is_rejected(store.release(&settled_key, 1)));
    assert!(is_rejected(store.release(&open_key, 2)));
    assert!(is_rejected(store.complete(
        &settled_key,
        1,
        ESCALATE,
        "decision-2"
    )));
    assert!(is_rejected(store.complete(&open_key, 1, COMPLETE, " ")));
    assert_eq!(fs::read(&file).unwrap(), before);
}

/// No call accepts the content, and none changes it.
fn assert_refused_untouched(store: &mut FileIdempotencyStore, file: &Path, why: &str) {
    let before = fs::read(file).ok();
    for key in [&key(HEAD), &key("unknown")] {
        assert_unavailable(store.state(key), why);
        assert_unavailable(store.reserve(key, 1, NOW), why);
        assert_unavailable(store.complete(key, 1, COMPLETE, "decision-9"), why);
        assert_unavailable(store.release(key, 1), why);
    }
    assert_unavailable(store.in_flight(), why);
    assert_unavailable(FileIdempotencyStore::open(file).map(|_| ()), why);
    assert_eq!(fs::read(file).ok(), before, "{why}");
}

/// Two operations: one settled, one released and reserved anew.
fn filled(name: &str) -> (PathBuf, String) {
    let file = new_file(name);
    let mut store = open(&file);
    store.reserve(&key(HEAD), 1, NOW).unwrap();
    store
        .complete(&key(HEAD), 1, COMPLETE, "decision-1")
        .unwrap();
    store.reserve(&key(OTHER_HEAD), 1, NOW).unwrap();
    store.release(&key(OTHER_HEAD), 1).unwrap();
    store.reserve(&key(OTHER_HEAD), 2, NOW).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    (file, text)
}

#[test]
fn s_p3_04_8_damaged_records_are_never_no_record() {
    let (file, good) = filled("damaged");
    let lines: Vec<&str> = good.split_inclusive('\n').collect();
    assert_eq!(lines.len(), 6);
    let edited = |from: &str, to: &str| {
        assert!(good.contains(from), "{from}");
        good.replacen(from, to, 1).into_bytes()
    };
    let without = |i: usize| {
        let mut rest = lines.clone();
        rest.remove(i);
        rest.concat().into_bytes()
    };
    for (content, why) in [
        (Vec::new(), "empty"),
        (b"\n".to_vec(), "blank line"),
        (b"[]\n".to_vec(), "something else"),
        (format!("{good}{{}}\n").into_bytes(), "no fields"),
        (format!("{good}null\n").into_bytes(), "no object"),
        ([good.as_bytes(), &[0xff, b'\n']].concat(), "not UTF-8"),
        ([good.as_bytes(), &[0; 40]].concat(), "zeros at the end"),
        (
            [b"\xef\xbb\xbf", good.as_bytes()].concat(),
            "byte order mark",
        ),
        (good.replace('\n', "\r\n").into_bytes(), "other line ends"),
        (edited("\n{", "\n\n{"), "blank line in between"),
        (edited("}\n{", "}{"), "two in one line"),
        (without(0), "first line is gone"),
        (without(1), "a reservation is gone"),
        (without(2), "a result is gone"),
        (without(4), "a release is gone"),
        (
            format!("{good}{}", lines[0]).into_bytes(),
            "first line twice",
        ),
        (format!("{good}{}", lines[1]).into_bytes(), "reserved twice"),
        (format!("{good}{}", lines[4]).into_bytes(), "released twice"),
        (edited("COMPLETE_AND_TRIGGER", "RECONCILE"), "no result"),
        (edited("COMPLETE_AND_TRIGGER", "MAYBE"), "unknown result"),
        (edited("\"decision-1\"", "\" \""), "names no decision"),
        (edited("\"decision-1\"", "null"), "decision is null"),
        (edited(NOW, "1970-01-01T00:00:00Z"), "no real time"),
        (edited(NOW, "today"), "no time"),
        (
            edited("\"grant_version\":1", "\"grant_version\":1.0"),
            "fraction",
        ),
        (
            edited("\"grant_version\":1", "\"grant_version\":-1"),
            "negative",
        ),
        (edited("\"reserved_at\"", "\"reserved\""), "unknown field"),
        (edited("\n{", "\n{\"x\":1,"), "one more field"),
        // `serde_json` alone keeps the last one and would call this fine.
        (edited("\n{", "\n{\"grant_version\":9,"), "field twice"),
        (
            edited(",\"grant", ", \"grant"),
            "form that was never written",
        ),
    ] {
        fs::write(&file, &good).unwrap();
        let mut store = open(&file);
        fs::write(&file, &content).unwrap();
        assert_refused_untouched(&mut store, &file, why);
    }
}

/// Cut anywhere inside a line, also for a store that is opened only afterwards.
#[test]
fn s_p3_04_8_cut_records_are_refused() {
    let (file, good) = filled("cut");
    for end in (0..good.len())
        .step_by(7)
        .filter(|i| !good[..*i].ends_with('\n'))
    {
        fs::write(&file, &good[..end]).unwrap();
        let opened = FileIdempotencyStore::open(&file).map(|_| ());
        assert_unavailable(opened, &format!("cut at {end}"));
    }
    // Cut between two lines, nothing shows it but what a store has seen before.
    let ends = good.match_indices('\n').map(|(i, _)| i + 1);
    for end in ends.filter(|end| *end < good.len()) {
        fs::write(&file, &good).unwrap();
        let mut store = open(&file);
        fs::write(&file, &good[..end]).unwrap();
        assert_unavailable(store.state(&key(HEAD)), "shorter than before");
        assert_unavailable(store.reserve(&key(HEAD), 1, NOW), "shorter than before");
        assert_eq!(fs::read_to_string(&file).unwrap(), good[..end]);
    }
}

/// What the file alone cannot show. The one who starts the engine compares it with the audit.
#[test]
fn s_p3_04_8_changes_that_only_the_audit_shows() {
    let (file, good) = filled("not_shown");
    let version = ("\"grant_version\":2", "\"grant_version\":3");
    assert_eq!(good.matches(version.0).count(), 1);
    fs::write(&file, good.replace(version.0, version.1)).unwrap();
    assert_eq!(open(&file).state(&key(OTHER_HEAD)), Ok(Some(in_flight(3))));
    let last = good.trim_end().rfind('\n').unwrap() + 1;
    fs::write(&file, &good[..last]).unwrap();
    assert_eq!(open(&file).state(&key(OTHER_HEAD)), Ok(None));
}

/// Records are only made anew where someone asks for that, and never over others.
#[test]
fn s_p3_04_8_missing_records_are_not_made_anew() {
    let file = no_file("missing");
    assert_unavailable(FileIdempotencyStore::open(&file).map(|_| ()), "missing");
    assert!(!file.exists());

    let mut store = FileIdempotencyStore::create(&file).unwrap();
    assert_eq!(store.state(&key(HEAD)), Ok(None));
    assert_eq!(store.reserve(&key(HEAD), 1, NOW), Ok(None));
    let before = fs::read(&file).unwrap();
    assert!(is_rejected(FileIdempotencyStore::create(&file).map(|_| ())));
    assert_eq!(fs::read(&file).unwrap(), before);
    assert_eq!(open(&file).state(&key(HEAD)), Ok(Some(in_flight(1))));

    fs::remove_file(&file).unwrap();
    assert_refused_untouched(&mut store, &file, "gone");
    assert!(!file.exists());

    let nowhere = file.with_extension("missing").join("records.jsonl");
    for bad in [nowhere.as_path(), file.parent().unwrap()] {
        assert!(FileIdempotencyStore::create(bad).is_err());
        assert_unavailable(FileIdempotencyStore::open(bad).map(|_| ()), "no file");
    }
}
