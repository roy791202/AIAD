//! Revocation and unclear results. Implemented by PD-DA-RECONCILE-01.
use super::evaluate::EvaluatePorts;
use crate::core::contracts::{AuthorityRequest, ExecutorOutcome, Refusal};
use crate::ports::IdempotencyStorePort;

/// Holds no executor, so reconciling cannot send an operation again.
pub struct ReconcilePorts<'a> {
    pub evidence: EvaluatePorts<'a>,
    pub idempotency: &'a mut dyn IdempotencyStorePort,
}

/// Settles a dispatched operation from the platform's own state.
pub fn reconcile(
    _ports: &mut ReconcilePorts<'_>,
    _request: &AuthorityRequest,
) -> Result<ExecutorOutcome, Refusal> {
    unimplemented!("PD-DA-RECONCILE-01")
}
