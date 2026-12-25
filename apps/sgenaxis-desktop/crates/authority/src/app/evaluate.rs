//! Collect evidence, decide, audit.
use crate::core::contracts::{
    AuditEvent, AuthorityRequest, Decision, OperationKey, Rationale, RequestSnapshot,
    AUDIT_DIGEST_PLACEHOLDER, AUDIT_TIME_PLACEHOLDER,
};
use crate::core::evaluator::evaluate_core;
use crate::ports::{
    AuditStorePort, CertificationPort, ClockPort, IdentityPort, PlatformStatusPort, PolicyPort,
    PortError, RegistryPort,
};

/// What deciding needs. It holds no executor, so deciding cannot cause a remote effect.
pub struct EvaluatePorts<'a> {
    pub registry: &'a dyn RegistryPort,
    pub identity: &'a dyn IdentityPort,
    pub certification: &'a dyn CertificationPort,
    pub clock: &'a dyn ClockPort,
    pub policy: &'a dyn PolicyPort,
    pub platform: &'a dyn PlatformStatusPort,
    pub audit: &'a mut dyn AuditStorePort,
}

/// Decides once and records it once. Never allows what could not be recorded.
pub fn evaluate(ports: &mut EvaluatePorts<'_>, request: &AuthorityRequest) -> Decision {
    let snapshot = collect_snapshot(ports, request);
    let decision = evaluate_core(&snapshot);
    match (append_audit(ports, &snapshot, &decision, None), decision) {
        (Err(_), Decision::Allowed(_)) => Decision::Blocked(Rationale {
            reason: "the audit record could not be written".to_owned(),
            evidence_refs: vec!["missing:audit".to_owned()],
        }),
        (_, decision) => decision,
    }
}

/// Reads all the evidence anew; it neither decides nor records. Whatever a port cannot
/// answer is `None`, and the text of its error goes no further.
pub(in crate::app) fn collect_snapshot(
    ports: &EvaluatePorts<'_>,
    request: &AuthorityRequest,
) -> RequestSnapshot {
    let policy = ports.policy.policy(request).ok();
    let platform = ports.platform.status(request).ok();
    let grant = ports.registry.grant(request).ok().flatten();
    let identity = grant.as_ref().map(|g| ports.identity.verify(g));
    let certification = grant.as_ref().map(|g| ports.certification.certification(g));
    RequestSnapshot {
        request: request.clone(),
        // Last, so that a grant that expires while the rest is read has expired.
        now: ports.clock.now_utc().ok(),
        grant,
        identity: identity.and_then(Result::ok),
        certification: certification.and_then(Result::ok),
        policy,
        platform,
    }
}

/// Records the decision made from the snapshot. The only place that fills in placeholders:
/// where the clock or the policy gave nothing usable, the event says so, and a `WAIT` or
/// `RECONCILE` is recorded as `BLOCKED`, because the format has no other way to keep it.
/// An `ALLOWED` is refused then. Returns the decision ID of the event.
pub(in crate::app) fn append_audit(
    ports: &mut EvaluatePorts<'_>,
    snapshot: &RequestSnapshot,
    decision: &Decision,
    external_operation_id: Option<&str>,
) -> Result<String, PortError> {
    let decision_id = ports.audit.next_decision_id()?;
    let event = audit_event(snapshot, decision, external_operation_id, decision_id);
    event
        .validate()
        .map_err(|_| PortError::Rejected("audit event is not valid".to_owned()))?;
    ports.audit.append(&event)?;
    Ok(event.decision_id)
}

