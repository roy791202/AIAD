//! The operation records, alone and behind `execute`. Only fakes are connected.
mod support;

use eluslot_authority::adapters::certification_fake::FakeCertification;
use eluslot_authority::adapters::idempotency_mem::InMemoryIdempotencyStore;
use eluslot_authority::adapters::identity_mock::MockIdentity;
use eluslot_authority::adapters::merge_fake::{FakeMergeExecutor, MergeAnswer};
use eluslot_authority::adapters::policy_fake::FakePolicy;
use eluslot_authority::adapters::registry_mem::InMemoryRegistry;
use eluslot_authority::app::evaluate::{evaluate, EvaluatePorts};
use eluslot_authority::app::execute::{execute, ExecutePorts};
use eluslot_authority::core::contracts::*;
use eluslot_authority::ports::*;
use std::cell::Cell;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex, MutexGuard, PoisonError};
use support::{qualified_merge_snapshot, HEAD};

/// Looks like a token; must never come out anywhere.
const SECRET: &str = "ghp_FAKE0SECRET0FOR0TESTS";
const OTHER_HEAD: &str = "2222222222222222222222222222222222222222";

/// When the sample snapshot was taken.
const NOW: &str = "2026-12-15T00:00:00Z";

/// Settled by the second event of a run; the first is the `ALLOWED` before it is sent.
fn settled(outcome: ExecutorOutcome) -> OperationState {
    settled_by(outcome, ID)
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

/// An audit event of a call that settles something.
const ID: &str = "decision-2";

type Outcome = Result<ExecutorOutcome, Refusal>;

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

fn request(head: &str) -> AuthorityRequest {
    let mut request = qualified_merge_snapshot().request;
    request.head_sha = Some(head.into());
    request
}

fn key(head: &str) -> OperationKey {
    OperationKey::for_request(&request(head))
}

/// Reserved at `NOW`.
fn record(grant_version: u64, state: OperationState) -> OperationRecord {
    OperationRecord {
        grant_version,
        reserved_at: NOW.into(),
        state,
    }
}

/// `NOW` and some seconds.
fn after(seconds: u64) -> String {
    format!("2026-12-15T00:{:02}:{:02}Z", seconds / 60, seconds % 60)
}

fn is_unavailable<T>(result: Result<T, PortError>) -> bool {
    matches!(result, Err(PortError::Unavailable(_)))
}

fn is_rejected<T>(result: Result<T, PortError>) -> bool {
    matches!(result, Err(PortError::Rejected(_)))
}

// --- The store alone -----------------------------------------------------------------

#[test]
fn s_da_05_1_reserve_never_overwrites() {
    let key = key(HEAD);
    for state in [OperationState::InFlight, completed(), escalated()] {
        let mut store = InMemoryIdempotencyStore::default();
        assert_eq!(store.state(&key), Ok(None));
        assert_eq!(store.reserve(&key, 2, NOW), Ok(None));
        assert_eq!(
            store.state(&key),
            Ok(Some(record(2, OperationState::InFlight)))
        );
        if let OperationState::Completed { outcome, .. } = state {
            store.complete(&key, 2, outcome, ID).unwrap();
        }
        // An older, the same and a newer grant all meet the record that is there.
        for version in [1, 2, 3] {
            assert_eq!(
                store.reserve(&key, version, &after(version)),
                Ok(Some(record(2, state.clone())))
            );
            assert_eq!(store.state(&key), Ok(Some(record(2, state.clone()))));
        }
    }
}

/// Every handle asks at once, each with a grant version of its own.
#[test]
fn s_da_05_1_reserve_is_atomic() {
    const HANDLES: u64 = 8;
    let store = InMemoryIdempotencyStore::default();
    for round in 0..300 {
        let key = key(&format!("{round:040x}"));
        let start = Barrier::new(HANDLES as usize);
        let answers: Vec<_> = std::thread::scope(|scope| {
            let threads: Vec<_> = (1..=HANDLES)
                .map(|version| {
                    let (mut store, key, start) = (store.clone(), &key, &start);
                    scope.spawn(move || {
                        start.wait();
                        let reserved = store.reserve(key, version, &after(version));
                        (version, reserved.unwrap())
                    })
                })
                .collect();
            threads.into_iter().map(|t| t.join().unwrap()).collect()
        });
        let winners: Vec<u64> = answers
            .iter()
            .filter(|(_, answer)| answer.is_none())
            .map(|(version, _)| *version)
            .collect();
        assert_eq!(winners.len(), 1, "{answers:?}");
        // Its version and its time, not those of two of them.
        let kept = Some(OperationRecord {
            reserved_at: after(winners[0]),
            ..record(winners[0], OperationState::InFlight)
        });
        assert_eq!(store.state(&key), Ok(kept.clone()));
        let others = answers.iter().filter(|(version, _)| *version != winners[0]);
        assert!(others.clone().all(|(_, answer)| *answer == kept));
    }
}

#[test]
fn s_da_05_3_store_rejects_invalid_transitions() {
    let key = key(HEAD);
    let results = [
        ExecutorOutcome::CompleteAndTrigger,
        ExecutorOutcome::BlockDownstreamAndEscalate,
    ];
    let mut store = InMemoryIdempotencyStore::default();
    // No record.
    for result in results {
        assert!(is_rejected(store.complete(&key, 1, result, ID)));
    }
    assert!(is_rejected(store.release(&key, 1)));
    assert_eq!(store.state(&key), Ok(None));

    // In flight for version 2: neither another version nor an outcome that settles nothing.
    store.reserve(&key, 2, NOW).unwrap();
    for version in [0, 1, 3] {
        for result in results {
            assert!(is_rejected(store.complete(&key, version, result, ID)));
        }
        assert!(is_rejected(store.release(&key, version)));
    }
    for outcome in [
        ExecutorOutcome::Reconcile,
        ExecutorOutcome::NoDuplicateEffect,
    ] {
        assert!(is_rejected(store.complete(&key, 2, outcome, ID)));
    }
    let in_flight = Some(record(2, OperationState::InFlight));
    assert_eq!(store.state(&key), Ok(in_flight));

    // Completed: final, whatever comes.
    for result in results {
        let mut store = InMemoryIdempotencyStore::default();
        store.reserve(&key, 2, NOW).unwrap();
        store.complete(&key, 2, result, ID).unwrap();
        for again in results {
            assert!(is_rejected(store.complete(&key, 2, again, "decision-3")));
        }
        assert!(is_rejected(store.release(&key, 2)));
        let kept = Some(record(2, settled(result)));
        assert_eq!(store.state(&key), Ok(kept));
    }

    // Released: as if it had never been there.
    store.release(&key, 2).unwrap();
    assert_eq!(store.state(&key), Ok(None));
    assert_eq!(store.reserve(&key, 3, NOW), Ok(None));
}

/// The result and the event that it rests on: both, or neither.
#[test]
fn s_da_05_3_result_and_its_audit_are_stored_together() {
    let key = key(HEAD);
    for result in [
        ExecutorOutcome::CompleteAndTrigger,
        ExecutorOutcome::BlockDownstreamAndEscalate,
    ] {
        let mut store = InMemoryIdempotencyStore::default();
        store.reserve(&key, 2, NOW).unwrap();
        let in_flight = Ok(Some(record(2, OperationState::InFlight)));
        for blank in ["", " ", "\t\n", "\u{200b}"] {
            assert!(is_rejected(store.complete(&key, 2, result, blank)));
            assert_eq!(store.state(&key), in_flight, "{blank:?}");
        }
        // Refused for another reason, or not answered: nothing of it stays either.
        assert!(is_rejected(store.complete(&key, 3, result, "decision-7")));
        store.set_unavailable(true);
        assert!(is_unavailable(store.complete(
            &key,
            2,
            result,
            "decision-7"
        )));
        store.set_unavailable(false);
        assert_eq!(store.state(&key), in_flight);

        store.complete(&key, 2, result, "decision-8").unwrap();
        let settled = Ok(Some(record(2, settled_by(result, "decision-8"))));
        assert_eq!(store.state(&key), settled);
        // Not even the same result may name another event afterwards.
        assert!(is_rejected(store.complete(&key, 2, result, "decision-9")));
        assert_eq!(store.state(&key), settled);
    }
}

/// Handles that settle at once, with different results, leave the pair of one of them.
#[test]
fn s_da_05_3_one_settles_with_its_own_audit() {
    const HANDLES: usize = 8;
    let store = InMemoryIdempotencyStore::default();
    for round in 0..300 {
        let key = key(&format!("{round:040x}"));
        store.clone().reserve(&key, 1, NOW).unwrap();
        let start = Barrier::new(HANDLES);
        let settled: Vec<_> = std::thread::scope(|scope| {
            let threads: Vec<_> = (0..HANDLES)
                .map(|i| {
                    let (mut store, key, start) = (store.clone(), &key, &start);
                    let result = match i % 2 {
                        0 => ExecutorOutcome::CompleteAndTrigger,
                        _ => ExecutorOutcome::BlockDownstreamAndEscalate,
                    };
                    let id = format!("decision-{i}");
                    scope.spawn(move || {
                        start.wait();
                        let is_settled = store.complete(key, 1, result, &id).is_ok();
                        is_settled.then(|| settled_by(result, &id))
                    })
                })
                .collect();
            threads.into_iter().map(|t| t.join().unwrap()).collect()
        });
        let winners: Vec<_> = settled.into_iter().flatten().collect();
        assert_eq!(winners.len(), 1, "{winners:?}");
        let kept = store.state(&key).unwrap().unwrap().state;
        assert_eq!(kept, winners[0]);
    }
}

#[test]
fn s_da_05_3_in_flight_lists_stuck_operations() {
    let mut store = InMemoryIdempotencyStore::default();
    assert_eq!(store.in_flight(), Ok(Vec::new()));
    let heads = ["a", "b", "c", "d", "e", "f"].map(|c| c.repeat(40));
    for (head, version) in heads.iter().zip(1..) {
        let at = after(version);
        store.reserve(&key(head), version, &at).unwrap();
    }
    let [_, completed, _, released, escalated, _] = &heads;
    let result = ExecutorOutcome::CompleteAndTrigger;
    store.complete(&key(completed), 2, result, ID).unwrap();
    store.release(&key(released), 4).unwrap();
    let result = ExecutorOutcome::BlockDownstreamAndEscalate;
    store.complete(&key(escalated), 5, result, ID).unwrap();
    let stuck = [(0, 1), (2, 3), (5, 6)].map(|(i, version)| {
        let key = key(&heads[i]).as_str().to_owned();
        let record = OperationRecord {
            reserved_at: after(version),
            ..record(version, OperationState::InFlight)
        };
        (key, record)
    });
    assert_eq!(store.in_flight(), Ok(stuck.to_vec()));
}

/// A store that cannot answer says so, and what it holds is as before.
#[test]
fn s_da_05_3_unavailable_is_never_no_record() {
    let (kept, new) = (key(HEAD), key(OTHER_HEAD));
    let mut store = InMemoryIdempotencyStore::default();
    store.reserve(&kept, 1, NOW).unwrap();
    store.set_unavailable(true);
    for key in [&kept, &new] {
        assert!(is_unavailable(store.state(key)));
        assert!(is_unavailable(store.reserve(key, 1, NOW)));
        let result = ExecutorOutcome::CompleteAndTrigger;
        assert!(is_unavailable(store.complete(key, 1, result, ID)));
        assert!(is_unavailable(store.release(key, 1)));
    }
    assert!(is_unavailable(store.in_flight()));
    store.set_unavailable(false);
    let in_flight = record(1, OperationState::InFlight);
    assert_eq!(store.state(&kept), Ok(Some(in_flight)));
    assert_eq!(store.state(&new), Ok(None));
}

/// Only a release, which removes the record, makes room for another time.
#[test]
fn s_da_05_3_reserved_at_is_set_once() {
    let key = key(HEAD);
    let mut store = InMemoryIdempotencyStore::default();
    let reserved_at =
        |store: &InMemoryIdempotencyStore| store.state(&key).unwrap().unwrap().reserved_at;
    assert_eq!(store.reserve(&key, 1, &after(10)), Ok(None));
    assert_eq!(reserved_at(&store), after(10));
    // Later, earlier, and for another grant version.
    for (version, seconds) in [(1, 20), (1, 5), (2, 30)] {
        let kept = store.reserve(&key, version, &after(seconds)).unwrap();
        assert_eq!(kept.unwrap().reserved_at, after(10));
        assert_eq!(store.in_flight().unwrap()[0].1.reserved_at, after(10));
    }

    store.release(&key, 1).unwrap();
    assert_eq!(store.reserve(&key, 2, &after(40)), Ok(None));
    assert_eq!(store.in_flight().unwrap()[0].1.reserved_at, after(40));

    let result = ExecutorOutcome::CompleteAndTrigger;
    store.complete(&key, 2, result, ID).unwrap();
    assert_eq!(reserved_at(&store), after(40));
    let kept = store.reserve(&key, 3, &after(50)).unwrap().unwrap();
    assert_eq!(kept.reserved_at, after(40));
    assert_eq!(reserved_at(&store), after(40));
}

#[test]
fn s_da_05_3_reserving_needs_a_real_time() {
    let (kept, new) = (key(HEAD), key(OTHER_HEAD));
    let mut store = InMemoryIdempotencyStore::default();
    store.reserve(&kept, 1, NOW).unwrap();
    for no_time in [
        "",
        " ",
        "now",
        AUDIT_TIME_PLACEHOLDER,
        "1970-01-01T00:00:00.5Z",
        "2026-12-15",
        "2026-12-15T00:00:00",
        "2026-12-15T00:00:00+08:00",
        "2026-12-15T24:00:00Z",
        "2026-02-30T00:00:00Z",
        " 2026-12-15T00:00:00Z",
        "2026-12-15T00:00:00Z ghp_FAKE0SECRET0FOR0TESTS",
    ] {
        assert!(is_rejected(store.reserve(&new, 1, no_time)), "{no_time:?}");
        assert_eq!(store.state(&new), Ok(None), "{no_time:?}");
        // Nor does it reach a record that is there.
        let _ = store.reserve(&kept, 1, no_time);
        let in_flight = Ok(Some(record(1, OperationState::InFlight)));
        assert_eq!(store.state(&kept), in_flight, "{no_time:?}");
    }
    // The refused calls left nothing in the way.
    assert_eq!(store.reserve(&new, 1, "2026-12-15T00:00:00.5Z"), Ok(None));
}

// --- Behind `execute` ----------------------------------------------------------------

/// Stops the run at a chosen moment, as a crash would.
struct Fuse(Cell<usize>);

struct Stopped;

impl Fuse {
    fn never() -> Fuse {
        Fuse(Cell::new(usize::MAX))
    }
    fn tick(&self) {
        match self.0.get() {
            // Unlike `panic!`, this prints nothing.
            0 => resume_unwind(Box::new(Stopped)),
            left => self.0.set(left - 1),
        }
    }
    /// Can stop before the call and right after it took effect.
    fn around<T>(&self, call: impl FnOnce() -> T) -> T {
        self.tick();
        let answer = call();
        self.tick();
        answer
    }
}

struct Fused<'a, T> {
    inner: T,
    fuse: &'a Fuse,
}

