//! What would have been decided if merging were turned on: judged and recorded, nothing else.
//!
//! The entry gets the ports of [`evaluate`](super::evaluate::evaluate), among which there is
//! no idempotency store and no executor, so there is nothing to reserve or to send with.
use super::evaluate::{append_audit, collect_snapshot, EvaluatePorts};
use crate::core::contracts::{AuthorityRequest, Decision, Rationale};
use crate::core::evaluator::evaluate_core;
use crate::ports::PortError;

/// Why a request that looks like a credential is denied; the same as when it is evaluated.
const WITHHELD: &str = "request text looks like a credential; none of it is recorded";

/// One recorded observation. It is not a [`Decision`] and does not hand one out, so it is
/// nothing that could be executed:
///
/// ```compile_fail,E0308
/// use eluslot_authority::app::execute::{execute, ExecutePorts};
/// use eluslot_authority::app::observe::Observation;
/// use eluslot_authority::core::contracts::AuthorityRequest;
/// fn send(ports: &mut ExecutePorts<'_>, request: &AuthorityRequest, seen: &Observation) {
///     let _ = execute(ports, request, seen);
/// }
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observation {
    decision_id: String,
    would_be: &'static str,
    reasons: Vec<String>,
}

impl Observation {
    /// Of the audit event, which is a `DENIED`.
    pub fn decision_id(&self) -> &str {
        &self.decision_id
    }

    /// The name of the decision as the audit format spells it, such as `ALLOWED`.
    pub fn would_be(&self) -> &str {
        self.would_be
    }

    pub fn reasons(&self) -> &[String] {
        &self.reasons
    }
}

/// Judges the request twice from the same evidence: as it is, and as if dispatch were turned
/// on. Records one `DENIED`, which is what really holds, together with the other result.
///
/// Only for a repository that is set to be observed; the caller has to see to that. `Err`
/// means that there is no observation: the policy cannot be read, dispatch is not off, or
/// the event could not be recorded.
pub fn observe(
    ports: &mut EvaluatePorts<'_>,
    request: &AuthorityRequest,
) -> Result<Observation, PortError> {
    let mut snapshot = collect_snapshot(ports, request);
    // Its text was taken out, and what is left says nothing about the request.
    let is_withheld = snapshot.request != *request;
    match &snapshot.policy {
        Some(policy) if !policy.dispatch_enabled => {}
        Some(_) => return Err(PortError::Rejected("dispatch is not disabled".to_owned())),
        None => return Err(PortError::Unavailable("policy".to_owned())),
    }
    let mut judge = |is_open: bool| {
        if is_withheld {
            return Decision::Denied(Rationale {
                reason: WITHHELD.to_owned(),
                evidence_refs: Vec::new(),
            });
        }
        if let Some(policy) = &mut snapshot.policy {
            policy.dispatch_enabled = is_open;
        }
        evaluate_core(&snapshot)
    };
    let (would_be, would_be_why) = named(judge(true));
    let Decision::Denied(mut why) = judge(false) else {
        return Err(PortError::Rejected("it would not be denied".to_owned()));
    };
    // The evaluator joins them like this. A reason with a semicolon of its own takes two.
    let reasons: Vec<String> = would_be_why.split("; ").map(str::to_owned).collect();
    why.evidence_refs.push("mode:observe".to_owned());
    why.evidence_refs.push(format!("would_be:{would_be}"));
    let listed = reasons.iter().map(|r| format!("would_be_reason:{r}"));
    why.evidence_refs.extend(listed);
    let decision_id = append_audit(ports, &snapshot, &Decision::Denied(why), None)
        .map_err(|_| PortError::Unavailable("audit".to_owned()))?;
    Ok(Observation {
        decision_id,
        would_be,
        reasons,
    })
}

fn named(decision: Decision) -> (&'static str, String) {
    match decision {
        Decision::Allowed(why) => ("ALLOWED", why.reason),
        Decision::Denied(why) => ("DENIED", why.reason),
        Decision::Wait(why) => ("WAIT", why.reason),
        Decision::Blocked(why) => ("BLOCKED", why.reason),
        Decision::Reconcile(why) => ("RECONCILE", why.reason),
    }
}
