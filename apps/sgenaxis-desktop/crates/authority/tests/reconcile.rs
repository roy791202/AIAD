//! `app::reconcile` with fake ports: nothing here reaches a real platform. Operations are
//! sent through `app::execute`. The store is a stub of its own, since the adapter comes
//! with PD-DA-IDEMPOTENCY-01.
mod support;

use eluslot_authority::adapters::certification_fake::FakeCertification;
use eluslot_authority::adapters::clock_fixed::FixedClock;
use eluslot_authority::adapters::identity_mock::MockIdentity;
use eluslot_authority::adapters::merge_fake::{FakeMergeExecutor, MergeAnswer};
use eluslot_authority::adapters::platform_fake::{FakePlatformStatus, PlatformAnswer};
use eluslot_authority::adapters::policy_fake::FakePolicy;
use eluslot_authority::adapters::registry_mem::InMemoryRegistry;
use eluslot_authority::app::evaluate::EvaluatePorts;
use eluslot_authority::app::execute::{execute, ExecutePorts};
use eluslot_authority::app::reconcile::{reconcile, ReconcilePorts};
use eluslot_authority::core::contracts::*;
use eluslot_authority::ports::*;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex, MutexGuard, PoisonError};
use support::{qualified_merge_snapshot, HEAD};

/// Looks like a token; must never come out anywhere.
const SECRET: &str = "ghp_FAKE0SECRET0FOR0TESTS";
const OTHER_HEAD: &str = "2222222222222222222222222222222222222222";
const MERGE_SHA: &str = "3333333333333333333333333333333333333333";
const DIGEST: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

/// When the sample snapshot was taken.
const NOW: &str = "2026-12-15T00:00:00Z";

/// Settled by the first event after those of `World::sent`.
fn settled(outcome: ExecutorOutcome) -> OperationState {
    settled_by(outcome, "decision-3")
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

type Outcome = Result<ExecutorOutcome, Refusal>;
/// What was called, in order, across the ports.
type Log = Arc<Mutex<Vec<String>>>;

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

fn unavailable<T>() -> Result<T, PortError> {
    Err(PortError::Unavailable(SECRET.into()))
}

// --- Ports ---------------------------------------------------------------------------

/// Keeps what a real store would accept.
struct Audit<'a> {
    world: &'a World,
}

impl AuditStorePort for Audit<'_> {
    fn next_decision_id(&mut self) -> Result<String, PortError> {
        let before = self.world.audit_ids.fetch_add(1, Ordering::Relaxed);
        Ok(format!("decision-{}", before + 1))
    }
    fn append(&mut self, event: &AuditEvent) -> Result<(), PortError> {
        let world = self.world;
        if world.audit_fails {
            lock(&world.log).push("audit fails".into());
            return unavailable();
        }
        assert_eq!(event.validate(), Ok(()), "{event:?}");
        let written = format!("{:?}", event.to_fields());
        assert!(!written.contains(SECRET), "{written}");
        lock(&world.log).push(format!("audit {}", kind(&event.decision)));
        lock(&world.events).push(event.clone());
        if let Some(other) = world.settled_by_another.clone() {
            world.set_record(record(1, other));
        }
        Ok(())
    }
}

/// Keeps to the contract of the port; a step can be made to fail.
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
            return unavailable();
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

fn record(grant_version: u64, state: OperationState) -> OperationRecord {
    OperationRecord {
        grant_version,
        reserved_at: NOW.into(),
        state,
    }
}

#[derive(Clone, Default)]
struct SharedStore(Arc<Mutex<Store>>);

impl IdempotencyStorePort for SharedStore {
    fn state(&self, key: &OperationKey) -> Result<Option<OperationRecord>, PortError> {
        let store = lock(&self.0);
        store.step("state")?;
        Ok(store.records.get(key.as_str()).cloned())
    }
    fn reserve(
        &mut self,
        key: &OperationKey,
        version: u64,
        reserved_at: &str,
    ) -> Result<Option<OperationRecord>, PortError> {
        let mut store = lock(&self.0);
        store.step("reserve")?;
        if let Some(record) = store.records.get(key.as_str()) {
            return Ok(Some(record.clone()));
        }
        let mut reserved = record(version, OperationState::InFlight);
        reserved.reserved_at = reserved_at.into();
        store.records.insert(key.as_str().into(), reserved);
        Ok(None)
    }
    fn complete(
        &mut self,
        key: &OperationKey,
        version: u64,
        outcome: ExecutorOutcome,
        decision_id: &str,
    ) -> Result<(), PortError> {
        let mut store = lock(&self.0);
        store.step("complete")?;
        let record = store.in_flight_as(key, version)?;
        assert!(!decision_id.trim().is_empty());
        let is_result = matches!(
            outcome,
            ExecutorOutcome::CompleteAndTrigger | ExecutorOutcome::BlockDownstreamAndEscalate
        );
        assert!(is_result, "{outcome:?}");
        record.state = settled_by(outcome, decision_id);
        Ok(())
    }
    fn release(&mut self, key: &OperationKey, version: u64) -> Result<(), PortError> {
        let mut store = lock(&self.0);
        store.step("release")?;
        store.in_flight_as(key, version)?;
        store.records.remove(key.as_str());
        Ok(())
    }
    fn in_flight(&self) -> Result<Vec<(String, OperationRecord)>, PortError> {
        unreachable!("finding stuck operations is up to the caller")
    }
}

/// Lets both callers get as far as settling before either does.
struct Meeting<'a> {
    inner: SharedStore,
    before_complete: &'a Barrier,
}

