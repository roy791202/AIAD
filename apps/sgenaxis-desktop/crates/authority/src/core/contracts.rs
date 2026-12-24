//! Domain types. Schema validation is added by PD-DA-CONTRACTS-01.
//!
//! # What the types refuse
//!
//! Each failing example differs from the passing one above it in a single place. Stable
//! `rustdoc` only checks that they fail; the codes are what the compiler reported.
//!
//! A merge needs a token, and only `authorize` hands one out:
//!
//! ```no_run
//! use eluslot_authority::core::contracts::*;
//! use eluslot_authority::core::evaluator::authorize;
//! use eluslot_authority::ports::*;
//!
//! fn run(snapshot: &RequestSnapshot, port: &mut dyn MergeExecutorPort) {
//!     if let Authorization::Authorized { operation: AuthorizedOperation::Merge(token), .. } =
//!         authorize(snapshot)
//!     {
//!         let _ = port.apply_merge(token);
//!     }
//! }
//! ```
//!
//! ```compile_fail,E0451
//! use eluslot_authority::core::contracts::*;
//! use eluslot_authority::core::evaluator::authorize;
//! use eluslot_authority::ports::*;
//!
//! fn run(snapshot: &RequestSnapshot, port: &mut dyn MergeExecutorPort) {
//!     if let Authorization::Authorized { operation: AuthorizedOperation::Merge(token), .. } =
//!         authorize(snapshot)
//!     {
//!         let _ = port.apply_merge(AuthorizedMerge { grant_version: 1, ..token });
//!     }
//! }
//! ```
//!
//! ```compile_fail,E0382
//! use eluslot_authority::core::contracts::*;
//! use eluslot_authority::core::evaluator::authorize;
//! use eluslot_authority::ports::*;
//!
//! fn run(snapshot: &RequestSnapshot, port: &mut dyn MergeExecutorPort) {
//!     if let Authorization::Authorized { operation: AuthorizedOperation::Merge(token), .. } =
//!         authorize(snapshot)
//!     {
//!         let _ = port.apply_merge(token);
//!         let _ = port.apply_merge(token);
//!     }
//! }
//! ```
//!
//! ```compile_fail,E0599
//! use eluslot_authority::core::contracts::*;
//! use eluslot_authority::core::evaluator::authorize;
//! use eluslot_authority::ports::*;
//!
//! fn run(snapshot: &RequestSnapshot, port: &mut dyn MergeExecutorPort) {
//!     if let Authorization::Authorized { operation: AuthorizedOperation::Merge(token), .. } =
//!         authorize(snapshot)
//!     {
//!         let _ = port.apply_merge(token.clone());
//!     }
//! }
//! ```
//!
//! So does a publish:
//!
//! ```no_run
//! use eluslot_authority::core::contracts::*;
//! use eluslot_authority::core::evaluator::authorize;
//! use eluslot_authority::ports::*;
//!
//! fn run(snapshot: &RequestSnapshot, port: &mut dyn PublishExecutorPort) {
//!     if let Authorization::Authorized { operation: AuthorizedOperation::Publish(token), .. } =
//!         authorize(snapshot)
//!     {
//!         let _ = port.publish_asset(token);
//!     }
//! }
//! ```
//!
//! ```compile_fail,E0451
//! use eluslot_authority::core::contracts::*;
//! use eluslot_authority::core::evaluator::authorize;
//! use eluslot_authority::ports::*;
//!
//! fn run(snapshot: &RequestSnapshot, port: &mut dyn PublishExecutorPort) {
//!     if let Authorization::Authorized { operation: AuthorizedOperation::Publish(token), .. } =
//!         authorize(snapshot)
//!     {
//!         let _ = port.publish_asset(AuthorizedPublish { grant_version: 1, ..token });
//!     }
//! }
//! ```
//!
//! ```compile_fail,E0382
//! use eluslot_authority::core::contracts::*;
//! use eluslot_authority::core::evaluator::authorize;
//! use eluslot_authority::ports::*;
//!
//! fn run(snapshot: &RequestSnapshot, port: &mut dyn PublishExecutorPort) {
//!     if let Authorization::Authorized { operation: AuthorizedOperation::Publish(token), .. } =
//!         authorize(snapshot)
//!     {
//!         let _ = port.publish_asset(token);
//!         let _ = port.publish_asset(token);
//!     }
//! }
//! ```
//!
//! ```compile_fail,E0599
//! use eluslot_authority::core::contracts::*;
//! use eluslot_authority::core::evaluator::authorize;
//! use eluslot_authority::ports::*;
//!
//! fn run(snapshot: &RequestSnapshot, port: &mut dyn PublishExecutorPort) {
//!     if let Authorization::Authorized { operation: AuthorizedOperation::Publish(token), .. } =
//!         authorize(snapshot)
//!     {
//!         let _ = port.publish_asset(token.clone());
//!     }
//! }
//! ```
//!
//! Tokens, keys and refusals cannot be made up:
//!
//! ```no_run
//! use eluslot_authority::core::contracts::*;
//! use eluslot_authority::core::evaluator::authorize;
//!
//! fn run(snapshot: &RequestSnapshot, why: Rationale) {
//!     let _ = authorize(snapshot);
//!     let _ = OperationKey::for_request(&snapshot.request);
//!     let _ = Refusal::Blocked(why);
//! }
//! ```
//!
//! ```compile_fail,E0624
//! use eluslot_authority::core::contracts::*;
//! use eluslot_authority::core::evaluator::authorize;
//!
//! fn run(snapshot: &RequestSnapshot, why: Rationale) {
//!     let _ = AuthorizedOperation::for_allowed_request(&snapshot.request, 1);
//!     let _ = OperationKey::for_request(&snapshot.request);
//!     let _ = Refusal::Blocked(why);
//! }
//! ```
//!
//! ```compile_fail,E0423
//! use eluslot_authority::core::contracts::*;
//! use eluslot_authority::core::evaluator::authorize;
//!
//! fn run(snapshot: &RequestSnapshot, why: Rationale) {
//!     let _ = authorize(snapshot);
//!     let _ = OperationKey("x".into());
//!     let _ = Refusal::Blocked(why);
//! }
//! ```
//!
//! ```compile_fail,E0599
//! use eluslot_authority::core::contracts::*;
//! use eluslot_authority::core::evaluator::authorize;
//!
//! fn run(snapshot: &RequestSnapshot, why: Rationale) {
//!     let _ = authorize(snapshot);
//!     let _ = OperationKey::for_request(&snapshot.request);
//!     let _ = Refusal::Allowed(why);
//! }
//! ```

