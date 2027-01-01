//! M01-S3 wizard command bridge — wraps the S2 project-definition DOMAIN
//! (`crate::project_definition` + `eluslot_work::project_definition`) as a
//! step-wise lifecycle the Tauri command layer can expose over IPC.
//!
//! Boundaries (HEX / DDD):
//! - This module holds NO filesystem ownership; all effects pass the declared
//!   Ports (`FileSystemPort` / `FileCommitPort`) supplied by the command layer.
//! - In-flight state (option A) is held server-side in [`WizardSessionStore`],
//!   keyed by an opaque [`WizardToken`] handed to the UI. The UI never sees
//!   [`DefinitionBinding`] internals or the non-serde [`ProjectDefinition`].
//! - Serde DTOs (request/view/receipt/error) are defined HERE, at the bridge
//!   boundary, and the domain → DTO mapping happens here. The domain
//!   `ProjectDefinition` keeps its Debug/Clone/PartialEq/Eq-only derive set.
//! - Authority ([`DefinitionAuthorityContext`]) is produced from a host-owned
//!   owner-window snapshot ([`snapshot_definition_authority`]); it is NEVER
//!   inferred from a UI-supplied root.
//!
//! SKELETON + RED: the filesystem orchestration [`wizard_commit`] is NOT
//! implemented; it returns [`WizardBridgeError::NotImplemented`]. The other
//! lifecycle entrypoints manage in-flight draft state only (no IO) so the RED
//! integration test can drive begin → apply → prepare → commit and observe the
//! sentinel exactly at the commit boundary.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Deserializer, Serialize};

use eluslot_ports::{FileCommitPort, FileSystemPort, RandomPort};
use eluslot_work::project_definition::{
    missing_generation_requirements, validate_definition, DefinitionDraft, DefinitionError,
    DefinitionMode, DefinitionRequirement, DefinitionRevision, DeliveryTarget, ExtensionValue,
    FieldState, PersistentProjectId, PreferenceSource, ProjectDefinition, RequirementState,
    WizardStep,
};

use crate::project_definition::{
    bind_definition, location_root, save_definition, DefinitionAuthorityContext,
    DefinitionBaseline, DefinitionBinding, DefinitionLocation, DefinitionSaveReceipt,
    DefinitionStoreError, PreferenceCommitStatus, PreparedPreferencePlan,
};
use crate::project_preferences::PreferenceChoice;
use crate::project_wizard_recovery::{name_problem, INTENT_PROBLEM};

// ───────────────────────── Owner-snapshot authority ─────────────────────────

/// Host-owned owner-window snapshot. The command layer fills this from the
/// *live* DispatchHost owner (window label + selection + session), never from
/// any UI-supplied project root. It is the sole authorized source of a
/// [`DefinitionAuthorityContext`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnerWindowSnapshot {
    pub owner_window: String,
    pub selection_id: String,
    pub session_id: String,
}

/// Produce a [`DefinitionAuthorityContext`] from a host-owned owner snapshot.
///
/// This is the owner-snapshot authority *producer* prerequisite. A non-empty
/// snapshot is required; emptiness is treated as "no live owner" and rejected,
/// mirroring the domain `NotBound` contract. Authority is derived only from the
/// host's own owner facts.
pub fn snapshot_definition_authority(
    snapshot: &OwnerWindowSnapshot,
) -> Result<DefinitionAuthorityContext, WizardBridgeError> {
    if [
        &snapshot.owner_window,
        &snapshot.selection_id,
        &snapshot.session_id,
    ]
    .iter()
    .any(|s| s.trim().is_empty())
    {
        return Err(WizardBridgeError::Unauthorized);
    }
    Ok(DefinitionAuthorityContext {
        selection_id: snapshot.selection_id.clone(),
        session_id: snapshot.session_id.clone(),
        owner_window: snapshot.owner_window.clone(),
    })
}

// ───────────────────────────── Opaque token ─────────────────────────────────

/// Opaque handle to one server-side in-flight wizard session. The UI round-trips
/// this and never sees binding internals.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct WizardToken(String);