impl IdempotencyStorePort for Meeting<'_> {
    fn state(&self, key: &OperationKey) -> Result<Option<OperationRecord>, PortError> {
        self.inner.state(key)
    }
    fn reserve(
        &mut self,
        _: &OperationKey,
        _: u64,
        _: &str,
    ) -> Result<Option<OperationRecord>, PortError> {
        unreachable!("reconciling sends nothing")
    }
    fn complete(
        &mut self,
        key: &OperationKey,
        version: u64,
        outcome: ExecutorOutcome,
        decision_id: &str,
    ) -> Result<(), PortError> {
        self.before_complete.wait();
        self.inner.complete(key, version, outcome, decision_id)
    }
    fn release(&mut self, _: &OperationKey, _: u64) -> Result<(), PortError> {
        unreachable!("reconciling gives nothing back")
    }
    fn in_flight(&self) -> Result<Vec<(String, OperationRecord)>, PortError> {
        unreachable!("finding stuck operations is up to the caller")
    }
}

/// Locks for one call at a time, so that others get in between.
struct Registry<'a>(&'a Mutex<InMemoryRegistry>);

impl RegistryPort for Registry<'_> {
    fn grant(&self, request: &AuthorityRequest) -> Result<Option<Grant>, PortError> {
        lock(self.0).grant(request)
    }
    fn register_verified(&mut self, _: Grant) -> Result<(), PortError> {
        unreachable!("nothing here may issue a grant")
    }
    fn revoke(&mut self, _: &str) -> Result<(), PortError> {
        unreachable!("nothing here may revoke a grant")
    }
}

/// Does something while the platform is being asked, then gives this answer.
struct During<'a> {
    answer: PlatformAnswer,
    act: &'a dyn Fn(),
}

impl PlatformStatusPort for During<'_> {
    fn status(&self, _: &AuthorityRequest) -> PlatformAnswer {
        (self.act)();
        self.answer.clone()
    }
}

/// The ports of a world that are made for one call.
struct Evidence<'a> {
    world: &'a World,
    registry: Registry<'a>,
    certification: FakeCertification,
    audit: Audit<'a>,
}

impl<'a> Evidence<'a> {
    fn of(world: &'a World) -> Self {
        Evidence {
            world,
            registry: Registry(&world.registry),
            certification: FakeCertification::new(world.certification),
            audit: Audit { world },
        }
    }
    fn ports<'b>(&'b mut self, platform: &'b dyn PlatformStatusPort) -> EvaluatePorts<'b> {
        EvaluatePorts {
            registry: &self.registry,
            identity: &self.world.identity,
            certification: &self.certification,
            clock: &self.world.clock,
            policy: &self.world.policy,
            platform,
            audit: &mut self.audit,
        }
    }
}

// --- World ---------------------------------------------------------------------------

struct World {
    request: AuthorityRequest,
    registry: Mutex<InMemoryRegistry>,
    identity: MockIdentity,
    certification: CertificationStatus,
    clock: FixedClock,
    policy: FakePolicy,
    platform: FakePlatformStatus,
    executor: Mutex<FakeMergeExecutor>,
    store: SharedStore,
    events: Mutex<Vec<AuditEvent>>,
    audit_ids: AtomicUsize,
    audit_fails: bool,
    /// Another one settles the operation like this right after an event is appended.
    settled_by_another: Option<OperationState>,
    log: Log,
}

fn grant(id: &str, version: u64) -> Grant {
    let mut grant = qualified_merge_snapshot().grant.unwrap();
    grant.grant_id = id.into();
    grant.approval_ref = SECRET.into();
    grant.version = version;
    grant
}

fn status(change: impl FnOnce(&mut PlatformStatus)) -> PlatformStatus {
    let mut status = qualified_merge_snapshot().platform.unwrap();
    change(&mut status);
    status
}

/// Merged, and the check afterwards has passed.
fn merged(change: impl FnOnce(&mut PlatformStatus)) -> PlatformStatus {
    status(|p| {
        p.remote = applied(MERGE_SHA, "develop");
        p.post_merge = GateState::Passed;
        change(p);
    })
}

fn checked(post_merge: GateState) -> PlatformStatus {
    merged(|p| p.post_merge = post_merge)
}

fn rejected() -> PlatformStatus {
    status(|p| p.protection.state = GateState::Failed)
}

fn applied(result_ref: &str, target: &str) -> RemoteState {
    RemoteState::Applied {
        external_operation_id: "platform-1".into(),
        result_ref: result_ref.into(),
        target: target.into(),
    }
}

impl World {
    /// Grant 1 is in force and nothing was sent.
    fn new() -> World {
        let sample = qualified_merge_snapshot();
        let identity = || {
            MockIdentity::default()
                .with_issuer("owner")
                .with_approval("owner", SECRET)
        };
        let mut registry = InMemoryRegistry::new(Arc::new(identity()));
        registry.register_verified(grant("grant-1", 1)).unwrap();
        let policy = FakePolicy::new("", "");
        policy.set_answer(Ok(sample.policy.unwrap()));
        let log = Log::default();
        let store = SharedStore::default();
        lock(&store.0).log = log.clone();
        World {
            request: sample.request,
            registry: Mutex::new(registry),
            identity: identity(),
            certification: sample.certification.unwrap(),
            clock: FixedClock::new(sample.now.unwrap()),
            policy,
            platform: FakePlatformStatus::new(sample.platform.unwrap()),
            executor: Mutex::new(FakeMergeExecutor::new(HEAD)),
            store,
            events: Mutex::default(),
            audit_ids: AtomicUsize::new(0),
            audit_fails: false,
            settled_by_another: None,
            log,
        }
    }

