//! `app::execute` with fake ports: nothing here reaches a real platform. The store is a stub
//! of its own, since the adapter comes with PD-DA-IDEMPOTENCY-01.
mod support;

use eluslot_authority::adapters::certification_fake::FakeCertification;
use eluslot_authority::adapters::clock_fixed::FixedClock;
use eluslot_authority::adapters::identity_mock::MockIdentity;
use eluslot_authority::adapters::merge_fake::{FakeMergeExecutor, MergeAnswer, MergeCall};
use eluslot_authority::adapters::platform_fake::{FakePlatformStatus, PlatformAnswer};
use eluslot_authority::adapters::policy_fake::FakePolicy;
use eluslot_authority::adapters::registry_mem::InMemoryRegistry;
use eluslot_authority::app::evaluate::{evaluate, EvaluatePorts};
use eluslot_authority::app::execute::{execute, ExecutePorts};
use eluslot_authority::core::contracts::*;
use eluslot_authority::ports::*;
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::{Arc, Barrier, Mutex, MutexGuard, PoisonError};
use support::{qualified_merge_snapshot, HEAD};

/// Looks like a token; must never come out anywhere.
const SECRET: &str = "ghp_FAKE0SECRET0FOR0TESTS";
/// When the sample snapshot was taken.
const NOW: &str = "2026-12-15T00:00:00Z";
const OTHER_HEAD: &str = "2222222222222222222222222222222222222222";
/// What the fake executor reports for its first merge.
const FIRST_MERGE: &str = "0000000000000000000000000000000000000001";

type Outcome = Result<ExecutorOutcome, Refusal>;

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What was called, in order, across the ports.
type Log = Arc<Mutex<Vec<String>>>;

// --- Ports ---------------------------------------------------------------------------

/// Handles to one registry, so that a test can revoke while `execute` runs.
struct SharedRegistry(Arc<Mutex<InMemoryRegistry>>);

impl RegistryPort for SharedRegistry {
    fn grant(&self, request: &AuthorityRequest) -> Result<Option<Grant>, PortError> {
        lock(&self.0).grant(request)
    }
    fn register_verified(&mut self, grant: Grant) -> Result<(), PortError> {
        lock(&self.0).register_verified(grant)
    }
    fn revoke(&mut self, grant_id: &str) -> Result<(), PortError> {
        lock(&self.0).revoke(grant_id)
    }
}

/// Keeps what a real store would accept. `fails_from` is the first append that fails.
struct RecordingAudit {
    events: Vec<AuditEvent>,
    appends: usize,
    fails_from: usize,
    log: Log,
}

impl AuditStorePort for RecordingAudit {
    fn next_decision_id(&mut self) -> Result<String, PortError> {
        Ok(format!("decision-{}", self.appends + 1))
    }
    fn append(&mut self, event: &AuditEvent) -> Result<(), PortError> {
        self.appends += 1;
        if self.appends >= self.fails_from {
            return Err(PortError::Unavailable(SECRET.into()));
        }
        assert_eq!(event.validate(), Ok(()), "{event:?}");
        let written = format!("{:?}", event.to_fields());
        assert!(!written.contains(SECRET), "{written}");
        lock(&self.log).push(format!("audit {}", kind(&event.decision)));
        self.events.push(event.clone());
        Ok(())
    }
}

/// Keeps to the contract of the port; every step can be made to fail.
#[derive(Default)]
struct Store {
    records: HashMap<String, OperationRecord>,
    fail: Option<&'static str>,
    log: Log,
}

impl Store {
    fn step(&self, name: &'static str) -> Result<(), PortError> {
        lock(&self.log).push(name.to_owned());
        if self.fail == Some(name) {
            return Err(PortError::Unavailable(SECRET.into()));
        }
        Ok(())
    }
    fn in_flight_as(
        &mut self,
        key: &OperationKey,
        version: u64,
    ) -> Result<&mut OperationRecord, PortError> {
        let record = self.records.get_mut(key.as_str());
        record
            .filter(|r| r.grant_version == version && r.state == OperationState::InFlight)
            .ok_or_else(|| PortError::Rejected("not in flight".into()))
    }
}

#[derive(Clone, Default)]
struct SharedStore(Arc<Mutex<Store>>);

impl IdempotencyStorePort for SharedStore {
    fn state(&self, operation_key: &OperationKey) -> Result<Option<OperationRecord>, PortError> {
        let store = lock(&self.0);
        store.step("state")?;
        Ok(store.records.get(operation_key.as_str()).cloned())
    }
    fn reserve(
        &mut self,
        operation_key: &OperationKey,
        grant_version: u64,
        reserved_at: &str,
    ) -> Result<Option<OperationRecord>, PortError> {
        let mut store = lock(&self.0);
        store.step("reserve")?;
        if let Some(record) = store.records.get(operation_key.as_str()) {
            return Ok(Some(record.clone()));
        }
        let record = OperationRecord {
            grant_version,
            reserved_at: reserved_at.into(),
            state: OperationState::InFlight,
        };
        store.records.insert(operation_key.as_str().into(), record);
        Ok(None)
    }
    fn complete(
        &mut self,
        operation_key: &OperationKey,
        grant_version: u64,
        outcome: ExecutorOutcome,
        decision_id: &str,
    ) -> Result<(), PortError> {
        let mut store = lock(&self.0);
        store.step("complete")?;
        let record = store.in_flight_as(operation_key, grant_version)?;
        assert!(!decision_id.trim().is_empty());
        assert!(
            matches!(
                outcome,
                ExecutorOutcome::CompleteAndTrigger | ExecutorOutcome::BlockDownstreamAndEscalate
            ),
            "{outcome:?} is not a result to keep"
        );
        record.state = settled_by(outcome, decision_id);
        Ok(())
    }
    fn release(
        &mut self,
        operation_key: &OperationKey,
        grant_version: u64,
    ) -> Result<(), PortError> {
        let mut store = lock(&self.0);
        store.step("release")?;
        store.in_flight_as(operation_key, grant_version)?;
        store.records.remove(operation_key.as_str());
        Ok(())
    }
    fn in_flight(&self) -> Result<Vec<(String, OperationRecord)>, PortError> {
        unreachable!("execute does not look for other operations")
    }
}

