//! Preflight, and handing the operation over to the executor once.
use super::evaluate::{append_audit, collect_snapshot, EvaluatePorts};
use crate::core::contracts::{
    is_clear_text, Action, AuditEvent, AuthorityRequest, Authorization, AuthorizedOperation,
    Decision, ExecutorOutcome, GateState, OperationKey, PlatformStatus, Rationale, Refusal,
    RemoteState, RequestSnapshot,
};
use crate::core::evaluator::authorize;
use crate::ports::{
    AuditStorePort, IdempotencyStorePort, MergeExecutorPort, MergeReceipt, OperationRecord,
    OperationState, PortError, PublishExecutorPort, PublishReceipt,
};

pub struct ExecutePorts<'a> {
    pub evidence: EvaluatePorts<'a>,
    pub idempotency: &'a mut dyn IdempotencyStorePort,
    pub merge: &'a mut dyn MergeExecutorPort,
    /// `None` blocks every `asset.publish`.
    pub publish: Option<&'a mut dyn PublishExecutorPort>,
}

/// `decision` only says that execution was asked for: anyone can build one, so the
/// evidence is read and judged again. `Err` means this call had no effect.
pub fn execute(
    ports: &mut ExecutePorts<'_>,
    request: &AuthorityRequest,
    decision: &Decision,
) -> Result<ExecutorOutcome, Refusal> {
    match decision {
        Decision::Allowed(_) => {}
        Decision::Denied(why) => return Err(Refusal::Denied(why.clone())),
        Decision::Wait(why) => return Err(Refusal::Wait(why.clone())),
        Decision::Blocked(why) => return Err(Refusal::Blocked(why.clone())),
        Decision::Reconcile(_) => return Ok(ExecutorOutcome::Reconcile),
    }
    // A mixed request goes on to `authorize`, which refuses it.
    if !is_mixed(request) {
        let key = OperationKey::for_request(request);
        match ports.idempotency.state(&key) {
            Ok(None) => {}
            Ok(Some(record)) => return Ok(replayed(record)),
            Err(_) => return Err(store_failed()),
        }
    }

    let before = collect_snapshot(&ports.evidence, request);
    let (operation, why) = match authorize(&before) {
        Authorization::Authorized {
            operation,
            rationale,
        } => (operation, rationale),
        Authorization::Refused(refusal) => return Err(refuse(ports, &before, refusal)),
        Authorization::NeedsReconcile(why) => {
            // The outcome is the same whether or not it could be recorded.
            let _ = append_audit(
                &mut ports.evidence,
                &before,
                &Decision::Reconcile(why),
                None,
            );
            return Ok(ExecutorOutcome::Reconcile);
        }
    };
    if request.action == Action::AssetPublish && ports.publish.is_none() {
        let refusal = blocked(
            "no publish executor is connected",
            "missing:publish_executor",
        );
        return Err(refuse(ports, &before, refusal));
    }

    let allowed = append_audit(&mut ports.evidence, &before, &Decision::Allowed(why), None);
    let Ok(allowed_id) = allowed else {
        return Err(blocked(
            "the audit record could not be written",
            "missing:audit",
        ));
    };
    let (key, version) = match &operation {
        AuthorizedOperation::Merge(token) => (token.operation_key().clone(), token.grant_version()),
        AuthorizedOperation::Publish(token) => {
            (token.operation_key().clone(), token.grant_version())
        }
    };
    // From before it is sent. Without a time the store refuses, and nothing is sent.
    let reserved_at = before.now.as_deref().unwrap_or_default();
    match ports.idempotency.reserve(&key, version, reserved_at) {
        Ok(None) => {}
        Ok(Some(record)) => {
            let cause = match record.state {
                OperationState::InFlight => "record:in_flight",
                OperationState::Completed { .. } => "record:completed",
            };
            record_not_sent(ports, &before, cause, &allowed_id);
            return Ok(replayed(record));
        }
        Err(_) => {
            record_not_sent(ports, &before, "reserve:failed", &allowed_id);
            return Err(store_failed());
        }
    }

    let sent = match operation {
        AuthorizedOperation::Merge(token) => ports.merge.apply_merge(token).map(Receipt::Merge),
        AuthorizedOperation::Publish(token) => match &mut ports.publish {
            Some(publish) => publish.publish_asset(token).map(Receipt::Publish),
            // Checked above. Nothing was sent, so nothing stays in flight.
            None => Err(PortError::Rejected("not connected".to_owned())),
        },
    };
    let receipt = match sent {
        Ok(receipt) => receipt,
        Err(PortError::Rejected(_)) => {
            // If this fails the record stays in flight, for the Owner to look at.
            let _ = ports.idempotency.release(&key, version);
            let refusal = blocked(
                match request.action {
                    Action::AssetPublish => "the executor refused the publish",
                    _ => "the executor refused the merge",
                },
                "executor:rejected",
            );
            return Err(refuse(ports, &before, refusal));
        }
        Err(PortError::Unavailable(_)) => {
            let after = collect_snapshot(&ports.evidence, request);
            let why = rationale(
                "no answer from the executor; needs reconciling",
                &[remote_ref(&after)],
            );
            let _ = append_audit(&mut ports.evidence, &after, &Decision::Reconcile(why), None);
            return Ok(ExecutorOutcome::Reconcile);
        }
    };

    let after = collect_snapshot(&ports.evidence, request);
    let outcome = if can_be_final(&ports.evidence, &after) {
        judge(&before, &after, &receipt)
    } else {
        ExecutorOutcome::Reconcile
    };
    let id = Some(receipt.external_operation_id()).filter(|id| is_clear_text(id));
    let decision = result_decision(outcome, &after);
    // The record names the event of this result, so that one counts and no other does.
    let is_settled = match append_audit(&mut ports.evidence, &after, &decision, id) {
        Ok(decision_id) if outcome != ExecutorOutcome::Reconcile => ports
            .idempotency
            .complete(&key, version, outcome, &decision_id)
            .is_ok(),
        _ => false,
    };
    Ok(if is_settled {
        outcome
    } else {
        ExecutorOutcome::Reconcile
    })
}