    /// The merge was sent under grant 1 and the executor gave no answer. From now on the
    /// platform answers as given.
    fn sent(platform: PlatformAnswer) -> World {
        let world = World::new();
        lock(&world.executor).set_answer(MergeAnswer::UnavailableMerged);
        assert_eq!(world.execute(), Ok(ExecutorOutcome::Reconcile));
        world.platform.set_answers(vec![platform]);
        world.forget();
        world
    }

    /// Leaves only what is called and recorded from now on.
    fn forget(&self) {
        lock(&self.log).clear();
        lock(&self.events).clear();
    }

    fn execute(&self) -> Outcome {
        let decision = Decision::Allowed(Rationale {
            reason: "asked for".into(),
            evidence_refs: vec!["sample".into()],
        });
        let mut executor = lock(&self.executor);
        let mut evidence = Evidence::of(self);
        let mut ports = ExecutePorts {
            evidence: evidence.ports(&self.platform),
            idempotency: &mut self.store.clone(),
            merge: &mut *executor,
            publish: None,
        };
        execute(&mut ports, &self.request, &decision)
    }

    fn reconcile(&self) -> Outcome {
        self.reconcile_with(&self.platform)
    }

    fn reconcile_with(&self, platform: &dyn PlatformStatusPort) -> Outcome {
        let mut evidence = Evidence::of(self);
        let mut ports = ReconcilePorts {
            evidence: evidence.ports(platform),
            idempotency: &mut self.store.clone(),
        };
        let outcome = reconcile(&mut ports, &self.request);
        assert!(!format!("{outcome:?}").contains(SECRET), "{outcome:?}");
        outcome
    }

    fn revoke(&self, id: &str) {
        lock(&self.registry).revoke(id).unwrap();
    }

    fn issue(&self, id: &str, version: u64) {
        let grant = grant(id, version);
        lock(&self.registry).register_verified(grant).unwrap();
    }

    fn key(&self) -> OperationKey {
        OperationKey::for_request(&self.request)
    }

    fn record(&self) -> Option<OperationRecord> {
        let store = lock(&self.store.0);
        store.records.get(self.key().as_str()).cloned()
    }

    fn set_record(&self, record: OperationRecord) {
        let mut store = lock(&self.store.0);
        store.records.insert(self.key().as_str().into(), record);
    }

    fn log(&self) -> Vec<String> {
        lock(&self.log).clone()
    }

    fn events(&self) -> Vec<AuditEvent> {
        lock(&self.events).clone()
    }

    fn sends(&self) -> usize {
        lock(&self.executor).calls().len()
    }

    /// `RECONCILE`: looked and recorded, nothing settled, given back or sent.
    #[track_caller]
    fn assert_stays_open(&self, outcome: &Outcome, case: &str) {
        assert_eq!(*outcome, Ok(ExecutorOutcome::Reconcile), "{case}");
        self.assert_untouched(case);
        assert_eq!(self.log(), ["state", "state", "audit RECONCILE"], "{case}");
    }

