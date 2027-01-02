//! Whether the records agree, and where each operation stands. The files are made by the engine
//! itself; where a test needs content that the engine would not write, it says so. Recorded
//! answers and fakes only: nothing here connects anywhere or merges anything.
#[path = "../../authority/tests/support/mod.rs"]
mod support;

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
use eluslot_authority::app::evaluate::{evaluate, EvaluatePorts};
use eluslot_authority::app::execute::ExecutePorts;
use eluslot_authority::app::observe::observe;
use eluslot_authority::app::reconcile::{reconcile, ReconcilePorts};
use eluslot_authority::core::contracts::*;
use eluslot_authority::ports::*;
use eluslot_authority_runner::comparison::{
    agree, standings, Comparison, Mismatch, Operation, Standing,
};
use eluslot_authority_runner::record_files::{RecordFile, RecordFiles, RecordPaths};
use eluslot_authority_runner::request_log::RequestLog;
use eluslot_authority_runner::settlement::{Settlement, SettlementKind, HEADER};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use support::{qualified_merge_snapshot, qualified_publish_snapshot, HEAD};

const NOW: &str = "2026-12-15T12:00:00Z";
const MERGED: &str = "0000000000000000000000000000000000000001";
const PROOF: &str = "pull/9/review/12/commit/1111111111111111111111111111111111111111";

// --- The records of one program --------------------------------------------------------------

/// Six files in a folder of their own, made as for the first start, with one grant.
struct Site {
    folder: PathBuf,
}

/// What the platform says and how the executor answers, for one request.
struct Course {
    /// When it is evaluated, before it is sent, and afterwards.
    platform: Vec<PlatformStatus>,
    answer: MergeAnswer,
    /// Instead of the store that keeps the operation.
    store_fails: bool,
}

fn open_pull() -> PlatformStatus {
    qualified_merge_snapshot().platform.unwrap()
}

fn merged(post_merge: GateState) -> PlatformStatus {
    PlatformStatus {
        post_merge,
        remote: RemoteState::Applied {
            external_operation_id: "fake-merge-1".into(),
            result_ref: MERGED.into(),
            target: "develop".into(),
        },
        ..open_pull()
    }
}

fn pending() -> PlatformStatus {
    let mut status = open_pull();
    status.ci.state = GateState::Pending;
    status
}

impl Course {
    fn of(platform: Vec<PlatformStatus>) -> Self {
        Self {
            platform,
            answer: MergeAnswer::Merge,
            store_fails: false,
        }
    }
    fn passing() -> Self {
        Self::of(vec![open_pull(), open_pull(), merged(GateState::Passed)])
    }
    fn failing() -> Self {
        Self::of(vec![open_pull(), open_pull(), merged(GateState::Failed)])
    }
    fn unfinished() -> Self {
        Self::of(vec![open_pull(), open_pull(), merged(GateState::Pending)])
    }
    fn answered(answer: MergeAnswer) -> Self {
        Self {
            answer,
            ..Self::of(vec![open_pull()])
        }
    }
}

/// Keeps what it is asked to, or fails when something is to be reserved.
struct Store(FileIdempotencyStore, bool);

impl IdempotencyStorePort for Store {
    fn state(&self, key: &OperationKey) -> Result<Option<OperationRecord>, PortError> {
        self.0.state(key)
    }
    fn reserve(
        &mut self,
        key: &OperationKey,
        version: u64,
        at: &str,
    ) -> Result<Option<OperationRecord>, PortError> {
        match self.1 {
            true => Err(PortError::Unavailable("disk".into())),
            false => self.0.reserve(key, version, at),
        }
    }
    fn complete(
        &mut self,
        key: &OperationKey,
        version: u64,
        outcome: ExecutorOutcome,
        id: &str,
    ) -> Result<(), PortError> {
        self.0.complete(key, version, outcome, id)
    }
    fn release(&mut self, key: &OperationKey, version: u64) -> Result<(), PortError> {
        self.0.release(key, version)
    }
    fn in_flight(&self) -> Result<Vec<(String, OperationRecord)>, PortError> {
        self.0.in_flight()
    }
}

fn identity() -> MockIdentity {
    MockIdentity::default()
        .with_issuer("owner")
        .with_approval("owner", "approval-1")
}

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

fn revocation(version: u64) -> Revocation {
    Revocation {
        grant_id: "grant-1".into(),
        version,
        reason: "no longer needed".into(),
        revoked_at: NOW.into(),
        approval_ref: PROOF.into(),
    }
}

impl Site {
    fn new(name: &str) -> Self {
        let site = Self::empty(name);
        site.registry().register_verified(version(1)).unwrap();
        site
    }

    /// Without a grant.
    fn empty(name: &str) -> Self {
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join("authority_runner_comparison")
            .join(name);
        if folder.exists() {
            fs::remove_dir_all(&folder).unwrap();
        }
        fs::create_dir_all(&folder).unwrap();
        let site = Self { folder };
        let clock = FixedClock::new(NOW);
        RequestLog::create(site.path(RecordFile::Requests), &clock).unwrap();
        FileIdempotencyStore::create(site.path(RecordFile::Operations)).unwrap();
        FileAuditStore::open(site.path(RecordFile::Audit)).unwrap();
        FileRegistry::create(site.path(RecordFile::Grants)).unwrap();
        Revocations::create(site.path(RecordFile::Revocations)).unwrap();
        fs::write(site.path(RecordFile::Settlements), HEADER).unwrap();
        site
    }

    fn path(&self, file: RecordFile) -> PathBuf {
        self.folder.join(format!("{file:?}.jsonl"))
    }

    fn records(&self) -> RecordFiles {
        RecordFiles::new(RecordPaths {
            requests: self.path(RecordFile::Requests),
            operations: self.path(RecordFile::Operations),
            audit: self.path(RecordFile::Audit),
            grants: self.path(RecordFile::Grants),
            revocations: self.path(RecordFile::Revocations),
            settlements: self.path(RecordFile::Settlements),
        })
    }

    /// The Owner approved to revoke whatever is asked for with the right reference.
    fn registry(&self) -> FileRegistry {
        let approved = |reference: &str, _: Option<&Grant>| {
            Ok((reference == PROOF).then(|| {
                let text = |text: &str| FieldValue::Text(text.into());
                vec![
                    ("grant_id".to_owned(), text("grant-1")),
                    ("version".to_owned(), FieldValue::Integer(1)),
                    ("reason".to_owned(), text("no longer needed")),
                    ("revoked_at".to_owned(), text(NOW)),
                ]
            }))
        };
        let path = self.path(RecordFile::Revocations);
        let revocations = Revocations::open(path, Arc::new(approved)).unwrap();
        let grants = self.path(RecordFile::Grants);
        let repositories = ["example/repo".to_owned()];
        FileRegistry::open(grants, Arc::new(identity()), repositories, revocations).unwrap()
    }

    fn operations(&self) -> FileIdempotencyStore {
        FileIdempotencyStore::open(self.path(RecordFile::Operations)).unwrap()
    }

    /// What a program that is just started finds. Nothing is changed by looking.
    fn found(&self) -> Result<Vec<Operation>, Mismatch> {
        self.found_by(&self.records())
    }

    fn found_by(&self, records: &RecordFiles) -> Result<Vec<Operation>, Mismatch> {
        let before = self.content();
        let found = agree(records, &Anew(self));
        assert_eq!(self.content(), before);
        found
    }

    fn standing(&self, number: u64) -> Option<Standing> {
        let found = standings(&self.records(), &self.registry()).unwrap();
        let ours = found.iter().find(|o| o.operation_key == key(number));
        ours.map(|o| o.standing)
    }

    fn mismatch(&self) -> Comparison {
        self.found().unwrap_err().comparison
    }

    fn content(&self) -> BTreeMap<RecordFile, Option<Vec<u8>>> {
        let all = RecordFile::ALL.into_iter();
        all.map(|file| (file, fs::read(self.path(file)).ok()))
            .collect()
    }

