//! Revocation and unclear results. Implemented by PD-DA-RECONCILE-01.
use super::evaluate::EvaluatePorts;
use crate::core::contracts::{AuthorityRequest, Decision, ExecutorOutcome, OperationKey};

/// Settles a dispatched operation from the platform's own state. It is given no
/// executor, so it cannot retry. `Err` carries the decision that ends the operation.
pub fn reconcile(
    _ports: &mut EvaluatePorts<'_>,
    _request: &AuthorityRequest,
    _operation_key: &OperationKey,
) -> Result<ExecutorOutcome, Decision> {
    unimplemented!("PD-DA-RECONCILE-01")
}