impl IdempotencyStorePort for Fused<'_, InMemoryIdempotencyStore> {
    fn state(&self, operation_key: &OperationKey) -> Result<Option<OperationRecord>, PortError> {
        self.fuse.around(|| self.inner.state(operation_key))
    }
    fn reserve(
        &mut self,
        operation_key: &OperationKey,
        grant_version: u64,
        reserved_at: &str,
    ) -> Result<Option<OperationRecord>, PortError> {
        let inner = &mut self.inner;
        self.fuse
            .around(|| inner.reserve(operation_key, grant_version, reserved_at))
    }
    fn complete(
        &mut self,
        operation_key: &OperationKey,
        grant_version: u64,
        outcome: ExecutorOutcome,
        decision_id: &str,
    ) -> Result<(), PortError> {
        let inner = &mut self.inner;
        self.fuse
            .around(|| inner.complete(operation_key, grant_version, outcome, decision_id))
    }
    fn release(
        &mut self,
        operation_key: &OperationKey,
        grant_version: u64,
    ) -> Result<(), PortError> {
        let inner = &mut self.inner;
        self.fuse
            .around(|| inner.release(operation_key, grant_version))
    }
    fn in_flight(&self) -> Result<Vec<(String, OperationRecord)>, PortError> {
        unreachable!("execute does not look for other operations")
    }
}

