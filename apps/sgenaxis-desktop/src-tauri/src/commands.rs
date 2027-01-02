//! Thin Tauri invoke handlers.
//!
//! - PD-CMD-01 → [`crate::dispatch::DispatchHost`] (Core／EXEC DryRun)
//! - PD-HOST-01 → [`eluslot_host::CompositionRoot`] (lifecycle／settings)
//! - PD-BOARD-LIVE-01 → read-only local `#board-snapshot` → Core projection
//! - PD-GIT-UI-01 → read-only GitPort projection
//! - PD-GIT-WRITE-UI-01 → approval-gated GitWritePort commit／push（no force；no UI→CLI）
//! - PD-DEPLOY-CMD-01 → read-only DeployPort（status／check／list_artifacts；no `/qn`）
//! - PD-REMAIN-PORTS-UI-01 → `ports_status` → registered Port／adapter projection（no OS enum）
//! - PD-REPORT-UI-01 → `project_pd_report` → tools/pd_report call boundary（no SPEC write-back）
//! - PD-REMAIN-ARCH-UI-01 → `arch_get_projection` module／dependency graph（no UI-static live fake）
//! - PD-REMAIN-LISTEN-UI-01 → `listen_get_projection` FS／Git／Agent listen（no UI notify）
//! - PD-REMAIN-WORK-TAGS-01 → `batch_work_tags` BDD／TDD → board projection（illegal → readable）
//! - PD-GUARD-CMD-01 → `guard_check_*`／`start_implementation`（CODE:detail；pass → EXEC）
//! - PD-FLOW-EVID-GATE-01 → `accept_work_item`／`complete_work_item`（EVID+FLOW；缺證→黃／拒）
//! - PD-WIRE-AGENT-01 → Agent 派工：`start_run` 帶 settings DryRun｜Live gate（command path）
//!
//! No OS／shell／spawn／eval in these closures. Board load never writes the board file.
//! (`project_pd_report` delegates OS to [`crate::pd_report_call`].)
//! PD-WIRE-ROOT-01: `project_root` flows UI → command args ← host settings; never `/demo/root`.
//! PD-REMAIN-FILE-SAVE-01: `file_save` persists host settings／board path via fixed store only;
//! never arbitrary path writes; never PROJECT-BOARD write-back.
//! ARCH: UI → `start_run` → DispatchHost → EXEC；never UI→CLI／MCP adapters.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use rfd::{AsyncMessageDialog, MessageButtons, MessageDialogResult, MessageLevel};
use serde::{Deserialize, Serialize};
use eluslot_adapters::{
    fetch_name_out_of_scope, fetch_refspec_refusal, summarize_worktree, GitWorkbenchSummary,
    StdFileOpen, StdFileSystem,
};
use eluslot_core::{TaskRecord, Zone};
use eluslot_exec::{
    is_cli_path_activatable, is_mcp_endpoint_activatable, AgentSettingsDocument, CliAgentSettings,
    CliToolConfig, CliToolKind, McpAgentSettings, McpTransportKind,
};
use eluslot_host::{
    ask_agent_draft, authorize, design_from_value, load_board_file, load_design_text, parse_design_json,
    has_scene, load_scene_text, perform_git_push_tag, perform_git_rename_branch, perform_git_rename_remote,
    perform_git_set_upstream, perform_git_stage_all, perform_git_stage_file, perform_git_switch,
    perform_git_stage_hunk, perform_git_unstage_all, perform_git_unstage_file,
    perform_git_unset_upstream, CompositionRoot,
    DeployArtifactView, DeployCheckView, DeployStatusView, DesignDoc, DesignNode,
    GitRemoteRenameResult, GitRenameResult, GitSetUpstreamResult, GitStageAllResult,
    GitStageFileResult, GitStageHunkResult, GitSwitchResult, GitTagPushResult, GitUnstageAllResult,
    GitUnstageFileResult,
    GitUnsetUpstreamResult,
    FolderChecks, FolderFound, GuardDecisionView, GuardPacketDto,
    HostSettings, LifecyclePhase, LiveCheck, Replaces, DEFAULT_REL_PATH as UIDESIGN_DEFAULT_REL, DEFAULT_SGS_REL,
};
use eluslot_ports::{FileOpenPort, FileSystemPort, GitPort, GitStatusKind, GitWriteApproval, GitWritePort};
use tauri::{AppHandle, Manager, State, WebviewWindow};

use crate::code_import::{preview_selected, ImportPreview, ImportPreviewRequest};
use crate::dispatch::DispatchHost;
use crate::live_start::start_checked;
use crate::dto::{
    ArchProjectionDto, BatchWorkTagsArgs, BoardView, CommandDescriptor, EditProjectionDto,
    EvidenceSummaryDto, GetEvidenceSummaryArgs, GitBranchDto, GitCommitDto, GitConflictDto,
    GitConflictFileDto, GitDiffDto, GitEntryDto, GitRemoteDto, GitSettingsDto, GitStashDto,
    GitTagDto, GitWorkbenchDto, GitWriteBranchCreateArgs, GitWriteBranchDeleteArgs,
    GitWriteBranchRenameArgs, GitWriteCommitArgs, GitWriteConflictOpArgs, GitWriteConflictSaveArgs,
    GitWriteFetchArgs, GitWriteFetchPruneArgs, GitWriteIdentityArgs, GitWriteIgnoreArgs,
    GitWritePullFfOnlyArgs, GitWritePushArgs, GitWriteRemoteAddArgs, GitWriteRemoteRemoveArgs,
    GitWriteRemoteRenameArgs, GitWriteRemoteSetUrlArgs, GitWriteResultDto, GitWriteSetUpstreamArgs,
    GitWriteStageAllArgs, GitWriteStageFileArgs, GitWriteStageHunkArgs, GitWriteStashArgs,
    GitWriteStashPushArgs, GitWriteUnstageFileArgs,
    GitWriteSwitchArgs, GitWriteUnstageAllArgs,
    GitWriteTagArgs, GitWriteTagDeleteArgs, GitWriteTagPushArgs, GitWriteUnsetUpstreamArgs,
    ListenProjectionDto, LoadLocalBoardArgs, LoadLocalBoardResult, OwnerClassifyGuardTaskArgs,
    PollResult, ProviderDto, SetZoneArgs, SpecApproveArgs, SpecGetRevisionArgs, SpecProjectionDto,
    SpecReviseArgs, SpecRevisionDto, SpecTrySetContractArgs, StartImplementationArgs, StartRunArgs,
    StartRunResult, UpsertTaskArgs, WorkItemGateArgs,
};
use crate::git_file_save::GitFiles;
use crate::git_index_commit::{
    IndexCommitErrorDto, IndexCommitOutcomeDto, IndexCommitPreviewDto, IndexCommitRequestDto,
};
use crate::project_file_open::{open_design_file, preview_outcome, DesignFile};
use crate::project_output::{write_design, write_document_list, write_preferences, write_preview, write_scene};

/// Shared CMD dispatch state for IPC.
pub struct AppState {
    pub host: Mutex<DispatchHost>,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            host: Mutex::new(DispatchHost::new()),
        }
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

/// HOST composition root (lifecycle + settings). Separate from CMD board state.
pub struct HostState {
    pub inner: Mutex<CompositionRoot>,
    /// PD-SETTINGS-LIVE-SWITCH-01: never asked with one of the locks held.
    pub(crate) folders: FolderChecks,
    /// M01-S3: server-side in-flight wizard sessions keyed by opaque token
    /// (option A). The UI round-trips the token and never sees binding internals.
    pub wizard: Mutex<eluslot_host::project_wizard::WizardSessionStore>,
}

impl HostState {
    pub fn boot() -> Result<Self, String> {
        let root = CompositionRoot::boot_std().map_err(|e| e.to_string())?;
        Ok(Self::with_root(root))
    }

    /// Live does not stay on with a program that could not be started.
    fn with_root(mut root: CompositionRoot) -> Self {
        root.check_live_tool(&crate::tool_path::check_tool_path);
        Self {
            folders: FolderChecks::new(root.ports.folders.clone()),
            inner: Mutex::new(root),
            wizard: Mutex::new(eluslot_host::project_wizard::WizardSessionStore::new()),
        }
    }

    /// PD-SETTINGS-LIVE-SWITCH-01: once after the start, in a thread of its own. Until then Live
    /// is off; a command that comes earlier does not wait for this.
    pub(crate) fn check_live_after_start(&self) {
        let asked = match self.inner.lock() {
            Ok(root) if root.live_waits() => root.live_check(),
            _ => None,
        };
        let Some(asked) = asked else { return };
        let found = self.folders.ask(&asked.project);
        if let Ok(mut root) = self.inner.lock() {
            // The page shows why Live is off.
            let _ = root.finish_live_check(&asked, &found);
        }
    }
}

/// For a command that can wait: the window goes on meanwhile.
async fn off_the_main_thread<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let done = tauri::async_runtime::spawn_blocking(work).await;
    done.map_err(|e| format!("程式發生錯誤：{e}"))?
}

pub(crate) fn poison_dispatch() -> String {
    "dispatch lock poisoned".into()
}

pub(crate) fn poison_host() -> String {
    "host lock poisoned".into()
}

/// DOC-ENTRY-01: command-only adapter; preserve existing WORK/HOST adoption.
#[tauri::command]
pub fn project_document_prepare(
    window: WebviewWindow,
    app: State<'_, AppState>,
    state: State<'_, HostState>,
    args: crate::dto::DocumentPrepareArgs,
) -> Result<crate::dto::DocumentPrepareResultDto, crate::dto::DocumentPrepareErrorDto> {
    use crate::dto::DocumentPrepareErrorDto as E;
    authorize("project_document_prepare").map_err(|_| E::UnauthorizedCaller)?;
    let url = window.url().map_err(|_| E::UnauthorizedCaller)?;
    let local = guard_owner_caller_allowed(
        window.label(),
        url.scheme(),
        url.host_str().unwrap_or_default(),
        url.port(),
    );
    if !local {
        return Err(E::UnauthorizedCaller);
    }
    let root = state.inner.lock().map_err(|_| E::WorkspaceRejected {
        reason: "HostStateUnavailable".into(),
    })?;
    let mut dispatch = app.host.lock().map_err(|_| E::WorkspaceRejected {
        reason: "DispatchStateUnavailable".into(),
    })?;
    dispatch.project_document_prepare(
        root.fs(),
        &root.host_settings().project_root,
        &args,
        window.label(),
        local,
    )
}

/// DOC-ENTRY-01 explicit adoption; no automatic registration.
#[tauri::command]
pub fn project_document_adopt(
    window: WebviewWindow,
    app: State<'_, AppState>,
    state: State<'_, HostState>,
    args: crate::dto::DocumentAdoptArgs,
) -> Result<crate::dto::DocumentAdoptResultDto, crate::dto::DocumentAdoptErrorDto> {
    use crate::dto::DocumentAdoptErrorDto as E;
    authorize("project_document_adopt").map_err(|_| E::UnauthorizedCaller)?;
    let url = window.url().map_err(|_| E::UnauthorizedCaller)?;
    let local = guard_owner_caller_allowed(
        window.label(),
        url.scheme(),
        url.host_str().unwrap_or_default(),
        url.port(),
    );
    if !local {
        return Err(E::UnauthorizedCaller);
    }
    // Keep the trusted settings binding stable until the existing manifest
    // operation completes; use the existing HostState -> AppState lock order.
    let root = state.inner.lock().map_err(|_| E::ProjectNotBound)?;
    let mut dispatch = app.host.lock().map_err(|_| E::ProjectNotBound)?;
    let candidate = crate::document_identity::new_document_id_candidate();
    let current = &root.host_settings().project_root;
    write_document_list(root.fs(), current, |fs| {
        dispatch.project_document_adopt(fs, current, &args, &candidate, window.label(), local)
    })
}

#[cfg(test)]
mod guard_owner_caller_tests {
    use super::{guard_native_observation, guard_owner_caller_allowed, guard_owner_public_error};
    use crate::dispatch::{GuardAuthorityError, GuardCandidateError, GuardNativeObservation};
    use rfd::MessageDialogResult;

    const DISPATCH_PERMISSIONS: &str = include_str!("../permissions/dispatch.toml");
    const MAIN_CAPABILITY: &str = include_str!("../capabilities/default.json");
    const UIDESIGN_CAPABILITY: &str = include_str!("../capabilities/uidesign-window.json");

    #[test]
    fn guard_owner_caller_accepts_only_main_local_origins() {
        for (scheme, host) in [
            ("tauri", "localhost"),
            ("http", "tauri.localhost"),
            ("https", "tauri.localhost"),
        ] {
            assert!(
                guard_owner_caller_allowed("main", scheme, host, None),
                "{scheme}://{host}"
            );
        }
        for (label, scheme, host, port) in [
            ("settings", "tauri", "localhost", None),
            ("main", "https", "example.com", None),
            ("main", "http", "localhost", Some(1420)),
            ("main", "http", "tauri.localhost", Some(1420)),
        ] {
            assert!(
                !guard_owner_caller_allowed(label, scheme, host, port),
                "{label} {scheme}://{host}:{port:?}"
            );
        }
    }

    #[test]
    fn guard_native_dialog_result_preserves_yes_no_cancel_semantics() {
        assert_eq!(
            guard_native_observation(MessageDialogResult::Yes),
            GuardNativeObservation::Yes
        );
        assert_eq!(
            guard_native_observation(MessageDialogResult::No),
            GuardNativeObservation::No
        );
        assert_eq!(
            guard_native_observation(MessageDialogResult::Cancel),
            GuardNativeObservation::Cancel
        );
    }

