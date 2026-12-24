//! The list of pull requests (PD-ALERT-BRANCH-PR-01), read with `gh api`.
//!
//! Only GET. The token goes to the runner and nowhere else, and nothing that `gh` or
//! GitHub said is repeated: every error is a fixed text.
use crate::adapters::github::GhRunner;
use crate::ports::{PortError, PullPage, PullRequestPort};
use std::fmt;
use std::time::Duration;

/// Pull requests of one repository.
pub struct GhPulls<R: GhRunner> {
    #[allow(dead_code)]
    runner: R,
    #[allow(dead_code)]
    token: Option<String>,
    #[allow(dead_code)]
    repo: String,
}

impl<R: GhRunner> GhPulls<R> {
    /// `repo` is `owner/name`.
    pub fn new(runner: R, token: Option<String>, repo: &str) -> Self {
        Self {
            runner,
            token: token.filter(|t| !t.is_empty()),
            repo: repo.into(),
        }
    }
}

impl<R: GhRunner> fmt::Debug for GhPulls<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("GhPulls")
    }
}

impl<R: GhRunner> PullRequestPort for GhPulls<R> {
    fn pulls(
        &self,
        _branch: Option<&str>,
        _page: u32,
        _limit: Duration,
    ) -> Result<PullPage, PortError> {
        Err(PortError::Rejected(String::new()))
    }
}