/// Runs `after` once it has merged, without holding a lock.
struct Executor<'a> {
    inner: &'a Mutex<FakeMergeExecutor>,
    after: &'a dyn Fn(),
}

impl MergeExecutorPort for Fused<'_, Executor<'_>> {
    fn apply_merge(&mut self, operation: AuthorizedMerge) -> Result<MergeReceipt, PortError> {
        let answer = self
            .fuse
            .around(|| lock(self.inner.inner).apply_merge(operation));
        (self.inner.after)();
        answer
    }
}

impl AuditStorePort for Fused<'_, &World> {
    fn next_decision_id(&mut self) -> Result<String, PortError> {
        let before = self.inner.audit_ids.fetch_add(1, Ordering::Relaxed);
        Ok(format!("decision-{}", before + 1))
    }
    fn append(&mut self, event: &AuditEvent) -> Result<(), PortError> {
        assert_eq!(event.validate(), Ok(()));
        self.fuse
            .around(|| lock(&self.inner.audit).push(event.clone()));
        Ok(())
    }
}

/// Says of each head whether the executor has merged it. Waits at `preflight`, if there
/// is one, the first time it is asked.
struct Platform<'a> {
    world: &'a World,
    preflight: Cell<Option<&'a Barrier>>,
}

impl PlatformStatusPort for Fused<'_, Platform<'_>> {
    fn status(&self, request: &AuthorityRequest) -> Result<PlatformStatus, PortError> {
        let status = self.fuse.around(|| self.inner.world.status(request));
        if let Some(preflight) = self.inner.preflight.take() {
            preflight.wait();
        }
        Ok(status)
    }
}

