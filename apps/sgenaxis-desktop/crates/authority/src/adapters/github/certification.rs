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
        let unclear =
            || PortError::Unavailable("it is not known whether the certificate is valid".into());
        // Only merging is done with this credential.
        let is_meant = grant.subject == self.actor.name && grant.action == Action::PrMerge.as_str();
        let is_ours = self.is_ours().ok_or_else(unclear)?;
        let has_enough = match check_credential(self.runner, self.secrets, &grant.resource) {
            Ok(()) => true,
            Err(PortError::Rejected(_)) => false,
            Err(PortError::Unavailable(_)) => return Err(unclear()),
        };
        let request = AuthorityRequest {
            subject: grant.subject.clone(),
            action: Action::PrMerge,
            resource: grant.resource.clone(),
            target: grant.target.clone(),
            pr_number: None,
            head_sha: None,
            asset: None,
        };
        let running = self.policy.policy(&request).map_err(|_| unclear())?;
        Ok(CertificationStatus {
            valid_certificate: is_meant && is_ours && has_enough,
            loop_fingerprint_match: grant.loop_fingerprint == running.loop_fingerprint,
            policy_digest_match: grant.policy_digest == running.policy_digest,
        })
    }
}

impl GitHubCertification<'_> {
    /// Whether the credential belongs to the account that the engine works as. `None` if that
    /// cannot be told.
    fn is_ours(&self) -> Option<bool> {
        let account = Reader::new(self.runner, self.secrets)?.get(ACCOUNT)?;
        let is_user = account["type"].as_str()? == "User";
        Some(account["id"].as_u64()? == self.actor.account && is_user)
    }
}
