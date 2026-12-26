//! Settling an operation that was sent, from what the platform says about it.
use super::evaluate::{append_audit, collect_snapshot, EvaluatePorts};
use crate::core::contracts::{
    is_clear_text, Action, AuditEvent, AuthorityRequest, Decision, ExecutorOutcome, GateState,
    GrantStatus, OperationKey, PlatformStatus, Rationale, Refusal, RemoteState, RequestSnapshot,
};
use crate::ports::{
    AuditStorePort, IdempotencyStorePort, OperationRecord, OperationState, PortError,
};

/// Holds no executor, so reconciling cannot send an operation again.
pub struct ReconcilePorts<'a> {
    pub evidence: EvaluatePorts<'a>,
    pub idempotency: &'a mut dyn IdempotencyStorePort,
}

/// Settles a dispatched operation from the platform's own state. Whatever is not certain
/// stays in flight; nothing is ever released here, because it may still arrive.
///
/// The record is settled once, by whoever completes it. The audit is written before that,
/// so an interrupted or simultaneous call may leave a second event; the one that the record
/// names counts.
pub fn reconcile(
    ports: &mut ReconcilePorts<'_>,
    request: &AuthorityRequest,
) -> Result<ExecutorOutcome, Refusal> {
    if is_mixed(request) {
        return Err(not_on_record());
    }
    let key = OperationKey::for_request(request);
    let version = match sent_version(ports.idempotency.state(&key)) {
        Ok(version) => version,
        Err(answer) => return answer,
    };
    let snapshot = collect_snapshot(&ports.evidence, request);
    // Asking the platform takes time, in which another one may have settled it.
    match sent_version(ports.idempotency.state(&key)) {
        Ok(now) if now == version => {}
        // Sent anew: the evidence may be from before that.
        Ok(_) => return Ok(ExecutorOutcome::Reconcile),
        Err(answer) => return answer,
    }

    let result = match judge(&snapshot, version) {
        Ok(_) if !can_be_final(&ports.evidence, &snapshot) => Ok(ExecutorOutcome::Reconcile),
        result => result,
    };
    let decision = recorded_decision(&result, &snapshot);
    let id = external_id(&snapshot);
    let recorded = append_audit(&mut ports.evidence, &snapshot, &decision, id);
    let Ok(decision_id) = recorded else {
        return Ok(ExecutorOutcome::Reconcile);
    };
    match result {
        Ok(
            outcome @ (ExecutorOutcome::CompleteAndTrigger
            | ExecutorOutcome::BlockDownstreamAndEscalate),
        ) if ports
            .idempotency
            .complete(&key, version, outcome, &decision_id)
            .is_err() =>
        {
            Ok(ExecutorOutcome::Reconcile)
        }
        result => result,
    }
}

/// The grant version of the operation if it is in flight; otherwise the answer to give.
fn sent_version(
    record: Result<Option<OperationRecord>, PortError>,
) -> Result<u64, Result<ExecutorOutcome, Refusal>> {
    match record {
        Ok(Some(OperationRecord {
            grant_version,
            state: OperationState::InFlight,
            ..
        })) => Ok(grant_version),
        Ok(Some(OperationRecord {
            state: OperationState::Completed { outcome, .. },
            ..
        })) => Err(Ok(replayed(outcome))),
        Ok(None) => Err(Err(not_on_record())),
        Err(_) => Err(Ok(ExecutorOutcome::Reconcile)),
    }
}

/// As in `execute`: the answer to an operation that is already settled.
fn replayed(outcome: ExecutorOutcome) -> ExecutorOutcome {
    match outcome {
        ExecutorOutcome::CompleteAndTrigger => ExecutorOutcome::NoDuplicateEffect,
        ExecutorOutcome::BlockDownstreamAndEscalate => outcome,
        // Never a result to keep, so it settles nothing.
        _ => ExecutorOutcome::Reconcile,
    }
}

/// As in `execute`: whether the request fills in fields of another action. Its key leaves
/// them out, so it would find the record of an operation that it does not match.
fn is_mixed(request: &AuthorityRequest) -> bool {
    match request.action {
        Action::PrMerge => request.asset.is_some(),
        Action::AssetPublish => request.pr_number.is_some() || request.head_sha.is_some(),
        _ => false,
    }
}