    #[track_caller]
    fn assert_untouched(&self, case: &str) {
        let in_flight = record(1, OperationState::InFlight);
        assert_eq!(self.record(), Some(in_flight), "{case}");
        assert_eq!(self.sends(), 1, "{case}");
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

fn rationale(event: &AuditEvent) -> &Rationale {
    match &event.decision {
        Decision::Allowed(r)
        | Decision::Denied(r)
        | Decision::Wait(r)
        | Decision::Blocked(r)
        | Decision::Reconcile(r) => r,
    }
}

fn has_ref(event: &AuditEvent, name: &str) -> bool {
    rationale(event).evidence_refs.iter().any(|r| r == name)
}

fn refusal(outcome: &Outcome) -> &'static str {
    match outcome {
        Err(refusal) => kind(&Decision::from(refusal.clone())),
        Ok(outcome) => panic!("not refused: {outcome:?}"),
    }
}

/// How a settled record shows in the audit: the decision and how its reason begins.
fn recorded_as(record: Option<OperationRecord>) -> (&'static str, &'static str) {
    match record.map(|r| r.state) {
        Some(OperationState::Completed {
            outcome: ExecutorOutcome::CompleteAndTrigger,
            ..
        }) => ("ALLOWED", "COMPLETE_AND_TRIGGER"),
        Some(OperationState::Completed {
            outcome: ExecutorOutcome::BlockDownstreamAndEscalate,
            ..
        }) => ("BLOCKED", "BLOCK_DOWNSTREAM_AND_ESCALATE"),
        other => panic!("not settled: {other:?}"),
    }
}

/// Whether this is the event that the record names. That one has to say the same result.
#[track_caller]
fn counts(event: &AuditEvent, record: &Option<OperationRecord>) -> bool {
    let Some(OperationState::Completed { decision_id, .. }) = record.as_ref().map(|r| &r.state)
    else {
        panic!("not settled: {record:?}");
    };
    if *decision_id != event.decision_id {
        return false;
    }
    let (decision, reason) = recorded_as(record.clone());
    assert_eq!(kind(&event.decision), decision, "{event:?}");
    assert!(rationale(event).reason.starts_with(reason), "{event:?}");
    true
}

// --- S-DA-06-1 -----------------------------------------------------------------------

#[test]
fn s_da_06_1_revoke_before_commit_denies() {
    let world = World::new();
    world.revoke("grant-1");
    assert_eq!(refusal(&world.execute()), "DENIED");
    assert_eq!((world.sends(), world.record()), (0, None));
    // So there is nothing to reconcile either.
    assert_eq!(refusal(&world.reconcile()), "BLOCKED");
    assert_eq!((world.sends(), world.record()), (0, None));
}

// --- S-DA-06-2 -----------------------------------------------------------------------

#[test]
fn s_da_06_2_revoke_after_dispatch_reconciles() {
    let world = World::sent(Ok(merged(|_| ())));
    world.revoke("grant-1");
    let asked = world.platform.calls().len();
    for turn in 1..=3 {
        world.forget();
        let outcome = world.reconcile();
        world.assert_stays_open(&outcome, "revoked");
        // The state of the pull request itself, asked for once each time.
        let calls = world.platform.calls();
        assert_eq!(calls.len(), asked + turn);
        assert_eq!(calls.last(), Some(&world.request));
        let event = &world.events()[0];
        assert!(has_ref(event, "remote:applied"), "{event:?}");
        let reason = rationale(event).reason.to_lowercase();
        for promise in ["undo", "undone", "roll", "revert", "retry"] {
            assert!(!reason.contains(promise), "{reason}");
        }
    }
}

#[test]
fn s_da_06_2_reconcile_settles_known_results() {
    for (post_merge, outcome, state, again) in [
        (
            GateState::Passed,
            ExecutorOutcome::CompleteAndTrigger,
            completed(),
            ExecutorOutcome::NoDuplicateEffect,
        ),
        (
            GateState::Failed,
            ExecutorOutcome::BlockDownstreamAndEscalate,
            escalated(),
            ExecutorOutcome::BlockDownstreamAndEscalate,
        ),
    ] {
        let world = World::sent(Ok(checked(post_merge)));
        assert_eq!(world.reconcile(), Ok(outcome));
        assert_eq!(world.record(), Some(record(1, state)));
        // Recorded before it is settled.
        let (decision, _) = recorded_as(world.record());
        let audit = format!("audit {decision}");
        assert_eq!(world.log(), ["state", "state", audit.as_str(), "complete"]);
        let event = &world.events()[0];
        assert!(counts(event, &world.record()));
        assert_eq!(event.operation_key, world.key());
        assert_eq!(event.external_operation_id.as_deref(), Some("platform-1"));

        // Settled for good: only the record is read, and nobody sends it again.
        for run in [World::reconcile, World::execute] {
            world.forget();
            assert_eq!(run(&world), Ok(again));
            assert_eq!(world.log(), ["state"]);
        }
        assert_eq!(world.sends(), 1);
    }
}

#[test]
fn s_da_06_2_new_grant_id_does_not_settle() {
    let world = World::sent(Ok(merged(|_| ())));
    world.revoke("grant-1");
    world.issue("grant-2", 2);
    let outcome = world.reconcile();
    world.assert_stays_open(&outcome, "another grant");
}

#[test]
fn s_da_06_2_reissued_grant_does_not_settle() {
    let world = World::sent(Ok(merged(|_| ())));
    world.issue("grant-1", 2);
    let outcome = world.reconcile();
    world.assert_stays_open(&outcome, "reissued");
}

#[test]
fn s_da_06_2_unreadable_or_other_grant_does_not_settle() {
    let world = World::sent(Ok(merged(|_| ())));
    lock(&world.registry).set_unavailable(true);
    let outcome = world.reconcile();
    world.assert_stays_open(&outcome, "registry unreadable");

    // The key does not name the subject, but only the one that was granted can settle it.
    let mut world = World::sent(Ok(merged(|_| ())));
    world.request.subject = "agent-y".into();
    let outcome = world.reconcile();
    world.assert_stays_open(&outcome, "another subject");
}

#[test]
fn s_da_06_2_published_digest_must_be_the_requested_one() {
    for (digest, outcome, state) in [
        (
            DIGEST.to_owned(),
            ExecutorOutcome::CompleteAndTrigger,
            settled_by(ExecutorOutcome::CompleteAndTrigger, "decision-1"),
        ),
        (
            "d".repeat(64),
            ExecutorOutcome::Reconcile,
            OperationState::InFlight,
        ),
    ] {
        let mut world = World::new();
        world.request = AuthorityRequest {
            action: Action::AssetPublish,
            resource: "asset-1".into(),
            target: "beta".into(),
            pr_number: None,
            head_sha: None,
            asset: Some(AssetVersion {
                version: "1.2.0".into(),
                digest: DIGEST.into(),
            }),
            ..world.request
        };
        let grant = Grant {
            action: "asset.publish".into(),
            resource: "asset-1".into(),
            target: "beta".into(),
            ..grant("grant-9", 1)
        };
        lock(&world.registry).register_verified(grant).unwrap();
        world.set_record(record(1, OperationState::InFlight));
        world.platform.set_status(merged(|p| {
            p.remote = applied(&digest, "beta");
            p.head_sha = None;
        }));
        assert_eq!(world.reconcile(), Ok(outcome));
        assert_eq!(world.record(), Some(record(1, state)));
    }
}

// --- S-DA-06-3 -----------------------------------------------------------------------

#[test]
fn s_da_06_3_ambiguous_remote_reconciles() {
    let rows = [
        (
            "remote unknown",
            merged(|p| p.remote = RemoteState::Unknown),
        ),
        (
            "unknown, and the check failed",
            merged(|p| {
                p.remote = RemoteState::Unknown;
                p.post_merge = GateState::Failed;
            }),
        ),
        ("check pending", checked(GateState::Pending)),
        ("check unknown", checked(GateState::Unknown)),
        (
            "another target",
            merged(|p| p.remote = applied(MERGE_SHA, "main")),
        ),
        (
            "another target, and the check failed",
            merged(|p| {
                p.remote = applied(MERGE_SHA, "main");
                p.post_merge = GateState::Failed;
            }),
        ),
        (
            "another head",
            merged(|p| p.head_sha = Some(OTHER_HEAD.into())),
        ),
        ("no head", merged(|p| p.head_sha = None)),
        (
            "merged without a commit",
            merged(|p| p.remote = applied(" ", "develop")),
        ),
    ];
    for (case, answer) in rows {
        let world = World::sent(Ok(answer));
        let outcome = world.reconcile();
        world.assert_stays_open(&outcome, case);
    }
}

#[test]
fn s_da_06_3_not_applied_stays_in_flight() {
    let rows: [(&str, PlatformAnswer, &str); 3] = [
        ("not applied", Ok(status(|_| ())), "remote:not_applied"),
        (
            "not applied, yet checked",
            Ok(merged(|p| p.remote = RemoteState::NotApplied)),
            "remote:not_applied",
        ),
        ("unreadable", unavailable(), "missing:platform"),
    ];
    for (case, answer, evidence) in rows {
        let world = World::sent(answer);
        let outcome = world.reconcile();
        world.assert_stays_open(&outcome, case);
        assert!(has_ref(&world.events()[0], evidence), "{case}");

        // It may still arrive, and then it is settled.
        world.platform.set_status(merged(|_| ()));
        assert_eq!(world.reconcile(), Ok(ExecutorOutcome::CompleteAndTrigger));
    }
}

#[test]
fn s_da_06_3_reconcile_refuses_unknown_operation() {
    for platform in [status(|_| ()), merged(|_| ())] {
        let world = World::new();
        world.platform.set_status(platform);
        assert_eq!(refusal(&world.reconcile()), "BLOCKED");
        assert_eq!((world.sends(), world.record()), (0, None));
        assert_eq!(world.log(), ["state"]);
    }
}

#[test]
fn s_da_06_3_the_record_decides() {
    for (state, expected) in [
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
        // Whatever the platform says by now.
        for platform in [merged(|_| ()), checked(GateState::Failed), status(|_| ())] {
            let world = World::sent(Ok(platform));
            world.set_record(record(1, state.clone()));
            assert_eq!(world.reconcile(), Ok(expected), "{state:?}");
            assert_eq!(world.log(), ["state"], "{state:?}");
            assert_eq!(world.record(), Some(record(1, state.clone())));
        }
    }
    let world = World::sent(Ok(merged(|_| ())));
    lock(&world.store.0).fail = Some("state");
    assert_eq!(world.reconcile(), Ok(ExecutorOutcome::Reconcile));
    assert_eq!(world.log(), ["state"]);
    world.assert_untouched("record unreadable");
}

/// The key leaves out what does not belong to the action, so such a request would find
/// the record of an operation that it does not describe.
#[test]
fn s_da_06_3_mixed_request_is_not_the_recorded_operation() {
    let asset = AssetVersion {
        version: "1.2.0".into(),
        digest: DIGEST.into(),
    };
    for state in [OperationState::InFlight, completed()] {
        let mut world = World::sent(Ok(merged(|_| ())));
        world.set_record(record(1, state.clone()));
        world.request.asset = Some(asset.clone());
        assert_eq!(world.key(), World::new().key());
        assert_eq!(refusal(&world.reconcile()), "BLOCKED");
        assert_eq!(world.record(), Some(record(1, state)));
    }
    for (pr_number, head_sha) in [(Some(7), None), (None, Some(HEAD.to_owned()))] {
        let mut world = World::new();
        world.request.action = Action::AssetPublish;
        world.request.asset = Some(asset.clone());
        world.request.pr_number = pr_number;
        world.request.head_sha = head_sha;
        world.set_record(record(1, completed()));
        assert_eq!(refusal(&world.reconcile()), "BLOCKED");
    }
}

/// Whoever settles it leaves its own event in the record, sent by `execute` or found later by
/// `reconcile`; a try that did not settle it is not named.
#[test]
fn s_da_05_3_completed_record_names_its_audit() {
    for (post_merge, outcome) in [
        (GateState::Passed, ExecutorOutcome::CompleteAndTrigger),
        (
            GateState::Failed,
            ExecutorOutcome::BlockDownstreamAndEscalate,
        ),
    ] {
        let applied = |p: &mut PlatformStatus| {
            // The commit that the fake executor reports for its first merge.
            p.remote = applied("0000000000000000000000000000000000000001", "develop");
            p.post_merge = post_merge;
        };
        for is_interrupted in [false, true] {
            let case = format!("{outcome:?}, interrupted: {is_interrupted}");
            let world = World::new();
            let answers = vec![Ok(status(|_| ())), Ok(merged(applied))];
            world.platform.set_answers(answers);
            if is_interrupted {
                lock(&world.store.0).fail = Some("complete");
                let open = Ok(ExecutorOutcome::Reconcile);
                assert_eq!(world.execute(), open, "{case}");
                world.assert_untouched(&case);
                assert_eq!(world.reconcile(), open, "{case}");
                world.assert_untouched(&case);
                lock(&world.store.0).fail = None;
                assert_eq!(world.reconcile(), Ok(outcome), "{case}");
            } else {
                assert_eq!(world.execute(), Ok(outcome), "{case}");
            }
            let events = world.events();
            assert_eq!(events.len(), if is_interrupted { 4 } else { 2 }, "{case}");
            let last = events.last().unwrap();
            let state = settled_by(outcome, &last.decision_id);
            assert_eq!(world.record(), Some(record(1, state)), "{case}");
            let named = events.iter().filter(|e| counts(e, &world.record())).count();
            assert_eq!(named, 1, "{case}");
        }
    }
}

/// Two that were told different things at once: the record and the event it names agree,
/// and the other event counts for nothing.
#[test]
fn s_da_06_3_only_the_named_audit_counts() {
    for _ in 0..100 {
        let world = World::sent(Ok(status(|_| ())));
        // Both have found it in flight, and then both have recorded their result.
        let (found, recorded) = (Barrier::new(2), Barrier::new(2));
        let one = |post_merge| {
            let wait = || {
                found.wait();
            };
            let mut store = Meeting {
                inner: world.store.clone(),
                before_complete: &recorded,
            };
            let platform = During {
                answer: Ok(checked(post_merge)),
                act: &wait,
            };
            let mut evidence = Evidence::of(&world);
            let mut ports = ReconcilePorts {
                evidence: evidence.ports(&platform),
                idempotency: &mut store,
            };
            reconcile(&mut ports, &world.request).unwrap()
        };
        let outcomes = std::thread::scope(|scope| {
            let one = &one;
            let threads = [GateState::Passed, GateState::Failed]
                .map(|answer| scope.spawn(move || one(answer)));
            threads.map(|thread| thread.join().unwrap())
        });
        let (events, record) = (world.events(), world.record());
        assert_eq!(events.len(), 2);
        assert_ne!(kind(&events[0].decision), kind(&events[1].decision));
        let named = events.iter().filter(|e| counts(e, &record)).count();
        assert_eq!(named, 1, "{events:?}, {record:?}");
        let open = outcomes
            .iter()
            .filter(|o| **o == ExecutorOutcome::Reconcile);
        assert_eq!(open.count(), 1, "{outcomes:?}");
    }
}

/// Stopped after the audit and before the record: the next one comes to the same result.
#[test]
fn s_da_06_3_an_interrupted_reconcile_can_be_repeated() {
    for (post_merge, outcome) in [
        (GateState::Passed, ExecutorOutcome::CompleteAndTrigger),
        (
            GateState::Failed,
            ExecutorOutcome::BlockDownstreamAndEscalate,
        ),
    ] {
        let world = World::sent(Ok(checked(post_merge)));
        lock(&world.store.0).fail = Some("complete");
        assert_eq!(world.reconcile(), Ok(ExecutorOutcome::Reconcile));
        world.assert_untouched("interrupted");

        lock(&world.store.0).fail = None;
        assert_eq!(world.reconcile(), Ok(outcome));
        // The audit may say it twice, but never leaves it out, and the record names the later.
        let events = world.events();
        let state = settled_by(outcome, &events[1].decision_id);
        assert_eq!(world.record(), Some(record(1, state)));
        assert_ne!(events[0].decision_id, events[1].decision_id);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].decision, events[1].decision);
        assert_eq!(events[0].operation_key, events[1].operation_key);

