//! `asset.publish` through `app::execute`, with fakes only. The steps are the ones of a
//! merge (`tests/execute_app.rs`); the store is a stub, as there.
mod support;

use eluslot_authority::adapters::certification_fake::FakeCertification;
use eluslot_authority::adapters::clock_fixed::FixedClock;
use eluslot_authority::adapters::identity_mock::MockIdentity;
use eluslot_authority::adapters::platform_fake::{FakePlatformStatus, PlatformAnswer};
use eluslot_authority::adapters::policy_fake::FakePolicy;
use eluslot_authority::adapters::publish_fake::{FakePublishExecutor, PublishAnswer, PublishCall};
use eluslot_authority::adapters::registry_mem::InMemoryRegistry;
use eluslot_authority::app::evaluate::{evaluate, EvaluatePorts};
use eluslot_authority::app::execute::{execute, ExecutePorts};
use eluslot_authority::core::contracts::*;
use eluslot_authority::core::evaluator::authorize;
use eluslot_authority::ports::*;
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::{Arc, Barrier, Mutex, MutexGuard, PoisonError};
use support::{qualified_publish_snapshot, ASSET_DIGEST, HEAD};

/// Looks like a token; must never come out anywhere.
const SECRET: &str = "ghp_FAKE0SECRET0FOR0TESTS";
const OTHER_DIGEST: &str =
    "sha256:dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";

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

/// `fails_from` is the first append that fails.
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

#[derive(Default)]
struct Store {
    records: HashMap<String, OperationRecord>,
    fail: Option<&'static str>,
    /// Shows a record only when reserving, like one that another call just made.
    is_late: bool,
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
    fn ensure_in_flight(&self, key: &OperationKey, grant_version: u64) -> Result<(), PortError> {
        let expected = OperationRecord {
            grant_version,
            state: OperationState::InFlight,
        };
        let is_in_flight = self.records.get(key.as_str()) == Some(&expected);
        let refused = || PortError::Rejected("not in flight".into());
        is_in_flight.then_some(()).ok_or_else(refused)
    }
}

#[derive(Clone, Default)]
struct SharedStore(Arc<Mutex<Store>>);

impl IdempotencyStorePort for SharedStore {
    fn state(&self, operation_key: &OperationKey) -> Result<Option<OperationRecord>, PortError> {
        let store = lock(&self.0);
        store.step("state")?;
        let record = store.records.get(operation_key.as_str());
        Ok(record.filter(|_| !store.is_late).cloned())
    }
    fn reserve(
        &mut self,
        operation_key: &OperationKey,
        grant_version: u64,
    ) -> Result<Option<OperationRecord>, PortError> {
        let mut store = lock(&self.0);
        store.step("reserve")?;
        if let Some(record) = store.records.get(operation_key.as_str()) {
            return Ok(Some(record.clone()));
        }
        let record = OperationRecord {
            grant_version,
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
        store.ensure_in_flight(operation_key, grant_version)?;
        assert!(!decision_id.trim().is_empty());
        let record = OperationRecord {
            grant_version,
            state: settled_by(outcome, decision_id),
        };
        store.records.insert(operation_key.as_str().into(), record);
        Ok(())
    }
    fn release(
        &mut self,
        operation_key: &OperationKey,
        grant_version: u64,
    ) -> Result<(), PortError> {
        let mut store = lock(&self.0);
        store.step("release")?;
        store.ensure_in_flight(operation_key, grant_version)?;
        store.records.remove(operation_key.as_str());
        Ok(())
    }
    fn in_flight(&self) -> Result<Vec<(String, OperationRecord)>, PortError> {
        unreachable!("execute does not look for other operations")
    }
}

/// Hands on to the shared fake, then runs `after` without holding its lock.
struct Executor<'a> {
    inner: &'a Mutex<FakePublishExecutor>,
    log: Log,
    after: &'a dyn Fn(),
}

impl PublishExecutorPort for Executor<'_> {
    fn publish_asset(&mut self, operation: AuthorizedPublish) -> Result<PublishReceipt, PortError> {
        lock(&self.log).push("publish".into());
        let answer = lock(self.inner).publish_asset(operation);
        (self.after)();
        answer
    }
}

/// A publish must never get here.
struct NoMerge;

impl MergeExecutorPort for NoMerge {
    fn apply_merge(&mut self, _: AuthorizedMerge) -> Result<MergeReceipt, PortError> {
        unreachable!("a publish was sent as a merge")
    }
}

// --- World ---------------------------------------------------------------------------

struct World {
    request: AuthorityRequest,
    registry: Arc<Mutex<InMemoryRegistry>>,
    identity: MockIdentity,
    certification: FakeCertification,
    clock: FixedClock,
    policy: FakePolicy,
    platform: FakePlatformStatus,
    executor: Mutex<FakePublishExecutor>,
    store: SharedStore,
    log: Log,
    audit_fails_from: usize,
}

struct Run {
    outcome: Outcome,
    events: Vec<AuditEvent>,
}

