//! Pure decision rule, and the only way to turn an allowed decision into a token.
use super::contracts::{
    Authorization, AuthorizedOperation, Decision, Rationale, Refusal, RemoteState, RequestSnapshot,
};

pub fn evaluate_core(_snapshot: &RequestSnapshot) -> Decision {
    unimplemented!("PD-DA-EVAL-CORE-01")
}

/// The only function that hands out a token. It always decides first, then checks that
/// the remote has not applied the operation yet.
pub fn authorize(snapshot: &RequestSnapshot) -> Authorization {
    let rationale = match evaluate_core(snapshot) {
        Decision::Allowed(r) => r,
        Decision::Denied(r) => return Authorization::Refused(Refusal::Denied(r)),
        Decision::Wait(r) => return Authorization::Refused(Refusal::Wait(r)),
        Decision::Blocked(r) => return Authorization::Refused(Refusal::Blocked(r)),
        Decision::Reconcile(r) => return Authorization::NeedsReconcile(r),
    };
    if !matches!(&snapshot.platform, Some(p) if p.remote == RemoteState::NotApplied) {
        return Authorization::NeedsReconcile(rationale);
    }
    let operation = snapshot
        .grant
        .as_ref()
        .and_then(|g| AuthorizedOperation::for_allowed_request(&snapshot.request, g.version));
    match operation {
        Some(operation) => Authorization::Authorized {
            operation,
            rationale,
        },
        None => Authorization::Refused(Refusal::Blocked(Rationale {
            reason: "operation fields are missing".to_owned(),
            evidence_refs: vec!["missing:operation_fields".to_owned()],
        })),
    }
}