        let _ = world.reconcile();
        assert_eq!(world.events().len(), 2, "nothing more once it is settled");
    }
}

/// Another one settles it while this one asks the platform.
#[test]
fn s_da_06_3_settled_meanwhile_is_not_recorded_again() {
    let meanwhile = |now: Option<OperationRecord>| {
        let world = World::sent(Ok(merged(|_| ())));
        let change = || {
            let mut store = lock(&world.store.0);
            store.records.remove(world.key().as_str());
            if let Some(now) = now.clone() {
                store.records.insert(world.key().as_str().into(), now);
            }
        };
        let outcome = world.reconcile_with(&During {
            answer: Ok(merged(|_| ())),
            act: &change,
        });
        assert_eq!(world.log(), ["state", "state"], "{now:?}");
        assert_eq!(world.record(), now);
        outcome
    };
    assert_eq!(
        meanwhile(Some(record(1, completed()))),
        Ok(ExecutorOutcome::NoDuplicateEffect)
    );
    // This one was told of a success, but the result on record stands.
    assert_eq!(
        meanwhile(Some(record(1, escalated()))),
        Ok(ExecutorOutcome::BlockDownstreamAndEscalate)
    );
    // Refused by the executor after all, and then perhaps sent anew: what the platform
    // said is not about that one.
    assert_eq!(refusal(&meanwhile(None)), "BLOCKED");
    assert_eq!(
        meanwhile(Some(record(2, OperationState::InFlight))),
        Ok(ExecutorOutcome::Reconcile)
    );
}