fn grant(version: u64) -> Grant {
    let mut grant = qualified_publish_snapshot().grant.unwrap();
    grant.approval_ref = SECRET.into();
    grant.version = version;
    grant
}

fn status(change: impl FnOnce(&mut PlatformStatus)) -> PlatformStatus {
    let mut status = qualified_publish_snapshot().platform.unwrap();
    change(&mut status);
    status
}

/// What the platform says once the requested version is published and checked.
fn published(change: impl FnOnce(&mut PlatformStatus)) -> PlatformStatus {
    status(|p| {
        p.remote = applied(ASSET_DIGEST, "preview");
        p.post_merge = GateState::Passed;
        change(p);
    })
}

fn applied(digest: &str, channel: &str) -> RemoteState {
    RemoteState::Applied {
        external_operation_id: "platform-1".into(),
        result_ref: digest.into(),
        target: channel.into(),
    }
}

fn unavailable<T>() -> Result<T, PortError> {
    Err(PortError::Unavailable(SECRET.into()))
}

fn asset(status: &mut PlatformStatus) -> &mut AssetEvidence {
    status.asset.as_mut().unwrap()
}

impl World {
    /// Everything passes, before and after the publish.
    fn new() -> World {
        let sample = qualified_publish_snapshot();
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
            certification: FakeCertification::new(sample.certification.unwrap()),
            clock: FixedClock::new(sample.now.unwrap()),
            policy,
            platform: FakePlatformStatus::new(sample.platform.unwrap()),
            executor: Mutex::new(FakePublishExecutor::new(ASSET_DIGEST)),
            store,
            log,
            audit_fails_from: usize::MAX,
        };
        world.answers([Ok(status(|_| ())), Ok(published(|_| ()))]);
        world
    }

    /// One answer for the preflight, one for after the publish.
    fn answers(&self, answers: [PlatformAnswer; 2]) {
        self.platform.set_answers(answers.to_vec());
    }

    fn run(&self) -> Run {
        self.run_with(&self.platform, &|| (), true)
    }

    /// `after` runs between the publish and the next look at the evidence.
    fn run_then(&self, after: &dyn Fn()) -> Run {
        self.run_with(&self.platform, after, true)
    }

    fn run_with(
        &self,
        platform: &dyn PlatformStatusPort,
        after: &dyn Fn(),
        is_connected: bool,
    ) -> Run {
        let mut audit = self.audit();
        let mut store = self.store.clone();
        let registry = SharedRegistry(self.registry.clone());
        let mut publish = Executor {
            inner: &self.executor,
            log: self.log.clone(),
            after,
        };
        let mut ports = ExecutePorts {
            evidence: self.evidence(&registry, platform, &mut audit),
            idempotency: &mut store,
            merge: &mut NoMerge,
            publish: is_connected.then_some(&mut publish as &mut dyn PublishExecutorPort),
        };
        let asked = Decision::Allowed(Rationale {
            reason: "asked for".into(),
            evidence_refs: vec!["sample".into()],
        });
        let outcome = execute(&mut ports, &self.request, &asked);
        assert!(!format!("{outcome:?}").contains(SECRET), "{outcome:?}");
        Run {
            outcome,
            events: audit.events,
        }
    }

    fn evidence<'a>(
        &'a self,
        registry: &'a SharedRegistry,
        platform: &'a dyn PlatformStatusPort,
        audit: &'a mut RecordingAudit,
    ) -> EvaluatePorts<'a> {
        EvaluatePorts {
            registry,
            identity: &self.identity,
            certification: &self.certification,
            clock: &self.clock,
            policy: &self.policy,
            platform,
            audit,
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

    /// The decision made before `execute` is called; it leaves no trace in the log.
    fn decide(&self) -> &'static str {
        let (mut audit, registry) = (self.audit(), SharedRegistry(self.registry.clone()));
        let mut ports = self.evidence(&registry, &self.platform, &mut audit);
        let decision = evaluate(&mut ports, &self.request);
        self.take_log();
        kind(&decision)
    }

    fn calls(&self) -> usize {
        lock(&self.executor).calls().len()
    }

    fn published(&self) -> Vec<PublishCall> {
        lock(&self.executor).published().to_vec()
    }

    fn state(&self) -> Option<OperationState> {
        let key = OperationKey::for_request(&self.request);
        let store = lock(&self.store.0);
        store.records.get(key.as_str()).map(|r| r.state.clone())
    }

    fn set_record(&self, state: OperationState) {
        let key = OperationKey::for_request(&self.request);
        let record = OperationRecord {
            grant_version: 1,
            state,
        };
        let mut store = lock(&self.store.0);
        store.records.insert(key.as_str().into(), record);
    }

    fn take_log(&self) -> Vec<String> {
        std::mem::take(&mut *lock(&self.log))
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

fn refusal(outcome: &Outcome) -> &'static str {
    match outcome {
        Err(refusal) => kind(&Decision::from(refusal.clone())),
        Ok(outcome) => panic!("not refused: {outcome:?}"),
    }
}