/// Every reading is a second after the last; the first is `after(0)`.
struct TickingClock(AtomicU64);

impl ClockPort for TickingClock {
    fn now_utc(&self) -> Result<String, PortError> {
        Ok(after(self.0.fetch_add(1, Ordering::Relaxed)))
    }
}

struct World {
    registry: InMemoryRegistry,
    identity: MockIdentity,
    certification: FakeCertification,
    clock: TickingClock,
    policy: FakePolicy,
    executor: Mutex<FakeMergeExecutor>,
    store: InMemoryIdempotencyStore,
    audit: Mutex<Vec<AuditEvent>>,
    audit_ids: AtomicUsize,
    post_merge: GateState,
}

fn grant(version: u64) -> Grant {
    let mut grant = qualified_merge_snapshot().grant.unwrap();
    grant.approval_ref = SECRET.into();
    grant.version = version;
    grant
}

impl World {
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
        World {
            registry,
            identity: identity(),
            certification: FakeCertification::new(sample.certification.unwrap()),
            clock: TickingClock(AtomicU64::new(0)),
            policy,
            executor: Mutex::new(FakeMergeExecutor::new(HEAD)),
            store: InMemoryIdempotencyStore::default(),
            audit: Mutex::default(),
            audit_ids: AtomicUsize::new(0),
            post_merge: GateState::Passed,
        }
    }

    fn status(&self, request: &AuthorityRequest) -> PlatformStatus {
        let mut status = qualified_merge_snapshot().platform.unwrap();
        let head = request.head_sha.clone();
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
        let executor = lock(&self.executor);
        let mut merged = executor.merged().iter();
        let position = merged.position(|m| Some(&m.expected_head_sha) == head.as_ref());
        status.head_sha = head;
        if let Some(position) = position {
            status.remote = RemoteState::Applied {
                external_operation_id: "platform".into(),
                result_ref: format!("{:040x}", position + 1),
                target: request.target.clone(),
            };
            status.post_merge = self.post_merge;
        }
        status
    }

    fn run(&self, head: &str) -> Outcome {
        self.run_with(head, &Fuse::never(), None, &|| ())
    }

    fn run_with(
        &self,
        head: &str,
        fuse: &Fuse,
        preflight: Option<&Barrier>,
        after: &dyn Fn(),
    ) -> Outcome {
        let platform = Fused {
            inner: Platform {
                world: self,
                preflight: Cell::new(preflight),
            },
            fuse,
        };
        let mut audit = Fused { inner: self, fuse };
        let mut store = Fused {
            inner: self.store.clone(),
            fuse,
        };
        let mut merge = Fused {
            inner: Executor {
                inner: &self.executor,
                after,
            },
            fuse,
        };
        let mut ports = ExecutePorts {
            evidence: EvaluatePorts {
                registry: &self.registry,
                identity: &self.identity,
                certification: &self.certification,
                clock: &self.clock,
                policy: &self.policy,
                platform: &platform,
                audit: &mut audit,
            },
            idempotency: &mut store,
            merge: &mut merge,
            publish: None,
        };
        let asked = Decision::Allowed(Rationale {
            reason: "asked for".into(),
            evidence_refs: vec!["sample".into()],
        });
        execute(&mut ports, &request(head), &asked)
    }

    /// `None` if it was stopped at that moment.
    fn run_until(&self, moment: usize) -> Option<Outcome> {
        let fuse = Fuse(Cell::new(moment));
        let run = || self.run_with(HEAD, &fuse, None, &|| ());
        match catch_unwind(AssertUnwindSafe(run)) {
            Ok(outcome) => Some(outcome),
            Err(cause) if cause.is::<Stopped>() => None,
            Err(cause) => resume_unwind(cause),
        }
    }

    /// Only asks, as anyone may at any time.
    fn decide(&self, head: &str) -> Decision {
        let platform = Platform {
            world: self,
            preflight: Cell::new(None),
        };
        let fuse = Fuse::never();
        let inner = platform;
        let mut ports = EvaluatePorts {
            registry: &self.registry,
            identity: &self.identity,
            certification: &self.certification,
            clock: &self.clock,
            policy: &self.policy,
            platform: &Fused { inner, fuse: &fuse },
            audit: &mut Fused {
                inner: self,
                fuse: &fuse,
            },
        };
        evaluate(&mut ports, &request(head))
    }

    fn reserved_at(&self, head: &str) -> String {
        let record = self.store.state(&key(head)).unwrap();
        record.expect("no record").reserved_at
    }

    /// When the last `ALLOWED` was decided.
    fn allowed_at(&self) -> String {
        let audit = lock(&self.audit);
        let mut latest = audit.iter().rev();
        let allowed = latest.find(|e| matches!(e.decision, Decision::Allowed(_)));
        allowed.expect("nothing was allowed").time.clone()
    }

    fn state(&self, head: &str) -> Option<OperationState> {
        self.store.state(&key(head)).unwrap().map(|r| r.state)
    }

    fn calls(&self) -> usize {
        lock(&self.executor).calls().len()
    }

    fn merged(&self) -> usize {
        lock(&self.executor).merged().len()
    }

    fn audited(&self) -> usize {
        lock(&self.audit).len()
    }
}