    fn restore(&self, content: &BTreeMap<RecordFile, Option<Vec<u8>>>) {
        for (file, content) in content {
            fs::write(self.path(*file), content.as_ref().unwrap()).unwrap();
        }
    }

    fn with_ports<T>(
        &self,
        course: &Course,
        enabled: bool,
        act: impl FnOnce(ExecutePorts<'_>) -> T,
    ) -> (T, usize) {
        let sample = qualified_merge_snapshot();
        let policy = FakePolicy::new("", "");
        policy.set_answer(Ok(PolicyStatus {
            dispatch_enabled: enabled,
            ..sample.policy.unwrap()
        }));
        let platform = FakePlatformStatus::new(open_pull());
        platform.set_answers(course.platform.iter().cloned().map(Ok).collect());
        let mut merge = FakeMergeExecutor::new(HEAD);
        merge.set_answer(course.answer.clone());
        let done = act(ExecutePorts {
            evidence: EvaluatePorts {
                registry: &self.registry(),
                identity: &identity(),
                certification: &FakeCertification::new(sample.certification.unwrap()),
                clock: &FixedClock::new(NOW),
                policy: &policy,
                platform: &platform,
                audit: &mut FileAuditStore::open(self.path(RecordFile::Audit)).unwrap(),
            },
            idempotency: &mut Store(self.operations(), course.store_fails),
            merge: &mut merge,
            publish: None,
        });
        (done, merge.calls().len())
    }

    /// As the program will do it: nothing is sent unless the records agree. The number of
    /// calls of the executor.
    fn send(&self, number: u64, course: &Course) -> usize {
        if self.found().is_err() {
            return 0;
        }
        self.send_unchecked(number, course)
    }

    fn send_unchecked(&self, number: u64, course: &Course) -> usize {
        let clock = FixedClock::new(NOW);
        let log = RequestLog::open(self.path(RecordFile::Requests), &clock).unwrap();
        let send = |mut ports: ExecutePorts<'_>| {
            let _ = log.send(&mut ports, &pull(number));
        };
        self.with_ports(course, true, send).1
    }

    fn evaluate(&self, number: u64, course: &Course) -> Decision {
        let evaluate = |mut ports: ExecutePorts<'_>| evaluate(&mut ports.evidence, &pull(number));
        self.with_ports(course, true, evaluate).0
    }

    fn observe(&self, number: u64) {
        let observe = |mut ports: ExecutePorts<'_>| observe(&mut ports.evidence, &pull(number));
        let course = Course::of(vec![open_pull()]);
        self.with_ports(&course, false, observe).0.unwrap();
    }

    fn reconcile(&self, number: u64, now: PlatformStatus) {
        let act = |ports: ExecutePorts<'_>| {
            let mut ports = ReconcilePorts {
                evidence: ports.evidence,
                idempotency: ports.idempotency,
            };
            let _ = reconcile(&mut ports, &pull(number));
        };
        self.with_ports(&Course::of(vec![now]), true, act);
    }

    // --- What a test writes itself ---

    fn record(&self, number: u64, version: u64, decision: Decision) -> String {
        let mut audit = FileAuditStore::open(self.path(RecordFile::Audit)).unwrap();
        let (request, sample) = (pull(number), qualified_merge_snapshot());
        let policy = sample.policy.unwrap();
        let event = AuditEvent {
            decision_id: audit.next_decision_id().unwrap(),
            subject: request.subject.clone(),
            action: request.action.as_str().into(),
            resource: request.resource.clone(),
            target: request.target.clone(),
            decision,
            operation_key: OperationKey::for_request(&request),
            time: NOW.into(),
            grant_id: Some("grant-1".into()),
            grant_version: Some(version),
            head_sha: request.head_sha.clone(),
            policy_digest: policy.policy_digest,
            loop_fingerprint: policy.loop_fingerprint,
            external_operation_id: None,
        };
        audit.append(&event).unwrap();
        event.decision_id
    }

    fn allow(&self, number: u64) -> String {
        self.record(number, 1, allowed())
    }

    fn reserve(&self, number: u64) {
        let key = OperationKey::for_request(&pull(number));
        let before = self.operations().reserve(&key, 1, NOW).unwrap();
        assert_eq!(before, None);
    }

    /// As when it is sent: judged once more in between. It was let through once before.
    fn store_and_reserve(&self, number: u64) {
        self.store(number);
        self.allow(number);
        self.reserve(number);
    }

    fn complete(&self, number: u64, outcome: ExecutorOutcome, id: &str) {
        let key = OperationKey::for_request(&pull(number));
        self.operations().complete(&key, 1, outcome, id).unwrap();
    }

    fn store(&self, number: u64) {
        let (path, request) = (self.path(RecordFile::Requests), pull(number));
        let after = fs::read(&path).unwrap().len();
        let line = format!(
            "{{\"after\":{after},\"stored_at\":\"{NOW}\",\"subject\":\"agent-x\",\
             \"repository\":\"example/repo\",\"target\":\"develop\",\"pr_number\":{number},\
             \"head_sha\":\"{}\"}}\n",
            request.head_sha.unwrap(),
        );
        self.add(RecordFile::Requests, &line);
    }

    fn settle(&self, settlement: &Settlement) {
        let after = fs::read(self.path(RecordFile::Settlements)).unwrap().len();
        self.add(RecordFile::Settlements, &settlement.to_line(after).unwrap());
    }

    fn add(&self, file: RecordFile, line: &str) {
        let text = fs::read_to_string(self.path(file)).unwrap() + line;
        fs::write(self.path(file), text).unwrap();
    }

    fn lines(&self, file: RecordFile) -> usize {
        let text = fs::read_to_string(self.path(file)).unwrap();
        text.lines().count() - usize::from(file != RecordFile::Audit)
    }

    /// Leaves out so many lines at the end.
    fn shorten(&self, file: RecordFile, by: usize) {
        let text = fs::read_to_string(self.path(file)).unwrap();
        let lines: Vec<&str> = text.split_inclusive('\n').collect();
        fs::write(self.path(file), lines[..lines.len() - by].concat()).unwrap();
    }
}

/// The registry of the site, opened anew for each question: some tests break its files.
struct Anew<'a>(&'a Site);

impl RegistryPort for Anew<'_> {
    fn grant(&self, request: &AuthorityRequest) -> Result<Option<Grant>, PortError> {
        self.0.registry().grant(request)
    }
    fn register_verified(&mut self, _: Grant) -> Result<(), PortError> {
        panic!("only reads")
    }
    fn revoke(&mut self, _: &str) -> Result<(), PortError> {
        panic!("only reads")
    }
}

fn why(reason: &str, refs: &[&str]) -> Rationale {
    Rationale {
        reason: reason.into(),
        evidence_refs: refs.iter().map(|r| (*r).to_owned()).collect(),
    }
}

fn allowed() -> Decision {
    Decision::Allowed(why("all mandatory evidence passed", &["grant"]))
}

fn passed() -> Decision {
    let refs = ["remote:applied", "post_merge:passed"];
    Decision::Allowed(why("COMPLETE_AND_TRIGGER: merged and checked", &refs))
}

fn failed() -> Decision {
    let reason = "BLOCK_DOWNSTREAM_AND_ESCALATE: the check after the merge failed";
    Decision::Blocked(why(reason, &["remote:applied", "post_merge:failed"]))
}

fn settlement(number: u64, kind: SettlementKind) -> Settlement {
    Settlement {
        operation_key: key(number),
        grant_id: "grant-1".into(),
        version: 1,
        kind,
        conclusion: "looked at on the platform".into(),
        settled_at: NOW.into(),
        approval_ref: PROOF.into(),
    }
}

const KINDS: [SettlementKind; 4] = [
    SettlementKind::NotSent,
    SettlementKind::NotMerged,
    SettlementKind::Merged,
    SettlementKind::FailedCheck,
];

// --- What the engine writes agrees -----------------------------------------------------------