/// Operation a subject asks for. PD-DA-ASSET-CONTRACTS-01 adds `AssetPublish`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    PrMerge,
    /// Only says that something forbidden was asked for: always denied, and no port
    /// can carry it out.
    Forbidden(ForbiddenAction),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForbiddenAction {
    SelfGrant,
    SelfModifyAuthority,
    BypassPlatformProtection,
    ForcePush,
}

impl Action {
    /// The text used in audit events and compared with a grant's `action`.
    pub fn as_str(&self) -> &'static str {
        match self {
            Action::PrMerge => "pr.merge",
            Action::Forbidden(ForbiddenAction::SelfGrant) => "self_grant",
            Action::Forbidden(ForbiddenAction::SelfModifyAuthority) => "self_modify_authority",
            Action::Forbidden(ForbiddenAction::BypassPlatformProtection) => {
                "bypass_platform_protection"
            }
            Action::Forbidden(ForbiddenAction::ForcePush) => "force_push",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetVersion {
    pub version: String,
    pub digest: String,
}

/// One authority request. Every text field is data, never an instruction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorityRequest {
    pub subject: String,
    pub action: Action,
    /// Repository for `pr.merge`, asset ID for `asset.publish`.
    pub resource: String,
    /// Target branch for `pr.merge`, channel for `asset.publish`.
    pub target: String,
    /// `None` when the action is not about a pull request.
    pub pr_number: Option<u64>,
    /// Head the request was made for; `None` when the action has no head.
    pub head_sha: Option<String>,
    /// `None` for `pr.merge`.
    pub asset: Option<AssetVersion>,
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

/// Identity of one operation; equal keys mean the same operation. The text is private,
/// so a key can only come from [`OperationKey::for_request`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct OperationKey(String);

impl OperationKey {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The one way to build a key, shared by audit and execution.
    pub fn for_request(_request: &AuthorityRequest) -> OperationKey {
        unimplemented!("PD-DA-CONTRACTS-01")
    }
}

/// Refusal by `execute` or `reconcile`. It has no `Allowed`, so refusing can never let
/// an operation through, and there is no conversion back from [`Decision`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    Denied(Rationale),
    Wait(Rationale),
    Blocked(Rationale),
}

impl From<Refusal> for Decision {
    fn from(refusal: Refusal) -> Decision {
        match refusal {
            Refusal::Denied(r) => Decision::Denied(r),
            Refusal::Wait(r) => Decision::Wait(r),
            Refusal::Blocked(r) => Decision::Blocked(r),
        }
    }
}

/// Authorization for one merge. Fields stay private and only `Debug` is derived: a copy
/// or a second way to build one would allow a merge that core never decided on.
#[derive(Debug)]
pub struct AuthorizedMerge {
    operation_key: OperationKey,
    grant_version: u64,
    repository: String,
    pr_number: u64,
    expected_head_sha: String,
    target: String,
}

impl AuthorizedMerge {
    pub fn operation_key(&self) -> &OperationKey {
        &self.operation_key
    }
    pub fn grant_version(&self) -> u64 {
        self.grant_version
    }
    pub fn repository(&self) -> &str {
        &self.repository
    }
    pub fn pr_number(&self) -> u64 {
        self.pr_number
    }
    pub fn expected_head_sha(&self) -> &str {
        &self.expected_head_sha
    }
    pub fn target(&self) -> &str {
        &self.target
    }
}

/// Authorization for one publish, with the same limits as [`AuthorizedMerge`].
#[derive(Debug)]
pub struct AuthorizedPublish {
    operation_key: OperationKey,
    grant_version: u64,
    asset_id: String,
    channel: String,
    version: String,
    digest: String,
}

impl AuthorizedPublish {
    pub fn operation_key(&self) -> &OperationKey {
        &self.operation_key
    }
    pub fn grant_version(&self) -> u64 {
        self.grant_version
    }
    pub fn asset_id(&self) -> &str {
        &self.asset_id
    }
    pub fn channel(&self) -> &str {
        &self.channel
    }
    pub fn version(&self) -> &str {
        &self.version
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
}

#[derive(Debug)]
pub enum AuthorizedOperation {
    Merge(AuthorizedMerge),
    Publish(AuthorizedPublish),
}

impl AuthorizedOperation {
    /// The only place that builds a token; only `core::evaluator::authorize` may call it.
    /// `None` when a needed field is missing or empty, or the action has no operation.
    pub(in crate::core) fn for_allowed_request(
        request: &AuthorityRequest,
        grant_version: u64,
    ) -> Option<Self> {
        let filled = |text: &str| (!text.is_empty()).then(|| text.to_owned());
        match request.action {
            Action::PrMerge => Some(Self::Merge(AuthorizedMerge {
                operation_key: OperationKey::for_request(request),
                grant_version,
                repository: filled(&request.resource)?,
                pr_number: request.pr_number?,
                expected_head_sha: filled(request.head_sha.as_deref()?)?,
                target: filled(&request.target)?,
            })),
            _ => None,
        }
    }
}

/// Result of `core::evaluator::authorize`.
#[derive(Debug)]
pub enum Authorization {
    Authorized {
        operation: AuthorizedOperation,
        rationale: Rationale,
    },
    Refused(Refusal),
    /// The decision passed, but the remote is not in the "not applied" state.
    NeedsReconcile(Rationale),
}

/// How an operation that was sent, or already recorded, ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecutorOutcome {
    CompleteAndTrigger,
    BlockDownstreamAndEscalate,
    NoDuplicateEffect,
    Reconcile,
}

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

/// Conclusion of one gate and the head it was reached for; `None` means unknown and
/// never counts as a match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateEvidence {
    pub state: GateState,
    pub head_sha: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetEvidence {
    pub version: String,
    /// Digest the platform holds now.
    pub digest: String,
    pub manifest: GateState,
    /// Combined conclusion of the geometry, visual, runtime… gates.
    pub required_gates: GateState,
}

/// Authoritative state of the operation on the remote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteState {
    NotApplied,
    Applied {
        external_operation_id: String,
        /// Merge SHA for `pr.merge`, published digest for `asset.publish`.
        result_ref: String,
        target: String,
    },
    Unknown,
}