#[test]
fn s_da_05_1_duplicate_event_no_duplicate_effect() {
    let world = World::new();
    assert_eq!(world.run(HEAD), Ok(ExecutorOutcome::CompleteAndTrigger));
    let audited = world.audited();
    for _ in 0..3 {
        assert_eq!(world.run(HEAD), Ok(ExecutorOutcome::NoDuplicateEffect));
    }
    assert_eq!((world.calls(), world.audited()), (1, audited));
    assert_eq!(world.state(HEAD), Some(completed()));
}

/// Nothing was allowed in this call, so there is nothing to add to the audit.
#[test]
fn s_da_05_1_known_replay_writes_no_audit() {
    for (settled, expected) in [
        (None, ExecutorOutcome::Reconcile),
        (
            Some(ExecutorOutcome::CompleteAndTrigger),
            ExecutorOutcome::NoDuplicateEffect,
        ),
        (
            Some(ExecutorOutcome::BlockDownstreamAndEscalate),
            ExecutorOutcome::BlockDownstreamAndEscalate,
        ),
    ] {
        let world = World::new();
        let mut store = world.store.clone();
        assert_eq!(store.reserve(&key(HEAD), 1, NOW), Ok(None));
        if let Some(outcome) = settled {
            store.complete(&key(HEAD), 1, outcome, ID).unwrap();
        }
        assert_eq!(world.run(HEAD), Ok(expected));
        assert_eq!((world.calls(), world.audited()), (0, 0), "{expected:?}");
    }
}

