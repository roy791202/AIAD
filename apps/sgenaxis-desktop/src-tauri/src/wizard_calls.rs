//! The project wizard for the UI: what the `wizard_*` commands do once Tauri has handed
//! over the caller. A wizard belongs to the window that began it.

use std::sync::MutexGuard;

use eluslot_host::authorize;
use eluslot_host::project_definition::DefinitionLocation;
use eluslot_host::project_preferences::PreferenceChoice;
use eluslot_host::project_wizard::{
    wizard_apply_step, wizard_begin, wizard_cancel, wizard_prepare_preferences, WizardBeginView,
    WizardCommitReceipt, WizardDraftPatch, WizardPreferencePlanView, WizardSessionStore,
    WizardStepDto, WizardStepView, WizardToken,
};
use eluslot_host::project_wizard_recovery::{explain, WizardFailure};
use serde::Deserialize;

use crate::commands::{guard_owner_caller_allowed, AppState, HostState};
use crate::os_random::OsRandom;

type Outcome<T> = Result<T, WizardFailure>;

/// The page that sent a command.
#[derive(Debug, Clone)]
pub(crate) struct Caller {
    pub label: String,
    pub scheme: String,
    pub host: String,
    pub port: Option<u16>,
}

impl Caller {
    pub fn of(window: &tauri::WebviewWindow) -> Outcome<Self> {
        let url = window.url().map_err(|_| WizardFailure::refused())?;
        Ok(Caller {
            label: window.label().to_owned(),
            scheme: url.scheme().to_owned(),
            host: url.host_str().unwrap_or_default().to_owned(),
            port: url.port(),
        })
    }

    fn is_product_window(&self) -> bool {
        guard_owner_caller_allowed(&self.label, &self.scheme, &self.host, self.port)
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WizardBeginArgs {
    /// "new": a folder of this name in the selected one; "existing": the selected one.
    pub location_kind: String,
    /// From `host_pick_project_directory`; good for one wizard.
    pub selection: String,
    pub name: String,
    pub purpose: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WizardApplyStepArgs {
    pub token: String,
    pub step: WizardStepDto,
    #[serde(default)]
    pub patch: WizardDraftPatch,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WizardPreparePreferencesArgs {
    pub token: String,
    /// "skip" | "preset" | "import".
    pub choice: String,
    pub preset_id: Option<String>,
    pub imported_json: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WizardTokenArgs {
    pub token: String,
}

fn store<'a>(
    command: &str,
    caller: &Caller,
    state: &'a HostState,
) -> Outcome<MutexGuard<'a, WizardSessionStore>> {
    if authorize(command).is_err() {
        return Err(WizardFailure::refused());
    }
    state.wizard.lock().map_err(|_| WizardFailure::refused())
}

fn session<'a>(
    command: &str,
    caller: &Caller,
    state: &'a HostState,
    token: &str,
) -> Outcome<(MutexGuard<'a, WizardSessionStore>, WizardToken)> {
    let mut store = store(command, caller, state)?;
    let token = WizardToken::from_raw(token);
    store
        .admit(&token, &caller.label)
        .map_err(|e| explain(&e))?;
    Ok((store, token))
}

/// The code for a folder that the user picked in the native dialog. Opening a project
/// works without one, creating a project does not.
pub(crate) fn offer_place(caller: &Caller, state: &HostState, path: &str) -> Option<String> {
    let mut store = store("host_pick_project_directory", caller, state).ok()?;
    store.offer_place(&OsRandom, &caller.label, path).ok()
}

pub(crate) fn begin(
    caller: &Caller,
    app: &AppState,
    state: &HostState,
    args: &WizardBeginArgs,
) -> Outcome<WizardBeginView> {
    if !caller.is_product_window() {
        return Err(WizardFailure::refused());
    }
    let mut store = store("wizard_begin", caller, state)?;
    let authority = {
        let dispatch = app.host.lock().map_err(|_| WizardFailure::refused())?;
        dispatch
            .definition_authority(&caller.label)
            .map_err(|_| WizardFailure::refused())?
    };
    let place = store
        .take_place(&args.selection, &caller.label)
        .map_err(|e| explain(&e))?;
    let location = match args.location_kind.as_str() {
        "new" => DefinitionLocation::NewProject {
            canonical_parent: place,
            single_name: args.name.clone(),
        },
        "existing" => DefinitionLocation::ExistingProject {
            canonical_root: place,
        },
        _ => return Err(WizardFailure::refused()),
    };
    let purpose = args.purpose.as_deref().unwrap_or_default();
    wizard_begin(
        &OsRandom, &mut store, authority, location, &args.name, purpose,
    )
    .map_err(|e| explain(&e))
}

pub(crate) fn apply_step(
    caller: &Caller,
    state: &HostState,
    args: WizardApplyStepArgs,
) -> Outcome<WizardStepView> {
    let (mut store, token) = session("wizard_apply_step", caller, state, &args.token)?;
    wizard_apply_step(&mut store, &token, args.step, args.patch).map_err(|e| explain(&e))
}

pub(crate) fn prepare_preferences(
    caller: &Caller,
    state: &HostState,
    args: &WizardPreparePreferencesArgs,
) -> Outcome<WizardPreferencePlanView> {
    let (mut store, token) = session("wizard_prepare_preferences", caller, state, &args.token)?;
    let choice = match (args.choice.as_str(), &args.preset_id, &args.imported_json) {
        ("skip", _, _) => PreferenceChoice::Skip,
        ("preset", Some(id), _) => PreferenceChoice::Preset(id),
        ("import", _, Some(json)) => PreferenceChoice::Imported(json.as_bytes()),
        _ => return Err(WizardFailure::refused()),
    };
    wizard_prepare_preferences(&mut store, &token, choice).map_err(|e| explain(&e))
}

/// The store stays locked until the project is complete or taken back.
#[cfg(windows)]
pub(crate) fn commit(
    caller: &Caller,
    state: &HostState,
    args: &WizardTokenArgs,
) -> Outcome<WizardCommitReceipt> {
    let root = state.inner.lock().map_err(|_| WizardFailure::refused())?;
    let (mut store, token) = session("wizard_commit", caller, state, &args.token)?;
    eluslot_host::project_wizard_recovery::commit_or_clean_up(
        root.fs(),
        &eluslot_adapters::StdFileCommit::new(),
        &eluslot_adapters::StdCreationCleanup,
        &mut store,
        &token,
    )
}

/// The file adapters are for Windows only.
#[cfg(not(windows))]
pub(crate) fn commit(
    caller: &Caller,
    state: &HostState,
    args: &WizardTokenArgs,
) -> Outcome<WizardCommitReceipt> {
    session("wizard_commit", caller, state, &args.token)?;
    Err(WizardFailure::unsupported_system())
}

pub(crate) fn cancel(caller: &Caller, state: &HostState, args: &WizardTokenArgs) -> Outcome<()> {
    let (mut store, token) = session("wizard_cancel", caller, state, &args.token)?;
    wizard_cancel(&mut store, &token).map_err(|e| explain(&e))
}

/// The page of this window is gone: it was closed, or it loads anew.
pub(crate) fn release_window(state: &HostState, label: &str) {
    let mut store = state
        .wizard
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    store.release_window(label);
}
