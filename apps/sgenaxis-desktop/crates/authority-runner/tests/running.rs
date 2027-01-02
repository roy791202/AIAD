//! What is known only while running, and that a request is stored before it is sent. Recorded
//! answers and fakes only: nothing here connects anywhere or merges anything.
#[path = "../../authority/tests/support/mod.rs"]
mod support;

/// What works out the fingerprint when the program is built.
#[allow(dead_code)]
#[path = "../build.rs"]
mod build;

use eluslot_authority::adapters::certification_fake::FakeCertification;
use eluslot_authority::adapters::clock_fixed::FixedClock;
use eluslot_authority::adapters::command_fake::CommandAnswer;
use eluslot_authority::adapters::idempotency_file::FileIdempotencyStore;
use eluslot_authority::adapters::identity_mock::MockIdentity;
use eluslot_authority::adapters::merge_fake::{FakeMergeExecutor, MergeAnswer};
use eluslot_authority::adapters::platform_fake::FakePlatformStatus;
use eluslot_authority::adapters::publish_fake::FakePublishExecutor;
use eluslot_authority::adapters::registry_mem::InMemoryRegistry;
use eluslot_authority::adapters::seam::{CommandOutput, CommandRunner, Secret};
use eluslot_authority::adapters::secret_fake::FakeSecretSource;
use eluslot_authority::app::evaluate::EvaluatePorts;
use eluslot_authority::app::execute::ExecutePorts;
use eluslot_authority::app::reconcile::{reconcile, ReconcilePorts};
use eluslot_authority::core::contracts::*;
use eluslot_authority::ports::*;
use eluslot_authority_runner::clock::SystemClock;
use eluslot_authority_runner::fingerprint;
use eluslot_authority_runner::local_stop::LocalStop;
use eluslot_authority_runner::policy::{RunningPolicy, RunningProgram, RunningValues};
use eluslot_authority_runner::request_log::RequestLog;
use eluslot_authority_runner::trusted_file::TrustedFile;
use serde_json::json;
use std::cell::Cell;
use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex};
use support::{qualified_merge_snapshot, qualified_publish_snapshot, ASSET_DIGEST, HEAD};

const COMMIT: &str = "abcdefabcdefabcdefabcdefabcdefabcdefabcd";
const REPOSITORY: &str = "example/repo";
const NOON: &str = "2026-12-15T12:00:00Z";
const LATE: &str = "2026-12-15T23:59:59Z";
const NEXT_DAY: &str = "2026-12-16T00:00:00Z";

// --- The policy file -------------------------------------------------------------------------

/// GitHub with a policy file on `main` that lets two repositories through.
struct Site(String);

impl Site {
    fn with_limit(limit: u64) -> Self {
        let repository = |name: &str| {
            json!({
                "name": name, "mode": "on", "max_merges_per_day": limit,
                "evidence_sources": {
                    "ci": [], "ci_confirmation": [], "security": [], "security_confirmation": [],
                    "post_merge": [], "acceptance": [], "review": [],
                },
            })
        };
        let file = json!({
            "version": 2, "protected_paths": ["docs/rules/"],
            "identities": {
                "owner": { "name": "owner", "account_id": 300 },
                "engine": { "name": "agent", "account_id": 400 },
            },
            "repositories": [repository(REPOSITORY), repository("example/other")],
        });
        Self(file.to_string())
    }
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for part in bytes.chunks(3) {
        let at = |i: usize| u32::from(*part.get(i).unwrap_or(&0));
        let bits = at(0) << 16 | at(1) << 8 | at(2);
        for i in 0..4 {
            let letter = LETTERS[(bits >> (18 - 6 * i) & 63) as usize];
            out.push(if i <= part.len() { letter as char } else { '=' });
        }
    }
    out
}

impl CommandRunner for Site {
    fn run(&self, _: &str, args: &[&str], _: Option<&Secret>) -> CommandAnswer {
        let path = args[args.len() - 1];
        let answer = if path.ends_with("git/ref/heads/main") {
            json!({ "ref": "refs/heads/main", "object": { "type": "commit", "sha": COMMIT } })
        } else {
            let file = "apps/sgenaxis-desktop/crates/authority/settings/merge_policy.json";
            json!({
                "type": "file", "path": file, "encoding": "base64", "size": self.0.len(),
                "content": base64(self.0.as_bytes()),
                "url": format!("https://api.github.com/{path}"),
            })
        };
        Ok(CommandOutput {
            exit_code: Some(0),
            stdout: answer.to_string(),
            stderr: String::new(),
        })
    }
}

// --- The machine -----------------------------------------------------------------------------

/// Gives these times one after the other, and the last one from then on. An empty one is a
/// clock that cannot be read.
struct Times(Mutex<VecDeque<&'static str>>);

impl Times {
    fn new(times: &[&'static str]) -> Self {
        Self(Mutex::new(times.iter().copied().collect()))
    }
}

impl ClockPort for Times {
    fn now_utc(&self) -> Result<String, PortError> {
        let mut times = self.0.lock().unwrap();
        let now = if times.len() > 1 {
            times.pop_front().unwrap()
        } else {
            times[0]
        };
        let unknown = || PortError::Unavailable("no time".into());
        (!now.is_empty())
            .then(|| now.to_owned())
            .ok_or_else(unknown)
    }
}

/// Keeps what was decided, and does something after the first event: that is the end of the
/// first judgement, before anything is stored.
#[derive(Default)]
struct Audit<'a> {
    events: Vec<AuditEvent>,
    after_first: Option<Box<dyn FnOnce() + 'a>>,
}

impl AuditStorePort for Audit<'_> {
    fn next_decision_id(&mut self) -> Result<String, PortError> {
        Ok(format!("decision-{}", self.events.len() + 1))
    }
    fn append(&mut self, event: &AuditEvent) -> Result<(), PortError> {
        self.events.push(event.clone());
        if let Some(then) = self.after_first.take() {
            then();
        }
        Ok(())
    }
}