#[test]
fn s_p3_04_15_every_course_of_a_request_agrees() {
    let rejudged = |second: PlatformStatus| Course::of(vec![open_pull(), second]);
    let mut stale = merged(GateState::Pending);
    stale.remote = RemoteState::Unknown;
    let courses = [
        ("passed", Course::passing(), 1, Standing::Passed),
        ("failed", Course::failing(), 1, Standing::Failed),
        ("unfinished", Course::unfinished(), 1, Standing::InFlight),
        (
            "no_answer",
            Course::answered(MergeAnswer::UnavailableNotMerged),
            1,
            Standing::InFlight,
        ),
        (
            "rejected",
            Course::answered(MergeAnswer::Reject),
            1,
            Standing::NotSent,
        ),
        // Judged again before it is sent: pending, blocked, denied, and unclear remote state.
        ("wait", rejudged(pending()), 0, Standing::NotSent),
        (
            "blocked",
            rejudged(PlatformStatus {
                head_sha: None,
                ..open_pull()
            }),
            0,
            Standing::NotSent,
        ),
        (
            "denied",
            rejudged(PlatformStatus {
                diff_paths: Some(vec!["README.md".into()]),
                ..open_pull()
            }),
            0,
            Standing::NotSent,
        ),
        ("remote", rejudged(stale), 0, Standing::NotSent),
        (
            "never_allowed",
            Course::of(vec![pending()]),
            0,
            Standing::NotAllowed,
        ),
        (
            "not_reserved",
            Course {
                store_fails: true,
                ..Course::answered(MergeAnswer::Merge)
            },
            0,
            Standing::NotSent,
        ),
    ];
    for (name, course, calls, expected) in courses {
        let site = Site::new(&format!("course_{name}"));
        let running = site.records();
        assert_eq!(site.found_by(&running), Ok(Vec::new()), "{name}");
        assert_eq!(site.send(7, &course), calls, "{name}");
        let operation = Operation {
            operation_key: key(7),
            standing: expected,
            settled: None,
        };
        assert_eq!(site.found(), Ok(vec![operation.clone()]), "{name}");
        assert_eq!(site.found_by(&running), Ok(vec![operation]), "{name}");
        // Another one goes on as usual.
        assert_eq!(site.send(8, &Course::passing()), 1, "{name}");
        assert_eq!(site.found_by(&running).unwrap().len(), 2, "{name}");
        assert_eq!(site.standing(8), Some(Standing::Passed), "{name}");
    }
}

#[test]
fn s_p3_04_15_sent_again_after_a_refusal() {
    let site = Site::new("again");
    for _ in 0..2 {
        assert_eq!(site.send(7, &Course::answered(MergeAnswer::Reject)), 1);
        assert_eq!(site.standing(7), Some(Standing::NotSent));
    }
    assert_eq!(site.send(7, &Course::passing()), 1);
    assert_eq!(site.standing(7), Some(Standing::Passed));
    // Asked for once more, nothing is sent and nothing changes.
    assert_eq!(site.send(7, &Course::passing()), 0);
    assert_eq!(site.standing(7), Some(Standing::Passed));
}

#[test]
fn s_p3_04_15_reconciled_operations_agree() {
    for (name, now, expected) in [
        ("passed", merged(GateState::Passed), Standing::Passed),
        ("failed", merged(GateState::Failed), Standing::Failed),
        ("open", merged(GateState::Pending), Standing::InFlight),
        (
            "refused",
            PlatformStatus {
                protection: GateEvidence {
                    state: GateState::Failed,
                    head_sha: Some(HEAD.into()),
                },
                ..open_pull()
            },
            Standing::InFlight,
        ),
    ] {
        let site = Site::new(&format!("reconciled_{name}"));
        assert_eq!(site.send(7, &Course::unfinished()), 1);
        // Evaluated again in the meantime, whatever comes of it.
        site.evaluate(7, &Course::of(vec![open_pull()]));
        site.evaluate(7, &Course::of(vec![pending()]));
        assert_eq!(site.standing(7), Some(Standing::InFlight), "{name}");
        site.reconcile(7, now);
        assert!(site.found().is_ok(), "{name}: {:?}", site.found());
        assert_eq!(site.standing(7), Some(expected), "{name}");
    }
}

/// A failure is recorded as one even if the grant is gone by then.
#[test]
fn s_p3_04_15_failure_after_the_grant_was_revoked_agrees() {
    let site = Site::new("failure_revoked");
    assert_eq!(site.send(7, &Course::unfinished()), 1);
    site.registry().revoke_approved(&revocation(1)).unwrap();
    site.registry().register_verified(version(2)).unwrap();
    site.reconcile(7, merged(GateState::Failed));
    assert!(site.found().is_ok(), "{:?}", site.found());
    assert_eq!(site.standing(7), Some(Standing::Failed));
}

/// Interrupted after each of the lines that one merge writes, in the order in which it does.
#[test]
fn s_p3_04_15_interrupted_at_any_point() {
    use RecordFile::{Audit, Operations, Requests};
    let order = [Audit, Requests, Audit, Operations, Audit, Operations];
    for (name, course, last) in [
        (
            "passed",
            Course::passing(),
            [Standing::InFlight, Standing::Passed],
        ),
        (
            "failed",
            Course::failing(),
            [Standing::Failed, Standing::Failed],
        ),
    ] {
        let site = Site::new(&format!("interrupted_{name}"));
        site.send(7, &course);
        let whole = site.content();
        for done in (0..=order.len()).rev() {
            site.restore(&whole);
            for file in [Audit, Requests, Operations] {
                let missing = order[done..].iter().filter(|f| **f == file).count();
                site.shorten(file, missing);
            }
            let found = site.found();
            match done {
                0 => assert_eq!(found, Ok(Vec::new())),
                // Whether it was sent is not on record: it takes the Owner.
                1..=3 => {
                    let found = found.unwrap_err();
                    assert_eq!(found.comparison, Comparison::AuditAndOperations);
                    assert_eq!(found.operation_key, Some(key(7)));
                    assert_eq!(site.standing(7), Some(Standing::Unresolved));
                    // Nothing else is sent either, until it is settled.
                    assert_eq!(site.send(8, &Course::passing()), 0);
                    site.settle(&settlement(7, SettlementKind::NotSent));
                    let found = site.found().unwrap();
                    assert_eq!(found[0].settled, Some(SettlementKind::NotSent));
                    assert_eq!(site.send(8, &Course::passing()), 1);
                }
                4 => assert_eq!(found.unwrap()[0].standing, Standing::InFlight),
                _ => assert_eq!(found.unwrap()[0].standing, last[done - 5], "{name}"),
            }
        }
    }
}

// --- What does not agree ---------------------------------------------------------------------

