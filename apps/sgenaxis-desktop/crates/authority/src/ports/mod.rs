//! Port contracts. Zero infrastructure imports.
//!
//! No method here can get around a platform rule, push over history, let a subject
//! authorize itself or turn autonomy on: the guarantee is structural, not by discipline.

use crate::core::contracts::{
    AuditEvent, AuthorityRequest, AuthorizedMerge, AuthorizedPublish, CertificationStatus,
    ExecutorOutcome, Grant, IdentityStatus, OperationKey, PlatformStatus, PolicyStatus,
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

/// Read-only: nothing here can change a switch, a budget or the protected list.
pub trait PolicyPort {
    fn policy(&self, request: &AuthorityRequest) -> Result<PolicyStatus, PortError>;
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

/// Fake-only in P2. `Rejected` means it certainly had no effect; anything less certain
/// is `Unavailable`.
pub trait MergeExecutorPort {
    /// Takes the token by value, so one token merges at most once. Must reject when its
    /// expected head is not the current head.
    fn apply_merge(&mut self, operation: AuthorizedMerge) -> Result<MergeReceipt, PortError>;
}

/// What the executor reports for a publish; the caller still has to check it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishReceipt {
    pub asset_id: String,
    pub channel: String,
    pub version: String,
    pub digest: String,
    pub external_operation_id: String,
}

/// Fake-only in P2; errors mean the same as for [`MergeExecutorPort`].
pub trait PublishExecutorPort {
    /// Must reject, and publish nothing, when
    /// - the content does not have the digest of the token. That is the digest of what is
    ///   about to be published, taken now: an earlier check says nothing about it;
    /// - the asset has this version with another digest already, in whichever channel. A
    ///   published version is immutable.
    ///
    /// Nothing may come between these checks and the publish. Where that cannot be had, look
    /// at what is published afterwards: if it is something else or cannot be looked at, the
    /// answer is `Unavailable`, never `Rejected`, as whenever it is uncertain whether
    /// anything was published. If it is right, the receipt is the answer as usual.
    fn publish_asset(&mut self, operation: AuthorizedPublish) -> Result<PublishReceipt, PortError>;
}

/// Append-only.
pub trait AuditStorePort {
    /// Never repeats, not even after a restart.
    fn next_decision_id(&mut self) -> Result<String, PortError>;
    fn append(&mut self, event: &AuditEvent) -> Result<(), PortError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OperationState {
    InFlight,
    /// The result, and the audit event that it rests on: of several events only this one
    /// counts.
    Completed {
        outcome: ExecutorOutcome,
        decision_id: String,
    },
}

/// The one record of an operation key. The grant version is content, not part of the key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperationRecord {
    pub grant_version: u64,
    /// Set when the operation is reserved, never changed afterwards. It is from before the
    /// operation was sent, so it shows how long one has been in flight.
    pub reserved_at: String,
    pub state: OperationState,
}

pub trait IdempotencyStorePort {
    fn state(&self, operation_key: &OperationKey) -> Result<Option<OperationRecord>, PortError>;
    /// Records the operation as in flight and returns `None`; if the key already has a
    /// record, for any grant version, changes nothing and returns it. Rejects and changes
    /// nothing when `reserved_at` is not a real UTC time (the audit placeholder is not one).
    fn reserve(
        &mut self,
        operation_key: &OperationKey,
        grant_version: u64,
        reserved_at: &str,
    ) -> Result<Option<OperationRecord>, PortError>;
    /// Accepts only an in-flight record of the same version, and only `CompleteAndTrigger`
    /// or `BlockDownstreamAndEscalate`; otherwise, and for a blank decision ID, rejects and
    /// changes nothing. The result and the ID are stored in one step, never one without the
    /// other.
    fn complete(
        &mut self,
        operation_key: &OperationKey,
        grant_version: u64,
        outcome: ExecutorOutcome,
        decision_id: &str,
    ) -> Result<(), PortError>;
    /// Removes an in-flight record. Only for an executor's `Rejected`; rejects and changes
    /// nothing when there is no record, the version differs or it is completed.
    fn release(
        &mut self,
        operation_key: &OperationKey,
        grant_version: u64,
    ) -> Result<(), PortError>;
    /// Every in-flight `(operation key text, record)`, to find operations that are stuck.
    fn in_flight(&self) -> Result<Vec<(String, OperationRecord)>, PortError>;
}