type State = Result<Option<OperationRecord>, PortError>;

/// The records of what was sent, but the first question about one may get another answer.
struct Operations {
    store: FileIdempotencyStore,
    first: Mutex<Option<State>>,
}

impl IdempotencyStorePort for Operations {
    fn state(&self, key: &OperationKey) -> State {
        let first = self.first.lock().unwrap().take();
        first.unwrap_or_else(|| self.store.state(key))
    }
    fn reserve(&mut self, key: &OperationKey, version: u64, at: &str) -> State {
        self.store.reserve(key, version, at)
    }
    fn complete(
        &mut self,
        key: &OperationKey,
        version: u64,
        outcome: ExecutorOutcome,
        decision_id: &str,
    ) -> Result<(), PortError> {
        self.store.complete(key, version, outcome, decision_id)
    }
    fn release(&mut self, key: &OperationKey, version: u64) -> Result<(), PortError> {
        self.store.release(key, version)
    }
    fn in_flight(&self) -> Result<Vec<(String, OperationRecord)>, PortError> {
        self.store.in_flight()
    }
}

/// The records of one program, in a folder of its own.
struct Machine {
    folder: PathBuf,
    limit: u64,
    answer: MergeAnswer,
    first_state: Option<State>,
}

/// What came of one request.
struct Sent {
    result: Result<ExecutorOutcome, Refusal>,
    /// How often the executor was called.
    calls: usize,
}

impl Sent {
    fn is_sent(&self) -> bool {
        // The platform of these tests shows no merge yet, so nothing is settled.
        let is_open = matches!(self.result, Ok(ExecutorOutcome::Reconcile));
        assert_eq!(is_open, self.calls == 1, "{:?} {}", self.result, self.calls);
        is_open
    }

    fn is_denied(&self) -> bool {
        self.calls == 0 && matches!(self.result, Err(Refusal::Denied(_)))
    }

    fn is_blocked(&self) -> bool {
        self.calls == 0 && matches!(self.result, Err(Refusal::Blocked(_)))
    }
}

/// Looks at the stored requests at the moment of the merge.
struct Executor<'a> {
    fake: FakeMergeExecutor,
    log: &'a Path,
    expected: AuthorityRequest,
}

impl MergeExecutorPort for Executor<'_> {
    fn apply_merge(&mut self, operation: AuthorizedMerge) -> Result<MergeReceipt, PortError> {
        let clock = FixedClock::new(NOON);
        let log = RequestLog::open(self.log, &clock).unwrap();
        let key = OperationKey::for_request(&self.expected);
        let stored = log.request(key.as_str()).unwrap();
        assert_eq!(stored.as_ref(), Some(&self.expected));
        self.fake.apply_merge(operation)
    }
}

impl Machine {
    /// Started for the first time.
    fn new(name: &str, limit: u64) -> Self {
        let machine = Self::before_the_start(name, limit);
        RequestLog::create(machine.log(), &SystemClock).unwrap();
        machine
    }

    fn before_the_start(name: &str, limit: u64) -> Self {
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join("authority_runner_running")
            .join(name);
        if folder.exists() {
            fs::remove_dir_all(&folder).unwrap();
        }
        fs::create_dir_all(&folder).unwrap();
        FileIdempotencyStore::create(folder.join("operations.jsonl")).unwrap();
        Self {
            folder,
            limit,
            answer: MergeAnswer::Merge,
            first_state: None,
        }
    }

    fn log(&self) -> PathBuf {
        self.folder.join("requests.jsonl")
    }

    fn stored(&self) -> String {
        fs::read_to_string(self.log()).unwrap()
    }

    fn operations(&self) -> FileIdempotencyStore {
        FileIdempotencyStore::open(self.folder.join("operations.jsonl")).unwrap()
    }

    fn send(&self, now: &'static str, request: &AuthorityRequest) -> Sent {
        self.send_with(&Times::new(&[now]), request, &|_| {}, None)
    }

    /// As a program that was just started does it.
    fn send_with(
        &self,
        clock: &dyn ClockPort,
        request: &AuthorityRequest,
        change: &dyn Fn(&mut Grant),
        after_first: Option<Box<dyn FnOnce() + '_>>,
    ) -> Sent {
        match RequestLog::open(self.log(), clock) {
            Ok(log) => self.send_by(&log, clock, request, change, after_first),
            // Such a program does not get as far as a decision.
            Err(_) => Sent {
                result: Err(Refusal::Denied(Rationale {
                    reason: "no log".into(),
                    evidence_refs: Vec::new(),
                })),
                calls: 0,
            },
        }
    }

    fn send_by(
        &self,
        log: &RequestLog<'_>,
        clock: &dyn ClockPort,
        request: &AuthorityRequest,
        change: &dyn Fn(&mut Grant),
        after_first: Option<Box<dyn FnOnce() + '_>>,
    ) -> Sent {
        let mut sample = qualified_merge_snapshot();
        sample.platform.as_mut().unwrap().target = Some(request.target.clone());
        let (site, secrets) = (
            Site::with_limit(self.limit),
            FakeSecretSource::with_secret("github_pat_FAKE_TEST"),
        );
        let running = RunningProgram(log);
        let policy = RunningPolicy::new(TrustedFile::new(&site, &secrets), no_stop(), &running);
        let mut grant = sample.grant.unwrap();
        grant.resource = request.resource.clone();
        if let Ok(status) = policy.policy(request) {
            grant.policy_digest = status.policy_digest;
            grant.loop_fingerprint = status.loop_fingerprint;
        }
        change(&mut grant);
        let identity = || {
            MockIdentity::default()
                .with_issuer("owner")
                .with_approval("owner", "approval-1")
        };
        let mut registry = InMemoryRegistry::new(Arc::new(identity()));
        registry.register_verified(grant).unwrap();
        let path = self.log();
        let mut merge = Executor {
            fake: FakeMergeExecutor::new(HEAD),
            log: &path,
            expected: request.clone(),
        };
        merge.fake.set_answer(self.answer.clone());
        let mut audit = Audit {
            after_first,
            ..Audit::default()
        };
        let mut ports = ExecutePorts {
            evidence: EvaluatePorts {
                registry: &registry,
                identity: &identity(),
                certification: &FakeCertification::new(sample.certification.unwrap()),
                clock,
                policy: &policy,
                platform: &FakePlatformStatus::new(sample.platform.unwrap()),
                audit: &mut audit,
            },
            idempotency: &mut Operations {
                store: self.operations(),
                first: Mutex::new(self.first_state.clone()),
            },
            merge: &mut merge,
            publish: Some(&mut FakePublishExecutor::new(ASSET_DIGEST)),
        };
        let result = log.send(&mut ports, request);
        assert!(!audit.events.is_empty());
        Sent {
            result,
            calls: merge.fake.calls().len(),
        }
    }
}