#[test]
fn s_da_05_1_replay_of_blocked_downstream_keeps_result() {
    let mut world = World::new();
    world.post_merge = GateState::Failed;
    let blocked = Ok(ExecutorOutcome::BlockDownstreamAndEscalate);
    assert_eq!(world.run(HEAD), blocked);
    let audited = world.audited();
    // Not even when the check passes by now.
    world.post_merge = GateState::Passed;
    assert_eq!(world.run(HEAD), blocked);
    assert_eq!((world.calls(), world.audited()), (1, audited));
    assert_eq!(world.state(HEAD), Some(escalated()));
}

#[test]
fn s_da_05_2_different_head_is_new_operation() {
    assert_ne!(key(HEAD), key(OTHER_HEAD));
    let world = World::new();
    assert_eq!(world.run(HEAD), Ok(ExecutorOutcome::CompleteAndTrigger));
    lock(&world.executor).set_head_sha(OTHER_HEAD);
    let outcome = world.run(OTHER_HEAD);
    assert_eq!(outcome, Ok(ExecutorOutcome::CompleteAndTrigger));
    assert_eq!(world.merged(), 2);
    for (head, id) in [(HEAD, "decision-2"), (OTHER_HEAD, "decision-4")] {
        let state = settled_by(ExecutorOutcome::CompleteAndTrigger, id);
        assert_eq!(world.state(head), Some(state));
        assert_eq!(world.run(head), Ok(ExecutorOutcome::NoDuplicateEffect));
    }
}

#[test]
fn s_da_05_3_replay_after_inflight_resolves_recorded() {
    for answer in [
        MergeAnswer::UnavailableMerged,
        MergeAnswer::UnavailableNotMerged,
    ] {
        let world = World::new();
        lock(&world.executor).set_answer(answer);
        assert_eq!(world.run(HEAD), Ok(ExecutorOutcome::Reconcile));
        // The executor would answer now, but it is not asked.
        lock(&world.executor).set_answer(MergeAnswer::Merge);
        let audited = world.audited();
        assert_eq!(world.run(HEAD), Ok(ExecutorOutcome::Reconcile));
        assert_eq!((world.calls(), world.audited()), (1, audited));
        assert_eq!(world.state(HEAD), Some(OperationState::InFlight));
    }
}