/// Shows its record only when reserving, like one that another process just made.
struct Late(SharedStore);

impl IdempotencyStorePort for Late {
    fn state(&self, _: &OperationKey) -> Result<Option<OperationRecord>, PortError> {
        lock(&self.0 .0).step("state")?;
        Ok(None)
    }
    fn reserve(
        &mut self,
        operation_key: &OperationKey,
        grant_version: u64,
        reserved_at: &str,
    ) -> Result<Option<OperationRecord>, PortError> {
        self.0.reserve(operation_key, grant_version, reserved_at)
    }
    fn complete(
        &mut self,
        _: &OperationKey,
        _: u64,
        _: ExecutorOutcome,
        _: &str,
    ) -> Result<(), PortError> {
        unreachable!("nothing was sent")
    }
    fn release(&mut self, _: &OperationKey, _: u64) -> Result<(), PortError> {
        unreachable!("nothing was sent")
    }
    fn in_flight(&self) -> Result<Vec<(String, OperationRecord)>, PortError> {
        unreachable!("nothing was sent")
    }
}

/// Hands on to the shared fake, then runs `after` without holding its lock.
struct Executor<'a> {
    inner: Arc<Mutex<FakeMergeExecutor>>,
    log: Log,
    after: Box<dyn FnMut() + 'a>,
}

impl MergeExecutorPort for Executor<'_> {
    fn apply_merge(&mut self, operation: AuthorizedMerge) -> Result<MergeReceipt, PortError> {
        lock(&self.log).push("merge".into());
        let answer = lock(&self.inner).apply_merge(operation);
        (self.after)();
        answer
    }
}

/// Never to be reached before PD-DA-PUBLISH-FAKE-01.
struct NoPublish;

impl PublishExecutorPort for NoPublish {
    fn publish_asset(&mut self, _: AuthorizedPublish) -> Result<PublishReceipt, PortError> {
        unreachable!("publishing is not connected")
    }
}

// --- World ---------------------------------------------------------------------------

struct World {
    request: AuthorityRequest,
    registry: Arc<Mutex<InMemoryRegistry>>,
    identity: MockIdentity,
    certification: Arc<Mutex<CertificationStatus>>,
    clock: FixedClock,
    policy: FakePolicy,
    platform: FakePlatformStatus,
    executor: Arc<Mutex<FakeMergeExecutor>>,
    store: SharedStore,
    log: Log,
    audit_fails_from: usize,
}

fn grant(version: u64) -> Grant {
    let mut grant = qualified_merge_snapshot().grant.unwrap();
    grant.approval_ref = SECRET.into();
    grant.version = version;
    grant
}

fn status(change: impl FnOnce(&mut PlatformStatus)) -> PlatformStatus {
    let mut status = qualified_merge_snapshot().platform.unwrap();
    change(&mut status);
    status
}

/// What the platform says once the first merge of the fake executor is in.
fn merged(change: impl FnOnce(&mut PlatformStatus)) -> PlatformStatus {
    status(|p| {
        p.remote = applied(FIRST_MERGE, "develop");
        p.post_merge = GateState::Passed;
        change(p);
    })
}

fn applied(sha: &str, target: &str) -> RemoteState {
    RemoteState::Applied {
        external_operation_id: "platform-1".into(),
        result_ref: sha.into(),
        target: target.into(),
    }
}

fn unavailable<T>() -> Result<T, PortError> {
    Err(PortError::Unavailable(SECRET.into()))
}

struct Run {
    outcome: Outcome,
    events: Vec<AuditEvent>,
    /// How often an event was handed to the store, kept or not.
    appends: usize,
}

impl World {
    /// Everything passes, before and after the merge.
    fn new() -> World {
        let sample = qualified_merge_snapshot();
        let identity = || {
            MockIdentity::default()
                .with_issuer("owner")
                .with_approval("owner", SECRET)
        };
        let mut registry = InMemoryRegistry::new(Arc::new(identity()));
        registry.register_verified(grant(1)).unwrap();
        let policy = FakePolicy::new("", "");
        policy.set_answer(Ok(sample.policy.unwrap()));
        let log = Log::default();
        let store = SharedStore::default();
        lock(&store.0).log = log.clone();
        let world = World {
            request: sample.request,
            registry: Arc::new(Mutex::new(registry)),
            identity: identity(),
            certification: Arc::new(Mutex::new(sample.certification.unwrap())),
            clock: FixedClock::new(sample.now.unwrap()),
            policy,
            platform: FakePlatformStatus::new(sample.platform.unwrap()),
            executor: Arc::new(Mutex::new(FakeMergeExecutor::new(HEAD))),
            store,
            log,
            audit_fails_from: usize::MAX,
        };
        world.answers([Ok(status(|_| ())), Ok(merged(|_| ()))]);
        world
    }

    /// One answer for the preflight, one for after the merge.
    fn answers(&self, answers: [PlatformAnswer; 2]) {
        self.platform.set_answers(answers.to_vec());
    }

    fn run(&self) -> Run {
        self.run_with(&allowed(), &self.platform, Box::new(|| ()))
    }