fn no_stop() -> LocalStop {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("running_no_stop");
    fs::create_dir_all(&folder).unwrap();
    LocalStop::new(folder.join("STOP"))
}

fn pull(number: u64) -> AuthorityRequest {
    AuthorityRequest {
        pr_number: Some(number),
        ..qualified_merge_snapshot().request
    }
}

// --- 08-11: the values -----------------------------------------------------------------------

#[test]
fn s_p3_08_11_running_values() {
    let request = pull(7);
    assert!(Machine::new("values", 1).send(NOON, &request).is_sent());

    // The time cannot be told. Then nothing is stored either.
    for now in ["", "noon", "2026-12-15"] {
        let machine = Machine::new("values", 1);
        let before = machine.stored();
        assert!(machine.send(now, &request).is_denied(), "{now}");
        assert_eq!(machine.stored(), before, "{now}");
    }

    // The grant names another version of the rules or of the program.
    let changes: [&dyn Fn(&mut Grant); 2] =
        [&|grant| grant.policy_digest = "c".repeat(64), &|grant| {
            grant.loop_fingerprint = "c".repeat(64)
        }];
    for change in changes {
        let machine = Machine::new("values", 1);
        let before = machine.stored();
        let sent = machine.send_with(&Times::new(&[NOON]), &request, change, None);
        assert!(sent.is_blocked(), "{:?}", sent.result);
        assert_eq!(machine.stored(), before);
    }
}

#[test]
fn s_p3_08_11_only_so_many_a_day() {
    for limit in 0..4 {
        let machine = Machine::new("limit", limit);
        for number in 1..6 {
            let sent = machine.send(NOON, &pull(number));
            assert_eq!(sent.is_sent(), number <= limit, "{limit} {number}");
            assert_eq!(sent.is_denied(), number > limit, "{limit} {number}");
        }
    }
}

#[test]
fn s_p3_08_11_same_request_is_counted_once() {
    let mut machine = Machine::new("once", 1);
    // It certainly had no effect, so it may be tried again.
    machine.answer = MergeAnswer::Reject;
    for _ in 0..3 {
        let sent = machine.send(NOON, &pull(7));
        assert_eq!(sent.calls, 1, "{:?}", sent.result);
    }
    let new_head = AuthorityRequest {
        head_sha: Some(COMMIT.into()),
        ..pull(7)
    };
    // One that was not merged in the end counts all the same, and another head of the same
    // pull request is another merge.
    for other in [pull(8), new_head.clone()] {
        let clock = FixedClock::new(NOON);
        let log = RequestLog::open(machine.log(), &clock).unwrap();
        assert_eq!(log.others_today(&other), Ok(1));
        assert_eq!(log.others_today(&pull(7)), Ok(0));
    }
    assert!(machine.send(NOON, &pull(8)).is_denied());
    // Asked for by someone else, it is the same merge.
    let clock = FixedClock::new(NOON);
    let log = RequestLog::open(machine.log(), &clock).unwrap();
    let of_another = AuthorityRequest {
        subject: "agent-y".into(),
        ..pull(7)
    };
    assert_eq!(log.others_today(&of_another), Ok(0));
    // And it is what the one who asked last wanted that may be in flight.
    machine.answer = MergeAnswer::UnavailableMerged;
    let as_subject = |grant: &mut Grant| grant.subject = "agent-y".into();
    let sent = machine.send_with(&clock, &of_another, &as_subject, None);
    assert!(sent.is_sent());
    let key = OperationKey::for_request(&pull(7));
    assert_eq!(log.request(key.as_str()), Ok(Some(of_another)));
}

#[test]
fn s_p3_08_11_each_repository_by_itself() {
    let machine = Machine::new("repositories", 1);
    let other = AuthorityRequest {
        resource: "example/other".into(),
        ..pull(8)
    };
    assert!(machine.send(NOON, &pull(7)).is_sent());
    assert!(machine.send(NOON, &other).is_sent());
    assert!(machine.send(NOON, &pull(9)).is_denied());
    let clock = FixedClock::new(NOON);
    let log = RequestLog::open(machine.log(), &clock).unwrap();
    // The same one for the platform.
    let in_capitals = AuthorityRequest {
        resource: "Example/REPO".into(),
        ..pull(8)
    };
    assert_eq!(log.others_today(&in_capitals), Ok(1));
}

#[test]
fn s_p3_08_11_new_day_in_utc() {
    let machine = Machine::new("day", 1);
    assert!(machine.send("2026-12-15T00:00:00Z", &pull(1)).is_sent());
    assert!(machine.send(LATE, &pull(2)).is_denied());
    assert!(machine.send(NEXT_DAY, &pull(2)).is_sent());
    assert!(machine.send(NEXT_DAY, &pull(3)).is_denied());
    // The next month and the next year.
    let machine = Machine::new("day", 1);
    for (number, now) in ["2026-12-02T10:00:00Z", "2026-12-20T09:00:00Z"]
        .into_iter()
        .enumerate()
    {
        assert!(
            machine.send(now, &pull(number as u64 + 1)).is_sent(),
            "{now}"
        );
    }
}