fn expected_call() -> PublishCall {
    PublishCall {
        asset_id: "registry/lamp".into(),
        channel: "preview".into(),
        version: "1.2.0".into(),
        digest: ASSET_DIGEST.into(),
    }
}

fn receipt() -> PublishReceipt {
    PublishReceipt {
        asset_id: "registry/lamp".into(),
        channel: "preview".into(),
        version: "1.2.0".into(),
        digest: ASSET_DIGEST.into(),
        external_operation_id: "fake-publish-1".into(),
    }
}

/// Sent once, not settled: the outcome is `RECONCILE` and the record stays in flight.
#[track_caller]
fn assert_unsettled(world: &World, run: &Run, case: &str) {
    assert_eq!(run.outcome, Ok(ExecutorOutcome::Reconcile), "{case}");
    assert_eq!(world.calls(), 1, "{case}");
    assert_eq!(world.state(), Some(OperationState::InFlight), "{case}");
    assert!(!world.take_log().contains(&"complete".to_owned()), "{case}");
}

// --- The fake ------------------------------------------------------------------------

/// A token, handed out the only way there is.
fn token(change: impl FnOnce(&mut AssetVersion, &mut String)) -> AuthorizedPublish {
    let mut snapshot = qualified_publish_snapshot();
    let request = &mut snapshot.request;
    change(request.asset.as_mut().unwrap(), &mut request.target);
    let asset = request.asset.clone().unwrap();
    snapshot.grant.as_mut().unwrap().target = request.target.clone();
    let current = snapshot.platform.as_mut().unwrap().asset.as_mut().unwrap();
    (current.version, current.digest) = (asset.version, asset.digest);
    token_from(&snapshot)
}

fn token_from(snapshot: &RequestSnapshot) -> AuthorizedPublish {
    match authorize(snapshot) {
        Authorization::Authorized {
            operation: AuthorizedOperation::Publish(token),
            ..
        } => token,
        other => panic!("not authorized: {other:?}"),
    }
}

fn is_rejected<T>(result: Result<T, PortError>) -> bool {
    matches!(result, Err(PortError::Rejected(_)))
}

#[test]
fn s_da_07_3_fake_never_overwrites_a_version() {
    let mut executor = FakePublishExecutor::new(ASSET_DIGEST);
    let first = executor.publish_asset(token(|_, _| ()));
    assert_eq!(first, Ok(receipt()));
    // The same once more is the same publish.
    assert_eq!(executor.publish_asset(token(|_, _| ())), first);
    assert_eq!(executor.published(), [expected_call()]);
    // Another channel and another version are publishes of their own.
    let other = executor.publish_asset(token(|_, channel| *channel = "stable".into()));
    assert_eq!(other.unwrap().external_operation_id, "fake-publish-2");
    let other = executor.publish_asset(token(|asset, _| asset.version = "1.3.0".into()));
    assert_eq!(other.unwrap().external_operation_id, "fake-publish-3");
    // The version is taken in every channel, whatever the fake is told to answer.
    let before = executor.published().to_vec();
    executor.set_digest(OTHER_DIGEST);
    for answer in [
        PublishAnswer::Publish,
        PublishAnswer::UnavailablePublished,
        PublishAnswer::Report(receipt()),
    ] {
        executor.set_answer(answer);
        for name in ["preview", "stable", "new"] {
            let result = executor.publish_asset(token(|asset, channel| {
                asset.digest = OTHER_DIGEST.into();
                *channel = name.into();
            }));
            assert!(is_rejected(result), "{name}");
        }
    }
    assert_eq!(executor.published(), before);
    // That is about this version of this asset only.
    executor.set_answer(PublishAnswer::Publish);
    let new_version = token(|asset, _| {
        (asset.version, asset.digest) = ("2.0.0".into(), OTHER_DIGEST.into());
    });
    assert!(executor.publish_asset(new_version).is_ok());
    let mut other_asset = qualified_publish_snapshot();
    other_asset.request.resource = "registry/chair".into();
    other_asset.request.asset.as_mut().unwrap().digest = OTHER_DIGEST.into();
    other_asset.grant.as_mut().unwrap().resource = "registry/chair".into();
    asset(other_asset.platform.as_mut().unwrap()).digest = OTHER_DIGEST.into();
    assert!(executor.publish_asset(token_from(&other_asset)).is_ok());
    assert_eq!(executor.calls().len(), 4 + 9 + 2);
}

/// A report changes what the caller is told, not what is published.
#[test]
fn s_da_07_3_fake_publishes_what_was_asked_whatever_it_reports() {
    let mut executor = FakePublishExecutor::new(ASSET_DIGEST);
    let report = PublishReceipt {
        channel: "stable".into(),
        digest: OTHER_DIGEST.into(),
        external_operation_id: "reported-1".into(),
        ..receipt()
    };
    executor.set_answer(PublishAnswer::Report(report.clone()));
    for _ in 0..2 {
        let answer = executor.publish_asset(token(|_, _| ()));
        assert_eq!(answer.as_ref(), Ok(&report));
        assert_eq!(executor.published(), [expected_call()]);
    }
    // So the version is taken from now on.
    executor.set_digest(OTHER_DIGEST);
    executor.set_answer(PublishAnswer::Publish);
    let other_content = token(|asset, _| asset.digest = OTHER_DIGEST.into());
    assert!(is_rejected(executor.publish_asset(other_content)));
    assert_eq!(executor.published(), [expected_call()]);
}

