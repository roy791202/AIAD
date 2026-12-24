//! Identity fake: verifies only what a fixture listed, and nothing by default.
use crate::core::contracts::{Grant, IdentityStatus};
use crate::ports::{IdentityPort, PortError};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default)]
pub struct MockIdentity {
    issuers: Vec<String>,
    /// `(issuer, approval_ref)`: an approval counts only for the issuer who gave it.
    approvals: Vec<(String, String)>,
    unavailable: AtomicBool,
}

impl MockIdentity {
    pub fn with_issuer(mut self, issuer: &str) -> Self {
        self.issuers.push(issuer.to_owned());
        self
    }

    /// Does not make the issuer itself verified.
    pub fn with_approval(mut self, issuer: &str, approval_ref: &str) -> Self {
        self.approvals
            .push((issuer.to_owned(), approval_ref.to_owned()));
        self
    }

    pub fn set_unavailable(&self, unavailable: bool) {
        self.unavailable.store(unavailable, Ordering::SeqCst);
    }
}

impl IdentityPort for MockIdentity {
    fn verify(&self, grant: &Grant) -> Result<IdentityStatus, PortError> {
        if self.unavailable.load(Ordering::SeqCst) {
            return Err(PortError::Unavailable("identity".to_owned()));
        }
        Ok(IdentityStatus {
            verified_issuer: self.issuers.contains(&grant.issuer),
            verified_approval: self.approvals.iter().any(|(issuer, approval)| {
                *issuer == grant.issuer && *approval == grant.approval_ref
            }),
        })
    }
}