/// The same day of another month or year is another day.
#[test]
fn s_p3_08_11_day_with_month_and_year() {
    let machine = Machine::new("month", 9);
    assert!(machine.send(NOON, &pull(1)).is_sent());
    for (now, others) in [
        (NOON, 1),
        ("2027-01-15T12:00:00Z", 0),
        ("2027-12-15T12:00:00Z", 0),
        ("2026-12-16T12:00:00Z", 0),
    ] {
        let clock = FixedClock::new(now);
        let log = RequestLog::open(machine.log(), &clock).unwrap();
        assert_eq!(log.others_today(&pull(2)), Ok(others), "{now}");
    }
}

/// A clock that was put back may give a day that is over, whose count says nothing of today.
#[test]
fn s_p3_08_11_clock_that_was_put_back() {
    let machine = Machine::new("back", 3);
    assert!(machine.send(NEXT_DAY, &pull(1)).is_sent());
    let before = machine.stored();
    assert!(machine.send(LATE, &pull(2)).is_denied());
    assert_eq!(machine.stored(), before);
    // Whatever repository the later one was for.
    let other = AuthorityRequest {
        resource: "example/other".into(),
        ..pull(2)
    };
    assert!(machine.send(LATE, &other).is_denied());

    // Within one day nothing is forgotten.
    let machine = Machine::new("back", 1);
    assert!(machine.send(LATE, &pull(1)).is_sent());
    assert!(machine.send(NOON, &pull(2)).is_denied());
}

/// Stored for one day and judged again on the next, it would count for neither.
#[test]
fn s_p3_08_11_day_ends_before_it_is_sent() {
    for late in 1..5 {
        let mut times = vec![LATE; late];
        times.push(NEXT_DAY);
        let machine = Machine::new("midnight", 1);
        let before = machine.stored();
        // The first judgement of the helper itself, which has nothing to do with this.
        let sent = machine.send_with(&Times::new(&times), &pull(1), &|_| {}, None);
        let stored = machine.stored();
        let is_late = stored != before && stored.contains(LATE);
        assert_eq!(sent.calls == 0, is_late, "{late}: {:?}", sent.result);
        if sent.calls == 0 {
            assert!(sent.is_denied(), "{:?}", sent.result);
        }
    }

    // A program that goes on running can ask for it again.
    let machine = Machine::new("midnight", 1);
    let clock = Times::new(&[LATE, LATE, LATE, LATE, NEXT_DAY]);
    let log = RequestLog::open(machine.log(), &clock).unwrap();
    let first = machine.send_by(&log, &clock, &pull(1), &|_| {}, None);
    assert!(first.is_denied(), "{:?}", first.result);
    assert!(machine.stored().contains(LATE));
    let again = machine.send_by(&log, &clock, &pull(1), &|_| {}, None);
    assert!(again.is_sent());
}

// --- 08-11: the log --------------------------------------------------------------------------

/// Every state of the log that is not certain is as good as no budget, and it stays as it is
/// for a person to look at.
#[test]
fn s_p3_08_11_unclear_log_is_no_budget() {
    let machine = Machine::new("unclear", 9);
    for number in 1..4 {
        assert!(machine.send(NOON, &pull(number)).is_sent());
    }
    let good = machine.stored();
    let lines: Vec<&str> = good.split_inclusive('\n').collect();
    assert_eq!(lines.len(), 4);
    let join = |lines: &[&str]| lines.concat().into_bytes();
    let mut damaged = vec![
        Vec::new(),
        join(&lines[1..]),
        join(&[lines[0], lines[2], lines[3]]),
        join(&[lines[0], lines[1], lines[3]]),
        join(&[lines[0], lines[2], lines[1], lines[3]]),
        join(&[lines[0], lines[0], lines[1]]),
        good[..good.len() - 1].into(),
        good[..good.len() - 9].into(),
        format!("{good}\n").into(),
        format!("{good}{{}}\n").into(),
        format!("{good}{}", good.lines().last().unwrap()).into(),
        good.replace('\n', "\r\n").into(),
        {
            let mut bytes = good.clone().into_bytes();
            bytes[good.find("agent-x").unwrap()] = 0xff;
            bytes
        },
        good.replacen("12:00:00Z", "12:00:00", 1).into(),
        good.replacen("2026-12-15", "2026-13-15", 1).into(),
        good.replacen("\"pr_number\":1", "\"pr_number\":-1", 1)
            .into(),
        good.replacen("\"pr_number\":1", "\"pr_number\":\"1\"", 1)
            .into(),
        good.replacen("\"pr_number\":1", "\"pr_number\":1,\"pr_number\":2", 1)
            .into(),
        good.replacen("\"pr_number\":1", "\"pr_number\":1,\"x\":2", 1)
            .into(),
        [good.as_bytes(), b"\xff\n"].concat(),
    ];
    for name in [
        "after",
        "stored_at",
        "subject",
        "repository",
        "target",
        "pr_number",
        "head_sha",
    ] {
        assert!(good.contains(&format!("\"{name}\":")), "{name}");
        damaged.push(good.replacen(&format!("\"{name}\":"), "\"y\":", 1).into());
    }
    for (case, content) in damaged.iter().enumerate() {
        fs::write(machine.log(), content).unwrap();
        let clock = FixedClock::new(NOON);
        assert!(RequestLog::open(machine.log(), &clock).is_err(), "{case}");
        assert!(machine.send(NOON, &pull(9)).is_denied(), "{case}");
        assert_eq!(&fs::read(machine.log()).unwrap(), content, "{case}");
    }
    fs::write(machine.log(), &good).unwrap();
    assert!(machine.send(NOON, &pull(9)).is_sent());
}

