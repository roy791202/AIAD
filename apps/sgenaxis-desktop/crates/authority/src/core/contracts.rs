//! Domain types, and the rules a grant or an audit event read from outside must meet.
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

use std::ops::Range;

/// Operation a subject asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    PrMerge,
    AssetPublish,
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
            Action::AssetPublish => "asset.publish",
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

impl Decision {
    /// The schema's name of the decision, and the rationale.
    fn parts(&self) -> (&'static str, &Rationale) {
        match self {
            Decision::Allowed(r) => ("ALLOWED", r),
            Decision::Denied(r) => ("DENIED", r),
            Decision::Wait(r) => ("WAIT", r),
            Decision::Blocked(r) => ("BLOCKED", r),
            Decision::Reconcile(r) => ("RECONCILE", r),
        }
    }
}

/// Identity of one operation; equal keys mean the same operation. The text is private,
/// so a key can only come from [`OperationKey::for_request`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct OperationKey(String);

impl OperationKey {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The one way to build a key, shared by audit and execution. The subject is left
    /// out: the same operation asked for by someone else is still the same operation.
    pub fn for_request(request: &AuthorityRequest) -> OperationKey {
        let pr_number = request.pr_number.map(|n| n.to_string());
        let head_sha = request.head_sha.as_deref();
        let asset = request.asset.as_ref();
        let details = match request.action {
            Action::PrMerge => vec![pr_number.as_deref(), head_sha],
            Action::AssetPublish => vec![
                asset.map(|a| a.version.as_str()),
                asset.map(|a| a.digest.as_str()),
            ],
            // Never carried out, but audited: keep everything that tells two apart.
            Action::Forbidden(_) => vec![
                pr_number.as_deref(),
                head_sha,
                asset.map(|a| a.version.as_str()),
                asset.map(|a| a.digest.as_str()),
            ],
        };
        let common = [request.action.as_str(), &request.resource, &request.target];
        let segments = common.into_iter().map(Some).chain(details);
        OperationKey(segments.map(key_segment).collect())
    }
}