impl WizardToken {
    /// Reconstruct a token from the raw string the UI passes back.
    pub fn from_raw(raw: impl Into<String>) -> Self {
        Self(raw.into())
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

// ───────────────────────── Server-side in-flight state ───────────────────────

/// One wizard session's in-flight state (option A: held server-side). Carries
/// the non-serde draft and the (optional) committed binding so the UI never
/// observes either.
///
/// Fields `location`/`baseline`/`prepared`/`binding` are stored by the skeleton
/// but consumed only by the GREEN `wizard_commit` orchestration (bind + save).
#[allow(dead_code)]
#[derive(Debug, Clone)]
struct InFlight {
    authority: DefinitionAuthorityContext,
    location: DefinitionLocation,
    baseline: DefinitionBaseline,
    prepared: PreparedPreferencePlan,
    draft: ProjectDefinition,
    binding: Option<DefinitionBinding>,
    /// When a command last came in for it, by the clock of the store.
    last_used: Duration,
}

/// A folder that the user picked, until a wizard takes it.
#[derive(Debug, Clone)]
struct Place {
    path: String,
    owner_window: String,
    offered: Duration,
}

/// Wizards open at the same time.
pub const MAX_SESSIONS: usize = 8;
/// Picked folders that no wizard has taken yet.
pub const MAX_PLACES: usize = 16;
/// A wizard that nobody has touched for this long is over.
pub const SESSION_IDLE: Duration = Duration::from_secs(2 * 60 * 60);
/// A picked folder has to be used within this time.
pub const PLACE_VALID: Duration = Duration::from_secs(10 * 60);

/// The time since some fixed moment.
#[derive(Clone)]
struct Clock(Arc<dyn Fn() -> Duration + Send + Sync>);

impl Default for Clock {
    fn default() -> Self {
        let start = Instant::now();
        Clock(Arc::new(move || start.elapsed()))
    }
}

impl std::fmt::Debug for Clock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Clock")
    }
}

/// Opaque-token-keyed holder for in-flight wizard sessions. Owned by the command
/// layer (`HostState`) in production and constructed directly by tests.
#[derive(Debug, Default)]
pub struct WizardSessionStore {
    next: u64,
    sessions: BTreeMap<String, InFlight>,
    places: BTreeMap<String, Place>,
    clock: Clock,
}

impl WizardSessionStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of live in-flight sessions (diagnostics / tests).
    pub fn len(&self) -> usize {
        self.sessions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sessions.is_empty()
    }

    pub fn with_clock(now: impl Fn() -> Duration + Send + Sync + 'static) -> Self {
        WizardSessionStore {
            clock: Clock(Arc::new(now)),
            ..Self::default()
        }
    }

    /// Notes a folder that the native dialog returned; the UI gets only the code.
    pub fn offer_place(
        &mut self,
        random: &dyn RandomPort,
        owner_window: &str,
        path: &str,
    ) -> Result<String, WizardBridgeError> {
        self.reclaim();
        let code = self.issue(random, "place")?;
        while self.places.len() >= MAX_PLACES {
            let oldest = self.places.iter().min_by_key(|(_, place)| place.offered);
            let Some(oldest) = oldest.map(|(code, _)| code.clone()) else {
                break;
            };
            self.places.remove(&oldest);
        }
        let place = Place {
            path: path.to_owned(),
            owner_window: owner_window.to_owned(),
            offered: (self.clock.0)(),
        };
        self.places.insert(code.clone(), place);
        Ok(code)
    }

    /// The folder behind a code, once.
    pub fn take_place(
        &mut self,
        code: &str,
        owner_window: &str,
    ) -> Result<String, WizardBridgeError> {
        self.reclaim();
        match self.places.get(code) {
            Some(place) if place.owner_window == owner_window => {}
            _ => return Err(WizardBridgeError::PlaceUnavailable),
        }
        let place = self.places.remove(code);
        place
            .map(|place| place.path)
            .ok_or(WizardBridgeError::PlaceUnavailable)
    }

    /// Before every command for a session: is it there for this window?
    pub fn admit(
        &mut self,
        token: &WizardToken,
        owner_window: &str,
    ) -> Result<(), WizardBridgeError> {
        self.reclaim();
        let now = (self.clock.0)();
        let state = self.get_mut(token)?;
        if state.authority.owner_window != owner_window {
            return Err(WizardBridgeError::UnknownToken);
        }
        state.last_used = now;
        Ok(())
    }

    /// Ends everything that this window has open.
    pub fn release_window(&mut self, owner_window: &str) {
        self.sessions
            .retain(|_, state| state.authority.owner_window != owner_window);
        self.places
            .retain(|_, place| place.owner_window != owner_window);
    }

    /// Ends what has not been used for too long. Only called with a command, and a commit
    /// has the store to itself from beginning to end.
    fn reclaim(&mut self) {
        let now = (self.clock.0)();
        self.sessions
            .retain(|_, state| now.saturating_sub(state.last_used) < SESSION_IDLE);
        self.places
            .retain(|_, place| now.saturating_sub(place.offered) < PLACE_VALID);
    }

    fn issue(&mut self, random: &dyn RandomPort, kind: &str) -> Result<String, WizardBridgeError> {
        let bytes = random_bytes(random)?;
        self.next = self.next.wrapping_add(1);
        Ok(format!("{kind}-{}-{:x}", hex(&bytes), self.next))
    }

    fn insert(&mut self, token: &WizardToken, state: InFlight) {
        self.sessions.insert(token.0.clone(), state);
    }

    fn get(&self, token: &WizardToken) -> Result<&InFlight, WizardBridgeError> {
        self.sessions
            .get(&token.0)
            .ok_or(WizardBridgeError::UnknownToken)
    }

    fn get_mut(&mut self, token: &WizardToken) -> Result<&mut InFlight, WizardBridgeError> {
        self.sessions
            .get_mut(&token.0)
            .ok_or(WizardBridgeError::UnknownToken)
    }

    fn remove(&mut self, token: &WizardToken) -> Result<InFlight, WizardBridgeError> {
        self.sessions
            .remove(&token.0)
            .ok_or(WizardBridgeError::UnknownToken)
    }
}