    #[test]
    fn guard_owner_invoke_permission_isolated_to_main_capability() {
        let dispatch_default = DISPATCH_PERMISSIONS
            .split("[[set]]")
            .find(|section| section.contains("identifier = \"dispatch-default\""))
            .expect("shared dispatch set");
        assert!(!dispatch_default.contains("allow-owner-classify-guard-task"));
        let owner_set = DISPATCH_PERMISSIONS
            .split("[[set]]")
            .find(|section| section.contains("identifier = \"guard-owner-default\""))
            .expect("dedicated owner permission set");
        assert!(owner_set.contains("allow-owner-classify-guard-task"));

        let capability: serde_json::Value = serde_json::from_str(MAIN_CAPABILITY).unwrap();
        assert_eq!(capability["windows"], serde_json::json!(["main"]));
        assert!(capability["permissions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| { item.as_str() == Some("guard-owner-default") }));
        let uidesign: serde_json::Value = serde_json::from_str(UIDESIGN_CAPABILITY).unwrap();
        assert_eq!(
            uidesign["windows"],
            serde_json::json!(["ui-editor", "ui-viewer"])
        );
        assert!(!uidesign["permissions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| { item.as_str() == Some("guard-owner-default") }));
    }

    #[test]
    fn guard_owner_errors_use_the_approved_stable_codes() {
        assert_eq!(
            guard_owner_public_error(&GuardCandidateError::UnknownTask),
            "INTENT_UNKNOWN"
        );
        assert_eq!(
            guard_owner_public_error(&GuardCandidateError::InvalidCandidate),
            "APPROVAL_NOT_READY"
        );
        assert_eq!(
            guard_owner_public_error(&GuardCandidateError::Authority(
                GuardAuthorityError::MissingRecord
            )),
            "APPROVAL_NOT_FOUND"
        );
        assert_eq!(
            guard_owner_public_error(&GuardCandidateError::Authority(GuardAuthorityError::Stale(
                "input_fp"
            ))),
            "APPROVAL_STALE:input_fp"
        );
        assert_eq!(
            guard_owner_public_error(&GuardCandidateError::Authority(
                GuardAuthorityError::Revoked
            )),
            "APPROVAL_REVOKED"
        );
        assert_eq!(
            guard_owner_public_error(&GuardCandidateError::Authority(
                GuardAuthorityError::Consumed
            )),
            "APPROVAL_CONSUMED"
        );
        assert_eq!(
            guard_owner_public_error(&GuardCandidateError::Authority(
                GuardAuthorityError::RedUnqualified
            )),
            "RED_UNQUALIFIED"
        );
        assert_eq!(
            guard_owner_public_error(&GuardCandidateError::Authority(
                GuardAuthorityError::RequiresApproval
            )),
            "IMPLEMENTATION_REQUIRES_APPROVAL"
        );
    }
}

fn guard_native_observation(
    result: MessageDialogResult,
) -> crate::dispatch::GuardNativeObservation {
    match result {
        MessageDialogResult::Yes => crate::dispatch::GuardNativeObservation::Yes,
        MessageDialogResult::No => crate::dispatch::GuardNativeObservation::No,
        MessageDialogResult::Cancel | MessageDialogResult::Ok | MessageDialogResult::Custom(_) => {
            crate::dispatch::GuardNativeObservation::Cancel
        }
    }
}

fn guard_owner_public_error(error: &crate::dispatch::GuardCandidateError) -> String {
    use crate::dispatch::{GuardAuthorityError as Authority, GuardCandidateError as Candidate};

    match error {
        Candidate::UnknownTask => "INTENT_UNKNOWN".to_owned(),
        Candidate::Authority(authority) => match authority {
            Authority::AuthorityDenied | Authority::NativeDeclined => "AUTHORITY_DENIED".to_owned(),
            Authority::IntentUnknown => "INTENT_UNKNOWN".to_owned(),
            Authority::RequiresApproval => "IMPLEMENTATION_REQUIRES_APPROVAL".to_owned(),
            Authority::MissingRecord => "APPROVAL_NOT_FOUND".to_owned(),
            Authority::Stale(field) => format!("APPROVAL_STALE:{field}"),
            Authority::Revoked => "APPROVAL_REVOKED".to_owned(),
            Authority::Consumed => "APPROVAL_CONSUMED".to_owned(),
            Authority::RedUnqualified => "RED_UNQUALIFIED".to_owned(),
            Authority::NotReady | Authority::InvalidManifest => "APPROVAL_NOT_READY".to_owned(),
        },
        Candidate::Capture(_) => "RED_UNQUALIFIED".to_owned(),
        Candidate::NotReady
        | Candidate::InvalidCandidate
        | Candidate::ProjectNotFound
        | Candidate::ProjectReadFailure
        | Candidate::Snapshot(_) => "APPROVAL_NOT_READY".to_owned(),
    }
}

pub(crate) fn guard_owner_caller_allowed(
    label: &str,
    scheme: &str,
    host: &str,
    port: Option<u16>,
) -> bool {
    label == "main"
        && port.is_none()
        && matches!(
            (scheme, host),
            ("tauri", "localhost") | ("http", "tauri.localhost") | ("https", "tauri.localhost")
        )
}

/// PD-WIRE-ROOT-01: explicit arg wins; else host settings; unbound → clear error (no `/demo/root`).
pub(crate) fn resolve_bound_project_root(
    explicit: Option<&str>,
    settings: &HostSettings,
) -> Result<String, String> {
    let from_arg = explicit.map(str::trim).filter(|s| !s.is_empty());
    if let Some(r) = from_arg {
        if r == "/demo/root" {
            return Err(
                "project_root must not be hardcoded /demo/root — bind a real project root".into(),
            );
        }
        return Ok(r.to_string());
    }
    match settings.bound_project_root() {
        Some(r) if r == "/demo/root" => Err(
            "project_root must not be hardcoded /demo/root — bind a real project root".into(),
        ),
        Some(r) => Ok(r.to_string()),
        None => Err(
            "project_root not bound — open a project (開啟專案／settings.project_root) before start_run／git／board"
                .into(),
        ),
    }
}

/// Join relative board path under project root; absolute paths pass through.
fn resolve_board_path_under_root(project_root: &str, path: &str) -> String {
    let p = path.trim();
    let default = eluslot_host::DEFAULT_BOARD_PATH_HINT;
    let rel = if p.is_empty() { default } else { p };
    let candidate = Path::new(rel);
    if candidate.is_absolute() {
        return rel.to_string();
    }
    let mut out = PathBuf::from(project_root.trim());
    out.push(rel);
    out.to_string_lossy().into_owned()
}

// ── PD-CMD-01 ───────────────────────────────────────────────────────────────

#[tauri::command]
pub fn list_commands() -> Vec<CommandDescriptor> {
    let mut cmds = DispatchHost::list_commands();
    // Surface HOST allowlisted commands in the catalogue (no shell).
    for name in [
        "host_get_phase",
        "host_get_settings",
        "host_set_settings",
        "host_set_agent_settings",
        "host_pick_project_directory",
        "host_new_project_directory",
        "host_create_project_directory",
        "file_save",
        "host_request_shutdown",
        "git_workbench_summary",
        "git_workbench_diff",
        "git_write_commit",
        "git_write_push",
        "git_switch_branch",
        "git_write_identity",
        "git_write_ignore",
        "git_write_stash_apply",
        "git_write_stash_pop",
        "git_write_stash_drop",
        "git_write_stash_push",
        "git_write_tag",
        "git_write_tag_delete",
        "git_write_tag_push",
        "git_write_branch_create",
        "git_write_branch_delete",
        "git_write_branch_rename",
        "git_write_remote_add",
        "git_write_remote_remove",
        "git_write_remote_set_url",
        "git_write_remote_rename",
        "git_write_set_upstream",
        "git_write_unset_upstream",
        "git_write_stage_all",
        "git_write_unstage_all",
        "git_write_stage_file",
        "git_write_unstage_file",
        "git_write_stage_hunk",
        "git_write_fetch",
        "git_write_fetch_prune",
        "git_write_pull_ff_only",
        "git_write_conflict_save",
        "git_write_conflict_continue",
        "git_write_conflict_abort",
        "git_write_conflict_skip",
        "git_index_commit_preview",
        "git_index_commit_confirm",
        "load_local_board",
        "deploy_status",
        "deploy_check",
        "list_artifacts",
        "ports_status",
        "spec_load_fixture",
        "spec_get_projection",
        "spec_get_revision",
        "spec_approve",
        "spec_try_set_contract",
        "spec_revise",
        "arch_get_projection",
        "listen_get_projection",
        "project_pd_report",
        "uidesign_package_status",
        "uidesign_open_package",
        "uidesign_save_design",
        "uidesign_load_design",
        "uidesign_build_preview",
        "uidesign_ask_agent",
        "scene_save",
        "scene_load",
        "import_preview",
        "owner_classify_guard_task",
    ] {
        cmds.push(CommandDescriptor {
            name: name.into(),
            summary: format!("HOST IPC ({name})"),
        });
    }
    cmds
}

#[tauri::command]
pub fn get_board(state: State<'_, AppState>) -> Result<BoardView, String> {
    let host = state.host.lock().map_err(|_| poison_dispatch())?;
    Ok(host.get_board())
}

/// PD-BOARD-LIVE-01／PD-WIRE-ROOT-01／PD-BOARD-LIVE-JSON-IPC-01: read local
/// `docs/board.json` → Core projection.
/// Uses bound `project_root` + `board_path` (never `/demo/root`). Never write-back.
/// Never contacts `:8788`／`:28789`.
#[tauri::command]
pub fn load_local_board(
    app: State<'_, AppState>,
    host: State<'_, HostState>,
    args: Option<LoadLocalBoardArgs>,
) -> Result<LoadLocalBoardResult, String> {
    let args = args.unwrap_or_default();
    let mut root = host.inner.lock().map_err(|_| poison_host())?;
    load_local_board_core(&app.host, &mut root, args)
}

/// 03 §4「存回設定的值」: comparison key for board paths — `\` becomes `/`,
/// case-insensitive (Windows paths). String-only; no filesystem access.
fn board_path_key(p: &str) -> String {
    p.trim().replace('\\', "/").to_lowercase()
}

/// 03 §4「存回設定的值」(02-16): the value saved in host settings for a board
/// read from `full_path`. Under `<project_root>/` → relative path with `/`;
/// otherwise the full path unchanged. String-only, like [`board_path_key`].
/// 02-17: a rest whose first segment is empty or that has a `..` segment may
/// leave the root, so the full path is kept (no `..` normalising).
fn board_path_for_settings(project_root: &str, full_path: &str) -> String {
    let full = full_path.trim().replace('\\', "/");
    let root = project_root.trim().replace('\\', "/");
    let prefix = format!("{}/", root.trim_end_matches('/'));
    if prefix.len() > 1 {
        if let (Some(head), Some(rest)) = (full.get(..prefix.len()), full.get(prefix.len()..)) {
            if !rest.is_empty()
                && head.to_lowercase() == prefix.to_lowercase()
                && stays_under_root(rest)
            {
                return rest.to_string();
            }
        }
    }
    full_path.trim().to_string()
}

/// 02-17: `rest` (after `<project_root>/`, `/`-separated) stays under the root
/// only when its first segment is not empty and no segment is exactly `..`.
fn stays_under_root(rest: &str) -> bool {
    !rest.starts_with('/') && !rest.split('/').any(|seg| seg == "..")
}

/// S-BOARD-LIVE-JSON (06-tdd.md §4): testable body of [`load_local_board`].
/// Lock order unchanged: host root is held by the caller, dispatch locked briefly.
pub(crate) fn load_local_board_core(
    dispatch_host: &std::sync::Mutex<DispatchHost>,
    root: &mut CompositionRoot,
    args: LoadLocalBoardArgs,
) -> Result<LoadLocalBoardResult, String> {
    let project_root =
        match resolve_bound_project_root(args.project_root.as_deref(), root.host_settings()) {
            Ok(r) => r,
            Err(msg) => {
                let empty = {
                    let mut dispatch = dispatch_host.lock().map_err(|_| poison_dispatch())?;
                    dispatch.work_tags_of_project("");
                    dispatch.replace_projection_tasks(Vec::new())
                };
                return Ok(LoadLocalBoardResult {
                    status: "error".into(),
                    path: String::new(),
                    message: Some(msg),
                    write_back: false,
                    board: empty,
                });
            }
        };

    let path_raw = args
        .path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| root.host_settings().board_path.trim().to_string());

    // S-BOARD-LIVE-JSON-02/03 (03 §4): old PROJECT-BOARD.html and app-saved full
    // `<folder>/docs/board.json` defaults (rule 3) → docs/board.json; others unchanged.
    let path_raw = eluslot_host::effective_board_path(&path_raw, &project_root);
    let path = resolve_board_path_under_root(&project_root, &path_raw);

    match load_board_file(root.fs(), &path) {
        Ok(snap) => {
            let as_of = snap.as_of.clone();
            // Persist only on success, and persist the switched path (02-5／02-6).
            // A failed settings write must not drop the board that was read (02-13,
            // 03 §5 情境 4): keep the reason and append it to the message below.
            // 02-16: save the path relative to the project root; 02-15: an unchanged
            // value is not written, so a locked settings file gives no warning.
            let to_save = board_path_for_settings(&project_root, &path);
            let unchanged =
                board_path_key(&to_save) == board_path_key(&root.host_settings().board_path);
            let persist_error = if args.persist_path && !unchanged {
                let mut next = root.host_settings().clone();
                next.board_path = to_save;
                root.set_host_settings_unasked(next).err().map(|e| e.to_string())
            } else {
                None
            };
            let records: Vec<TaskRecord> = snap
                .tasks
                .into_iter()
                .map(|t| TaskRecord {
                    id: t.id,
                    title: t.title,
                    zone: Zone::parse(&t.zone).unwrap_or(Zone::Gray),
                })
                .collect();
            let count = records.len();
            let empty = count == 0;
            let board = {
                let mut dispatch = dispatch_host.lock().map_err(|_| poison_dispatch())?;
                dispatch.work_tags_of_project(&project_root);
                dispatch.replace_projection_tasks(records);
                dispatch.work_tags_of_loaded_board();
                dispatch.get_board()
            };
            // 02-ui-ux §3 S2／S3.
            let mut message = if empty {
                format!("看板沒有卡片：{path}")
            } else {
                match as_of {
                    Some(a) => format!("已載入 {count} 張卡（資料時間 {a}）"),
                    None => format!("已載入 {count} 張卡"),
                }
            };
            if let Some(reason) = persist_error {
                message.push_str(&format!("；看板路徑沒有存回設定：{reason}"));
            }
            Ok(LoadLocalBoardResult {
                status: if empty { "empty".into() } else { "ok".into() },
                path,
                message: Some(message),
                write_back: false,
                board,
            })
        }
        Err(e) => {
            let empty = {
                let mut dispatch = dispatch_host.lock().map_err(|_| poison_dispatch())?;
                dispatch.work_tags_of_project(&project_root);
                dispatch.replace_projection_tasks(Vec::new())
            };
            Ok(LoadLocalBoardResult {
                status: "error".into(),
                path,
                message: Some(e.to_string()),
                write_back: false,
                board: empty,
            })
        }
    }
}

#[tauri::command]
pub fn upsert_task(state: State<'_, AppState>, args: UpsertTaskArgs) -> Result<BoardView, String> {
    let mut host = state.host.lock().map_err(|_| poison_dispatch())?;
    host.upsert_task(args)
}

#[tauri::command]
pub fn set_task_zone(state: State<'_, AppState>, args: SetZoneArgs) -> Result<BoardView, String> {
    let mut host = state.host.lock().map_err(|_| poison_dispatch())?;
    host.set_task_zone(&args.id, &args.zone)
}

/// PD-WIRE-AGENT-01／PD-REMAIN-LIVE-MCP-01 — Live gate on the **command** path
/// (host settings only). UI selects provider＋settings; never hits CLI／MCP adapters.
/// Guard／FLOW／EVID remain on the command → DispatchHost path.
///
/// - `dry_run: true` → Ok (DryRun).
/// - `dry_run: false` + `!agent_active` → readable「Live 未核准」.
/// - Live **CLI**: invalid CLI path →「路徑無效」.
/// - Live **MCP**: empty／`:8788`／`:8787` →「路徑無效」／NOT RUN target.
/// Provider-scoped so SPAWN／MCP can land in parallel without cross-blocking.
pub fn preflight_live_agent_dispatch(
    settings: &HostSettings,
    fs: &dyn FileSystemPort,
    dry_run: bool,
    provider: ProviderDto,
) -> Result<(), String> {
    if dry_run {
        return Ok(());
    }
    if !settings.agent_active {
        return Err(
            "Live 未核准：請先在設定「存為作用中」（agent_active=false）；\
             派工僅經 start_run → DispatchHost → EXEC，UI 不直呼 CLI／MCP"
                .into(),
        );
    }
    match provider {
        ProviderDto::Cli => {
            let cli_path = &settings.agent.cli.selected_config().path;
            if !is_cli_path_activatable(cli_path, fs) {
                return Err(format!(
                    "Live 路徑無效不可啟動（CLI）：{cli_path}；無效／空白路徑不可 Live；秘密不進投影"
                ));
            }
        }
        ProviderDto::Mcp => {
            let endpoint = &settings.agent.mcp.endpoint;
            if endpoint.trim().is_empty() || !is_mcp_endpoint_activatable(endpoint) {
                return Err(format!(
                    "NOT RUN／路徑無效（MCP endpoint）：{endpoint}；禁 :8788／:8787；\
                     無目標不可 Live；秘密不進投影"
                ));
            }
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn start_run(app: AppHandle, args: StartRunArgs) -> Result<StartRunResult, String> {
    // PD-WIRE-ROOT-01 + PD-WIRE-AGENT-01 + PD-REMAIN-LIVE-SPAWN-01 + PD-REMAIN-LIVE-MCP-01:
    // bind root＋Live gate, see `live_start`. Never UI→adapters.
    off_the_main_thread(move || {
        let (state, host_state) = (app.state::<AppState>(), app.state::<HostState>());
        start_checked(&state, &host_state, args, DispatchHost::start_run)
    })
    .await
}

/// PD-GUARD-CMD-01: start gate — unapproved／invalid RED → `CODE:detail` in reasons.
#[tauri::command]
pub fn guard_check_start(
    state: State<'_, AppState>,
    packet: GuardPacketDto,
) -> Result<GuardDecisionView, String> {
    authorize("guard_check_start").map_err(|e| e.to_string())?;
    let host = state.host.lock().map_err(|_| poison_dispatch())?;
    Ok(host.guard_check_start(&packet))
}

/// GC01/GC05: prepare a bounded HOST candidate, then obtain a native rfd
/// observation outside the DispatchHost mutex. The invoke DTO has no approval
/// or confirmation field; only a Rust-controlled Yes can complete the step.
#[tauri::command]
pub async fn owner_classify_guard_task(
    window: WebviewWindow,
    state: State<'_, AppState>,
    args: OwnerClassifyGuardTaskArgs,
) -> Result<u64, String> {
    authorize("owner_classify_guard_task").map_err(|error| error.to_string())?;
    let url = window.url().map_err(|error| error.to_string())?;
    if !guard_owner_caller_allowed(
        window.label(),
        url.scheme(),
        url.host_str().unwrap_or_default(),
        url.port(),
    ) {
        return Err("GUARD_OWNER_CALLER_NOT_TRUSTED".into());
    }
    let (candidate_ref, summary) = match args.intent.as_str() {
        "generic" => {
            if args.candidate.is_some() {
                return Err("GUARD_GENERIC_CANDIDATE_FORBIDDEN".into());
            }
            let candidate_ref = {
                let mut host = state.host.lock().map_err(|_| poison_dispatch())?;
                host.guard_prepare_generic_classification(&args.task_id)
                    .map_err(|error| guard_owner_public_error(&error))?
            };
            (
                candidate_ref,
                format!(
                    "Classify this task as generic?\n\nTask: {}\n\nGeneric classification grants no implementation, RED capture, approval, or execution authority.",
                    args.task_id
                ),
            )
        }
        "implementation" => {
            let draft = args
                .candidate
                .ok_or_else(|| "GUARD_CANDIDATE_REQUIRED".to_string())?;
            let candidate_ref = {
                let mut host = state.host.lock().map_err(|_| poison_dispatch())?;
                host.guard_prepare_candidate(&args.task_id, &draft)
                    .map_err(|error| guard_owner_public_error(&error))?
            };
            let summary = format!(
                "Confirm this implementation candidate?\n\nTask: {}\nModule: {}\nProject: {}\nWorking root: {}\nManifest revision: {}\nInput paths: {}\nArchitecture paths: {}\nBDD paths: {}\nSkeleton paths: {}\nTest paths: {}\nBuild executable: {}\nExact argv: {:?}\nWorking directory: {}\nTarget: {}\nTest: {}\nBDD: {}\nAllowed paths: {}\nProtected paths: {}\n\nThis confirms task intent only. It does not approve or run the RED job.",
                args.task_id,
                draft.module_id,
                draft.project_id,
                draft.red_job.cwd_ref,
                draft.manifest_revision,
                draft.input_paths.join(", "),
                draft.architecture_paths.join(", "),
                draft.bdd_paths.join(", "),
                draft.skeleton_paths.join(", "),
                draft.test_paths.join(", "),
                draft.red_job.program,
                draft.red_job.build_argv,
                draft.red_job.cwd_ref,
                draft.red_job.test_target,
                draft.red_job.test_id,
                draft.red_job.bdd_id,
                draft.envelope.allowed_patterns.join(", "),
                draft.envelope.protected_patterns.join(", "),
            );
            (candidate_ref, summary)
        }
        _ => return Err("GUARD_OWNER_INTENT_UNSUPPORTED".into()),
    };
    let result = AsyncMessageDialog::new()
        .set_parent(&window)
        .set_level(MessageLevel::Warning)
        .set_title("SGenAxis implementation candidate")
        .set_description(summary)
        .set_buttons(MessageButtons::YesNoCancel)
        .show()
        .await;
    let observation = guard_native_observation(result);
    let mut host = state.host.lock().map_err(|_| poison_dispatch())?;
    host.guard_complete_candidate_confirmation(candidate_ref, observation)
        .map_err(|error| guard_owner_public_error(&error))?;
    Ok(candidate_ref)
}

/// PD-GUARD-CMD-01: pre-write path gate — protected／out-of-scope → `CODE:detail`.
#[tauri::command]
pub fn guard_check_changes(
    state: State<'_, AppState>,
    packet: GuardPacketDto,
) -> Result<GuardDecisionView, String> {
    authorize("guard_check_changes").map_err(|e| e.to_string())?;
    let host = state.host.lock().map_err(|_| poison_dispatch())?;
    Ok(host.guard_check_changes(&packet))
}

/// PD-GUARD-CMD-01: GUARD must allow before EXEC DryRun; reject → Err(`CODE:detail`).
#[tauri::command]
pub async fn start_implementation(
    app: AppHandle,
    args: StartImplementationArgs,
) -> Result<StartRunResult, String> {
    authorize("start_implementation").map_err(|e| e.to_string())?;
    off_the_main_thread(move || {
        let (state, host_state) = (app.state::<AppState>(), app.state::<HostState>());
        start_checked(&state, &host_state, args, DispatchHost::start_implementation)
    })
    .await
}

#[tauri::command]
pub fn poll_chunks(state: State<'_, AppState>, run_id: u64) -> Result<PollResult, String> {
    let mut host = state.host.lock().map_err(|_| poison_dispatch())?;
    host.poll_chunks(run_id)
}

#[tauri::command]
pub fn cancel_run(state: State<'_, AppState>, run_id: u64) -> Result<BoardView, String> {
    let mut host = state.host.lock().map_err(|_| poison_dispatch())?;
    host.cancel_run(run_id)
}

/// PD-EVID-UI-01 — read-only Inspector evidence summary (Provider Success ≠ green).
#[tauri::command]
pub fn get_evidence_summary(
    state: State<'_, AppState>,
    args: GetEvidenceSummaryArgs,
) -> Result<EvidenceSummaryDto, String> {
    let host = state.host.lock().map_err(|_| poison_dispatch())?;
    Ok(host.get_evidence_summary(&args.work_item_id))
}

/// PD-FLOW-EVID-GATE-01 — Accept via EVID+FLOW; missing evidence → yellow／reject.
#[tauri::command]
pub fn accept_work_item(
    state: State<'_, AppState>,
    args: WorkItemGateArgs,
) -> Result<BoardView, String> {
    let mut host = state.host.lock().map_err(|_| poison_dispatch())?;
    host.accept_work_item(&args.work_item_id)
}

/// PD-FLOW-EVID-GATE-01 — Complete via EVID+FLOW; Provider done ≠ green.
#[tauri::command]
pub fn complete_work_item(
    state: State<'_, AppState>,
    args: WorkItemGateArgs,
) -> Result<BoardView, String> {
    let mut host = state.host.lock().map_err(|_| poison_dispatch())?;
    host.complete_work_item(&args.work_item_id)
}

/// PD-REMAIN-WORK-TAGS-01 — batch BDD／TDD tags → DispatchHost／board projection.
#[tauri::command]
pub fn batch_work_tags(
    app: State<'_, AppState>,
    host: State<'_, HostState>,
    args: BatchWorkTagsArgs,
) -> Result<BoardView, String> {
    let root = host.inner.lock().map_err(|_| TAGS_UNAVAILABLE)?;
    batch_work_tags_core(&app.host, &root, args)
}

const TAGS_UNAVAILABLE: &str = "程式內部發生錯誤，請重新啟動後再試。沒有變更任何工項。";

/// Lock order as in [`load_local_board`]: first the host, then the dispatch.
pub(crate) fn batch_work_tags_core(
    dispatch_host: &std::sync::Mutex<DispatchHost>,
    root: &CompositionRoot,
    args: BatchWorkTagsArgs,
) -> Result<BoardView, String> {
    let mut host = dispatch_host.lock().map_err(|_| TAGS_UNAVAILABLE)?;
    host.work_tags_of_project(root.host_settings().bound_project_root().unwrap_or_default());
    host.batch_work_tags(args)
}

// ── PD-REMAIN-EDIT-01 (path C: UI → Command → DispatchHost → Core EditSession) ─

#[tauri::command]
pub fn edit_get_projection(state: State<'_, AppState>) -> Result<EditProjectionDto, String> {
    let mut host = state.host.lock().map_err(|_| poison_dispatch())?;
    Ok(host.edit_get_projection())
}

#[tauri::command]
pub fn edit_undo(state: State<'_, AppState>) -> Result<EditProjectionDto, String> {
    let mut host = state.host.lock().map_err(|_| poison_dispatch())?;
    host.edit_undo()
}

#[tauri::command]
pub fn edit_redo(state: State<'_, AppState>) -> Result<EditProjectionDto, String> {
    let mut host = state.host.lock().map_err(|_| poison_dispatch())?;
    host.edit_redo()
}

#[tauri::command]
pub fn edit_select_all(state: State<'_, AppState>) -> Result<EditProjectionDto, String> {
    let mut host = state.host.lock().map_err(|_| poison_dispatch())?;
    Ok(host.edit_select_all())
}

#[tauri::command]
pub fn edit_clear(state: State<'_, AppState>) -> Result<EditProjectionDto, String> {
    let mut host = state.host.lock().map_err(|_| poison_dispatch())?;
    Ok(host.edit_clear())
}

// ── PD-SPEC-UI-01 ─────────────────────────────────────────────────────────────

/// Load bundled sample ModuleSpec → Spec projection.
#[tauri::command]
pub fn spec_load_fixture(state: State<'_, AppState>) -> Result<SpecProjectionDto, String> {
    let mut host = state.host.lock().map_err(|_| poison_dispatch())?;
    host.spec_load_fixture()
}

/// Read-only Spec projection (empty when not loaded).
#[tauri::command]
pub fn spec_get_projection(state: State<'_, AppState>) -> Result<SpecProjectionDto, String> {
    let host = state.host.lock().map_err(|_| poison_dispatch())?;
    Ok(host.spec_get_projection())
}

/// PD-REMAIN-ARCH-UI-01 — module／dependency architecture projection (Command-sourced).
#[tauri::command]
pub fn arch_get_projection(state: State<'_, AppState>) -> Result<ArchProjectionDto, String> {
    let host = state.host.lock().map_err(|_| poison_dispatch())?;
    Ok(host.arch_get_projection())
}

/// PD-REMAIN-LISTEN-UI-01 — FS／Git／Agent listen projection (Command／bridge only; no UI notify).
#[tauri::command]
pub fn listen_get_projection(state: State<'_, AppState>) -> Result<ListenProjectionDto, String> {
    let mut host = state.host.lock().map_err(|_| poison_dispatch())?;
    Ok(host.listen_get_projection())
}

/// Revision＋contracts; approved → immutable flag for UI.
#[tauri::command]
pub fn spec_get_revision(
    state: State<'_, AppState>,
    args: SpecGetRevisionArgs,
) -> Result<SpecRevisionDto, String> {
    let host = state.host.lock().map_err(|_| poison_dispatch())?;
    host.spec_get_revision(args)
}

/// Approve a Draft revision (locks content hash; thereafter immutable in place).
#[tauri::command]
pub fn spec_approve(
    state: State<'_, AppState>,
    args: SpecApproveArgs,
) -> Result<SpecRevisionDto, String> {
    let mut host = state.host.lock().map_err(|_| poison_dispatch())?;
    host.spec_approve(args)
}

/// Attempt in-place contract edit. Approved → error string containing `REPLAN_REQUIRED`.
#[tauri::command]
pub fn spec_try_set_contract(
    state: State<'_, AppState>,
    args: SpecTrySetContractArgs,
) -> Result<SpecRevisionDto, String> {
    let mut host = state.host.lock().map_err(|_| poison_dispatch())?;
    host.spec_try_set_contract(args)
}

/// Separate revise entry — new Draft from approved baseline (never mutates baseline).
#[tauri::command]
pub fn spec_revise(
    state: State<'_, AppState>,
    args: SpecReviseArgs,
) -> Result<SpecRevisionDto, String> {
    let mut host = state.host.lock().map_err(|_| poison_dispatch())?;
    host.spec_revise(args)
}

// ── PD-REPORT-UI-01 ───────────────────────────────────────────────────────────

/// Project SPEC+EVID via `tools/pd_report` (read-only; empty evid → NOT RUN).
#[tauri::command]
pub fn project_pd_report(
    host: State<'_, HostState>,
    args: crate::pd_report_call::ProjectPdReportArgs,
) -> Result<crate::pd_report_call::ProjectPdReportDto, String> {
    let current_root = || {
        let root = host.inner.lock().map_err(|_| poison_host())?;
        let bound = root.host_settings().bound_project_root();
        Ok(bound.map(str::to_string))
    };
    crate::pd_report_call::project_pd_report_in(&StdFileSystem, &current_root, &args)
}

// ── PD-HOST-01 ──────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize)]
pub struct PhaseDto {
    pub phase: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CliProjectionDto {
    pub selected: String,
    pub claude_path: String,
    pub cursor_agent_path: String,
    pub codex_path: String,
    pub antigravity_path: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct McpProjectionDto {
    pub transport: String,
    pub server_name: String,
    pub endpoint: String,
    pub approved_tools: Vec<String>,
    pub has_secret: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct SettingsDto {
    pub version: u32,
    pub ui_theme: String,
    pub locale: String,
    /// Bound project root (PD-WIRE-ROOT-01／OPEN); empty = unbound.
    pub project_root: String,
    /// Local board file path (PD-BOARD-LIVE-01); never an HTTP mailbox URL.
    pub board_path: String,
    pub agent_active: bool,
    /// UI mode label: `"dry-run"`｜`"live"` (mirrors `agent_active`; PD-SET-UI-01).
    pub run_mode: String,
    /// CLI／MCP projection — **no** secret values (PD-SET-01／PD-SET-UI-01).
    pub agent_cli: CliProjectionDto,
    pub agent_mcp: McpProjectionDto,
    /// PD-START-INVALID-TOOL-01: what the user has to know about the settings at the start.
    pub start_notice: Option<String>,
    /// PD-SETTINGS-LIVE-SWITCH-01: Live is off until the project folder is checked.
    pub live_check: bool,
    /// For [`SetAgentSettingsArgs::live_turn`].
    pub live_turn: u64,
}

impl SettingsDto {
    fn of(root: &CompositionRoot) -> Self {
        Self {
            start_notice: root.start_notice(),
            live_check: root.live_waits(),
            live_turn: root.live_turn(),
            ..Self::from(root.host_settings())
        }
    }
}

impl From<&HostSettings> for SettingsDto {
    fn from(s: &HostSettings) -> Self {
        let p = s.agent_projection();
        Self {
            version: s.version,
            ui_theme: s.ui_theme.clone(),
            locale: s.locale.clone(),
            project_root: s.project_root.clone(),
            board_path: s.board_path.clone(),
            agent_active: s.agent_active,
            run_mode: if s.agent_active {
                "live".into()
            } else {
                "dry-run".into()
            },
            agent_cli: CliProjectionDto {
                selected: p.cli.selected.config_key().into(),
                claude_path: p.cli.claude_path,
                cursor_agent_path: p.cli.cursor_agent_path,
                codex_path: p.cli.codex_path,
                antigravity_path: p.cli.antigravity_path,
            },
            agent_mcp: McpProjectionDto {
                transport: p.mcp.transport.config_key().into(),
                server_name: p.mcp.server_name,
                endpoint: p.mcp.endpoint,
                approved_tools: p.mcp.approved_tools,
                has_secret: p.mcp.has_secret,
            },
            start_notice: None,
            live_check: false,
            live_turn: 0,
        }
    }
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct SetAgentSettingsArgs {
    /// Live on or off. Left out: it stays as it is, as far as the change allows that.
    pub activate: Option<bool>,
    /// With `activate: true`: turn on Live and change nothing else, and only if the mode, project
    /// and tool are still those of the [`SettingsDto`] with this number.
    #[serde(default)]
    pub live_turn: Option<u64>,
    pub selected: String,
    pub claude_path: String,
    pub cursor_agent_path: String,
    pub codex_path: String,
    pub antigravity_path: String,
    pub transport: String,
    pub server_name: String,
    pub endpoint: String,
    pub approved_tools: Vec<String>,
    /// Optional secret — stored in host settings, never returned in SettingsDto.
    /// Left out: the stored one stays. Empty: it is removed.
    pub secret_token: Option<String>,
}

fn parse_cli_kind(s: &str) -> Result<CliToolKind, String> {
    match s {
        "claude" => Ok(CliToolKind::Claude),
        "cursor-agent" => Ok(CliToolKind::CursorAgent),
        "codex" => Ok(CliToolKind::Codex),
        "antigravity" => Ok(CliToolKind::Antigravity),
        other => Err(format!("不認識的工具：{other}")),
    }
}

fn parse_transport(s: &str) -> Result<McpTransportKind, String> {
    match s {
        "stdio" => Ok(McpTransportKind::Stdio),
        "local-http-sse" => Ok(McpTransportKind::LocalHttpSse),
        other => Err(format!("不認識的連線方式：{other}")),
    }
}

fn apply_agent_args(
    doc: &mut AgentSettingsDocument,
    args: &SetAgentSettingsArgs,
) -> Result<(), String> {
    let live_approved = doc.cli.live_approved;
    let secret_token = match &args.secret_token {
        None => doc.mcp.secret_token.clone(),
        Some(token) => Some(token.clone()).filter(|token| !token.is_empty()),
    };
    doc.cli = CliAgentSettings {
        selected: parse_cli_kind(&args.selected)?,
        claude: CliToolConfig::new(&args.claude_path, doc.cli.claude.args.clone()),
        cursor_agent: CliToolConfig::new(
            &args.cursor_agent_path,
            doc.cli.cursor_agent.args.clone(),
        ),
        codex: CliToolConfig::new(&args.codex_path, doc.cli.codex.args.clone()),
        antigravity: CliToolConfig::new(&args.antigravity_path, doc.cli.antigravity.args.clone()),
        live_approved,
    };
    doc.mcp = McpAgentSettings {
        transport: parse_transport(&args.transport)?,
        server_name: args.server_name.clone(),
        endpoint: args.endpoint.clone(),
        approved_tools: args.approved_tools.clone(),
        secret_token,
    };
    Ok(())
}

fn phase_dto(phase: LifecyclePhase) -> PhaseDto {
    PhaseDto {
        phase: phase.as_str().into(),
    }
}

#[tauri::command]
pub fn host_get_phase(state: State<'_, HostState>) -> Result<PhaseDto, String> {
    authorize("host_get_phase").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    Ok(phase_dto(root.phase()))
}

#[tauri::command]
pub fn host_get_settings(state: State<'_, HostState>) -> Result<SettingsDto, String> {
    authorize("host_get_settings").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    Ok(SettingsDto::of(&root))
}

#[tauri::command]
pub fn host_set_settings(
    state: State<'_, HostState>,
    ui_theme: String,
    locale: String,
    board_path: Option<String>,
    project_root: Option<String>,
) -> Result<SettingsDto, String> {
    authorize("host_set_settings").map_err(|e| e.to_string())?;
    let mut root = state.inner.lock().map_err(|_| poison_host())?;
    store_settings(&mut root, ui_theme, locale, board_path, project_root)
}

fn store_settings(
    root: &mut CompositionRoot,
    ui_theme: String,
    locale: String,
    board_path: Option<String>,
    project_root: Option<String>,
) -> Result<SettingsDto, String> {
    let binding = project_root
        .as_deref()
        .is_some_and(|p| !p.trim().is_empty());
    let mut next = merge_file_save_settings(
        root.host_settings(),
        Some(ui_theme),
        Some(locale),
        board_path,
        project_root,
    )
    .map_err(not_saved)?;
    if binding && next.board_path == EXAMPLE_BOARD {
        let file = resolve_board_path_under_root(&next.project_root, &next.board_path);
        // Only if it is certain that there is no such file; one that cannot be read may be there.
        if matches!(
            root.fs().read(&file),
            Err(eluslot_ports::PortError::NotFound(_))
        ) {
            next.board_path = String::new();
        }
    }
    save_settings(root, next)
}

/// The board of the example project. An earlier version could write it into the settings.
const EXAMPLE_BOARD: &str = "PROJECT-BOARD.xml";

fn save_settings(root: &mut CompositionRoot, next: HostSettings) -> Result<SettingsDto, String> {
    root.set_host_settings(next)
        .map_err(|e| not_saved(settings_reason(e)))?;
    Ok(SettingsDto::of(root))
}

fn not_saved(reason: String) -> String {
    format!("{reason}。設定沒有儲存。")
}

fn settings_reason(error: eluslot_host::HostError) -> String {
    use eluslot_host::HostError;
    match error {
        HostError::Lifecycle(_) => "程式正在關閉".into(),
        HostError::SettingsUnread | HostError::LiveFolder(_) => error.to_string(),
        HostError::Settings(detail) => format!("設定的內容不正確（{detail}）"),
        other => format!("無法寫入設定檔（{other}）"),
    }
}

/// PD-REMAIN-FILE-SAVE-01: merge known host-settings fields only (no free-form write path).
fn merge_file_save_settings(
    current: &HostSettings,
    ui_theme: Option<String>,
    locale: Option<String>,
    board_path: Option<String>,
    project_root: Option<String>,
) -> Result<HostSettings, String> {
    let mut next = current.clone();
    if let Some(t) = ui_theme {
        next.ui_theme = t;
    }
    if let Some(l) = locale {
        next.locale = l;
    }
    if let Some(bp) = board_path {
        let trimmed = bp.trim().to_string();
        if trimmed.starts_with("http://")
            || trimmed.starts_with("https://")
            || trimmed.contains(":8788")
            || trimmed.contains(":8787")
        {
            return Err("看板路徑要是這台電腦上的檔案，不可為 http、:8788 或 :8787".into());
        }
        next.board_path = trimmed;
    }
    if let Some(pr) = project_root {
        let trimmed = pr.trim().to_string();
        if trimmed == "/demo/root" {
            return Err("不可綁定 /demo/root，請選擇實際的專案資料夾".into());
        }
        if trimmed.starts_with("http://")
            || trimmed.starts_with("https://")
            || trimmed.contains("://")
            || trimmed.contains(":8788")
            || trimmed.contains(":8787")
        {
            return Err("專案路徑要是這台電腦上的資料夾，不可為網址".into());
        }
        next.project_root = trimmed;
    }
    next.validate().map_err(settings_reason)?;
    Ok(next)
}

/// PD-REMAIN-FILE-SAVE-01 result — persists settings／board binding only.
#[derive(Debug, Clone, Serialize)]
pub struct FileSaveResult {
    /// `"ok"`
    pub status: String,
    /// Always `false` — never write-backs PROJECT-BOARD.html／JSON.
    pub board_write_back: bool,
    /// Fixed store kind only (`host-settings`); never a caller-chosen write path.
    pub persisted_kind: String,
    pub settings: SettingsDto,
    pub message: Option<String>,
}

/// PD-REMAIN-FILE-SAVE-01: UI → `file_save` → HostSettings store (fixed path).
/// Accepts only known settings fields — **no** arbitrary path／`write_path`／board file write.
#[tauri::command]
pub fn file_save(
    state: State<'_, HostState>,
    ui_theme: Option<String>,
    locale: Option<String>,
    board_path: Option<String>,
    project_root: Option<String>,
) -> Result<FileSaveResult, String> {
    authorize("file_save").map_err(|e| e.to_string())?;
    let mut root = state.inner.lock().map_err(|_| poison_host())?;
    let next = merge_file_save_settings(
        root.host_settings(),
        ui_theme,
        locale,
        board_path,
        project_root,
    )?;
    root.set_host_settings(next).map_err(|e| e.to_string())?;
    Ok(FileSaveResult {
        status: "ok".into(),
        board_write_back: false,
        persisted_kind: "host-settings".into(),
        settings: SettingsDto::of(&root),
        message: Some(
            "已持久化 host settings／看板路徑綁定（固定 host-settings；無看板寫回）".into(),
        ),
    })
}

/// PD-WIRE-OPEN-01: native folder dialog only.
/// Does **not** mutate settings — UI must persist via [`host_set_settings`] (`project_root`),
/// then refresh projections through `load_local_board`／`get_board`／`git_workbench_*`.
#[derive(Debug, Clone, Serialize)]
pub struct PickProjectDirectoryResult {
    /// `"ok"`｜`"cancelled"`｜`"error"`
    pub status: String,
    pub path: String,
    pub message: Option<String>,
    /// For `wizard_begin`: stands for `path`, once.
    pub selection: Option<String>,
    /// The folder is a project with a scene.
    pub has_scene: bool,
}

#[tauri::command]
pub fn host_pick_project_directory(
    window: WebviewWindow,
    state: State<'_, HostState>,
) -> Result<PickProjectDirectoryResult, String> {
    authorize("host_pick_project_directory").map_err(|e| e.to_string())?;
    let picked = rfd::FileDialog::new().set_title("開啟專案").pick_folder();
    let Some(path) = picked else {
        return Ok(PickProjectDirectoryResult {
            status: "cancelled".into(),
            path: String::new(),
            message: Some("已取消開啟專案".into()),
            selection: None,
            has_scene: false,
        });
    };
    let path_str = path.to_string_lossy().to_string();
    if path_str.trim() == "/demo/root" {
        return Ok(PickProjectDirectoryResult {
            status: "error".into(),
            path: String::new(),
            message: Some("不可綁定 /demo/root — 請選擇真實本機專案目錄".into()),
            selection: None,
            has_scene: false,
        });
    }
    if !path.is_dir() {
        return Ok(PickProjectDirectoryResult {
            status: "error".into(),
            path: path_str,
            message: Some("選取路徑不是有效目錄".into()),
            selection: None,
            has_scene: false,
        });
    }
    let selection = Caller::of(&window)
        .ok()
        .and_then(|caller| wizard_calls::offer_place(&caller, &state, &path_str));
    Ok(PickProjectDirectoryResult {
        status: "ok".into(),
        has_scene: state
            .inner
            .lock()
            .is_ok_and(|host| has_scene(host.fs(), &path_str)),
        path: path_str,
        message: Some("已選取目錄（尚未持久化 — 由 host_set_settings 寫入）".into()),
        selection,
    })
}

/// PD-REMAIN-FILE-NEW-01: legacy save-file dialog + create via [`FileSystemPort`].
/// Prefer [`host_create_project_directory`] (PD-BUG-FILE-NEW-01). Does **not** mutate settings.
#[tauri::command]
pub fn host_new_project_directory(
    state: State<'_, HostState>,
) -> Result<PickProjectDirectoryResult, String> {
    authorize("host_new_project_directory").map_err(|e| e.to_string())?;
    let picked = rfd::FileDialog::new()
        .set_title("新增專案 — 選擇新資料夾名稱與位置")
        .set_file_name("NewProject")
        .save_file();
    let Some(path) = picked else {
        return Ok(PickProjectDirectoryResult {
            status: "cancelled".into(),
            path: String::new(),
            message: Some("已取消新增專案".into()),
            selection: None,
            has_scene: false,
        });
    };
    let path_str = path.to_string_lossy().to_string();
    let root = state.inner.lock().map_err(|_| poison_host())?;
    match eluslot_host::create_new_project_root(root.fs(), &path_str) {
        Ok(created) => Ok(PickProjectDirectoryResult {
            status: "ok".into(),
            path: created,
            message: Some("已建立專案目錄（尚未持久化 — 由 host_set_settings 寫入）".into()),
            selection: None,
            has_scene: false,
        }),
        Err(e) => Ok(PickProjectDirectoryResult {
            status: "error".into(),
            path: String::new(),
            message: Some(e.to_string()),
            selection: None,
            has_scene: false,
        }),
    }
}

/// PD-BUG-FILE-NEW-01: create `parent`/`name` via [`FileSystemPort`] (no dialog).
/// UI supplies name + parent from `host_pick_project_directory`. Does **not** mutate settings.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateProjectDirectoryArgs {
    pub parent: String,
    pub name: String,
}

#[tauri::command]
pub fn host_create_project_directory(
    state: State<'_, HostState>,
    args: CreateProjectDirectoryArgs,
) -> Result<PickProjectDirectoryResult, String> {
    authorize("host_create_project_directory").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    match eluslot_host::create_new_project_under(root.fs(), &args.parent, &args.name) {
        Ok(created) => Ok(PickProjectDirectoryResult {
            status: "ok".into(),
            path: created,
            message: Some("已建立專案目錄（尚未持久化 — 由 host_set_settings 寫入）".into()),
            selection: None,
            has_scene: false,
        }),
        Err(e) => Ok(PickProjectDirectoryResult {
            status: "error".into(),
            path: String::new(),
            message: Some(e.to_string()),
            selection: None,
            has_scene: false,
        }),
    }
}

/// PD-SET-01／PD-SET-UI-01: persist CLI／MCP via host settings.
#[tauri::command]
pub fn host_project_preferences_load(
    state: State<'_, HostState>,
    expected_project_root: String,
) -> Result<serde_json::Value, String> {
    authorize("host_project_preferences_load").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    DispatchHost::project_policy_load(
        root.fs(),
        &root.host_settings().project_root,
        &expected_project_root,
    )
}
#[tauri::command]
pub fn host_project_preferences_save(
    state: State<'_, HostState>,
    expected_project_root: String,
    expected_digest: Option<String>,
    draft_json: String,
) -> Result<serde_json::Value, String> {
    authorize("host_project_preferences_save").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    write_preferences(
        root.fs(),
        root.host_settings().bound_project_root(),
        &expected_project_root,
        expected_digest.as_deref(),
        draft_json.as_bytes(),
    )
}
#[tauri::command]
pub fn host_project_preferences_presets() -> Result<serde_json::Value, String> {
    authorize("host_project_preferences_presets").map_err(|e| e.to_string())?;
    DispatchHost::project_policy_presets()
}
#[tauri::command]
pub fn host_project_preferences_pick_import(
    state: State<'_, HostState>,
) -> Result<serde_json::Value, String> {
    authorize("host_project_preferences_pick_import").map_err(|e| e.to_string())?;
    let Some(path) = rfd::FileDialog::new()
        .add_filter("專案偏好 JSON", &["json"])
        .pick_file()
    else {
        return Ok(serde_json::json!({"status":"cancelled"}));
    };
    let root = state.inner.lock().map_err(|_| poison_host())?;
    DispatchHost::project_policy_import(root.fs(), &path.to_string_lossy())
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateProjectPreferencesArgs {
    pub parent: String,
    pub name: String,
    pub preset_id: Option<String>,
    pub imported_json: Option<String>,
}
#[tauri::command]
pub fn host_create_project_with_preferences(
    state: State<'_, HostState>,
    args: CreateProjectPreferencesArgs,
) -> Result<serde_json::Value, String> {
    authorize("host_create_project_with_preferences").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    DispatchHost::project_policy_create(
        root.fs(),
        &args.parent,
        &args.name,
        args.preset_id.as_deref(),
        args.imported_json.as_deref(),
    )
}

// ── M01-S3 six-step project wizard command bridge ───────────────────────────
//
// Sessions live in `HostState.wizard`; see `wizard_calls` for what the commands do.
use crate::wizard_calls::{
    self, Caller, WizardApplyStepArgs, WizardBeginArgs, WizardPreparePreferencesArgs,
    WizardTokenArgs,
};
use eluslot_host::project_wizard::{
    WizardBeginView, WizardCommitReceipt, WizardPreferencePlanView, WizardStepView,
};
use eluslot_host::project_wizard_recovery::WizardFailure;

#[tauri::command]
pub fn wizard_begin(
    window: WebviewWindow,
    app: State<'_, AppState>,
    state: State<'_, HostState>,
    args: WizardBeginArgs,
) -> Result<WizardBeginView, WizardFailure> {
    wizard_calls::begin(&Caller::of(&window)?, &app, &state, &args)
}

#[tauri::command]
pub fn wizard_apply_step(
    window: WebviewWindow,
    state: State<'_, HostState>,
    args: WizardApplyStepArgs,
) -> Result<WizardStepView, WizardFailure> {
    wizard_calls::apply_step(&Caller::of(&window)?, &state, args)
}

#[tauri::command]
pub fn wizard_prepare_preferences(
    window: WebviewWindow,
    state: State<'_, HostState>,
    args: WizardPreparePreferencesArgs,
) -> Result<WizardPreferencePlanView, WizardFailure> {
    wizard_calls::prepare_preferences(&Caller::of(&window)?, &state, &args)
}

#[tauri::command]
pub fn wizard_commit(
    window: WebviewWindow,
    state: State<'_, HostState>,
    args: WizardTokenArgs,
) -> Result<WizardCommitReceipt, WizardFailure> {
    wizard_calls::commit(&Caller::of(&window)?, &state, &args)
}

#[tauri::command]
pub fn wizard_cancel(
    window: WebviewWindow,
    state: State<'_, HostState>,
    args: WizardTokenArgs,
) -> Result<(), WizardFailure> {
    wizard_calls::cancel(&Caller::of(&window)?, &state, &args)
}

/// PD-SET-01／PD-SET-UI-01: persist CLI／MCP via host settings.
/// `activate=true` → Live（rejects invalid paths）；`false` → DryRun（`revoke_agent_live`）.
/// Only for the main window; see `allow-host-set-agent-settings`.
#[tauri::command]
pub async fn host_set_agent_settings(
    window: WebviewWindow,
    args: SetAgentSettingsArgs,
) -> Result<SettingsDto, String> {
    authorize("host_set_agent_settings").map_err(|e| e.to_string())?;
    let caller = Caller::of(&window).map_err(|_| ONLY_MAIN_WINDOW.to_string())?;
    off_the_main_thread(move || set_agent_settings(&caller, &window.state::<HostState>(), &args))
        .await
}

const ONLY_MAIN_WINDOW: &str = "只有主視窗可以變更工具設定。設定沒有儲存。";
const LIVE_CHANGED: &str = "Live、工具、路徑或專案剛剛已經改變，請再確認一次";

fn set_agent_settings(
    caller: &Caller,
    host: &HostState,
    args: &SetAgentSettingsArgs,
) -> Result<SettingsDto, String> {
    let begun = {
        let mut root = host.inner.lock().map_err(|_| poison_host())?;
        begin_agent_settings(caller, &mut root, args)?
    };
    let asked = match begun {
        AgentSettingsStep::Stored(shown) => return Ok(*shown),
        AgentSettingsStep::AskFolder(asked) => asked,
    };
    let found = host.folders.ask(&asked.project);
    let mut root = host.inner.lock().map_err(|_| poison_host())?;
    turn_live_on(&mut root, args, &asked, found)
}

enum AgentSettingsStep {
    Stored(Box<SettingsDto>),
    /// PD-SETTINGS-LIVE-SWITCH-01: Live can be turned on, if the project folder can be told from
    /// others. That is asked without the lock.
    AskFolder(LiveCheck),
}

fn begin_agent_settings(
    caller: &Caller,
    root: &mut CompositionRoot,
    args: &SetAgentSettingsArgs,
) -> Result<AgentSettingsStep, String> {
    if !caller.is_product_window() {
        return Err(ONLY_MAIN_WINDOW.into());
    }
    if args.activate == Some(true) && !root.host_settings().agent_active {
        if args.live_turn.is_some_and(|turn| turn != root.live_turn()) {
            return Err(not_saved(LIVE_CHANGED.into()));
        }
        agent_settings_of(root, args)?;
        if let Some(asked) = root.live_check() {
            return Ok(AgentSettingsStep::AskFolder(asked));
        }
    }
    // PD-SETTINGS-LIVE-SWITCH-01: off is off for the next start of a tool, stored or not.
    let ended = args.activate == Some(false) && root.end_live_now();
    let stored = agent_settings_of(root, args).and_then(|next| save_settings(root, next));
    match stored {
        Err(reason) if ended => Err(format!(
            "Live 現在已經關閉，但沒有存進設定檔；重新啟動程式後可能又會開啟。\
             下次成功儲存設定時會一起存入。原因：{reason}"
        )),
        stored => stored.map(|shown| AgentSettingsStep::Stored(Box::new(shown))),
    }
}

/// Only if nothing of what the user said yes to has changed since the folder was asked for.
fn turn_live_on(
    root: &mut CompositionRoot,
    args: &SetAgentSettingsArgs,
    asked: &LiveCheck,
    found: FolderFound,
) -> Result<SettingsDto, String> {
    if root.live_check().as_ref() != Some(asked) {
        return Err(not_saved(LIVE_CHANGED.into()));
    }
    let folder = found.map_err(|why| not_saved(why.into()))?;
    let mut next = agent_settings_of(root, args)?;
    next.live_folder = folder;
    save_settings(root, next)
}

/// The settings that `args` ask for, if they may be stored.
fn agent_settings_of(
    root: &CompositionRoot,
    args: &SetAgentSettingsArgs,
) -> Result<HostSettings, String> {
    root.check_settings_file_known()
        .map_err(|e| not_saved(settings_reason(e)))?;
    let now = root.host_settings();
    let mut next = now.clone();
    if args.activate != Some(true) || args.live_turn.is_none() {
        apply_agent_args(&mut next.agent, args).map_err(not_saved)?;
    }
    // While Live waits for the check of its folder, it is off here and on in the file.
    let on = args.activate.unwrap_or(now.agent_active);
    let live = on || (args.activate.is_none() && root.live_waits());
    check_tool_paths(&now.agent.cli, &next.agent.cli, live).map_err(not_saved)?;
    if live && !is_mcp_endpoint_activatable(&next.agent.mcp.endpoint) {
        return Err(not_saved(
            "MCP 端點不可空白，也不可為 :8788 或 :8787".into(),
        ));
    }
    if on {
        next.try_activate_agent(root.fs())
            .map_err(|e| not_saved(settings_reason(e)))?;
    } else {
        // Draft／切回 DryRun：清 agent_active + live_approved；路徑仍可持久化。
        next.revoke_agent_live();
    }
    Ok(next)
}

/// Checks the paths that change, and for Live the one that will be used. The others stay as they
/// are, also a short name from an earlier version: it must not stop the user from saving a field.
fn check_tool_paths(
    before: &CliAgentSettings,
    after: &CliAgentSettings,
    live: bool,
) -> Result<(), String> {
    for (name, kind, old, new) in [
        ("Claude", CliToolKind::Claude, &before.claude, &after.claude),
        (
            "Cursor Agent",
            CliToolKind::CursorAgent,
            &before.cursor_agent,
            &after.cursor_agent,
        ),
        ("Codex", CliToolKind::Codex, &before.codex, &after.codex),
        (
            "Antigravity",
            CliToolKind::Antigravity,
            &before.antigravity,
            &after.antigravity,
        ),
    ] {
        if new.path != old.path || (live && after.selected == kind) {
            crate::tool_path::check_tool_path(&new.path)
                .map_err(|reason| format!("{name} 執行檔：{reason}"))?;
        }
    }
    Ok(())
}

#[tauri::command]
pub fn host_request_shutdown(
    app: AppHandle,
    state: State<'_, HostState>,
) -> Result<PhaseDto, String> {
    authorize("host_request_shutdown").map_err(|e| e.to_string())?;
    let mut root = state.inner.lock().map_err(|_| poison_host())?;
    root.shutdown().map_err(|e| e.to_string())?;
    let dto = phase_dto(root.phase());
    drop(root);
    app.exit(0);
    Ok(dto)
}

/// PD-WINDOW-RELOAD-CLOSE-01: the main window is closed although its page does not answer.
pub(crate) fn end_program(app: &AppHandle) {
    let state = tauri::Manager::state::<HostState>(app);
    shut_down_if_free(&state.inner);
    app.exit(0);
}

/// A thread that hangs may hold the lock, or have left it behind: the program ends all the same.
fn shut_down_if_free(root: &std::sync::Mutex<CompositionRoot>) -> bool {
    let mut root = match root.try_lock() {
        Ok(root) => root,
        Err(std::sync::TryLockError::Poisoned(left)) => left.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => return false,
    };
    root.shutdown().is_ok()
}

#[cfg(test)]
#[test]
fn a_window_close_ends_the_program_whatever_has_become_of_the_lock() {
    let root = || std::sync::Mutex::new(CompositionRoot::boot_fake().unwrap());
    assert!(shut_down_if_free(&root()));
    let held = root();
    let guard = held.lock().unwrap();
    assert!(!shut_down_if_free(&held), "does not wait");
    drop(guard);
    let left = root();
    let broken = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = left.lock().unwrap();
        panic!("expected by the test");
    }));
    assert!(broken.is_err());
    assert!(left.is_poisoned() && shut_down_if_free(&left));
}

// ── PD-GIT-UI-01 (read-only) ────────────────────────────────────────────────

fn kind_label(kind: GitStatusKind) -> &'static str {
    match kind {
        GitStatusKind::Modified => "modified",
        GitStatusKind::Added => "added",
        GitStatusKind::Deleted => "deleted",
        GitStatusKind::Renamed => "renamed",
        GitStatusKind::Untracked => "untracked",
        GitStatusKind::Other => "other",
    }
}

fn workbench_dto(summary: &GitWorkbenchSummary, writes_enabled: bool) -> GitWorkbenchDto {
    let empty = summary.entry_count == 0 && summary.diff_text.trim().is_empty();
    GitWorkbenchDto {
        repo: summary.repo.clone(),
        branch: summary.branch.clone(),
        entry_count: summary.entry_count,
        entries: summary
            .entries
            .iter()
            .map(|e| GitEntryDto {
                path: e.path.clone(),
                kind: kind_label(e.kind).into(),
            })
            .collect(),
        recent_commits: summary
            .recent_commits
            .iter()
            .map(|c| GitCommitDto {
                hash: c.hash.clone(),
                subject: c.subject.clone(),
                author: c.author.clone(),
                date: c.date.clone(),
            })
            .collect(),
        diff_text: summary.diff_text.clone(),
        ahead: summary.ahead,
        behind: summary.behind,
        upstream: summary.upstream.clone(),
        branches: summary
            .branches
            .iter()
            .map(|b| GitBranchDto {
                name: b.name.clone(),
                is_current: b.is_current,
            })
            .collect(),
        remotes: summary
            .remotes
            .iter()
            .map(|r| GitRemoteDto {
                name: r.name.clone(),
                url: r.url.clone(),
                tested: r.tested,
            })
            .collect(),
        tags: summary
            .tags
            .iter()
            .map(|t| GitTagDto {
                name: t.name.clone(),
                peeled: t.peeled.clone(),
            })
            .collect(),
        stashes: summary
            .stashes
            .iter()
            .map(|st| GitStashDto {
                id: st.id.clone(),
                message: st.message.clone(),
            })
            .collect(),
        conflict: GitConflictDto {
            active: summary.conflict.active,
            kind: summary.conflict.kind.clone(),
            source: summary.conflict.source.clone(),
            target: summary.conflict.target.clone(),
            files: summary
                .conflict
                .files
                .iter()
                .map(|f| GitConflictFileDto {
                    path: f.path.clone(),
                    code: f.code.clone(),
                    kind: f.kind.clone(),
                    ours: f.ours.clone(),
                    theirs: f.theirs.clone(),
                    digest: f.digest.clone(),
                    note: f.note.clone(),
                })
                .collect(),
        },
        settings: GitSettingsDto {
            author: summary.settings.author.clone(),
            email: summary.settings.email.clone(),
            ignore: summary.settings.ignore.clone(),
            ignore_digest: summary.settings.ignore_digest.clone(),
            ignore_note: summary.settings.ignore_note.clone(),
        },
        // Host sets true only with approving GitWritePort; each write still needs approval.
        writes_enabled,
        status: if empty { "empty".into() } else { "ok".into() },
        message: if empty {
            Some("worktree summary empty".into())
        } else {
            None
        },
    }
}

/// PD-WIRE-BOOT-01: unbound／非 git／Port 失敗 → 可讀 NOT RUN 投影（不 Err 崩潰）.
fn workbench_not_run(repo: &str, message: impl Into<String>) -> GitWorkbenchDto {
    GitWorkbenchDto {
        repo: repo.to_string(),
        branch: None,
        entries: Vec::new(),
        entry_count: 0,
        recent_commits: Vec::new(),
        diff_text: String::new(),
        ahead: 0,
        behind: 0,
        upstream: None,
        branches: Vec::new(),
        remotes: Vec::new(),
        tags: Vec::new(),
        stashes: Vec::new(),
        conflict: GitConflictDto::default(),
        settings: GitSettingsDto::default(),
        writes_enabled: false,
        status: "not_run".into(),
        message: Some(message.into()),
    }
}

/// Reject force-push patterns (out of scope for PD-GIT-WRITE-UI-01).
fn reject_force_push(remote: &str, refspec: Option<&str>) -> Result<(), String> {
    let remote_l = remote.to_ascii_lowercase();
    if remote_l.contains("--force")
        || remote_l
            .split_whitespace()
            .any(|t| t == "-f" || t == "--force-with-lease")
    {
        return Err("force push is forbidden (out of scope)".into());
    }
    if let Some(r) = refspec {
        let trimmed = r.trim();
        if trimmed.starts_with('+') {
            return Err("force push is forbidden (out of scope)".into());
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower.contains("--force")
            || lower
                .split_whitespace()
                .any(|t| t == "-f" || t == "--force-with-lease")
        {
            return Err("force push is forbidden (out of scope)".into());
        }
    }
    Ok(())
}

/// Pure write helper — UI／tests call via allowlisted commands; never shells git from UI.
fn perform_git_write_commit(
    write: &dyn GitWritePort,
    repo: &str,
    message: &str,
    approved: bool,
) -> GitWriteResultDto {
    if !approved {
        return GitWriteResultDto {
            ok: false,
            op: "commit".into(),
            message: "approval denied; no mutation".into(),
            local_preserved: true,
        };
    }
    match write.commit(repo, message, GitWriteApproval::granted()) {
        Ok(()) => GitWriteResultDto {
            ok: true,
            op: "commit".into(),
            message: "commit ok".into(),
            local_preserved: true,
        },
        Err(e) => GitWriteResultDto {
            ok: false,
            op: "commit".into(),
            message: e.to_string(),
            local_preserved: true,
        },
    }
}

fn perform_git_write_push(
    write: &dyn GitWritePort,
    repo: &str,
    remote: &str,
    refspec: Option<&str>,
    approved: bool,
) -> Result<GitWriteResultDto, String> {
    reject_force_push(remote, refspec)?;
    if !approved {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "push".into(),
            message: "approval denied; no mutation".into(),
            local_preserved: true,
        });
    }
    match write.push(repo, remote, refspec, GitWriteApproval::granted()) {
        Ok(()) => Ok(GitWriteResultDto {
            ok: true,
            op: "push".into(),
            message: "push ok".into(),
            local_preserved: true,
        }),
        Err(e) => Ok(GitWriteResultDto {
            ok: false,
            op: "push".into(),
            message: e.to_string(),
            // Push failure must not discard local commits (PD-GIT-02 / WRITE-UI).
            local_preserved: true,
        }),
    }
}

/// PD-WIRE-ROOT-01: explicit repo arg, else settings `project_root` (no silent cwd／`/demo/root`).
fn resolve_repo(repo: Option<String>, settings: &HostSettings) -> Result<String, String> {
    let trimmed = repo.unwrap_or_default();
    let trimmed = trimmed.trim();
    if !trimmed.is_empty() {
        if trimmed == "/demo/root" {
            return Err(
                "project_root must not be hardcoded /demo/root — bind a real project root".into(),
            );
        }
        return Ok(trimmed.to_string());
    }
    resolve_bound_project_root(None, settings)
}

/// Worktree summary via [`GitPort`]; `writes_enabled` from host composition.
/// PD-WIRE-BOOT-01: unbound／非 git → `Ok` + `status=not_run`（可讀空態；不崩潰）.
#[tauri::command]
pub fn git_workbench_summary(
    state: State<'_, HostState>,
    repo: Option<String>,
    log_limit: Option<usize>,
) -> Result<GitWorkbenchDto, String> {
    authorize("git_workbench_summary").map_err(|e| e.to_string())?;
    let limit = log_limit.unwrap_or(12);
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let repo = match resolve_repo(repo, root.host_settings()) {
        Ok(r) => r,
        Err(msg) => return Ok(workbench_not_run("", msg)),
    };
    match summarize_worktree(root.git(), &repo, limit) {
        Ok(summary) => Ok(workbench_dto(&summary, root.git_writes_enabled())),
        Err(e) => Ok(workbench_not_run(&repo, e.to_string())),
    }
}

/// Read-only unified diff; optional pathspec for selected file.
#[tauri::command]
pub fn git_workbench_diff(
    state: State<'_, HostState>,
    repo: Option<String>,
    pathspec: Option<String>,
) -> Result<GitDiffDto, String> {
    authorize("git_workbench_diff").map_err(|e| e.to_string())?;
    let path = pathspec
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let repo = resolve_repo(repo, root.host_settings())?;
    let git: &dyn GitPort = root.git();
    let diff_text = git
        .diff(&repo, path.as_deref())
        .map_err(|e| e.to_string())?;
    Ok(GitDiffDto {
        repo,
        pathspec: path,
        diff_text,
    })
}

/// Read-only preview of the already-staged Index; never stages or mutates Git state.
#[tauri::command]
pub fn git_index_commit_preview(
    state: State<'_, AppState>,
    host: State<'_, HostState>,
    repo: Option<String>,
) -> Result<IndexCommitPreviewDto, IndexCommitErrorDto> {
    authorize("git_index_commit_preview").map_err(|e| IndexCommitErrorDto {
        code: "InvalidInput".into(),
        preview_id: None,
        observed: None,
        diagnostic: e.to_string(),
        mutation_started: false,
        requires_new_preview: false,
    })?;
    let project_root = {
        let root = host.inner.lock().map_err(|_| IndexCommitErrorDto {
            code: "Busy".into(),
            preview_id: None,
            observed: None,
            diagnostic: poison_host(),
            mutation_started: false,
            requires_new_preview: false,
        })?;
        resolve_repo(repo, root.host_settings()).map_err(|message| IndexCommitErrorDto {
            code: "InvalidInput".into(),
            preview_id: None,
            observed: None,
            diagnostic: message,
            mutation_started: false,
            requires_new_preview: false,
        })?
    };
    let coordinator = state
        .host
        .lock()
        .map_err(|_| IndexCommitErrorDto {
            code: "Busy".into(),
            preview_id: None,
            observed: None,
            diagnostic: poison_dispatch(),
            mutation_started: false,
            requires_new_preview: false,
        })?
        .git_index_commit_coordinator();
    coordinator.prepare(&project_root)
}

/// Explicitly confirm one preview generation; host consumes it once and commits only its Index.
#[tauri::command]
pub fn git_index_commit_confirm(
    state: State<'_, AppState>,
    request: IndexCommitRequestDto,
) -> Result<IndexCommitOutcomeDto, IndexCommitErrorDto> {
    authorize("git_index_commit_confirm").map_err(|e| IndexCommitErrorDto {
        code: "InvalidInput".into(),
        preview_id: Some(request.preview_id.clone()),
        observed: None,
        diagnostic: e.to_string(),
        mutation_started: false,
        requires_new_preview: false,
    })?;
    let coordinator = state
        .host
        .lock()
        .map_err(|_| IndexCommitErrorDto {
            code: "Busy".into(),
            preview_id: Some(request.preview_id.clone()),
            observed: None,
            diagnostic: poison_dispatch(),
            mutation_started: false,
            requires_new_preview: false,
        })?
        .git_index_commit_coordinator();
    coordinator.commit(request)
}

/// Approval-gated commit via [`GitWritePort`] (PD-GIT-WRITE-UI-01). No UI→git CLI.
#[tauri::command]
pub fn git_write_commit(
    state: State<'_, HostState>,
    args: GitWriteCommitArgs,
) -> Result<GitWriteResultDto, String> {
    authorize("git_write_commit").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let repo = resolve_repo(args.repo, root.host_settings())?;
    if !root.git_writes_enabled() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "commit".into(),
            message: "git writes disabled (gated adapter)".into(),
            local_preserved: true,
        });
    }
    Ok(perform_git_write_commit(
        root.git_write(),
        &repo,
        &args.message,
        args.approved,
    ))
}

/// Approval-gated push via [`GitWritePort`] (no force). Failures keep local commits.
#[tauri::command]
pub fn git_write_push(
    state: State<'_, HostState>,
    args: GitWritePushArgs,
) -> Result<GitWriteResultDto, String> {
    authorize("git_write_push").map_err(|e| e.to_string())?;
    let remote = args.remote.trim();
    if remote.is_empty() {
        return Err("empty remote name".into());
    }
    let refspec = args
        .refspec
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let repo = resolve_repo(args.repo, root.host_settings())?;
    if !root.git_writes_enabled() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "push".into(),
            message: "git writes disabled (gated adapter)".into(),
            local_preserved: true,
        });
    }
    perform_git_write_push(
        root.git_write(),
        &repo,
        remote,
        refspec.as_deref(),
        args.approved,
    )
}