fn audit_event(
    snapshot: &RequestSnapshot,
    decision: &Decision,
    external_operation_id: Option<&str>,
    decision_id: String,
) -> AuditEvent {
    let request = &snapshot.request;
    let grant = snapshot.grant.as_ref();
    let mut event = AuditEvent {
        decision_id,
        subject: recorded_name(&request.subject),
        action: request.action.as_str().to_owned(),
        resource: recorded_name(&request.resource),
        target: recorded_name(&request.target),
        decision: decision.clone(),
        operation_key: OperationKey::for_request(request),
        time: AUDIT_TIME_PLACEHOLDER.to_owned(),
        grant_id: grant.map(|g| g.grant_id.clone()),
        // A version that the format cannot hold must not cost the whole record.
        grant_version: grant
            .map(|g| g.version)
            .filter(|v| i64::try_from(*v).is_ok()),
        head_sha: request.head_sha.clone(),
        policy_digest: AUDIT_DIGEST_PLACEHOLDER.to_owned(),
        loop_fingerprint: AUDIT_DIGEST_PLACEHOLDER.to_owned(),
        external_operation_id: external_operation_id.map(str::to_owned),
    };
    let mut missing = Vec::new();
    let now = snapshot.now.as_deref();
    match now.filter(|now| is_real(&event, now, SAMPLE_HASH, SAMPLE_HASH)) {
        Some(now) => event.time = now.to_owned(),
        None => missing.push("missing:clock"),
    }
    let policy = snapshot.policy.as_ref();
    match policy.filter(|p| is_real(&event, SAMPLE_TIME, &p.policy_digest, &p.loop_fingerprint)) {
        Some(policy) => {
            event.policy_digest = policy.policy_digest.clone();
            event.loop_fingerprint = policy.loop_fingerprint.clone();
        }
        None => missing.push("missing:policy"),
    }
    if !missing.is_empty() {
        event.decision = with_missing(event.decision, &missing);
    }
    event
}

/// The format needs a text here. A request without one is still recorded.
fn recorded_name(text: &str) -> String {
    if text.is_empty() { "(blank)" } else { text }.to_owned()
}

fn with_missing(decision: Decision, missing: &[&str]) -> Decision {
    let add = |mut rationale: Rationale| {
        for name in missing {
            if !rationale.evidence_refs.iter().any(|r| r == name) {
                rationale.evidence_refs.push((*name).to_owned());
            }
        }
        rationale
    };
    match decision {
        Decision::Allowed(r) => Decision::Allowed(add(r)),
        Decision::Denied(r) => Decision::Denied(add(r)),
        Decision::Wait(r) | Decision::Blocked(r) | Decision::Reconcile(r) => {
            Decision::Blocked(add(r))
        }
    }
}

const SAMPLE_TIME: &str = "2000-01-01T00:00:00Z";
const SAMPLE_HASH: &str = "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff";