// ───────────────────────────────── DTOs ─────────────────────────────────────

/// Serde-safe mirror of the domain [`WizardStep`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WizardStepDto {
    Basics,
    Delivery,
    Topology,
    Requirements,
    TechnologyUi,
    Preview,
}

impl From<WizardStepDto> for WizardStep {
    fn from(step: WizardStepDto) -> Self {
        match step {
            WizardStepDto::Basics => WizardStep::Basics,
            WizardStepDto::Delivery => WizardStep::Delivery,
            WizardStepDto::Topology => WizardStep::Topology,
            WizardStepDto::Requirements => WizardStep::Requirements,
            WizardStepDto::TechnologyUi => WizardStep::TechnologyUi,
            WizardStepDto::Preview => WizardStep::Preview,
        }
    }
}

impl From<WizardStep> for WizardStepDto {
    fn from(step: WizardStep) -> Self {
        match step {
            WizardStep::Basics => WizardStepDto::Basics,
            WizardStep::Delivery => WizardStepDto::Delivery,
            WizardStep::Topology => WizardStepDto::Topology,
            WizardStep::Requirements => WizardStepDto::Requirements,
            WizardStep::TechnologyUi => WizardStepDto::TechnologyUi,
            WizardStep::Preview => WizardStepDto::Preview,
        }
    }
}

/// Serde-safe kind of a prepared preferences plan (never carries raw bytes).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PreferencePlanKind {
    Skip,
    Preset,
    ImportedCopy,
}

/// Request DTO: a partial patch of one wizard step's inputs. Every field is
/// optional; `wizard_apply_step` maps the subset relevant to the named step into
/// the in-flight draft. Absent fields are no-ops, so a default patch leaves the
/// draft unchanged; a blank text takes the answer back. Delivery/TechnologyUi
/// fields feed a single delivery target; requirement fields feed a single
/// requirement. Either is there only while it has an answer.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct WizardDraftPatch {
    // Basics
    pub name: Option<String>,
    pub purpose: Option<String>,
    // Delivery (single target)
    pub delivery_form: Option<String>,
    pub delivery_platform: Option<String>,
    pub delivery_language: Option<String>,
    pub delivery_framework: Option<String>,
    /// `null` takes the answer back.
    #[serde(deserialize_with = "sent")]
    pub delivery_has_ui: Option<Option<bool>>,
    // Topology
    pub topology: Option<String>,
    // Requirements (single requirement)
    pub requirement_intent: Option<String>,
    /// Newline/comma-separated acceptance list.
    pub requirement_acceptance: Option<String>,
    // TechnologyUi (refines the single delivery target)
    pub delivery_host: Option<String>,
    pub delivery_host_version: Option<String>,
    /// Comma-separated toolchain list.
    pub delivery_toolchain: Option<String>,
}

