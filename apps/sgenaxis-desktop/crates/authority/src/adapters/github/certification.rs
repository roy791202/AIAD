//! Whether the engine is the one that a grant is for: the account of its credential, and the
//! program and the policy that are running.
//!
//! A credential of someone else, or with more rights than it needs, is no valid certificate.
//! What cannot be read is an error. No error says whose credential it is.
use super::cmd::ACCOUNT;
use super::read::Reader;
use super::token::check_credential;
use crate::adapters::seam::{CommandRunner, SecretSource};
use crate::core::contracts::{Action, AuthorityRequest, CertificationStatus, Grant};
use crate::ports::{CertificationPort, PolicyPort, PortError};

/// Whom the engine works as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Actor {
    /// As grants name their subject.
    pub name: String,
    /// Number of the account that the credential has to belong to. Its name proves nothing.
    pub account: u64,
}

pub struct GitHubCertification<'a> {
    runner: &'a dyn CommandRunner,
    secrets: &'a dyn SecretSource,
    actor: Actor,
    policy: &'a dyn PolicyPort,
}

impl<'a> GitHubCertification<'a> {
    /// `policy` tells which program and which policy are running.
    pub fn new(
        runner: &'a dyn CommandRunner,
        secrets: &'a dyn SecretSource,
        actor: Actor,
        policy: &'a dyn PolicyPort,
    ) -> Self {
        Self {
            runner,
            secrets,
            actor,
            policy,
        }
    }
}

impl CertificationPort for GitHubCertification<'_> {
    fn certification(&self, grant: &Grant) -> Result<CertificationStatus, PortError> {
        let _ = grant;
        Err(PortError::Unavailable("not made yet".into()))
    }
}
