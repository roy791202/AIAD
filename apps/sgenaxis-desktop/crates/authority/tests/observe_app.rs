//! `app::observe`: what it records, that it agrees with `evaluate`, and that nothing else
//! happens.
mod support;

use eluslot_authority::adapters::idempotency_mem::InMemoryIdempotencyStore;
use eluslot_authority::adapters::merge_fake::FakeMergeExecutor;
use eluslot_authority::app::evaluate::{evaluate, EvaluatePorts};
use eluslot_authority::app::execute::{execute, ExecutePorts};
use eluslot_authority::app::observe::{observe, Observation};
use eluslot_authority::core::contracts::*;
use eluslot_authority::ports::*;
use std::cell::Cell;
use support::{qualified_merge_snapshot, HEAD};

/// Looks like a token; must never come out anywhere.
const SECRET: &str = "ghp_FAKE0SECRET0FOR0TESTS";
const OTHER_HEAD: &str = "2222222222222222222222222222222222222222";

/// Answers every reading port from one snapshot; `None` is a port that cannot answer.
struct Evidence {
    snapshot: RequestSnapshot,
    /// How often the policy and the platform were asked.
    reads: Cell<(u32, u32)>,
}

impl Evidence {
    fn new(snapshot: RequestSnapshot) -> Self {
        let reads = Cell::default();
        Self { snapshot, reads }
    }
}

fn answer<T: Clone>(known: &Option<T>) -> Result<T, PortError> {
    known.clone().ok_or(PortError::Unavailable(SECRET.into()))
}

impl RegistryPort for Evidence {
    fn grant(&self, _: &AuthorityRequest) -> Result<Option<Grant>, PortError> {
        Ok(self.snapshot.grant.clone())
    }
    fn register_verified(&mut self, _: Grant) -> Result<(), PortError> {
        unreachable!()
    }
    fn revoke(&mut self, _: &str) -> Result<(), PortError> {
        unreachable!()
    }
}
impl IdentityPort for Evidence {
    fn verify(&self, _: &Grant) -> Result<IdentityStatus, PortError> {
        answer(&self.snapshot.identity)
    }
}
impl CertificationPort for Evidence {
    fn certification(&self, _: &Grant) -> Result<CertificationStatus, PortError> {
        answer(&self.snapshot.certification)
    }
}
impl ClockPort for Evidence {
    fn now_utc(&self) -> Result<String, PortError> {
        answer(&self.snapshot.now)
    }
}
impl PolicyPort for Evidence {
    fn policy(&self, _: &AuthorityRequest) -> Result<PolicyStatus, PortError> {
        let (policy, platform) = self.reads.get();
        self.reads.set((policy + 1, platform));
        answer(&self.snapshot.policy)
    }
}
impl PlatformStatusPort for Evidence {
    fn status(&self, _: &AuthorityRequest) -> Result<PlatformStatus, PortError> {
        let (policy, platform) = self.reads.get();
        self.reads.set((policy, platform + 1));
        answer(&self.snapshot.platform)
    }
}

/// Keeps what a real store would accept; can fail at either step.
#[derive(Default)]
struct Audit {
    events: Vec<AuditEvent>,
    fail_id: bool,
    fail_append: bool,
}

impl AuditStorePort for Audit {
    fn next_decision_id(&mut self) -> Result<String, PortError> {
        if self.fail_id {
            return Err(PortError::Unavailable(SECRET.into()));
        }
        Ok(format!("decision-{}", self.events.len() + 1))
    }
    fn append(&mut self, event: &AuditEvent) -> Result<(), PortError> {
        if self.fail_append {
            return Err(PortError::Rejected(SECRET.into()));
        }
        assert_eq!(event.validate(), Ok(()), "{event:?}");
        assert!(!format!("{:?}", event.to_fields()).contains(SECRET));
        self.events.push(event.clone());
        Ok(())
    }
}

fn ports<'a>(evidence: &'a Evidence, audit: &'a mut Audit) -> EvaluatePorts<'a> {
    EvaluatePorts {
        registry: evidence,
        identity: evidence,
        certification: evidence,
        clock: evidence,
        policy: evidence,
        platform: evidence,
        audit,
    }
}

fn with_dispatch(mut snapshot: RequestSnapshot, enabled: bool) -> Evidence {
    if let Some(policy) = &mut snapshot.policy {
        policy.dispatch_enabled = enabled;
    }
    Evidence::new(snapshot)
}