/// The same while the program is running.
#[test]
fn s_p3_08_11_log_that_is_lost_while_running() {
    let machine = Machine::new("lost", 9);
    let clock = FixedClock::new(NOON);
    let log = RequestLog::open(machine.log(), &clock).unwrap();
    let empty = machine.stored();
    for number in 1..3 {
        let sent = machine.send_by(&log, &clock, &pull(number), &|_| {}, None);
        assert!(sent.is_sent());
    }
    let good = machine.stored();
    let is_refused = |case: &str| {
        let failure = log.others_today(&pull(9));
        assert!(matches!(failure, Err(PortError::Unavailable(_))), "{case}");
        let key = OperationKey::for_request(&pull(1));
        assert!(log.request(key.as_str()).is_err(), "{case}");
        let sent = machine.send_by(&log, &clock, &pull(9), &|_| {}, None);
        assert!(sent.is_denied(), "{case}: {:?}", sent.result);
    };
    // Whole lines are gone at the end, which a program that starts now cannot see.
    let last_line = good.lines().last().unwrap().len() + 1;
    for (case, content) in [
        ("all", &empty[..]),
        ("last", &good[..good.len() - last_line]),
    ] {
        fs::write(machine.log(), content).unwrap();
        is_refused(case);
    }
    fs::remove_file(machine.log()).unwrap();
    is_refused("no file");
    assert!(!machine.log().exists());
    fs::create_dir(machine.log()).unwrap();
    is_refused("a folder");
    fs::remove_dir(machine.log()).unwrap();
    fs::write(machine.log(), &good).unwrap();
    assert_eq!(log.others_today(&pull(9)), Ok(2));
}

/// Only the very first start may make it: without it nobody knows what was sent.
#[test]
fn s_p3_08_11_log_is_made_once() {
    let machine = Machine::before_the_start("made", 1);
    let clock = FixedClock::new(NOON);
    let opened = RequestLog::open(machine.log(), &clock);
    assert!(matches!(opened, Err(PortError::Unavailable(_))));
    assert!(!machine.log().exists());
    assert!(machine.send(NOON, &pull(1)).is_denied());

    RequestLog::create(machine.log(), &clock).unwrap();
    assert!(machine.send(NOON, &pull(1)).is_sent());
    let before = machine.stored();
    let again = RequestLog::create(machine.log(), &clock);
    assert!(matches!(again, Err(PortError::Rejected(_))));
    assert_eq!(machine.stored(), before);
    let nowhere = RequestLog::create(machine.folder.join("none/requests.jsonl"), &clock);
    assert!(matches!(nowhere, Err(PortError::Unavailable(_))));
}

// --- 08-11: two programs at once -------------------------------------------------------------

/// Another program sends its request after this one was let through, before it is stored.
#[test]
fn s_p3_08_11_judged_again_once_it_is_stored() {
    let machine = Machine::new("between", 1);
    let sent_meanwhile = Cell::new(false);
    let meanwhile = || sent_meanwhile.set(machine.send(NOON, &pull(2)).is_sent());
    let clock = Times::new(&[NOON]);
    let sent = machine.send_with(&clock, &pull(1), &|_| {}, Some(Box::new(meanwhile)));
    assert!(sent_meanwhile.get());
    assert!(sent.is_denied(), "{:?}", sent.result);
}

/// All of them are let through at the same moment; the limit holds all the same.
#[test]
fn s_p3_08_11_together_never_more_than_the_limit() {
    for limit in 1..4 {
        for _ in 0..5 {
            let machine = Machine::new("together", limit);
            let (barrier, calls) = (Barrier::new(4), AtomicUsize::new(0));
            std::thread::scope(|scope| {
                for number in 1..5 {
                    let (machine, barrier, calls) = (&machine, &barrier, &calls);
                    scope.spawn(move || {
                        let wait = Box::new(|| {
                            barrier.wait();
                        });
                        let clock = Times::new(&[NOON]);
                        let sent = machine.send_with(&clock, &pull(number), &|_| {}, Some(wait));
                        calls.fetch_add(sent.calls, Ordering::SeqCst);
                    });
                }
            });
            let calls = calls.into_inner() as u64;
            assert!(calls <= limit, "{calls} of {limit}");
        }
    }
}

// --- 06-9: stored first ----------------------------------------------------------------------

#[test]
fn s_p3_06_9_only_what_is_allowed_is_stored() {
    let machine = Machine::new("allowed", 1);
    let before = machine.stored();
    let on_other_branch = AuthorityRequest {
        target: "main".into(),
        ..pull(1)
    };
    let mixed = AuthorityRequest {
        asset: qualified_publish_snapshot().request.asset,
        ..pull(1)
    };
    let like_a_credential = AuthorityRequest {
        subject: ["ghp_", &"a1B2".repeat(9)].concat(),
        ..pull(1)
    };
    for request in [
        on_other_branch,
        mixed,
        like_a_credential,
        qualified_publish_snapshot().request,
        AuthorityRequest {
            resource: "example/none".into(),
            ..pull(1)
        },
        AuthorityRequest {
            head_sha: None,
            ..pull(1)
        },
        AuthorityRequest {
            pr_number: None,
            ..pull(1)
        },
    ] {
        let sent = machine.send(NOON, &request);
        assert!(sent.result.is_err() && sent.calls == 0, "{request:?}");
        assert_eq!(machine.stored(), before, "{request:?}");
    }
    assert!(machine.send(NOON, &pull(1)).is_sent());
}