/// Each comparison once, at the start and while running; nothing is sent, nothing changed.
#[test]
fn s_p3_04_15_each_comparison_fails_by_name() {
    type Break = fn(&Site);
    let damage: [(&str, Break, Comparison); 20] = [
        (
            "reserved_without_allowed",
            |site| {
                site.store(9);
                site.reserve(9);
                site.record(9, 1, Decision::Wait(why("checks pending: ci", &[])));
            },
            Comparison::OperationsAndAudit,
        ),
        (
            "reserved_for_another_version",
            |site| {
                site.registry().register_verified(version(2)).unwrap();
                site.record(9, 2, allowed());
                site.store(9);
                site.reserve(9);
            },
            Comparison::OperationsAndAudit,
        ),
        (
            "result_of_another_event",
            |site| {
                let allowed = site.allow(9);
                site.store_and_reserve(9);
                site.record(9, 1, passed());
                site.complete(9, ExecutorOutcome::CompleteAndTrigger, &allowed);
            },
            Comparison::OperationsAndAudit,
        ),
        (
            "result_of_an_unknown_event",
            |site| {
                site.allow(9);
                site.store_and_reserve(9);
                site.record(9, 1, passed());
                site.complete(9, ExecutorOutcome::CompleteAndTrigger, "decision-x");
            },
            Comparison::OperationsAndAudit,
        ),
        (
            "result_of_another_operation",
            |site| {
                site.allow(9);
                site.store_and_reserve(9);
                site.record(9, 1, passed());
                site.allow(10);
                site.store_and_reserve(10);
                let other = site.record(10, 1, passed());
                site.complete(9, ExecutorOutcome::CompleteAndTrigger, &other);
            },
            Comparison::OperationsAndAudit,
        ),
        (
            "result_of_another_grant_version",
            |site| {
                site.allow(9);
                site.store_and_reserve(9);
                site.registry().register_verified(version(2)).unwrap();
                let id = site.record(9, 2, passed());
                site.complete(9, ExecutorOutcome::CompleteAndTrigger, &id);
            },
            Comparison::OperationsAndAudit,
        ),
        (
            "passed_but_recorded_as_failed",
            |site| {
                site.allow(9);
                site.store_and_reserve(9);
                let id = site.record(9, 1, failed());
                site.complete(9, ExecutorOutcome::CompleteAndTrigger, &id);
            },
            Comparison::OperationsAndAudit,
        ),
        (
            "failed_but_recorded_as_passed",
            |site| {
                site.allow(9);
                site.store_and_reserve(9);
                let id = site.record(9, 1, passed());
                site.complete(9, ExecutorOutcome::BlockDownstreamAndEscalate, &id);
            },
            Comparison::OperationsAndAudit,
        ),
        (
            "let_through_and_nothing_else",
            |site| {
                site.allow(9);
            },
            Comparison::AuditAndOperations,
        ),
        (
            "let_through_again_and_nothing_else",
            |site| {
                site.allow(9);
                site.record(9, 1, Decision::Wait(why("checks pending: ci", &[])));
                site.allow(9);
            },
            Comparison::AuditAndOperations,
        ),
        (
            "result_without_record",
            |site| {
                site.allow(9);
                let refs = ["remote:unknown"];
                let reason = "no answer from the executor; needs reconciling";
                site.record(9, 1, Decision::Reconcile(why(reason, &refs)));
            },
            Comparison::AuditAndOperations,
        ),
        (
            "unclear_event",
            |site| {
                site.allow(9);
                site.record(9, 1, Decision::Blocked(why("something else", &[])));
            },
            Comparison::AuditAndOperations,
        ),
        (
            "request_missing",
            |site| {
                site.allow(9);
                site.reserve(9);
            },
            Comparison::OperationsAndRequests,
        ),
        (
            "request_never_let_through",
            |site| site.store(9),
            Comparison::RequestsAndAudit,
        ),
        (
            "grant_version_not_registered",
            |site| {
                site.record(9, 2, Decision::Wait(why("checks pending: ci", &[])));
            },
            Comparison::GrantsAndAudit,
        ),
        (
            "revoked_only_in_the_audit",
            |site| {
                site.record(9, 1, Decision::Denied(why("grant is revoked", &[])));
            },
            Comparison::GrantsAndRevocations,
        ),
        (
            "settled_without_an_operation",
            |site| site.settle(&settlement(9, SettlementKind::NotSent)),
            Comparison::Settlements,
        ),
        (
            "settled_twice",
            |site| {
                site.allow(9);
                site.settle(&settlement(9, SettlementKind::NotSent));
                site.settle(&settlement(9, SettlementKind::NotSent));
            },
            Comparison::Settlements,
        ),
        (
            "settled_for_another_version",
            |site| {
                site.registry().register_verified(version(2)).unwrap();
                site.allow(9);
                site.settle(&Settlement {
                    version: 2,
                    ..settlement(9, SettlementKind::NotSent)
                });
            },
            Comparison::Settlements,
        ),
        (
            "settled_for_another_grant",
            |site| {
                site.allow(9);
                site.settle(&Settlement {
                    grant_id: "grant-2".into(),
                    ..settlement(9, SettlementKind::NotSent)
                });
            },
            Comparison::Settlements,
        ),
    ];
    for (name, damage, expected) in damage {
        let site = Site::new(&format!("broken_{name}"));
        assert_eq!(site.send(7, &Course::passing()), 1, "{name}");
        let running = site.records();
        assert!(site.found_by(&running).is_ok(), "{name}");
        damage(&site);
        for found in [site.found_by(&running), site.found()] {
            let found = found.expect_err(name);
            assert_eq!(found.comparison, expected, "{name}: {found}");
            assert!(found.to_string().contains(&format!("{expected:?}")));
        }
        let before = site.content();
        assert_eq!(site.send(8, &Course::passing()), 0, "{name}");
        assert_eq!(site.content(), before, "{name}");
    }
}

/// The registry that the engine asks has to give what the files give.
#[test]
fn s_p3_04_15_registry_that_says_something_else() {
    struct Says(Result<Option<Grant>, PortError>);
    impl RegistryPort for Says {
        fn grant(&self, _: &AuthorityRequest) -> Result<Option<Grant>, PortError> {
            self.0.clone()
        }
        fn register_verified(&mut self, _: Grant) -> Result<(), PortError> {
            panic!("only reads")
        }
        fn revoke(&mut self, _: &str) -> Result<(), PortError> {
            panic!("only reads")
        }
    }
    let revoked = |version_of: u64| Grant {
        status: GrantStatus::Revoked,
        ..version(version_of)
    };
    let site = Site::new("registry");
    let found = |says| agree(&site.records(), &Says(says)).map_err(|m| m.comparison);
    let failed = || Err(Comparison::GrantsAndRevocations);
    assert_eq!(found(Ok(Some(version(1)))), Ok(Vec::new()));
    // Nobody is let through by these.
    assert_eq!(found(Ok(None)), Ok(Vec::new()));
    assert_eq!(found(Ok(Some(version(2)))), failed());
    assert_eq!(found(Err(PortError::Unavailable("x".into()))), failed());

    site.registry().revoke_approved(&revocation(1)).unwrap();
    assert_eq!(found(Ok(Some(version(1)))), failed());
    assert_eq!(found(Ok(Some(revoked(1)))), Ok(Vec::new()));
    site.registry().register_verified(version(2)).unwrap();
    assert_eq!(found(Ok(Some(version(2)))), Ok(Vec::new()));
    assert_eq!(found(Ok(Some(version(1)))), failed());
    assert_eq!(found(Ok(Some(revoked(1)))), failed());
}

#[test]
fn s_p3_04_15_missing_or_unreadable_file() {
    let site = Site::new("unreadable");
    site.send(7, &Course::passing());
    site.send(8, &Course::failing());
    site.registry().revoke_approved(&revocation(1)).unwrap();
    site.settle(&settlement(8, SettlementKind::FailedCheck));
    let whole = site.content();
    assert!(site.found().is_ok(), "{:?}", site.found());
    for file in RecordFile::ALL {
        let text = String::from_utf8(whole[&file].clone().unwrap()).unwrap();
        let (first, rest) = text.split_once('\n').unwrap();
        let mut broken = vec![
            format!("{text}x"),
            format!("{text}\n"),
            format!("{text}{{}}\n"),
            text[..text.len() - 1].to_owned(),
            text[..text.len() - 2].to_owned(),
            text.replacen("{\"", "{ \"", 1),
            format!("{text}{}\n", text.lines().last().unwrap()),
        ];
        if file != RecordFile::Audit {
            broken.extend([String::new(), rest.to_owned(), format!("{first}x\n{rest}")]);
        }
        for content in broken {
            fs::write(site.path(file), &content).unwrap();
            // The form alone does not refuse the last line once more in these two.
            let comparison = site.mismatch();
            let is_twice = match file {
                RecordFile::Settlements => comparison == Comparison::Settlements,
                RecordFile::Requests => comparison == Comparison::RequestsAndAudit,
                _ => false,
            };
            let is_named = is_twice || comparison == Comparison::Readable(file);
            assert!(is_named, "{file:?} {comparison:?}: {content}");
        }
        fs::write(site.path(file), [0xff, b'\n']).unwrap();
        assert_eq!(site.mismatch(), Comparison::Readable(file));
        fs::remove_file(site.path(file)).unwrap();
        assert_eq!(site.mismatch(), Comparison::Readable(file));
        assert!(!site.path(file).exists(), "{file:?}");
        site.restore(&whole);
    }
    assert!(site.found().is_ok());
}