/// The observation, and the one event that it has to leave.
fn observed(snapshot: &RequestSnapshot) -> (Observation, AuditEvent) {
    let evidence = with_dispatch(snapshot.clone(), false);
    let mut audit = Audit::default();
    let seen = observe(&mut ports(&evidence, &mut audit), &snapshot.request).unwrap();
    assert_eq!(audit.events.len(), 1);
    (seen, audit.events.remove(0))
}

/// The decision of the formal entry, and its event.
fn evaluated(snapshot: &RequestSnapshot, dispatch: bool) -> (Decision, AuditEvent) {
    let evidence = with_dispatch(snapshot.clone(), dispatch);
    let mut audit = Audit::default();
    let decision = evaluate(&mut ports(&evidence, &mut audit), &snapshot.request);
    (decision, audit.events.remove(0))
}

fn parts(decision: &Decision) -> (&'static str, &Rationale) {
    match decision {
        Decision::Allowed(why) => ("ALLOWED", why),
        Decision::Denied(why) => ("DENIED", why),
        Decision::Wait(why) => ("WAIT", why),
        Decision::Blocked(why) => ("BLOCKED", why),
        Decision::Reconcile(why) => ("RECONCILE", why),
    }
}

/// What the event says behind such a prefix.
fn listed<'a>(event: &'a AuditEvent, prefix: &str) -> Vec<&'a str> {
    let refs = parts(&event.decision).1.evidence_refs.iter();
    refs.filter_map(|r| r.strip_prefix(prefix)).collect()
}

fn changed(change: impl Fn(&mut RequestSnapshot)) -> RequestSnapshot {
    let mut snapshot = qualified_merge_snapshot();
    change(&mut snapshot);
    snapshot
}

fn on_policy(change: impl Fn(&mut PolicyStatus)) -> RequestSnapshot {
    changed(|s| change(s.policy.as_mut().unwrap()))
}

fn on_platform(change: impl Fn(&mut PlatformStatus)) -> RequestSnapshot {
    changed(|s| change(s.platform.as_mut().unwrap()))
}

fn on_grant(change: impl Fn(&mut Grant)) -> RequestSnapshot {
    changed(|s| change(s.grant.as_mut().unwrap()))
}

/// Every kind of evidence, right, wrong and missing, and more than one of them.
fn cases() -> Vec<(&'static str, &'static str, RequestSnapshot)> {
    vec![
        ("in order", "ALLOWED", qualified_merge_snapshot()),
        ("no grant", "DENIED", changed(|s| s.grant = None)),
        (
            "revoked",
            "DENIED",
            on_grant(|g| g.status = GrantStatus::Revoked),
        ),
        (
            "expired",
            "DENIED",
            on_grant(|g| g.expires_at = "2026-12-14T00:00:00Z".into()),
        ),
        ("another subject", "DENIED", {
            on_grant(|g| g.subject = "agent-y".into())
        }),
        ("no identity", "DENIED", changed(|s| s.identity = None)),
        (
            "no certification",
            "DENIED",
            changed(|s| s.certification = None),
        ),
        (
            "invalid certificate",
            "BLOCKED",
            changed(|s| s.certification.as_mut().unwrap().valid_certificate = false),
        ),
        ("no clock", "DENIED", changed(|s| s.now = None)),
        (
            "no budget",
            "DENIED",
            on_policy(|p| p.budget_available = false),
        ),
        (
            "no protected paths",
            "DENIED",
            on_policy(|p| p.protected_paths.clear()),
        ),
        (
            "another digest",
            "BLOCKED",
            on_policy(|p| p.policy_digest = "c".repeat(64)),
        ),
        (
            "unusable digest",
            "DENIED",
            on_policy(|p| p.policy_digest = "x".into()),
        ),
        ("no platform", "BLOCKED", changed(|s| s.platform = None)),
        (
            "failed",
            "BLOCKED",
            on_platform(|p| p.ci.state = GateState::Failed),
        ),
        (
            "pending",
            "WAIT",
            on_platform(|p| p.ci.state = GateState::Pending),
        ),
        (
            "two pending",
            "WAIT",
            on_platform(|p| {
                p.ci.state = GateState::Pending;
                p.review.state = GateState::Pending;
            }),
        ),
        (
            "pending and failed",
            "BLOCKED",
            on_platform(|p| {
                p.ci.state = GateState::Pending;
                p.review.state = GateState::Failed;
            }),
        ),
        (
            "another head",
            "BLOCKED",
            on_platform(|p| p.ci.head_sha = Some(OTHER_HEAD.into())),
        ),
        (
            "protected path",
            "DENIED",
            on_platform(|p| p.diff_paths = Some(vec!["docs/board.json".into(), "x".into()])),
        ),
        (
            "forbidden action",
            "DENIED",
            changed(|s| s.request.action = Action::Forbidden(ForbiddenAction::ForcePush)),
        ),
        (
            "like a credential",
            "DENIED",
            changed(|s| s.request.target = SECRET.into()),
        ),
    ]
}