#[test]
fn s_p3_06_9_request_stored_first() {
    // That it is stored by the time of the merge is what `Executor` looks at.
    let machine = Machine::new("stored", 9);
    assert!(machine.send(NOON, &pull(1)).is_sent());

    // It cannot be written, or not read back, once it has been let through.
    let path = machine.log();
    let good = machine.stored();
    let read_only = |is_on: bool| {
        let mut permissions = fs::metadata(&path).unwrap().permissions();
        permissions.set_readonly(is_on);
        fs::set_permissions(&path, permissions).unwrap();
    };
    let spoil: [&dyn Fn(); 4] = [
        &|| read_only(true),
        &|| fs::remove_file(&path).unwrap(),
        &|| fs::write(&path, format!("{good}{{\"after\":")).unwrap(),
        &|| fs::write(&path, &good[..good.len() - 1]).unwrap(),
    ];
    for (case, spoil) in spoil.iter().enumerate() {
        let clock = Times::new(&[NOON]);
        let sent = machine.send_with(&clock, &pull(2), &|_| {}, Some(Box::new(spoil)));
        assert!(sent.is_blocked(), "{case}: {:?}", sent.result);
        let Err(Refusal::Blocked(why)) = sent.result else {
            unreachable!()
        };
        assert_eq!(why.evidence_refs, ["missing:request_record"], "{case}");
        assert_eq!(path.exists(), case != 1);
        if case == 0 {
            read_only(false);
            assert_eq!(machine.stored(), good);
        }
        assert_eq!(machine.operations().in_flight().unwrap().len(), 1);
        fs::write(&path, &good).unwrap();
    }
    // The clock fails between the two.
    for now in ["", "x"] {
        let clock = Times::new(&[NOON, NOON, NOON, now]);
        let sent = machine.send_with(&clock, &pull(2), &|_| {}, None);
        assert!(sent.is_blocked(), "{now}: {:?}", sent.result);
        assert_eq!(machine.stored(), good);
    }
    assert!(machine.send(NOON, &pull(2)).is_sent());
}

/// Every field of the request, whatever is in it.
#[test]
fn s_p3_06_9_stored_as_it_was_asked() {
    let machine = Machine::new("fields", 9);
    let request = AuthorityRequest {
        subject: "agent \"y\" \\ \u{e9}".into(),
        target: "release/1".into(),
        ..pull(12)
    };
    let as_asked = |grant: &mut Grant| {
        grant.subject = request.subject.clone();
        grant.target = request.target.clone();
    };
    let sent = machine.send_with(&Times::new(&[NOON]), &request, &as_asked, None);
    assert!(sent.is_sent());
}

/// It may be in flight, so it is neither stored nor sent once more.
#[test]
fn s_p3_06_9_what_is_on_record_is_not_stored_again() {
    let mut machine = Machine::new("recorded", 9);
    machine.answer = MergeAnswer::UnavailableMerged;
    assert!(machine.send(NOON, &pull(1)).is_sent());
    let stored = machine.stored();
    let by_another = AuthorityRequest {
        subject: "agent-y".into(),
        ..pull(1)
    };
    let as_subject = |grant: &mut Grant| grant.subject = "agent-y".into();
    for (request, change) in [
        (pull(1), &(|_: &mut Grant| {}) as &dyn Fn(&mut Grant)),
        (by_another, &as_subject),
    ] {
        let again = machine.send_with(&Times::new(&[NOON]), &request, change, None);
        assert_eq!(again.result, Ok(ExecutorOutcome::Reconcile));
        assert_eq!(again.calls, 0);
        assert_eq!(machine.stored(), stored);
    }
    // Nor if that changes, or can be told, a moment later: it was not stored for that.
    machine.answer = MergeAnswer::Merge;
    let in_flight = OperationRecord {
        grant_version: 1,
        reserved_at: NOON.into(),
        state: OperationState::InFlight,
    };
    for first in [Ok(Some(in_flight)), Err(PortError::Unavailable("x".into()))] {
        machine.first_state = Some(first);
        let sent = machine.send(NOON, &pull(3));
        assert_eq!(sent.calls, 0, "{:?}", sent.result);
        assert_eq!(machine.stored(), stored);
    }
    machine.first_state = None;
    // Nor if nobody knows whether it is.
    let operations = machine.folder.join("operations.jsonl");
    let spoil = || fs::write(&operations, "").unwrap();
    let clock = Times::new(&[NOON]);
    let sent = machine.send_with(&clock, &pull(2), &|_| {}, Some(Box::new(spoil)));
    assert!(sent.is_blocked(), "{:?}", sent.result);
    assert_eq!(machine.stored(), stored);
}

/// Nobody knows what came of the merge, and the program ends. The next one finds out from
/// what was stored.
#[test]
fn s_p3_06_9_settled_after_a_restart() {
    let mut machine = Machine::new("restart", 9);
    let request = AuthorityRequest {
        target: "develop".into(),
        ..pull(41)
    };
    assert!(machine.send(NOON, &pull(40)).is_sent());
    machine.answer = MergeAnswer::UnavailableMerged;
    assert!(machine.send(NOON, &request).is_sent());

    let clock = FixedClock::new(NEXT_DAY);
    let log = RequestLog::open(machine.log(), &clock).unwrap();
    let mut operations = machine.operations();
    let in_flight = operations.in_flight().unwrap();
    assert_eq!(in_flight.len(), 2);
    let key = OperationKey::for_request(&request);
    assert!(in_flight.iter().any(|(found, _)| found == key.as_str()));
    let found = log.request(key.as_str()).unwrap().unwrap();
    assert_eq!(found, request);
    assert_eq!(log.request("another"), Ok(None));

    let mut sample = qualified_merge_snapshot();
    let platform = sample.platform.as_mut().unwrap();
    platform.post_merge = GateState::Passed;
    platform.remote = RemoteState::Applied {
        result_ref: COMMIT.into(),
        target: "develop".into(),
        external_operation_id: "merge-41".into(),
    };
    let identity = || {
        MockIdentity::default()
            .with_issuer("owner")
            .with_approval("owner", "approval-1")
    };
    let mut registry = InMemoryRegistry::new(Arc::new(identity()));
    registry.register_verified(sample.grant.unwrap()).unwrap();
    let site = Site::with_limit(9);
    let secrets = FakeSecretSource::with_secret("github_pat_FAKE_TEST");
    let running = RunningProgram(&log);
    let mut ports = ReconcilePorts {
        evidence: EvaluatePorts {
            registry: &registry,
            identity: &identity(),
            certification: &FakeCertification::new(sample.certification.unwrap()),
            clock: &clock,
            policy: &RunningPolicy::new(TrustedFile::new(&site, &secrets), no_stop(), &running),
            platform: &FakePlatformStatus::new(sample.platform.unwrap()),
            audit: &mut Audit::default(),
        },
        idempotency: &mut operations,
    };
    let outcome = reconcile(&mut ports, &found);
    assert_eq!(outcome, Ok(ExecutorOutcome::CompleteAndTrigger));
    assert_eq!(operations.in_flight().unwrap().len(), 1);
}