/// While running, whatever was read has to stay, even if the rest would agree.
#[test]
fn s_p3_04_15_file_that_does_not_go_on() {
    let site = Site::new("continuity");
    site.send(7, &Course::passing());
    site.send(8, &Course::failing());
    site.registry().revoke_approved(&revocation(1)).unwrap();
    site.settle(&settlement(8, SettlementKind::FailedCheck));
    let whole = site.content();
    for file in RecordFile::ALL {
        let running = site.records();
        assert!(site.found_by(&running).is_ok());
        let all = site.lines(file);
        for by in 1..=all {
            site.shorten(file, by);
            for _ in 0..2 {
                let found = site.found_by(&running).unwrap_err();
                assert_eq!(found.comparison, Comparison::Continuity(file), "{by}");
            }
            site.restore(&whole);
        }
        // As long as before, but not the same.
        let text = String::from_utf8(whole[&file].clone().unwrap()).unwrap();
        fs::write(site.path(file), text.replacen('a', "b", 1)).unwrap();
        let found = site.found_by(&running).unwrap_err();
        assert_eq!(found.comparison, Comparison::Continuity(file));
        site.restore(&whole);
        assert!(site.found_by(&running).is_ok());
    }
}

/// At a start, each file has to hold what the others name.
#[test]
fn s_p3_04_15_older_file_at_the_start() {
    use RecordFile::*;
    type Build = fn(&Site);
    let in_flight: Build = |site| {
        site.send(7, &Course::passing());
        site.registry().register_verified(version(2)).unwrap();
        for number in [8, 9] {
            site.send(number, &Course::unfinished());
        }
    };
    let completed: Build = |site| {
        for number in [7, 8] {
            site.send(number, &Course::passing());
        }
        site.send(9, &Course::failing());
    };
    let rejected: Build = |site| {
        site.send(7, &Course::answered(MergeAnswer::Reject));
        site.send(7, &Course::answered(MergeAnswer::Reject));
    };
    let revoked: Build = |site| {
        let mut registry = site.registry();
        registry.revoke(&version(1).grant_id).unwrap_err();
        registry.revoke_approved(&revocation(1)).unwrap();
        site.evaluate(7, &Course::of(vec![open_pull()]));
    };
    let refused: Build = |site| {
        let mut registry = site.registry();
        registry.register_verified(version(2)).unwrap();
        let other = Revocation {
            approval_ref: "pull/1".into(),
            ..revocation(2)
        };
        registry.revoke_approved(&other).unwrap_err();
    };
    let settled: Build = |site| {
        for number in [7, 8] {
            site.allow(number);
            site.settle(&settlement(number, SettlementKind::NotSent));
        }
    };
    let not_reserved: Build = |site| {
        let course = Course {
            store_fails: true,
            ..Course::passing()
        };
        site.send(7, &course);
    };
    let cases: [(&str, Build, &[&[RecordFile]]); 7] = [
        (
            "in_flight",
            in_flight,
            &[
                &[Requests],
                &[Operations],
                &[Grants],
                &[Requests, Operations],
                &[Requests, Grants],
                &[Operations, Grants],
            ],
        ),
        (
            "completed",
            completed,
            &[&[Audit], &[Requests], &[Requests, Audit], &[Audit, Grants]],
        ),
        ("rejected", rejected, &[&[Requests], &[Audit]]),
        (
            "revoked",
            revoked,
            &[&[Revocations], &[Grants], &[Revocations, Grants]],
        ),
        ("refused", refused, &[&[Grants]]),
        ("settled", settled, &[&[Settlements], &[Audit]]),
        ("not_reserved", not_reserved, &[&[Requests], &[Audit]]),
    ];
    for (name, build, shortened) in cases {
        let site = Site::new(&format!("older_{name}"));
        build(&site);
        let whole = site.content();
        let found = standings(&site.records(), &site.registry());
        assert!(found.is_ok(), "{name}: {found:?}");
        for files in shortened {
            // Every number of lines of each of them.
            let counts: Vec<usize> = files.iter().map(|file| site.lines(*file)).collect();
            assert!(counts.iter().all(|lines| *lines > 0), "{name} {files:?}");
            for first in 1..=counts[0] {
                for second in 1..=*counts.get(1).unwrap_or(&1) {
                    for (file, by) in files.iter().zip([first, second]) {
                        site.shorten(*file, by);
                    }
                    let found = site.found();
                    assert!(found.is_err(), "{name} {files:?} {first} {second}");
                    site.restore(&whole);
                }
            }
        }
    }
    // Of a refused merge, also the lines that reserved and released it.
    let site = Site::new("older_released");
    rejected(&site);
    let whole = site.content();
    for by in [2, 4] {
        site.shorten(Operations, by);
        assert!(site.found().is_err(), "{by}");
        site.restore(&whole);
    }
}

// --- The table: operation record and audit ---------------------------------------------------

/// Every cell, without a settlement and with each kind of one.
#[test]
fn s_p3_04_15_every_cell_of_the_table() {
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Record {
        None,
        InFlight,
        Failed,
        Passed,
    }
    let records = [
        Record::None,
        Record::InFlight,
        Record::Failed,
        Record::Passed,
    ];
    let mut stopped = 0;
    for (r, record) in records.into_iter().enumerate() {
        for (is_allowed, has_failed) in [(false, false), (false, true), (true, false), (true, true)]
        {
            // `None` where the records contradict each other.
            let expected = match (record, is_allowed, has_failed) {
                (Record::None, false, false) => Some(Standing::NotAllowed),
                (Record::None, true, false) => Some(Standing::Unresolved),
                (Record::InFlight, true, false) => Some(Standing::InFlight),
                (Record::InFlight | Record::Failed, true, true) => Some(Standing::Failed),
                (Record::Passed, true, false) => Some(Standing::Passed),
                _ => None,
            };
            let name = format!("cell_{r}_{is_allowed}_{has_failed}");
            let site = Site::new(&name);
            if is_allowed {
                site.allow(7);
            } else {
                site.record(7, 1, Decision::Wait(why("checks pending: ci", &[])));
            }
            if record != Record::None {
                site.store(7);
                if is_allowed {
                    site.allow(7);
                }
                site.reserve(7);
            }
            let mut id = "decision-x".to_owned();
            if has_failed {
                id = site.record(7, 1, failed());
            }
            match record {
                Record::Failed => {
                    site.complete(7, ExecutorOutcome::BlockDownstreamAndEscalate, &id);
                }
                Record::Passed => {
                    let id = site.record(7, 1, passed());
                    site.complete(7, ExecutorOutcome::CompleteAndTrigger, &id);
                }
                _ => {}
            }
            let found = site.found();
            match expected {
                None => assert!(found.is_err(), "{name}"),
                Some(Standing::Unresolved) => {
                    let why = found.unwrap_err();
                    assert_eq!(why.comparison, Comparison::AuditAndOperations);
                    assert_eq!(site.standing(7), expected);
                }
                Some(standing) => assert_eq!(found.unwrap()[0].standing, standing, "{name}"),
            }
            // What is settled is not made right by that, unless the kind is of this cell.
            let whole = site.content();
            let mut fitting = Vec::new();
            for kind in KINDS {
                site.settle(&settlement(7, kind));
                match site.found() {
                    Ok(found) => {
                        assert_eq!(found[0].settled, Some(kind), "{name}");
                        assert_eq!(Some(found[0].standing), expected, "{name}");
                        fitting.push(kind);
                    }
                    Err(why) if expected.is_some() => {
                        assert_eq!(why.comparison, Comparison::Settlements, "{name}");
                    }
                    Err(_) => {}
                }
                site.restore(&whole);
            }
            let named = expected.map_or(&[][..], Standing::settlements);
            assert_eq!(fitting, named, "{name}");
            stopped += usize::from(!named.is_empty());
        }
    }
    assert_eq!(stopped, 4);
}

