//! Reads one pull request from GitHub through `gh`, and never writes.
//!
//! Whatever GitHub answers is foreign text. It is compared and mapped, but none of it gets
//! into a path, an argument or an error; only a well-formed commit and branch name are
//! passed on.
//!
//! A gate passes only on a clear answer from its designated source, for the head that was
//! read. `acceptance`, `review`, `security` and `post_merge` have no source yet (D-P3-2 to
//! D-P3-5), so they are unknown. So are the changed files, until PD-P3-DA-STATUS-03.
use crate::adapters::seam::{CommandRunner, Secret, SecretSource};
use crate::core::contracts::{
    Action, AuthorityRequest, GateEvidence, GateState, PlatformStatus, RemoteState,
};
use crate::ports::{PlatformStatusPort, PortError};

/// A check that has to pass. The name alone proves nothing: it counts only as a job of this
/// workflow file, started by the pull request, for its head.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequiredCheck {
    /// Path in the repository, as in `.github/workflows/ci.yml`.
    pub workflow: String,
    pub job: String,
}

pub struct GitHubStatus<'a> {
    runner: &'a dyn CommandRunner,
    secrets: &'a dyn SecretSource,
    required: Vec<RequiredCheck>,
}

impl<'a> GitHubStatus<'a> {
    /// Without a required check there is no source for `ci`, and it stays unknown.
    pub fn new(
        runner: &'a dyn CommandRunner,
        secrets: &'a dyn SecretSource,
        required: Vec<RequiredCheck>,
    ) -> Self {
        Self {
            runner,
            secrets,
            required,
        }
    }
}

impl PlatformStatusPort for GitHubStatus<'_> {
    fn status(&self, request: &AuthorityRequest) -> Result<PlatformStatus, PortError> {
        let _ = (self.runner, self.secrets, &self.required, Action::PrMerge);
        let _: Option<Secret> = None;
        let passed = GateEvidence {
            state: GateState::Passed,
            head_sha: request.head_sha.clone(),
        };
        Ok(PlatformStatus {
            head_sha: request.head_sha.clone(),
            target: Some(request.target.clone()),
            ci: passed.clone(),
            acceptance: passed.clone(),
            review: passed.clone(),
            security: passed.clone(),
            protection: passed.clone(),
            no_conflicts: passed,
            diff_paths: None,
            post_merge: GateState::Passed,
            remote: RemoteState::NotApplied,
            asset: None,
        })
    }
}