/// Only called for a field that is there, so that `null` is not the same as absent.
fn sent<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Option<bool>>, D::Error> {
    Option::deserialize(value).map(Some)
}

/// Response DTO: a read-only projection of the in-flight draft. Never exposes
/// the binding or the non-serde `ProjectDefinition`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WizardDraftView {
    pub name: String,
    pub purpose: String,
    /// Folder the commit will use; empty if there is no such path (say, a blank name).
    pub location_preview: String,
    pub last_saved_step: WizardStepDto,
    pub preference_source: String,
    /// Confirmed topology value, if any.
    pub topology: Option<String>,
    pub delivery_count: usize,
    pub requirement_count: usize,
    /// Field paths still missing for generation (projection; never blocks commit).
    pub missing_generation_requirements: Vec<String>,
}

/// Response DTO: validation outcome of applying one step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WizardValidationDto {
    pub ok: bool,
    pub invalid_field: Option<String>,
    /// What is wrong with it and what to do, for the user.
    pub message: Option<String>,
}

/// `wizard_begin` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WizardBeginView {
    pub token: String,
    pub step: WizardStepDto,
    pub view: WizardDraftView,
}

/// `wizard_apply_step` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WizardStepView {
    pub step: WizardStepDto,
    pub validation: WizardValidationDto,
    pub view: WizardDraftView,
}

/// `wizard_prepare_preferences` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WizardPreferencePlanView {
    pub kind: PreferencePlanKind,
    pub preset_id: Option<String>,
}

/// `wizard_commit` result (GREEN maps `DefinitionSaveReceipt` → this).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WizardCommitReceipt {
    pub project_root: String,
    pub relative_path: String,
    pub persisted_revision: u64,
    pub raw_digest: String,
    pub transaction_id: String,
    pub preferences_committed: bool,
}

/// Bridge-layer error DTO. Serializable so the command layer can forward it to
/// the UI without leaking the non-serde domain `DefinitionStoreError`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "code", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum WizardBridgeError {
    /// Owner snapshot was empty / no live owner window.
    Unauthorized,
    /// Token does not match a live in-flight session.
    UnknownToken,
    /// No picked folder belongs to this code (any more).
    PlaceUnavailable,
    /// [`MAX_SESSIONS`] wizards are open.
    TooManySessions,
    /// A draft input failed the pure WORK validator.
    InvalidInput { field: String },
    /// The domain bind/save boundary rejected the commit (digest / revision /
    /// existing-target / storage fault). Carries the domain error's debug form.
    Commit { message: String },
    /// The operating system gave no random numbers, so there is no safe identity
    /// for a new project. Nothing was created.
    IdentityUnavailable { message: String },
    /// SKELETON sentinel: orchestration body not yet implemented (RED).
    NotImplemented { detail: String },
}

impl From<DefinitionStoreError> for WizardBridgeError {
    fn from(err: DefinitionStoreError) -> Self {
        WizardBridgeError::Commit {
            message: format!("{err:?}"),
        }
    }
}

impl std::fmt::Display for WizardBridgeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WizardBridgeError::Unauthorized => write!(f, "UNAUTHORIZED"),
            WizardBridgeError::UnknownToken => write!(f, "UNKNOWN_TOKEN"),
            WizardBridgeError::PlaceUnavailable => write!(f, "PLACE_UNAVAILABLE"),
            WizardBridgeError::TooManySessions => write!(f, "TOO_MANY_SESSIONS"),
            WizardBridgeError::InvalidInput { field } => write!(f, "INVALID_INPUT: {field}"),
            WizardBridgeError::Commit { message } => write!(f, "COMMIT_REJECTED: {message}"),
            WizardBridgeError::IdentityUnavailable { message } => {
                write!(f, "IDENTITY_UNAVAILABLE: no project was created: {message}")
            }
            WizardBridgeError::NotImplemented { detail } => {
                write!(f, "NOT_IMPLEMENTED: {detail}")
            }
        }
    }
}