/// Another one settles it between the audit and the record of this one. Whoever fails to
/// settle it does not report a conclusion of its own, and the record tells which counts.
#[test]
fn s_da_06_3_only_the_one_that_settles_reports_its_result() {
    for own in [GateState::Passed, GateState::Failed] {
        for other in [
            ExecutorOutcome::CompleteAndTrigger,
            ExecutorOutcome::BlockDownstreamAndEscalate,
        ] {
            let case = format!("{own:?}, {other:?}");
            let other = settled_by(other, "decision-of-another");
            let mut world = World::sent(Ok(checked(own)));
            world.settled_by_another = Some(other.clone());
            assert_eq!(world.reconcile(), Ok(ExecutorOutcome::Reconcile), "{case}");
            assert_eq!(world.record(), Some(record(1, other)), "{case}");
            // Even where it comes to the same result, its own event is not the one.
            let events = world.events();
            assert_eq!(events.len(), 1, "{case}");
            assert!(!counts(&events[0], &world.record()), "{case}");
        }
    }
}

/// The two may have been told different things.
#[test]
fn s_da_06_3_two_at_the_same_time_settle_once() {
    let told = [
        [GateState::Passed, GateState::Passed],
        [GateState::Failed, GateState::Failed],
        [GateState::Passed, GateState::Failed],
    ];
    for answers in told {
        for _ in 0..50 {
            let world = World::sent(Ok(status(|_| ())));
            // Both have found it in flight before either goes on.
            let meet = Barrier::new(2);
            let one = |post_merge| {
                let wait = || {
                    meet.wait();
                };
                world.reconcile_with(&During {
                    answer: Ok(checked(post_merge)),
                    act: &wait,
                })
            };
            let outcomes = std::thread::scope(|scope| {
                let one = &one;
                let threads = answers.map(|answer| scope.spawn(move || one(answer)));
                threads.map(|thread| thread.join().unwrap().unwrap())
            });
            let (settled, later) = match recorded_as(world.record()) {
                ("ALLOWED", _) => (
                    ExecutorOutcome::CompleteAndTrigger,
                    ExecutorOutcome::NoDuplicateEffect,
                ),
                _ => (
                    ExecutorOutcome::BlockDownstreamAndEscalate,
                    ExecutorOutcome::BlockDownstreamAndEscalate,
                ),
            };
            // One settles it. The other gets that result from the record, or RECONCILE.
            assert!(
                outcomes == [settled, later]
                    || outcomes == [later, settled]
                    || outcomes == [settled, ExecutorOutcome::Reconcile]
                    || outcomes == [ExecutorOutcome::Reconcile, settled],
                "{outcomes:?}, {:?}",
                world.record()
            );
            // The event that counts is in the audit, once, whatever else is.
            let (events, record) = (world.events(), world.record());
            let named = events.iter().filter(|e| counts(e, &record)).count();
            assert_eq!(named, 1, "{events:?}, {record:?}");
            assert!(events.iter().all(|e| e.operation_key == world.key()));
            assert_eq!(world.reconcile(), Ok(later));
            assert_eq!(world.sends(), 1);
        }
    }
}