fn git_switch_result_dto(r: GitSwitchResult) -> GitWriteResultDto {
    GitWriteResultDto {
        ok: r.ok,
        op: r.op,
        message: r.message,
        local_preserved: r.local_preserved,
    }
}

/// Approval-gated switch to an existing local branch (PD-GIT-SWITCH-03 / GIT-002-03).
/// No force／create／detach. Occupying workspace Run/lease refuses before GitWritePort.
#[tauri::command]
pub fn git_switch_branch(
    app: State<'_, AppState>,
    state: State<'_, HostState>,
    args: GitWriteSwitchArgs,
) -> Result<GitWriteResultDto, String> {
    authorize("git_switch_branch").map_err(|e| e.to_string())?;
    let occupying = {
        let dispatch = app.host.lock().map_err(|_| poison_dispatch())?;
        dispatch.occupying_run_for_git_switch()
    };
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let repo = resolve_repo(args.repo, root.host_settings())?;
    if !root.git_writes_enabled() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "switch".into(),
            message: "git writes disabled (gated adapter)".into(),
            local_preserved: true,
        });
    }
    Ok(git_switch_result_dto(perform_git_switch(
        root.git_write(),
        &repo,
        &args.branch,
        args.approved,
        occupying.as_deref(),
    )))
}

/// Tokens that would widen identity writes beyond local `user.name` / `user.email`.
fn identity_scope_forbidden(value: &str) -> bool {
    value.split_whitespace().any(|token| {
        let t = token.to_ascii_lowercase();
        matches!(
            t.as_str(),
            "--global" | "--system" | "--file" | "--worktree" | "--force" | "-f" | "--add"
        ) || t.starts_with("--file=")
            || t.starts_with("credential.")
    })
}

fn reject_identity_scope(author: &str, email: &str) -> Result<(), String> {
    if identity_scope_forbidden(author) || identity_scope_forbidden(email) {
        return Err("force/global/credential writes are out of scope".into());
    }
    Ok(())
}

/// Soft-gated identity: empty / unapproved never mutates; approved writes via port.
fn perform_git_write_identity(
    write: &dyn GitWritePort,
    repo: &str,
    author: &str,
    email: &str,
    approved: bool,
) -> Result<GitWriteResultDto, String> {
    reject_identity_scope(author, email)?;
    if author.trim().is_empty() || email.trim().is_empty() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "identity".into(),
            message: "empty user.name or user.email".into(),
            local_preserved: true,
        });
    }
    if !approved {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "identity".into(),
            message: "approval denied; no mutation".into(),
            local_preserved: true,
        });
    }
    match write.set_identity(repo, author, email, GitWriteApproval::granted()) {
        Ok(()) => Ok(GitWriteResultDto {
            ok: true,
            op: "identity".into(),
            message: "identity ok".into(),
            local_preserved: true,
        }),
        Err(e) => Ok(GitWriteResultDto {
            ok: false,
            op: "identity".into(),
            message: e.to_string(),
            local_preserved: true,
        }),
    }
}

/// "；原檔備份：…" when a file was replaced.
fn backup_note(backup: Option<String>) -> String {
    backup.map_or_else(String::new, |path| format!("；原檔備份：{path}"))
}

/// Soft-gated ignore: unapproved never mutates; approved runs `save`, which gives the path
/// of the backup.
fn perform_git_write_ignore(
    save: impl FnOnce() -> Result<Option<String>, String>,
    approved: bool,
) -> Result<GitWriteResultDto, String> {
    if !approved {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "ignore".into(),
            message: "approval denied; no mutation".into(),
            local_preserved: true,
        });
    }
    match save() {
        Ok(backup) => Ok(GitWriteResultDto {
            ok: true,
            op: "ignore".into(),
            message: format!(".gitignore 已儲存{}", backup_note(backup)),
            local_preserved: true,
        }),
        Err(message) => Ok(GitWriteResultDto {
            ok: false,
            op: "ignore".into(),
            message,
            local_preserved: true,
        }),
    }
}

/// Approval-gated local `user.name` / `user.email`. Never `--global` / credentials.
#[tauri::command]
pub fn git_write_identity(
    state: State<'_, HostState>,
    args: GitWriteIdentityArgs,
) -> Result<GitWriteResultDto, String> {
    authorize("git_write_identity").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let repo = resolve_repo(args.repo, root.host_settings())?;
    if !root.git_writes_enabled() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "identity".into(),
            message: "git writes disabled (gated adapter)".into(),
            local_preserved: true,
        });
    }
    perform_git_write_identity(
        root.git_write(),
        &repo,
        &args.author,
        &args.email,
        args.approved,
    )
}

/// Approval-gated root `.gitignore`. Never stop tracking existing files.
#[tauri::command]
pub fn git_write_ignore(
    state: State<'_, HostState>,
    args: GitWriteIgnoreArgs,
) -> Result<GitWriteResultDto, String> {
    authorize("git_write_ignore").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let repo = resolve_repo(args.repo, root.host_settings())?;
    if !root.git_writes_enabled() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "ignore".into(),
            message: "git writes disabled (gated adapter)".into(),
            local_preserved: true,
        });
    }
    let save =
        || git_files(&root, &repo).save_ignore(args.expected_digest.as_deref(), &args.ignore);
    perform_git_write_ignore(save, args.approved)
}

/// `stash@{N}` only — never flags (`-q`, `--index`) or other stash verbs.
fn is_stash_selector(value: &str) -> bool {
    let Some(rest) = value.strip_prefix("stash@{") else {
        return false;
    };
    let Some(digits) = rest.strip_suffix('}') else {
        return false;
    };
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

fn reject_stash_scope(stash: &str) -> Result<(), String> {
    let t = stash.trim();
    if t.is_empty() {
        return Ok(());
    }
    if !is_stash_selector(t) {
        return Err("stash drop/clear/push/quiet and non stash@{n} refs are out of scope".into());
    }
    Ok(())
}

/// Soft-gated stash apply/pop: empty / unapproved never mutates; approved via port.
fn perform_git_write_stash(
    write: &dyn GitWritePort,
    repo: &str,
    stash: &str,
    approved: bool,
    pop: bool,
) -> Result<GitWriteResultDto, String> {
    reject_stash_scope(stash)?;
    let op = if pop { "stash-pop" } else { "stash-apply" };
    if stash.trim().is_empty() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: op.into(),
            message: "empty stash ref".into(),
            local_preserved: true,
        });
    }
    if !approved {
        return Ok(GitWriteResultDto {
            ok: false,
            op: op.into(),
            message: "approval denied; no mutation".into(),
            local_preserved: true,
        });
    }
    let selector = stash.trim();
    let result = if pop {
        write.stash_pop(repo, selector, GitWriteApproval::granted())
    } else {
        write.stash_apply(repo, selector, GitWriteApproval::granted())
    };
    match result {
        Ok(()) => Ok(GitWriteResultDto {
            ok: true,
            op: op.into(),
            message: format!("{op} ok"),
            local_preserved: true,
        }),
        Err(e) => Ok(GitWriteResultDto {
            ok: false,
            op: op.into(),
            message: e.to_string(),
            local_preserved: true,
        }),
    }
}

/// Approval-gated `git stash apply -- stash@{n}`. Never quiet; never drop.
#[tauri::command]
pub fn git_write_stash_apply(
    state: State<'_, HostState>,
    args: GitWriteStashArgs,
) -> Result<GitWriteResultDto, String> {
    authorize("git_write_stash_apply").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let repo = resolve_repo(args.repo, root.host_settings())?;
    if !root.git_writes_enabled() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "stash-apply".into(),
            message: "git writes disabled (gated adapter)".into(),
            local_preserved: true,
        });
    }
    perform_git_write_stash(root.git_write(), &repo, &args.stash, args.approved, false)
}

/// Approval-gated `git stash pop -- stash@{n}`. Conflict keeps the stash.
#[tauri::command]
pub fn git_write_stash_pop(
    state: State<'_, HostState>,
    args: GitWriteStashArgs,
) -> Result<GitWriteResultDto, String> {
    authorize("git_write_stash_pop").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let repo = resolve_repo(args.repo, root.host_settings())?;
    if !root.git_writes_enabled() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "stash-pop".into(),
            message: "git writes disabled (gated adapter)".into(),
            local_preserved: true,
        });
    }
    perform_git_write_stash(root.git_write(), &repo, &args.stash, args.approved, true)
}

/// Soft-gated stash drop: empty / unapproved never mutates; approved via port.
fn perform_git_write_stash_drop(
    write: &dyn GitWritePort,
    repo: &str,
    stash: &str,
    approved: bool,
) -> Result<GitWriteResultDto, String> {
    reject_stash_scope(stash)?;
    if stash.trim().is_empty() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "stash-drop".into(),
            message: "empty stash ref".into(),
            local_preserved: true,
        });
    }
    if !approved {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "stash-drop".into(),
            message: "approval denied; no mutation".into(),
            local_preserved: true,
        });
    }
    match write.stash_drop(repo, stash.trim(), GitWriteApproval::granted()) {
        Ok(()) => Ok(GitWriteResultDto {
            ok: true,
            op: "stash-drop".into(),
            message: "stash-drop ok".into(),
            local_preserved: true,
        }),
        Err(e) => Ok(GitWriteResultDto {
            ok: false,
            op: "stash-drop".into(),
            message: e.to_string(),
            local_preserved: true,
        }),
    }
}

/// Soft-gated stash create: empty / unapproved never mutates; approved via port.
fn perform_git_write_stash_push(
    write: &dyn GitWritePort,
    repo: &str,
    message: &str,
    approved: bool,
) -> Result<GitWriteResultDto, String> {
    if message.trim().is_empty() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "stash-create".into(),
            message: "empty stash message".into(),
            local_preserved: true,
        });
    }
    if !approved {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "stash-create".into(),
            message: "approval denied; no mutation".into(),
            local_preserved: true,
        });
    }
    match write.stash_push(repo, message.trim(), GitWriteApproval::granted()) {
        Ok(()) => Ok(GitWriteResultDto {
            ok: true,
            op: "stash-create".into(),
            message: "stash-create ok".into(),
            local_preserved: true,
        }),
        Err(e) => Ok(GitWriteResultDto {
            ok: false,
            op: "stash-create".into(),
            message: e.to_string(),
            local_preserved: true,
        }),
    }
}

/// Approval-gated `git stash drop -- stash@{n}`. Missing stash fails honestly.
#[tauri::command]
pub fn git_write_stash_drop(
    state: State<'_, HostState>,
    args: GitWriteStashArgs,
) -> Result<GitWriteResultDto, String> {
    authorize("git_write_stash_drop").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let repo = resolve_repo(args.repo, root.host_settings())?;
    if !root.git_writes_enabled() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "stash-drop".into(),
            message: "git writes disabled (gated adapter)".into(),
            local_preserved: true,
        });
    }
    perform_git_write_stash_drop(root.git_write(), &repo, &args.stash, args.approved)
}

/// Approval-gated `git stash push -m`. Tracked-only; never `-u` / `--all`.
#[tauri::command]
pub fn git_write_stash_push(
    state: State<'_, HostState>,
    args: GitWriteStashPushArgs,
) -> Result<GitWriteResultDto, String> {
    authorize("git_write_stash_push").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let repo = resolve_repo(args.repo, root.host_settings())?;
    if !root.git_writes_enabled() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "stash-create".into(),
            message: "git writes disabled (gated adapter)".into(),
            local_preserved: true,
        });
    }
    perform_git_write_stash_push(root.git_write(), &repo, &args.message, args.approved)
}

/// Names that would become flags or destructive tag verbs.
fn tag_out_of_scope(value: &str) -> bool {
    let t = value.trim();
    let lower = t.to_ascii_lowercase();
    t.starts_with('-')
        || t.starts_with('+')
        || t.contains(' ')
        || t.contains('\\')
        || t.contains(':')
        || lower.contains("refs/heads/")
        || matches!(
            lower.as_str(),
            "--delete"
                | "-d"
                | "-f"
                | "--force"
                | "--force-with-lease"
                | "push"
                | "--points-at"
                | "--tags"
                | "--all"
                | "--mirror"
                | "head"
        )
        || lower.contains("..")
}

fn reject_tag_scope(name: &str) -> Result<(), String> {
    let t = name.trim();
    if t.is_empty() {
        return Ok(());
    }
    if tag_out_of_scope(t) {
        return Err("force/delete/push tag writes are out of scope".into());
    }
    Ok(())
}

/// Soft-gated tag create: empty / unapproved never mutates; approved via port.
fn perform_git_write_tag(
    write: &dyn GitWritePort,
    repo: &str,
    name: &str,
    message: &str,
    approved: bool,
) -> Result<GitWriteResultDto, String> {
    reject_tag_scope(name)?;
    if name.trim().is_empty() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "tag-create".into(),
            message: "empty tag name".into(),
            local_preserved: true,
        });
    }
    if !approved {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "tag-create".into(),
            message: "approval denied; no mutation".into(),
            local_preserved: true,
        });
    }
    match write.create_tag(
        repo,
        name.trim(),
        message.trim(),
        GitWriteApproval::granted(),
    ) {
        Ok(()) => Ok(GitWriteResultDto {
            ok: true,
            op: "tag-create".into(),
            message: "tag-create ok".into(),
            local_preserved: true,
        }),
        Err(e) => Ok(GitWriteResultDto {
            ok: false,
            op: "tag-create".into(),
            message: e.to_string(),
            local_preserved: true,
        }),
    }
}

/// Approval-gated local `git tag -- name` / `git tag -a -m`. Never `-f` / `--delete` / push.
#[tauri::command]
pub fn git_write_tag(
    state: State<'_, HostState>,
    args: GitWriteTagArgs,
) -> Result<GitWriteResultDto, String> {
    authorize("git_write_tag").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let repo = resolve_repo(args.repo, root.host_settings())?;
    if !root.git_writes_enabled() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "tag-create".into(),
            message: "git writes disabled (gated adapter)".into(),
            local_preserved: true,
        });
    }
    perform_git_write_tag(
        root.git_write(),
        &repo,
        &args.name,
        &args.message,
        args.approved,
    )
}

/// Soft-gated local tag delete: empty / unapproved never mutates; approved via port.
fn perform_git_write_tag_delete(
    write: &dyn GitWritePort,
    repo: &str,
    name: &str,
    approved: bool,
) -> Result<GitWriteResultDto, String> {
    reject_tag_scope(name)?;
    if name.trim().is_empty() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "tag-delete".into(),
            message: "empty tag name".into(),
            local_preserved: true,
        });
    }
    if !approved {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "tag-delete".into(),
            message: "approval denied; no mutation".into(),
            local_preserved: true,
        });
    }
    match write.delete_tag(repo, name.trim(), GitWriteApproval::granted()) {
        Ok(()) => Ok(GitWriteResultDto {
            ok: true,
            op: "tag-delete".into(),
            message: "tag-delete ok".into(),
            local_preserved: true,
        }),
        Err(e) => Ok(GitWriteResultDto {
            ok: false,
            op: "tag-delete".into(),
            message: e.to_string(),
            local_preserved: true,
        }),
    }
}

/// Approval-gated local `git tag -d -- name`. Never `-f` / push / remote delete.
#[tauri::command]
pub fn git_write_tag_delete(
    state: State<'_, HostState>,
    args: GitWriteTagDeleteArgs,
) -> Result<GitWriteResultDto, String> {
    authorize("git_write_tag_delete").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let repo = resolve_repo(args.repo, root.host_settings())?;
    if !root.git_writes_enabled() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "tag-delete".into(),
            message: "git writes disabled (gated adapter)".into(),
            local_preserved: true,
        });
    }
    perform_git_write_tag_delete(root.git_write(), &repo, &args.name, args.approved)
}

fn git_tag_push_result_dto(r: GitTagPushResult) -> GitWriteResultDto {
    GitWriteResultDto {
        ok: r.ok,
        op: r.op,
        message: r.message,
        local_preserved: r.local_preserved,
    }
}

fn perform_git_write_tag_push(
    write: &dyn GitWritePort,
    repo: &str,
    remote: &str,
    name: &str,
    approved: bool,
) -> Result<GitWriteResultDto, String> {
    reject_tag_scope(name)?;
    reject_remote_scope(
        if remote.trim().is_empty() {
            "origin"
        } else {
            remote
        },
        None,
    )?;
    Ok(git_tag_push_result_dto(perform_git_push_tag(
        write, repo, remote, name, approved,
    )))
}

/// Approval-gated `git push -- remote refs/tags/name`. Never force / bulk / branch.
#[tauri::command]
pub fn git_write_tag_push(
    state: State<'_, HostState>,
    args: GitWriteTagPushArgs,
) -> Result<GitWriteResultDto, String> {
    authorize("git_write_tag_push").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let repo = resolve_repo(args.repo, root.host_settings())?;
    if !root.git_writes_enabled() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "tag-push".into(),
            message: "git writes disabled (gated adapter)".into(),
            local_preserved: true,
        });
    }
    perform_git_write_tag_push(
        root.git_write(),
        &repo,
        &args.remote,
        &args.name,
        args.approved,
    )
}

/// Names that would become flags, delete, upstream, or switch.
fn branch_out_of_scope(value: &str) -> bool {
    let t = value.trim();
    let lower = t.to_ascii_lowercase();
    t.starts_with('-')
        || matches!(
            lower.as_str(),
            "-c" | "-C"
                | "--force"
                | "-f"
                | "-d"
                | "-D"
                | "-m"
                | "-M"
                | "--move"
                | "--delete"
                | "--set-upstream"
                | "--set-upstream-to"
                | "--unset-upstream"
                | "-u"
                | "--track"
                | "-t"
                | "checkout"
                | "switch"
        )
        || lower.contains("..")
        || lower == ".git"
        || lower.contains("/.git/")
        || lower.starts_with(".git/")
        || lower.ends_with("/.git")
        || lower.contains("@{")
        || lower == "head"
        || t.contains("//")
        || t.contains('\\')
}

fn reject_branch_scope(name: &str) -> Result<(), String> {
    let t = name.trim();
    if t.is_empty() {
        return Ok(());
    }
    if branch_out_of_scope(t) {
        return Err("force/delete/upstream/switch branch writes are out of scope".into());
    }
    Ok(())
}

/// Soft-gated local branch create: empty / unapproved never mutates; approved via port.
fn perform_git_write_branch_create(
    write: &dyn GitWritePort,
    repo: &str,
    name: &str,
    approved: bool,
) -> Result<GitWriteResultDto, String> {
    reject_branch_scope(name)?;
    if name.trim().is_empty() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "branch-create".into(),
            message: "empty branch name".into(),
            local_preserved: true,
        });
    }
    if !approved {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "branch-create".into(),
            message: "approval denied; no mutation".into(),
            local_preserved: true,
        });
    }
    match write.create_branch(repo, name.trim(), GitWriteApproval::granted()) {
        Ok(()) => Ok(GitWriteResultDto {
            ok: true,
            op: "branch-create".into(),
            message: "branch-create ok".into(),
            local_preserved: true,
        }),
        Err(e) => Ok(GitWriteResultDto {
            ok: false,
            op: "branch-create".into(),
            message: e.to_string(),
            local_preserved: true,
        }),
    }
}

/// Approval-gated local `git branch -- name`. Never `-C` / `-D` / `--set-upstream` / switch.
#[tauri::command]
pub fn git_write_branch_create(
    state: State<'_, HostState>,
    args: GitWriteBranchCreateArgs,
) -> Result<GitWriteResultDto, String> {
    authorize("git_write_branch_create").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let repo = resolve_repo(args.repo, root.host_settings())?;
    if !root.git_writes_enabled() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "branch-create".into(),
            message: "git writes disabled (gated adapter)".into(),
            local_preserved: true,
        });
    }
    perform_git_write_branch_create(root.git_write(), &repo, &args.name, args.approved)
}

/// Soft-gated local branch delete: empty / unapproved never mutates; approved via port.
fn perform_git_write_branch_delete(
    write: &dyn GitWritePort,
    repo: &str,
    name: &str,
    approved: bool,
) -> Result<GitWriteResultDto, String> {
    reject_branch_scope(name)?;
    if name.trim().is_empty() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "branch-delete".into(),
            message: "empty branch name".into(),
            local_preserved: true,
        });
    }
    if !approved {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "branch-delete".into(),
            message: "approval denied; no mutation".into(),
            local_preserved: true,
        });
    }
    match write.delete_branch(repo, name.trim(), GitWriteApproval::granted()) {
        Ok(()) => Ok(GitWriteResultDto {
            ok: true,
            op: "branch-delete".into(),
            message: "branch-delete ok".into(),
            local_preserved: true,
        }),
        Err(e) => Ok(GitWriteResultDto {
            ok: false,
            op: "branch-delete".into(),
            message: e.to_string(),
            local_preserved: true,
        }),
    }
}

/// Approval-gated local `git branch -d -- name`. Never `-D` / `--force` / `-r` / switch.
#[tauri::command]
pub fn git_write_branch_delete(
    state: State<'_, HostState>,
    args: GitWriteBranchDeleteArgs,
) -> Result<GitWriteResultDto, String> {
    authorize("git_write_branch_delete").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let repo = resolve_repo(args.repo, root.host_settings())?;
    if !root.git_writes_enabled() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "branch-delete".into(),
            message: "git writes disabled (gated adapter)".into(),
            local_preserved: true,
        });
    }
    perform_git_write_branch_delete(root.git_write(), &repo, &args.name, args.approved)
}

fn git_rename_result_dto(r: GitRenameResult) -> GitWriteResultDto {
    GitWriteResultDto {
        ok: r.ok,
        op: r.op,
        message: r.message,
        local_preserved: r.local_preserved,
    }
}

/// Soft-gated local branch rename: empty / unapproved / lease-on-current never mutates.
fn perform_git_write_branch_rename(
    write: &dyn GitWritePort,
    repo: &str,
    old: &str,
    new: &str,
    approved: bool,
    occupying_run: Option<&str>,
    current_head: Option<&str>,
) -> Result<GitWriteResultDto, String> {
    reject_branch_scope(old)?;
    reject_branch_scope(new)?;
    Ok(git_rename_result_dto(perform_git_rename_branch(
        write,
        repo,
        old,
        new,
        approved,
        occupying_run,
        current_head,
    )))
}

/// Approval-gated local `git branch -m -- old new`. Never `-M` / `--force` / remote rename.
#[tauri::command]
pub fn git_write_branch_rename(
    app: State<'_, AppState>,
    state: State<'_, HostState>,
    args: GitWriteBranchRenameArgs,
) -> Result<GitWriteResultDto, String> {
    authorize("git_write_branch_rename").map_err(|e| e.to_string())?;
    let occupying = {
        let dispatch = app.host.lock().map_err(|_| poison_dispatch())?;
        dispatch.occupying_run_for_git_switch()
    };
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let repo = resolve_repo(args.repo, root.host_settings())?;
    if !root.git_writes_enabled() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "branch-rename".into(),
            message: "git writes disabled (gated adapter)".into(),
            local_preserved: true,
        });
    }
    let current_head = root.git().status(&repo).ok().and_then(|s| s.branch);
    perform_git_write_branch_rename(
        root.git_write(),
        &repo,
        &args.old,
        &args.new_name,
        args.approved,
        occupying.as_deref(),
        current_head.as_deref(),
    )
}

/// Names / URLs that would become flags or widen remote mutations.
fn remote_out_of_scope(value: &str) -> bool {
    let t = value.trim();
    let lower = t.to_ascii_lowercase();
    t.starts_with('-')
        || t.contains('\0')
        || t.contains('\n')
        || t.contains(' ')
        || t.contains('\\')
        || t.contains(':')
        || matches!(
            lower.as_str(),
            "-f" | "--force"
                | "--fetch"
                | "-t"
                | "--tags"
                | "--no-tags"
                | "--mirror"
                | "set-url"
                | "prune"
                | "push"
                | "rm"
                | "remove"
                | "rename"
                | "update"
        )
}

fn remote_url_out_of_scope(value: &str) -> bool {
    let t = value.trim();
    t.starts_with('-')
        || t.contains('\0')
        || t.contains('\n')
        || t.contains('\r')
        || t.contains('\t')
        || t.contains(' ')
        || t.chars().any(|c| {
            matches!(
                c,
                ';' | '|' | '&' | '$' | '`' | '<' | '>' | '(' | ')' | '\'' | '"' | '\\' | '*' | '?'
            )
        })
}