// --- S-P3-08-7 -----------------------------------------------------------------------------

#[test]
fn s_p3_08_7_observe_records_would_be() {
    let snapshot = qualified_merge_snapshot();
    let (seen, event) = observed(&snapshot);
    assert_eq!(seen.would_be(), "ALLOWED");
    assert_eq!(seen.reasons(), ["all mandatory evidence passed"]);
    assert_eq!(seen.decision_id(), event.decision_id);

    // What really holds is what the formal entry says today, and it is recorded like that.
    let (today, formal) = evaluated(&snapshot, false);
    let (kind, why) = parts(&event.decision);
    assert_eq!(kind, "DENIED");
    assert_eq!(parts(&today).0, "DENIED");
    assert_eq!(why.reason, "dispatch is disabled");
    assert_eq!(why.reason, parts(&today).1.reason);
    assert_eq!(
        why.evidence_refs,
        [
            "mode:observe",
            "would_be:ALLOWED",
            "would_be_reason:all mandatory evidence passed",
        ]
    );
    let decision = event.decision.clone();
    assert_eq!(event, AuditEvent { decision, ..formal });
}

/// For every case the result is the one that `evaluate` gives with dispatch turned on, and
/// the event keeps it with all its reasons beside the real one.
#[test]
fn s_p3_08_7_agrees_with_the_formal_entry() {
    for (name, expected, snapshot) in cases() {
        let (formal, _) = evaluated(&snapshot, true);
        let (kind, why) = parts(&formal);
        assert_eq!(kind, expected, "{name}");
        let (seen, event) = observed(&snapshot);
        assert_eq!(seen.would_be(), kind, "{name}");
        assert_eq!(seen.reasons().join("; "), why.reason, "{name}");
        assert_eq!(listed(&event, "would_be:"), [kind], "{name}");
        assert_eq!(listed(&event, "would_be_reason:"), seen.reasons(), "{name}");
        assert_eq!(listed(&event, "mode:"), ["observe"], "{name}");

        // The rest is the event of the formal entry as it is today.
        let (_, today) = evaluated(&snapshot, false);
        let (kind, why) = parts(&event.decision);
        assert_eq!(kind, "DENIED", "{name}");
        assert_eq!(why.reason, parts(&today.decision).1.reason, "{name}");
        // The formal answer to a withheld request names its fields and its event besides.
        let foreign = ["withheld:", "decision:"];
        for evidence in &parts(&today.decision).1.evidence_refs {
            if !foreign.iter().any(|f| evidence.starts_with(f)) {
                assert!(why.evidence_refs.contains(evidence), "{name}: {evidence}");
            }
        }
        let decision = event.decision.clone();
        assert_eq!(event, AuditEvent { decision, ..today }, "{name}");
        assert!(!format!("{seen:?}").contains(SECRET), "{name}");
    }
}

#[test]
fn s_p3_08_7_formal_events_do_not_look_observed() {
    for (name, _, snapshot) in cases() {
        for dispatch in [false, true] {
            let (_, event) = evaluated(&snapshot, dispatch);
            for prefix in ["mode:", "would_be"] {
                assert!(listed(&event, prefix).is_empty(), "{name}");
            }
        }
    }
}

#[test]
fn s_p3_08_7_evidence_is_read_once() {
    let snapshot = qualified_merge_snapshot();
    let evidence = with_dispatch(snapshot.clone(), false);
    observe(
        &mut ports(&evidence, &mut Audit::default()),
        &snapshot.request,
    )
    .unwrap();
    assert_eq!(evidence.reads.get(), (1, 1));
}

/// Where merging is turned on, or nobody knows whether it is, there is nothing to observe.
#[test]
fn s_p3_08_7_only_while_dispatch_is_known_to_be_off() {
    let unknown = changed(|s| s.policy = None);
    for (snapshot, is_rejected) in [(qualified_merge_snapshot(), true), (unknown, false)] {
        let evidence = with_dispatch(snapshot.clone(), true);
        let mut audit = Audit::default();
        let error = observe(&mut ports(&evidence, &mut audit), &snapshot.request).unwrap_err();
        assert_eq!(matches!(error, PortError::Rejected(_)), is_rejected);
        assert!(!format!("{error:?}").contains(SECRET));
        assert_eq!(audit.events, []);
    }
}