#[test]
fn s_da_07_2_fake_refuses_changed_content() {
    for digest in [OTHER_DIGEST, "", &ASSET_DIGEST.to_uppercase()] {
        let mut executor = FakePublishExecutor::new(ASSET_DIGEST);
        executor.set_digest(digest);
        for answer in [
            PublishAnswer::Publish,
            PublishAnswer::UnavailablePublished,
            PublishAnswer::Report(receipt()),
        ] {
            executor.set_answer(answer);
            assert!(is_rejected(executor.publish_asset(token(|_, _| ()))));
        }
        assert_eq!(executor.calls().len(), 3);
        assert_eq!(executor.published(), []);
    }
}

#[test]
fn s_da_07_6_fake_can_refuse_or_leave_the_result_unknown() {
    let mut unknown = Vec::new();
    for (answer, refuses, publishes) in [
        (PublishAnswer::Reject, true, 0),
        (PublishAnswer::UnavailableNotPublished, false, 0),
        (PublishAnswer::UnavailablePublished, false, 1),
    ] {
        let mut executor = FakePublishExecutor::new(ASSET_DIGEST);
        executor.set_answer(answer.clone());
        let error = executor.publish_asset(token(|_, _| ())).unwrap_err();
        assert_eq!(matches!(error, PortError::Rejected(_)), refuses);
        assert_eq!(executor.calls(), [expected_call()], "{answer:?}");
        assert_eq!(executor.published().len(), publishes, "{answer:?}");
        if !refuses {
            unknown.push(error);
        }
    }
    // The caller must not learn from the text which of the two it was.
    assert_eq!(unknown[0], unknown[1]);
}

/// Something is published, so this is not a refusal, even though it is the wrong content.
#[test]
fn s_da_07_6_fake_does_not_refuse_what_changed_while_publishing() {
    let mut executor = FakePublishExecutor::new(ASSET_DIGEST);
    executor.set_answer(PublishAnswer::UnavailablePublished);
    let unknown = executor.publish_asset(token(|_, channel| *channel = "stable".into()));

    let mut executor = FakePublishExecutor::new(ASSET_DIGEST);
    executor.set_answer(PublishAnswer::ChangedWhilePublishing(OTHER_DIGEST.into()));
    let answer = executor.publish_asset(token(|_, _| ()));
    assert!(matches!(answer, Err(PortError::Unavailable(_))));
    // The caller must not learn from the text what happened.
    assert_eq!(answer, unknown);
    assert_eq!(executor.calls(), [expected_call()]);
    let other_content = PublishCall {
        digest: OTHER_DIGEST.into(),
        ..expected_call()
    };
    assert_eq!(executor.published(), [other_content.clone()]);

    // The version is taken by what is there, in every channel.
    executor.set_answer(PublishAnswer::Publish);
    for name in ["preview", "stable"] {
        let result = executor.publish_asset(token(|_, channel| *channel = name.into()));
        assert!(is_rejected(result), "{name}");
    }
    assert_eq!(executor.published(), [other_content]);
}

// --- S-DA-07-1 -----------------------------------------------------------------------

#[test]
fn s_da_07_1_valid_asset_publish_completes() {
    let world = World::new();
    assert_eq!(world.decide(), "ALLOWED");
    world.answers([Ok(status(|_| ())), Ok(published(|_| ()))]);
    let run = world.run();
    assert_eq!(run.outcome, Ok(ExecutorOutcome::CompleteAndTrigger));
    assert_eq!(world.calls(), 1);
    assert_eq!(world.published(), [expected_call()]);
    assert_eq!(world.state(), Some(completed()));
    // Recorded before it is reserved, reserved before it is sent, and settled at the end.
    assert_eq!(
        world.take_log(),
        [
            "state",
            "audit ALLOWED",
            "reserve",
            "publish",
            "audit ALLOWED",
            "complete"
        ]
    );
    let ids: Vec<_> = run
        .events
        .iter()
        .map(|e| &e.external_operation_id)
        .collect();
    assert_eq!(ids, [&None, &Some("fake-publish-1".to_owned())]);
    let written = format!("{:?}", run.events[1].decision);
    assert!(
        written.contains("COMPLETE_AND_TRIGGER: published"),
        "{written}"
    );
}

#[test]
fn s_da_07_1_no_publish_port_blocks() {
    let world = World::new();
    let run = world.run_with(&world.platform, &|| (), false);
    assert_eq!(refusal(&run.outcome), "BLOCKED");
    assert_eq!(world.take_log(), ["state", "audit BLOCKED"]);
    assert_eq!((world.calls(), world.state()), (0, None));
}