impl std::error::Error for WizardBridgeError {}

impl From<DefinitionError> for WizardBridgeError {
    fn from(err: DefinitionError) -> Self {
        match err {
            DefinitionError::InvalidInput { field } => WizardBridgeError::InvalidInput { field },
            other => WizardBridgeError::InvalidInput {
                field: format!("{other:?}"),
            },
        }
    }
}

// ───────────────────────────── Draft helpers ────────────────────────────────

pub(crate) fn empty_draft(name: &str, purpose: &str) -> DefinitionDraft {
    DefinitionDraft {
        name: name.to_owned(),
        purpose: purpose.to_owned(),
        last_saved_step: WizardStep::Basics,
        delivery_targets: Vec::new(),
        topology: FieldState::Unresolved,
        requirements: Vec::new(),
        preference_source: PreferenceSource::Skip,
        template: None,
        open_decisions: Vec::new(),
        extensions: BTreeMap::<String, ExtensionValue>::new(),
    }
}

fn draft_view(def: &ProjectDefinition, location: &DefinitionLocation) -> WizardDraftView {
    let topology = match &def.draft.topology {
        FieldState::Confirmed(v) => Some(v.clone()),
        _ => None,
    };
    WizardDraftView {
        name: def.draft.name.clone(),
        purpose: def.draft.purpose.clone(),
        location_preview: location_root(location).unwrap_or_default(),
        last_saved_step: def.draft.last_saved_step.into(),
        preference_source: match def.draft.preference_source {
            PreferenceSource::Skip => "skip",
            PreferenceSource::Preset => "preset",
            PreferenceSource::ImportedCopy => "imported-copy",
        }
        .to_owned(),
        topology,
        delivery_count: def.draft.delivery_targets.len(),
        requirement_count: def.draft.requirements.len(),
        missing_generation_requirements: missing_generation_requirements(def),
    }
}

/// `Confirmed` for a non-blank value, else `Unresolved`.
fn field_state(value: Option<String>) -> Option<FieldState<String>> {
    value.map(|s| {
        if s.trim().is_empty() {
            FieldState::Unresolved
        } else {
            FieldState::Confirmed(s)
        }
    })
}

/// Split a comma/newline-separated list into trimmed, non-empty entries.
fn split_list(value: Option<String>) -> Option<Vec<String>> {
    value.map(|s| {
        s.split([',', '\n', ';'])
            .map(|x| x.trim().to_owned())
            .filter(|x| !x.is_empty())
            .collect()
    })
}

/// Ensure the single delivery target exists (id = the project uuid, which is a
/// valid uuid and trivially unique for one target) and return it for mutation.
fn ensure_target<'a>(draft: &'a mut DefinitionDraft, uuid: &str) -> &'a mut DeliveryTarget {
    if draft.delivery_targets.is_empty() {
        draft.delivery_targets.push(DeliveryTarget {
            id: uuid.to_owned(),
            form: FieldState::Unresolved,
            platform: FieldState::Unresolved,
            host: FieldState::Unresolved,
            host_version: FieldState::Unresolved,
            language: FieldState::Unresolved,
            framework: FieldState::Unresolved,
            toolchain: Vec::new(),
            has_ui: None,
        });
    }
    &mut draft.delivery_targets[0]
}

/// A target without any answer is no target, just as before the first answer.
fn drop_empty_target(draft: &mut DefinitionDraft) {
    draft.delivery_targets.retain(|target| {
        let texts = [
            &target.form,
            &target.platform,
            &target.host,
            &target.host_version,
            &target.language,
            &target.framework,
        ];
        texts.iter().any(|text| **text != FieldState::Unresolved)
            || !target.toolchain.is_empty()
            || target.has_ui.is_some()
    });
}

/// Acceptance criteria that belong to no requirement. They stay in the draft, but there
/// is no project before the user has said what to do with them.
fn lacks_intent(draft: &DefinitionDraft) -> bool {
    draft
        .requirements
        .iter()
        .any(|requirement| requirement.intent.is_empty())
}

pub(crate) const REQUIREMENT_INTENT: &str = "requirementIntent";