/// Whether the request fills in fields of another action. Its key leaves them out, so it
/// would find the record of an operation that it does not match.
fn is_mixed(request: &AuthorityRequest) -> bool {
    match request.action {
        Action::PrMerge => request.asset.is_some(),
        Action::AssetPublish => request.pr_number.is_some() || request.head_sha.is_some(),
        _ => false,
    }
}

/// The answer to an operation that is already on record.
fn replayed(record: OperationRecord) -> ExecutorOutcome {
    let OperationState::Completed { outcome, .. } = record.state else {
        return ExecutorOutcome::Reconcile;
    };
    match outcome {
        ExecutorOutcome::CompleteAndTrigger => ExecutorOutcome::NoDuplicateEffect,
        ExecutorOutcome::BlockDownstreamAndEscalate => outcome,
        // Never a result to keep, so it settles nothing.
        _ => ExecutorOutcome::Reconcile,
    }
}

/// What the executor says it did.
enum Receipt {
    Merge(MergeReceipt),
    Publish(PublishReceipt),
}

impl Receipt {
    fn external_operation_id(&self) -> &str {
        match self {
            Receipt::Merge(receipt) => &receipt.external_operation_id,
            Receipt::Publish(receipt) => &receipt.external_operation_id,
        }
    }

    /// Whether the receipt, the request and the platform name the same operation.
    fn is_confirmed(&self, request: &AuthorityRequest, platform: &PlatformStatus) -> bool {
        let RemoteState::Applied {
            result_ref, target, ..
        } = &platform.remote
        else {
            return false;
        };
        let is_ours = match self {
            Receipt::Merge(receipt) => {
                *result_ref == receipt.merge_sha
                    && receipt.target == request.target
                    && platform.head_sha == request.head_sha
            }
            Receipt::Publish(receipt) => {
                let is_asked = |version: &str, digest: &str| {
                    request
                        .asset
                        .as_ref()
                        .is_some_and(|a| a.version == version && a.digest == digest)
                };
                *result_ref == receipt.digest
                    && receipt.channel == request.target
                    && receipt.asset_id == request.resource
                    && is_asked(&receipt.version, &receipt.digest)
                    && platform
                        .asset
                        .as_ref()
                        .is_some_and(|a| is_asked(&a.version, &a.digest))
            }
        };
        is_ours
            && *target == request.target
            && is_clear_text(result_ref)
            && is_clear_text(self.external_operation_id())
    }
}