#[test]
fn s_da_07_1_receipt_must_match_asset_and_channel() {
    type Change = fn(&mut PublishReceipt);
    let rows: [(&str, Change); 9] = [
        ("asset", |r| r.asset_id = "registry/chair".into()),
        ("no asset", |r| r.asset_id.clear()),
        ("channel", |r| r.channel = "stable".into()),
        ("no channel", |r| r.channel.clear()),
        ("version", |r| r.version = "1.2.1".into()),
        ("no version", |r| r.version.clear()),
        ("digest", |r| r.digest = OTHER_DIGEST.into()),
        ("no digest", |r| r.digest.clear()),
        ("no operation ID", |r| r.external_operation_id.clear()),
    ];
    for (case, change) in rows {
        // Whether the platform agrees with the receipt or with the request. Not even a
        // failed check counts: it may be about another publish.
        for (agrees, post_merge) in [
            (true, GateState::Passed),
            (true, GateState::Failed),
            (false, GateState::Passed),
            (false, GateState::Failed),
        ] {
            let world = World::new();
            let mut report = receipt();
            change(&mut report);
            let remote = if agrees {
                applied(&report.digest, &report.channel)
            } else {
                applied(ASSET_DIGEST, "preview")
            };
            world.answers([
                Ok(status(|_| ())),
                Ok(published(|p| {
                    p.remote = remote;
                    p.post_merge = post_merge;
                })),
            ]);
            lock(&world.executor).set_answer(PublishAnswer::Report(report));
            let run = world.run();
            assert_unsettled(&world, &run, case);
            assert_eq!(kinds(&run.events), ["ALLOWED", "RECONCILE"], "{case}");
        }
    }
}

#[test]
fn s_da_07_1_platform_must_confirm_the_publish() {
    let rows: [(&str, PlatformAnswer); 11] = [
        (
            "digest",
            Ok(published(|p| p.remote = applied(OTHER_DIGEST, "preview"))),
        ),
        (
            "channel",
            Ok(published(|p| p.remote = applied(ASSET_DIGEST, "stable"))),
        ),
        (
            "not applied",
            Ok(published(|p| p.remote = RemoteState::NotApplied)),
        ),
        (
            "unknown",
            Ok(published(|p| p.remote = RemoteState::Unknown)),
        ),
        (
            "check pending",
            Ok(published(|p| p.post_merge = GateState::Pending)),
        ),
        (
            "check unknown",
            Ok(published(|p| p.post_merge = GateState::Unknown)),
        ),
        (
            "asset version",
            Ok(published(|p| asset(p).version = "1.2.1".into())),
        ),
        (
            "asset digest",
            Ok(published(|p| asset(p).digest = OTHER_DIGEST.into())),
        ),
        ("no asset", Ok(published(|p| p.asset = None))),
        (
            "failed, but other content",
            Ok(published(|p| {
                p.remote = applied(OTHER_DIGEST, "preview");
                p.post_merge = GateState::Failed;
            })),
        ),
        ("unreadable", unavailable()),
    ];
    for (case, after) in rows {
        let world = World::new();
        world.answers([Ok(status(|_| ())), after]);
        let run = world.run();
        assert_unsettled(&world, &run, case);
        assert_eq!(kinds(&run.events), ["ALLOWED", "RECONCILE"], "{case}");
    }
}

#[test]
fn s_da_07_1_failed_check_blocks_downstream() {
    let world = World::new();
    world.answers([
        Ok(status(|_| ())),
        Ok(published(|p| p.post_merge = GateState::Failed)),
    ]);
    let run = world.run();
    let blocked = Ok(ExecutorOutcome::BlockDownstreamAndEscalate);
    assert_eq!(run.outcome, blocked);
    assert_eq!(world.state(), Some(escalated()));
    assert_eq!(kinds(&run.events), ["ALLOWED", "BLOCKED"]);
    let written = format!("{:?}", run.events[1].decision);
    assert!(
        written.contains("the check after the publish failed"),
        "{written}"
    );
    assert_eq!(world.run().outcome, blocked);
    assert_eq!(world.calls(), 1);
}

// --- S-DA-07-2 -----------------------------------------------------------------------

/// `ALLOWED` a moment ago, but the content is another by now.
#[test]
fn s_da_07_2_changed_digest_blocked() {
    type Change = fn(&mut PlatformStatus);
    let rows: [(&str, Change); 4] = [
        ("digest", |p| asset(p).digest = OTHER_DIGEST.into()),
        ("version", |p| asset(p).version = "1.2.1".into()),
        ("letter case", |p| {
            asset(p).digest = ASSET_DIGEST.to_uppercase();
        }),
        ("no asset", |p| p.asset = None),
    ];
    for (case, change) in rows {
        let world = World::new();
        assert_eq!(world.decide(), "ALLOWED", "{case}");
        world.platform.set_status(status(change));
        let run = world.run();
        assert_eq!(refusal(&run.outcome), "BLOCKED", "{case}");
        assert_eq!(world.take_log(), ["state", "audit BLOCKED"], "{case}");
        assert_eq!((world.calls(), world.state()), (0, None), "{case}");
    }
    // Changed after the preflight: the executor itself refuses.
    let world = World::new();
    lock(&world.executor).set_digest(OTHER_DIGEST);
    let run = world.run();
    assert_eq!(refusal(&run.outcome), "BLOCKED");
    assert_eq!((world.calls(), world.published()), (1, Vec::new()));
    assert_eq!(world.state(), None);
}

