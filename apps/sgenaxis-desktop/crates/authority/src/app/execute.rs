//! Preflight and hand-over to the fake executor. Implemented by PD-DA-EXECUTE-APP-01.
use super::evaluate::EvaluatePorts;
use crate::core::contracts::{AuthorityRequest, Decision, ExecutorOutcome};
use crate::ports::{IdempotencyStorePort, MergeExecutorPort};

pub struct ExecutePorts<'a> {
    pub evidence: EvaluatePorts<'a>,
    pub idempotency: &'a mut dyn IdempotencyStorePort,
    pub merge: &'a mut dyn MergeExecutorPort,
}

/// `Err` carries the decision that replaced `decision` when preflight no longer holds.
pub fn execute(
    _ports: &mut ExecutePorts<'_>,
    _request: &AuthorityRequest,
    _decision: &Decision,
) -> Result<ExecutorOutcome, Decision> {
    unimplemented!("PD-DA-EXECUTE-APP-01")
}