/// `length:content`, so that content holding a separator cannot imitate two segments;
/// `-` is a missing value, which differs from an empty one.
fn key_segment(content: Option<&str>) -> String {
    content.map_or_else(|| "-".to_owned(), |c| format!("{}:{c}", c.len()))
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
    /// `None` when a needed field is missing or unclear, or the action has no operation.
    pub(in crate::core) fn for_allowed_request(
        request: &AuthorityRequest,
        grant_version: u64,
    ) -> Option<Self> {
        let filled = |text: &str| is_clear_text(text).then(|| text.to_owned());
        match request.action {
            Action::PrMerge => Some(Self::Merge(AuthorizedMerge {
                operation_key: OperationKey::for_request(request),
                grant_version,
                repository: filled(&request.resource)?,
                pr_number: request.pr_number.filter(|number| *number != 0)?,
                expected_head_sha: filled(request.head_sha.as_deref()?)?,
                target: filled(&request.target)?,
            })),
            Action::AssetPublish => Some(Self::Publish(AuthorizedPublish {
                operation_key: OperationKey::for_request(request),
                grant_version,
                asset_id: filled(&request.resource)?,
                channel: filled(&request.target)?,
                version: filled(&request.asset.as_ref()?.version)?,
                digest: filled(&request.asset.as_ref()?.digest)?,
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
        match self.request.action {
            Action::PrMerge => self.merge_evidence(),
            Action::AssetPublish => self.publish_evidence(),
            Action::Forbidden(_) => Vec::new(),
        }
    }

    fn merge_evidence(&self) -> Vec<RequiredEvidence> {
        type Gate = fn(&PlatformStatus) -> &GateEvidence;
        let gates: [(&'static str, Gate); 6] = [
            ("ci", |p| &p.ci),
            ("acceptance", |p| &p.acceptance),
            ("review", |p| &p.review),
            ("security", |p| &p.security),
            ("protection", |p| &p.protection),
            ("no_conflicts", |p| &p.no_conflicts),
        ];
        let head = self.current_head();
        let evidence = gates.map(|(name, gate)| {
            let found = self.platform.as_ref().map(gate);
            let bound_to = found.and_then(|e| known_head(&e.head_sha));
            RequiredEvidence {
                name,
                // A result for no known head is no result.
                state: found
                    .filter(|_| bound_to.is_some())
                    .map_or(GateState::Unknown, |e| e.state),
                revision_matches: head.is_some() && bound_to == head,
            }
        });
        evidence.to_vec()
    }

    /// The protection of the channel has no head to be bound to. All three count only for
    /// the version and digest that the platform holds now.
    fn publish_evidence(&self) -> Vec<RequiredEvidence> {
        let platform = self.platform.as_ref();
        // Results for an unknown version or digest are no results.
        let current = platform
            .and_then(|p| p.asset.as_ref())
            .filter(|a| is_clear_text(&a.version) && is_clear_text(&a.digest));
        let revision_matches = current.is_some_and(|a| self.asks_only_for(a));
        let evidence = [
            ("protection", platform.map(|p| p.protection.state)),
            ("manifest", current.map(|a| a.manifest)),
            ("required_gates", current.map(|a| a.required_gates)),
        ];
        let evidence = evidence.map(|(name, state)| RequiredEvidence {
            name,
            state: state.unwrap_or(GateState::Unknown),
            revision_matches,
        });
        evidence.to_vec()
    }

    /// Whether the request is for this version and digest, and for no pull request besides.
    fn asks_only_for(&self, current: &AssetEvidence) -> bool {
        let request = &self.request;
        let is_current = |asset: &AssetVersion| {
            asset.version == current.version && asset.digest == current.digest
        };
        request.asset.as_ref().is_some_and(is_current)
            && request.pr_number.is_none()
            && request.head_sha.is_none()
    }

    /// The requested head, if it says something and is what the platform has now. `None`
    /// also when the request names an asset besides: then it is unclear what was approved.
    fn current_head(&self) -> Option<&str> {
        let requested = known_head(&self.request.head_sha)?;
        let current = known_head(&self.platform.as_ref()?.head_sha)?;
        (requested == current && self.request.asset.is_none()).then_some(requested)
    }
}

/// The head, unless it is absent, blank or holds invisible characters.
pub(in crate::core) fn known_head(head: &Option<String>) -> Option<&str> {
    head.as_deref().filter(|text| is_clear_text(text))
}

/// A parsed JSON value, independent of any JSON library. A number that is not an integer
/// or does not fit `i64` becomes `Other`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldValue {
    Null,
    Bool(bool),
    Integer(i64),
    Text(String),
    List(Vec<FieldValue>),
    Object(Vec<(String, FieldValue)>),
    Other,
}

/// Why a contract was refused. Carries the field name only: the value may be a secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContractError {
    Missing(String),
    Unknown(String),
    Duplicate(String),
    Invalid(String),
}

/// Stands in for the time of an audit event when the clock gave none.
pub const AUDIT_TIME_PLACEHOLDER: &str = "1970-01-01T00:00:00Z";
/// Stands in for the policy digest and loop fingerprint when the policy gave none.
pub const AUDIT_DIGEST_PLACEHOLDER: &str =
    "0000000000000000000000000000000000000000000000000000000000000000";

/// What the epoch time starts with, whatever fraction of a second follows.
const EPOCH_SECOND: &str = "1970-01-01T00:00:00";

const GRANT_FIELDS: [&str; 14] = [
    "grant_id",
    "issuer",
    "subject",
    "action",
    "resource",
    "target",
    "approval_ref",
    "version",
    "mode",
    "status",
    "valid_from",
    "expires_at",
    "loop_fingerprint",
    "policy_digest",
];

const AUDIT_FIELDS: [&str; 16] = [
    "decision_id",
    "subject",
    "action",
    "resource",
    "target",
    "reason",
    "operation_key",
    "time",
    "decision",
    "grant_id",
    "grant_version",
    "evidence_refs",
    "head_sha",
    "policy_digest",
    "loop_fingerprint",
    "external_operation_id",
];

fn invalid(name: &str) -> ContractError {
    ContractError::Invalid(name.to_owned())
}

fn require(holds: bool, name: &str) -> Result<(), ContractError> {
    holds.then_some(()).ok_or_else(|| invalid(name))
}

/// `^[a-f0-9]{64}$`
pub(in crate::core) fn is_hash(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Control characters, unusual spaces, and what shows as nothing: every code point with
/// `Default_Ignorable_Code_Point` in Unicode 18.0.0, plus the blank braille pattern
/// (U+2800) and the annotation marks (U+FFF9 to U+FFFB). Check the list against
/// `DerivedCoreProperties.txt` when moving to another version.
fn is_invisible(c: char) -> bool {
    c.is_control()
        || (c.is_whitespace() && c != ' ')
        || matches!(c,
            '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}'..='\u{1160}' | '\u{17b4}'..='\u{17b5}'
            | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}' | '\u{1bca0}'..='\u{1bca3}'
            | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}')
}

/// Whether nothing in the text can be seen.
pub(in crate::core) fn is_blank(text: &str) -> bool {
    text.chars().all(|c| c.is_whitespace() || is_invisible(c))
}

/// Whether the text says something and holds no control or invisible character anywhere.
/// The one rule for names that are compared or recorded: a hidden character would make two
/// of them only look alike.
pub fn is_clear_text(text: &str) -> bool {
    !is_blank(text) && !text.contains(is_invisible)
}

/// A name without what the eye cannot tell apart: outer blanks, invisible characters and
/// letter case.
pub(in crate::core) fn plain_name(text: &str) -> String {
    let visible: String = text.chars().filter(|c| !is_invisible(*c)).collect();
    visible.trim().to_lowercase()
}

/// What an `ALLOWED` event may refer to: visible text that does not say `missing` in any
/// letter case. The spec names only `missing:<name>`, so nothing more is asked for.
fn names_present_evidence(evidence_ref: &str) -> bool {
    let text = evidence_ref.trim().to_lowercase();
    !text.is_empty() && !text.starts_with("missing") && !evidence_ref.contains(is_invisible)
}

fn days_in_month(year: u32, month: u32) -> u32 {
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => 0,
    }
}

/// RFC 3339 in UTC, written with `Z`: `YYYY-MM-DDThh:mm:ss[.fraction]Z`.
fn is_utc_time(text: &str) -> bool {
    let Some(text) = text.strip_suffix('Z') else {
        return false;
    };
    let (Some(seconds), Some(fraction)) = (text.get(..19), text.get(19..)) else {
        return false;
    };
    let has_shape = seconds.bytes().enumerate().all(|(i, b)| match i {
        4 | 7 => b == b'-',
        10 => b == b'T',
        13 | 16 => b == b':',
        _ => b.is_ascii_digit(),
    });
    let has_fraction = fraction
        .strip_prefix('.')
        .is_some_and(|f| !f.is_empty() && f.bytes().all(|b| b.is_ascii_digit()));
    if !has_shape || !(fraction.is_empty() || has_fraction) {
        return false;
    }
    let number = |digits: Range<usize>| {
        let digits = seconds.as_bytes()[digits].iter();
        digits.fold(0, |n, b| n * 10 + u32::from(b - b'0'))
    };
    let (hour, minute, second) = (number(11..13), number(14..16), number(17..19));
    let leap_second = (hour, minute, second) == (23, 59, 60);
    (1..=days_in_month(number(0..4), number(5..7))).contains(&number(8..10))
        && hour <= 23
        && minute <= 59
        && (second <= 59 || leap_second)
}

/// A time in a form that sorts by time: the seconds, then the fraction without closing
/// zeros. `None` when it cannot be read or is the audit placeholder.
pub(in crate::core) fn utc_instant(text: &str) -> Option<(&str, &str)> {
    if !is_utc_time(text) || text.starts_with(EPOCH_SECOND) {
        return None;
    }
    let (seconds, fraction) = text.strip_suffix('Z')?.split_at(EPOCH_SECOND.len());
    Some((seconds, fraction.trim_end_matches(['0', '.'])))
}

/// Fields of one contract, none of them unknown or repeated.
struct FieldSet<'a> {
    fields: &'a [(String, FieldValue)],
}

impl<'a> FieldSet<'a> {
    fn new(
        fields: &'a [(String, FieldValue)],
        expected: &[&str],
    ) -> Result<FieldSet<'a>, ContractError> {
        for (i, (name, _)) in fields.iter().enumerate() {
            if !expected.contains(&name.as_str()) {
                return Err(ContractError::Unknown(name.clone()));
            }
            if fields[..i].iter().any(|(earlier, _)| earlier == name) {
                return Err(ContractError::Duplicate(name.clone()));
            }
        }
        Ok(FieldSet { fields })
    }

    fn value(&self, name: &str) -> Result<&'a FieldValue, ContractError> {
        let field = self.fields.iter().find(|(found, _)| found == name);
        field
            .map(|(_, value)| value)
            .ok_or_else(|| ContractError::Missing(name.to_owned()))
    }

    fn optional_text(&self, name: &str) -> Result<Option<String>, ContractError> {
        match self.value(name)? {
            FieldValue::Null => Ok(None),
            FieldValue::Text(text) => Ok(Some(text.clone())),
            _ => Err(invalid(name)),
        }
    }

    /// Text that passes `rule`.
    fn text_where(&self, name: &str, rule: fn(&str) -> bool) -> Result<String, ContractError> {
        let text = self.optional_text(name)?;
        text.filter(|t| rule(t)).ok_or_else(|| invalid(name))
    }

    fn text(&self, name: &str) -> Result<String, ContractError> {
        self.text_where(name, |t| !t.is_empty())
    }

    fn texts(&self, name: &str) -> Result<Vec<String>, ContractError> {
        let FieldValue::List(items) = self.value(name)? else {
            return Err(invalid(name));
        };
        let texts = items.iter().map(|item| match item {
            FieldValue::Text(text) => Ok(text.clone()),
            _ => Err(invalid(name)),
        });
        texts.collect()
    }

    fn optional_version(&self, name: &str) -> Result<Option<u64>, ContractError> {
        match self.value(name)? {
            FieldValue::Null => Ok(None),
            FieldValue::Integer(n) => u64::try_from(*n).map(Some).map_err(|_| invalid(name)),
            _ => Err(invalid(name)),
        }
    }

    fn mode(&self) -> Result<GrantMode, ContractError> {
        match self.text("mode")?.as_str() {
            "A3" => Ok(GrantMode::A3),
            "A4" => Ok(GrantMode::A4),
            "A5" => Ok(GrantMode::A5),
            _ => Err(invalid("mode")),
        }
    }

    fn status(&self) -> Result<GrantStatus, ContractError> {
        match self.text("status")?.as_str() {
            "draft" => Ok(GrantStatus::Draft),
            "active" => Ok(GrantStatus::Active),
            "revoked" => Ok(GrantStatus::Revoked),
            _ => Err(invalid("status")),
        }
    }

    fn decision(&self) -> Result<Decision, ContractError> {
        let rationale = Rationale {
            reason: self.text("reason")?,
            evidence_refs: self.texts("evidence_refs")?,
        };
        match self.text("decision")?.as_str() {
            "ALLOWED" => Ok(Decision::Allowed(rationale)),
            "DENIED" => Ok(Decision::Denied(rationale)),
            "WAIT" => Ok(Decision::Wait(rationale)),
            "BLOCKED" => Ok(Decision::Blocked(rationale)),
            "RECONCILE" => Ok(Decision::Reconcile(rationale)),
            _ => Err(invalid("decision")),
        }
    }
}