/// Each kind is for one standing only, and each standing that stops has one; only for one in
/// flight does the Owner say which of two it is.
#[test]
fn s_p3_04_15_kinds_exclude_each_other() {
    let of = Standing::settlements;
    assert_eq!(of(Standing::Unresolved), [SettlementKind::NotSent]);
    assert_eq!(of(Standing::NotSent), [SettlementKind::NotSent]);
    let two = [SettlementKind::NotMerged, SettlementKind::Merged];
    assert_eq!(of(Standing::InFlight), two);
    assert_eq!(of(Standing::Failed), [SettlementKind::FailedCheck]);
    assert!(of(Standing::Passed).is_empty() && of(Standing::NotAllowed).is_empty());
}

/// What else the audit says after it was let through does not change the kind.
#[test]
fn s_p3_04_15_other_events_do_not_change_the_kind() {
    let others = [
        Decision::Denied(why("grant has expired", &[])),
        Decision::Wait(why("checks pending: ci", &[])),
        Decision::Blocked(why("ci did not pass", &[])),
        Decision::Reconcile(why("all mandatory evidence passed", &["grant"])),
    ];
    for (i, other) in others.iter().enumerate() {
        let site = Site::new(&format!("other_{i}"));
        site.allow(7);
        site.record(7, 1, other.clone());
        site.settle(&settlement(7, SettlementKind::NotSent));
        assert_eq!(site.found().unwrap()[0].standing, Standing::NotSent);
        for (number, fails) in [(8, false), (9, true)] {
            site.allow(number);
            site.store_and_reserve(number);
            if fails {
                site.record(number, 1, failed());
            }
            site.record(number, 1, other.clone());
        }
        site.settle(&settlement(8, SettlementKind::Merged));
        site.settle(&settlement(9, SettlementKind::FailedCheck));
        let found = site.found().unwrap();
        assert_eq!(found[1].standing, Standing::InFlight);
        assert_eq!(found[2].standing, Standing::Failed);
        // Let through once more by another version, which does not undo what is settled.
        site.registry().register_verified(version(2)).unwrap();
        for number in [7, 8, 9] {
            site.record(number, 2, allowed());
        }
        assert!(site.found().is_ok(), "{:?}", site.found());
    }
}

// --- What an event says ----------------------------------------------------------------------

#[test]
fn s_p3_04_15_what_says_that_it_was_not_sent() {
    let evaluated = |reason: &str| Decision::Blocked(why(reason, &[]));
    let reconcile = |reason: &str| Decision::Reconcile(why(reason, &["remote:unknown"]));
    let not_sent = |id: &str, cause: &str| {
        let refs = ["dispatch:not_sent", cause, &format!("decision:{id}")];
        let reason = "NOT_SENT: allowed, but this call did not hand it to the executor";
        Decision::Blocked(why(reason, &refs))
    };
    let no_time = |reason: &str| Decision::Blocked(why(reason, &["missing:policy"]));
    let site = Site::new("says");
    let whole = site.content();
    let after = |event: &dyn Fn(&str) -> Decision| {
        site.restore(&whole);
        let id = site.allow(7);
        site.record(7, 1, event(&id));
        site.found().map(|found| found[0].standing)
    };
    for event in [
        evaluated("ci did not pass"),
        evaluated("ci evidence is missing; review is not bound to the requested head"),
        evaluated("certificate is not valid"),
        evaluated("certified loop fingerprint does not match"),
        evaluated("certified policy digest does not match"),
        evaluated("grant policy digest differs from the running policy"),
        evaluated("grant loop fingerprint differs from the running policy"),
        evaluated("no required evidence is defined for the action"),
        evaluated("operation fields are missing"),
        Decision::Denied(why("dispatch is disabled", &[])),
        Decision::Wait(why("checks pending: ci; checks pending: review", &[])),
        reconcile("all mandatory evidence passed"),
    ] {
        let found = after(&|_| event.clone());
        assert_eq!(found, Ok(Standing::NotSent), "{event:?}");
    }
    assert_eq!(
        after(&|id| not_sent(id, "store:failed")),
        Ok(Standing::NotSent)
    );
    for event in [
        // Of another event, without one, or not as a refusal.
        not_sent("decision-x", "store:failed"),
        evaluated("NOT_SENT: allowed, but this call did not hand it to the executor"),
        Decision::Wait(why("NOT_SENT: allowed", &["dispatch:not_sent"])),
        Decision::Blocked(why(
            "NOT_SENT: allowed",
            &["dispatch:sent", "x", "decision:x"],
        )),
        // These are from after it was sent, also where the time or the policy was missing.
        reconcile("no answer from the executor; needs reconciling"),
        reconcile("the result is not certain; needs reconciling"),
        no_time("no answer from the executor; needs reconciling"),
        no_time("the result is not certain; needs reconciling"),
        evaluated("the platform rejects the operation"),
        // Not as the engine says it.
        reconcile("something else"),
        evaluated("ci did not pass; something else"),
        evaluated("did not pass"),
        evaluated("the executor refused the publish"),
        Decision::Reconcile(why("COMPLETE_AND_TRIGGER: merged and checked", &[])),
        Decision::Wait(why("BLOCK_DOWNSTREAM_AND_ESCALATE: failed", &[])),
        // Without a line that it was reserved, or a stored request.
        evaluated("the executor refused the merge"),
    ] {
        // Not even to be settled, other than one of which nothing more is known.
        after(&|_| event.clone()).expect_err("it agrees");
        let found = standings(&site.records(), &site.registry()).map_err(|m| m.comparison);
        assert_eq!(found, Err(Comparison::AuditAndOperations), "{event:?}");
    }
    for cause in ["record:in_flight", "record:completed"] {
        let found = after(&|id| not_sent(id, cause)).map_err(|m| m.comparison);
        assert_eq!(found, Err(Comparison::AuditAndOperations), "{cause}");
    }
    let found = after(&|id| not_sent(id, "reserve:failed")).map_err(|m| m.comparison);
    assert_eq!(found, Err(Comparison::RequestsAndAudit));
    // Another call is known to have completed it, so the record of that is missing.
    site.restore(&whole);
    let id = site.allow(7);
    site.store_and_reserve(7);
    site.record(7, 1, not_sent(&id, "record:in_flight"));
    assert_eq!(site.found().unwrap()[0].standing, Standing::InFlight);
    site.record(7, 1, not_sent(&id, "record:completed"));
    assert_eq!(site.mismatch(), Comparison::AuditAndOperations);
}

/// What counts is the order, and which event is meant.
#[test]
fn s_p3_04_15_events_in_their_order() {
    let not_sent = |id: &str, dispatch: &str| {
        let refs = [dispatch, "store:failed", &format!("decision:{id}")];
        Decision::Blocked(why("NOT_SENT: allowed", &refs))
    };
    let site = Site::new("order");
    let first = site.allow(7);
    let second = site.allow(7);
    site.record(7, 1, not_sent(&first, "dispatch:not_sent"));
    assert_eq!(site.standing(7), Some(Standing::Unresolved));
    let whole = site.content();
    site.record(7, 1, not_sent(&second, "dispatch:sent"));
    let found = standings(&site.records(), &site.registry()).unwrap_err();
    assert_eq!(found.comparison, Comparison::AuditAndOperations);
    site.restore(&whole);
    site.record(7, 1, not_sent(&second, "dispatch:not_sent"));
    assert_eq!(site.standing(7), Some(Standing::NotSent));

    // A result from before it was ever let through.
    for result in [passed(), failed()] {
        let site = Site::new("order_result");
        site.record(7, 1, result);
        site.allow(7);
        site.store_and_reserve(7);
        assert_eq!(site.mismatch(), Comparison::AuditAndOperations);
    }
}

