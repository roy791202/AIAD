//! Preflight and hand-over to the fake executor. Implemented by PD-DA-EXECUTE-APP-01.
use super::evaluate::EvaluatePorts;
use crate::core::contracts::{AuthorityRequest, Decision, ExecutorOutcome, Refusal};
use crate::ports::{IdempotencyStorePort, MergeExecutorPort, PublishExecutorPort};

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
    _ports: &mut ExecutePorts<'_>,
    _request: &AuthorityRequest,
    _decision: &Decision,
) -> Result<ExecutorOutcome, Refusal> {
    unimplemented!("PD-DA-EXECUTE-APP-01")
}