fn reject_remote_scope(name: &str, url: Option<&str>) -> Result<(), String> {
    let n = name.trim();
    if !n.is_empty() && remote_out_of_scope(n) {
        return Err("fetch/force/set-url/push remote writes are out of scope".into());
    }
    if let Some(u) = url {
        let t = u.trim();
        if !t.is_empty() && remote_url_out_of_scope(t) {
            return Err("fetch/force/set-url/push remote writes are out of scope".into());
        }
    }
    Ok(())
}

fn perform_git_write_remote_add(
    write: &dyn GitWritePort,
    repo: &str,
    name: &str,
    url: &str,
    approved: bool,
) -> Result<GitWriteResultDto, String> {
    reject_remote_scope(name, Some(url))?;
    if name.trim().is_empty() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "remote-add".into(),
            message: "empty remote name".into(),
            local_preserved: true,
        });
    }
    if url.trim().is_empty() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "remote-add".into(),
            message: "empty remote url".into(),
            local_preserved: true,
        });
    }
    if !approved {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "remote-add".into(),
            message: "approval denied; no mutation".into(),
            local_preserved: true,
        });
    }
    match write.add_remote(repo, name.trim(), url.trim(), GitWriteApproval::granted()) {
        Ok(()) => Ok(GitWriteResultDto {
            ok: true,
            op: "remote-add".into(),
            message: "remote-add ok".into(),
            local_preserved: true,
        }),
        Err(e) => Ok(GitWriteResultDto {
            ok: false,
            op: "remote-add".into(),
            message: e.to_string(),
            local_preserved: true,
        }),
    }
}

fn perform_git_write_remote_remove(
    write: &dyn GitWritePort,
    repo: &str,
    name: &str,
    approved: bool,
) -> Result<GitWriteResultDto, String> {
    reject_remote_scope(name, None)?;
    if name.trim().is_empty() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "remote-remove".into(),
            message: "empty remote name".into(),
            local_preserved: true,
        });
    }
    if !approved {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "remote-remove".into(),
            message: "approval denied; no mutation".into(),
            local_preserved: true,
        });
    }
    match write.remove_remote(repo, name.trim(), GitWriteApproval::granted()) {
        Ok(()) => Ok(GitWriteResultDto {
            ok: true,
            op: "remote-remove".into(),
            message: "remote-remove ok".into(),
            local_preserved: true,
        }),
        Err(e) => Ok(GitWriteResultDto {
            ok: false,
            op: "remote-remove".into(),
            message: e.to_string(),
            local_preserved: true,
        }),
    }
}

/// Approval-gated local `git remote add -- name url`. Never `-f` / fetch / set-url / push.
#[tauri::command]
pub fn git_write_remote_add(
    state: State<'_, HostState>,
    args: GitWriteRemoteAddArgs,
) -> Result<GitWriteResultDto, String> {
    authorize("git_write_remote_add").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let repo = resolve_repo(args.repo, root.host_settings())?;
    if !root.git_writes_enabled() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "remote-add".into(),
            message: "git writes disabled (gated adapter)".into(),
            local_preserved: true,
        });
    }
    perform_git_write_remote_add(
        root.git_write(),
        &repo,
        &args.name,
        &args.url,
        args.approved,
    )
}

/// Approval-gated local `git remote remove -- name`. Never prune / fetch.
#[tauri::command]
pub fn git_write_remote_remove(
    state: State<'_, HostState>,
    args: GitWriteRemoteRemoveArgs,
) -> Result<GitWriteResultDto, String> {
    authorize("git_write_remote_remove").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let repo = resolve_repo(args.repo, root.host_settings())?;
    if !root.git_writes_enabled() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "remote-remove".into(),
            message: "git writes disabled (gated adapter)".into(),
            local_preserved: true,
        });
    }
    perform_git_write_remote_remove(root.git_write(), &repo, &args.name, args.approved)
}

fn perform_git_write_remote_set_url(
    write: &dyn GitWritePort,
    repo: &str,
    name: &str,
    url: &str,
    approved: bool,
) -> Result<GitWriteResultDto, String> {
    reject_remote_scope(name, Some(url))?;
    if name.trim().is_empty() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "remote-set-url".into(),
            message: "empty remote name".into(),
            local_preserved: true,
        });
    }
    if url.trim().is_empty() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "remote-set-url".into(),
            message: "empty remote url".into(),
            local_preserved: true,
        });
    }
    if !approved {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "remote-set-url".into(),
            message: "approval denied; no mutation".into(),
            local_preserved: true,
        });
    }
    match write.set_remote_url(repo, name.trim(), url.trim(), GitWriteApproval::granted()) {
        Ok(()) => Ok(GitWriteResultDto {
            ok: true,
            op: "remote-set-url".into(),
            message: "remote-set-url ok".into(),
            local_preserved: true,
        }),
        Err(e) => Ok(GitWriteResultDto {
            ok: false,
            op: "remote-set-url".into(),
            message: e.to_string(),
            local_preserved: true,
        }),
    }
}

/// Approval-gated local `git remote set-url -- name url`. Never fetch / push / `--add` / `--delete`.
#[tauri::command]
pub fn git_write_remote_set_url(
    state: State<'_, HostState>,
    args: GitWriteRemoteSetUrlArgs,
) -> Result<GitWriteResultDto, String> {
    authorize("git_write_remote_set_url").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let repo = resolve_repo(args.repo, root.host_settings())?;
    if !root.git_writes_enabled() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "remote-set-url".into(),
            message: "git writes disabled (gated adapter)".into(),
            local_preserved: true,
        });
    }
    perform_git_write_remote_set_url(
        root.git_write(),
        &repo,
        &args.name,
        &args.url,
        args.approved,
    )
}

fn git_remote_rename_result_dto(r: GitRemoteRenameResult) -> GitWriteResultDto {
    GitWriteResultDto {
        ok: r.ok,
        op: r.op,
        message: r.message,
        local_preserved: r.local_preserved,
    }
}

fn perform_git_write_remote_rename(
    write: &dyn GitWritePort,
    repo: &str,
    old: &str,
    new: &str,
    approved: bool,
) -> Result<GitWriteResultDto, String> {
    reject_remote_scope(old, None)?;
    reject_remote_scope(new, None)?;
    Ok(git_remote_rename_result_dto(perform_git_rename_remote(
        write, repo, old, new, approved,
    )))
}

/// Approval-gated local `git remote rename -- old new`. Never fetch / set-url / push.
#[tauri::command]
pub fn git_write_remote_rename(
    state: State<'_, HostState>,
    args: GitWriteRemoteRenameArgs,
) -> Result<GitWriteResultDto, String> {
    authorize("git_write_remote_rename").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let repo = resolve_repo(args.repo, root.host_settings())?;
    if !root.git_writes_enabled() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "remote-rename".into(),
            message: "git writes disabled (gated adapter)".into(),
            local_preserved: true,
        });
    }
    perform_git_write_remote_rename(
        root.git_write(),
        &repo,
        &args.old,
        &args.new_name,
        args.approved,
    )
}

fn git_set_upstream_result_dto(r: GitSetUpstreamResult) -> GitWriteResultDto {
    GitWriteResultDto {
        ok: r.ok,
        op: r.op,
        message: r.message,
        local_preserved: r.local_preserved,
    }
}

fn perform_git_write_set_upstream(
    write: &dyn GitWritePort,
    repo: &str,
    remote: &str,
    branch: &str,
    local: &str,
    approved: bool,
) -> Result<GitWriteResultDto, String> {
    reject_remote_scope(remote, None)?;
    reject_branch_scope(branch)?;
    reject_branch_scope(local)?;
    Ok(git_set_upstream_result_dto(perform_git_set_upstream(
        write, repo, remote, branch, local, approved,
    )))
}

/// Approval-gated `git branch --set-upstream-to=remote/branch -- local`.
/// Empty local → current. Never `--unset-upstream`. Never create remotes/refs/branches.
#[tauri::command]
pub fn git_write_set_upstream(
    state: State<'_, HostState>,
    args: GitWriteSetUpstreamArgs,
) -> Result<GitWriteResultDto, String> {
    authorize("git_write_set_upstream").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let repo = resolve_repo(args.repo, root.host_settings())?;
    if !root.git_writes_enabled() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "set-upstream".into(),
            message: "git writes disabled (gated adapter)".into(),
            local_preserved: true,
        });
    }
    perform_git_write_set_upstream(
        root.git_write(),
        &repo,
        &args.remote,
        &args.branch,
        &args.local,
        args.approved,
    )
}

fn git_unset_upstream_result_dto(r: GitUnsetUpstreamResult) -> GitWriteResultDto {
    GitWriteResultDto {
        ok: r.ok,
        op: r.op,
        message: r.message,
        local_preserved: r.local_preserved,
    }
}

fn perform_git_write_unset_upstream(
    write: &dyn GitWritePort,
    repo: &str,
    local: &str,
    approved: bool,
) -> Result<GitWriteResultDto, String> {
    reject_branch_scope(local)?;
    Ok(git_unset_upstream_result_dto(perform_git_unset_upstream(
        write, repo, local, approved,
    )))
}

/// Approval-gated `git branch --unset-upstream -- local`.
/// Empty local → current. Never `--set-upstream-to` / `-u`. Never create remotes/refs/branches.
#[tauri::command]
pub fn git_write_unset_upstream(
    state: State<'_, HostState>,
    args: GitWriteUnsetUpstreamArgs,
) -> Result<GitWriteResultDto, String> {
    authorize("git_write_unset_upstream").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let repo = resolve_repo(args.repo, root.host_settings())?;
    if !root.git_writes_enabled() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "unset-upstream".into(),
            message: "git writes disabled (gated adapter)".into(),
            local_preserved: true,
        });
    }
    perform_git_write_unset_upstream(root.git_write(), &repo, &args.local, args.approved)
}

fn git_stage_all_result_dto(r: GitStageAllResult) -> GitWriteResultDto {
    GitWriteResultDto {
        ok: r.ok,
        op: r.op,
        message: r.message,
        local_preserved: r.local_preserved,
    }
}

fn perform_git_write_stage_all(
    write: &dyn GitWritePort,
    repo: &str,
    approved: bool,
) -> Result<GitWriteResultDto, String> {
    Ok(git_stage_all_result_dto(perform_git_stage_all(
        write, repo, approved,
    )))
}

/// Approval-gated `git add -- .` (ALL-STAGE). Never commit/push/-A/force/reset --hard.
#[tauri::command]
pub fn git_write_stage_all(
    state: State<'_, HostState>,
    args: GitWriteStageAllArgs,
) -> Result<GitWriteResultDto, String> {
    authorize("git_write_stage_all").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let repo = resolve_repo(args.repo, root.host_settings())?;
    if !root.git_writes_enabled() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "stage-all".into(),
            message: "git writes disabled (gated adapter)".into(),
            local_preserved: true,
        });
    }
    perform_git_write_stage_all(root.git_write(), &repo, args.approved)
}

fn git_unstage_all_result_dto(r: GitUnstageAllResult) -> GitWriteResultDto {
    GitWriteResultDto {
        ok: r.ok,
        op: r.op,
        message: r.message,
        local_preserved: r.local_preserved,
    }
}

fn perform_git_write_unstage_all(
    write: &dyn GitWritePort,
    repo: &str,
    approved: bool,
) -> Result<GitWriteResultDto, String> {
    Ok(git_unstage_all_result_dto(perform_git_unstage_all(
        write, repo, approved,
    )))
}

/// Approval-gated `git reset -- .` (ALL-UNSTAGE). Never commit/push/-A/force/reset --hard.
#[tauri::command]
pub fn git_write_unstage_all(
    state: State<'_, HostState>,
    args: GitWriteUnstageAllArgs,
) -> Result<GitWriteResultDto, String> {
    authorize("git_write_unstage_all").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let repo = resolve_repo(args.repo, root.host_settings())?;
    if !root.git_writes_enabled() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "unstage-all".into(),
            message: "git writes disabled (gated adapter)".into(),
            local_preserved: true,
        });
    }
    perform_git_write_unstage_all(root.git_write(), &repo, args.approved)
}

fn git_stage_file_result_dto(r: GitStageFileResult) -> GitWriteResultDto {
    GitWriteResultDto {
        ok: r.ok,
        op: r.op,
        message: r.message,
        local_preserved: r.local_preserved,
    }
}

fn perform_git_write_stage_file(
    write: &dyn GitWritePort,
    repo: &str,
    path: &str,
    approved: bool,
) -> Result<GitWriteResultDto, String> {
    Ok(git_stage_file_result_dto(perform_git_stage_file(
        write, repo, path, approved,
    )))
}

/// Approval-gated `git add -- path` (FILE-STAGE). Never commit/push/-A/`.`/force/reset --hard.
/// Distinct from conflict-save.
#[tauri::command]
pub fn git_write_stage_file(
    state: State<'_, HostState>,
    args: GitWriteStageFileArgs,
) -> Result<GitWriteResultDto, String> {
    authorize("git_write_stage_file").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let repo = resolve_repo(args.repo, root.host_settings())?;
    if !root.git_writes_enabled() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "stage-file".into(),
            message: "git writes disabled (gated adapter)".into(),
            local_preserved: true,
        });
    }
    perform_git_write_stage_file(root.git_write(), &repo, &args.path, args.approved)
}

fn git_unstage_file_result_dto(r: GitUnstageFileResult) -> GitWriteResultDto {
    GitWriteResultDto {
        ok: r.ok,
        op: r.op,
        message: r.message,
        local_preserved: r.local_preserved,
    }
}

fn perform_git_write_unstage_file(
    write: &dyn GitWritePort,
    repo: &str,
    path: &str,
    approved: bool,
) -> Result<GitWriteResultDto, String> {
    Ok(git_unstage_file_result_dto(perform_git_unstage_file(
        write, repo, path, approved,
    )))
}

/// Approval-gated `git reset -- path` (FILE-UNSTAGE). Never commit/push/-A/`.`/force/reset --hard.
/// Distinct from unstage-all and conflict-abort.
#[tauri::command]
pub fn git_write_unstage_file(
    state: State<'_, HostState>,
    args: GitWriteUnstageFileArgs,
) -> Result<GitWriteResultDto, String> {
    authorize("git_write_unstage_file").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let repo = resolve_repo(args.repo, root.host_settings())?;
    if !root.git_writes_enabled() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "unstage-file".into(),
            message: "git writes disabled (gated adapter)".into(),
            local_preserved: true,
        });
    }
    perform_git_write_unstage_file(root.git_write(), &repo, &args.path, args.approved)
}

fn git_stage_hunk_result_dto(r: GitStageHunkResult) -> GitWriteResultDto {
    GitWriteResultDto {
        ok: r.ok,
        op: r.op,
        message: r.message,
        local_preserved: r.local_preserved,
    }
}

fn perform_git_write_stage_hunk(
    write: &dyn GitWritePort,
    repo: &str,
    path: &str,
    patch: &str,
    content_hash: &str,
    approved: bool,
) -> Result<GitWriteResultDto, String> {
    Ok(git_stage_hunk_result_dto(perform_git_stage_hunk(
        write,
        repo,
        path,
        patch,
        content_hash,
        approved,
    )))
}

/// Approval-gated `git apply --cached` (HUNK-STAGE). Never commit/push/-A/`.`/force/reset --hard.
/// Distinct from stage-file and conflict-save. Binary / rename / truncated / drift refuse.
#[tauri::command]
pub fn git_write_stage_hunk(
    state: State<'_, HostState>,
    args: GitWriteStageHunkArgs,
) -> Result<GitWriteResultDto, String> {
    authorize("git_write_stage_hunk").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let repo = resolve_repo(args.repo, root.host_settings())?;
    if !root.git_writes_enabled() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "stage-hunk".into(),
            message: "git writes disabled (gated adapter)".into(),
            local_preserved: true,
        });
    }
    perform_git_write_stage_hunk(
        root.git_write(),
        &repo,
        &args.path,
        &args.patch,
        &args.content_hash,
        args.approved,
    )
}

fn perform_git_write_fetch(
    write: &dyn GitWritePort,
    repo: &str,
    remote: &str,
    refspec: Option<&str>,
    approved: bool,
) -> Result<GitWriteResultDto, String> {
    let name = if remote.trim().is_empty() {
        "origin"
    } else {
        remote.trim()
    };
    reject_remote_scope(name, None)?;
    let spec = refspec.map(str::trim).filter(|s| !s.is_empty());
    if let Some(s) = spec {
        if let Some(refusal) = fetch_refspec_refusal(name, s) {
            return Err(refusal.into());
        }
    }
    if !approved {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "fetch".into(),
            message: "approval denied; no mutation".into(),
            local_preserved: true,
        });
    }
    match write.fetch(repo, name, spec, GitWriteApproval::granted()) {
        Ok(()) => Ok(GitWriteResultDto {
            ok: true,
            op: "fetch".into(),
            message: "fetch ok".into(),
            local_preserved: true,
        }),
        Err(e) => Ok(GitWriteResultDto {
            ok: false,
            op: "fetch".into(),
            message: e.to_string(),
            local_preserved: true,
        }),
    }
}

/// Approval-gated `git fetch -- remote` (optional non-force refspec). Never merge / pull / prune.
#[tauri::command]
pub fn git_write_fetch(
    state: State<'_, HostState>,
    args: GitWriteFetchArgs,
) -> Result<GitWriteResultDto, String> {
    authorize("git_write_fetch").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let repo = resolve_repo(args.repo, root.host_settings())?;
    if !root.git_writes_enabled() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "fetch".into(),
            message: "git writes disabled (gated adapter)".into(),
            local_preserved: true,
        });
    }
    perform_git_write_fetch(
        root.git_write(),
        &repo,
        &args.remote,
        args.refspec.as_deref(),
        args.approved,
    )
}

fn perform_git_write_fetch_prune(
    write: &dyn GitWritePort,
    repo: &str,
    remote: &str,
    approved: bool,
) -> Result<GitWriteResultDto, String> {
    let name = if remote.trim().is_empty() {
        "origin"
    } else {
        remote.trim()
    };
    reject_remote_scope(name, None)?;
    if fetch_name_out_of_scope(name) {
        return Err("force/prune/update-head-ok fetch refspecs are out of scope".into());
    }
    if !approved {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "fetch-prune".into(),
            message: "approval denied; no mutation".into(),
            local_preserved: true,
        });
    }
    match write.fetch_prune(repo, name, GitWriteApproval::granted()) {
        Ok(()) => Ok(GitWriteResultDto {
            ok: true,
            op: "fetch-prune".into(),
            message: "fetch prune ok".into(),
            local_preserved: true,
        }),
        Err(e) => Ok(GitWriteResultDto {
            ok: false,
            op: "fetch-prune".into(),
            message: e.to_string(),
            local_preserved: true,
        }),
    }
}

/// Approval-gated `git fetch --prune -- remote`. Never merge / pull / --prune-tags / force.
#[tauri::command]
pub fn git_write_fetch_prune(
    state: State<'_, HostState>,
    args: GitWriteFetchPruneArgs,
) -> Result<GitWriteResultDto, String> {
    authorize("git_write_fetch_prune").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let repo = resolve_repo(args.repo, root.host_settings())?;
    if !root.git_writes_enabled() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "fetch-prune".into(),
            message: "git writes disabled (gated adapter)".into(),
            local_preserved: true,
        });
    }
    perform_git_write_fetch_prune(root.git_write(), &repo, &args.remote, args.approved)
}

fn perform_git_write_pull_ff_only(
    write: &dyn GitWritePort,
    repo: &str,
    remote: &str,
    branch: Option<&str>,
    approved: bool,
) -> Result<GitWriteResultDto, String> {
    let name = if remote.trim().is_empty() {
        "origin"
    } else {
        remote.trim()
    };
    reject_remote_scope(name, None)?;
    if fetch_name_out_of_scope(name) {
        return Err("force/rebase/no-ff pull remotes are out of scope".into());
    }
    if let Some(b) = branch.map(str::trim).filter(|s| !s.is_empty()) {
        reject_branch_scope(b)?;
        if fetch_name_out_of_scope(b) {
            return Err("force/option pull branches are out of scope".into());
        }
    }
    if !approved {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "pull-ff-only".into(),
            message: "approval denied; no mutation".into(),
            local_preserved: true,
        });
    }
    match write.pull_ff_only(repo, name, branch, GitWriteApproval::granted()) {
        Ok(()) => Ok(GitWriteResultDto {
            ok: true,
            op: "pull-ff-only".into(),
            message: "pull ff-only ok".into(),
            local_preserved: true,
        }),
        Err(e) => Ok(GitWriteResultDto {
            ok: false,
            op: "pull-ff-only".into(),
            message: e.to_string(),
            local_preserved: true,
        }),
    }
}

/// Approval-gated `git pull --ff-only -- remote [branch]`. Never rebase / no-ff / force.
#[tauri::command]
pub fn git_write_pull_ff_only(
    state: State<'_, HostState>,
    args: GitWritePullFfOnlyArgs,
) -> Result<GitWriteResultDto, String> {
    authorize("git_write_pull_ff_only").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let repo = resolve_repo(args.repo, root.host_settings())?;
    if !root.git_writes_enabled() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "pull-ff-only".into(),
            message: "git writes disabled (gated adapter)".into(),
            local_preserved: true,
        });
    }
    perform_git_write_pull_ff_only(
        root.git_write(),
        &repo,
        &args.remote,
        args.branch.as_deref(),
        args.approved,
    )
}

fn conflict_path_out_of_scope(value: &str) -> bool {
    let t = value.trim();
    let lower = t.to_ascii_lowercase();
    t == "."
        || t == ".."
        || t == "*"
        || t.starts_with('-')
        || t.contains('\0')
        || t.contains('\n')
        || t.contains('\\')
        || t.split('/').any(|part| part == ".." || part == ".")
        || matches!(
            lower.as_str(),
            "-a" | "-u" | "--all" | "--force" | "-f" | "--"
        )
}

fn git_files<'a>(root: &'a CompositionRoot, repo: &'a str) -> GitFiles<'a> {
    GitFiles {
        git: root.git(),
        fs: root.fs(),
        current_root: root.host_settings().bound_project_root(),
        repo,
    }
}

/// `save` writes the result and gives the path of the backup; then the file is staged.
fn perform_git_write_conflict_save(
    write: &dyn GitWritePort,
    repo: &str,
    path: &str,
    save: impl FnOnce() -> Result<Option<String>, String>,
    approved: bool,
) -> Result<GitWriteResultDto, String> {
    if conflict_path_out_of_scope(path) {
        return Err("add-all/force/flag conflict paths are out of scope".into());
    }
    if path.trim().is_empty() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "conflict-save".into(),
            message: "empty conflict path".into(),
            local_preserved: true,
        });
    }
    if !approved {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "conflict-save".into(),
            message: "approval denied; no mutation".into(),
            local_preserved: true,
        });
    }
    let (ok, message) = match save() {
        Err(message) => (false, message),
        Ok(backup) => {
            let written = backup.is_some();
            let note = backup_note(backup);
            match write.conflict_save(repo, path, GitWriteApproval::granted()) {
                Ok(()) => (true, format!("已儲存並暫存 {path}{note}")),
                Err(e) if written => (false, format!("{path} 已寫入，但沒有暫存：{e}{note}")),
                Err(e) => (false, format!("{path} 沒有暫存：{e}")),
            }
        }
    };
    Ok(GitWriteResultDto {
        ok,
        op: "conflict-save".into(),
        message,
        local_preserved: true,
    })
}

fn perform_git_write_conflict_continue(
    write: &dyn GitWritePort,
    repo: &str,
    approved: bool,
) -> Result<GitWriteResultDto, String> {
    if !approved {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "conflict-continue".into(),
            message: "approval denied; no mutation".into(),
            local_preserved: true,
        });
    }
    match write.conflict_continue(repo, GitWriteApproval::granted()) {
        Ok(()) => Ok(GitWriteResultDto {
            ok: true,
            op: "conflict-continue".into(),
            message: "conflict-continue ok".into(),
            local_preserved: true,
        }),
        Err(e) => Ok(GitWriteResultDto {
            ok: false,
            op: "conflict-continue".into(),
            message: e.to_string(),
            local_preserved: true,
        }),
    }
}

fn perform_git_write_conflict_abort(
    write: &dyn GitWritePort,
    repo: &str,
    approved: bool,
) -> Result<GitWriteResultDto, String> {
    if !approved {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "conflict-abort".into(),
            message: "approval denied; no mutation".into(),
            local_preserved: true,
        });
    }
    match write.conflict_abort(repo, GitWriteApproval::granted()) {
        Ok(()) => Ok(GitWriteResultDto {
            ok: true,
            op: "conflict-abort".into(),
            message: "conflict-abort ok".into(),
            local_preserved: true,
        }),
        Err(e) => Ok(GitWriteResultDto {
            ok: false,
            op: "conflict-abort".into(),
            message: e.to_string(),
            local_preserved: true,
        }),
    }
}

fn perform_git_write_conflict_skip(
    write: &dyn GitWritePort,
    repo: &str,
    approved: bool,
) -> Result<GitWriteResultDto, String> {
    if !approved {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "conflict-skip".into(),
            message: "approval denied; no mutation".into(),
            local_preserved: true,
        });
    }
    match write.conflict_skip(repo, GitWriteApproval::granted()) {
        Ok(()) => Ok(GitWriteResultDto {
            ok: true,
            op: "conflict-skip".into(),
            message: "conflict-skip ok".into(),
            local_preserved: true,
        }),
        Err(e) => Ok(GitWriteResultDto {
            ok: false,
            op: "conflict-skip".into(),
            message: e.to_string(),
            local_preserved: true,
        }),
    }
}

/// Approval-gated `git add -- path` for one resolved conflict. Never `-A` / `.`.
#[tauri::command]
pub fn git_write_conflict_save(
    state: State<'_, HostState>,
    args: GitWriteConflictSaveArgs,
) -> Result<GitWriteResultDto, String> {
    authorize("git_write_conflict_save").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let repo = resolve_repo(args.repo, root.host_settings())?;
    if !root.git_writes_enabled() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "conflict-save".into(),
            message: "git writes disabled (gated adapter)".into(),
            local_preserved: true,
        });
    }
    perform_git_write_conflict_save(
        root.git_write(),
        &repo,
        &args.path,
        || {
            let seen = args.expected_digest.as_deref();
            git_files(&root, &repo).save_conflict(&args.path, seen, args.contents.as_deref())
        },
        args.approved,
    )
}

/// Approval-gated merge/rebase/cherry-pick continue. Never `--skip` / `-X`.
#[tauri::command]
pub fn git_write_conflict_continue(
    state: State<'_, HostState>,
    args: GitWriteConflictOpArgs,
) -> Result<GitWriteResultDto, String> {
    authorize("git_write_conflict_continue").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let repo = resolve_repo(args.repo, root.host_settings())?;
    if !root.git_writes_enabled() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "conflict-continue".into(),
            message: "git writes disabled (gated adapter)".into(),
            local_preserved: true,
        });
    }
    perform_git_write_conflict_continue(root.git_write(), &repo, args.approved)
}

/// Approval-gated merge/rebase/cherry-pick abort. Never `reset --hard`.
#[tauri::command]
pub fn git_write_conflict_abort(
    state: State<'_, HostState>,
    args: GitWriteConflictOpArgs,
) -> Result<GitWriteResultDto, String> {
    authorize("git_write_conflict_abort").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let repo = resolve_repo(args.repo, root.host_settings())?;
    if !root.git_writes_enabled() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "conflict-abort".into(),
            message: "git writes disabled (gated adapter)".into(),
            local_preserved: true,
        });
    }
    perform_git_write_conflict_abort(root.git_write(), &repo, args.approved)
}

/// Approval-gated rebase/cherry-pick skip. Never `--continue` / `--abort` fallback.
#[tauri::command]
pub fn git_write_conflict_skip(
    state: State<'_, HostState>,
    args: GitWriteConflictOpArgs,
) -> Result<GitWriteResultDto, String> {
    authorize("git_write_conflict_skip").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let repo = resolve_repo(args.repo, root.host_settings())?;
    if !root.git_writes_enabled() {
        return Ok(GitWriteResultDto {
            ok: false,
            op: "conflict-skip".into(),
            message: "git writes disabled (gated adapter)".into(),
            local_preserved: true,
        });
    }
    perform_git_write_conflict_skip(root.git_write(), &repo, args.approved)
}

// ── PD-DEPLOY-CMD-01 (read-only; DeployPort façade) ─────────────────────────

#[derive(Debug, Clone, Serialize)]
pub struct DeployStatusDto {
    pub supported: bool,
    pub platform: String,
    pub packaging: String,
    pub format: String,
    pub message: String,
    pub elevated_qn_auto: bool,
    pub artifact_convention: Option<String>,
    pub last_artifact_path: Option<String>,
}