/// What came of an operation that the executor says it did. Anything unclear is
/// `Reconcile`.
fn judge(before: &RequestSnapshot, after: &RequestSnapshot, receipt: &Receipt) -> ExecutorOutcome {
    let Some(platform) = &after.platform else {
        return ExecutorOutcome::Reconcile;
    };
    let is_ours = receipt.is_confirmed(&after.request, platform);
    match platform.post_merge {
        GateState::Failed if is_ours => ExecutorOutcome::BlockDownstreamAndEscalate,
        // As in `reconcile`: a grant revoked or issued anew since then settles nothing.
        GateState::Passed if is_ours && after.grant == before.grant => {
            ExecutorOutcome::CompleteAndTrigger
        }
        _ => ExecutorOutcome::Reconcile,
    }
}

/// Whether the snapshot has a real time and policy to record. `append_audit` knows: it
/// refuses an `ALLOWED` with a placeholder.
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

/// How the audit format says it.
fn result_decision(outcome: ExecutorOutcome, after: &RequestSnapshot) -> Decision {
    let post_merge = match after.platform.as_ref().map(|p| p.post_merge) {
        Some(GateState::Passed) => "post_merge:passed",
        Some(GateState::Failed) => "post_merge:failed",
        Some(GateState::Pending) => "post_merge:pending",
        _ => "post_merge:unknown",
    };
    let (name, done) = match after.request.action {
        Action::AssetPublish => ("publish", "published"),
        _ => ("merge", "merged"),
    };
    let because = |reason: &str| rationale(reason, &[remote_ref(after), post_merge]);
    match outcome {
        ExecutorOutcome::CompleteAndTrigger => Decision::Allowed(because(&format!(
            "COMPLETE_AND_TRIGGER: {done} and checked"
        ))),
        ExecutorOutcome::BlockDownstreamAndEscalate => Decision::Blocked(because(&format!(
            "BLOCK_DOWNSTREAM_AND_ESCALATE: the check after the {name} failed"
        ))),
        _ => Decision::Reconcile(because("the result is not certain; needs reconciling")),
    }
}

fn remote_ref(snapshot: &RequestSnapshot) -> &'static str {
    match snapshot.platform.as_ref().map(|p| &p.remote) {
        Some(RemoteState::Applied { .. }) => "remote:applied",
        Some(RemoteState::NotApplied) => "remote:not_applied",
        Some(RemoteState::Unknown) => "remote:unknown",
        None => "missing:platform",
    }
}

/// Records the refusal and hands it back. It stands even if it could not be recorded.
fn refuse(ports: &mut ExecutePorts<'_>, snapshot: &RequestSnapshot, refusal: Refusal) -> Refusal {
    let decision = Decision::from(refusal.clone());
    let _ = append_audit(&mut ports.evidence, snapshot, &decision, None);
    refusal
}

/// Says that this call did not send what it had just recorded as `ALLOWED`; another call may
/// have. The answer is the same whether or not it could be recorded.
fn record_not_sent(
    ports: &mut ExecutePorts<'_>,
    snapshot: &RequestSnapshot,
    cause: &str,
    allowed_id: &str,
) {
    let why = rationale(
        "NOT_SENT: allowed, but this call did not hand it to the executor",
        &[
            "dispatch:not_sent",
            cause,
            &format!("decision:{allowed_id}"),
        ],
    );
    let _ = append_audit(&mut ports.evidence, snapshot, &Decision::Blocked(why), None);
}

fn store_failed() -> Refusal {
    blocked("the operation record is unavailable", "missing:idempotency")
}

fn blocked(reason: &str, evidence_ref: &str) -> Refusal {
    Refusal::Blocked(rationale(reason, &[evidence_ref]))
}

fn rationale(reason: &str, evidence_refs: &[&str]) -> Rationale {
    Rationale {
        reason: reason.to_owned(),
        evidence_refs: evidence_refs.iter().map(|r| (*r).to_owned()).collect(),
    }
}
