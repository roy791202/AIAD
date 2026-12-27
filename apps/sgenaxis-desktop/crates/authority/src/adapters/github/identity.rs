//! Whether the Owner approved a grant, just as it is.
//!
//! The Owner approves with a review of a pull request that changes one file, and this file
//! holds the grant. `approval_ref` tells which review of which commit. All of it is read anew
//! each time, so an approval that was taken back does not count any more, and nor does one of
//! an earlier commit or of another version of the grant.
//!
//! What cannot be read or is not clear is an error, and nobody has a grant by it. No error
//! repeats what the platform or the grant says.
use super::cmd::GRANT_FILE;
use super::content::content_of;
use super::pull::{path_of, Pull, Review};
use super::read::Reader;
use super::text::{is_commit, parsed};
use crate::adapters::seam::{CommandRunner, SecretSource};
use crate::core::contracts::{FieldValue, GateState, Grant, IdentityStatus};
use crate::ports::{IdentityPort, PortError};
use serde_json::Value;
use std::sync::Arc;

/// Much more than a grant needs.
const MAX_BYTES: usize = 16 * 1024;

/// Who may issue and approve grants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Owner {
    /// As grants name their issuer.
    pub name: String,
    /// Number of the account. Its name proves nothing.
    pub account: u64,
}

pub struct GitHubIdentity {
    runner: Arc<dyn CommandRunner + Send + Sync>,
    secrets: Arc<dyn SecretSource + Send + Sync>,
    repository: String,
    owner: Owner,
}

impl GitHubIdentity {
    /// `repository` is the one with the pull requests in which grants are approved.
    pub fn new(
        runner: Arc<dyn CommandRunner + Send + Sync>,
        secrets: Arc<dyn SecretSource + Send + Sync>,
        repository: impl Into<String>,
        owner: Owner,
    ) -> Self {
        Self {
            runner,
            secrets,
            repository: repository.into(),
            owner,
        }
    }
}

impl IdentityPort for GitHubIdentity {
    /// One act proves both: it is the issuer who approves.
    fn verify(&self, grant: &Grant) -> Result<IdentityStatus, PortError> {
        let _ = grant;
        Err(PortError::Unavailable("not made yet".into()))
    }
}