impl Grant {
    /// Reads the fields of `authority.schema.json`. A valid grant is still not an
    /// authorization.
    pub fn from_fields(fields: &[(String, FieldValue)]) -> Result<Grant, ContractError> {
        let set = FieldSet::new(fields, &GRANT_FIELDS)?;
        let version = set.optional_version("version")?.filter(|v| *v >= 1);
        Ok(Grant {
            grant_id: set.text("grant_id")?,
            issuer: set.text("issuer")?,
            subject: set.text("subject")?,
            action: set.text("action")?,
            resource: set.text("resource")?,
            target: set.text("target")?,
            approval_ref: set.text("approval_ref")?,
            version: version.ok_or_else(|| invalid("version"))?,
            mode: set.mode()?,
            status: set.status()?,
            valid_from: set.text_where("valid_from", is_utc_time)?,
            expires_at: set.text_where("expires_at", is_utc_time)?,
            loop_fingerprint: set.text_where("loop_fingerprint", is_hash)?,
            policy_digest: set.text_where("policy_digest", is_hash)?,
        })
    }
}

impl AuditEvent {
    /// Reads the fields of `authority_audit.schema.json`, with the checks of
    /// [`AuditEvent::validate`].
    pub fn from_fields(fields: &[(String, FieldValue)]) -> Result<AuditEvent, ContractError> {
        let set = FieldSet::new(fields, &AUDIT_FIELDS)?;
        let event = AuditEvent {
            decision_id: set.text("decision_id")?,
            subject: set.text("subject")?,
            action: set.text("action")?,
            resource: set.text("resource")?,
            target: set.text("target")?,
            decision: set.decision()?,
            operation_key: OperationKey(set.text("operation_key")?),
            time: set.text("time")?,
            grant_id: set.optional_text("grant_id")?,
            grant_version: set.optional_version("grant_version")?,
            head_sha: set.optional_text("head_sha")?,
            policy_digest: set.text("policy_digest")?,
            loop_fingerprint: set.text("loop_fingerprint")?,
            external_operation_id: set.optional_text("external_operation_id")?,
        };
        event.validate()?;
        Ok(event)
    }