    /// `after` runs between the merge and the next look at the evidence.
    fn run_then<'a>(&'a self, after: impl FnMut() + 'a) -> Run {
        self.run_with(&allowed(), &self.platform, Box::new(after))
    }

    /// Finds the record only when reserving.
    fn run_late(&self) -> Run {
        let mut store = Late(self.store.clone());
        self.run_on(&mut store, &allowed(), &self.platform, Box::new(|| ()))
    }

    fn run_with<'a>(
        &'a self,
        decision: &Decision,
        platform: &dyn PlatformStatusPort,
        after: Box<dyn FnMut() + 'a>,
    ) -> Run {
        self.run_on(&mut self.store.clone(), decision, platform, after)
    }

    fn run_on<'a>(
        &'a self,
        store: &mut dyn IdempotencyStorePort,
        decision: &Decision,
        platform: &dyn PlatformStatusPort,
        after: Box<dyn FnMut() + 'a>,
    ) -> Run {
        let mut audit = self.audit();
        let mut merge = Executor {
            inner: self.executor.clone(),
            log: self.log.clone(),
            after,
        };
        let registry = SharedRegistry(self.registry.clone());
        let certification = FakeCertification::new(*lock(&self.certification));
        let mut ports = ExecutePorts {
            evidence: EvaluatePorts {
                registry: &registry,
                identity: &self.identity,
                certification: &certification,
                clock: &self.clock,
                policy: &self.policy,
                platform,
                audit: &mut audit,
            },
            idempotency: store,
            merge: &mut merge,
            publish: None,
        };
        let outcome = execute(&mut ports, &self.request, decision);
        assert!(!format!("{outcome:?}").contains(SECRET), "{outcome:?}");
        Run {
            outcome,
            appends: audit.appends,
            events: audit.events,
        }
    }

    fn audit(&self) -> RecordingAudit {
        RecordingAudit {
            events: Vec::new(),
            appends: 0,
            fails_from: self.audit_fails_from,
            log: self.log.clone(),
        }
    }

    /// The decision made before `execute` is called.
    fn decide(&self) -> Decision {
        let mut audit = self.audit();
        let registry = SharedRegistry(self.registry.clone());
        let certification = FakeCertification::new(*lock(&self.certification));
        let mut ports = EvaluatePorts {
            registry: &registry,
            identity: &self.identity,
            certification: &certification,
            clock: &self.clock,
            policy: &self.policy,
            platform: &self.platform,
            audit: &mut audit,
        };
        evaluate(&mut ports, &self.request)
    }

    fn calls(&self) -> Vec<MergeCall> {
        lock(&self.executor).calls().to_vec()
    }

    fn merged(&self) -> usize {
        lock(&self.executor).merged().len()
    }

    fn record(&self) -> Option<OperationRecord> {
        let key = OperationKey::for_request(&self.request);
        lock(&self.store.0).records.get(key.as_str()).cloned()
    }

    fn set_record(&self, state: OperationState) {
        let key = OperationKey::for_request(&self.request);
        let record = OperationRecord {
            grant_version: 1,
            reserved_at: NOW.into(),
            state,
        };
        let mut store = lock(&self.store.0);
        store.records.insert(key.as_str().into(), record);
    }

    fn change_policy(&self, change: impl FnOnce(&mut PolicyStatus)) {
        let mut policy = qualified_merge_snapshot().policy.unwrap();
        change(&mut policy);
        self.policy.set_answer(Ok(policy));
    }

    fn take_log(&self) -> Vec<String> {
        std::mem::take(&mut *lock(&self.log))
    }
}

/// Anyone can write this down.
fn allowed() -> Decision {
    Decision::Allowed(rationale("asked for"))
}

fn rationale(reason: &str) -> Rationale {
    Rationale {
        reason: reason.into(),
        evidence_refs: vec!["sample".into()],
    }
}

fn kind(decision: &Decision) -> &'static str {
    match decision {
        Decision::Allowed(_) => "ALLOWED",
        Decision::Denied(_) => "DENIED",
        Decision::Wait(_) => "WAIT",
        Decision::Blocked(_) => "BLOCKED",
        Decision::Reconcile(_) => "RECONCILE",
    }
}

fn kinds(events: &[AuditEvent]) -> Vec<&'static str> {
    events.iter().map(|e| kind(&e.decision)).collect()
}

fn refs(event: &AuditEvent) -> &[String] {
    match &event.decision {
        Decision::Allowed(r)
        | Decision::Denied(r)
        | Decision::Wait(r)
        | Decision::Blocked(r)
        | Decision::Reconcile(r) => &r.evidence_refs,
    }
}

fn refusal(outcome: &Outcome) -> &'static str {
    match outcome {
        Err(refusal) => kind(&Decision::from(refusal.clone())),
        Ok(outcome) => panic!("not refused: {outcome:?}"),
    }
}

/// Settled by the second event of a run; the first is the `ALLOWED` before it is sent.
fn settled(outcome: ExecutorOutcome) -> OperationState {
    settled_by(outcome, "decision-2")
}

fn settled_by(outcome: ExecutorOutcome, decision_id: &str) -> OperationState {
    OperationState::Completed {
        outcome,
        decision_id: decision_id.into(),
    }
}

fn completed() -> OperationState {
    settled(ExecutorOutcome::CompleteAndTrigger)
}

fn escalated() -> OperationState {
    settled(ExecutorOutcome::BlockDownstreamAndEscalate)
}

/// The log of a call that was allowed and then found that it must not, or cannot, send.
const UNSENT: [&str; 4] = ["state", "audit ALLOWED", "reserve", "audit BLOCKED"];

/// Allowed, then a second event that says why it was not sent and which `ALLOWED` it means.
#[track_caller]
fn assert_not_sent(world: &World, run: &Run, cause: &str) {
    assert_eq!(kinds(&run.events), ["ALLOWED", "BLOCKED"], "{cause}");
    let [allowed, unsent] = &run.events[..] else {
        unreachable!()
    };
    assert_ne!(allowed.decision_id, unsent.decision_id);
    let named = format!("decision:{}", allowed.decision_id);
    assert_eq!(refs(unsent), ["dispatch:not_sent", cause, named.as_str()]);
    let Decision::Blocked(why) = &unsent.decision else {
        unreachable!()
    };
    assert!(why.reason.starts_with("NOT_SENT"), "{}", why.reason);
    assert_eq!(unsent.external_operation_id, None);
    assert_eq!(unsent.operation_key, allowed.operation_key);
    // From the evidence that was allowed; the platform is not asked again.
    assert_eq!(world.platform.calls().len(), 1, "{cause}");
    assert_eq!(world.calls(), [], "{cause}");
}

/// Sent once, not settled: the outcome is `RECONCILE` and the record stays in flight.
#[track_caller]
fn assert_unsettled(world: &World, run: &Run, case: &str) {
    assert_eq!(run.outcome, Ok(ExecutorOutcome::Reconcile), "{case}");
    assert_eq!(world.calls().len(), 1, "{case}");
    let record = world.record().map(|r| r.state);
    assert_eq!(record, Some(OperationState::InFlight), "{case}");
}

// --- S-DA-04-1 -----------------------------------------------------------------------