#[test]
fn s_p3_08_7_not_recorded_is_not_observed() {
    let snapshot = qualified_merge_snapshot();
    for fail_id in [true, false] {
        let evidence = with_dispatch(snapshot.clone(), false);
        let mut audit = Audit {
            fail_id,
            fail_append: !fail_id,
            ..Default::default()
        };
        let error = observe(&mut ports(&evidence, &mut audit), &snapshot.request).unwrap_err();
        assert!(matches!(error, PortError::Unavailable(_)), "{error:?}");
        assert!(!format!("{error:?}").contains(SECRET));
        assert_eq!(audit.events, []);
    }
}

/// Lets through one operation a day, as counted in the store that reserves them.
struct OneADay<'a>(&'a InMemoryIdempotencyStore, PolicyStatus);

impl PolicyPort for OneADay<'_> {
    fn policy(&self, request: &AuthorityRequest) -> Result<PolicyStatus, PortError> {
        let used = self.0.state(&OperationKey::for_request(request))?;
        Ok(PolicyStatus {
            budget_available: used.is_none(),
            ..self.1.clone()
        })
    }
}

/// Observing leaves no record, sends nothing and uses up nothing: afterwards the one merge
/// of the day is still there to be made, and made once.
#[test]
fn s_p3_08_7_nothing_is_reserved_sent_or_used_up() {
    let snapshot = qualified_merge_snapshot();
    let request = &snapshot.request;
    let key = OperationKey::for_request(request);
    let mut store = InMemoryIdempotencyStore::default();
    let mut merge = FakeMergeExecutor::new(HEAD);
    let mut audit = Audit::default();

    let policy = |enabled| PolicyStatus {
        dispatch_enabled: enabled,
        ..snapshot.policy.clone().unwrap()
    };
    let evidence = with_dispatch(snapshot.clone(), false);
    let off = OneADay(&store, policy(false));
    for _ in 0..5 {
        let mut ports = ports(&evidence, &mut audit);
        ports.policy = &off;
        let seen = observe(&mut ports, request).unwrap();
        assert_eq!(seen.would_be(), "ALLOWED");
    }
    assert_eq!(audit.events.len(), 5);
    assert_eq!(store.state(&key), Ok(None));
    assert_eq!(store.in_flight(), Ok(vec![]));
    assert_eq!(merge.calls(), []);

    // Turned off, the formal entries refuse, whatever was observed.
    let anyone = Decision::Allowed(Rationale {
        reason: "observed".into(),
        evidence_refs: vec![],
    });
    let mut run = |dispatch: bool| {
        let evidence = with_dispatch(snapshot.clone(), dispatch);
        let mut ports = ExecutePorts {
            evidence: ports(&evidence, &mut audit),
            idempotency: &mut store,
            merge: &mut merge,
            publish: None,
        };
        execute(&mut ports, request, &anyone)
    };
    assert!(matches!(run(false), Err(Refusal::Denied(_))));
    // Turned on, the merge goes out as if nobody had observed.
    run(true).unwrap();
    assert_eq!(merge.calls().len(), 1);
    assert!(store.state(&key).unwrap().is_some());
}

// --- S-P3-08-8 -----------------------------------------------------------------------------

/// Fails to compile when the entry gets another port, or gives back something else.
#[test]
fn s_p3_08_8_observe_ports_have_no_executor() {
    type Observe = for<'a, 'b, 'c> fn(&'a mut EvaluatePorts<'b>, &'c AuthorityRequest) -> Seen;
    type Seen = Result<Observation, PortError>;
    let _: Observe = observe;
    // All fields, by name and type.
    let _ = |ports: EvaluatePorts<'_>| {
        let EvaluatePorts {
            registry,
            identity,
            certification,
            clock,
            policy,
            platform,
            audit,
        } = ports;
        let _: &dyn RegistryPort = registry;
        let _: &dyn IdentityPort = identity;
        let _: &dyn CertificationPort = certification;
        let _: &dyn ClockPort = clock;
        let _: &dyn PolicyPort = policy;
        let _: &dyn PlatformStatusPort = platform;
        let _: &mut dyn AuditStorePort = audit;
    };
    // An observation gives out texts only.
    let _: fn(&Observation) -> &str = Observation::decision_id;
    let _: fn(&Observation) -> &str = Observation::would_be;
    let _: fn(&Observation) -> &[String] = Observation::reasons;
}