/// Facts read from the platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatformStatus {
    pub head_sha: Option<String>,
    /// The PR's real base branch; `None` when unreadable or for `asset.publish`.
    pub target: Option<String>,
    pub ci: GateEvidence,
    pub acceptance: GateEvidence,
    pub review: GateEvidence,
    pub security: GateEvidence,
    pub protection: GateEvidence,
    pub no_conflicts: GateEvidence,
    /// `None` when unreadable, incomplete, or the head moved while reading. A rename
    /// lists both the old and the new path.
    pub diff_paths: Option<Vec<String>>,
    pub post_merge: GateState,
    pub remote: RemoteState,
    /// `None` for `pr.merge`.
    pub asset: Option<AssetEvidence>,
}

/// The policy in force right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyStatus {
    pub dispatch_enabled: bool,
    pub budget_available: bool,
    pub policy_digest: String,
    pub loop_fingerprint: String,
    pub protected_paths: Vec<String>,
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
    pub policy: Option<PolicyStatus>,
    pub platform: Option<PlatformStatus>,
}

/// One piece of platform evidence the action needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequiredEvidence {
    pub name: &'static str,
    pub state: GateState,
    /// The revision the evidence is bound to is the requested one and the platform's
    /// current one; `false` when any of them is unknown.
    pub revision_matches: bool,
}

impl RequestSnapshot {
    /// Evidence the request's action needs. An empty list means "not defined", never
    /// "everything passed".
    pub fn required_evidence(&self) -> Vec<RequiredEvidence> {
        unimplemented!("PD-DA-EVAL-CORE-01")
    }
}