// --- 08-11: the fingerprint ------------------------------------------------------------------

fn crates() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let (entry, name) = entry.map(|e| (e.path(), e.file_name())).unwrap();
        if entry.is_dir() {
            copy(&entry, &to.join(name));
        } else {
            fs::write(to.join(name), fs::read(entry).unwrap()).unwrap();
        }
    }
}

/// A copy of what the fingerprint is made of.
fn copied(name: &str) -> PathBuf {
    let to = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("authority_runner_sources")
        .join(name);
    if to.exists() {
        fs::remove_dir_all(&to).unwrap();
    }
    for part in ["authority", "authority-runner"] {
        copy(&crates().join(part), &to.join("crates").join(part));
    }
    fs::copy(crates().join("../Cargo.lock"), to.join("Cargo.lock")).unwrap();
    to
}

fn of(copy: &Path) -> Result<String, String> {
    build::fingerprint(&copy.join("crates"))
}

fn edit(file: &Path, change: &dyn Fn(&str) -> String) {
    let before = fs::read_to_string(file).unwrap();
    let after = change(&before);
    assert_ne!(before, after, "{}", file.display());
    fs::write(file, after).unwrap();
}

#[test]
fn s_p3_08_11_fingerprint_of_what_was_built() {
    let ours = fingerprint::of_this_build().unwrap();
    assert_eq!(build::fingerprint(&crates()).as_deref(), Ok(&*ours));
    assert!(ours.len() == 64 && ours.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')));
    let clock = FixedClock::new(NOON);
    let machine = Machine::new("fingerprint", 1);
    let log = RequestLog::open(machine.log(), &clock).unwrap();
    assert_eq!(RunningProgram(&log).loop_fingerprint(), Ok(ours.clone()));

    // Not where it is, nor what it was checked out with.
    let copy = copied("same");
    assert_eq!(of(&copy).as_deref(), Ok(&*ours));
    for ends in ["\n", "\r\n"] {
        for file in [
            "Cargo.lock",
            "crates/authority/src/lib.rs",
            "crates/authority-runner/build.rs",
        ] {
            let file = copy.join(file);
            let text = fs::read_to_string(&file).unwrap().replace("\r\n", "\n");
            fs::write(&file, text.replace('\n', ends)).unwrap();
            assert_eq!(of(&copy).as_deref(), Ok(&*ours), "{}", file.display());
        }
    }
    // The tests are not part of the program, and the settings have a digest of their own.
    for file in [
        "authority/settings/merge_policy.json",
        "authority/tests/seam.rs",
        "authority-runner/tests/running.rs",
    ] {
        edit(&copy.join("crates").join(file), &|text| format!("{text} "));
        assert_eq!(of(&copy).as_deref(), Ok(&*ours), "{file}");
    }
}

/// By the description in `build.rs`, worked out with another program.
#[test]
fn s_p3_08_11_fingerprint_as_described() {
    let copy = copied("described");
    fs::remove_dir_all(copy.join("crates")).unwrap();
    for (file, content) in [
        ("authority/Cargo.toml", "a = 1\r\nb = 2\n"),
        ("authority/src/x/y.rs", ""),
        ("authority/tests/x.rs", "left out"),
        ("authority-runner/settings/x.json", "left out"),
        ("authority-runner/src/main.rs", "fn main() {}\n"),
    ] {
        let file = copy.join("crates").join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, content).unwrap();
    }
    let ours = |name: &str, needs: &str| {
        format!(
            "[[package]]\nname = \"{name}\"\nversion = \"0.1.0\"\ndependencies = [\n{needs}]\n\n"
        )
    };
    let other = |name: &str, version: &str, checksum: &str| {
        format!(
            "[[package]]\nname = \"{name}\"\nversion = \"{version}\"\n\
             source = \"registry+x\"\nchecksum = \"{checksum}\"\n"
        )
    };
    let lock = [
        "version = 3\n\n".to_owned(),
        ours(
            "eluslot-authority-runner",
            " \"eluslot-authority\",\n \"two 2.0.0\",\n",
        ),
        ours("eluslot-authority", " \"one\",\n"),
        other("two", "1.0.0", "c0") + "\n",
        other("two", "2.0.0", "c2") + "dependencies = [\n \"one 1.0.0 (registry+x)\",\n]\n\n",
        other("one", "1.0.0", "c1"),
        "\n[[patch.unused]]\nname = \"one\"\nversion = \"1\"\nchecksum = \"y\"\n".to_owned(),
    ];
    fs::write(copy.join("Cargo.lock"), lock.concat()).unwrap();
    assert_eq!(
        of(&copy).as_deref(),
        Ok("41db06ece4f34cedd8caac2ba7a6aeecf7912ab9bb689f67730ce03378548451")
    );
}