    /// The fields of `authority_audit.schema.json`; [`AuditEvent::from_fields`] reads them
    /// back.
    pub fn to_fields(&self) -> Vec<(String, FieldValue)> {
        let text = |t: &str| FieldValue::Text(t.to_owned());
        let optional = |t: &Option<String>| t.as_deref().map_or(FieldValue::Null, text);
        let (decision, rationale) = self.decision.parts();
        let refs = rationale.evidence_refs.iter().map(|r| text(r));
        // `validate` refuses a version that does not fit.
        let version = self.grant_version.map_or(FieldValue::Null, |v| {
            i64::try_from(v).map_or(FieldValue::Other, FieldValue::Integer)
        });
        let fields = [
            ("decision_id", text(&self.decision_id)),
            ("subject", text(&self.subject)),
            ("action", text(&self.action)),
            ("resource", text(&self.resource)),
            ("target", text(&self.target)),
            ("reason", text(&rationale.reason)),
            ("operation_key", text(self.operation_key.as_str())),
            ("time", text(&self.time)),
            ("decision", text(decision)),
            ("grant_id", optional(&self.grant_id)),
            ("grant_version", version),
            ("evidence_refs", FieldValue::List(refs.collect())),
            ("head_sha", optional(&self.head_sha)),
            ("policy_digest", text(&self.policy_digest)),
            ("loop_fingerprint", text(&self.loop_fingerprint)),
            (
                "external_operation_id",
                optional(&self.external_operation_id),
            ),
        ];
        fields.map(|(name, v)| (name.to_owned(), v)).to_vec()
    }

