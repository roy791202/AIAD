//! Domain types. Schema validation is added by PD-DA-CONTRACTS-01.

/// Operation a subject asks for. PD-DA-ASSET-CONTRACTS-01 adds `AssetPublish`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    PrMerge,
}

/// One authority request. Every text field is data, never an instruction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorityRequest {
    pub subject: String,
    pub action: Action,
    /// Repository identity for `pr.merge`.
    pub resource: String,
    /// Target branch for `pr.merge`.
    pub target: String,
    /// `None` when the action is not about a pull request.
    pub pr_number: Option<u64>,
    /// Head the request was made for; `None` when the action has no head.
    pub head_sha: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrantMode {
    A3,
    A4,
    A5,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrantStatus {
    Draft,
    Active,
    Revoked,
}

/// Fields of `authority.schema.json`. Holding a value of this type is not an
/// authorization: only a grant read from the registry counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grant {
    pub grant_id: String,
    pub issuer: String,
    pub subject: String,
    pub action: String,
    pub resource: String,
    pub target: String,
    pub approval_ref: String,
    pub version: u64,
    pub mode: GrantMode,
    pub status: GrantStatus,
    /// RFC 3339, UTC.
    pub valid_from: String,
    /// RFC 3339, UTC.
    pub expires_at: String,
    pub loop_fingerprint: String,
    pub policy_digest: String,
}

/// Why a decision was made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rationale {
    pub reason: String,
    pub evidence_refs: Vec<String>,
}

/// The five decision values of `authority_audit.schema.json`, each with its rationale.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    Allowed(Rationale),
    Denied(Rationale),
    Wait(Rationale),
    Blocked(Rationale),
    Reconcile(Rationale),
}

/// How an operation ended after an `Allowed` decision reached the fake executor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecutorOutcome {
    CompleteAndTrigger,
    BlockDownstream,
    NoDuplicateEffect,
    Reconcile,
}

/// Identity of one operation; equal keys mean the same operation.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct OperationKey(pub String);

/// Fields of `authority_audit.schema.json`; its `reason` and `evidence_refs` are the
/// ones inside `decision`. There is no field for a token by construction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditEvent {
    pub decision_id: String,
    pub subject: String,
    pub action: String,
    pub resource: String,
    pub target: String,
    pub decision: Decision,
    pub operation_key: OperationKey,
    /// RFC 3339, UTC.
    pub time: String,
    pub grant_id: Option<String>,
    pub grant_version: Option<u64>,
    pub head_sha: Option<String>,
    pub policy_digest: String,
    pub loop_fingerprint: String,
    pub external_operation_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IdentityStatus {
    pub verified_issuer: bool,
    pub verified_approval: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CertificationStatus {
    pub valid_certificate: bool,
    pub loop_fingerprint_match: bool,
    pub policy_digest_match: bool,
}

/// Conclusion of one platform gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateState {
    Passed,
    Pending,
    Failed,
    /// The platform gave no clear answer; never read as passed.
    Unknown,
}

/// Authoritative state of the operation on the remote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteState {
    NotApplied,
    Applied { external_operation_id: String },
    Unknown,
}

/// Facts read from the platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatformStatus {
    pub head_sha: Option<String>,
    pub ci: GateState,
    pub review: GateState,
    pub security: GateState,
    pub protection: GateState,
    pub no_conflicts: GateState,
    pub diff_paths: Vec<String>,
    pub post_merge: GateState,
    pub remote: RemoteState,
}

/// Everything one evaluation may look at. `None` means the evidence is missing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestSnapshot {
    pub request: AuthorityRequest,
    /// Current time, RFC 3339 UTC.
    pub now: Option<String>,
    pub grant: Option<Grant>,
    pub identity: Option<IdentityStatus>,
    pub certification: Option<CertificationStatus>,
    pub platform: Option<PlatformStatus>,
}