#[test]
fn s_da_04_1_allowed_merge_completes_via_fake() {
    let world = World::new();
    let decision = world.decide();
    assert_eq!(kind(&decision), "ALLOWED");
    world.answers([Ok(status(|_| ())), Ok(merged(|_| ()))]);
    world.take_log();
    let run = world.run_with(&decision, &world.platform, Box::new(|| ()));
    assert_eq!(run.outcome, Ok(ExecutorOutcome::CompleteAndTrigger));
    let call = MergeCall {
        repository: "example/repo".into(),
        pr_number: 7,
        expected_head_sha: HEAD.into(),
        target: "develop".into(),
    };
    assert_eq!(world.calls(), [call]);
    assert_eq!(world.merged(), 1);
    let record = OperationRecord {
        grant_version: 1,
        reserved_at: NOW.into(),
        state: completed(),
    };
    assert_eq!(world.record(), Some(record));
    // Recorded before it is reserved, reserved before it is sent, and settled at the end.
    assert_eq!(
        world.take_log(),
        [
            "state",
            "audit ALLOWED",
            "reserve",
            "merge",
            "audit ALLOWED",
            "complete"
        ]
    );
    assert_eq!(run.events[1].decision_id, "decision-2");
    let key = OperationKey::for_request(&world.request);
    assert!(run.events.iter().all(|e| e.operation_key == key));
}

#[test]
fn s_da_04_1_receipt_mismatch_or_pending_reconciles() {
    let receipt = |sha: &str, target: &str, id: &str| {
        Some(MergeReceipt {
            merge_sha: sha.into(),
            target: target.into(),
            external_operation_id: id.into(),
        })
    };
    let rows: [(&str, Option<MergeReceipt>, PlatformAnswer); 14] = [
        (
            "another SHA",
            None,
            Ok(merged(|p| p.remote = applied(OTHER_HEAD, "develop"))),
        ),
        (
            "another target",
            None,
            Ok(merged(|p| p.remote = applied(FIRST_MERGE, "main"))),
        ),
        (
            "receipt for another target",
            receipt(FIRST_MERGE, "main", "x"),
            Ok(merged(|_| ())),
        ),
        (
            "both for another target",
            receipt(FIRST_MERGE, "main", "x"),
            Ok(merged(|p| p.remote = applied(FIRST_MERGE, "main"))),
        ),
        (
            "no SHA at all",
            receipt("", "develop", "x"),
            Ok(merged(|p| p.remote = applied("", "develop"))),
        ),
        (
            "no operation ID",
            receipt(FIRST_MERGE, "develop", ""),
            Ok(merged(|_| ())),
        ),
        (
            "post-merge pending",
            None,
            Ok(merged(|p| p.post_merge = GateState::Pending)),
        ),
        (
            "post-merge unknown",
            None,
            Ok(merged(|p| p.post_merge = GateState::Unknown)),
        ),
        (
            "not applied",
            None,
            Ok(merged(|p| p.remote = RemoteState::NotApplied)),
        ),
        (
            "remote unknown",
            None,
            Ok(merged(|p| p.remote = RemoteState::Unknown)),
        ),
        (
            "another head",
            None,
            Ok(merged(|p| p.head_sha = Some(OTHER_HEAD.into()))),
        ),
        ("no head", None, Ok(merged(|p| p.head_sha = None))),
        ("unreadable", None, unavailable()),
        (
            "failed, but for another SHA",
            None,
            Ok(merged(|p| {
                p.remote = applied(OTHER_HEAD, "develop");
                p.post_merge = GateState::Failed;
            })),
        ),
    ];
    for (case, report, after) in rows {
        let world = World::new();
        if let Some(report) = report {
            lock(&world.executor).set_answer(MergeAnswer::Report(report));
        }
        world.answers([Ok(status(|_| ())), after]);
        let run = world.run();
        assert_unsettled(&world, &run, case);
        assert_eq!(kinds(&run.events), ["ALLOWED", "RECONCILE"], "{case}");
        assert!(!world.take_log().contains(&"complete".to_owned()), "{case}");
        // What the platform said is on record, and an ID only if there is one.
        let result = &run.events[1];
        let post_merge = match case {
            "post-merge pending" => "post_merge:pending",
            "post-merge unknown" | "unreadable" => "post_merge:unknown",
            "failed, but for another SHA" => "post_merge:failed",
            _ => "post_merge:passed",
        };
        assert!(refs(result).contains(&post_merge.to_owned()), "{case}");
        let has_id = result.external_operation_id.is_some();
        assert_eq!(has_id, case != "no operation ID", "{case}");
    }
}

#[test]
fn s_da_04_1_failed_post_merge_blocks_downstream() {
    let world = World::new();
    world.answers([
        Ok(status(|_| ())),
        Ok(merged(|p| p.post_merge = GateState::Failed)),
    ]);
    let run = world.run();
    assert_eq!(run.outcome, Ok(ExecutorOutcome::BlockDownstreamAndEscalate));
    assert_eq!(world.record().unwrap().state, escalated());
    assert_eq!(run.events[1].decision_id, "decision-2");
    assert_eq!(kinds(&run.events), ["ALLOWED", "BLOCKED"]);
    let id = run.events[1].external_operation_id.as_deref();
    assert_eq!(id, Some("fake-merge-1"));
    let written = format!("{:?}", run.events[1].decision);
    assert!(
        written.contains("BLOCK_DOWNSTREAM_AND_ESCALATE"),
        "{written}"
    );
}

#[test]
fn s_da_04_1_retargeted_pr_is_not_merged() {
    let world = World::new();
    let decision = world.decide();
    world
        .platform
        .set_status(status(|p| p.target = Some("main".into())));
    let run = world.run_with(&decision, &world.platform, Box::new(|| ()));
    assert_eq!(refusal(&run.outcome), "DENIED");
    assert_eq!(world.calls(), []);
}