fn delivery_has_input(patch: &WizardDraftPatch) -> bool {
    patch.delivery_form.is_some()
        || patch.delivery_platform.is_some()
        || patch.delivery_language.is_some()
        || patch.delivery_framework.is_some()
        || patch.delivery_has_ui.is_some()
}

fn technology_has_input(patch: &WizardDraftPatch) -> bool {
    patch.delivery_host.is_some()
        || patch.delivery_host_version.is_some()
        || patch.delivery_toolchain.is_some()
}

fn plan_kind(plan: &PreparedPreferencePlan) -> PreferencePlanKind {
    match plan {
        PreparedPreferencePlan::Skip => PreferencePlanKind::Skip,
        PreparedPreferencePlan::Preset { .. } => PreferencePlanKind::Preset,
        PreparedPreferencePlan::ImportedCopy { .. } => PreferencePlanKind::ImportedCopy,
    }
}

fn random_bytes(random: &dyn RandomPort) -> Result<[u8; 16], WizardBridgeError> {
    let bytes = random.random_bytes();
    bytes.map_err(|e| WizardBridgeError::IdentityUnavailable {
        message: e.to_string(),
    })
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Mint a fresh persistent project identity: a random (version 4) UUID.
///
/// Minting is a HOST responsibility, never derived from a UI root. Without random
/// numbers there is no identity: nothing else is unique across starts and processes.
fn mint_identity(random: &dyn RandomPort) -> Result<PersistentProjectId, WizardBridgeError> {
    let mut bytes = random_bytes(random)?;
    bytes[6] = bytes[6] & 0x0f | 0x40; // version 4
    bytes[8] = bytes[8] & 0x3f | 0x80; // RFC 4122 variant
    let hex = hex(&bytes);
    Ok(PersistentProjectId::candidate(format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )))
}

// ─────────────────────────── Lifecycle entrypoints ──────────────────────────

/// Begin a wizard session: validate the owner authority, build an initial
/// in-flight draft (no filesystem), store it, and hand back an opaque token.
///
/// The draft gets a new random identity. `open_definition` adoption for
/// Existing/Legacy locations is not done here: an existing definition keeps its own
/// identity, because the commit refuses to replace it.
pub fn wizard_begin(
    random: &dyn RandomPort,
    store: &mut WizardSessionStore,
    authority: DefinitionAuthorityContext,
    location: DefinitionLocation,
    name: &str,
    purpose: &str,
) -> Result<WizardBeginView, WizardBridgeError> {
    if [&authority.selection_id, &authority.session_id, &authority.owner_window]
        .iter()
        .any(|s| s.trim().is_empty())
    {
        return Err(WizardBridgeError::Unauthorized);
    }
    store.reclaim();
    if store.len() >= MAX_SESSIONS {
        return Err(WizardBridgeError::TooManySessions);
    }
    let draft = ProjectDefinition {
        project_uuid: mint_identity(random)?,
        definition_revision: DefinitionRevision(0),
        draft: empty_draft(name, purpose),
        mode: DefinitionMode::Draft,
        approval_refs: Vec::new(),
        legacy_root_keys: Vec::new(),
    };
    let token = WizardToken(store.issue(random, "wiz")?);
    let view = draft_view(&draft, &location);
    store.insert(
        &token,
        InFlight {
            authority,
            location,
            baseline: DefinitionBaseline::Absent,
            prepared: PreparedPreferencePlan::Skip,
            draft,
            binding: None,
            last_used: (store.clock.0)(),
        },
    );
    Ok(WizardBeginView {
        token: token.0,
        step: WizardStepDto::Basics,
        view,
    })
}