/// The same operation, but let through for someone else, or sent with another version.
#[test]
fn s_p3_04_15_same_operation_by_another() {
    let site = Site::new("by_another");
    site.allow(7);
    site.store_and_reserve(7);
    site.registry().register_verified(version(2)).unwrap();
    site.record(7, 2, allowed());
    let whole = site.content();
    for (version, agrees) in [(1, true), (2, false)] {
        site.settle(&Settlement {
            version,
            ..settlement(7, SettlementKind::Merged)
        });
        let found = site.found().map(|_| ()).map_err(|m| m.comparison);
        let expected = agrees.then_some(()).ok_or(Comparison::Settlements);
        assert_eq!(found, expected, "{version}");
        site.restore(&whole);
    }
    let path = site.path(RecordFile::Requests);
    let text = fs::read_to_string(&path).unwrap();
    fs::write(&path, text.replace("agent-x", "agent-y")).unwrap();
    assert_eq!(site.mismatch(), Comparison::RequestsAndAudit);
}

/// Two asked for the same operation: each of them has to have been let through.
#[test]
fn s_p3_04_15_same_operation_asked_for_by_two() {
    let site = Site::new("by_two");
    let second = Grant {
        grant_id: "grant-2".into(),
        subject: "agent-y".into(),
        ..version(2)
    };
    site.registry().register_verified(second).unwrap();
    let other = |file: RecordFile| {
        let text = fs::read_to_string(site.path(file)).unwrap();
        let last = text.lines().last().unwrap().to_owned() + "\n";
        let changed = last
            .replace("agent-x", "agent-y")
            .replace("grant-1", "grant-2");
        assert_ne!(changed, last);
        fs::write(site.path(file), text.replace(&last, &changed)).unwrap();
    };
    site.allow(7);
    site.store(7);
    site.store(7);
    other(RecordFile::Requests);
    // Enough for both, if it did not matter whose they are.
    site.allow(7);
    assert_eq!(site.mismatch(), Comparison::RequestsAndAudit);
    site.record(7, 2, allowed());
    other(RecordFile::Audit);
    site.reserve(7);
    site.found().unwrap();
}

/// The same version was reserved twice: that takes two events of this version.
#[test]
fn s_p3_04_15_version_reserved_twice() {
    let site = Site::new("reserved_twice");
    let key = OperationKey::for_request(&pull(7));
    site.registry().register_verified(version(2)).unwrap();
    site.allow(7);
    for _ in 0..3 {
        site.record(7, 2, allowed());
    }
    site.store(7);
    site.store(7);
    site.reserve(7);
    site.operations().release(&key, 1).unwrap();
    site.reserve(7);
    assert_eq!(site.mismatch(), Comparison::OperationsAndAudit);
    site.allow(7);
    site.found().unwrap();
}

/// Its writer had read one byte more than there is before the line.
#[test]
fn s_p3_04_15_settlement_after_one_byte_too_many() {
    let site = Site::new("one_byte_too_many");
    site.allow(7);
    let good = settlement(7, SettlementKind::NotSent);
    let whole = site.content();
    for (more, is_read) in [(0, true), (1, false)] {
        let line = good.to_line(HEADER.len() + more).unwrap();
        let all = Settlement::all(&format!("{HEADER}{line}"));
        assert_eq!(all, is_read.then(|| vec![good.clone()]), "{more}");
        site.add(RecordFile::Settlements, &line);
        let found = site.found().map(|_| ()).map_err(|m| m.comparison);
        let unreadable = Comparison::Readable(RecordFile::Settlements);
        assert_eq!(found, is_read.then_some(()).ok_or(unreadable), "{more}");
        site.restore(&whole);
    }
}

/// Every reason for which the evaluator itself blocks something is known here.
#[test]
fn s_p3_04_15_every_refusal_of_the_evaluator_is_known() {
    type Change = fn(&mut PlatformStatus);
    let gates: [Change; 6] = [
        |p| p.ci.state = GateState::Failed,
        |p| p.acceptance.state = GateState::Unknown,
        |p| p.review.head_sha = None,
        |p| p.security.state = GateState::Failed,
        |p| p.protection.state = GateState::Unknown,
        |p| p.no_conflicts.state = GateState::Failed,
    ];
    let others: [Change; 5] = [
        |p| p.head_sha = None,
        |p| p.target = None,
        |p| p.target = Some("other".into()),
        |p| p.diff_paths = None,
        |p| p.diff_paths = Some(vec![".github/x".into()]),
    ];
    for (i, change) in gates.iter().chain(&others).enumerate() {
        let site = Site::new(&format!("evaluator_{i}"));
        let mut second = open_pull();
        change(&mut second);
        assert_eq!(site.send(7, &Course::of(vec![open_pull(), second])), 0);
        assert_eq!(site.standing(7), Some(Standing::NotSent), "{i}");
    }
}

#[test]
fn s_p3_04_15_observed_events_are_left_out() {
    let site = Site::new("observed");
    for (number, course) in [
        (7, Course::passing()),
        (8, Course::failing()),
        (9, Course::answered(MergeAnswer::Reject)),
        (10, Course::unfinished()),
    ] {
        site.observe(number);
        site.send(number, &course);
        site.observe(number);
    }
    site.observe(11);
    let with = site.found().unwrap();
    assert_eq!(with.len(), 4);
    let path = site.path(RecordFile::Audit);
    let text = fs::read_to_string(&path).unwrap();
    let lines = text.split_inclusive('\n');
    let without: String = lines.filter(|l| !l.contains("mode:observe")).collect();
    assert_eq!(without.lines().count() + 9, text.lines().count());
    fs::write(&path, without).unwrap();
    assert_eq!(site.found().unwrap(), with);

    // It does not end what was let through, and only a denied event is an observation.
    site.allow(12);
    site.observe(12);
    assert_eq!(site.mismatch(), Comparison::AuditAndOperations);
    site.settle(&settlement(12, SettlementKind::NotSent));
    assert!(site.found().is_ok());
    let marked = Decision::Allowed(why("all mandatory evidence passed", &["mode:observe"]));
    site.record(13, 1, marked);
    assert_eq!(site.mismatch(), Comparison::AuditAndOperations);
}

/// An event that only looks like one about publishing is not taken for a merge.
#[test]
fn s_p3_04_15_only_merges_are_let_through() {
    let site = Site::new("publish");
    let request = qualified_publish_snapshot().request;
    let key = OperationKey::for_request(&request);
    assert_eq!(site.operations().reserve(&key, 1, NOW).unwrap(), None);
    assert!(site.found().is_err());
}

// --- Lines without effect --------------------------------------------------------------------

/// Of two that were written at the same time the first one counts, here as in the engine.
#[test]
fn s_p3_04_15_second_line_of_two_has_no_effect() {
    let site = Site::new("second_operation");
    let before = fs::read_to_string(site.path(RecordFile::Operations)).unwrap();
    for _ in 0..2 {
        site.allow(7);
        site.store(7);
        site.allow(7);
    }
    site.reserve(7);
    // Another program had decided on the same.
    let line = |rest: &str| {
        let key = serde_json::Value::from(key(7));
        let after = before.len();
        format!("{{\"id\":\"{rest:.9}\",\"after\":{after},\"operation_key\":{key},{rest}}}\n")
    };
    let id = site.record(7, 1, failed());
    site.complete(7, ExecutorOutcome::BlockDownstreamAndEscalate, &id);
    for rest in [
        format!("\"grant_version\":1,\"reserved_at\":\"{NOW}\""),
        "\"grant_version\": 1,\"released\":true".replace(": ", ":"),
    ] {
        let id = rest.replace('"', "'");
        let text = line(&rest).replacen(&format!("{rest:.9}"), &id[id.len() - 9..], 1);
        site.add(RecordFile::Operations, &text);
    }
    assert_eq!(site.standing(7), Some(Standing::Failed));
    let record = site
        .operations()
        .state(&OperationKey::for_request(&pull(7)))
        .unwrap()
        .unwrap();
    assert!(matches!(record.state, OperationState::Completed { .. }));

    // The same version once more, by another grant: not registered, and so not to be used.
    let site = Site::new("second_grant");
    let text = fs::read_to_string(site.path(RecordFile::Grants)).unwrap();
    let line = text.lines().last().unwrap();
    let id: String = line.chars().skip(7).take(32).collect();
    let second = line.replace(&id, "another").replace("grant-1", "grant-2");
    site.add(RecordFile::Grants, &format!("{second}\n"));
    assert!(site.found().is_ok(), "{:?}", site.found());
    site.evaluate(7, &Course::of(vec![pending()]));
    assert!(site.found().is_ok());
    let audit = site.path(RecordFile::Audit);
    let text = fs::read_to_string(&audit).unwrap();
    fs::write(&audit, text.replace("grant-1", "grant-2")).unwrap();
    assert_eq!(site.mismatch(), Comparison::GrantsAndAudit);
}