/// A publish is authorized by core, but nothing is connected that could carry it out.
#[test]
fn s_da_04_1_publish_is_blocked_without_an_executor() {
    #[allow(clippy::single_element_loop)] // connected: see tests/publish_app.rs
    for connected in [false] {
        let mut world = World::new();
        let asset = AssetVersion {
            version: "1.2.0".into(),
            digest: "d".repeat(64),
        };
        let mut for_asset = grant(1);
        for_asset.grant_id = "grant-asset".into();
        for_asset.action = "asset.publish".into();
        for_asset.resource = "registry/lamp".into();
        for_asset.target = "preview".into();
        lock(&world.registry).register_verified(for_asset).unwrap();
        world.request = AuthorityRequest {
            subject: "agent-x".into(),
            action: Action::AssetPublish,
            resource: "registry/lamp".into(),
            target: "preview".into(),
            pr_number: None,
            head_sha: None,
            asset: Some(asset.clone()),
        };
        world.platform.set_status(status(|p| {
            p.asset = Some(AssetEvidence {
                version: asset.version,
                digest: asset.digest,
                manifest: GateState::Passed,
                required_gates: GateState::Passed,
            });
        }));
        assert_eq!(kind(&world.decide()), "ALLOWED");
        world.take_log();
        let (mut audit, mut store) = (world.audit(), world.store.clone());
        let mut merge = Executor {
            inner: world.executor.clone(),
            log: world.log.clone(),
            after: Box::new(|| ()),
        };
        let registry = SharedRegistry(world.registry.clone());
        let certification = FakeCertification::new(*lock(&world.certification));
        let mut publish = NoPublish;
        let mut ports = ExecutePorts {
            evidence: EvaluatePorts {
                registry: &registry,
                identity: &world.identity,
                certification: &certification,
                clock: &world.clock,
                policy: &world.policy,
                platform: &world.platform,
                audit: &mut audit,
            },
            idempotency: &mut store,
            merge: &mut merge,
            publish: connected.then_some(&mut publish as &mut dyn PublishExecutorPort),
        };
        let outcome = execute(&mut ports, &world.request, &allowed());
        assert_eq!(refusal(&outcome), "BLOCKED");
        assert_eq!(world.take_log(), ["state", "audit BLOCKED"]);
        assert_eq!(world.record(), None);
    }
}

// --- S-DA-04-3 -----------------------------------------------------------------------

#[test]
fn s_da_04_3_head_change_before_execute_blocks() {
    let world = World::new();
    let decision = world.decide();
    assert_eq!(kind(&decision), "ALLOWED");
    world
        .platform
        .set_status(status(|p| p.head_sha = Some(OTHER_HEAD.into())));
    let run = world.run_with(&decision, &world.platform, Box::new(|| ()));
    assert_eq!(refusal(&run.outcome), "BLOCKED");
    assert_eq!(world.calls(), []);
    assert_eq!(world.record(), None);
    assert_eq!(kinds(&run.events), ["BLOCKED"]);
}

/// Whatever changed after the decision counts, although the decision itself still says
/// `ALLOWED`. Nothing is reserved or sent.
#[test]
fn s_da_04_3_all_evidence_is_read_again() {
    type Change = fn(&World);
    let rows: [(&str, &str, Change); 14] = [
        ("revoked", "DENIED", |w| {
            lock(&w.registry).revoke("grant-1").unwrap()
        }),
        ("registry", "DENIED", |w| {
            lock(&w.registry).set_unavailable(true)
        }),
        ("clock", "DENIED", |w| w.clock.set_unavailable(true)),
        ("policy", "DENIED", |w| w.policy.set_answer(unavailable())),
        ("dispatch off", "DENIED", |w| {
            w.change_policy(|p| p.dispatch_enabled = false)
        }),
        ("budget", "DENIED", |w| {
            w.change_policy(|p| p.budget_available = false)
        }),
        ("digest", "BLOCKED", |w| {
            w.change_policy(|p| p.policy_digest = "c".repeat(64))
        }),
        ("certificate", "BLOCKED", |w| {
            lock(&w.certification).valid_certificate = false
        }),
        ("base", "DENIED", |w| {
            w.platform
                .set_status(status(|p| p.target = Some("main".into())));
        }),
        ("diff", "DENIED", |w| {
            let guard = Some(vec![".github/workflows/ci.yml".to_owned()]);
            w.platform.set_status(status(|p| p.diff_paths = guard));
        }),
        ("no diff", "DENIED", |w| {
            w.platform.set_status(status(|p| p.diff_paths = None));
        }),
        ("ci failed", "BLOCKED", |w| {
            w.platform
                .set_status(status(|p| p.ci.state = GateState::Failed));
        }),
        ("ci pending", "WAIT", |w| {
            w.platform
                .set_status(status(|p| p.ci.state = GateState::Pending));
        }),
        ("platform", "BLOCKED", |w| {
            w.platform.set_answers(vec![unavailable()])
        }),
    ];
    for (case, expected, change) in rows {
        let world = World::new();
        let decision = world.decide();
        assert_eq!(kind(&decision), "ALLOWED", "{case}");
        change(&world);
        world.take_log();
        let run = world.run_with(&decision, &world.platform, Box::new(|| ()));
        assert_eq!(refusal(&run.outcome), expected, "{case}");
        assert_eq!(run.events.len(), 1, "{case}");
        let log = world.take_log();
        assert_eq!(log.len(), 2, "{case}: {log:?}");
        assert_eq!(log[0], "state", "{case}");
        assert_eq!(world.calls(), [], "{case}");
        // What is returned is what was recorded, unless the format needs more.
        let returned = kind(&Decision::from(run.outcome.unwrap_err()));
        let recorded = kind(&run.events[0].decision);
        assert!(returned == recorded, "{case}: {recorded}");
    }
}

#[test]
fn s_da_04_3_supplied_decision_is_not_trusted() {
    let world = World::new();
    *lock(&world.registry) = InMemoryRegistry::new(Arc::new(MockIdentity::default()));
    let run = world.run();
    assert_eq!(refusal(&run.outcome), "DENIED");
    assert_eq!(kinds(&run.events), ["DENIED"]);
    assert_eq!(world.calls(), []);
}