/// Apply one wizard step's input patch to the in-flight draft and report the
/// pure-WORK validation outcome. No filesystem; no binding.
pub fn wizard_apply_step(
    store: &mut WizardSessionStore,
    token: &WizardToken,
    step: WizardStepDto,
    patch: WizardDraftPatch,
) -> Result<WizardStepView, WizardBridgeError> {
    let state = store.get_mut(token)?;
    let uuid = state.draft.project_uuid.as_str().to_owned();
    let draft = &mut state.draft.draft;
    match step {
        WizardStepDto::Basics => {
            if let Some(name) = patch.name {
                draft.name = name.trim().to_owned();
                // A new project has no other folder name than its own; one that is there
                // already stays where it is.
                if let DefinitionLocation::NewProject { single_name, .. } = &mut state.location {
                    single_name.clone_from(&draft.name);
                }
            }
            if let Some(purpose) = patch.purpose {
                draft.purpose = if purpose.trim().is_empty() {
                    String::new()
                } else {
                    purpose
                };
            }
        }
        WizardStepDto::Delivery => {
            if delivery_has_input(&patch) {
                let target = ensure_target(draft, &uuid);
                if let Some(v) = field_state(patch.delivery_form) {
                    target.form = v;
                }
                if let Some(v) = field_state(patch.delivery_platform) {
                    target.platform = v;
                }
                if let Some(v) = field_state(patch.delivery_language) {
                    target.language = v;
                }
                if let Some(v) = field_state(patch.delivery_framework) {
                    target.framework = v;
                }
                if let Some(answer) = patch.delivery_has_ui {
                    target.has_ui = answer;
                }
                drop_empty_target(draft);
            }
        }
        WizardStepDto::Topology => {
            if let Some(v) = field_state(patch.topology) {
                draft.topology = v;
            }
        }
        WizardStepDto::Requirements => {
            let (mut intent, mut acceptance) = match draft.requirements.pop() {
                Some(requirement) => (requirement.intent, requirement.acceptance),
                None => Default::default(),
            };
            if let Some(text) = patch.requirement_intent {
                intent = text;
            }
            if let Some(list) = split_list(patch.requirement_acceptance) {
                acceptance = list;
            }
            let has_intent = !intent.trim().is_empty();
            if has_intent || !acceptance.is_empty() {
                draft.requirements.push(DefinitionRequirement {
                    id: "requirement-1".to_owned(),
                    intent: if has_intent { intent } else { String::new() },
                    acceptance,
                    state: if has_intent {
                        RequirementState::Confirmed
                    } else {
                        RequirementState::Unresolved
                    },
                });
            }
        }
        WizardStepDto::TechnologyUi => {
            if technology_has_input(&patch) {
                let target = ensure_target(draft, &uuid);
                if let Some(v) = field_state(patch.delivery_host) {
                    target.host = v;
                }
                if let Some(v) = field_state(patch.delivery_host_version) {
                    target.host_version = v;
                }
                if let Some(list) = split_list(patch.delivery_toolchain) {
                    target.toolchain = list;
                }
                drop_empty_target(draft);
            }
        }
        WizardStepDto::Preview => {}
    }
    draft.last_saved_step = step.into();
    let name_problem = name_problem(&state.draft.draft.name);
    let invalid_field = match validate_definition(&state.draft.draft) {
        Ok(()) => name_problem.as_ref().map(|_| "name".to_owned()),
        Err(DefinitionError::InvalidInput { field }) => Some(field),
        Err(other) => Some(format!("{other:?}")),
    };
    // The steps before it can be corrected first.
    let intent_is_due = matches!(step, WizardStepDto::Requirements | WizardStepDto::Preview)
        && lacks_intent(&state.draft.draft);
    let invalid_field =
        invalid_field.or_else(|| intent_is_due.then(|| REQUIREMENT_INTENT.to_owned()));
    let validation = WizardValidationDto {
        ok: invalid_field.is_none(),
        message: match invalid_field.as_deref() {
            Some("name") => name_problem,
            Some(REQUIREMENT_INTENT) => Some(INTENT_PROBLEM.to_owned()),
            _ => None,
        },
        invalid_field,
    };
    Ok(WizardStepView {
        step,
        validation,
        view: draft_view(&state.draft, &state.location),
    })
}

/// Prepare the preferences plan for the in-flight session by wrapping the domain
/// [`crate::project_definition::prepare_definition_preferences`]. Stores the
/// prepared plan; no filesystem.
pub fn wizard_prepare_preferences(
    store: &mut WizardSessionStore,
    token: &WizardToken,
    choice: PreferenceChoice<'_>,
) -> Result<WizardPreferencePlanView, WizardBridgeError> {
    let plan = crate::project_definition::prepare_definition_preferences(choice)
        .map_err(|e| WizardBridgeError::InvalidInput {
            field: format!("{e:?}"),
        })?;
    let kind = plan_kind(&plan);
    let preset_id = match &plan {
        PreparedPreferencePlan::Preset { preset_id, .. } => Some(preset_id.clone()),
        _ => None,
    };
    let state = store.get_mut(token)?;
    state.draft.draft.preference_source = match &plan {
        PreparedPreferencePlan::Skip => PreferenceSource::Skip,
        PreparedPreferencePlan::Preset { .. } => PreferenceSource::Preset,
        PreparedPreferencePlan::ImportedCopy { .. } => PreferenceSource::ImportedCopy,
    };
    state.prepared = plan;
    Ok(WizardPreferencePlanView { kind, preset_id })
}

