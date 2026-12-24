//! Policy fake: dispatch and budget are off until a test fixture says otherwise.
use crate::core::contracts::{AuthorityRequest, PolicyStatus};
use crate::ports::{PolicyPort, PortError};
use std::sync::{Mutex, MutexGuard, PoisonError};

pub struct FakePolicy {
    answer: Mutex<Result<PolicyStatus, PortError>>,
}

impl FakePolicy {
    pub fn new(policy_digest: impl Into<String>, loop_fingerprint: impl Into<String>) -> Self {
        Self {
            answer: Mutex::new(Ok(PolicyStatus {
                dispatch_enabled: false,
                budget_available: false,
                policy_digest: policy_digest.into(),
                loop_fingerprint: loop_fingerprint.into(),
                protected_paths: Vec::new(),
            })),
        }
    }

    /// What every later call returns, errors included.
    pub fn set_answer(&self, answer: Result<PolicyStatus, PortError>) {
        *self.answer() = answer;
    }

    fn answer(&self) -> MutexGuard<'_, Result<PolicyStatus, PortError>> {
        self.answer.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl PolicyPort for FakePolicy {
    fn policy(&self, _request: &AuthorityRequest) -> Result<PolicyStatus, PortError> {
        self.answer().clone()
    }
}