/// A decision that does not allow ends it: nothing is read, recorded or sent.
#[test]
fn s_da_04_3_supplied_refusal_is_kept() {
    for (decision, expected) in [
        (
            Decision::Denied(rationale("a")),
            Err(Refusal::Denied(rationale("a"))),
        ),
        (
            Decision::Wait(rationale("b")),
            Err(Refusal::Wait(rationale("b"))),
        ),
        (
            Decision::Blocked(rationale("c")),
            Err(Refusal::Blocked(rationale("c"))),
        ),
        (
            Decision::Reconcile(rationale("d")),
            Ok(ExecutorOutcome::Reconcile),
        ),
    ] {
        let world = World::new();
        let run = world.run_with(&decision, &world.platform, Box::new(|| ()));
        assert_eq!(run.outcome, expected);
        assert_eq!(world.take_log(), Vec::<String>::new());
        assert_eq!(world.platform.calls(), []);
    }
}

#[test]
fn s_da_04_3_remote_must_be_not_applied() {
    for remote in [applied(FIRST_MERGE, "develop"), RemoteState::Unknown] {
        let world = World::new();
        world
            .platform
            .set_status(status(|p| p.remote = remote.clone()));
        let run = world.run();
        assert_eq!(run.outcome, Ok(ExecutorOutcome::Reconcile), "{remote:?}");
        assert_eq!(kinds(&run.events), ["RECONCILE"], "{remote:?}");
        assert_eq!(world.calls(), []);
        assert_eq!(world.record(), None);
        // The result is as unclear when it could not be recorded.
        let mut world = World::new();
        world.audit_fails_from = 1;
        world
            .platform
            .set_status(status(|p| p.remote = remote.clone()));
        assert_eq!(world.run().outcome, Ok(ExecutorOutcome::Reconcile));
        assert_eq!(world.calls(), []);
    }
}

// --- S-DA-04-4 -----------------------------------------------------------------------

/// The token is for the head that was approved; the pull request has moved on since.
#[test]
fn s_da_04_4_execute_requires_expected_head() {
    for head in [None, Some(""), Some(" "), Some(OTHER_HEAD)] {
        let mut world = World::new();
        world.request.head_sha = head.map(str::to_owned);
        let run = world.run();
        assert_eq!(refusal(&run.outcome), "BLOCKED", "{head:?}");
        assert_eq!(world.calls(), [], "{head:?}");
    }
    // Moved between the preflight and the merge: the executor itself refuses.
    let world = World::new();
    lock(&world.executor).set_head_sha(OTHER_HEAD);
    let run = world.run();
    assert_eq!(refusal(&run.outcome), "BLOCKED");
    assert_eq!((world.calls().len(), world.merged()), (1, 0));
    assert_eq!(world.record(), None);
}

// --- S-DA-04-5 -----------------------------------------------------------------------

/// Lets both threads finish their preflight before either goes on. It waits outside the
/// fake, which holds its lock while it answers.
struct Meeting<'a> {
    inner: &'a FakePlatformStatus,
    preflight: &'a Barrier,
    is_first: Cell<bool>,
}

impl PlatformStatusPort for Meeting<'_> {
    fn status(&self, request: &AuthorityRequest) -> PlatformAnswer {
        let answer = self.inner.status(request);
        if self.is_first.replace(false) {
            self.preflight.wait();
        }
        answer
    }
}

#[test]
fn s_da_04_5_same_operation_key_serialised() {
    let world = World::new();
    let (before, after) = (Ok(status(|_| ())), Ok(merged(|_| ())));
    world
        .platform
        .set_answers(vec![before.clone(), before, after]);
    // The one that merges waits for the other to be done, so that one meets it in flight.
    let (preflight, other_is_done) = (Barrier::new(2), Barrier::new(2));
    let one = || {
        let platform = Meeting {
            inner: &world.platform,
            preflight: &preflight,
            is_first: Cell::new(true),
        };
        let has_merged = Cell::new(false);
        let wait = || {
            has_merged.set(true);
            other_is_done.wait();
        };
        let run = world.run_with(&allowed(), &platform, Box::new(wait));
        if !has_merged.get() {
            other_is_done.wait();
        }
        run.outcome
    };
    let outcomes = std::thread::scope(|scope| {
        let threads = [scope.spawn(one), scope.spawn(one)];
        threads.map(|thread| thread.join().unwrap())
    });
    assert_eq!((world.calls().len(), world.merged()), (1, 1));
    let count = |outcome| outcomes.iter().filter(|o| **o == Ok(outcome)).count();
    assert_eq!(
        count(ExecutorOutcome::CompleteAndTrigger),
        1,
        "{outcomes:?}"
    );
    assert_eq!(count(ExecutorOutcome::Reconcile), 1, "{outcomes:?}");
    // Once it is settled, another try sees the result.
    let run = world.run();
    assert_eq!(run.outcome, Ok(ExecutorOutcome::NoDuplicateEffect));
    assert_eq!(world.calls().len(), 1);
}

/// What a record answers, found at the start or only when reserving. Nothing is sent.
#[test]
fn s_da_04_5_existing_record_decides() {
    for (state, expected) in [
        (OperationState::InFlight, ExecutorOutcome::Reconcile),
        (completed(), ExecutorOutcome::NoDuplicateEffect),
        (escalated(), ExecutorOutcome::BlockDownstreamAndEscalate),
        // No store may keep these; they do not say that anything was completed.
        (
            settled(ExecutorOutcome::Reconcile),
            ExecutorOutcome::Reconcile,
        ),
        (
            settled(ExecutorOutcome::NoDuplicateEffect),
            ExecutorOutcome::Reconcile,
        ),
    ] {
        let world = World::new();
        world.set_record(state.clone());
        // A newer grant does not make it another operation.
        lock(&world.registry).register_verified(grant(2)).unwrap();
        let run = world.run();
        assert_eq!(run.outcome, Ok(expected), "{state:?}");
        assert_eq!(world.take_log(), ["state"], "{state:?}");

        world.answers([Ok(status(|_| ())), Ok(merged(|_| ()))]);
        let run = world.run_late();
        assert_eq!(run.outcome, Ok(expected), "late {state:?}");
        assert_eq!(world.take_log(), UNSENT, "{state:?}");
        assert_eq!(world.record().unwrap().state, state);
        assert_eq!(world.calls(), []);
    }
}