/// Whatever else changed after the decision counts as it does for a merge.
#[test]
fn s_da_07_2_all_evidence_is_read_again() {
    type Change = fn(&World);
    let policy = |change: fn(&mut PolicyStatus)| {
        move |w: &World| {
            let mut policy = qualified_publish_snapshot().policy.unwrap();
            change(&mut policy);
            w.policy.set_answer(Ok(policy));
        }
    };
    let dispatch_off = policy(|p| p.dispatch_enabled = false);
    let rows: [(&str, &str, Change); 9] = [
        ("revoked", "DENIED", |w| {
            lock(&w.registry).revoke("grant-1").unwrap()
        }),
        ("registry", "DENIED", |w| {
            lock(&w.registry).set_unavailable(true)
        }),
        ("clock", "DENIED", |w| w.clock.set_unavailable(true)),
        ("policy", "DENIED", |w| w.policy.set_answer(unavailable())),
        ("platform", "BLOCKED", |w| {
            w.platform.set_answers(vec![unavailable()])
        }),
        ("protection", "BLOCKED", |w| {
            w.platform
                .set_status(status(|p| p.protection.state = GateState::Failed));
        }),
        ("manifest", "BLOCKED", |w| {
            w.platform
                .set_status(status(|p| asset(p).manifest = GateState::Failed));
        }),
        ("gates", "BLOCKED", |w| {
            w.platform
                .set_status(status(|p| asset(p).required_gates = GateState::Failed));
        }),
        ("gates pending", "WAIT", |w| {
            w.platform
                .set_status(status(|p| asset(p).required_gates = GateState::Pending));
        }),
    ];
    let check = |case: &str, expected: &str, change: &dyn Fn(&World)| {
        let world = World::new();
        assert_eq!(world.decide(), "ALLOWED", "{case}");
        change(&world);
        let run = world.run();
        assert_eq!(refusal(&run.outcome), expected, "{case}");
        assert_eq!(run.events.len(), 1, "{case}");
        assert_eq!((world.calls(), world.state()), (0, None), "{case}");
    };
    for (case, expected, change) in rows {
        check(case, expected, &change);
    }
    check("dispatch off", "DENIED", &dispatch_off);
}

// --- S-DA-07-3 -----------------------------------------------------------------------

#[test]
fn s_da_07_3_republish_same_version_digest_noop() {
    let world = World::new();
    assert_eq!(world.run().outcome, Ok(ExecutorOutcome::CompleteAndTrigger));
    // A newer grant does not make it another operation.
    lock(&world.registry).register_verified(grant(2)).unwrap();
    world.take_log();
    let run = world.run();
    assert_eq!(run.outcome, Ok(ExecutorOutcome::NoDuplicateEffect));
    assert_eq!(world.take_log(), ["state"]);
    assert_eq!(world.calls(), 1);
    assert_eq!(world.published(), [expected_call()]);
}

/// The version is published already, with other content than is asked for now.
#[test]
fn s_da_07_3_published_version_is_not_overwritten() {
    let mut world = World::new();
    assert_eq!(world.run().outcome, Ok(ExecutorOutcome::CompleteAndTrigger));
    lock(&world.executor).set_digest(OTHER_DIGEST);
    world.request.asset.as_mut().unwrap().digest = OTHER_DIGEST.into();
    // Even if the platform does not say that the version is taken.
    world
        .platform
        .set_status(status(|p| asset(p).digest = OTHER_DIGEST.into()));
    let run = world.run();
    assert_eq!(refusal(&run.outcome), "BLOCKED");
    assert_eq!(kinds(&run.events), ["ALLOWED", "BLOCKED"]);
    assert_eq!((world.calls(), world.state()), (2, None));
    assert_eq!(world.published(), [expected_call()]);
}

/// Published by someone else, or before the records were lost.
#[test]
fn s_da_07_3_already_published_without_a_record_reconciles() {
    for remote in [applied(ASSET_DIGEST, "preview"), RemoteState::Unknown] {
        let world = World::new();
        world.platform.set_status(status(|p| p.remote = remote));
        let run = world.run();
        assert_eq!(run.outcome, Ok(ExecutorOutcome::Reconcile));
        assert_eq!(kinds(&run.events), ["RECONCILE"]);
        assert_eq!((world.calls(), world.state()), (0, None));
    }
}

