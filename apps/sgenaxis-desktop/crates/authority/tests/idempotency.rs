//! The operation records, alone and behind `execute`. Only fakes are connected.
mod support;

use eluslot_authority::adapters::certification_fake::FakeCertification;
use eluslot_authority::adapters::clock_fixed::FixedClock;
use eluslot_authority::adapters::idempotency_mem::InMemoryIdempotencyStore;
use eluslot_authority::adapters::identity_mock::MockIdentity;
use eluslot_authority::adapters::merge_fake::{FakeMergeExecutor, MergeAnswer};
use eluslot_authority::adapters::policy_fake::FakePolicy;
use eluslot_authority::adapters::registry_mem::InMemoryRegistry;
use eluslot_authority::app::evaluate::EvaluatePorts;
use eluslot_authority::app::execute::{execute, ExecutePorts};
use eluslot_authority::core::contracts::*;
use eluslot_authority::ports::*;
use std::cell::Cell;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::sync::{Arc, Barrier, Mutex, MutexGuard, PoisonError};
use support::{qualified_merge_snapshot, HEAD};

/// Looks like a token; must never come out anywhere.
const SECRET: &str = "ghp_FAKE0SECRET0FOR0TESTS";
const OTHER_HEAD: &str = "2222222222222222222222222222222222222222";
const COMPLETED: OperationState = OperationState::Completed(ExecutorOutcome::CompleteAndTrigger);
const ESCALATED: OperationState =
    OperationState::Completed(ExecutorOutcome::BlockDownstreamAndEscalate);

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

