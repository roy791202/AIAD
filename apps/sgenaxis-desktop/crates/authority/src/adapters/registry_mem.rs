//! In-memory registry of grants. Starts empty; only a verified grant gets in.
use crate::core::contracts::{is_clear_text, AuthorityRequest, Grant, GrantStatus};
use crate::ports::{IdentityPort, PortError, RegistryPort};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Not `Clone`: a copy could register a version that the original already has. Changes
/// take `&mut self`, so the checks and the registration cannot interleave.
pub struct InMemoryRegistry {
    identity: Arc<dyn IdentityPort + Send + Sync>,
    /// In order of registration. Nothing is ever removed.
    grants: Vec<Grant>,
    unavailable: AtomicBool,
}

impl InMemoryRegistry {
    pub fn new(identity: Arc<dyn IdentityPort + Send + Sync>) -> Self {
        Self {
            identity,
            grants: Vec::new(),
            unavailable: AtomicBool::new(false),
        }
    }

    pub fn set_unavailable(&self, unavailable: bool) {
        self.unavailable.store(unavailable, Ordering::SeqCst);
    }

    fn ensure_available(&self) -> Result<(), PortError> {
        if self.unavailable.load(Ordering::SeqCst) {
            return Err(PortError::Unavailable("registry".to_owned()));
        }
        Ok(())
    }
}

/// Every text field, so that no part of a grant can carry a wildcard.
fn has_wildcard(grant: &Grant) -> bool {
    let fields = [
        &grant.grant_id,
        &grant.issuer,
        &grant.subject,
        &grant.action,
        &grant.resource,
        &grant.target,
        &grant.approval_ref,
        &grant.valid_from,
        &grant.expires_at,
        &grant.loop_fingerprint,
        &grant.policy_digest,
    ];
    fields.into_iter().any(|text| text.contains('*'))
}

/// Names are compared and recorded as they are, so one that only looks like another must
/// not get in. Look-alike letters of other scripts are not noticed.
fn check_names(grant: &Grant) -> Result<(), PortError> {
    for (field, text) in [
        ("grant_id", &grant.grant_id),
        ("issuer", &grant.issuer),
        ("subject", &grant.subject),
        ("action", &grant.action),
        ("resource", &grant.resource),
        ("target", &grant.target),
        ("approval_ref", &grant.approval_ref),
    ] {
        if !is_clear_text(text) {
            return Err(rejected(&format!(
                "{field} is blank or contains a character that cannot be seen"
            )));
        }
        if text.trim() != text {
            return Err(rejected(&format!("{field} starts or ends with a space")));
        }
    }
    Ok(())
}

/// An operation key names neither the subject nor the grant, so the version has to tell
/// all grants of a target apart.
fn same_target(a: &Grant, b: &Grant) -> bool {
    a.action == b.action && a.resource == b.resource && a.target == b.target
}

/// The text is fixed, at most with a field name: it never repeats what the grant or another port said.
fn rejected(reason: &str) -> PortError {
    PortError::Rejected(reason.to_owned())
}

impl RegistryPort for InMemoryRegistry {
    fn grant(&self, request: &AuthorityRequest) -> Result<Option<Grant>, PortError> {
        self.ensure_available()?;
        let latest = self.grants.iter().rev().find(|g| {
            g.subject == request.subject
                && g.action == request.action.as_str()
                && g.resource == request.resource
                && g.target == request.target
        });
        Ok(latest.cloned())
    }

    fn register_verified(&mut self, grant: Grant) -> Result<(), PortError> {
        self.ensure_available()?;
        check_names(&grant)?;
        if grant.issuer.to_lowercase() == grant.subject.to_lowercase() {
            return Err(rejected("issuer and subject are the same"));
        }
        if has_wildcard(&grant) {
            return Err(rejected("wildcards are not supported"));
        }
        if i64::try_from(grant.version).is_err() {
            return Err(rejected("version does not fit the audit format"));
        }
        // Otherwise the previous version would stay in force where the grant used to be.
        let mut previous = self.grants.iter().filter(|g| g.grant_id == grant.grant_id);
        if previous.any(|g| g.subject != grant.subject || !same_target(g, &grant)) {
            return Err(rejected("a grant cannot change its scope"));
        }
        // Includes the earlier versions of this grant: their target is the same.
        let related = self.grants.iter().filter(|g| same_target(g, &grant));
        let largest = related.map(|g| g.version).max().unwrap_or(0);
        if grant.version <= largest {
            return Err(rejected("version is not newer"));
        }
        // An identity service that cannot answer has verified nothing.
        match self.identity.verify(&grant) {
            Ok(status) if status.verified_issuer && status.verified_approval => {
                self.grants.push(grant);
                Ok(())
            }
            _ => Err(rejected("issuer or approval is not verified")),
        }
    }

    /// Covers every version registered under this ID.
    fn revoke(&mut self, grant_id: &str) -> Result<(), PortError> {
        self.ensure_available()?;
        let mut known = false;
        for grant in self.grants.iter_mut().filter(|g| g.grant_id == grant_id) {
            grant.status = GrantStatus::Revoked;
            known = true;
        }
        if known {
            Ok(())
        } else {
            Err(rejected("no such grant"))
        }
    }
}