/// Commit the in-flight session to disk: re-check owner authority via
/// `bind_definition`, persist via `save_definition`, map the receipt to a DTO,
/// and clear the token (single-use).
///
/// The session snapshot is cloned up front so a domain rejection leaves the
/// in-flight session intact for a retry; the token is removed only on success.
pub fn wizard_commit(
    fs: &dyn FileSystemPort,
    commit: &dyn FileCommitPort,
    store: &mut WizardSessionStore,
    token: &WizardToken,
) -> Result<WizardCommitReceipt, WizardBridgeError> {
    commit_session(fs, commit, store, token).map_err(|failure| match failure {
        CommitFailure::Bridge(error) => error,
        CommitFailure::Store(error) => (*error).into(),
    })
}

/// The project as it would be created now, for the messages about it.
pub(crate) fn pending(
    store: &WizardSessionStore,
    token: &WizardToken,
) -> Result<WizardDraftView, WizardBridgeError> {
    let state = store.get(token)?;
    Ok(draft_view(&state.draft, &state.location))
}

pub(crate) enum CommitFailure {
    Bridge(WizardBridgeError),
    Store(Box<DefinitionStoreError>),
}

impl From<WizardBridgeError> for CommitFailure {
    fn from(error: WizardBridgeError) -> Self {
        CommitFailure::Bridge(error)
    }
}

impl From<DefinitionStoreError> for CommitFailure {
    fn from(error: DefinitionStoreError) -> Self {
        CommitFailure::Store(Box::new(error))
    }
}

pub(crate) fn commit_session(
    fs: &dyn FileSystemPort,
    commit: &dyn FileCommitPort,
    store: &mut WizardSessionStore,
    token: &WizardToken,
) -> Result<WizardCommitReceipt, CommitFailure> {
    let state = store.get(token)?.clone();
    if lacks_intent(&state.draft.draft) {
        let field = REQUIREMENT_INTENT.to_owned();
        return Err(WizardBridgeError::InvalidInput { field }.into());
    }

    // bind_definition re-validates the owner authority context and the
    // location/baseline/preferences shape; it never infers authority from IO.
    let binding = bind_definition(
        fs,
        state.authority.clone(),
        state.location.clone(),
        state.draft.project_uuid.clone(),
        state.baseline.clone(),
        state.prepared.clone(),
        &[],
    )?;

    // Absent baseline → no expected on-disk digest; Present → the baseline digest.
    let expected = match &state.baseline {
        DefinitionBaseline::Present { raw_digest, .. } => Some(raw_digest.as_str().to_owned()),
        DefinitionBaseline::Absent => None,
    };

    let receipt = save_definition(fs, commit, &binding, expected.as_deref(), &state.draft)?;
    let dto = commit_receipt_view(&receipt);

    // Single-use: drop the in-flight session now that it is persisted.
    store.remove(token)?;
    Ok(dto)
}

fn commit_receipt_view(receipt: &DefinitionSaveReceipt) -> WizardCommitReceipt {
    WizardCommitReceipt {
        project_root: receipt.canonical_root.clone(),
        relative_path: receipt.definition.relative_path.clone(),
        persisted_revision: receipt.definition.persisted_revision.0,
        raw_digest: receipt.definition.raw_digest.as_str().to_owned(),
        transaction_id: receipt.definition.transaction_id.clone(),
        preferences_committed: matches!(
            receipt.preferences,
            PreferenceCommitStatus::Committed { .. }
        ),
    }
}

/// Drop the in-flight session for `token`.
pub fn wizard_cancel(
    store: &mut WizardSessionStore,
    token: &WizardToken,
) -> Result<(), WizardBridgeError> {
    store.remove(token).map(|_| ())
}