/// The grant that an event names has to be one for what was asked.
#[test]
fn s_p3_04_15_grant_of_another_scope() {
    let site = Site::new("scope");
    site.evaluate(7, &Course::of(vec![pending()]));
    let path = site.path(RecordFile::Audit);
    let text = fs::read_to_string(&path).unwrap();
    for (from, to) in [
        ("\"subject\":\"agent-x\"", "\"subject\":\"agent-y\""),
        ("\"target\":\"develop\"", "\"target\":\"main\""),
        (
            "\"resource\":\"example/repo\"",
            "\"resource\":\"example/r\"",
        ),
        ("\"grant_version\":1", "\"grant_version\":null"),
        ("\"grant_id\":\"grant-1\"", "\"grant_id\":null"),
    ] {
        assert!(text.contains(from), "{from}");
        fs::write(&path, text.replace(from, to)).unwrap();
        assert_eq!(site.mismatch(), Comparison::GrantsAndAudit, "{from}");
    }
    // Without any it was not let through, and that is fine.
    let none = text
        .replace("\"grant_version\":1", "\"grant_version\":null")
        .replace("\"grant_id\":\"grant-1\"", "\"grant_id\":null");
    fs::write(&path, &none).unwrap();
    assert!(site.found().is_ok());
    let allowed = none
        .replace("\"WAIT\"", "\"ALLOWED\"")
        .replace("checks pending: ci", "all mandatory evidence passed");
    fs::write(&path, allowed).unwrap();
    assert_eq!(site.mismatch(), Comparison::GrantsAndAudit);
}

// --- The settlement by itself ----------------------------------------------------------------

#[test]
fn s_p3_04_15_settlement_format() {
    let good = settlement(7, SettlementKind::Merged);
    let line = good.to_line(HEADER.len()).unwrap();
    let key = serde_json::Value::from(key(7));
    let expected = format!(
        "{{\"after\":18,\"settled\":{{\"operation_key\":{key},\"grant_id\":\"grant-1\",\
         \"version\":1,\"kind\":\"merged\",\"conclusion\":\"looked at on the platform\",\
         \"settled_at\":\"{NOW}\",\"approval_ref\":\"{PROOF}\"}}}}\n"
    );
    assert_eq!(line, expected);
    let all = |lines: &str| Settlement::all(&format!("{HEADER}{lines}"));
    assert_eq!(all(""), Some(Vec::new()));
    assert_eq!(all(&line), Some(vec![good.clone()]));
    for kind in KINDS {
        let one = settlement(8, kind);
        let second = one.to_line(HEADER.len() + line.len()).unwrap();
        assert_eq!(
            all(&format!("{line}{second}")),
            Some(vec![good.clone(), one])
        );
        // Its writer had read a line that is not there any more.
        assert_eq!(all(&second), None);
    }
    assert_eq!(Settlement::all(""), None);
    assert_eq!(Settlement::all(&line), None);

    // Each field is needed, once, and nothing else.
    for name in [
        "after",
        "operation_key",
        "grant_id",
        "version",
        "kind",
        "conclusion",
        "settled_at",
        "approval_ref",
    ] {
        let from = line.find(&format!("\"{name}\":")).unwrap();
        let field = line[from..].split([',', '}']).next().unwrap();
        for other in [
            String::new(),
            format!("{field},{field}"),
            format!("\"{name}\":null"),
            format!("\"{name}\":\"\""),
            format!("{field},\"note\":1"),
            field.replacen(':', ": ", 1),
        ] {
            assert_eq!(all(&line.replacen(field, &other, 1)), None, "{other}");
        }
    }
    for (from, to) in [
        ("\"merged\"", "\"Merged\""),
        ("\"merged\"", "\"other\""),
        ("\"version\":1", "\"version\":1.0"),
        ("\"version\":1", "\"version\":-1"),
        ("}}\n", "}}"),
        ("}}\n", "},\"more\":1}\n"),
        ("settled\"", "revoked\""),
    ] {
        assert_eq!(all(&line.replacen(from, to, 1)), None, "{to}");
    }
}

#[test]
fn s_p3_04_15_settlement_that_is_not_valid() {
    type Change = (&'static str, fn(&mut Settlement, &str));
    let commit = "1".repeat(40);
    let refs: Vec<String> = [
        "",
        "approval-1",
        "pull/9",
        "pull/0/review/12/commit/",
        "pull/09/review/12/commit/",
        "pull/9/review/+1/commit/",
        "pull/9/review/x/commit/",
        "pulls/9/review/12/commit/",
        " pull/9/review/12/commit/",
    ]
    .iter()
    .map(|start| {
        format!(
            "{start}{}",
            if start.ends_with("commit/") {
                &commit
            } else {
                ""
            }
        )
    })
    .chain([
        format!("{PROOF}1"),
        format!("{PROOF}/x"),
        format!("{}A", &PROOF[..PROOF.len() - 1]),
        PROOF[..PROOF.len() - 1].to_owned(),
    ])
    .collect();
    let refs: Vec<&str> = refs.iter().map(String::as_str).collect();
    let texts = ["", " ", " x", "x ", "a\nb", "a\u{200b}b"];
    let times = [
        "",
        "2026-12-15",
        "2026-12-15T12:00:00",
        "2026-12-15T12:00:00+08:00",
        "2026-12-15 12:00:00Z",
        "2026-13-01T00:00:00Z",
        "2026-11-31T00:00:00Z",
        "2026-02-29T00:00:00Z",
        "2026-12-15T24:00:00Z",
        "1970-01-01T00:00:00Z",
        "1969-01-01T00:00:00Z",
    ];
    let changes: [(Change, &[&str]); 5] = [
        (("operation_key", |s, t| s.operation_key = t.into()), &texts),
        (("grant_id", |s, t| s.grant_id = t.into()), &texts),
        (("conclusion", |s, t| s.conclusion = t.into()), &texts),
        (("settled_at", |s, t| s.settled_at = t.into()), &times),
        (("approval_ref", |s, t| s.approval_ref = t.into()), &refs),
    ];
    for ((field, change), values) in changes {
        for value in values {
            let mut settlement = settlement(7, SettlementKind::NotSent);
            assert!(settlement.is_valid());
            change(&mut settlement, value);
            assert!(!settlement.is_valid(), "{field}: {value:?}");
            assert_eq!(settlement.to_line(0), None, "{field}: {value:?}");
        }
    }
    for (version, is_valid) in [
        (0, false),
        (1, true),
        (i64::MAX as u64, true),
        (1 << 63, false),
    ] {
        let settlement = Settlement {
            version,
            ..settlement(7, SettlementKind::NotSent)
        };
        assert_eq!(settlement.is_valid(), is_valid, "{version}");
    }
    let leap = Settlement {
        settled_at: "2028-02-29T23:59:59Z".into(),
        ..settlement(7, SettlementKind::NotSent)
    };
    assert!(leap.is_valid());
}