// --- S-DA-06-4 -----------------------------------------------------------------------

#[test]
fn s_da_06_4_platform_reject_blocks_never_bypass() {
    // Before anything is sent.
    let world = World::new();
    world.platform.set_status(rejected());
    assert_eq!(refusal(&world.execute()), "BLOCKED");
    assert_eq!((world.sends(), world.record()), (0, None));

    // After it was sent: it may still arrive, so the record stays.
    let world = World::sent(Ok(rejected()));
    assert_eq!(refusal(&world.reconcile()), "BLOCKED");
    world.assert_untouched("rejected");
    assert_eq!(world.log(), ["state", "state", "audit BLOCKED"]);
    let event = &world.events()[0];
    assert!(has_ref(event, "protection:failed"), "{event:?}");

    // Only a clear rejection is one.
    for (state, remote) in [
        (GateState::Pending, RemoteState::NotApplied),
        (GateState::Unknown, RemoteState::NotApplied),
        (GateState::Failed, RemoteState::Unknown),
    ] {
        let world = World::sent(Ok(status(|p| {
            p.protection.state = state;
            p.remote = remote;
        })));
        let outcome = world.reconcile();
        world.assert_stays_open(&outcome, "no clear rejection");
    }
}

// --- S-DA-06-5 -----------------------------------------------------------------------

#[test]
fn s_da_06_5_post_merge_failure_blocks_downstream() {
    type Change = fn(&World);
    let rows: [(&str, Change); 4] = [
        ("in force", |_| ()),
        ("revoked", |w| w.revoke("grant-1")),
        ("reissued", |w| w.issue("grant-1", 2)),
        ("unreadable", |w| lock(&w.registry).set_unavailable(true)),
    ];
    // A failure is one, whatever became of the grant.
    for (case, change) in rows {
        let world = World::sent(Ok(checked(GateState::Failed)));
        change(&world);
        let escalate = Ok(ExecutorOutcome::BlockDownstreamAndEscalate);
        assert_eq!(world.reconcile(), escalate, "{case}");
        assert_eq!(world.record(), Some(record(1, escalated())), "{case}");
        let event = &world.events()[0];
        assert!(counts(event, &world.record()), "{case}");
        assert!(has_ref(event, "post_merge:failed"), "{case}");

        // Not even a later success or another grant takes it back: that needs an
        // authorization, and so an operation, of its own.
        world.platform.set_status(merged(|_| ()));
        lock(&world.registry).set_unavailable(false);
        world.issue("grant-1", 3);
        assert_eq!(world.reconcile(), escalate, "{case}");
        assert_eq!(world.execute(), escalate, "{case}");
        assert_eq!(world.sends(), 1, "{case}");
    }
}

/// Whatever the platform says about the commit: only the target has to be the right one.
#[test]
fn s_da_06_5_failure_counts_without_the_head_or_the_commit() {
    type Change = fn(&mut PlatformStatus);
    let rows: [(&str, Change); 4] = [
        ("another head", |p| p.head_sha = Some(OTHER_HEAD.into())),
        ("no head", |p| p.head_sha = None),
        ("no commit", |p| p.remote = applied("", "develop")),
        ("neither", |p| {
            p.head_sha = None;
            p.remote = applied(" ", "develop");
        }),
    ];
    for (case, change) in rows {
        let world = World::sent(Ok(merged(|p| {
            p.post_merge = GateState::Failed;
            change(p);
        })));
        let escalate = Ok(ExecutorOutcome::BlockDownstreamAndEscalate);
        assert_eq!(world.reconcile(), escalate, "{case}");
        assert_eq!(world.record(), Some(record(1, escalated())), "{case}");
        let steps = ["state", "state", "audit BLOCKED", "complete"];
        assert_eq!(world.log(), steps, "{case}");
        let event = &world.events()[0];
        assert!(counts(event, &world.record()), "{case}");
        assert_eq!(world.execute(), escalate, "{case}");
        assert_eq!(world.sends(), 1, "{case}");
    }
}

// --- S-DA-06-6 -----------------------------------------------------------------------

#[test]
fn s_da_06_6_no_unauthorized_remote_side_effect() {
    let answers: [PlatformAnswer; 6] = [
        Ok(merged(|_| ())),
        Ok(checked(GateState::Failed)),
        Ok(merged(|p| p.remote = RemoteState::Unknown)),
        Ok(status(|_| ())),
        Ok(rejected()),
        unavailable(),
    ];
    for answer in answers {
        for revoked in [false, true] {
            let world = World::sent(answer.clone());
            if revoked {
                world.revoke("grant-1");
            }
            for _ in 0..2 {
                let _ = world.reconcile();
                let _ = world.execute();
            }
            // Sent once, at the very start, and never again nor given back for it.
            assert_eq!(world.sends(), 1, "{answer:?}");
            let log = world.log();
            let forbidden = |step: &String| step == "reserve" || step == "release";
            assert!(!log.iter().any(forbidden), "{log:?}");
        }
    }
}