fn judge(snapshot: &RequestSnapshot, version: u64) -> Result<ExecutorOutcome, Refusal> {
    let request = &snapshot.request;
    let Some(platform) = &snapshot.platform else {
        return Ok(ExecutorOutcome::Reconcile);
    };
    match &platform.remote {
        RemoteState::NotApplied if platform.protection.state == GateState::Failed => {
            Err(Refusal::Blocked(rationale(
                "the platform rejects the operation",
                &["remote:not_applied", "protection:failed"],
            )))
        }
        RemoteState::Applied {
            result_ref, target, ..
        } if *target == request.target => Ok(match platform.post_merge {
            // A failure is one, whatever became of the grant.
            GateState::Failed => ExecutorOutcome::BlockDownstreamAndEscalate,
            GateState::Passed
                if is_what_was_asked_for(request, platform, result_ref)
                    && is_still_granted(snapshot, version) =>
            {
                ExecutorOutcome::CompleteAndTrigger
            }
            _ => ExecutorOutcome::Reconcile,
        }),
        _ => Ok(ExecutorOutcome::Reconcile),
    }
}

fn is_what_was_asked_for(
    request: &AuthorityRequest,
    platform: &PlatformStatus,
    result_ref: &str,
) -> bool {
    is_clear_text(result_ref)
        && match (request.action, &request.asset) {
            (Action::PrMerge, _) => {
                request.head_sha.is_some() && platform.head_sha == request.head_sha
            }
            (Action::AssetPublish, Some(asset)) => asset.digest == result_ref,
            _ => false,
        }
}

/// Whether the grant that it was sent with is the one in force. No version is given out
/// twice for the same target.
fn is_still_granted(snapshot: &RequestSnapshot, version: u64) -> bool {
    let grant = snapshot.grant.as_ref();
    grant.is_some_and(|g| g.version == version && g.status == GrantStatus::Active)
}

/// As in `execute`: whether the snapshot has a real time and policy to record.
/// `append_audit` knows: it refuses an `ALLOWED` with a placeholder.
fn can_be_final(ports: &EvaluatePorts<'_>, snapshot: &RequestSnapshot) -> bool {
    let trial = &mut EvaluatePorts {
        audit: &mut Trial,
        ..*ports
    };
    let sample = Decision::Allowed(rationale("trial", &["trial"]));
    append_audit(trial, snapshot, &sample, None).is_ok()
}

/// Takes events and keeps none.
struct Trial;

impl AuditStorePort for Trial {
    fn next_decision_id(&mut self) -> Result<String, PortError> {
        Ok("trial".to_owned())
    }
    fn append(&mut self, _: &AuditEvent) -> Result<(), PortError> {
        Ok(())
    }
}

/// How the audit format says it. The reason names the outcome that is settled, so that the
/// event can be checked against the record that names it.
fn recorded_decision(
    result: &Result<ExecutorOutcome, Refusal>,
    snapshot: &RequestSnapshot,
) -> Decision {
    let platform = snapshot.platform.as_ref();
    let remote = match platform.map(|p| &p.remote) {
        Some(RemoteState::Applied { .. }) => "remote:applied",
        Some(RemoteState::NotApplied) => "remote:not_applied",
        Some(RemoteState::Unknown) => "remote:unknown",
        None => "missing:platform",
    };
    let post_merge = match platform.map(|p| p.post_merge) {
        Some(GateState::Passed) => "post_merge:passed",
        Some(GateState::Failed) => "post_merge:failed",
        Some(GateState::Pending) => "post_merge:pending",
        _ => "post_merge:unknown",
    };
    let because = |reason| rationale(reason, &[remote, post_merge]);
    match result {
        Err(refusal) => Decision::from(refusal.clone()),
        Ok(ExecutorOutcome::CompleteAndTrigger) => Decision::Allowed(because(
            "COMPLETE_AND_TRIGGER: the platform shows it applied and checked",
        )),
        Ok(ExecutorOutcome::BlockDownstreamAndEscalate) => Decision::Blocked(because(
            "BLOCK_DOWNSTREAM_AND_ESCALATE: the check after the merge failed",
        )),
        Ok(_) => Decision::Reconcile(because("the result is not certain; needs reconciling")),
    }
}

fn external_id(snapshot: &RequestSnapshot) -> Option<&str> {
    match &snapshot.platform.as_ref()?.remote {
        RemoteState::Applied {
            external_operation_id,
            ..
        } => Some(external_operation_id.as_str()).filter(|id| is_clear_text(id)),
        _ => None,
    }
}

fn not_on_record() -> Refusal {
    Refusal::Blocked(rationale(
        "no such operation is on record",
        &["missing:operation_record"],
    ))
}

fn rationale(reason: &str, evidence_refs: &[&str]) -> Rationale {
    Rationale {
        reason: reason.to_owned(),
        evidence_refs: evidence_refs.iter().map(|r| (*r).to_owned()).collect(),
    }
}