/// The key leaves out what does not belong to the action. A request that carries such a
/// field is not the recorded operation, and it is refused whatever the record says.
#[test]
fn s_da_04_5_mixed_request_never_gets_a_recorded_result() {
    let asset = AssetVersion {
        version: "1.2.0".into(),
        digest: "d".repeat(64),
    };
    for state in [
        None,
        Some(completed()),
        Some(escalated()),
        Some(OperationState::InFlight),
    ] {
        let mut world = World::new();
        if let Some(state) = state.clone() {
            world.set_record(state);
        }
        let plain = OperationKey::for_request(&world.request);
        world.request.asset = Some(asset.clone());
        assert_eq!(OperationKey::for_request(&world.request), plain);
        let run = world.run();
        assert_eq!(refusal(&run.outcome), "BLOCKED", "{state:?}");
        assert_eq!(world.take_log(), ["audit BLOCKED"], "{state:?}");
        assert_eq!(world.record().map(|r| r.state), state);
    }
    for (pr_number, head) in [(Some(7), None), (None, Some(HEAD.to_owned()))] {
        let mut world = World::new();
        world.request.action = Action::AssetPublish;
        world.request.asset = Some(asset.clone());
        world.request.pr_number = pr_number;
        world.request.head_sha = head;
        world.set_record(completed());
        let run = world.run();
        // There is no grant for it either.
        assert_eq!(refusal(&run.outcome), "DENIED");
        assert_eq!(world.take_log(), ["audit DENIED"]);
        // The same without the additional field is the recorded operation.
        world.request.pr_number = None;
        world.request.head_sha = None;
        assert_eq!(world.run().outcome, Ok(ExecutorOutcome::NoDuplicateEffect));
    }
}

#[test]
fn s_da_04_5_rejected_releases_unavailable_keeps() {
    let world = World::new();
    lock(&world.executor).set_answer(MergeAnswer::Reject);
    let run = world.run();
    assert_eq!(refusal(&run.outcome), "BLOCKED");
    assert_eq!(world.record(), None);
    assert_eq!(kinds(&run.events), ["ALLOWED", "BLOCKED"]);
    assert_eq!(world.calls().len(), 1);
    // Nothing happened, so there is nothing to look up.
    assert_eq!(world.platform.calls().len(), 1);
    assert!(!world.take_log().contains(&"complete".to_owned()));

    for (answer, remote, listed) in [
        (
            MergeAnswer::UnavailableMerged,
            Ok(merged(|_| ())),
            "remote:applied",
        ),
        (
            MergeAnswer::UnavailableNotMerged,
            Ok(status(|_| ())),
            "remote:not_applied",
        ),
        (
            MergeAnswer::UnavailableNotMerged,
            Ok(status(|p| p.remote = RemoteState::Unknown)),
            "remote:unknown",
        ),
        (
            MergeAnswer::UnavailableMerged,
            unavailable(),
            "missing:platform",
        ),
    ] {
        let world = World::new();
        lock(&world.executor).set_answer(answer);
        world.answers([Ok(status(|_| ())), remote]);
        let run = world.run();
        assert_unsettled(&world, &run, listed);
        // The platform was asked once more, and what it said is on record.
        assert_eq!(world.platform.calls().len(), 2, "{listed}");
        assert_eq!(kinds(&run.events), ["ALLOWED", "RECONCILE"]);
        assert_eq!(refs(&run.events[1]), [listed]);
        // The next try does not send it again.
        assert_eq!(world.run().outcome, Ok(ExecutorOutcome::Reconcile));
        assert_eq!(world.calls().len(), 1, "{listed}");
    }
}

/// The refusal stands; the record stays for the Owner to look at.
#[test]
fn s_da_04_5_failed_release_still_blocks() {
    let world = World::new();
    lock(&world.executor).set_answer(MergeAnswer::Reject);
    lock(&world.store.0).fail = Some("release");
    let run = world.run();
    assert_eq!(refusal(&run.outcome), "BLOCKED");
    assert_eq!(world.record().unwrap().state, OperationState::InFlight);
    assert_eq!(kinds(&run.events), ["ALLOWED", "BLOCKED"]);
}

#[test]
fn s_da_04_5_store_failure_blocks() {
    for (step, log) in [("state", vec!["state"]), ("reserve", UNSENT.to_vec())] {
        let world = World::new();
        lock(&world.store.0).fail = Some(step);
        let run = world.run();
        assert_eq!(refusal(&run.outcome), "BLOCKED", "{step}");
        assert_eq!(world.take_log(), log, "{step}");
        assert_eq!(world.calls(), [], "{step}");
    }
    // Merged and recorded, but not settled: it is still unclear to the next try.
    let world = World::new();
    lock(&world.store.0).fail = Some("complete");
    let run = world.run();
    assert_unsettled(&world, &run, "complete");
}

// --- S-DA-04-6 -----------------------------------------------------------------------

#[test]
fn s_da_04_6_execute_audit_no_secret() {
    let world = World::new();
    let run = world.run();
    assert_eq!(kinds(&run.events), ["ALLOWED", "ALLOWED"]);
    let [before, after] = &run.events[..] else {
        panic!("{:?}", run.events);
    };
    assert_eq!(before.external_operation_id, None);
    let id = after.external_operation_id.as_deref();
    assert_eq!(id, Some("fake-merge-1"));
    assert_eq!(after.grant_id.as_deref(), Some("grant-1"));
    assert_eq!(after.head_sha.as_deref(), Some(HEAD));
    assert!(refs(after).contains(&"remote:applied".to_owned()));
    // `RecordingAudit` looks for the approval in every event; here also for its name.
    for event in &run.events {
        let written = format!("{:?}", event.to_fields()).to_lowercase();
        for word in ["token", "credential", "approval_ref", "secret"] {
            assert!(!written.contains(word), "{word}: {written}");
        }
    }
}