/// Only a clear refusal by the executor gives the operation back.
#[test]
fn s_da_06_6_only_a_refusal_by_the_executor_releases() {
    let world = World::new();
    lock(&world.executor).set_answer(MergeAnswer::Reject);
    assert_eq!(refusal(&world.execute()), "BLOCKED");
    assert_eq!(world.record(), None);
    assert!(world.log().contains(&"release".to_owned()));
    assert_eq!(refusal(&world.reconcile()), "BLOCKED");
}

// --- S-DA-06-7 -----------------------------------------------------------------------

#[test]
fn s_da_06_7_reconcile_failure_audit_no_secret() {
    let rows: [(PlatformAnswer, &str); 5] = [
        (Ok(merged(|_| ())), "ALLOWED"),
        (Ok(checked(GateState::Failed)), "BLOCKED"),
        (Ok(merged(|p| p.remote = RemoteState::Unknown)), "RECONCILE"),
        (Ok(rejected()), "BLOCKED"),
        (unavailable(), "RECONCILE"),
    ];
    for (answer, decision) in rows {
        let world = World::sent(answer);
        let _ = world.reconcile();
        let events = world.events();
        assert_eq!(events.len(), 1);
        assert_eq!(kind(&events[0].decision), decision);
        assert_eq!(events[0].grant_id.as_deref(), Some("grant-1"));
        // `Audit` looks for the approval in every event; here also for its name.
        let written = format!("{:?}", events[0].to_fields()).to_lowercase();
        for word in ["token", "credential", "approval_ref", "secret"] {
            assert!(!written.contains(word), "{word}: {written}");
        }
    }
    // An ID that cannot be read must not cost the record.
    let world = World::sent(Ok(merged(|p| {
        p.remote = RemoteState::Applied {
            external_operation_id: "\u{200b}".into(),
            result_ref: MERGE_SHA.into(),
            target: "develop".into(),
        };
    })));
    assert_eq!(world.reconcile(), Ok(ExecutorOutcome::CompleteAndTrigger));
    assert_eq!(world.events()[0].external_operation_id, None);
}

/// Neither may read as more certain than it was.
#[test]
fn s_da_06_7_audit_names_the_remote_state_and_the_check() {
    let unknown = |p: &mut PlatformStatus| p.remote = RemoteState::Unknown;
    for (answer, refs) in [
        (merged(unknown), ["remote:unknown", "post_merge:passed"]),
        (
            checked(GateState::Pending),
            ["remote:applied", "post_merge:pending"],
        ),
        (
            checked(GateState::Unknown),
            ["remote:applied", "post_merge:unknown"],
        ),
    ] {
        let world = World::sent(Ok(answer));
        let outcome = world.reconcile();
        world.assert_stays_open(&outcome, refs[1]);
        assert_eq!(rationale(&world.events()[0]).evidence_refs, refs);
    }
}

/// Without a real time or policy to record, no result is final, not even a known failure.
#[test]
fn s_da_06_7_placeholder_evidence_never_completes() {
    type Loss = fn(&World);
    let rows: [(&str, Loss); 2] = [
        ("missing:clock", |w| w.clock.set_unavailable(true)),
        ("missing:policy", |w| w.policy.set_answer(unavailable())),
    ];
    for (name, lose) in rows {
        for post_merge in [GateState::Passed, GateState::Failed] {
            let case = format!("{name}, {post_merge:?}");
            let world = World::sent(Ok(checked(post_merge)));
            lose(&world);
            assert_eq!(world.reconcile(), Ok(ExecutorOutcome::Reconcile), "{case}");
            world.assert_untouched(&case);
            assert_eq!(world.log(), ["state", "state", "audit BLOCKED"], "{case}");
            let event = &world.events()[0];
            assert!(has_ref(event, name), "{case}");
            let reason = &rationale(event).reason;
            assert!(reason.contains("needs reconciling"), "{reason}");
        }
    }
}

#[test]
fn s_da_06_7_nothing_is_settled_without_its_record() {
    for answer in [
        merged(|_| ()),
        checked(GateState::Failed),
        rejected(),
        status(|_| ()),
    ] {
        let mut world = World::sent(Ok(answer));
        world.audit_fails = true;
        assert_eq!(world.reconcile(), Ok(ExecutorOutcome::Reconcile));
        world.assert_untouched("audit fails");
        assert_eq!(world.log(), ["state", "state", "audit fails"]);
    }
}

/// Such an operation cannot have been sent by `execute`. If there is a record all the same,
/// it stays open for a person to look at, and the text is not written down.
#[test]
fn s_p3_02_6_credential_like_text_is_not_recorded_when_reconciling() {
    let mut world = World::new();
    world.platform.set_answers(vec![Ok(merged(|_| ()))]);
    world.request.resource = format!("example/{SECRET}");
    let open = record(1, OperationState::InFlight);
    world.set_record(open.clone());
    world.forget();
    assert_eq!(world.reconcile(), Ok(ExecutorOutcome::Reconcile));
    assert_eq!(world.record(), Some(open));
    let events = world.events();
    assert_eq!(events.len(), 1);
    let written = format!("{:?}", events[0].to_fields());
    assert!(
        written.contains("withheld") && !written.contains("FAKE"),
        "{written}"
    );
}
