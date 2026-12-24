//! Port contracts. Zero infrastructure imports.
//!
//! No method here can get around a platform rule, push over history, let a subject
//! authorize itself or turn autonomy on: the guarantee is structural, not by discipline.

use crate::core::contracts::{
    AuditEvent, AuthorityRequest, CertificationStatus, ExecutorOutcome, Grant, IdentityStatus,
    OperationKey, PlatformStatus,
};
use std::fmt;

/// Failure of a port call; adapters map their errors here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PortError {
    /// The dependency cannot answer. Never a reason to allow anything.
    Unavailable(String),
    Rejected(String),
}

impl fmt::Display for PortError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PortError::Unavailable(m) => write!(f, "port unavailable: {m}"),
            PortError::Rejected(m) => write!(f, "port rejected: {m}"),
        }
    }
}

impl std::error::Error for PortError {}

/// Versioned grants; empty unless a verified approval was registered.
pub trait RegistryPort {
    /// The latest grant for exactly this subject, action, resource and target,
    /// whatever its status. No wildcards.
    fn grant(&self, request: &AuthorityRequest) -> Result<Option<Grant>, PortError>;
    /// Must reject a grant whose issuer or approval [`IdentityPort`] does not verify.
    fn register_verified(&mut self, grant: Grant) -> Result<(), PortError>;
    fn revoke(&mut self, grant_id: &str) -> Result<(), PortError>;
}

pub trait IdentityPort {
    /// Whether the grant's issuer and its approval come from the trusted identity service.
    fn verify(&self, grant: &Grant) -> Result<IdentityStatus, PortError>;
}

pub trait CertificationPort {
    fn certification(&self, grant: &Grant) -> Result<CertificationStatus, PortError>;
}

pub trait ClockPort {
    /// Current time as RFC 3339 text in UTC.
    fn now_utc(&self) -> Result<String, PortError>;
}

/// Read-only: the platform is authoritative and is never written through this port.
pub trait PlatformStatusPort {
    fn status(&self, request: &AuthorityRequest) -> Result<PlatformStatus, PortError>;
}

/// What the executor reports for a merge; the caller still has to check it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeReceipt {
    pub merge_sha: String,
    pub target: String,
    pub external_operation_id: String,
}

/// Fake-only in P2. `Unavailable` leaves it unknown whether the merge happened.
pub trait MergeExecutorPort {
    /// Must reject when `expected_head_sha` is empty or is not the current head.
    fn apply_merge(
        &mut self,
        operation_key: &OperationKey,
        expected_head_sha: &str,
        target: &str,
    ) -> Result<MergeReceipt, PortError>;
}

/// What the executor reports for a publish; the caller still has to check it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishReceipt {
    pub version: String,
    pub digest: String,
    pub external_operation_id: String,
}

/// Fake-only in P2. `Unavailable` leaves it unknown whether the publish happened.
pub trait PublishExecutorPort {
    /// A published version is immutable; must never overwrite one.
    fn publish_asset(
        &mut self,
        operation_key: &OperationKey,
        version: &str,
        digest: &str,
    ) -> Result<PublishReceipt, PortError>;
}

/// Append-only.
pub trait AuditStorePort {
    fn append(&mut self, event: &AuditEvent) -> Result<(), PortError>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperationState {
    InFlight,
    Completed(ExecutorOutcome),
}

/// Keyed by operation key and grant version.
pub trait IdempotencyStorePort {
    fn state(
        &self,
        operation_key: &OperationKey,
        grant_version: u64,
    ) -> Result<Option<OperationState>, PortError>;
    /// Marks the operation in flight and returns `None`, or changes nothing and
    /// returns the state already recorded.
    fn reserve(
        &mut self,
        operation_key: &OperationKey,
        grant_version: u64,
    ) -> Result<Option<OperationState>, PortError>;
    fn complete(
        &mut self,
        operation_key: &OperationKey,
        grant_version: u64,
        outcome: ExecutorOutcome,
    ) -> Result<(), PortError>;
}