/// Whether the audit format takes these as real values for the event. It refuses a wrong
/// form, and a placeholder as well, because nothing is listed as missing here.
fn is_real(event: &AuditEvent, time: &str, policy_digest: &str, loop_fingerprint: &str) -> bool {
    let event = AuditEvent {
        time: time.to_owned(),
        policy_digest: policy_digest.to_owned(),
        loop_fingerprint: loop_fingerprint.to_owned(),
        decision: Decision::Denied(Rationale {
            reason: "sample".to_owned(),
            evidence_refs: Vec::new(),
        }),
        ..event.clone()
    };
    event.validate().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::contracts::{
        Action, CertificationStatus, Grant, IdentityStatus, PlatformStatus, PolicyStatus,
    };

    #[derive(Default)]
    struct Recording(Vec<AuditEvent>);

    impl AuditStorePort for Recording {
        fn next_decision_id(&mut self) -> Result<String, PortError> {
            Ok("decision-1".to_owned())
        }
        fn append(&mut self, event: &AuditEvent) -> Result<(), PortError> {
            self.0.push(event.clone());
            Ok(())
        }
    }

    /// `append_audit` may use the audit port only.
    struct Untouched;

    impl RegistryPort for Untouched {
        fn grant(&self, _: &AuthorityRequest) -> Result<Option<Grant>, PortError> {
            unreachable!()
        }
        fn register_verified(&mut self, _: Grant) -> Result<(), PortError> {
            unreachable!()
        }
        fn revoke(&mut self, _: &str) -> Result<(), PortError> {
            unreachable!()
        }
    }
    impl IdentityPort for Untouched {
        fn verify(&self, _: &Grant) -> Result<IdentityStatus, PortError> {
            unreachable!()
        }
    }
    impl CertificationPort for Untouched {
        fn certification(&self, _: &Grant) -> Result<CertificationStatus, PortError> {
            unreachable!()
        }
    }
    impl ClockPort for Untouched {
        fn now_utc(&self) -> Result<String, PortError> {
            unreachable!()
        }
    }
    impl PolicyPort for Untouched {
        fn policy(&self, _: &AuthorityRequest) -> Result<PolicyStatus, PortError> {
            unreachable!()
        }
    }
    impl PlatformStatusPort for Untouched {
        fn status(&self, _: &AuthorityRequest) -> Result<PlatformStatus, PortError> {
            unreachable!()
        }
    }

    fn snapshot(readable: bool) -> RequestSnapshot {
        RequestSnapshot {
            request: AuthorityRequest {
                subject: "agent-x".to_owned(),
                action: Action::PrMerge,
                resource: "example/repo".to_owned(),
                target: "develop".to_owned(),
                pr_number: Some(7),
                head_sha: Some("1".repeat(40)),
                asset: None,
            },
            now: readable.then(|| "2026-12-15T00:00:00Z".to_owned()),
            grant: None,
            identity: None,
            certification: None,
            policy: readable.then(|| PolicyStatus {
                dispatch_enabled: true,
                budget_available: true,
                policy_digest: "a".repeat(64),
                loop_fingerprint: "b".repeat(64),
                protected_paths: Vec::new(),
            }),
            platform: None,
        }
    }

    fn append(
        snapshot: &RequestSnapshot,
        decision: &Decision,
        external_operation_id: Option<&str>,
    ) -> (Result<String, PortError>, Vec<AuditEvent>) {
        let mut audit = Recording::default();
        let mut ports = EvaluatePorts {
            registry: &Untouched,
            identity: &Untouched,
            certification: &Untouched,
            clock: &Untouched,
            policy: &Untouched,
            platform: &Untouched,
            audit: &mut audit,
        };
        let result = append_audit(&mut ports, snapshot, decision, external_operation_id);
        (result, audit.0)
    }

    fn rationale() -> Rationale {
        Rationale {
            reason: "sample".to_owned(),
            evidence_refs: vec!["missing:clock".to_owned()],
        }
    }

    #[test]
    fn s_da_04_6_append_audit_records_what_it_is_given() {
        let decision = Decision::Reconcile(rationale());
        let (result, events) = append(&snapshot(true), &decision, Some("fake-merge-1"));
        assert_eq!(result, Ok("decision-1".to_owned()));
        assert_eq!(events[0].decision_id, "decision-1");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].decision, decision);
        assert_eq!(
            events[0].external_operation_id.as_deref(),
            Some("fake-merge-1")
        );
        assert_eq!(events[0].time, "2026-12-15T00:00:00Z");
    }

    #[test]
    fn s_da_06_7_placeholder_events_are_blocked_or_denied() {
        let listed = Rationale {
            evidence_refs: vec!["missing:clock".to_owned(), "missing:policy".to_owned()],
            ..rationale()
        };
        for (decision, recorded) in [
            (
                Decision::Denied(rationale()),
                Decision::Denied(listed.clone()),
            ),
            (
                Decision::Blocked(rationale()),
                Decision::Blocked(listed.clone()),
            ),
            (
                Decision::Wait(rationale()),
                Decision::Blocked(listed.clone()),
            ),
            (Decision::Reconcile(rationale()), Decision::Blocked(listed)),
        ] {
            let (result, events) = append(&snapshot(false), &decision, None);
            assert!(result.is_ok());
            assert_eq!(events[0].decision, recorded);
            assert_eq!(events[0].time, AUDIT_TIME_PLACEHOLDER);
            assert_eq!(events[0].policy_digest, AUDIT_DIGEST_PLACEHOLDER);
        }
    }

    /// Checked here, not left to the store: this is what stands before an execution.
    #[test]
    fn s_da_04_6_allowed_is_never_recorded_with_missing_evidence() {
        let clean = Rationale {
            evidence_refs: vec!["grant".to_owned()],
            ..rationale()
        };
        for (readable, rationale) in [(true, rationale()), (false, clean.clone())] {
            let decision = Decision::Allowed(rationale);
            let (result, events) = append(&snapshot(readable), &decision, None);
            assert!(matches!(result, Err(PortError::Rejected(_))));
            assert_eq!(events, []);
        }
        let (result, events) = append(&snapshot(true), &Decision::Allowed(clean), None);
        assert_eq!((result.is_ok(), events.len()), (true, 1));
    }
}