fn record(grant_version: u64, state: OperationState) -> OperationRecord {
    OperationRecord {
        grant_version,
        state,
    }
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
    for state in [OperationState::InFlight, COMPLETED, ESCALATED] {
        let mut store = InMemoryIdempotencyStore::default();
        assert_eq!(store.state(&key), Ok(None));
        assert_eq!(store.reserve(&key, 2), Ok(None));
        assert_eq!(
            store.state(&key),
            Ok(Some(record(2, OperationState::InFlight)))
        );
        if let OperationState::Completed(outcome) = state {
            store.complete(&key, 2, outcome).unwrap();
        }
        // An older, the same and a newer grant all meet the record that is there.
        for version in [1, 2, 3] {
            assert_eq!(store.reserve(&key, version), Ok(Some(record(2, state))));
            assert_eq!(store.state(&key), Ok(Some(record(2, state))));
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
                        (version, store.reserve(key, version).unwrap())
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
        let kept = Some(record(winners[0], OperationState::InFlight));
        assert_eq!(store.state(&key), Ok(kept));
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
        assert!(is_rejected(store.complete(&key, 1, result)));
    }
    assert!(is_rejected(store.release(&key, 1)));
    assert_eq!(store.state(&key), Ok(None));

    // In flight for version 2: neither another version nor an outcome that settles nothing.
    store.reserve(&key, 2).unwrap();
    for version in [0, 1, 3] {
        for result in results {
            assert!(is_rejected(store.complete(&key, version, result)));
        }
        assert!(is_rejected(store.release(&key, version)));
    }
    for outcome in [
        ExecutorOutcome::Reconcile,
        ExecutorOutcome::NoDuplicateEffect,
    ] {
        assert!(is_rejected(store.complete(&key, 2, outcome)));
    }
    let in_flight = Some(record(2, OperationState::InFlight));
    assert_eq!(store.state(&key), Ok(in_flight));

    // Completed: final, whatever comes.
    for result in results {
        let mut store = InMemoryIdempotencyStore::default();
        store.reserve(&key, 2).unwrap();
        store.complete(&key, 2, result).unwrap();
        for again in results {
            assert!(is_rejected(store.complete(&key, 2, again)));
        }
        assert!(is_rejected(store.release(&key, 2)));
        let kept = Some(record(2, OperationState::Completed(result)));
        assert_eq!(store.state(&key), Ok(kept));
    }

    // Released: as if it had never been there.
    store.release(&key, 2).unwrap();
    assert_eq!(store.state(&key), Ok(None));
    assert_eq!(store.reserve(&key, 3), Ok(None));
}

#[test]
fn s_da_05_3_in_flight_lists_stuck_operations() {
    let mut store = InMemoryIdempotencyStore::default();
    assert_eq!(store.in_flight(), Ok(Vec::new()));
    let heads = ["a", "b", "c", "d", "e", "f"].map(|c| c.repeat(40));
    for (head, version) in heads.iter().zip(1..) {
        store.reserve(&key(head), version).unwrap();
    }
    let [_, completed, _, released, escalated, _] = &heads;
    let result = ExecutorOutcome::CompleteAndTrigger;
    store.complete(&key(completed), 2, result).unwrap();
    store.release(&key(released), 4).unwrap();
    let result = ExecutorOutcome::BlockDownstreamAndEscalate;
    store.complete(&key(escalated), 5, result).unwrap();
    let stuck = [(0, 1), (2, 3), (5, 6)].map(|(i, version)| {
        let key = key(&heads[i]).as_str().to_owned();
        (key, record(version, OperationState::InFlight))
    });
    assert_eq!(store.in_flight(), Ok(stuck.to_vec()));
}

/// A store that cannot answer says so, and what it holds is as before.
#[test]
fn s_da_05_3_unavailable_is_never_no_record() {
    let (kept, new) = (key(HEAD), key(OTHER_HEAD));
    let mut store = InMemoryIdempotencyStore::default();
    store.reserve(&kept, 1).unwrap();
    store.set_unavailable(true);
    for key in [&kept, &new] {
        assert!(is_unavailable(store.state(key)));
        assert!(is_unavailable(store.reserve(key, 1)));
        let result = ExecutorOutcome::CompleteAndTrigger;
        assert!(is_unavailable(store.complete(key, 1, result)));
        assert!(is_unavailable(store.release(key, 1)));
    }
    assert!(is_unavailable(store.in_flight()));
    store.set_unavailable(false);
    let in_flight = record(1, OperationState::InFlight);
    assert_eq!(store.state(&kept), Ok(Some(in_flight)));
    assert_eq!(store.state(&new), Ok(None));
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
    ) -> Result<Option<OperationRecord>, PortError> {
        let inner = &mut self.inner;
        self.fuse
            .around(|| inner.reserve(operation_key, grant_version))
    }
    fn complete(
        &mut self,
        operation_key: &OperationKey,
        grant_version: u64,
        outcome: ExecutorOutcome,
    ) -> Result<(), PortError> {
        let inner = &mut self.inner;
        self.fuse
            .around(|| inner.complete(operation_key, grant_version, outcome))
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

impl AuditStorePort for Fused<'_, &Mutex<Vec<AuditEvent>>> {
    fn next_decision_id(&mut self) -> Result<String, PortError> {
        Ok("decision".to_owned())
    }
    fn append(&mut self, event: &AuditEvent) -> Result<(), PortError> {
        assert_eq!(event.validate(), Ok(()));
        self.fuse.around(|| lock(self.inner).push(event.clone()));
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

struct World {
    registry: InMemoryRegistry,
    identity: MockIdentity,
    certification: FakeCertification,
    clock: FixedClock,
    policy: FakePolicy,
    executor: Mutex<FakeMergeExecutor>,
    store: InMemoryIdempotencyStore,
    audit: Mutex<Vec<AuditEvent>>,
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
            clock: FixedClock::new(sample.now.unwrap()),
            policy,
            executor: Mutex::new(FakeMergeExecutor::new(HEAD)),
            store: InMemoryIdempotencyStore::default(),
            audit: Mutex::default(),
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
        let mut audit = Fused {
            inner: &self.audit,
            fuse,
        };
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
    assert_eq!(world.state(HEAD), Some(COMPLETED));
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
        assert_eq!(store.reserve(&key(HEAD), 1), Ok(None));
        if let Some(outcome) = settled {
            store.complete(&key(HEAD), 1, outcome).unwrap();
        }
        assert_eq!(world.run(HEAD), Ok(expected));
        assert_eq!((world.calls(), world.audited()), (0, 0), "{expected:?}");
    }
}

#[test]
fn s_da_05_1_replay_of_blocked_downstream_keeps_result() {
    let mut world = World::new();
    world.post_merge = GateState::Failed;
    let escalated = Ok(ExecutorOutcome::BlockDownstreamAndEscalate);
    assert_eq!(world.run(HEAD), escalated);
    let audited = world.audited();
    // Not even when the check passes by now.
    world.post_merge = GateState::Passed;
    assert_eq!(world.run(HEAD), escalated);
    assert_eq!((world.calls(), world.audited()), (1, audited));
    assert_eq!(world.state(HEAD), Some(ESCALATED));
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
    for head in [HEAD, OTHER_HEAD] {
        assert_eq!(world.state(head), Some(COMPLETED));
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
            seen.contains(&Some(COMPLETED)),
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
    // These are all the fields there are; none of them can hold a text.
    for head in [HEAD, OTHER_HEAD] {
        let OperationRecord {
            grant_version,
            state: OperationState::InFlight | OperationState::Completed(_),
        } = world.store.state(&key(head)).unwrap().unwrap();
        assert_eq!(grant_version, 1);
    }
    let held = format!("{:?}", world.store);
    assert!(held.contains(HEAD) && held.contains(OTHER_HEAD), "{held}");
    for text in [SECRET, "grant-1", "agent-x", "owner", "fake-merge"] {
        assert!(!held.contains(text), "{text}: {held}");
    }
}