impl From<&DeployStatusView> for DeployStatusDto {
    fn from(s: &DeployStatusView) -> Self {
        Self {
            supported: s.supported,
            platform: s.platform.clone(),
            packaging: s.packaging.clone(),
            format: s.format.clone(),
            message: s.message.clone(),
            elevated_qn_auto: s.elevated_qn_auto,
            artifact_convention: s.artifact_convention.clone(),
            last_artifact_path: s.last_artifact_path.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct DeployCheckDto {
    pub status: String,
    pub ok: bool,
    pub issues: Vec<String>,
    pub needs_manual_elevated: bool,
    pub message: String,
}

impl From<&DeployCheckView> for DeployCheckDto {
    fn from(c: &DeployCheckView) -> Self {
        Self {
            status: c.status.clone(),
            ok: c.ok,
            issues: c.issues.clone(),
            needs_manual_elevated: c.needs_manual_elevated,
            message: c.message.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct DeployArtifactDto {
    pub kind: String,
    pub path: String,
    pub exists: bool,
    pub sha256: Option<String>,
}

impl From<&DeployArtifactView> for DeployArtifactDto {
    fn from(a: &DeployArtifactView) -> Self {
        Self {
            kind: a.kind.clone(),
            path: a.path.clone(),
            exists: a.exists,
            sha256: a.sha256.clone(),
        }
    }
}

/// Read-only packaging／deploy capability via DeployPort (no shell／msiexec).
#[tauri::command]
pub fn deploy_status(state: State<'_, HostState>) -> Result<DeployStatusDto, String> {
    authorize("deploy_status").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let st = root.deploy_status().map_err(|e| e.to_string())?;
    Ok(DeployStatusDto::from(&st))
}

/// Read-only check; artifact present → `needs_manual_elevated` (never auto `/qn`).
#[tauri::command]
pub fn deploy_check(state: State<'_, HostState>) -> Result<DeployCheckDto, String> {
    authorize("deploy_check").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let report = root.deploy_check().map_err(|e| e.to_string())?;
    Ok(DeployCheckDto::from(&report))
}

/// List packaging artifact convention／last path (existence from DeployPort).
#[tauri::command]
pub fn list_artifacts(state: State<'_, HostState>) -> Result<Vec<DeployArtifactDto>, String> {
    authorize("list_artifacts").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    let arts = root.list_artifacts().map_err(|e| e.to_string())?;
    Ok(arts.iter().map(DeployArtifactDto::from).collect())
}

// ── PD-REMAIN-PORTS-UI-01 (Ports／adapter registry projection) ───────────────

#[derive(Debug, Clone, Serialize)]
pub struct PortBindingDto {
    pub port: String,
    pub adapter: String,
    pub status: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PortsStatusDto {
    /// `ok`｜`empty`
    pub status: String,
    pub entry_count: usize,
    pub entries: Vec<PortBindingDto>,
    pub message: Option<String>,
}

impl From<&eluslot_host::PortsStatusView> for PortsStatusDto {
    fn from(v: &eluslot_host::PortsStatusView) -> Self {
        Self {
            status: v.status.clone(),
            entry_count: v.entry_count,
            entries: v
                .entries
                .iter()
                .map(|e| PortBindingDto {
                    port: e.port.clone(),
                    adapter: e.adapter.clone(),
                    status: e.status.clone(),
                    detail: e.detail.clone(),
                })
                .collect(),
            message: v.message.clone(),
        }
    }
}

/// Registered Port／adapter status via composition projection (no OS enumeration).
#[tauri::command]
pub fn ports_status(state: State<'_, HostState>) -> Result<PortsStatusDto, String> {
    authorize("ports_status").map_err(|e| e.to_string())?;
    let root = state.inner.lock().map_err(|_| poison_host())?;
    Ok(PortsStatusDto::from(&root.ports_status()))
}

// ── PD-SHELL-UIDESIGN-VIEW-01 ───────────────────────────────────────────────

const UIDESIGN_INDEX_REL: &str = "docs/ui-design/index.html";

#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct UiDesignPackageArgs {
    /// Optional explicit project_root (else host settings).
    pub project_root: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiDesignPackageDto {
    /// `ok`｜`missing`｜`unbound`｜`error`
    pub status: String,
    pub exists: bool,
    pub path: String,
    pub relative_path: String,
    /// Always `false` — design package is never product evidence.
    pub product_evidence: bool,
    /// Always `false` — must not count as formal acceptance PASS.
    pub formal_acceptance_pass: bool,
    pub message: Option<String>,
    /// Optional hint for WebView convertFileSrc（absolute path when exists）.
    pub embed_hint: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiDesignOpenDto {
    pub opened: bool,
    pub path: String,
    pub product_evidence: bool,
    pub formal_acceptance_pass: bool,
    pub message: Option<String>,
}

fn resolve_uidesign_index_path(project_root: &str) -> PathBuf {
    let mut out = PathBuf::from(project_root.trim());
    out.push("docs");
    out.push("ui-design");
    out.push("index.html");
    out
}

/// Ensure resolved path stays under project_root／docs/ui-design（no path escape）.
fn uidesign_path_is_controlled(project_root: &str, path: &Path) -> bool {
    let root = PathBuf::from(project_root.trim());
    let Ok(root_c) = root.canonicalize() else {
        return false;
    };
    let Ok(path_c) = path.canonicalize() else {
        // File may not exist yet — check lexical parent under root/docs/ui-design.
        let parent = path.parent();
        let Some(parent) = parent else {
            return false;
        };
        let expected = root.join("docs").join("ui-design");
        return parent == expected || parent.starts_with(&expected);
    };
    path_c.starts_with(&root_c)
        && path_c
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| n.eq_ignore_ascii_case("index.html"))
            .unwrap_or(false)
}

/// PD-SHELL-UIDESIGN-VIEW-01 — probe design package under project_root.
/// Never marks product_evidence／formal_acceptance_pass. Uses FileSystemPort（no UI→FS）.
#[tauri::command]
pub fn uidesign_package_status(
    host: State<'_, HostState>,
    args: Option<UiDesignPackageArgs>,
) -> Result<UiDesignPackageDto, String> {
    let args = args.unwrap_or_default();
    let root = host.inner.lock().map_err(|_| poison_host())?;
    let project_root =
        match resolve_bound_project_root(args.project_root.as_deref(), root.host_settings()) {
            Ok(r) => r,
            Err(msg) => {
                return Ok(UiDesignPackageDto {
                    status: "unbound".into(),
                    exists: false,
                    path: UIDESIGN_INDEX_REL.into(),
                    relative_path: UIDESIGN_INDEX_REL.into(),
                    product_evidence: false,
                    formal_acceptance_pass: false,
                    message: Some(msg),
                    embed_hint: None,
                });
            }
        };
    let path_buf = resolve_uidesign_index_path(&project_root);
    let path = path_buf.to_string_lossy().into_owned();
    if !uidesign_path_is_controlled(&project_root, &path_buf) {
        return Ok(UiDesignPackageDto {
            status: "error".into(),
            exists: false,
            path,
            relative_path: UIDESIGN_INDEX_REL.into(),
            product_evidence: false,
            formal_acceptance_pass: false,
            message: Some("path escapes controlled docs/ui-design".into()),
            embed_hint: None,
        });
    }
    let exists = root.fs().exists(&path).unwrap_or(false);
    Ok(UiDesignPackageDto {
        status: if exists {
            "ok".into()
        } else {
            "missing".into()
        },
        exists,
        path: path.clone(),
        relative_path: UIDESIGN_INDEX_REL.into(),
        product_evidence: false,
        formal_acceptance_pass: false,
        message: if exists {
            Some("design package present (not product evidence; not formal acceptance PASS)".into())
        } else {
            Some(format!(
                "missing {UIDESIGN_INDEX_REL} under project_root — empty state + path"
            ))
        },
        embed_hint: if exists { Some(path) } else { None },
    })
}

/// PD-SHELL-UIDESIGN-VIEW-01 — controlled open of docs/ui-design/index.html only.
/// No arbitrary shell IPC; opens the allowlisted file via OS file association.
#[tauri::command]
pub fn uidesign_open_package(
    host: State<'_, HostState>,
    args: Option<UiDesignPackageArgs>,
) -> Result<UiDesignOpenDto, String> {
    let requested_root = args.as_ref().and_then(|a| a.project_root.clone());
    let status = uidesign_package_status(host.clone(), args)?;
    if !status.exists {
        return Ok(UiDesignOpenDto {
            opened: false,
            path: status.path,
            product_evidence: false,
            formal_acceptance_pass: false,
            message: status
                .message
                .or_else(|| Some("design package missing".into())),
        });
    }
    let path = status.path.clone();
    let open_result = {
        let root = host.inner.lock().map_err(|_| poison_host())?;
        let settings = root.host_settings();
        let current = settings.bound_project_root().map(str::to_string);
        resolve_bound_project_root(requested_root.as_deref(), settings)
            .map(|requested| (current, requested))
    }
    // The host is free again before the system opens the file.
    .and_then(|(current, requested)| {
        open_design_file(
            &StdFileOpen,
            current.as_deref(),
            &requested,
            Path::new(&path),
            DesignFile::Package,
        )
    });
    match open_result {
        Ok(()) => Ok(UiDesignOpenDto {
            opened: true,
            path,
            product_evidence: false,
            formal_acceptance_pass: false,
            message: Some(
                "opened via host (design package ≠ product evidence; not formal acceptance PASS)"
                    .into(),
            ),
        }),
        Err(e) => Ok(UiDesignOpenDto {
            opened: false,
            path,
            product_evidence: false,
            formal_acceptance_pass: false,
            message: Some(e),
        }),
    }
}

// ── PD-UIDESIGNER-FORMAT-01 / BUILD-01 / ASK-01 ─────────────────────────────

#[derive(Debug, Clone, Default, Deserialize)]
pub struct UiDesignDocArgs {
    pub project_root: Option<String>,
    /// Relative path under project (default `design/main.sgendesign`).
    pub rel_path: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UiDesignSaveArgs {
    pub project_root: Option<String>,
    pub rel_path: Option<String>,
    #[serde(deserialize_with = "whole_design")]
    pub doc: DesignDoc,
    /// The text of the file that this save replaces; none if there is no file yet. With
    /// another text in the file nothing is written.
    pub expected_text: Option<String>,
    /// Keep the replaced file under another name.
    #[serde(default)]
    pub backup: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiDesignSaveDto {
    pub path: String,
    pub relative_path: String,
    /// What the file has now.
    pub text: String,
    /// The copy of the replaced file, relative to the project.
    pub backup: Option<String>,
    /// Always false — design ≠ product PASS.
    pub product_pass: bool,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiDesignLoadDto {
    pub path: String,
    pub relative_path: String,
    pub doc: DesignDoc,
    /// The file as it is, which a later save has to replace.
    pub text: String,
    pub product_pass: bool,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UiDesignBuildArgs {
    pub project_root: Option<String>,
    pub doc: DesignDoc,
    /// Preview basename (default `main` → design/build/main.preview.html).
    pub name: Option<String>,
    /// When true, open the preview via OS association (communication only).
    #[serde(default)]
    pub open_after: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiDesignBuildDto {
    pub path: String,
    pub opened: bool,
    pub product_pass: bool,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UiDesignAskArgs {
    pub node: DesignNode,
    pub user_note: Option<String>,
    /// When true, upsert a gray work item via DispatchHost (optional).
    #[serde(default)]
    pub upsert_gray: bool,
    pub work_item_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiDesignAskDto {
    pub title: String,
    pub bdd_draft: String,
    pub work_item_id: Option<String>,
    pub upserted: bool,
    pub product_pass: bool,
    pub message: Option<String>,
    /// When no IPC／offline — UI may surface NOT RUN.
    pub status: String,
}

/// A field of the window that the design has no place for is an error, not left out.
fn whole_design<'de, D: serde::Deserializer<'de>>(from: D) -> Result<DesignDoc, D::Error> {
    let value = serde_json::Value::deserialize(from)?;
    design_from_value(&value).map_err(serde::de::Error::custom)
}

fn uidesign_rel(args_rel: Option<&str>) -> String {
    args_rel
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(UIDESIGN_DEFAULT_REL)
        .to_string()
}

/// PD-UIDESIGNER-FORMAT-01 — save `.sgendesign` via FileSystemPort.
#[tauri::command]
pub fn uidesign_save_design(
    host: State<'_, HostState>,
    args: UiDesignSaveArgs,
) -> Result<UiDesignSaveDto, String> {
    authorize("uidesign_save_design").map_err(|e| e.to_string())?;
    let root = host.inner.lock().map_err(|_| poison_host())?;
    save_design(root.fs(), root.host_settings(), &args)
}

fn save_design(
    fs: &dyn FileSystemPort,
    settings: &HostSettings,
    args: &UiDesignSaveArgs,
) -> Result<UiDesignSaveDto, String> {
    let project_root = resolve_bound_project_root(args.project_root.as_deref(), settings)?;
    let rel = uidesign_rel(args.rel_path.as_deref());
    let current = settings.bound_project_root();
    let replaces = Replaces {
        expected: args.expected_text.as_deref(),
        backup: args.backup,
    };
    let (saved, text) = write_design(
        fs,
        current,
        &project_root,
        &rel,
        replaces,
        &args.doc,
    )?;
    Ok(UiDesignSaveDto {
        path: saved.path,
        relative_path: rel,
        text,
        backup: saved.backup,
        product_pass: false,
        message: Some("saved .sgendesign (設計意圖紀錄 ≠ 產品發行物／非正式 PASS)".into()),
    })
}

/// PD-UIDESIGNER-FORMAT-01 — load `.sgendesign` via FileSystemPort.
#[tauri::command]
pub fn uidesign_load_design(
    host: State<'_, HostState>,
    args: Option<UiDesignDocArgs>,
) -> Result<UiDesignLoadDto, String> {
    authorize("uidesign_load_design").map_err(|e| e.to_string())?;
    let args = args.unwrap_or_default();
    let root = host.inner.lock().map_err(|_| poison_host())?;
    let project_root =
        resolve_bound_project_root(args.project_root.as_deref(), root.host_settings())?;
    let rel = uidesign_rel(args.rel_path.as_deref());
    let (text, path) =
        load_design_text(root.fs(), &project_root, &rel).map_err(|e| e.to_string())?;
    let doc = parse_design_json(&text).map_err(|e| e.to_string())?;
    Ok(UiDesignLoadDto {
        path,
        relative_path: rel,
        doc,
        text,
        product_pass: false,
        message: Some("loaded .sgendesign (非產品 PASS)".into()),
    })
}

/// PD-UIDESIGNER-BUILD-01 — build interactive preview HTML (communication only).
#[tauri::command]
pub fn uidesign_build_preview(
    host: State<'_, HostState>,
    args: UiDesignBuildArgs,
) -> Result<UiDesignBuildDto, String> {
    authorize("uidesign_build_preview").map_err(|e| e.to_string())?;
    build_preview(&host, &StdFileOpen, args)
}

pub(crate) fn build_preview(
    host: &HostState,
    opener: &dyn FileOpenPort,
    args: UiDesignBuildArgs,
) -> Result<UiDesignBuildDto, String> {
    let root = host.inner.lock().map_err(|_| poison_host())?;
    let project_root =
        resolve_bound_project_root(args.project_root.as_deref(), root.host_settings())?;
    let name = args.name.as_deref().unwrap_or("main");
    let settings = root.host_settings();
    let current = settings.bound_project_root().map(str::to_string);
    let path = write_preview(
        root.fs(),
        current.as_deref(),
        &project_root,
        &args.doc,
        name,
    )?;
    // The host is free again before the system opens the file.
    drop(root);
    let (opened, message) = preview_outcome(args.open_after.then(|| {
        open_design_file(
            opener,
            current.as_deref(),
            &project_root,
            Path::new(&path),
            DesignFile::Preview,
        )
    }));
    Ok(UiDesignBuildDto {
        path,
        opened,
        product_pass: false,
        message: Some(message),
    })
}

/// PD-UIDESIGNER-ASK-01 — draft BDD／title from selected node; optional gray upsert.
#[tauri::command]
pub fn uidesign_ask_agent(
    state: State<'_, AppState>,
    args: UiDesignAskArgs,
) -> Result<UiDesignAskDto, String> {
    authorize("uidesign_ask_agent").map_err(|e| e.to_string())?;
    let note = args.user_note.as_deref().unwrap_or("");
    let (title, bdd_draft) = ask_agent_draft(&args.node, note);
    let work_item_id = args.work_item_id.clone().unwrap_or_else(|| {
        format!(
            "UI-ASK-{}",
            args.node
                .id
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                .collect::<String>()
        )
    });
    let mut upserted = false;
    if args.upsert_gray {
        let mut host = state.host.lock().map_err(|_| poison_dispatch())?;
        host.upsert_task(UpsertTaskArgs {
            id: work_item_id.clone(),
            title: title.clone(),
            zone: "gray".into(),
        })?;
        upserted = true;
    }
    Ok(UiDesignAskDto {
        title,
        bdd_draft,
        work_item_id: Some(work_item_id),
        upserted,
        product_pass: false,
        message: Some("Ask Agent 草稿（設計≠產品驗收 PASS）".into()),
        status: "ok".into(),
    })
}

/// Project-scoped scene text save（僅 `scene/*`；需綁定 project_root）。
#[derive(Debug, Deserialize)]
pub struct SceneSaveArgs {
    pub project_root: Option<String>,
    pub rel_path: Option<String>,
    pub text: String,
    /// The text of the file that this save replaces; none if there is no file yet. With
    /// another text in the file nothing is written.
    pub expected_text: Option<String>,
    /// Keep the replaced file under another name.
    #[serde(default)]
    pub backup: bool,
}

#[derive(Debug, Serialize)]
pub struct SceneSaveDto {
    pub path: String,
    pub relative_path: String,
    /// The copy of the replaced file, relative to the project.
    pub backup: Option<String>,
    pub product_pass: bool,
    pub message: Option<String>,
}

/// Project-scoped scene text load.
#[derive(Debug, Deserialize, Default)]
pub struct SceneLoadArgs {
    pub project_root: Option<String>,
    pub rel_path: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct SceneLoadDto {
    pub path: String,
    pub relative_path: String,
    pub text: String,
    pub product_pass: bool,
    pub message: Option<String>,
}

fn scene_rel(args_rel: Option<&str>) -> String {
    args_rel
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_SGS_REL)
        .to_string()
}

#[tauri::command]
pub fn scene_save(host: State<'_, HostState>, args: SceneSaveArgs) -> Result<SceneSaveDto, String> {
    authorize("scene_save").map_err(|e| e.to_string())?;
    let root = host.inner.lock().map_err(|_| poison_host())?;
    save_scene(root.fs(), root.host_settings(), &args)
}

fn save_scene(
    fs: &dyn FileSystemPort,
    settings: &HostSettings,
    args: &SceneSaveArgs,
) -> Result<SceneSaveDto, String> {
    let project_root = resolve_bound_project_root(args.project_root.as_deref(), settings)?;
    let rel = scene_rel(args.rel_path.as_deref());
    let current = settings.bound_project_root();
    let replaces = Replaces {
        expected: args.expected_text.as_deref(),
        backup: args.backup,
    };
    let saved = write_scene(
        fs,
        current,
        &project_root,
        &rel,
        replaces,
        &args.text,
    )?;
    Ok(SceneSaveDto {
        path: saved.path,
        relative_path: rel,
        backup: saved.backup,
        product_pass: false,
        message: Some("saved scene under project scene/ (project-scoped only)".into()),
    })
}

#[tauri::command]
pub fn scene_load(
    host: State<'_, HostState>,
    args: Option<SceneLoadArgs>,
) -> Result<SceneLoadDto, String> {
    authorize("scene_load").map_err(|e| e.to_string())?;
    let args = args.unwrap_or_default();
    let root = host.inner.lock().map_err(|_| poison_host())?;
    let project_root =
        resolve_bound_project_root(args.project_root.as_deref(), root.host_settings())?;
    let rel = scene_rel(args.rel_path.as_deref());
    let (text, path) =
        load_scene_text(root.fs(), &project_root, &rel).map_err(|e| e.to_string())?;
    Ok(SceneLoadDto {
        path,
        relative_path: rel,
        text,
        product_pass: false,
        message: Some("loaded scene from project scene/".into()),
    })
}

/// PD-ELU-IMPORT-ARCH-01 — read-only syntax preview of selected project-relative Rust files.
#[tauri::command]
pub fn import_preview(
    host: State<'_, HostState>,
    request: ImportPreviewRequest,
) -> Result<ImportPreview, String> {
    authorize("import_preview").map_err(|e| e.to_string())?;
    let root = host.inner.lock().map_err(|_| poison_host())?;
    let project_root = resolve_bound_project_root(None, root.host_settings())?;
    preview_selected(root.fs(), &project_root, &request).map_err(|error| {
        let path = error
            .relative_path
            .map(|path| format!(" ({path})"))
            .unwrap_or_default();
        format!("{}{path}: {}", error.code, error.message)
    })
}

#[cfg(test)]
mod git_ui_tests {
    use super::*;
    use eluslot_adapters::fake::{FakeGit, FakeGitWrite};
    use eluslot_ports::{
        GitBranch, GitCommit, GitConflictFile, GitConflictState, GitRemote, GitSettings, GitStash,
        GitStatus, GitStatusEntry, GitStatusKind, GitTag, GitUpstream,
    };

    #[test]
    fn workbench_dto_maps_summary_writes_flag() {
        let git = FakeGit::new();
        git.set_status(
            "/r",
            GitStatus {
                branch: Some("feature".into()),
                entries: vec![GitStatusEntry {
                    path: "a.rs".into(),
                    kind: GitStatusKind::Modified,
                }],
                upstream: None,
            },
        );
        git.set_log(
            "/r",
            vec![GitCommit {
                hash: "abc".into(),
                subject: "wip".into(),
                ..Default::default()
            }],
        );
        git.set_diff("/r", "diff --git a/a.rs\n");
        let summary = summarize_worktree(&git, "/r", 5).unwrap();
        let dto = workbench_dto(&summary, false);
        assert_eq!(dto.branch.as_deref(), Some("feature"));
        assert_eq!(dto.entry_count, 1);
        assert_eq!(dto.entries[0].kind, "modified");
        assert!(dto.diff_text.contains("a.rs"));
        assert!(!dto.writes_enabled);
        assert_eq!(dto.status, "ok");
        assert!(workbench_dto(&summary, true).writes_enabled);
    }

    // G2 DTO/UI RED: ahead/behind/upstream must surface through summary → DTO.
    #[test]
    fn workbench_dto_surfaces_ahead_behind() {
        let git = FakeGit::new();
        git.set_status(
            "/r",
            GitStatus {
                branch: Some("feature".into()),
                entries: Vec::new(),
                upstream: Some(GitUpstream {
                    name: "origin/feature".into(),
                    ahead: 2,
                    behind: 1,
                }),
            },
        );
        git.set_log("/r", Vec::new());
        git.set_diff("/r", "");
        let summary = summarize_worktree(&git, "/r", 5).unwrap();
        let dto = workbench_dto(&summary, false);
        assert_eq!(dto.ahead, 2);
        assert_eq!(dto.behind, 1);
        assert_eq!(dto.upstream.as_deref(), Some("origin/feature"));
    }

    // PD-GIT-BRANCHES-01 RED: DTO must surface local branches (name + is_current).
    #[test]
    fn workbench_dto_surfaces_branches() {
        let git = FakeGit::new();
        git.set_status(
            "/r",
            GitStatus {
                branch: Some("main".into()),
                entries: Vec::new(),
                upstream: None,
            },
        );
        git.set_log("/r", Vec::new());
        git.set_diff("/r", "");
        git.set_branches(
            "/r",
            vec![
                GitBranch {
                    name: "main".into(),
                    is_current: true,
                },
                GitBranch {
                    name: "feature".into(),
                    is_current: false,
                },
            ],
        );
        let summary = summarize_worktree(&git, "/r", 5).unwrap();
        let dto = workbench_dto(&summary, false);
        assert_eq!(dto.branches.len(), 2);
        assert_eq!(dto.branches[0].name, "main");
        assert!(dto.branches[0].is_current);
        assert_eq!(dto.branches[1].name, "feature");
        assert!(!dto.branches[1].is_current);
    }

    // PD-GIT-REMOTES-01 RED: DTO must surface configured remotes (name + url).
    #[test]
    fn workbench_dto_surfaces_remotes() {
        let git = FakeGit::new();
        git.set_status(
            "/r",
            GitStatus {
                branch: Some("main".into()),
                entries: Vec::new(),
                upstream: None,
            },
        );
        git.set_log("/r", Vec::new());
        git.set_diff("/r", "");
        git.set_remotes(
            "/r",
            vec![
                GitRemote {
                    name: "origin".into(),
                    url: "https://github.com/roy/AIAD.git".into(),
                    tested: true,
                },
                GitRemote {
                    name: "upstream".into(),
                    url: "https://github.com/other/AIAD.git".into(),
                    tested: false,
                },
            ],
        );
        let summary = summarize_worktree(&git, "/r", 5).unwrap();
        let dto = workbench_dto(&summary, false);
        assert_eq!(dto.remotes.len(), 2);
        assert_eq!(dto.remotes[0].name, "origin");
        assert_eq!(dto.remotes[0].url, "https://github.com/roy/AIAD.git");
        assert!(dto.remotes[0].tested);
        assert_eq!(dto.remotes[1].name, "upstream");
        assert!(!dto.remotes[1].tested);
    }

    // PD-GIT-TAGS-01 RED: DTO must surface tag names + peeled commit OIDs.
    #[test]
    fn workbench_dto_surfaces_tags() {
        let git = FakeGit::new();
        git.set_status(
            "/r",
            GitStatus {
                branch: Some("main".into()),
                entries: Vec::new(),
                upstream: None,
            },
        );
        git.set_log("/r", Vec::new());
        git.set_diff("/r", "");
        git.set_tags(
            "/r",
            vec![
                GitTag {
                    name: "v0.1.0".into(),
                    peeled: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into(),
                },
                GitTag {
                    name: "v0.2.0".into(),
                    peeled: "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".into(),
                },
            ],
        );
        let summary = summarize_worktree(&git, "/r", 5).unwrap();
        let dto = workbench_dto(&summary, false);
        assert_eq!(dto.tags.len(), 2);
        assert_eq!(dto.tags[0].name, "v0.1.0");
        assert_eq!(
            dto.tags[0].peeled,
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
        );
        assert_eq!(dto.tags[1].name, "v0.2.0");
        assert_eq!(
            dto.tags[1].peeled,
            "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
        );
    }

    // PD-GIT-STASH-01 RED: DTO must surface stashes (id + message).
    #[test]
    fn workbench_dto_surfaces_stashes() {
        let git = FakeGit::new();
        git.set_status(
            "/r",
            GitStatus {
                branch: Some("main".into()),
                entries: Vec::new(),
                upstream: None,
            },
        );
        git.set_log("/r", Vec::new());
        git.set_diff("/r", "");
        git.set_stashes(
            "/r",
            vec![
                GitStash {
                    id: "stash@{0}".into(),
                    message: "WIP on main: slot editor".into(),
                },
                GitStash {
                    id: "stash@{1}".into(),
                    message: "On feature: theme".into(),
                },
            ],
        );
        let summary = summarize_worktree(&git, "/r", 5).unwrap();
        let dto = workbench_dto(&summary, false);
        assert_eq!(dto.stashes.len(), 2);
        assert_eq!(dto.stashes[0].id, "stash@{0}");
        assert_eq!(dto.stashes[0].message, "WIP on main: slot editor");
        assert_eq!(dto.stashes[1].id, "stash@{1}");
    }

    // PD-GIT-CONFLICTS-01 RED: DTO must flatten the conflict snapshot (kind + files).
    #[test]
    fn workbench_dto_surfaces_conflicts() {
        let git = FakeGit::new();
        git.set_status(
            "/r",
            GitStatus {
                branch: Some("feature/git-ui".into()),
                entries: Vec::new(),
                upstream: None,
            },
        );
        git.set_log("/r", Vec::new());
        git.set_diff("/r", "");
        git.set_conflicts(
            "/r",
            GitConflictState {
                active: true,
                kind: "Rebase".into(),
                source: "main".into(),
                target: "feature/git-ui".into(),
                files: vec![GitConflictFile {
                    path: "src/git.ts".into(),
                    code: "UU".into(),
                    kind: "雙方皆修改".into(),
                    ours: "status: ready".into(),
                    theirs: "status: idle".into(),
                    digest: Some("d1".into()),
                    note: "n1".into(),
                }],
            },
        );
        let summary = summarize_worktree(&git, "/r", 5).unwrap();
        let dto = workbench_dto(&summary, false);
        assert!(dto.conflict.active);
        assert_eq!(dto.conflict.kind, "Rebase");
        assert_eq!(dto.conflict.source, "main");
        assert_eq!(dto.conflict.target, "feature/git-ui");
        assert_eq!(dto.conflict.files.len(), 1);
        assert_eq!(dto.conflict.files[0].path, "src/git.ts");
        assert_eq!(dto.conflict.files[0].code, "UU");
        assert_eq!(dto.conflict.files[0].ours, "status: ready");
        assert_eq!(dto.conflict.files[0].theirs, "status: idle");
        assert_eq!(dto.conflict.files[0].digest.as_deref(), Some("d1"));
        assert_eq!(dto.conflict.files[0].note, "n1");
    }

    // PD-GIT-SETTINGS-01 RED: DTO must flatten local identity + .gitignore.
    #[test]
    fn workbench_dto_surfaces_settings() {
        let git = FakeGit::new();
        git.set_status(
            "/r",
            GitStatus {
                branch: Some("main".into()),
                entries: Vec::new(),
                upstream: None,
            },
        );
        git.set_log("/r", Vec::new());
        git.set_diff("/r", "");
        git.set_settings(
            "/r",
            GitSettings {
                author: "Example Developer".into(),
                email: "dev@example.invalid".into(),
                ignore: "node_modules/\ndist/\n".into(),
                ignore_digest: Some("d2".into()),
                ignore_note: "n2".into(),
            },
        );
        let summary = summarize_worktree(&git, "/r", 5).unwrap();
        let dto = workbench_dto(&summary, false);
        assert_eq!(dto.settings.author, "Example Developer");
        assert_eq!(dto.settings.email, "dev@example.invalid");
        assert_eq!(dto.settings.ignore, "node_modules/\ndist/\n");
        assert_eq!(dto.settings.ignore_digest.as_deref(), Some("d2"));
        assert_eq!(dto.settings.ignore_note, "n2");
    }

    // PD-GIT-HISTORY-01 RED: DTO must flatten commit author + date from the summary.
    #[test]
    fn workbench_dto_surfaces_history_author_and_date() {
        let git = FakeGit::new();
        git.set_status(
            "/r",
            GitStatus {
                branch: Some("main".into()),
                entries: Vec::new(),
                upstream: None,
            },
        );
        git.set_log(
            "/r",
            vec![GitCommit {
                hash: "abc".into(),
                subject: "feat: polish Git panel".into(),
                author: "Alex".into(),
                date: "2026-10-25T16:42:00+00:00".into(),
            }],
        );
        git.set_diff("/r", "");
        let summary = summarize_worktree(&git, "/r", 5).unwrap();
        let dto = workbench_dto(&summary, false);
        assert_eq!(dto.recent_commits.len(), 1);
        assert_eq!(dto.recent_commits[0].hash, "abc");
        assert_eq!(dto.recent_commits[0].subject, "feat: polish Git panel");
        assert_eq!(dto.recent_commits[0].author, "Alex");
        assert_eq!(dto.recent_commits[0].date, "2026-10-25T16:42:00+00:00");
    }

    /// PD-WIRE-BOOT-01: unbound／非 git → not_run 投影（可讀空態）.
    #[test]
    fn workbench_not_run_is_readable_empty_projection() {
        let dto = workbench_not_run("", "project_root not bound");
        assert_eq!(dto.status, "not_run");
        assert_eq!(dto.entry_count, 0);
        assert!(dto.entries.is_empty());
        assert!(!dto.writes_enabled);
        assert!(dto
            .message
            .as_deref()
            .unwrap_or("")
            .contains("project_root not bound"));
    }

    #[test]
    fn git_write_commands_allowlisted_raw_cli_names_not() {
        use eluslot_host::is_allowed;
        assert!(is_allowed("git_workbench_summary"));
        assert!(is_allowed("git_workbench_diff"));
        assert!(is_allowed("git_write_commit"));
        assert!(is_allowed("git_write_push"));
        assert!(!is_allowed("git_commit"));
        assert!(!is_allowed("git_push"));
        assert!(!is_allowed("git_force_push"));
    }

    // PD-GIT-SWITCH-03 RED: new switch command is allowlisted + soft-gated
    // (unapproved / empty branch never switches; approved switches via port).
    #[test]
    fn git_switch_branch_gated_and_allowlisted() {
        use eluslot_host::is_allowed;
        assert!(is_allowed("git_switch_branch"));
        assert!(!is_allowed("git_switch"));
        assert!(!is_allowed("git_checkout"));

        let w = FakeGitWrite::new();
        // Unapproved → no mutation.
        let denied = perform_git_switch(&w, "/r", "feature", false, None);
        assert!(!denied.ok);
        assert!(denied.local_preserved);
        assert!(w.switched_branch("/r").is_none());
        // Empty branch → rejected, no mutation.
        let empty = perform_git_switch(&w, "/r", "", true, None);
        assert!(!empty.ok);
        assert!(w.switched_branch("/r").is_none());
        // Approved + valid, no occupying Run → switches via port.
        let ok = perform_git_switch(&w, "/r", "feature", true, None);
        assert!(ok.ok);
        assert_eq!(ok.op, "switch");
        assert_eq!(w.switched_branch("/r").as_deref(), Some("feature"));

        // GIT-002-03: occupying Run refuses; GitWritePort not called again.
        let w2 = FakeGitWrite::new();
        let blocked = perform_git_switch(&w2, "/r", "feature", true, Some("run-42"));
        assert!(!blocked.ok);
        assert!(blocked.local_preserved);
        assert!(blocked.message.contains("活動租約禁止切換"));
        assert!(blocked.message.contains("run-42"));
        assert!(w2.switched_branch("/r").is_none());
        let after = perform_git_switch(&w2, "/r", "feature", true, None);
        assert!(after.ok);
        assert_eq!(w2.switched_branch("/r").as_deref(), Some("feature"));
    }

    #[test]
    fn git_write_settings_gated_and_allowlisted() {
        use eluslot_host::is_allowed;
        assert!(is_allowed("git_write_identity"));
        assert!(is_allowed("git_write_ignore"));
        assert!(!is_allowed("git_config"));
        assert!(!is_allowed("git_config_global"));
        assert!(!is_allowed("git_credential"));

        let w = FakeGitWrite::new();
        let denied =
            perform_git_write_identity(&w, "/r", "Ada", "ada@example.invalid", false).unwrap();
        assert!(!denied.ok);
        assert!(denied.local_preserved);
        assert!(w.last_identity("/r").is_none());
        let empty = perform_git_write_identity(&w, "/r", "", "ada@example.invalid", true).unwrap();
        assert!(!empty.ok);
        assert!(w.last_identity("/r").is_none());
        let global = perform_git_write_identity(&w, "/r", "--global", "ada@example.invalid", true)
            .unwrap_err();
        assert!(global.contains("out of scope"));
        assert!(w.last_identity("/r").is_none());
        let ok = perform_git_write_identity(&w, "/r", "Ada", "ada@example.invalid", true).unwrap();
        assert!(ok.ok);
        assert_eq!(ok.op, "identity");
        assert_eq!(
            w.last_identity("/r"),
            Some(("Ada".into(), "ada@example.invalid".into()))
        );

        let denied_ig = perform_git_write_ignore(|| panic!("not approved"), false).unwrap();
        assert!(!denied_ig.ok);
        let ok_ig = perform_git_write_ignore(|| Ok(Some("copy.1".into())), true).unwrap();
        assert!(ok_ig.ok);
        assert_eq!(ok_ig.op, "ignore");
        assert!(ok_ig.message.contains("copy.1"));
        let failed = perform_git_write_ignore(|| Err("reason".into()), true).unwrap();
        assert!(!failed.ok);
        assert_eq!(failed.message, "reason");
    }

    #[test]
    fn git_write_stash_gated_and_allowlisted() {
        use eluslot_host::is_allowed;
        assert!(is_allowed("git_write_stash_apply"));
        assert!(is_allowed("git_write_stash_pop"));
        assert!(is_allowed("git_write_stash_drop"));
        assert!(is_allowed("git_write_stash_push"));
        assert!(!is_allowed("git_stash"));
        assert!(!is_allowed("git_stash_drop"));
        assert!(!is_allowed("git_stash_clear"));
        assert!(!is_allowed("git_stash_push"));

        let w = FakeGitWrite::new();
        let denied = perform_git_write_stash(&w, "/r", "stash@{0}", false, false).unwrap();
        assert!(!denied.ok);
        assert!(denied.local_preserved);
        assert!(w.last_stash_apply("/r").is_none());
        let empty = perform_git_write_stash(&w, "/r", "", true, false).unwrap();
        assert!(!empty.ok);
        assert!(w.last_stash_apply("/r").is_none());
        let quiet = perform_git_write_stash(&w, "/r", "-q", true, false).unwrap_err();
        assert!(quiet.contains("out of scope"));
        assert!(w.last_stash_apply("/r").is_none());
        let drop = perform_git_write_stash(&w, "/r", "drop", true, true).unwrap_err();
        assert!(drop.contains("out of scope"));
        assert!(w.last_stash_pop("/r").is_none());

        let ok_apply = perform_git_write_stash(&w, "/r", "stash@{0}", true, false).unwrap();
        assert!(ok_apply.ok);
        assert_eq!(ok_apply.op, "stash-apply");
        assert_eq!(w.last_stash_apply("/r").as_deref(), Some("stash@{0}"));
        let ok_pop = perform_git_write_stash(&w, "/r", "stash@{1}", true, true).unwrap();
        assert!(ok_pop.ok);
        assert_eq!(ok_pop.op, "stash-pop");
        assert_eq!(w.last_stash_pop("/r").as_deref(), Some("stash@{1}"));

        w.fail_next_stash("/r", "CONFLICT (content): merge conflict in a.txt");
        let conflict = perform_git_write_stash(&w, "/r", "stash@{0}", true, true).unwrap();
        assert!(!conflict.ok);
        assert!(conflict.local_preserved);
        assert!(conflict.message.to_ascii_lowercase().contains("conflict"));
        assert_eq!(w.last_stash_pop("/r").as_deref(), Some("stash@{1}"));
    }

    #[test]
    fn git_write_stash_drop_and_push_gated_and_allowlisted() {
        use eluslot_host::is_allowed;
        assert!(is_allowed("git_write_stash_drop"));
        assert!(is_allowed("git_write_stash_push"));
        assert!(!is_allowed("git_stash_drop"));
        assert!(!is_allowed("git_stash_push"));
        assert!(!is_allowed("git_stash_clear"));

        let w = FakeGitWrite::new();
        let denied = perform_git_write_stash_drop(&w, "/r", "stash@{0}", false).unwrap();
        assert!(!denied.ok);
        assert!(denied.local_preserved);
        assert!(w.last_stash_drop("/r").is_none());
        let empty = perform_git_write_stash_drop(&w, "/r", "", true).unwrap();
        assert!(!empty.ok);
        assert!(w.last_stash_drop("/r").is_none());
        let clear = perform_git_write_stash_drop(&w, "/r", "clear", true).unwrap_err();
        assert!(clear.contains("out of scope"));
        assert!(w.last_stash_drop("/r").is_none());

        let ok_drop = perform_git_write_stash_drop(&w, "/r", "stash@{0}", true).unwrap();
        assert!(ok_drop.ok);
        assert_eq!(ok_drop.op, "stash-drop");
        assert_eq!(w.last_stash_drop("/r").as_deref(), Some("stash@{0}"));

        w.fail_next_stash("/r", "stash@{9} is not a valid reference");
        let missing = perform_git_write_stash_drop(&w, "/r", "stash@{9}", true).unwrap();
        assert!(!missing.ok);
        assert!(missing.local_preserved);
        assert!(missing.message.to_ascii_lowercase().contains("stash@{9}"));
        assert_eq!(w.last_stash_drop("/r").as_deref(), Some("stash@{0}"));

        let denied_push = perform_git_write_stash_push(&w, "/r", "wip", false).unwrap();
        assert!(!denied_push.ok);
        assert!(w.last_stash_push("/r").is_none());
        let empty_push = perform_git_write_stash_push(&w, "/r", "  ", true).unwrap();
        assert!(!empty_push.ok);
        assert!(w.last_stash_push("/r").is_none());
        let ok_push = perform_git_write_stash_push(&w, "/r", "WIP: panel", true).unwrap();
        assert!(ok_push.ok);
        assert_eq!(ok_push.op, "stash-create");
        assert_eq!(w.last_stash_push("/r").as_deref(), Some("WIP: panel"));
    }

    #[test]
    fn git_write_tag_gated_and_allowlisted() {
        use eluslot_host::is_allowed;
        assert!(is_allowed("git_write_tag"));
        assert!(!is_allowed("git_tag"));
        assert!(!is_allowed("git_tag_delete"));
        assert!(!is_allowed("git_tag_push"));

        let w = FakeGitWrite::new();
        let denied = perform_git_write_tag(&w, "/r", "v1.0.0", "", false).unwrap();
        assert!(!denied.ok);
        assert!(denied.local_preserved);
        assert!(w.last_tag_create("/r").is_none());
        let empty = perform_git_write_tag(&w, "/r", "  ", "", true).unwrap();
        assert!(!empty.ok);
        assert!(w.last_tag_create("/r").is_none());
        let force = perform_git_write_tag(&w, "/r", "-f", "", true).unwrap_err();
        assert!(force.contains("out of scope"));
        assert!(w.last_tag_create("/r").is_none());
        let delete = perform_git_write_tag(&w, "/r", "--delete", "v1.0.0", true).unwrap_err();
        assert!(delete.contains("out of scope"));
        assert!(w.last_tag_create("/r").is_none());

        let ok_light = perform_git_write_tag(&w, "/r", "v1.0.0", "", true).unwrap();
        assert!(ok_light.ok);
        assert_eq!(ok_light.op, "tag-create");
        assert_eq!(w.last_tag_create("/r"), Some(("v1.0.0".into(), "".into())));

        let ok_ann = perform_git_write_tag(&w, "/r", "v1.1.0", "release", true).unwrap();
        assert!(ok_ann.ok);
        assert_eq!(
            w.last_tag_create("/r"),
            Some(("v1.1.0".into(), "release".into()))
        );

        let dup = perform_git_write_tag(&w, "/r", "v1.0.0", "again", true).unwrap();
        assert!(!dup.ok);
        assert!(dup.local_preserved);
        assert!(dup.message.to_ascii_lowercase().contains("already exists"));
        assert_eq!(
            w.last_tag_create("/r"),
            Some(("v1.1.0".into(), "release".into()))
        );
        assert_eq!(
            w.created_tags("/r"),
            vec!["v1.0.0".to_string(), "v1.1.0".to_string()]
        );
    }

    #[test]
    fn git_write_tag_delete_gated_and_allowlisted() {
        use eluslot_host::is_allowed;
        assert!(is_allowed("git_write_tag_delete"));
        assert!(!is_allowed("git_tag_delete"));
        assert!(!is_allowed("git_tag_push"));

        let w = FakeGitWrite::new();
        w.create_tag("/r", "v1.0.0", "", GitWriteApproval::granted())
            .expect("seed");
        w.create_tag("/r", "v1.1.0", "keep", GitWriteApproval::granted())
            .expect("seed keep");

        let denied = perform_git_write_tag_delete(&w, "/r", "v1.0.0", false).unwrap();
        assert!(!denied.ok);
        assert!(denied.local_preserved);
        assert!(w.last_tag_delete("/r").is_none());
        assert_eq!(
            w.created_tags("/r"),
            vec!["v1.0.0".to_string(), "v1.1.0".to_string()]
        );

        let empty = perform_git_write_tag_delete(&w, "/r", "  ", true).unwrap();
        assert!(!empty.ok);
        assert!(w.last_tag_delete("/r").is_none());

        let force = perform_git_write_tag_delete(&w, "/r", "-f", true).unwrap_err();
        assert!(force.contains("out of scope"));
        assert!(w.last_tag_delete("/r").is_none());

        let ok = perform_git_write_tag_delete(&w, "/r", "v1.0.0", true).unwrap();
        assert!(ok.ok);
        assert_eq!(ok.op, "tag-delete");
        assert_eq!(w.last_tag_delete("/r").as_deref(), Some("v1.0.0"));
        assert_eq!(w.created_tags("/r"), vec!["v1.1.0".to_string()]);

        let missing = perform_git_write_tag_delete(&w, "/r", "v9.9.9", true).unwrap();
        assert!(!missing.ok);
        assert!(missing.local_preserved);
        assert!(missing.message.to_ascii_lowercase().contains("not found"));
        assert_eq!(w.last_tag_delete("/r").as_deref(), Some("v1.0.0"));
        assert_eq!(w.created_tags("/r"), vec!["v1.1.0".to_string()]);
    }

    #[test]
    fn git_write_tag_push_gated_and_allowlisted() {
        use eluslot_host::is_allowed;
        assert!(is_allowed("git_write_tag_push"));
        assert!(!is_allowed("git_tag_push"));
        assert!(is_allowed("git_write_push"));

        let w = FakeGitWrite::new();
        w.add_remote(
            "/r",
            "origin",
            "https://example.invalid/r.git",
            GitWriteApproval::granted(),
        )
        .unwrap();
        w.create_tag("/r", "v1.0.0", "", GitWriteApproval::granted())
            .unwrap();
        w.create_tag("/r", "v1.1.0", "release", GitWriteApproval::granted())
            .unwrap();

        let denied = perform_git_write_tag_push(&w, "/r", "origin", "v1.0.0", false).unwrap();
        assert!(!denied.ok);
        assert!(denied.local_preserved);
        assert!(w.last_tag_push("/r").is_none());

        let empty = perform_git_write_tag_push(&w, "/r", "origin", "  ", true).unwrap();
        assert!(!empty.ok);
        assert!(w.last_tag_push("/r").is_none());

        let force = perform_git_write_tag_push(&w, "/r", "origin", "-f", true).unwrap_err();
        assert!(force.contains("out of scope"));
        let plus = perform_git_write_tag_push(&w, "/r", "origin", "+v1.0.0", true).unwrap_err();
        assert!(plus.contains("out of scope"));
        let bulk = perform_git_write_tag_push(&w, "/r", "origin", "--tags", true).unwrap_err();
        assert!(bulk.contains("out of scope"));
        let branch =
            perform_git_write_tag_push(&w, "/r", "origin", "refs/heads/main", true).unwrap_err();
        assert!(branch.contains("out of scope"));
        let url =
            perform_git_write_tag_push(&w, "/r", "https://example.invalid/r.git", "v1.0.0", true)
                .unwrap_err();
        assert!(url.contains("out of scope"));
        assert!(w.last_tag_push("/r").is_none());
        assert_eq!(w.push_count("/r"), 0);

        let missing_remote = perform_git_write_tag_push(&w, "/r", "ghost", "v1.0.0", true).unwrap();
        assert!(!missing_remote.ok);
        assert!(missing_remote
            .message
            .to_ascii_lowercase()
            .contains("no such remote"));

        let missing_tag = perform_git_write_tag_push(&w, "/r", "origin", "v9.9.9", true).unwrap();
        assert!(!missing_tag.ok);
        assert!(missing_tag
            .message
            .to_ascii_lowercase()
            .contains("not found"));

        let ok = perform_git_write_tag_push(&w, "/r", "  ", "v1.0.0", true).unwrap();
        assert!(ok.ok);
        assert_eq!(ok.op, "tag-push");
        assert_eq!(
            w.last_tag_push("/r"),
            Some(("origin".into(), "v1.0.0".into()))
        );
        assert_eq!(w.remote_tags("/r", "origin"), vec!["v1.0.0".to_string()]);
        assert_eq!(w.push_count("/r"), 0);

        let exists = perform_git_write_tag_push(&w, "/r", "origin", "v1.0.0", true).unwrap();
        assert!(!exists.ok);
        assert!(exists
            .message
            .to_ascii_lowercase()
            .contains("already exists"));
        assert_eq!(
            w.last_tag_push("/r"),
            Some(("origin".into(), "v1.0.0".into()))
        );
    }

    #[test]
    fn git_write_branch_create_gated_and_allowlisted() {
        use eluslot_host::is_allowed;
        assert!(is_allowed("git_write_branch_create"));
        assert!(!is_allowed("git_branch"));
        assert!(!is_allowed("git_branch_create"));
        assert!(!is_allowed("git_checkout"));

        let w = FakeGitWrite::new();
        let denied = perform_git_write_branch_create(&w, "/r", "feature/slot", false).unwrap();
        assert!(!denied.ok);
        assert!(denied.local_preserved);
        assert!(w.last_branch_create("/r").is_none());
        assert!(w.switched_branch("/r").is_none());

        let empty = perform_git_write_branch_create(&w, "/r", "  ", true).unwrap();
        assert!(!empty.ok);
        assert!(w.last_branch_create("/r").is_none());

        let force = perform_git_write_branch_create(&w, "/r", "-D", true).unwrap_err();
        assert!(force.contains("out of scope"));
        let create_switch = perform_git_write_branch_create(&w, "/r", "-C", true).unwrap_err();
        assert!(create_switch.contains("out of scope"));
        let upstream =
            perform_git_write_branch_create(&w, "/r", "--set-upstream", true).unwrap_err();
        assert!(upstream.contains("out of scope"));
        assert!(w.last_branch_create("/r").is_none());
        assert!(w.switched_branch("/r").is_none());

        let ok = perform_git_write_branch_create(&w, "/r", "feature/slot", true).unwrap();
        assert!(ok.ok);
        assert_eq!(ok.op, "branch-create");
        assert_eq!(w.last_branch_create("/r").as_deref(), Some("feature/slot"));
        assert!(w.switched_branch("/r").is_none());

        let dup = perform_git_write_branch_create(&w, "/r", "feature/slot", true).unwrap();
        assert!(!dup.ok);
        assert!(dup.local_preserved);
        assert!(dup.message.to_ascii_lowercase().contains("already exists"));
        assert_eq!(w.created_branches("/r"), vec!["feature/slot".to_string()]);
        assert!(w.switched_branch("/r").is_none());
    }

    #[test]
    fn git_write_branch_delete_gated_and_allowlisted() {
        use eluslot_host::is_allowed;
        assert!(is_allowed("git_write_branch_delete"));
        assert!(!is_allowed("git_branch_delete"));
        assert!(!is_allowed("git_branch_force_delete"));
        assert!(!is_allowed("git_checkout"));

        let w = FakeGitWrite::new();
        w.create_branch("/r", "feature/slot", GitWriteApproval::granted())
            .expect("seed");
        w.create_branch("/r", "unmerged", GitWriteApproval::granted())
            .expect("seed unmerged");
        w.mark_unmerged("/r", "unmerged");

        let denied = perform_git_write_branch_delete(&w, "/r", "feature/slot", false).unwrap();
        assert!(!denied.ok);
        assert!(denied.local_preserved);
        assert!(w.last_branch_delete("/r").is_none());
        assert_eq!(
            w.created_branches("/r"),
            vec!["feature/slot".to_string(), "unmerged".to_string()]
        );
        assert!(w.switched_branch("/r").is_none());

        let empty = perform_git_write_branch_delete(&w, "/r", "  ", true).unwrap();
        assert!(!empty.ok);
        assert!(w.last_branch_delete("/r").is_none());

        let force = perform_git_write_branch_delete(&w, "/r", "-D", true).unwrap_err();
        assert!(force.contains("out of scope"));
        let remote_flag = perform_git_write_branch_delete(&w, "/r", "-r", true).unwrap_err();
        assert!(remote_flag.contains("out of scope"));
        let traversal = perform_git_write_branch_delete(&w, "/r", "../evil", true).unwrap_err();
        assert!(traversal.contains("out of scope"));
        assert!(w.last_branch_delete("/r").is_none());

        let head = perform_git_write_branch_delete(&w, "/r", "main", true).unwrap();
        assert!(!head.ok);
        assert!(head.local_preserved);
        assert!(head.message.to_ascii_lowercase().contains("head"));
        assert!(w.last_branch_delete("/r").is_none());

        let missing = perform_git_write_branch_delete(&w, "/r", "ghost", true).unwrap();
        assert!(!missing.ok);
        assert!(missing.message.to_ascii_lowercase().contains("not found"));

        let unmerged = perform_git_write_branch_delete(&w, "/r", "unmerged", true).unwrap();
        assert!(!unmerged.ok);
        assert!(unmerged.local_preserved);
        assert!(unmerged
            .message
            .to_ascii_lowercase()
            .contains("not fully merged"));
        assert_eq!(
            w.created_branches("/r"),
            vec!["feature/slot".to_string(), "unmerged".to_string()]
        );

        let ok = perform_git_write_branch_delete(&w, "/r", "feature/slot", true).unwrap();
        assert!(ok.ok);
        assert_eq!(ok.op, "branch-delete");
        assert_eq!(w.last_branch_delete("/r").as_deref(), Some("feature/slot"));
        assert_eq!(w.created_branches("/r"), vec!["unmerged".to_string()]);
        assert!(w.switched_branch("/r").is_none());
    }

    #[test]
    fn git_write_branch_rename_gated_and_allowlisted() {
        use eluslot_host::is_allowed;
        assert!(is_allowed("git_write_branch_rename"));
        assert!(!is_allowed("git_branch_rename"));
        assert!(!is_allowed("git_branch_move"));
        assert!(!is_allowed("git_checkout"));

        let w = FakeGitWrite::new();
        w.create_branch("/r", "feature/slot", GitWriteApproval::granted())
            .expect("seed");
        w.create_branch("/r", "taken", GitWriteApproval::granted())
            .expect("seed taken");
        w.mark_remote_only("/r", "origin/main");

        let denied = perform_git_write_branch_rename(
            &w,
            "/r",
            "feature/slot",
            "feature/renamed",
            false,
            None,
            Some("main"),
        )
        .unwrap();
        assert!(!denied.ok);
        assert!(denied.local_preserved);
        assert!(w.last_branch_rename("/r").is_none());

        let empty = perform_git_write_branch_rename(
            &w,
            "/r",
            "  ",
            "feature/renamed",
            true,
            None,
            Some("main"),
        )
        .unwrap();
        assert!(!empty.ok);
        assert!(w.last_branch_rename("/r").is_none());

        let force = perform_git_write_branch_rename(
            &w,
            "/r",
            "feature/slot",
            "-M",
            true,
            None,
            Some("main"),
        )
        .unwrap_err();
        assert!(force.contains("out of scope"));
        let dash = perform_git_write_branch_rename(
            &w,
            "/r",
            "-m",
            "feature/renamed",
            true,
            None,
            Some("main"),
        )
        .unwrap_err();
        assert!(dash.contains("out of scope"));
        let git_trick = perform_git_write_branch_rename(
            &w,
            "/r",
            "feature/slot",
            ".git",
            true,
            None,
            Some("main"),
        )
        .unwrap_err();
        assert!(git_trick.contains("out of scope"));
        let traversal =
            perform_git_write_branch_rename(&w, "/r", "../evil", "ok", true, None, Some("main"))
                .unwrap_err();
        assert!(traversal.contains("out of scope"));
        assert!(w.last_branch_rename("/r").is_none());

        let lease = perform_git_write_branch_rename(
            &w,
            "/r",
            "main",
            "trunk",
            true,
            Some("run-42"),
            Some("main"),
        )
        .unwrap();
        assert!(!lease.ok);
        assert!(lease.local_preserved);
        assert!(lease.message.contains("活動租約禁止切換"));
        assert!(lease.message.contains("run-42"));
        assert!(w.last_branch_rename("/r").is_none());

        let other = perform_git_write_branch_rename(
            &w,
            "/r",
            "feature/slot",
            "feature/renamed",
            true,
            Some("run-42"),
            Some("main"),
        )
        .unwrap();
        assert!(other.ok);
        assert_eq!(other.op, "branch-rename");
        assert_eq!(
            w.last_branch_rename("/r"),
            Some(("feature/slot".into(), "feature/renamed".into()))
        );
    }

    #[test]
    fn git_write_remote_add_remove_gated_and_allowlisted() {
        use eluslot_host::is_allowed;
        assert!(is_allowed("git_write_remote_add"));
        assert!(is_allowed("git_write_remote_remove"));
        assert!(is_allowed("git_write_remote_set_url"));
        assert!(is_allowed("git_write_remote_rename"));
        assert!(!is_allowed("git_remote"));
        assert!(!is_allowed("git_remote_add"));
        assert!(!is_allowed("git_remote_set_url"));
        assert!(!is_allowed("git_remote_rename"));

        let w = FakeGitWrite::new();
        let denied = perform_git_write_remote_add(
            &w,
            "/r",
            "upstream",
            "https://example.invalid/r.git",
            false,
        )
        .unwrap();
        assert!(!denied.ok);
        assert!(denied.local_preserved);
        assert!(w.last_remote_add("/r").is_none());
        assert_eq!(w.push_count("/r"), 0);

        let empty =
            perform_git_write_remote_add(&w, "/r", "  ", "https://example.invalid/r.git", true)
                .unwrap();
        assert!(!empty.ok);
        assert!(w.last_remote_add("/r").is_none());

        let empty_url = perform_git_write_remote_add(&w, "/r", "upstream", "  ", true).unwrap();
        assert!(!empty_url.ok);

        let force =
            perform_git_write_remote_add(&w, "/r", "-f", "https://example.invalid/r.git", true)
                .unwrap_err();
        assert!(force.contains("out of scope"));
        let flag_url = perform_git_write_remote_add(&w, "/r", "upstream", "-u", true).unwrap_err();
        assert!(flag_url.contains("out of scope"));
        assert!(w.last_remote_add("/r").is_none());

        let ok = perform_git_write_remote_add(
            &w,
            "/r",
            "upstream",
            "https://example.invalid/r.git",
            true,
        )
        .unwrap();
        assert!(ok.ok);
        assert_eq!(ok.op, "remote-add");
        assert_eq!(
            w.last_remote_add("/r"),
            Some((
                "upstream".to_string(),
                "https://example.invalid/r.git".to_string()
            ))
        );
        assert_eq!(w.push_count("/r"), 0);

        let dup = perform_git_write_remote_add(
            &w,
            "/r",
            "upstream",
            "https://example.invalid/other.git",
            true,
        )
        .unwrap();
        assert!(!dup.ok);
        assert!(dup.local_preserved);
        assert!(dup.message.to_ascii_lowercase().contains("already exists"));

        let denied_rm = perform_git_write_remote_remove(&w, "/r", "upstream", false).unwrap();
        assert!(!denied_rm.ok);
        assert!(w.last_remote_remove("/r").is_none());
        assert_eq!(w.configured_remotes("/r").len(), 1);

        let missing = perform_git_write_remote_remove(&w, "/r", "ghost", true).unwrap();
        assert!(!missing.ok);
        assert!(missing
            .message
            .to_ascii_lowercase()
            .contains("no such remote"));
        assert_eq!(w.configured_remotes("/r").len(), 1);

        let rm = perform_git_write_remote_remove(&w, "/r", "upstream", true).unwrap();
        assert!(rm.ok);
        assert_eq!(rm.op, "remote-remove");
        assert_eq!(w.last_remote_remove("/r").as_deref(), Some("upstream"));
        assert!(w.configured_remotes("/r").is_empty());
        assert_eq!(w.push_count("/r"), 0);
    }

    #[test]
    fn git_write_remote_set_url_gated_and_allowlisted() {
        use eluslot_host::is_allowed;
        assert!(is_allowed("git_write_remote_set_url"));
        assert!(!is_allowed("git_remote_set_url"));

        let w = FakeGitWrite::new();
        w.add_remote(
            "/r",
            "origin",
            "https://example.invalid/old.git",
            GitWriteApproval::granted(),
        )
        .unwrap();

        let denied = perform_git_write_remote_set_url(
            &w,
            "/r",
            "origin",
            "https://example.invalid/new.git",
            false,
        )
        .unwrap();
        assert!(!denied.ok);
        assert!(denied.local_preserved);
        assert!(w.last_remote_set_url("/r").is_none());
        assert_eq!(w.push_count("/r"), 0);

        let empty = perform_git_write_remote_set_url(
            &w,
            "/r",
            "  ",
            "https://example.invalid/new.git",
            true,
        )
        .unwrap();
        assert!(!empty.ok);
        assert!(w.last_remote_set_url("/r").is_none());

        let empty_url = perform_git_write_remote_set_url(&w, "/r", "origin", "  ", true).unwrap();
        assert!(!empty_url.ok);

        let force = perform_git_write_remote_set_url(
            &w,
            "/r",
            "-f",
            "https://example.invalid/new.git",
            true,
        )
        .unwrap_err();
        assert!(force.contains("out of scope"));
        let flag_url =
            perform_git_write_remote_set_url(&w, "/r", "origin", "-u", true).unwrap_err();
        assert!(flag_url.contains("out of scope"));
        let meta = perform_git_write_remote_set_url(
            &w,
            "/r",
            "origin",
            "https://example.invalid/r.git;echo",
            true,
        )
        .unwrap_err();
        assert!(meta.contains("out of scope"));

        let missing = perform_git_write_remote_set_url(
            &w,
            "/r",
            "ghost",
            "https://example.invalid/new.git",
            true,
        )
        .unwrap();
        assert!(!missing.ok);
        assert!(missing
            .message
            .to_ascii_lowercase()
            .contains("no such remote"));

        let ok = perform_git_write_remote_set_url(
            &w,
            "/r",
            "origin",
            "https://example.invalid/new.git",
            true,
        )
        .unwrap();
        assert!(ok.ok);
        assert_eq!(ok.op, "remote-set-url");
        assert_eq!(
            w.last_remote_set_url("/r"),
            Some((
                "origin".to_string(),
                "https://example.invalid/new.git".to_string()
            ))
        );
        assert_eq!(
            w.configured_remotes("/r"),
            vec![(
                "origin".to_string(),
                "https://example.invalid/new.git".to_string()
            )]
        );
        assert_eq!(w.push_count("/r"), 0);
    }

    #[test]
    fn git_write_remote_rename_gated_and_allowlisted() {
        use eluslot_host::is_allowed;
        assert!(is_allowed("git_write_remote_rename"));
        assert!(!is_allowed("git_remote_rename"));

        let w = FakeGitWrite::new();
        w.add_remote(
            "/r",
            "origin",
            "https://example.invalid/r.git",
            GitWriteApproval::granted(),
        )
        .unwrap();

        let denied =
            perform_git_write_remote_rename(&w, "/r", "origin", "upstream", false).unwrap();
        assert!(!denied.ok);
        assert!(denied.local_preserved);
        assert!(w.last_remote_rename("/r").is_none());

        let empty = perform_git_write_remote_rename(&w, "/r", "  ", "upstream", true).unwrap();
        assert!(!empty.ok);
        assert!(w.last_remote_rename("/r").is_none());

        let same = perform_git_write_remote_rename(&w, "/r", "origin", "origin", true).unwrap();
        assert!(!same.ok);
        assert!(w.last_remote_rename("/r").is_none());

        let flag = perform_git_write_remote_rename(&w, "/r", "-f", "upstream", true).unwrap_err();
        assert!(flag.contains("out of scope"));
        let url_name = perform_git_write_remote_rename(
            &w,
            "/r",
            "origin",
            "https://example.invalid/r.git",
            true,
        )
        .unwrap_err();
        assert!(url_name.contains("out of scope"));

        let missing = perform_git_write_remote_rename(&w, "/r", "ghost", "upstream", true).unwrap();
        assert!(!missing.ok);
        assert!(missing
            .message
            .to_ascii_lowercase()
            .contains("no such remote"));

        w.add_remote(
            "/r",
            "upstream",
            "https://example.invalid/other.git",
            GitWriteApproval::granted(),
        )
        .unwrap();
        let taken = perform_git_write_remote_rename(&w, "/r", "origin", "upstream", true).unwrap();
        assert!(!taken.ok);
        assert!(taken
            .message
            .to_ascii_lowercase()
            .contains("already exists"));

        let ok = perform_git_write_remote_rename(&w, "/r", "origin", "vendor", true).unwrap();
        assert!(ok.ok);
        assert_eq!(ok.op, "remote-rename");
        assert_eq!(
            w.last_remote_rename("/r"),
            Some(("origin".to_string(), "vendor".to_string()))
        );
        assert_eq!(
            w.configured_remotes("/r"),
            vec![
                (
                    "vendor".to_string(),
                    "https://example.invalid/r.git".to_string()
                ),
                (
                    "upstream".to_string(),
                    "https://example.invalid/other.git".to_string()
                ),
            ]
        );
        assert_eq!(w.push_count("/r"), 0);
    }

    #[test]
    fn git_write_set_upstream_gated_and_allowlisted() {
        use eluslot_host::is_allowed;
        assert!(is_allowed("git_write_set_upstream"));
        assert!(!is_allowed("git_set_upstream"));
        assert!(!is_allowed("git_branch_set_upstream"));

        let w = FakeGitWrite::new();
        w.add_remote(
            "/r",
            "origin",
            "https://example.invalid/r.git",
            GitWriteApproval::granted(),
        )
        .unwrap();
        w.create_branch("/r", "main", GitWriteApproval::granted())
            .unwrap();
        w.set_current_branch("/r", "main");
        w.seed_remote_tracking("/r", "refs/remotes/origin/main", "oid-main");

        let denied =
            perform_git_write_set_upstream(&w, "/r", "origin", "main", "main", false).unwrap();
        assert!(!denied.ok);
        assert!(denied.local_preserved);
        assert!(w.last_set_upstream("/r").is_none());

        let empty = perform_git_write_set_upstream(&w, "/r", "  ", "main", "main", true).unwrap();
        assert!(!empty.ok);
        assert!(w.last_set_upstream("/r").is_none());

        let flag =
            perform_git_write_set_upstream(&w, "/r", "-f", "main", "main", true).unwrap_err();
        assert!(flag.contains("out of scope"));
        let unset =
            perform_git_write_set_upstream(&w, "/r", "origin", "--unset-upstream", "main", true)
                .unwrap_err();
        assert!(unset.contains("out of scope"));

        let missing =
            perform_git_write_set_upstream(&w, "/r", "ghost", "main", "main", true).unwrap();
        assert!(!missing.ok);
        assert!(missing
            .message
            .to_ascii_lowercase()
            .contains("no such remote"));

        let missing_ref =
            perform_git_write_set_upstream(&w, "/r", "origin", "nope", "main", true).unwrap();
        assert!(!missing_ref.ok);
        assert!(missing_ref
            .message
            .to_ascii_lowercase()
            .contains("not found"));

        let ok = perform_git_write_set_upstream(&w, "/r", "origin", "main", "", true).unwrap();
        assert!(ok.ok);
        assert_eq!(ok.op, "set-upstream");
        assert_eq!(
            w.last_set_upstream("/r"),
            Some(("main".to_string(), "origin".to_string(), "main".to_string()))
        );
        assert_eq!(
            w.upstream_of("/r", "main"),
            Some(("origin".to_string(), "main".to_string()))
        );
        assert_eq!(w.push_count("/r"), 0);
    }

    #[test]
    fn git_write_unset_upstream_gated_and_allowlisted() {
        use eluslot_host::is_allowed;
        assert!(is_allowed("git_write_unset_upstream"));
        assert!(!is_allowed("git_unset_upstream"));
        assert!(!is_allowed("git_branch_unset_upstream"));

        let w = FakeGitWrite::new();
        w.add_remote(
            "/r",
            "origin",
            "https://example.invalid/r.git",
            GitWriteApproval::granted(),
        )
        .unwrap();
        w.create_branch("/r", "main", GitWriteApproval::granted())
            .unwrap();
        w.set_current_branch("/r", "main");
        w.seed_remote_tracking("/r", "refs/remotes/origin/main", "oid-main");
        w.set_upstream("/r", "origin", "main", "main", GitWriteApproval::granted())
            .unwrap();

        let denied = perform_git_write_unset_upstream(&w, "/r", "main", false).unwrap();
        assert!(!denied.ok);
        assert!(denied.local_preserved);
        assert!(w.last_unset_upstream("/r").is_none());
        assert_eq!(
            w.upstream_of("/r", "main"),
            Some(("origin".to_string(), "main".to_string()))
        );

        let flag = perform_git_write_unset_upstream(&w, "/r", "-u", true).unwrap_err();
        assert!(flag.contains("out of scope"));
        let set_to =
            perform_git_write_unset_upstream(&w, "/r", "--set-upstream-to", true).unwrap_err();
        assert!(set_to.contains("out of scope"));

        let missing = perform_git_write_unset_upstream(&w, "/r", "ghost", true).unwrap();
        assert!(!missing.ok);
        assert!(missing.message.to_ascii_lowercase().contains("not found"));

        let ok = perform_git_write_unset_upstream(&w, "/r", "", true).unwrap();
        assert!(ok.ok);
        assert_eq!(ok.op, "unset-upstream");
        assert_eq!(w.last_unset_upstream("/r"), Some("main".to_string()));
        assert!(w.upstream_of("/r", "main").is_none());
        assert_eq!(w.push_count("/r"), 0);
    }

    #[test]
    fn git_write_stage_all_gated_and_allowlisted() {
        use eluslot_host::is_allowed;
        assert!(is_allowed("git_write_stage_all"));
        assert!(!is_allowed("git_stage_all"));
        assert!(!is_allowed("git_add"));

        let w = FakeGitWrite::new();
        let denied = perform_git_write_stage_all(&w, "/r", false).unwrap();
        assert!(!denied.ok);
        assert!(denied.local_preserved);
        assert!(w.last_stage_all("/r").is_none());

        w.set_conflict_in_progress("/r", "Merge", &["src/a.rs"]);
        let conflict = perform_git_write_stage_all(&w, "/r", true).unwrap();
        assert!(!conflict.ok);
        assert!(conflict.message.contains("OPERATION_IN_PROGRESS"));
        assert!(w.last_stage_all("/r").is_none());

        let w = FakeGitWrite::new();
        let ok = perform_git_write_stage_all(&w, "/r", true).unwrap();
        assert!(ok.ok);
        assert_eq!(ok.op, "stage-all");
        assert_eq!(w.last_stage_all("/r"), Some(true));
        assert_eq!(w.local_commit_count("/r"), 0);
        assert_eq!(w.push_count("/r"), 0);
    }

    #[test]
    fn git_write_unstage_all_gated_and_allowlisted() {
        use eluslot_host::is_allowed;
        assert!(is_allowed("git_write_unstage_all"));
        assert!(!is_allowed("git_unstage_all"));
        assert!(!is_allowed("git_reset"));

        let w = FakeGitWrite::new();
        let denied = perform_git_write_unstage_all(&w, "/r", false).unwrap();
        assert!(!denied.ok);
        assert!(denied.local_preserved);
        assert!(w.last_unstage_all("/r").is_none());

        w.set_conflict_in_progress("/r", "Merge", &["src/a.rs"]);
        let conflict = perform_git_write_unstage_all(&w, "/r", true).unwrap();
        assert!(!conflict.ok);
        assert!(conflict.message.contains("OPERATION_IN_PROGRESS"));
        assert!(w.last_unstage_all("/r").is_none());

        let w = FakeGitWrite::new();
        let ok = perform_git_write_unstage_all(&w, "/r", true).unwrap();
        assert!(ok.ok);
        assert_eq!(ok.op, "unstage-all");
        assert_eq!(w.last_unstage_all("/r"), Some(true));
        assert_eq!(w.local_commit_count("/r"), 0);
        assert_eq!(w.push_count("/r"), 0);
    }

    #[test]
    fn git_write_stage_file_gated_and_allowlisted() {
        use eluslot_host::is_allowed;
        assert!(is_allowed("git_write_stage_file"));
        assert!(!is_allowed("git_stage_file"));
        assert!(!is_allowed("git_add"));

        let w = FakeGitWrite::new();
        let denied = perform_git_write_stage_file(&w, "/r", "a.txt", false).unwrap();
        assert!(!denied.ok);
        assert!(denied.local_preserved);
        assert!(w.last_stage_file("/r").is_none());

        w.set_conflict_in_progress("/r", "Merge", &["src/a.rs"]);
        let conflict = perform_git_write_stage_file(&w, "/r", "src/a.rs", true).unwrap();
        assert!(!conflict.ok);
        assert!(conflict.message.contains("OPERATION_IN_PROGRESS"));
        assert!(w.last_stage_file("/r").is_none());

        let w = FakeGitWrite::new();
        let invalid = perform_git_write_stage_file(&w, "/r", "../x", true).unwrap();
        assert!(!invalid.ok);
        assert!(w.last_stage_file("/r").is_none());

        let ok = perform_git_write_stage_file(&w, "/r", "a.txt", true).unwrap();
        assert!(ok.ok);
        assert_eq!(ok.op, "stage-file");
        assert_eq!(w.last_stage_file("/r").as_deref(), Some("a.txt"));
        assert_eq!(w.local_commit_count("/r"), 0);
        assert_eq!(w.push_count("/r"), 0);
    }

    #[test]
    fn git_write_unstage_file_gated_and_allowlisted() {
        use eluslot_host::is_allowed;
        assert!(is_allowed("git_write_unstage_file"));
        assert!(!is_allowed("git_unstage_file"));
        assert!(!is_allowed("git_reset"));

        let w = FakeGitWrite::new();
        let denied = perform_git_write_unstage_file(&w, "/r", "a.txt", false).unwrap();
        assert!(!denied.ok);
        assert!(denied.local_preserved);
        assert!(w.last_unstage_file("/r").is_none());

        w.set_conflict_in_progress("/r", "Merge", &["src/a.rs"]);
        let conflict = perform_git_write_unstage_file(&w, "/r", "src/a.rs", true).unwrap();
        assert!(!conflict.ok);
        assert!(conflict.message.contains("OPERATION_IN_PROGRESS"));
        assert!(w.last_unstage_file("/r").is_none());

        let w = FakeGitWrite::new();
        let invalid = perform_git_write_unstage_file(&w, "/r", "../x", true).unwrap();
        assert!(!invalid.ok);
        assert!(w.last_unstage_file("/r").is_none());

        let ok = perform_git_write_unstage_file(&w, "/r", "a.txt", true).unwrap();
        assert!(ok.ok);
        assert_eq!(ok.op, "unstage-file");
        assert_eq!(w.last_unstage_file("/r").as_deref(), Some("a.txt"));
        assert_eq!(w.local_commit_count("/r"), 0);
        assert_eq!(w.push_count("/r"), 0);
    }

    #[test]
    fn git_write_stage_hunk_gated_and_allowlisted() {
        use eluslot_host::is_allowed;
        assert!(is_allowed("git_write_stage_hunk"));
        assert!(!is_allowed("git_stage_hunk"));
        assert!(!is_allowed("git_apply"));

        const TEXT_HUNK: &str =
            "diff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n@@ -1 +1 @@\n-old\n+new\n";

        let w = FakeGitWrite::new();
        let denied =
            perform_git_write_stage_hunk(&w, "/r", "a.txt", TEXT_HUNK, "abc", false).unwrap();
        assert!(!denied.ok);
        assert!(denied.local_preserved);
        assert!(w.last_stage_hunk("/r").is_none());

        w.set_conflict_in_progress("/r", "Merge", &["src/a.rs"]);
        let conflict =
            perform_git_write_stage_hunk(&w, "/r", "src/a.rs", TEXT_HUNK, "abc", true).unwrap();
        assert!(!conflict.ok);
        assert!(conflict.message.contains("OPERATION_IN_PROGRESS"));
        assert!(w.last_stage_hunk("/r").is_none());

        let w = FakeGitWrite::new();
        let invalid =
            perform_git_write_stage_hunk(&w, "/r", "../x", TEXT_HUNK, "abc", true).unwrap();
        assert!(!invalid.ok);
        assert!(w.last_stage_hunk("/r").is_none());

        let ok = perform_git_write_stage_hunk(&w, "/r", "a.txt", TEXT_HUNK, "abc", true).unwrap();
        assert!(ok.ok);
        assert_eq!(ok.op, "stage-hunk");
        assert_eq!(
            w.last_stage_hunk("/r").as_ref().map(|t| t.0.as_str()),
            Some("a.txt")
        );
        assert_eq!(w.local_commit_count("/r"), 0);
        assert_eq!(w.push_count("/r"), 0);
    }

    #[test]
    fn git_write_fetch_gated_and_allowlisted() {
        use eluslot_host::is_allowed;
        assert!(is_allowed("git_write_fetch"));
        assert!(!is_allowed("git_fetch"));
        assert!(!is_allowed("git_pull"));

        let w = FakeGitWrite::new();
        w.add_remote(
            "/r",
            "origin",
            "https://example.invalid/r.git",
            GitWriteApproval::granted(),
        )
        .unwrap();
        let head_before = w.local_head("/r");

        let denied = perform_git_write_fetch(&w, "/r", "origin", None, false).unwrap();
        assert!(!denied.ok);
        assert!(denied.local_preserved);
        assert!(w.last_fetch("/r").is_none());
        assert!(w.remote_tracking_refs("/r").is_empty());
        assert_eq!(w.local_head("/r"), head_before);
        assert!(w.switched_branch("/r").is_none());

        let force = perform_git_write_fetch(
            &w,
            "/r",
            "origin",
            Some("+refs/heads/main:refs/remotes/origin/main"),
            true,
        )
        .unwrap_err();
        assert!(force.contains("out of scope"));
        let flag = perform_git_write_fetch(&w, "/r", "origin", Some("--force"), true).unwrap_err();
        assert!(flag.contains("out of scope"));
        let prune_spec =
            perform_git_write_fetch(&w, "/r", "origin", Some("--prune"), true).unwrap_err();
        assert!(prune_spec.contains("out of scope"));
        let prune_name = perform_git_write_fetch(&w, "/r", "--prune", None, true).unwrap_err();
        assert!(prune_name.contains("out of scope"));
        assert!(w.last_fetch("/r").is_none());

        let missing = perform_git_write_fetch(&w, "/r", "ghost", None, true).unwrap();
        assert!(!missing.ok);
        assert!(missing
            .message
            .to_ascii_lowercase()
            .contains("no such remote"));
        assert_eq!(w.configured_remotes("/r").len(), 1);
        assert!(w.remote_tracking_refs("/r").is_empty());

        let ok = perform_git_write_fetch(&w, "/r", "", None, true).unwrap();
        assert!(ok.ok);
        assert_eq!(ok.op, "fetch");
        assert_eq!(w.last_fetch("/r"), Some(("origin".to_string(), None)));
        let refs = w.remote_tracking_refs("/r");
        assert_eq!(refs.len(), 1);
        assert_eq!(refs[0].0, "refs/remotes/origin/main");
        assert_eq!(w.local_head("/r"), head_before);
        assert!(w.switched_branch("/r").is_none());
        assert_eq!(w.push_count("/r"), 0);
    }

    /// PD-GIT-FETCH-HARDEN-01: host and adapter give the same answer, and the
    /// host refuses before the port is called.
    #[test]
    fn test_should_match_adapter_when_fetch_refspec_is_checked() {
        for (spec, accepted) in [
            ("main", true),
            ("refs/heads/*:refs/remotes/origin/*", true),
            ("x:refs/remotes/origin/x", true),
            ("main:main", false),
            ("x:refs/heads/x", false),
            ("x:refs/tags/x", false),
            ("x:refs/remotes/other/x", false),
            ("x:", false),
            ("x:refs/remotes/origin/x:refs/heads/x", false),
            ("+x:refs/remotes/origin/x", false),
            ("refs/heads/\u{529f}\u{80fd}:refs/remotes/origin/\u{529f}\u{80fd}", true),
            ("feat(x)", true),
            ("a&b:refs/remotes/origin/a&b", true),
            ("a..b", false),
            ("x:refs/remotes/origin/a@{b", false),
            ("x:refs/remotes/origin/\u{200b}x", false),
        ] {
            let w = FakeGitWrite::new();
            w.add_remote(
                "/r",
                "origin",
                "https://example.invalid/r.git",
                GitWriteApproval::granted(),
            )
            .unwrap();
            let host = perform_git_write_fetch(&w, "/r", "origin", Some(spec), true);
            assert_eq!(host.is_ok(), accepted, "host {spec:?}: {:?}", host.err());
            assert_eq!(w.last_fetch("/r").is_some(), accepted, "{spec:?}");
            let port = w.fetch("/r", "origin", Some(spec), GitWriteApproval::granted());
            assert_eq!(port.is_ok(), accepted, "adapter {spec:?}");
            if let (Err(host), Err(port)) = (host, port) {
                assert!(port.to_string().contains(&host), "{host} / {port}");
            }
        }
        let w = FakeGitWrite::new();
        perform_git_write_pull_ff_only(&w, "/r", "origin", Some("+main"), true)
            .expect_err("forced pull branch");
    }

    #[test]
    fn git_write_fetch_prune_gated_and_allowlisted() {
        use eluslot_host::is_allowed;
        assert!(is_allowed("git_write_fetch_prune"));
        assert!(!is_allowed("git_fetch_prune"));
        assert!(!is_allowed("git_pull"));

        let w = FakeGitWrite::new();
        w.add_remote(
            "/r",
            "origin",
            "https://example.invalid/r.git",
            GitWriteApproval::granted(),
        )
        .unwrap();
        w.seed_remote_tracking("/r", "refs/remotes/origin/main", "aaa");
        w.seed_remote_tracking("/r", "refs/remotes/origin/stale", "bbb");
        w.mark_stale_remote_tracking("/r", "refs/remotes/origin/stale");
        w.create_branch("/r", "keep-local", GitWriteApproval::granted())
            .unwrap();
        let head_before = w.local_head("/r");
        let branches_before = w.created_branches("/r");

        let denied = perform_git_write_fetch_prune(&w, "/r", "origin", false).unwrap();
        assert!(!denied.ok);
        assert!(denied.local_preserved);
        assert!(w.last_fetch_prune("/r").is_none());
        assert!(w
            .remote_tracking_refs("/r")
            .iter()
            .any(|(r, _)| r == "refs/remotes/origin/stale"));

        let force = perform_git_write_fetch_prune(&w, "/r", "--force", true).unwrap_err();
        assert!(force.contains("out of scope"));
        let plus = perform_git_write_fetch_prune(
            &w,
            "/r",
            "+refs/heads/main:refs/remotes/origin/main",
            true,
        )
        .unwrap_err();
        assert!(plus.contains("out of scope"));
        let prune_tags = perform_git_write_fetch_prune(&w, "/r", "--prune-tags", true).unwrap_err();
        assert!(prune_tags.contains("out of scope"));
        assert!(w.last_fetch_prune("/r").is_none());

        let missing = perform_git_write_fetch_prune(&w, "/r", "ghost", true).unwrap();
        assert!(!missing.ok);
        assert!(missing
            .message
            .to_ascii_lowercase()
            .contains("no such remote"));

        let ok = perform_git_write_fetch_prune(&w, "/r", "", true).unwrap();
        assert!(ok.ok);
        assert_eq!(ok.op, "fetch-prune");
        assert_eq!(w.last_fetch_prune("/r"), Some("origin".to_string()));
        let refs = w.remote_tracking_refs("/r");
        assert!(refs.iter().any(|(r, _)| r == "refs/remotes/origin/main"));
        assert!(!refs.iter().any(|(r, _)| r == "refs/remotes/origin/stale"));
        assert_eq!(w.local_head("/r"), head_before);
        assert_eq!(w.created_branches("/r"), branches_before);
        assert!(w.switched_branch("/r").is_none());
        assert_eq!(w.push_count("/r"), 0);
        assert!(w.last_fetch("/r").is_none());
    }

    #[test]
    fn git_write_pull_ff_only_gated_and_allowlisted() {
        use eluslot_host::is_allowed;
        assert!(is_allowed("git_write_pull_ff_only"));
        assert!(!is_allowed("git_pull"));

        let w = FakeGitWrite::new();
        w.add_remote(
            "/r",
            "origin",
            "https://example.invalid/r.git",
            GitWriteApproval::granted(),
        )
        .unwrap();
        w.fetch("/r", "origin", None, GitWriteApproval::granted())
            .expect("seed tracking");
        let head_before = w.local_head("/r");

        let denied = perform_git_write_pull_ff_only(&w, "/r", "origin", None, false).unwrap();
        assert!(!denied.ok);
        assert!(denied.local_preserved);
        assert!(w.last_pull_ff_only("/r").is_none());
        assert_eq!(w.local_head("/r"), head_before);

        let rebase = perform_git_write_pull_ff_only(&w, "/r", "--rebase", None, true).unwrap_err();
        assert!(rebase.contains("out of scope"));
        let noff =
            perform_git_write_pull_ff_only(&w, "/r", "origin", Some("--no-ff"), true).unwrap_err();
        assert!(noff.contains("out of scope"));
        assert!(w.last_pull_ff_only("/r").is_none());

        w.mark_pull_local_ahead("/r");
        let diverged = perform_git_write_pull_ff_only(&w, "/r", "origin", None, true).unwrap();
        assert!(!diverged.ok);
        assert!(diverged
            .message
            .to_ascii_lowercase()
            .contains("fast-forward"));
        assert_eq!(w.local_head("/r"), head_before);

        let w2 = FakeGitWrite::new();
        w2.add_remote(
            "/r",
            "origin",
            "https://example.invalid/r.git",
            GitWriteApproval::granted(),
        )
        .unwrap();
        w2.fetch("/r", "origin", None, GitWriteApproval::granted())
            .expect("seed tracking");
        let head2 = w2.local_head("/r");
        w2.mark_pull_dirty_overwrite("/r");
        let dirty = perform_git_write_pull_ff_only(&w2, "/r", "origin", None, true).unwrap();
        assert!(!dirty.ok);
        assert!(dirty.message.to_ascii_lowercase().contains("overwritten"));
        assert_eq!(w2.local_head("/r"), head2);

        let w3 = FakeGitWrite::new();
        w3.add_remote(
            "/r",
            "origin",
            "https://example.invalid/r.git",
            GitWriteApproval::granted(),
        )
        .unwrap();
        w3.fetch("/r", "origin", None, GitWriteApproval::granted())
            .expect("seed tracking");
        let before3 = w3.local_head("/r");
        let ok = perform_git_write_pull_ff_only(&w3, "/r", "", None, true).unwrap();
        assert!(ok.ok);
        assert_eq!(ok.op, "pull-ff-only");
        assert_eq!(
            w3.last_pull_ff_only("/r"),
            Some(("origin".to_string(), None))
        );
        assert_ne!(w3.local_head("/r"), before3);

        let missing = perform_git_write_pull_ff_only(&w3, "/r", "ghost", None, true).unwrap();
        assert!(!missing.ok);
        assert!(missing
            .message
            .to_ascii_lowercase()
            .contains("no such remote"));
    }

    #[test]
    fn git_write_conflict_save_continue_abort_gated_and_allowlisted() {
        use eluslot_host::is_allowed;
        assert!(is_allowed("git_write_conflict_save"));
        assert!(is_allowed("git_write_conflict_continue"));
        assert!(is_allowed("git_write_conflict_abort"));
        assert!(is_allowed("git_write_conflict_skip"));
        assert!(!is_allowed("git_conflict_save"));
        assert!(!is_allowed("git_rebase_skip"));
        assert!(!is_allowed("git_reset_hard"));

        let w = FakeGitWrite::new();
        let never = || panic!("nothing is written");
        let denied = perform_git_write_conflict_save(&w, "/r", "src/a.rs", never, false).unwrap();
        assert!(!denied.ok);
        assert!(denied.local_preserved);
        assert!(w.last_conflict_save("/r").is_none());

        let empty = perform_git_write_conflict_save(&w, "/r", "  ", never, true).unwrap();
        assert!(!empty.ok);
        let widen = perform_git_write_conflict_save(&w, "/r", ".", never, true).unwrap_err();
        assert!(widen.contains("out of scope"));
        let all = perform_git_write_conflict_save(&w, "/r", "-A", never, true).unwrap_err();
        assert!(all.contains("out of scope"));

        let kept = || Ok(None);
        let missing = perform_git_write_conflict_save(&w, "/r", "src/a.rs", kept, true).unwrap();
        assert!(!missing.ok);
        assert!(missing.message.contains("no in-progress"));
        assert!(!missing.message.contains("已寫入"));
        let copied = || Ok(Some("copy.1".into()));
        let half = perform_git_write_conflict_save(&w, "/r", "src/a.rs", copied, true).unwrap();
        assert!(!half.ok, "written, but not staged");
        assert!(half.message.contains("已寫入") && half.message.contains("copy.1"));

        w.set_conflict_in_progress("/r", "Merge", &["src/a.rs"]);
        let refused = || Err("reason".into());
        let failed = perform_git_write_conflict_save(&w, "/r", "src/a.rs", refused, true).unwrap();
        assert_eq!((failed.ok, failed.message.as_str()), (false, "reason"));
        assert!(w.last_conflict_save("/r").is_none(), "not staged");
        let saved = perform_git_write_conflict_save(&w, "/r", "src/a.rs", copied, true).unwrap();
        assert!(saved.message.contains("copy.1"));
        assert!(saved.ok);
        assert_eq!(saved.op, "conflict-save");
        assert_eq!(w.last_conflict_save("/r").as_deref(), Some("src/a.rs"));

        let cont_denied = perform_git_write_conflict_continue(&w, "/r", false).unwrap();
        assert!(!cont_denied.ok);
        let cont = perform_git_write_conflict_continue(&w, "/r", true).unwrap();
        assert!(cont.ok);
        assert_eq!(cont.op, "conflict-continue");
        assert_eq!(w.last_conflict_continue("/r").as_deref(), Some("Merge"));

        let abort_missing = perform_git_write_conflict_abort(&w, "/r", true).unwrap();
        assert!(!abort_missing.ok);
        w.set_conflict_in_progress("/r", "Rebase", &["src/b.rs"]);
        let abort_denied = perform_git_write_conflict_abort(&w, "/r", false).unwrap();
        assert!(!abort_denied.ok);
        assert_eq!(w.conflict_kind("/r").as_deref(), Some("Rebase"));
        let abort = perform_git_write_conflict_abort(&w, "/r", true).unwrap();
        assert!(abort.ok);
        assert_eq!(abort.op, "conflict-abort");
        assert_eq!(w.last_conflict_abort("/r").as_deref(), Some("Rebase"));

        let skip_missing = perform_git_write_conflict_skip(&w, "/r", true).unwrap();
        assert!(!skip_missing.ok);
        assert!(skip_missing.message.contains("no in-progress"));
        w.set_conflict_in_progress("/r", "Merge", &["src/m.rs"]);
        let skip_merge = perform_git_write_conflict_skip(&w, "/r", true).unwrap();
        assert!(!skip_merge.ok);
        assert!(skip_merge.message.contains("cannot be skipped"));
        assert_eq!(w.conflict_kind("/r").as_deref(), Some("Merge"));
        w.conflict_abort("/r", eluslot_ports::GitWriteApproval::granted())
            .unwrap();

        w.set_conflict_in_progress("/r", "Rebase", &["src/skip.rs"]);
        let skip_denied = perform_git_write_conflict_skip(&w, "/r", false).unwrap();
        assert!(!skip_denied.ok);
        assert!(w.last_conflict_skip("/r").is_none());
        let skip = perform_git_write_conflict_skip(&w, "/r", true).unwrap();
        assert!(skip.ok);
        assert_eq!(skip.op, "conflict-skip");
        assert_eq!(w.last_conflict_skip("/r").as_deref(), Some("Rebase"));
        assert!(w.conflict_kind("/r").is_none());
    }

    #[test]
    fn denied_approval_does_not_mutate() {
        let w = FakeGitWrite::new();
        let r = perform_git_write_commit(&w, "/r", "should not land", false);
        assert!(!r.ok);
        assert!(r.local_preserved);
        assert_eq!(w.local_commit_count("/r"), 0);
        let p = perform_git_write_push(&w, "/r", "origin", None, false).unwrap();
        assert!(!p.ok);
        assert_eq!(w.push_count("/r"), 0);
    }

    #[test]
    fn approved_commit_and_push_via_port() {
        let w = FakeGitWrite::new();
        let c = perform_git_write_commit(&w, "/r", "feat: ui", true);
        assert!(c.ok);
        assert_eq!(w.local_commit_count("/r"), 1);
        let p = perform_git_write_push(&w, "/r", "origin", Some("main"), true).unwrap();
        assert!(p.ok);
        assert_eq!(w.push_count("/r"), 1);
    }

    #[test]
    fn push_failure_preserves_local_commits() {
        let w = FakeGitWrite::new();
        perform_git_write_commit(&w, "/r", "local keep", true);
        w.fail_next_push("/r", "https://user:secret@host/r rejected");
        let p = perform_git_write_push(&w, "/r", "origin", None, true).unwrap();
        assert!(!p.ok);
        assert!(p.local_preserved);
        assert_eq!(w.local_commit_count("/r"), 1);
        assert!(!p.message.contains("secret"));
    }

    #[test]
    fn force_push_rejected() {
        let w = FakeGitWrite::new();
        perform_git_write_commit(&w, "/r", "x", true);
        let err = perform_git_write_push(&w, "/r", "origin", Some("+main"), true).unwrap_err();
        assert!(err.contains("force"));
        assert_eq!(w.push_count("/r"), 0);
        assert_eq!(w.local_commit_count("/r"), 1);
    }
}

#[cfg(test)]
mod ports_ui_tests {
    use super::*;
    use eluslot_host::{is_allowed, CompositionRoot};

    #[test]
    fn ports_status_dto_maps_boot_fake() {
        let root = CompositionRoot::boot_fake().unwrap();
        let dto = PortsStatusDto::from(&root.ports_status());
        assert_eq!(dto.status, "ok");
        assert_eq!(dto.entry_count, 6);
        assert!(dto
            .entries
            .iter()
            .any(|e| e.port == "FileSystemPort" && e.adapter == "FakeFileSystem"));
        assert!(dto
            .entries
            .iter()
            .any(|e| e.port == "GitWritePort" && e.status == "gated"));
    }

    #[test]
    fn ports_status_allowlisted_os_enum_not() {
        assert!(is_allowed("ports_status"));
        assert!(!is_allowed("list_os_devices"));
        assert!(!is_allowed("enumerate_drives"));
        assert!(!is_allowed("shell_execute"));
    }

    #[test]
    fn empty_ports_projection_is_ok() {
        use eluslot_host::project_ports_status;
        let empty = project_ports_status(None, false);
        let dto = PortsStatusDto::from(&empty);
        assert_eq!(dto.status, "empty");
        assert_eq!(dto.entry_count, 0);
        assert!(dto.entries.is_empty());
    }
}

#[cfg(test)]
mod deploy_cmd_tests {
    use super::*;
    use eluslot_adapters::{boxed_deploy_fake, FakeDeploy};
    use eluslot_host::{is_allowed, CompositionRoot};
    use eluslot_ports::DeployPlatform;

    #[test]
    fn deploy_dto_maps_and_qn_auto_false() {
        let fake = FakeDeploy::m3_defaults();
        fake.set_last_artifact_path(Some(
            r"D:\AIAD\packaging\windows\wix\out\SGenAxis-0.1.0-windows-x64.msi".into(),
        ))
        .unwrap();
        let root = CompositionRoot::boot_with_ports_and_deploy(
            eluslot_adapters::BoxedPorts::fake(),
            Box::new(fake),
            false,
        )
        .unwrap();
        // Force Windows view via port directly for deterministic CI on any OS.
        let st_view =
            eluslot_host::status_view(root.deploy_port(), DeployPlatform::Windows).unwrap();
        let st = DeployStatusDto::from(&st_view);
        assert!(st.supported);
        assert!(!st.elevated_qn_auto);
        let check_view =
            eluslot_host::check_view(root.deploy_port(), DeployPlatform::Windows).unwrap();
        let check = DeployCheckDto::from(&check_view);
        assert!(check.needs_manual_elevated);
        let arts: Vec<_> =
            eluslot_host::list_artifact_views(root.deploy_port(), DeployPlatform::Windows)
                .unwrap()
                .iter()
                .map(DeployArtifactDto::from)
                .collect();
        assert!(!arts.is_empty());
    }

    #[test]
    fn deploy_write_and_shell_not_allowlisted() {
        assert!(is_allowed("deploy_status"));
        assert!(is_allowed("deploy_check"));
        assert!(is_allowed("list_artifacts"));
        assert!(!is_allowed("deploy_install"));
        assert!(!is_allowed("deploy_msiexec"));
        assert!(!is_allowed("deploy_qn"));
        assert!(!is_allowed("shell_execute"));
        let _ = boxed_deploy_fake();
    }

    #[test]
    fn deploy_unsupported_is_observable_not_panic() {
        let root = CompositionRoot::boot_fake().unwrap();
        let v = eluslot_host::status_view(root.deploy_port(), DeployPlatform::MacOs).unwrap();
        assert!(!v.supported);
        assert!(!v.message.is_empty());
        let c = eluslot_host::check_view(root.deploy_port(), DeployPlatform::MacOs).unwrap();
        assert_eq!(c.status, "unsupported");
    }
}

#[cfg(test)]
mod wire_root_tests {
    use super::*;

    #[test]
    fn unbound_project_root_is_clear_error() {
        let s = HostSettings::defaults();
        let err = resolve_bound_project_root(None, &s).unwrap_err();
        assert!(err.contains("not bound"), "{err}");
    }

    #[test]
    fn rejects_hardcoded_demo_root() {
        let mut s = HostSettings::defaults();
        s.project_root = "/demo/root".into();
        let err = resolve_bound_project_root(None, &s).unwrap_err();
        assert!(err.contains("/demo/root"), "{err}");
        let err2 =
            resolve_bound_project_root(Some("/demo/root"), &HostSettings::defaults()).unwrap_err();
        assert!(err2.contains("/demo/root"), "{err2}");
    }

    #[test]
    fn settings_project_root_used_when_arg_empty() {
        let mut s = HostSettings::defaults();
        s.project_root = "/work/real".into();
        assert_eq!(resolve_bound_project_root(None, &s).unwrap(), "/work/real");
        assert_eq!(
            resolve_bound_project_root(Some("  "), &s).unwrap(),
            "/work/real"
        );
        assert_eq!(
            resolve_bound_project_root(Some("/explicit"), &s).unwrap(),
            "/explicit"
        );
    }

    #[test]
    fn board_path_resolves_under_project_root() {
        let joined = resolve_board_path_under_root("/work/repo", "docs/PROJECT-BOARD.html");
        assert!(
            joined
                .replace('\\', "/")
                .ends_with("/work/repo/docs/PROJECT-BOARD.html"),
            "{joined}"
        );
        let abs = if cfg!(windows) {
            resolve_board_path_under_root(r"C:\work", r"D:\boards\board.html")
        } else {
            resolve_board_path_under_root("/work", "/abs/board.html")
        };
        assert!(
            abs.contains("board.html"),
            "absolute path should pass through: {abs}"
        );
    }

    #[test]
    fn resolve_repo_uses_settings_root() {
        let mut s = HostSettings::defaults();
        s.project_root = "/git/repo".into();
        assert_eq!(resolve_repo(None, &s).unwrap(), "/git/repo");
        assert_eq!(resolve_repo(Some("/other".into()), &s).unwrap(), "/other");
    }
}

#[cfg(test)]
mod wire_agent_tests {
    use super::*;
    use eluslot_adapters::fake::FakeFileSystem;

    /// BDD-PD-WIRE-AGENT-01: DryRun always passes Live gate.
    #[test]
    fn dry_run_skips_live_gate() {
        let s = HostSettings::defaults();
        let fs = FakeFileSystem::new();
        preflight_live_agent_dispatch(&s, &fs, true, ProviderDto::Cli).expect("DryRun ok");
        preflight_live_agent_dispatch(&s, &fs, true, ProviderDto::Mcp).expect("DryRun mcp ok");
    }

    /// BDD-PD-WIRE-AGENT-01: Live + !agent_active → readable 未核准.
    #[test]
    fn live_unapproved_is_readable_reject() {
        let s = HostSettings::defaults();
        assert!(!s.agent_active);
        let fs = FakeFileSystem::new();
        let err = preflight_live_agent_dispatch(&s, &fs, false, ProviderDto::Mcp).unwrap_err();
        assert!(err.contains("Live 未核准"), "{err}");
        assert!(err.contains("start_run"), "{err}");
        assert!(!err.to_lowercase().contains("secret_token"));
    }

    /// BDD-PD-WIRE-AGENT-01: Live CLI + active + invalid CLI path → readable 路徑無效.
    #[test]
    fn live_invalid_cli_path_is_readable_reject() {
        let mut s = HostSettings::defaults();
        s.agent_active = true;
        s.agent.cli.claude.path = "/no/such/cli-tool".into();
        s.agent.mcp.endpoint = "stdio://local-ok".into();
        let fs = FakeFileSystem::new();
        let err = preflight_live_agent_dispatch(&s, &fs, false, ProviderDto::Cli).unwrap_err();
        assert!(err.contains("路徑無效"), "{err}");
        assert!(err.contains("CLI"), "{err}");
        assert!(err.contains("秘密不進投影"), "{err}");
    }

    /// BDD-PD-REMAIN-LIVE-MCP-01: Live MCP + forbidden :8788 → NOT RUN／路徑無效.
    #[test]
    fn live_forbidden_mcp_endpoint_is_readable_reject() {
        let mut s = HostSettings::defaults();
        s.agent_active = true;
        s.agent.cli.claude.path = "/bin/claude".into();
        s.agent.mcp.endpoint = "http://127.0.0.1:8788/sse".into();
        let fs = FakeFileSystem::new();
        fs.seed("/bin/claude", b"x");
        let err = preflight_live_agent_dispatch(&s, &fs, false, ProviderDto::Mcp).unwrap_err();
        assert!(err.contains("路徑無效") || err.contains("NOT RUN"), "{err}");
        assert!(err.contains("MCP"), "{err}");
        assert!(err.contains("8788") || err.contains("禁"), "{err}");
    }

    /// BDD-PD-REMAIN-LIVE-MCP-01: Live MCP ignores invalid CLI (provider-scoped gate).
    #[test]
    fn live_mcp_preflight_skips_cli_path() {
        let mut s = HostSettings::defaults();
        s.agent_active = true;
        s.agent.cli.claude.path = "/no/such/cli-tool".into();
        s.agent.mcp.endpoint = "http://127.0.0.1:3920/sse".into();
        let fs = FakeFileSystem::new();
        preflight_live_agent_dispatch(&s, &fs, false, ProviderDto::Mcp)
            .expect("MCP Live must not require CLI path");
    }

    /// BDD-PD-WIRE-AGENT-01: settings projection never carries secret_token.
    #[test]
    fn settings_dto_omits_secret_values() {
        let mut s = HostSettings::defaults();
        s.agent.mcp.secret_token = Some("super-secret-token".into());
        let dto = SettingsDto::from(&s);
        let json = serde_json::to_string(&dto).unwrap();
        assert!(!json.contains("super-secret-token"));
        assert!(!json.contains("secret_token"));
        assert!(dto.agent_mcp.has_secret);
    }

    #[test]
    fn live_approved_valid_paths_pass_preflight() {
        let mut s = HostSettings::defaults();
        s.agent_active = true;
        s.agent.cli.claude.path = "/bin/claude".into();
        s.agent.mcp.endpoint = "stdio://local-agent".into();
        let fs = FakeFileSystem::new();
        fs.seed("/bin/claude", b"x");
        preflight_live_agent_dispatch(&s, &fs, false, ProviderDto::Cli)
            .expect("Live CLI preflight ok");
        preflight_live_agent_dispatch(&s, &fs, false, ProviderDto::Mcp)
            .expect("Live MCP preflight ok");
    }
}

#[cfg(test)]
mod file_save_tests {
    use super::*;

    /// BDD-PD-REMAIN-FILE-SAVE-01: merge persists board_path／project_root into settings.
    #[test]
    fn merge_persists_settings_and_board_binding() {
        let cur = HostSettings::defaults();
        let next = merge_file_save_settings(
            &cur,
            Some("dark".into()),
            Some("zh-TW".into()),
            Some("docs/PROJECT-BOARD.html".into()),
            Some("/work/repo".into()),
        )
        .expect("merge ok");
        assert_eq!(next.ui_theme, "dark");
        assert_eq!(next.locale, "zh-TW");
        assert_eq!(next.board_path, "docs/PROJECT-BOARD.html");
        assert_eq!(next.project_root, "/work/repo");
    }

    /// BDD: no arbitrary path — only known fields; flush-no-op keeps defaults.
    #[test]
    fn merge_none_fields_is_flush_only() {
        let mut cur = HostSettings::defaults();
        cur.project_root = "/bound".into();
        cur.board_path = "docs/PROJECT-BOARD.html".into();
        let next = merge_file_save_settings(&cur, None, None, None, None).expect("flush");
        assert_eq!(next.project_root, "/bound");
        assert_eq!(next.board_path, "docs/PROJECT-BOARD.html");
    }

    #[test]
    fn rejects_demo_root_and_http_board() {
        let cur = HostSettings::defaults();
        let err = merge_file_save_settings(&cur, None, None, None, Some("/demo/root".into()))
            .unwrap_err();
        assert!(err.contains("/demo/root"), "{err}");
        let err2 = merge_file_save_settings(
            &cur,
            None,
            None,
            Some("http://127.0.0.1:8788/board".into()),
            None,
        )
        .unwrap_err();
        assert!(err2.contains("8788") || err2.contains("http"), "{err2}");
    }

    /// Contract: FileSaveResult always reports board_write_back=false + host-settings kind.
    #[test]
    fn file_save_result_never_board_write_back() {
        let dto = SettingsDto::from(&HostSettings::defaults());
        let r = FileSaveResult {
            status: "ok".into(),
            board_write_back: false,
            persisted_kind: "host-settings".into(),
            settings: dto,
            message: None,
        };
        assert!(!r.board_write_back);
        assert_eq!(r.persisted_kind, "host-settings");
        assert_ne!(r.persisted_kind, "PROJECT-BOARD.html");
    }
}

/// PD-BOARD-LIVE-JSON-FIX-03 (06-tdd.md §4.3, PREPROD-05): the value saved for a
/// board path — boundaries of 03 §4「存回設定的值」(#152 review N-4) and the `..`
/// rule (02-17, #152 review N-1). Kept apart from `board_live_json_ipc_tests` so it
/// does not touch the lines FIX-02's patch appends to.
#[cfg(test)]
mod board_path_for_settings_tests {
    use std::sync::Mutex;

    use super::*;
    use eluslot_host::CompositionRoot;

    /// 02-16 boundaries (N-4). Protective: Green on main `19c39405`.
    #[test]
    fn s_board_live_json_02_16_board_path_for_settings_boundaries() {
        // (project_root, full path read, value to save)
        let cases = [
            // root written with a trailing separator
            ("/work/repo/", "/work/repo/docs/board.json", "docs/board.json"),
            (r"D:\work\repo\", r"D:\work\repo\docs\board.json", "docs/board.json"),
            // sibling folder sharing the root as a string prefix
            ("/work/repo", "/work/repo2/docs/board.json", "/work/repo2/docs/board.json"),
            (r"D:\work\repo", r"D:\work\repo2\docs\board.json", r"D:\work\repo2\docs\board.json"),
            // UNC root
            (r"\\server\share\repo", r"\\server\share\repo\docs\board.json", "docs/board.json"),
            (r"\\server\share\repo", r"\\server\share\repo2\board.json", r"\\server\share\repo2\board.json"),
            // the path is the root itself: nothing under it
            ("/work/repo", "/work/repo", "/work/repo"),
            ("/work/repo", "/work/repo/", "/work/repo/"),
            // "/" or an empty root is not a project folder: keep the full path
            ("/", "/docs/board.json", "/docs/board.json"),
            ("", "/docs/board.json", "/docs/board.json"),
            // Windows rule (03 §4, N-2 known limitation): case and separators ignored
            ("D:/Work/Repo", r"d:\work\repo\docs\board.json", "docs/board.json"),
            // root and path each mixing `\` and `/`
            ("D:/work/repo/", r"D:\work\repo/docs\board.json", "docs/board.json"),
            // `\\?\` on both sides, or on one side only (string rule: one side only is not under)
            (r"\\?\D:\work\repo", r"\\?\D:\work\repo\docs\board.json", "docs/board.json"),
            (r"\\?\D:\work\repo", r"D:\work\repo\docs\board.json", r"D:\work\repo\docs\board.json"),
            (r"D:\work\repo", r"\\?\D:\work\repo\docs\board.json", r"\\?\D:\work\repo\docs\board.json"),
            // drive root as the project root
            (r"D:\", r"D:\docs\board.json", "docs/board.json"),
            // non-ASCII; lowercasing `İ` changes its byte length: no panic
            ("/work/İ", "/work/İ/docs/board.json", "docs/board.json"),
            ("/work/İ", "/work/i̇/docs/board.json", "/work/i̇/docs/board.json"),
            ("/work/ab", "/work/aaİ/board.json", "/work/aaİ/board.json"),
        ];
        for (root, full, expected) in cases {
            assert_eq!(
                board_path_for_settings(root, full),
                expected,
                "{root:?} + {full:?} 要存的值"
            );
        }
    }

    /// 02-17 (#152 review N-1, PREPROD-05 review B-2): after the root, an empty
    /// first segment (a separator right after the root) or a `..` segment may leave
    /// the root, so the full path is saved; it must not follow the next bound project.
    #[test]
    fn s_board_live_json_02_17_parent_segment_keeps_full_path() {
        let full_kept = [
            ("/work/repo", "/work/repo/../other/board.json"),
            (r"D:\work\repo", r"D:\work\repo\..\other\board.json"),
            (r"D:\work\repo", r"D:\work\repo\../other/board.json"),
            ("/work/repo", "/work/repo/docs/../../other/board.json"),
            ("/work/repo", "/work/repo/docs/../board.json"),
            ("/work/repo", "/work/repo/docs/.."),
            (r"\\server\share\repo", r"\\server\share\repo\..\other\board.json"),
            // a separator right after the root: the first segment is empty
            (r"D:\work\repo", r"D:\work\repo\\docs\board.json"),
            ("/work/repo", "/work/repo//docs/board.json"),
            (r"D:\work\repo\\", r"D:\work\repo\\docs\board.json"),
        ];
        for (root, full) in full_kept {
            assert_eq!(
                board_path_for_settings(root, full),
                full,
                "{root:?} + {full:?}：第一段是空的或含 `..` 片段，要存完整路徑"
            );
        }
        // Names that only contain dots are not `..` segments: still relative.
        let relative = [
            ("/work/repo", "/work/repo/..data/board.json", "..data/board.json"),
            ("/work/repo", "/work/repo/docs/a..b.json", "docs/a..b.json"),
            ("/work/repo", "/work/repo/docs/.../board.json", "docs/.../board.json"),
            ("/work/repo", "/work/repo/./docs/board.json", "./docs/board.json"),
            // an empty segment in the middle points at the same file: still relative
            ("/work/repo", "/work/repo/docs//board.json", "docs//board.json"),
        ];
        for (root, full, expected) in relative {
            assert_eq!(
                board_path_for_settings(root, full),
                expected,
                "{root:?} + {full:?}：不是 `..` 片段、第一段也不是空的，照舊存相對路徑"
            );
        }
    }

    fn board_one() -> String {
        r#"{"version": 1, "updatedAt": "2026-11-29T10:00:00+08:00", "items": [{"id": "T-1", "title": "Task 1", "light": "Green"}]}"#
            .to_string()
    }

    /// 02-17 through the IPC body: the request or saved path has `..`, or a
    /// separator right after the root.
    #[test]
    fn s_board_live_json_02_17_parent_segment_path_is_saved_in_full() {
        let proj = if cfg!(windows) { r"D:\work\repo" } else { "/work/repo" };
        let rel_req = resolve_board_path_under_root(proj, "../other/board.json");
        let full_slash = format!("{proj}/../other/board.json");
        let full_back = format!(r"{proj}\..\other\board.json");
        let dot_name = format!("{proj}/..data/board.json");
        let double_sep = if cfg!(windows) {
            format!(r"{proj}\\docs\board.json")
        } else {
            format!("{proj}//docs/board.json")
        };
        // (saved, request path, board file that exists, value in settings afterwards)
        let cases: Vec<(&str, Option<&str>, &str, &str)> = vec![
            ("", Some("../other/board.json"), &rel_req, &rel_req),
            // the value #152 saved before FIX-03
            ("../other/board.json", None, &rel_req, &rel_req),
            ("", Some(&full_slash), &full_slash, &full_slash),
            ("", Some(&full_back), &full_back, &full_back),
            // a separator right after the root (empty first segment)
            ("", Some(&double_sep), &double_sep, &double_sep),
            // protective: a name with dots is not a `..` segment
            ("", Some(&dot_name), &dot_name, "..data/board.json"),
        ];
        for (saved, request, file, expected) in cases {
            let mut root = CompositionRoot::boot_fake().unwrap();
            let mut s = root.host_settings().clone();
            s.project_root = proj.into();
            s.board_path = saved.into();
            root.set_host_settings(s).unwrap();
            root.fs().write_atomic(file, board_one().as_bytes()).unwrap();
            let d = Mutex::new(DispatchHost::new());
            let r = load_local_board_core(
                &d,
                &mut root,
                LoadLocalBoardArgs {
                    path: request.map(str::to_string),
                    project_root: None,
                    persist_path: true,
                },
            )
            .expect("command body never returns Err for load outcomes");
            assert_eq!(r.status, "ok", "{saved:?}／{request:?}: {:?}", r.message);
            assert_eq!(r.board.tasks.len(), 1);
            assert_eq!(
                root.host_settings().board_path.replace('\\', "/"),
                expected.replace('\\', "/"),
                "{saved:?}／{request:?}：含 `..` 片段的路徑要存完整路徑，不跟著下一個專案走"
            );
        }
    }
}

/// S-BOARD-LIVE-JSON-01／-02 — `load_local_board` behaviour through the IPC body
/// (TDD packet 06-tdd.md §4). Fake ports only; no OS, no network.
#[cfg(test)]
mod board_live_json_ipc_tests {
    use std::sync::Mutex;

    use super::*;
    use eluslot_host::CompositionRoot;

    const ROOT: &str = "/work/repo";

    fn board_with(n: usize) -> String {
        let items: Vec<String> = (1..=n)
            .map(|i| format!(r#"{{"id": "T-{i}", "title": "Task {i}", "light": "Green"}}"#))
            .collect();
        format!(
            r#"{{"version": 1, "updatedAt": "2026-11-29T10:00:00+08:00", "items": [{}]}}"#,
            items.join(",")
        )
    }

    fn norm(p: &str) -> String {
        p.replace('\\', "/")
    }

    /// Bound fake root with `saved` board_path and the given files seeded (root-relative).
    fn setup(saved: &str, files: &[(&str, String)]) -> (Mutex<DispatchHost>, CompositionRoot) {
        let mut root = CompositionRoot::boot_fake().unwrap();
        let mut s = root.host_settings().clone();
        s.project_root = ROOT.into();
        s.board_path = saved.into();
        root.set_host_settings(s).unwrap();
        for (rel, content) in files {
            let full = if rel.starts_with('/') || rel.contains(':') {
                rel.to_string()
            } else {
                format!("{ROOT}/{rel}")
            };
            root.fs().write_atomic(&full, content.as_bytes()).unwrap();
        }
        (Mutex::new(DispatchHost::new()), root)
    }

    fn load(
        d: &Mutex<DispatchHost>,
        root: &mut CompositionRoot,
        path: Option<&str>,
        persist: bool,
    ) -> LoadLocalBoardResult {
        load_local_board_core(
            d,
            root,
            LoadLocalBoardArgs {
                path: path.map(str::to_string),
                project_root: None,
                persist_path: persist,
            },
        )
        .expect("command body never returns Err for load outcomes")
    }

    #[test]
    fn s_board_live_json_01_1_ok_message_counts_cards_and_data_time() {
        let (d, mut root) = setup("", &[("docs/board.json", board_with(3))]);
        let r = load(&d, &mut root, None, false);
        assert_eq!(r.status, "ok", "{:?}", r.message);
        assert_eq!(r.board.tasks.len(), 3);
        assert_eq!(
            r.message.as_deref(),
            Some("已載入 3 張卡（資料時間 2026-11-29T10:00:00+08:00）")
        );
    }

    #[test]
    fn s_board_live_json_01_4_empty_board_status_and_message() {
        let (d, mut root) = setup("", &[("docs/board.json", r#"{"version": 1, "items": []}"#.into())]);
        let r = load(&d, &mut root, None, false);
        assert_eq!(r.status, "empty", "{:?}", r.message);
        assert_eq!(r.message, Some(format!("看板沒有卡片：{}", r.path)));
        assert!(norm(&r.path).ends_with("/work/repo/docs/board.json"), "{}", r.path);
    }

    #[test]
    fn s_board_live_json_01_5_missing_file_error_message_and_no_cards() {
        let (d, mut root) = setup("", &[]);
        let r = load(&d, &mut root, None, false);
        assert_eq!(r.status, "error");
        assert_eq!(r.message, Some(format!("找不到看板檔案：{}", r.path)));
        assert!(norm(&r.path).ends_with("/work/repo/docs/board.json"), "{}", r.path);
        assert!(r.board.tasks.is_empty());
    }

    #[test]
    fn s_board_live_json_01_7_format_mismatch_message_has_no_prefix() {
        let old = r#"{"asOf": "2026-11-01", "tasks": [{"id": "T-1"}]}"#.to_string();
        let (d, mut root) = setup("", &[("docs/board.json", old)]);
        let r = load(&d, &mut root, None, false);
        assert_eq!(r.status, "error", "{:?}", r.message);
        assert_eq!(
            r.message,
            Some(format!(
                "看板檔案格式不符（需要 docs/board.json 格式，缺少 items）：{}",
                r.path
            ))
        );
        assert!(r.board.tasks.is_empty());
    }

    #[test]
    fn s_board_live_json_01_9_result_reports_no_write_back() {
        let (d, mut root) = setup("", &[("docs/board.json", board_with(1))]);
        let before = root.fs().read("/work/repo/docs/board.json").unwrap();
        let r = load(&d, &mut root, None, false);
        assert_eq!(r.status, "ok", "{:?}", r.message);
        assert!(!r.write_back);
        assert_eq!(root.fs().read("/work/repo/docs/board.json").unwrap(), before);
    }

    #[test]
    fn s_board_live_json_02_1_no_saved_path_reads_board_json() {
        let (d, mut root) = setup("", &[("docs/board.json", board_with(1))]);
        let r = load(&d, &mut root, None, false);
        assert!(norm(&r.path).ends_with("/work/repo/docs/board.json"), "{}", r.path);
        assert_eq!(r.status, "ok", "{:?}", r.message);
    }

    #[test]
    fn s_board_live_json_02_2_old_default_saved_path_switches() {
        for saved in [
            "docs/PROJECT-BOARD.html",
            "  docs/PROJECT-BOARD.html  ",
            r"docs\PROJECT-BOARD.html",
            "DOCS/project-board.HTML",
            "/work/repo/docs/PROJECT-BOARD.html",
            r"\work\repo\docs\PROJECT-BOARD.html",
        ] {
            let (d, mut root) = setup(saved, &[("docs/board.json", board_with(1))]);
            let r = load(&d, &mut root, None, false);
            assert!(
                norm(&r.path).ends_with("/work/repo/docs/board.json"),
                "{saved:?} → {}",
                r.path
            );
            assert_eq!(r.status, "ok", "{saved:?}: {:?}", r.message);
        }
    }

    #[test]
    fn s_board_live_json_02_3_old_default_request_path_switches() {
        let (d, mut root) = setup("", &[("docs/board.json", board_with(1))]);
        let r = load(&d, &mut root, Some("docs/PROJECT-BOARD.html"), false);
        assert!(norm(&r.path).ends_with("/work/repo/docs/board.json"), "{}", r.path);
    }

    #[test]
    fn s_board_live_json_02_4_custom_saved_path_kept() {
        let other_abs = if cfg!(windows) {
            r"D:\other_root\docs\PROJECT-BOARD.html"
        } else {
            "/other_root/docs/PROJECT-BOARD.html"
        };
        for (saved, read_suffix) in [
            ("boards/team.json", "/work/repo/boards/team.json".to_string()),
            ("docs/PROJECT-BOARD.json", "/work/repo/docs/PROJECT-BOARD.json".to_string()),
            (
                "other/docs/PROJECT-BOARD.html",
                "/work/repo/other/docs/PROJECT-BOARD.html".to_string(),
            ),
            (other_abs, norm(other_abs)),
        ] {
            let (d, mut root) = setup(saved, &[]);
            let r = load(&d, &mut root, None, false);
            assert!(norm(&r.path).ends_with(&read_suffix), "{saved:?} → {}", r.path);
        }
    }

    #[test]
    fn s_board_live_json_02_5_success_persists_new_path() {
        let (d, mut root) = setup(
            "/work/repo/docs/PROJECT-BOARD.html",
            &[("docs/board.json", board_with(1))],
        );
        let r = load(&d, &mut root, None, true);
        assert_eq!(r.status, "ok", "{:?}", r.message);
        // 2026-12-03 (PREPROD-04): 02-5 only asks where the saved value points to.
        // How it is written (relative to the project root) is 02-16.
        let saved = norm(&resolve_board_path_under_root(ROOT, &root.host_settings().board_path));
        assert!(saved.ends_with("/work/repo/docs/board.json"), "{saved}");
    }

    #[test]
    fn s_board_live_json_02_6_failed_load_keeps_saved_path() {
        let (d, mut root) = setup("boards/missing.json", &[]);
        let r = load(&d, &mut root, None, true);
        assert_eq!(r.status, "error");
        assert_eq!(root.host_settings().board_path, "boards/missing.json");
    }

    #[test]
    fn s_board_live_json_02_8_ipc_default_is_board_json() {
        let p = norm(&resolve_board_path_under_root(ROOT, ""));
        assert!(p.ends_with("/work/repo/docs/board.json"), "{p}");
    }

    /// 02-13: settings store whose writes fail (locked／read-only `host-settings.json`).
    /// Reads go to the original fake FS, so the board file is still readable.
    struct WriteFailingFs(Box<dyn eluslot_ports::FileSystemPort>);

    impl eluslot_ports::FileSystemPort for WriteFailingFs {
        fn exists(&self, p: &str) -> Result<bool, eluslot_ports::PortError> {
            self.0.exists(p)
        }
        fn read_to_string(&self, p: &str) -> Result<String, eluslot_ports::PortError> {
            self.0.read_to_string(p)
        }
        fn read(&self, p: &str) -> Result<Vec<u8>, eluslot_ports::PortError> {
            self.0.read(p)
        }
        fn write_atomic(&self, _p: &str, _c: &[u8]) -> Result<(), eluslot_ports::PortError> {
            Err(eluslot_ports::PortError::Io("disk locked".into()))
        }
        fn create_dir_all(&self, p: &str) -> Result<(), eluslot_ports::PortError> {
            self.0.create_dir_all(p)
        }
        fn is_file(&self, p: &str) -> Result<bool, eluslot_ports::PortError> {
            self.0.is_file(p)
        }
        fn remove_file(&self, p: &str) -> Result<(), eluslot_ports::PortError> {
            self.0.remove_file(p)
        }
    }

    /// Bound root like [`setup`], then every settings write fails from here on.
    fn setup_write_failing(saved: &str, files: &[(&str, String)]) -> (Mutex<DispatchHost>, CompositionRoot) {
        let (d, mut root) = setup(saved, files);
        let inner = std::mem::replace(
            &mut root.ports.fs,
            Box::new(eluslot_adapters::FakeFileSystem::new()),
        );
        root.ports.fs = Box::new(WriteFailingFs(inner));
        (d, root)
    }

    const PERSIST_WARN: &str = "；看板路徑沒有存回設定：";

    #[test]
    fn s_board_live_json_02_13_persist_failure_still_returns_board() {
        let (d, mut root) =
            setup_write_failing("docs/PROJECT-BOARD.html", &[("docs/board.json", board_with(3))]);
        let r = load(&d, &mut root, None, true);
        assert_eq!(r.status, "ok", "{:?}", r.message);
        assert_eq!(r.board.tasks.len(), 3, "看板要照常回傳");
        assert!(norm(&r.path).ends_with("/work/repo/docs/board.json"), "{}", r.path);
        let msg = r.message.unwrap_or_default();
        let head = format!("已載入 3 張卡（資料時間 2026-11-29T10:00:00+08:00）{PERSIST_WARN}");
        assert!(msg.starts_with(&head), "message 要是 S2 原文接上存檔警告，實際是：{msg}");
        assert!(msg.contains("disk locked"), "警告要帶寫入失敗的原因，實際是：{msg}");
    }

    #[test]
    fn s_board_live_json_02_13_persist_failure_empty_board_still_returns() {
        let (d, mut root) = setup_write_failing(
            "docs/PROJECT-BOARD.html",
            &[("docs/board.json", r#"{"version": 1, "items": []}"#.into())],
        );
        let r = load(&d, &mut root, None, true);
        assert_eq!(r.status, "empty", "{:?}", r.message);
        let msg = r.message.clone().unwrap_or_default();
        let head = format!("看板沒有卡片：{}{PERSIST_WARN}", r.path);
        assert!(msg.starts_with(&head), "message 要是 S3 原文接上存檔警告，實際是：{msg}");
        assert!(msg.contains("disk locked"), "警告要帶寫入失敗的原因，實際是：{msg}");
    }

    // ── PD-BOARD-LIVE-JSON-FIX-01 (06-tdd.md §4.1, PREPROD-04) ──────────────────

    /// Fake root bound at `proj` (a truly absolute path on every OS) with `saved`
    /// as the board path; `files` are full paths.
    fn setup_at(proj: &str, saved: &str, files: &[(&str, String)]) -> (Mutex<DispatchHost>, CompositionRoot) {
        let mut root = CompositionRoot::boot_fake().unwrap();
        let mut s = root.host_settings().clone();
        s.project_root = proj.into();
        s.board_path = saved.into();
        root.set_host_settings(s).unwrap();
        for (full, content) in files {
            root.fs().write_atomic(full, content.as_bytes()).unwrap();
        }
        (Mutex::new(DispatchHost::new()), root)
    }

    /// 02-16 (review B-1 of BOOT-01): the saved value is relative to the project
    /// root when the board is under it, and the full path otherwise (a custom
    /// path in another folder).
    #[test]
    fn s_board_live_json_02_16_persisted_path_is_relative_to_project_root() {
        let (proj, other_abs) = if cfg!(windows) {
            (r"D:\work\repo", r"D:\other_root\boards\team.json")
        } else {
            ("/work/repo", "/other_root/boards/team.json")
        };
        let board = resolve_board_path_under_root(proj, "docs/board.json");
        let team = resolve_board_path_under_root(proj, "boards/team.json");
        let old_backslash = format!(r"{proj}\docs\PROJECT-BOARD.html");
        let old_slash = format!("{proj}/docs/PROJECT-BOARD.html");
        // (saved, request path, board file that exists, value in settings afterwards)
        let cases: Vec<(&str, Option<&str>, &str, &str)> = vec![
            ("", None, &board, "docs/board.json"),
            (&old_backslash, None, &board, "docs/board.json"),
            ("", Some(&old_slash), &board, "docs/board.json"),
            // the value #144 left in settings: the full path under this root
            (&board, None, &board, "docs/board.json"),
            (&team, None, &team, "boards/team.json"),
            // a custom path outside the root stays a full path
            ("", Some(other_abs), other_abs, other_abs),
        ];
        for (saved, request, file, expected) in cases {
            let (d, mut root) = setup_at(proj, saved, &[(file, board_with(1))]);
            let r = load(&d, &mut root, request, true);
            assert_eq!(r.status, "ok", "{saved:?}／{request:?}: {:?}", r.message);
            assert_eq!(
                norm(&root.host_settings().board_path),
                norm(expected),
                "{saved:?}／{request:?} 存回的路徑"
            );
        }
    }

    /// 02-15 (review N-2): when the value to save equals the saved one, the
    /// settings file is not written at all, so a locked file gives no warning.
    #[test]
    fn s_board_live_json_02_15_unchanged_path_does_not_rewrite_settings() {
        for saved in ["docs/board.json", r"docs\board.json"] {
            let (d, mut root) = setup_write_failing(saved, &[("docs/board.json", board_with(3))]);
            let r = load(&d, &mut root, None, true);
            assert_eq!(r.status, "ok", "{saved:?}: {:?}", r.message);
            assert_eq!(r.board.tasks.len(), 3);
            assert_eq!(
                r.message.as_deref(),
                Some("已載入 3 張卡（資料時間 2026-11-29T10:00:00+08:00）"),
                "{saved:?}：路徑沒變就不寫設定檔，不會有存檔警告"
            );
            assert_eq!(root.host_settings().board_path, saved);
        }
    }

    // ── PD-BOARD-LIVE-JSON-FIX-02 (06-tdd.md §4.2, PREPROD-04) ──────────────────

    /// 02-14 (review B-1 of BOOT-01): bind A, restart, OPEN switches to B. The
    /// path #144 saved for A, or the one the UI path box still carries, must not
    /// load A's board inside B.
    #[test]
    fn s_board_live_json_02_14_switching_project_reads_new_project_board() {
        let (a, b) = if cfg!(windows) {
            (r"D:\work\repo_a", r"D:\work\repo_b")
        } else {
            ("/work/repo_a", "/work/repo_b")
        };
        let a_board = resolve_board_path_under_root(a, "docs/board.json");
        let b_board = resolve_board_path_under_root(b, "docs/board.json");
        let a_backslash = format!(r"{a}\docs\board.json");
        // (saved board path, request path) right after the bound root became B
        let cases: Vec<(&str, Option<&str>)> = vec![
            ("docs/board.json", None),
            ("docs/board.json", Some("docs/board.json")),
            (&a_board, None),
            (&a_backslash, None),
            ("", Some(&a_board)),
            (&a_board, Some(&a_board)),
        ];
        for (saved, request) in cases {
            let (d, mut root) =
                setup_at(b, saved, &[(&a_board, board_with(5)), (&b_board, board_with(2))]);
            let r = load(&d, &mut root, request, true);
            assert_eq!(r.status, "ok", "{saved:?}／{request:?}: {:?}", r.message);
            assert_eq!(r.board.tasks.len(), 2, "{saved:?}／{request:?}：要載入 B 的看板，不是 A 的");
            assert_eq!(norm(&r.path), norm(&b_board), "{saved:?}／{request:?}");
            assert_eq!(
                r.message.as_deref(),
                Some("已載入 2 張卡（資料時間 2026-11-29T10:00:00+08:00）"),
                "{saved:?}／{request:?}"
            );
            assert_eq!(
                norm(&root.host_settings().board_path),
                "docs/board.json",
                "{saved:?}／{request:?}：存回的是相對路徑，不再是 A 的完整路徑"
            );
        }
    }

    // ── PD-BOARD-LIVE-JSON-FIX-04 (06-tdd.md §4.4, PREPROD-06; #156 review N-1) ──

    /// 03-1: a custom full path under the project root, written differently from
    /// the root, is read as it is — not switched to the root's docs/board.json.
    #[test]
    fn s_board_live_json_03_1_custom_path_under_root_is_read_through_ipc() {
        // (project_root, saved custom path, value in settings afterwards)
        let cases: Vec<(&str, &str, &str)> = if cfg!(windows) {
            vec![
                // non-ASCII case: the same folder on NTFS
                (r"D:\work\Ä", r"D:\work\ä\sub\docs\board.json", "sub/docs/board.json"),
                // a `.` segment: 02-16 compares strings, so the full path is saved
                (r"D:\work\repo", r"D:\work\.\repo\sub\docs\board.json", r"D:\work\.\repo\sub\docs\board.json"),
            ]
        } else {
            vec![
                ("/work/Ä", "/work/ä/sub/docs/board.json", "sub/docs/board.json"),
                ("/work/repo", "/work/./repo/sub/docs/board.json", "/work/./repo/sub/docs/board.json"),
            ]
        };
        for (proj, saved, expected) in cases {
            let own = resolve_board_path_under_root(proj, "docs/board.json");
            let (d, mut root) = setup_at(proj, saved, &[(&own, board_with(1)), (saved, board_with(2))]);
            let r = load(&d, &mut root, None, true);
            assert_eq!(r.status, "ok", "{proj:?}／{saved:?}: {:?}", r.message);
            assert_eq!(
                r.board.tasks.len(),
                2,
                "{proj:?}／{saved:?}：要讀自訂的看板，不是根目錄的 docs/board.json"
            );
            assert_eq!(norm(&r.path), norm(saved), "{proj:?}／{saved:?}");
            assert_eq!(
                r.message.as_deref(),
                Some("已載入 2 張卡（資料時間 2026-11-29T10:00:00+08:00）"),
                "{proj:?}／{saved:?}"
            );
            assert_eq!(
                norm(&root.host_settings().board_path),
                norm(expected),
                "{proj:?}／{saved:?} 存回的路徑"
            );
        }
    }
}

/// PD-SETTINGS-AGENT-PATHS-01: who may save the paths of the tools, and which paths.
#[cfg(test)]
mod agent_paths_tests {
    use super::*;
    use crate::tool_path::test_folder::TempFolder;
    use serde_json::json;

    const COMMAND: &str = "host_set_agent_settings";
    const TOOLS: [(&str, &str); 4] = [
        ("claude", "Claude"),
        ("cursor-agent", "Cursor Agent"),
        ("codex", "Codex"),
        ("antigravity", "Antigravity"),
    ];

    pub(super) fn main_window() -> Caller {
        Caller {
            label: "main".into(),
            scheme: "http".into(),
            host: "tauri.localhost".into(),
            port: None,
        }
    }

    /// What the settings page sends: everything as it is, except `change`.
    pub(super) fn args(root: &CompositionRoot, change: serde_json::Value) -> SetAgentSettingsArgs {
        let now = serde_json::to_value(SettingsDto::from(root.host_settings())).unwrap();
        let mut args = now["agent_cli"].as_object().unwrap().clone();
        args.insert("activate".into(), now["agent_active"].clone());
        for key in ["transport", "server_name", "endpoint", "approved_tools"] {
            args.insert(key.into(), now["agent_mcp"][key].clone());
        }
        args.extend(change.as_object().unwrap().clone());
        serde_json::from_value(args.into()).unwrap()
    }

    /// The steps of the command, with one lock for all.
    pub(super) fn store_agent_settings(
        caller: &Caller,
        root: &mut CompositionRoot,
        args: &SetAgentSettingsArgs,
    ) -> Result<SettingsDto, String> {
        match begin_agent_settings(caller, root, args)? {
            AgentSettingsStep::Stored(shown) => Ok(*shown),
            AgentSettingsStep::AskFolder(asked) => {
                let found = FolderChecks::new(root.ports.folders.clone()).ask(&asked.project);
                turn_live_on(root, args, &asked, found)
            }
        }
    }

    fn save(root: &mut CompositionRoot, change: serde_json::Value) -> Result<SettingsDto, String> {
        let args = args(root, change);
        store_agent_settings(&main_window(), root, &args)
    }

    pub(super) fn on_disk(root: &CompositionRoot) -> Vec<u8> {
        let dir = root.ports.path.config_dir(eluslot_host::APP_NAME).unwrap();
        let file = root
            .ports
            .path
            .join(&dir, &[eluslot_host::HOST_SETTINGS_FILE]);
        root.fs().read(&file).unwrap()
    }

    #[test]
    fn a_path_is_saved_alone() {
        let temp = TempFolder::new();
        for key in [
            "claude_path",
            "cursor_agent_path",
            "codex_path",
            "antigravity_path",
        ] {
            let mut root = CompositionRoot::boot_fake().unwrap();
            let mut expected = serde_json::to_value(root.host_settings()).unwrap();
            let program = temp.program(key);
            save(&mut root, json!({ key: program })).unwrap();
            let tool = key.trim_end_matches("_path");
            expected["agent"]["cli"][tool]["path"] = json!(program);
            assert_eq!(
                serde_json::to_value(root.host_settings()).unwrap(),
                expected
            );
            let disk: serde_json::Value = serde_json::from_slice(&on_disk(&root)).unwrap();
            assert_eq!(disk, expected, "{key}");
        }
    }

    #[test]
    fn a_refused_path_changes_nothing_and_says_why() {
        let temp = TempFolder::new();
        let missing = temp.0.join("missing.exe").to_str().unwrap().to_owned();
        let folder = temp.0.to_str().unwrap().to_owned();
        for (key, name) in [
            ("claude_path", "Claude"),
            ("cursor_agent_path", "Cursor Agent"),
            ("codex_path", "Codex"),
            ("antigravity_path", "Antigravity"),
        ] {
            for (path, reason) in [
                ("", "完整路徑"),
                ("other-tool", "完整路徑"),
                (missing.as_str(), "找不到"),
                (folder.as_str(), "不是檔案"),
            ] {
                let mut root = CompositionRoot::boot_fake().unwrap();
                let (memory, disk) = (root.host_settings().clone(), on_disk(&root));
                // Together with a change that would be accepted.
                let error =
                    save(&mut root, json!({ key: path, "server_name": "other" })).unwrap_err();
                assert!(error.starts_with(name), "{error}");
                assert!(error.contains(reason), "{error}");
                assert!(error.contains("沒有儲存"), "{error}");
                assert_eq!(root.host_settings(), &memory);
                assert_eq!(on_disk(&root), disk);
            }
        }
    }

    #[test]
    fn only_the_main_window_may_save() {
        let temp = TempFolder::new();
        let program = temp.program("claude");
        let window = |label: &str, host: &str, port| Caller {
            label: label.into(),
            host: host.into(),
            port,
            ..main_window()
        };
        for caller in [
            window("ui-editor", "tauri.localhost", None),
            window("ui-viewer", "tauri.localhost", None),
            window("", "tauri.localhost", None),
            window("main", "example.com", None),
            window("main", "tauri.localhost", Some(8080)),
        ] {
            let mut root = CompositionRoot::boot_fake().unwrap();
            let before = root.host_settings().clone();
            let args = args(&root, json!({ "claude_path": program }));
            let error = store_agent_settings(&caller, &mut root, &args).unwrap_err();
            assert!(error.contains("只有主視窗"), "{error}");
            assert_eq!(root.host_settings(), &before);
        }
    }

    /// One permission with this command alone, given to the main window alone.
    #[test]
    fn the_command_is_permitted_to_the_main_window_only() {
        let permissions = [
            include_str!("../permissions/host.toml"),
            include_str!("../permissions/dispatch.toml"),
        ]
        .join("\n");
        let with_command: Vec<&str> = permissions
            .split("[[")
            .filter(|part| part.contains(&format!("\"{COMMAND}\"")))
            .collect();
        assert_eq!(with_command.len(), 1, "{with_command:?}");
        assert!(with_command[0].contains(&format!("commands.allow = [\"{COMMAND}\"]")));
        let id = "allow-host-set-agent-settings";
        assert!(with_command[0].contains(&format!("identifier = \"{id}\"")));
        assert_eq!(permissions.matches(id).count(), 1, "in no shared set");

        let mut windows = Vec::new();
        for file in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/capabilities")).unwrap()
        {
            let text = std::fs::read_to_string(file.unwrap().path()).unwrap();
            let capability: serde_json::Value = serde_json::from_str(&text).unwrap();
            if text.contains(id) {
                windows.push(capability["windows"].clone());
            }
        }
        assert_eq!(windows, [json!(["main"])]);
    }

    #[test]
    fn a_page_save_leaves_live_as_it_is() {
        let temp = TempFolder::new();
        let (one, two) = (temp.program("one"), temp.program("two"));
        let mut root = CompositionRoot::boot_fake().unwrap();
        for program in [&one, &two] {
            root.fs().write_atomic(program, b"").unwrap();
        }
        assert!(
            !save(&mut root, json!({ "claude_path": one }))
                .unwrap()
                .agent_active
        );
        assert!(
            save(&mut root, json!({ "activate": true }))
                .unwrap()
                .agent_active
        );
        // PD-SETTINGS-LIVE-SWITCH-01: the user said yes to the first program only.
        let dto = save(&mut root, json!({ "claude_path": two })).unwrap();
        assert!(!dto.agent_active);
        assert_eq!((dto.run_mode, dto.agent_cli.claude_path), ("dry-run".into(), two));
        assert!(dto.start_notice.unwrap().contains("Live 已關閉"));
        assert!(
            save(&mut root, json!({ "activate": true, "codex_path": one }))
                .unwrap()
                .agent_active
        );
        let dto = bind(&mut root, Some("/work/other"));
        assert!(!dto.agent_active);
        assert!(dto.start_notice.unwrap().contains("專案"));
        assert!(
            !save(&mut root, json!({ "activate": false }))
                .unwrap()
                .agent_active
        );
    }

    #[test]
    fn live_needs_a_program_also_if_its_path_is_not_new() {
        for (tool, name) in TOOLS {
            let mut root = CompositionRoot::boot_fake().unwrap();
            // The name that is there from the beginning, and something with this name.
            root.fs().write_atomic(tool, b"").unwrap();
            let before = root.host_settings().clone();
            let change = json!({ "selected": tool, "activate": true });
            let error = save(&mut root, change).unwrap_err();
            assert!(error.starts_with(&format!("{name} 執行檔")), "{error}");
            assert!(error.contains("完整路徑"), "{error}");
            assert_eq!(root.host_settings(), &before);
        }
    }

    #[test]
    fn live_asks_only_for_the_tool_that_will_be_used() {
        let temp = TempFolder::new();
        for (tool, _) in TOOLS {
            let mut root = CompositionRoot::boot_fake().unwrap();
            let program = temp.program(tool);
            root.fs().write_atomic(&program, b"").unwrap();
            let key = format!("{}_path", tool.replace('-', "_"));
            let change = json!({ "selected": tool, key: program, "activate": true });
            assert!(save(&mut root, change).unwrap().agent_active, "{tool}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_script_with_a_percent_sign_is_not_new_and_not_live() {
        let temp = TempFolder::new();
        let script = temp.file("a%b.cmd", b"@echo off");
        for (tool, name) in TOOLS {
            let mut root = CompositionRoot::boot_fake().unwrap();
            root.fs().write_atomic(&script, b"").unwrap();
            let key = format!("{}_path", tool.replace('-', "_"));
            let error = save(&mut root, json!({ key.as_str(): script })).unwrap_err();
            assert!(error.starts_with(name), "{error}");
            assert!(error.contains("不能有 % 符號"), "{error}");

            // Saved by an earlier version: the other fields can be saved, without Live.
            let mut earlier = root.host_settings().clone();
            let kind = parse_cli_kind(tool).unwrap();
            earlier.agent.cli.config_mut(kind).path = script.clone();
            root.set_host_settings(earlier).unwrap();
            let change = json!({ "selected": tool, "server_name": "other" });
            let saved = save(&mut root, change).unwrap();
            assert_eq!(saved.agent_mcp.server_name, "other");
            let error = save(&mut root, json!({ "activate": true })).unwrap_err();
            assert!(error.contains("不能有 % 符號"), "{error}");
        }
    }

    #[test]
    fn live_with_a_wrong_endpoint_says_so() {
        let temp = TempFolder::new();
        let mut root = CompositionRoot::boot_fake().unwrap();
        let program = temp.program("claude");
        root.fs().write_atomic(&program, b"").unwrap();
        for endpoint in ["", "http://localhost:8788"] {
            let change = json!({ "claude_path": program, "endpoint": endpoint, "activate": true });
            let error = save(&mut root, change).unwrap_err();
            assert!(error.starts_with("MCP 端點"), "{error}");
        }
    }

    #[test]
    fn a_page_save_keeps_the_secret() {
        let mut root = CompositionRoot::boot_fake().unwrap();
        let secret = |root: &CompositionRoot| root.host_settings().agent.mcp.secret_token.clone();
        for (change, expected) in [
            (json!({ "secret_token": "fake-value" }), Some("fake-value")),
            (json!({}), Some("fake-value")),
            (json!({ "secret_token": null }), Some("fake-value")),
            (json!({ "secret_token": "other-fake" }), Some("other-fake")),
            (json!({ "secret_token": "" }), None),
        ] {
            save(&mut root, change).unwrap();
            assert!(secret(&root).as_deref() == expected, "another secret");
        }
    }

    const EXAMPLE: &str = "PROJECT-BOARD.xml";

    fn bind(root: &mut CompositionRoot, project: Option<&str>) -> SettingsDto {
        let board = Some(root.host_settings().board_path.clone());
        store_settings(
            root,
            "dark".into(),
            "en".into(),
            board,
            project.map(Into::into),
        )
        .unwrap()
    }

    #[test]
    fn the_example_board_is_cleared_only_if_there_is_no_such_file() {
        let project = if cfg!(windows) {
            r"C:\work\one"
        } else {
            "/work/one"
        };
        for (saved, exists, bound, expected) in [
            (EXAMPLE, false, Some(project), ""),
            (EXAMPLE, true, Some(project), EXAMPLE),
            (EXAMPLE, false, None, EXAMPLE),
            (EXAMPLE, false, Some(""), EXAMPLE),
            ("boards/mine.json", false, Some(project), "boards/mine.json"),
        ] {
            let mut root = CompositionRoot::boot_fake().unwrap();
            let mut settings = root.host_settings().clone();
            settings.board_path = saved.into();
            root.set_host_settings(settings).unwrap();
            if exists {
                let file = resolve_board_path_under_root(project, EXAMPLE);
                root.fs().write_atomic(&file, b"mine").unwrap();
            }
            let dto = bind(&mut root, bound);
            assert_eq!(dto.board_path, expected, "{saved} {exists} {bound:?}");
            assert_eq!(root.host_settings().board_path, expected);
        }
    }

    #[test]
    fn a_board_that_cannot_be_read_is_not_cleared() {
        struct Locked(eluslot_adapters::FakeFileSystem);
        impl FileSystemPort for Locked {
            fn exists(&self, _: &str) -> Result<bool, eluslot_ports::PortError> {
                Ok(false)
            }
            fn read_to_string(&self, path: &str) -> Result<String, eluslot_ports::PortError> {
                self.0.read_to_string(path)
            }
            fn read(&self, path: &str) -> Result<Vec<u8>, eluslot_ports::PortError> {
                Err(eluslot_ports::PortError::PermissionDenied(path.into()))
            }
            fn write_atomic(&self, path: &str, b: &[u8]) -> Result<(), eluslot_ports::PortError> {
                self.0.write_atomic(path, b)
            }
            fn create_dir_all(&self, path: &str) -> Result<(), eluslot_ports::PortError> {
                self.0.create_dir_all(path)
            }
            fn is_file(&self, _: &str) -> Result<bool, eluslot_ports::PortError> {
                Ok(false)
            }
            fn remove_file(&self, path: &str) -> Result<(), eluslot_ports::PortError> {
                self.0.remove_file(path)
            }
        }
        let mut root = CompositionRoot::boot_fake().unwrap();
        let mut settings = root.host_settings().clone();
        settings.board_path = EXAMPLE.into();
        root.set_host_settings(settings).unwrap();
        root.ports.fs = Box::new(Locked(eluslot_adapters::FakeFileSystem::new()));
        assert_eq!(bind(&mut root, Some("/work/one")).board_path, EXAMPLE);
    }

    #[test]
    fn reasons_are_in_the_language_of_the_page() {
        let mut root = CompositionRoot::boot_fake().unwrap();
        let mut errors = Vec::new();
        for (board, project) in [
            (None, Some("/demo/root")),
            (None, Some("https://example.com/p")),
            (Some("http://example.com/b"), None),
        ] {
            let (board, project) = (board.map(String::from), project.map(String::from));
            let saved = store_settings(&mut root, "dark".into(), "en".into(), board, project);
            errors.push(saved.unwrap_err());
        }
        errors.push(save(&mut root, json!({ "selected": "other" })).unwrap_err());
        root.shutdown().unwrap();
        errors.push(save(&mut root, json!({ "server_name": "x" })).unwrap_err());
        for error in errors {
            assert!(error.contains("沒有儲存"), "{error}");
            for word in ["must", "unknown", "settings", "requires"] {
                assert!(!error.contains(word), "{error}");
            }
        }
    }
}

#[cfg(test)]
#[path = "start_settings_tests.rs"]
mod start_settings_tests;

#[cfg(test)]
#[path = "live_start_tests.rs"]
mod live_start_tests;

#[cfg(test)]
#[path = "folder_wait_tests.rs"]
mod folder_wait_tests;

#[cfg(test)]
mod document_save_command_tests {
    use super::*;
    use eluslot_adapters::StdFileSystem;
    use serde_json::json;

    /// What the UI sends arrives: the expected text, and whether to keep a copy.
    #[test]
    fn a_save_command_keeps_a_copy_only_if_it_is_asked_to() {
        let root = std::env::temp_dir().join(format!("eluslot-save-{}", uuid::Uuid::new_v4()));
        let settings = HostSettings {
            project_root: root.to_string_lossy().into_owned(),
            ..HostSettings::default()
        };
        let doc = serde_json::to_value(DesignDoc::new_blank()).unwrap();
        for (rel, copy) in [
            ("scene/default.ess", "scene/default.backup-1.ess"),
            ("design/main.sgendesign", "design/main.backup-1.sgendesign"),
        ] {
            let save = |expected: Option<&str>, backup: Option<bool>| {
                let mut args = json!({ "rel_path": rel, "text": "new", "doc": doc });
                if let Some(expected) = expected {
                    args["expected_text"] = json!(expected);
                }
                if let Some(backup) = backup {
                    args["backup"] = json!(backup);
                }
                if rel.starts_with("scene") {
                    let args = serde_json::from_value(args).unwrap();
                    save_scene(&StdFileSystem, &settings, &args).map(|saved| saved.backup)
                } else {
                    let args = serde_json::from_value(args).unwrap();
                    save_design(&StdFileSystem, &settings, &args).map(|saved| saved.backup)
                }
            };
            let file = root.join(rel);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            for backup in [None, Some(false)] {
                std::fs::write(&file, "old").unwrap();
                assert!(save(None, backup).is_err());
                assert_eq!(save(Some("old"), backup).unwrap(), None);
                assert!(!root.join(copy).exists());
            }
            std::fs::write(&file, "old").unwrap();
            assert_eq!(save(Some("old"), Some(true)).unwrap().as_deref(), Some(copy));
            assert_eq!(std::fs::read(root.join(copy)).unwrap(), b"old");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Everything the window has in the design gets into the file, or the save is refused.
    #[test]
    fn a_design_from_the_window_loses_nothing() {
        let root = std::env::temp_dir().join(format!("eluslot-design-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("design")).unwrap();
        let settings = HostSettings {
            project_root: root.to_string_lossy().into_owned(),
            ..HostSettings::default()
        };
        let file = root.join("design/main.sgendesign");
        let mut doc = serde_json::to_value(DesignDoc::new_blank()).unwrap();
        doc["meta"]["gridSize"] = json!(0);
        doc["nodes"][0]["properties"] = json!({ "min": -1.5, "max": 10, "text": "5", "on": true, "list": ["a", { "b": null }] });
        let save = |doc: &serde_json::Value| -> Result<UiDesignSaveDto, String> {
            let args = serde_json::from_value(json!({ "doc": doc })).map_err(|e| e.to_string())?;
            save_design(&StdFileSystem, &settings, &args)
        };
        let saved = save(&doc).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert_eq!(saved.text, text);
        assert_eq!(serde_json::from_str::<serde_json::Value>(&text).unwrap(), doc);
        std::fs::remove_file(&file).unwrap();
        for (place, value) in [
            ("/later", json!(1)),
            ("/meta/later", json!(1)),
            ("/nodes/0/later", json!(1)),
            ("/nodes/0/properties", json!([])),
            ("/nodes/0/behaviorHints", json!([1])),
            ("/product_pass", json!(true)),
        ] {
            let mut changed = doc.clone();
            let (parent, key) = place.rsplit_once('/').unwrap();
            changed.pointer_mut(parent).unwrap()[key] = value;
            let error = save(&changed).unwrap_err();
            assert!(error.contains(place) || error.contains("product_pass"), "{place}: {error}");
            assert!(!file.exists());
        }
        std::fs::remove_dir_all(&root).unwrap();
    }
}