#[test]
fn s_da_05_3_reissued_grant_cannot_redispatch() {
    for (answer, first, replay) in [
        (
            MergeAnswer::UnavailableNotMerged,
            ExecutorOutcome::Reconcile,
            ExecutorOutcome::Reconcile,
        ),
        (
            MergeAnswer::Merge,
            ExecutorOutcome::CompleteAndTrigger,
            ExecutorOutcome::NoDuplicateEffect,
        ),
    ] {
        let mut world = World::new();
        lock(&world.executor).set_answer(answer);
        assert_eq!(world.run(HEAD), Ok(first));
        world.registry.revoke("grant-1").unwrap();
        world.registry.register_verified(grant(2)).unwrap();
        lock(&world.executor).set_answer(MergeAnswer::Merge);
        assert_eq!(world.run(HEAD), Ok(replay));
        assert_eq!(world.calls(), 1);
        let kept = world.store.state(&key(HEAD)).unwrap().unwrap();
        assert_eq!(kept.grant_version, 1);
    }
}

/// The time of the decision that it was sent for, not of a later look at the clock.
#[test]
fn s_da_05_3_reserved_at_is_when_it_was_allowed() {
    let mut world = World::new();
    lock(&world.executor).set_answer(MergeAnswer::Reject);
    assert!(world.run(HEAD).is_err());
    let refused_at = world.allowed_at();

    lock(&world.executor).set_answer(MergeAnswer::UnavailableNotMerged);
    assert_eq!(world.run(HEAD), Ok(ExecutorOutcome::Reconcile));
    let sent_at = world.allowed_at();
    assert!(refused_at < sent_at, "{refused_at} {sent_at}");
    assert_eq!(world.reserved_at(HEAD), sent_at);

    world.registry.revoke("grant-1").unwrap();
    world.registry.register_verified(grant(2)).unwrap();
    assert_eq!(world.run(HEAD), Ok(ExecutorOutcome::Reconcile));
    assert_eq!(world.reserved_at(HEAD), sent_at);
}

/// The audit may allow it again; how long it has been in flight does not change.
#[test]
fn s_da_05_3_later_allowed_does_not_move_reserved_at() {
    let world = World::new();
    lock(&world.executor).set_answer(MergeAnswer::UnavailableNotMerged);
    assert_eq!(world.run(HEAD), Ok(ExecutorOutcome::Reconcile));
    let sent_at = world.allowed_at();
    let in_flight = world.store.in_flight().unwrap();
    assert_eq!(in_flight.len(), 1);
    assert_eq!(in_flight[0].1.reserved_at, sent_at);

    assert!(matches!(world.decide(HEAD), Decision::Allowed(_)));
    assert!(sent_at < world.allowed_at(), "{sent_at}");
    assert_eq!(world.store.in_flight(), Ok(in_flight));
}

/// Refused for certain, so the operation may be tried again.
#[test]
fn s_da_05_3_rejected_merge_can_be_tried_again() {
    let world = World::new();
    lock(&world.executor).set_answer(MergeAnswer::Reject);
    assert!(matches!(world.run(HEAD), Err(Refusal::Blocked(_))));
    assert_eq!(world.state(HEAD), None);
    lock(&world.executor).set_answer(MergeAnswer::Merge);
    assert_eq!(world.run(HEAD), Ok(ExecutorOutcome::CompleteAndTrigger));
    assert_eq!((world.calls(), world.merged()), (2, 1));
}

#[test]
fn s_da_05_3_unreadable_records_block() {
    let world = World::new();
    assert_eq!(world.run(HEAD), Ok(ExecutorOutcome::CompleteAndTrigger));
    lock(&world.executor).set_head_sha(OTHER_HEAD);
    world.store.set_unavailable(true);
    for head in [HEAD, OTHER_HEAD] {
        assert!(matches!(world.run(head), Err(Refusal::Blocked(_))));
    }
    assert_eq!(world.calls(), 1);
}

/// The test of PD-DA-EXECUTE-APP-01 with this store: all have passed the preflight before
/// any goes on, and the one that merges waits until the others are done.
#[test]
fn s_da_05_3_concurrent_events_merge_once() {
    const RUNS: usize = 4;
    for _ in 0..50 {
        let world = World::new();
        let (preflight, others_are_done) = (Barrier::new(RUNS), Barrier::new(RUNS));
        let one = || {
            let has_merged = Cell::new(false);
            let wait = || {
                has_merged.set(true);
                others_are_done.wait();
            };
            let outcome = world.run_with(HEAD, &Fuse::never(), Some(&preflight), &wait);
            if !has_merged.get() {
                others_are_done.wait();
            }
            outcome
        };
        let outcomes = std::thread::scope(|scope| {
            let threads = [(); RUNS].map(|()| scope.spawn(one));
            threads.map(|thread| thread.join().unwrap())
        });
        assert_eq!((world.calls(), world.merged()), (1, 1), "{outcomes:?}");
        let count = |outcome| outcomes.iter().filter(|o| **o == Ok(outcome)).count();
        assert_eq!(count(ExecutorOutcome::CompleteAndTrigger), 1);
        assert_eq!(count(ExecutorOutcome::Reconcile), RUNS - 1);
        assert_eq!(world.run(HEAD), Ok(ExecutorOutcome::NoDuplicateEffect));
    }
}