#[test]
fn s_da_04_6_audit_failure_before_dispatch_blocks() {
    let mut world = World::new();
    world.audit_fails_from = 1;
    let run = world.run();
    assert_eq!(refusal(&run.outcome), "BLOCKED");
    assert_eq!(world.take_log(), ["state"]);
    assert_eq!((world.calls().len(), world.record()), (0, None));

    for after in [merged(|_| ()), merged(|p| p.post_merge = GateState::Failed)] {
        let mut world = World::new();
        world.audit_fails_from = 2;
        world.answers([Ok(status(|_| ())), Ok(after)]);
        let run = world.run();
        assert_unsettled(&world, &run, "after the merge");
        assert!(!world.take_log().contains(&"complete".to_owned()));
    }
    // A refusal does not depend on the record.
    let mut world = World::new();
    world.audit_fails_from = 1;
    lock(&world.registry).revoke("grant-1").unwrap();
    assert_eq!(refusal(&world.run().outcome), "DENIED");
    let mut world = World::new();
    world.audit_fails_from = 2;
    lock(&world.executor).set_answer(MergeAnswer::Reject);
    assert_eq!(refusal(&world.run().outcome), "BLOCKED");
    assert_eq!(world.record(), None);
}

#[test]
fn s_da_04_6_reserve_failure_records_not_sent() {
    let world = World::new();
    lock(&world.store.0).fail = Some("reserve");
    let run = world.run();
    assert_eq!(refusal(&run.outcome), "BLOCKED");
    assert_not_sent(&world, &run, "reserve:failed");
    assert_eq!(world.take_log(), UNSENT);
}

/// Another call made the record after this one had looked for it.
#[test]
fn s_da_04_6_existing_record_records_not_sent() {
    for (state, expected, cause) in [
        (
            OperationState::InFlight,
            ExecutorOutcome::Reconcile,
            "record:in_flight",
        ),
        (
            completed(),
            ExecutorOutcome::NoDuplicateEffect,
            "record:completed",
        ),
        (
            escalated(),
            ExecutorOutcome::BlockDownstreamAndEscalate,
            "record:completed",
        ),
    ] {
        let world = World::new();
        world.set_record(state.clone());
        let run = world.run_late();
        assert_eq!(run.outcome, Ok(expected), "{state:?}");
        assert_not_sent(&world, &run, cause);
        assert_eq!(world.record().unwrap().state, state);
    }
}

/// The reply is the same without it, and it is not tried again.
#[test]
fn s_da_04_6_not_sent_audit_failure_keeps_the_reply() {
    for state in [
        None,
        Some(OperationState::InFlight),
        Some(completed()),
        Some(escalated()),
    ] {
        let run = |audit_fails_from| {
            let mut world = World::new();
            world.audit_fails_from = audit_fails_from;
            match state.clone() {
                Some(state) => world.set_record(state),
                None => lock(&world.store.0).fail = Some("reserve"),
            }
            let run = world.run_late();
            assert_eq!(world.record().map(|r| r.state), state);
            assert_eq!(world.calls(), [], "{state:?}");
            (run, world.take_log())
        };
        let (recorded, _) = run(usize::MAX);
        let (lost, log) = run(2);
        assert_eq!(lost.outcome, recorded.outcome, "{state:?}");
        assert_eq!((lost.appends, lost.events.len()), (2, 1), "{state:?}");
        assert_eq!(log, UNSENT[..3], "{state:?}");
    }
}

/// Without a real time or policy to record, no result is final, not even a known failure.
#[test]
fn s_da_04_6_evidence_lost_after_dispatch_reconciles() {
    type Loss = fn(&World);
    let rows: [(&str, Loss); 3] = [
        ("missing:clock", |w| w.clock.set_unavailable(true)),
        ("missing:policy", |w| w.policy.set_answer(unavailable())),
        ("missing:policy", |w| {
            w.change_policy(|p| p.policy_digest = "not a digest".into());
        }),
    ];
    for (name, lose) in rows {
        for post_merge in [GateState::Passed, GateState::Failed] {
            let world = World::new();
            world.answers([
                Ok(status(|_| ())),
                Ok(merged(|p| p.post_merge = post_merge)),
            ]);
            let run = world.run_then(|| lose(&world));
            let case = format!("{name}, {post_merge:?}");
            assert_unsettled(&world, &run, &case);
            assert_eq!(kinds(&run.events), ["ALLOWED", "BLOCKED"], "{case}");
            let result = &run.events[1];
            assert!(refs(result).contains(&name.to_owned()), "{case}");
            let id = result.external_operation_id.as_deref();
            assert_eq!(id, Some("fake-merge-1"), "{case}");
            let written = format!("{:?}", result.decision);
            assert!(written.contains("needs reconciling"), "{written}");
        }
    }
}

/// A success counts only under the grant it was sent with, as in `reconcile`.
#[test]
fn s_da_04_1_grant_changed_after_dispatch_reconciles() {
    type Change = fn(&World);
    let rows: [(&str, Change); 3] = [
        ("revoked", |w| lock(&w.registry).revoke("grant-1").unwrap()),
        ("reissued", |w| {
            lock(&w.registry).register_verified(grant(2)).unwrap()
        }),
        ("unreadable", |w| lock(&w.registry).set_unavailable(true)),
    ];
    for (case, change) in rows {
        let world = World::new();
        let run = world.run_then(|| change(&world));
        assert_unsettled(&world, &run, case);
        assert_eq!(world.record().unwrap().grant_version, 1, "{case}");
        assert_eq!(kinds(&run.events), ["ALLOWED", "RECONCILE"], "{case}");
    }
}

/// Anyone can hand in an `ALLOWED`, so executing looks at the text as well.
#[test]
fn s_p3_02_6_credential_like_text_is_neither_sent_nor_recorded() {
    let mut world = World::new();
    let mut granted = grant(2);
    granted.grant_id = "grant-2".into();
    granted.target = SECRET.into();
    lock(&world.registry).register_verified(granted).unwrap();
    world.request.target = SECRET.into();
    world.answers([
        Ok(status(|p| p.target = Some(SECRET.into()))),
        Ok(merged(|_| ())),
    ]);
    let run = world.run();
    assert!(matches!(run.outcome, Err(Refusal::Denied(_))));
    assert_eq!(world.calls(), []);
    assert_eq!(run.events.len(), 1);
    assert_eq!(kind(&run.events[0].decision), "DENIED");
    let written = format!("{:?}", run.events[0].to_fields());
    assert!(
        written.contains("withheld") && !written.contains("FAKE"),
        "{written}"
    );
    assert!(lock(&world.store.0).records.is_empty());
}
