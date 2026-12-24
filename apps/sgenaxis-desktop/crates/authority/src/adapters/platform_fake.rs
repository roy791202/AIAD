//! Platform fake: read-only facts that a test sets, and that may differ from call to call.
use crate::core::contracts::{AuthorityRequest, PlatformStatus};
use crate::ports::{PlatformStatusPort, PortError};
use std::sync::{Mutex, MutexGuard, PoisonError};

pub type PlatformAnswer = Result<PlatformStatus, PortError>;

/// Gets the request and how many calls were answered since the rule was set.
type Rule = Box<dyn Fn(&AuthorityRequest, usize) -> PlatformAnswer + Send>;

struct State {
    rule: Rule,
    answered: usize,
    calls: Vec<AuthorityRequest>,
}

pub struct FakePlatformStatus {
    state: Mutex<State>,
}

impl FakePlatformStatus {
    /// The same status on every call.
    pub fn new(status: PlatformStatus) -> Self {
        Self {
            state: Mutex::new(State {
                rule: Box::new(move |_, _| Ok(status.clone())),
                answered: 0,
                calls: Vec::new(),
            }),
        }
    }

    /// From now on the same status on every call.
    pub fn set_status(&self, status: PlatformStatus) {
        self.set_rule(move |_, _| Ok(status.clone()));
    }

    /// From now on one answer per call, in this order; the last one stays.
    pub fn set_answers(&self, answers: Vec<PlatformAnswer>) {
        self.set_rule(move |_, call| {
            let answer = answers.get(call).or(answers.last()).cloned();
            answer.unwrap_or_else(|| Err(PortError::Unavailable("platform".to_owned())))
        });
    }

    /// From now on whatever the rule says, for a platform that follows what an executor did.
    /// It gets the request and the number of calls answered since it was set.
    pub fn set_rule(
        &self,
        rule: impl Fn(&AuthorityRequest, usize) -> PlatformAnswer + Send + 'static,
    ) {
        let mut state = self.state();
        state.rule = Box::new(rule);
        state.answered = 0;
    }

    /// Every request so far, in order, whatever the answer was.
    pub fn calls(&self) -> Vec<AuthorityRequest> {
        self.state().calls.clone()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl PlatformStatusPort for FakePlatformStatus {
    fn status(&self, request: &AuthorityRequest) -> PlatformAnswer {
        let mut state = self.state();
        state.calls.push(request.clone());
        let call = state.answered;
        state.answered += 1;
        (state.rule)(request, call)
    }
}