/// What the next run may do after a stop, by the record that it finds.
fn check_next_run(world: &World, case: &str) {
    let (calls, merged, state) = (world.calls(), world.merged(), world.state(HEAD));
    let stuck = world.store.in_flight().unwrap();
    let is_stuck = state == Some(OperationState::InFlight);
    assert_eq!(stuck.len(), usize::from(is_stuck), "{case}");
    if state.is_none() {
        assert_eq!(merged, 0, "merged without a record: {case}");
    }
    let outcome = world.run(HEAD);
    match state {
        None => assert_eq!(world.calls(), calls + 1, "{case}"),
        Some(OperationState::InFlight) => {
            assert_eq!(outcome, Ok(ExecutorOutcome::Reconcile), "{case}");
            assert_eq!(world.calls(), calls, "{case}");
        }
        Some(_) => {
            assert_eq!(outcome, Ok(ExecutorOutcome::NoDuplicateEffect), "{case}");
            assert_eq!(world.calls(), calls, "{case}");
        }
    }
    assert!(world.merged() <= 1, "{case}");
}

/// Stops at every moment, and in the run after that at every moment again. The records
/// are kept, which this store does only while the program runs: a restart of the program
/// itself is for the store that replaces it before P3.
#[test]
fn s_da_05_3_stopped_anywhere_never_merges_twice() {
    for answer in [
        MergeAnswer::Merge,
        MergeAnswer::Reject,
        MergeAnswer::UnavailableMerged,
        MergeAnswer::UnavailableNotMerged,
    ] {
        let (mut seen, mut stops) = (Vec::new(), 0);
        for first in 0.. {
            let mut was_stopped = false;
            for second in 0.. {
                let case = format!("{answer:?}, stopped at {first} and {second}");
                let world = World::new();
                lock(&world.executor).set_answer(answer.clone());
                was_stopped = world.run_until(first).is_none();
                let state = world.state(HEAD);
                if !seen.contains(&state) {
                    seen.push(state);
                }
                let is_last = world.run_until(second).is_some();
                check_next_run(&world, &case);
                stops += 1;
                if is_last {
                    break;
                }
            }
            if !was_stopped {
                break;
            }
        }
        // It did stop before, between and, if there is a result, after the records.
        assert!(seen.contains(&None) && seen.contains(&Some(OperationState::InFlight)));
        assert_eq!(
            seen.contains(&Some(completed())),
            answer == MergeAnswer::Merge
        );
        assert!(stops > 50, "{stops}");
    }
}

#[test]
fn s_da_05_4_idempotency_store_no_secret() {
    let world = World::new();
    assert_eq!(world.run(HEAD), Ok(ExecutorOutcome::CompleteAndTrigger));
    lock(&world.executor).set_head_sha(OTHER_HEAD);
    lock(&world.executor).set_answer(MergeAnswer::UnavailableMerged);
    assert_eq!(world.run(OTHER_HEAD), Ok(ExecutorOutcome::Reconcile));
    // These are all the fields there are. The only text among them is a time, and the audit
    // event that settled the operation, which is just its ID.
    for head in [HEAD, OTHER_HEAD] {
        let OperationRecord {
            grant_version,
            reserved_at,
            state,
        } = world.store.state(&key(head)).unwrap().unwrap();
        assert_eq!(grant_version, 1);
        let audit = lock(&world.audit);
        let of_head = |e: &&AuditEvent| e.head_sha.as_deref() == Some(head);
        assert_eq!(reserved_at, audit.iter().find(of_head).unwrap().time);
        match state {
            OperationState::InFlight => assert_eq!(head, OTHER_HEAD),
            OperationState::Completed {
                outcome: ExecutorOutcome::CompleteAndTrigger,
                decision_id,
            } => assert_eq!(decision_id, audit[1].decision_id),
            other => panic!("{other:?}"),
        }
    }
    let held = format!("{:?}", world.store);
    assert!(held.contains(HEAD) && held.contains(OTHER_HEAD), "{held}");
    for text in [SECRET, "grant-1", "agent-x", "owner", "fake-merge"] {
        assert!(!held.contains(text), "{text}: {held}");
    }
}