#[test]
fn s_p3_08_11_fingerprint_changes_with_the_program() {
    let ours = fingerprint::of_this_build().unwrap();
    let mut seen = vec![ours];
    let mut is_new = |copy: &Path, case: &str| {
        let found = of(copy).unwrap();
        assert!(!seen.contains(&found), "{case}");
        seen.push(found);
    };
    let copy = copied("changed");
    let within = copy.join("crates");
    for file in [
        "authority/Cargo.toml",
        "authority/src/lib.rs",
        "authority/src/core/evaluator.rs",
        "authority/src/adapters/github/merge.rs",
        "authority-runner/Cargo.toml",
        "authority-runner/build.rs",
        "authority-runner/src/request_log.rs",
    ] {
        edit(&within.join(file), &|text| format!("{text} "));
        is_new(&copy, file);
    }
    fs::write(within.join("authority/build.rs"), "").unwrap();
    is_new(&copy, "a new file");
    fs::rename(
        within.join("authority/build.rs"),
        within.join("authority/src/x.rs"),
    )
    .unwrap();
    is_new(&copy, "a new name");
    // The same text in all, divided otherwise.
    for (first, second) in [("ab", "c"), ("a", "bc")] {
        fs::write(within.join("authority/src/x.rs"), first).unwrap();
        fs::write(within.join("authority/src/y.rs"), second).unwrap();
        is_new(&copy, first);
    }
    // What the program depends on, directly or not.
    let lock = fs::read_to_string(copy.join("Cargo.lock"))
        .unwrap()
        .replace("\r\n", "\n");
    let both = ["version", "checksum"].as_slice();
    for (name, fields) in [
        ("sha2\"", both),
        ("serde_json\"", both),
        ("generic-array\"", both),
        // There is another version, which this program does not use.
        ("windows-sys\"\nversion = \"0.61.2\"", &["checksum"]),
        ("windows-link\"", both),
    ] {
        for field in fields {
            let start = lock.find(&format!("name = \"{name}")).unwrap();
            let start = start + lock[start..].find(&format!("{field} = \"")).unwrap();
            let end = start + lock[start..].find("\"\n").unwrap();
            let changed = format!("{}0{}", &lock[..end], &lock[end..]);
            fs::write(copy.join("Cargo.lock"), changed).unwrap();
            is_new(&copy, name);
        }
    }
}

/// Taken from elsewhere, the engine is not the one whose files are covered.
#[test]
fn s_p3_08_11_fingerprint_of_another_engine() {
    let copy = copied("engine");
    let ours = of(&copy).unwrap();
    let ends = "name = \"eluslot-authority\"\nversion = \"0.1.0\"\n";
    let lock = copy.join("Cargo.lock");
    let text = fs::read_to_string(&lock).unwrap().replace("\r\n", "\n");
    assert!(text.contains(ends));
    let with = |more: &str| text.replace(ends, &format!("{ends}{more}"));
    fs::write(&lock, with("source = \"x\"\nchecksum = \"y\"\n")).unwrap();
    assert_ne!(of(&copy).unwrap(), ours);
    fs::write(&lock, with("source = \"x\"\n")).unwrap();
    assert!(of(&copy).is_err());
}

/// What a link leads to is not covered.
#[test]
fn s_p3_08_11_fingerprint_with_a_link() {
    #[cfg(unix)]
    use std::os::unix::fs::symlink;
    #[cfg(windows)]
    use std::os::windows::fs::symlink_file as symlink;
    let copy = copied("link");
    let source = copy.join("crates/authority/src");
    let link = symlink(source.join("lib.rs"), source.join("other.rs"));
    // Windows lets only some accounts make links.
    if cfg!(windows) && link.as_ref().is_err_and(|e| e.raw_os_error() == Some(1314)) {
        return eprintln!("not checked: this account may not make links");
    }
    link.unwrap();
    assert!(of(&copy).is_err());
}

/// What only other programs of this workspace use makes no difference.
#[test]
fn s_p3_08_11_fingerprint_leaves_out_other_programs() {
    let copy = copied("others");
    let ours = of(&copy).unwrap();
    let lock = copy.join("Cargo.lock");
    edit(&lock, &|text| {
        format!("{text}\n[[package]]\nname = \"unrelated\"\nversion = \"1.0.0\"\n")
    });
    assert_eq!(of(&copy), Ok(ours));
}

#[test]
fn s_p3_08_11_fingerprint_that_cannot_be_worked_out() {
    let copy = copied("unclear");
    let lock = copy.join("Cargo.lock");
    let good = fs::read_to_string(&lock).unwrap().replace("\r\n", "\n");
    fs::write(&lock, &good).unwrap();
    assert!(of(&copy).is_ok());
    let start = good.find("name = \"sha2\"").unwrap();
    let sha2 = &good[start..start + good[start..].find("\n\n").unwrap()];
    let line = |field: &str| sha2.lines().find(|l| l.starts_with(field)).unwrap();
    let without =
        |field: &str| good.replace(sha2, &sha2.replace(&format!("{}\n", line(field)), ""));
    for (case, text) in [
        // A dependency whose source is not known, for one that was put in its place.
        ("checksum", without("checksum")),
        ("source", without("source")),
        ("version", without("version")),
        (
            "not listed",
            good.replace("name = \"sha2\"", "name = \"sha3\""),
        ),
        // Not clear which one.
        (
            "two",
            format!(
                "{good}\n[[package]]\n{}\n",
                sha2.replace("0.10.9", "0.10.8")
            ),
        ),
        (
            "not ours",
            good.replace("name = \"eluslot-authority-runner\"", "name = \"x\""),
        ),
        ("empty", String::new()),
    ] {
        assert_ne!(text, good, "{case}");
        fs::write(&lock, text).unwrap();
        assert!(of(&copy).is_err(), "{case}");
    }
    fs::remove_file(&lock).unwrap();
    assert!(of(&copy).is_err());
    fs::write(&lock, &good).unwrap();
    assert!(of(&copy).is_ok());
    fs::remove_dir_all(copy.join("crates/authority")).unwrap();
    assert!(of(&copy).is_err());
}