    /// Must pass before the event is written.
    pub fn validate(&self) -> Result<(), ContractError> {
        let (_, rationale) = self.decision.parts();
        for (name, text) in [
            ("decision_id", self.decision_id.as_str()),
            ("subject", &self.subject),
            ("action", &self.action),
            ("resource", &self.resource),
            ("target", &self.target),
            ("reason", &rationale.reason),
            ("operation_key", self.operation_key.as_str()),
        ] {
            require(!text.is_empty(), name)?;
        }
        require(is_utc_time(&self.time), "time")?;
        require(is_hash(&self.policy_digest), "policy_digest")?;
        require(is_hash(&self.loop_fingerprint), "loop_fingerprint")?;
        let version_fits = self
            .grant_version
            .map_or(true, |v| i64::try_from(v).is_ok());
        require(version_fits, "grant_version")?;
        let refs_filled = rationale.evidence_refs.iter().all(|r| !r.is_empty());
        require(refs_filled, "evidence_refs")?;
        self.validate_missing_evidence()
    }

    /// A placeholder needs its `missing:*` entry and a refusal; missing evidence of any
    /// kind never goes with `ALLOWED`.
    fn validate_missing_evidence(&self) -> Result<(), ContractError> {
        let (_, rationale) = self.decision.parts();
        let refs = &rationale.evidence_refs;
        let no_time = self.time.starts_with(EPOCH_SECOND);
        let no_policy = [&self.policy_digest, &self.loop_fingerprint]
            .iter()
            .any(|hash| *hash == AUDIT_DIGEST_PLACEHOLDER);
        for (is_placeholder, needed) in [(no_time, "missing:clock"), (no_policy, "missing:policy")]
        {
            let listed = refs.iter().any(|r| r == needed);
            require(!is_placeholder || listed, "evidence_refs")?;
        }
        let refused = matches!(self.decision, Decision::Denied(_) | Decision::Blocked(_));
        require(refused || !(no_time || no_policy), "decision")?;
        let allowed = matches!(self.decision, Decision::Allowed(_));
        let all_present = refs.iter().all(|r| names_present_evidence(r));
        require(!allowed || all_present, "evidence_refs")
    }
}