/// Another call made the record after this one had looked for it: nothing is published, and
/// a second event says so, why, and which `ALLOWED` it means.
#[test]
fn s_da_07_3_existing_record_records_not_sent() {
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
        lock(&world.store.0).is_late = true;
        let run = world.run();
        assert_eq!(run.outcome, Ok(expected), "{state:?}");
        assert_eq!(kinds(&run.events), ["ALLOWED", "BLOCKED"], "{state:?}");
        let Decision::Blocked(why) = &run.events[1].decision else {
            unreachable!()
        };
        assert!(why.reason.starts_with("NOT_SENT"), "{}", why.reason);
        let named = format!("decision:{}", run.events[0].decision_id);
        assert_eq!(
            why.evidence_refs,
            ["dispatch:not_sent", cause, named.as_str()]
        );
        assert_eq!(run.events[1].external_operation_id, None);
        assert_eq!((world.calls(), world.state()), (0, Some(state)));
        assert_eq!(world.published(), []);
        // From the evidence that was allowed; the platform is not asked again.
        assert_eq!(world.platform.calls().len(), 1);
    }
}

/// The key leaves out the fields of a pull request, so a record must not answer for it.
#[test]
fn s_da_07_3_mixed_request_never_gets_a_recorded_result() {
    for state in [None, Some(completed()), Some(OperationState::InFlight)] {
        for (pr_number, head) in [(Some(7), None), (None, Some(HEAD)), (Some(7), Some(HEAD))] {
            let mut world = World::new();
            if let Some(state) = state.clone() {
                world.set_record(state);
            }
            world.request.pr_number = pr_number;
            world.request.head_sha = head.map(str::to_owned);
            let run = world.run();
            assert_eq!(refusal(&run.outcome), "BLOCKED", "{state:?}");
            assert_eq!(world.take_log(), ["audit BLOCKED"], "{state:?}");
            assert_eq!((world.calls(), world.state()), (0, state.clone()));
        }
    }
}

/// Lets all threads finish their preflight before any goes on. It waits outside the
/// fake, which holds its lock while it answers.
struct Meeting<'a> {
    inner: &'a FakePlatformStatus,
    preflight: Cell<Option<&'a Barrier>>,
}

impl PlatformStatusPort for Meeting<'_> {
    fn status(&self, request: &AuthorityRequest) -> PlatformAnswer {
        let answer = self.inner.status(request);
        if let Some(preflight) = self.preflight.take() {
            preflight.wait();
        }
        answer
    }
}

#[test]
fn s_da_07_3_concurrent_requests_publish_once() {
    const RUNS: usize = 4;
    for _ in 0..20 {
        let world = World::new();
        let mut answers = vec![Ok(status(|_| ())); RUNS];
        answers.push(Ok(published(|_| ())));
        world.platform.set_answers(answers);
        // The one that publishes waits until the others are done.
        let (preflight, others_are_done) = (Barrier::new(RUNS), Barrier::new(RUNS));
        let one = || {
            let platform = Meeting {
                inner: &world.platform,
                preflight: Cell::new(Some(&preflight)),
            };
            let has_published = Cell::new(false);
            let wait = || {
                has_published.set(true);
                others_are_done.wait();
            };
            let run = world.run_with(&platform, &wait, true);
            if !has_published.get() {
                others_are_done.wait();
            }
            run.outcome
        };
        let outcomes = std::thread::scope(|scope| {
            let threads = [(); RUNS].map(|()| scope.spawn(one));
            threads.map(|thread| thread.join().unwrap())
        });
        assert_eq!(world.calls(), 1, "{outcomes:?}");
        let count = |outcome| outcomes.iter().filter(|o| **o == Ok(outcome)).count();
        assert_eq!(count(ExecutorOutcome::CompleteAndTrigger), 1);
        assert_eq!(count(ExecutorOutcome::Reconcile), RUNS - 1);
    }
}

// --- S-DA-07-6 -----------------------------------------------------------------------

#[test]
fn s_da_07_6_ambiguous_publish_reconciles_no_secret() {
    for (answer, remote, listed) in [
        (
            PublishAnswer::UnavailablePublished,
            Ok(published(|_| ())),
            "remote:applied",
        ),
        (
            PublishAnswer::UnavailableNotPublished,
            Ok(status(|_| ())),
            "remote:not_applied",
        ),
        (
            PublishAnswer::UnavailablePublished,
            unavailable(),
            "missing:platform",
        ),
    ] {
        let world = World::new();
        lock(&world.executor).set_answer(answer);
        world.answers([Ok(status(|_| ())), remote]);
        let run = world.run();
        assert_unsettled(&world, &run, listed);
        // The registry was asked once more, and what it said is on record.
        assert_eq!(world.platform.calls().len(), 2, "{listed}");
        assert_eq!(kinds(&run.events), ["ALLOWED", "RECONCILE"]);
        let written = format!("{:?}", run.events[1].decision);
        assert!(written.contains(listed), "{written}");
        for event in &run.events {
            let written = format!("{:?}", event.to_fields()).to_lowercase();
            for word in ["token", "credential", "approval_ref", "secret"] {
                assert!(!written.contains(word), "{word}: {written}");
            }
        }
        // The next try does not send it again.
        assert_eq!(world.run().outcome, Ok(ExecutorOutcome::Reconcile));
        assert_eq!(world.calls(), 1, "{listed}");
    }
}

/// Published, but not what was allowed: it stays in flight and is not sent again, whatever
/// the registry says about it.
#[test]
fn s_da_07_6_content_changed_while_publishing_reconciles() {
    for remote in [
        Ok(published(|p| p.remote = applied(OTHER_DIGEST, "preview"))),
        Ok(status(|_| ())),
        unavailable(),
    ] {
        let case = format!("{remote:?}");
        let world = World::new();
        let answer = PublishAnswer::ChangedWhilePublishing(OTHER_DIGEST.into());
        lock(&world.executor).set_answer(answer);
        world.answers([Ok(status(|_| ())), remote]);
        let run = world.run();
        assert_unsettled(&world, &run, &case);
        assert_eq!(kinds(&run.events), ["ALLOWED", "RECONCILE"], "{case}");
        lock(&world.executor).set_answer(PublishAnswer::Publish);
        assert_eq!(world.run().outcome, Ok(ExecutorOutcome::Reconcile));
        assert_eq!((world.calls(), world.published().len()), (1, 1), "{case}");
    }
}

/// The executor answered, but the registry did not confirm it: the audit says what was open.
#[test]
fn s_da_07_6_audit_names_the_remote_state_and_the_check() {
    let unknown = |p: &mut PlatformStatus| p.remote = RemoteState::Unknown;
    let pending = |p: &mut PlatformStatus| p.post_merge = GateState::Pending;
    for (after, refs) in [
        (published(unknown), ["remote:unknown", "post_merge:passed"]),
        (published(pending), ["remote:applied", "post_merge:pending"]),
    ] {
        let world = World::new();
        world.answers([Ok(status(|_| ())), Ok(after)]);
        let run = world.run();
        assert_unsettled(&world, &run, refs[0]);
        let Decision::Reconcile(why) = &run.events[1].decision else {
            panic!("{:?}", run.events[1]);
        };
        assert_eq!(why.evidence_refs, refs);
    }
}

#[test]
fn s_da_07_6_refused_publish_is_released() {
    let world = World::new();
    lock(&world.executor).set_answer(PublishAnswer::Reject);
    let run = world.run();
    assert_eq!(refusal(&run.outcome), "BLOCKED");
    assert_eq!(kinds(&run.events), ["ALLOWED", "BLOCKED"]);
    let written = format!("{:?}", run.events[1].decision);
    assert!(written.contains("refused the publish"), "{written}");
    assert_eq!((world.calls(), world.state()), (1, None));
}

#[test]
fn s_da_07_6_failures_around_the_publish() {
    // Before it is sent: nothing is.
    for (step, log) in [
        ("state", vec!["state"]),
        (
            "reserve",
            vec!["state", "audit ALLOWED", "reserve", "audit BLOCKED"],
        ),
    ] {
        let world = World::new();
        lock(&world.store.0).fail = Some(step);
        assert_eq!(refusal(&world.run().outcome), "BLOCKED", "{step}");
        assert_eq!(world.take_log(), log, "{step}");
        assert_eq!(world.calls(), 0, "{step}");
    }
    let mut world = World::new();
    world.audit_fails_from = 1;
    assert_eq!(refusal(&world.run().outcome), "BLOCKED");
    assert_eq!((world.calls(), world.state()), (0, None));

    // Afterwards: the result is not settled.
    let mut world = World::new();
    world.audit_fails_from = 2;
    let run = world.run();
    assert_unsettled(&world, &run, "audit");
    let world = World::new();
    lock(&world.store.0).fail = Some("complete");
    let run = world.run();
    assert_eq!(run.outcome, Ok(ExecutorOutcome::Reconcile));
    assert_eq!(world.state(), Some(OperationState::InFlight));
}

#[test]
fn s_da_07_6_evidence_lost_or_changed_after_dispatch_reconciles() {
    type Change = fn(&World);
    let rows: [(&str, &str, Change); 5] = [
        ("clock", "BLOCKED", |w| w.clock.set_unavailable(true)),
        ("policy", "BLOCKED", |w| w.policy.set_answer(unavailable())),
        ("revoked", "RECONCILE", |w| {
            lock(&w.registry).revoke("grant-1").unwrap()
        }),
        ("reissued", "RECONCILE", |w| {
            lock(&w.registry).register_verified(grant(2)).unwrap()
        }),
        ("registry", "RECONCILE", |w| {
            lock(&w.registry).set_unavailable(true)
        }),
    ];
    for (case, recorded, change) in rows {
        let world = World::new();
        let run = world.run_then(&|| change(&world));
        assert_unsettled(&world, &run, case);
        assert_eq!(kinds(&run.events), ["ALLOWED", recorded], "{case}");
    }
}
