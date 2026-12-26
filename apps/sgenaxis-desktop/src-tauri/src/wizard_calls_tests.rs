//! PD-P1-M01-WIZARD-SESSION-01: the commands of the wizard, on the real file system.

use crate::commands::{AppState, HostState};
use crate::os_random::OsRandom;
use crate::wizard_calls::*;
use eluslot_host::project_definition::{DefinitionAuthorityContext, DefinitionLocation};
use eluslot_host::project_wizard::{wizard_begin, WizardDraftPatch, WizardStepDto, MAX_SESSIONS};
use eluslot_host::project_wizard_recovery::{WizardFailure, WizardFailureCode};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

struct Desk {
    app: AppState,
    state: HostState,
    folder: PathBuf,
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn caller(label: &str, scheme: &str, host: &str, port: Option<u16>) -> Caller {
    Caller {
        label: label.into(),
        scheme: scheme.into(),
        host: host.into(),
        port,
    }
}

fn main_window() -> Caller {
    caller("main", "http", "tauri.localhost", None)
}

fn others() -> [Caller; 4] {
    [
        caller("ui-editor", "http", "tauri.localhost", None),
        caller("ui-viewer", "tauri", "localhost", None),
        caller("main", "https", "example.com", None),
        caller("main", "http", "tauri.localhost", Some(1420)),
    ]
}

fn args(token: &str) -> WizardTokenArgs {
    WizardTokenArgs {
        token: token.into(),
    }
}

impl Desk {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("eluslot-wizard-calls-{}-{n}", std::process::id());
        let folder = std::env::temp_dir().canonicalize().unwrap().join(name);
        std::fs::create_dir(&folder).unwrap();
        Desk {
            app: AppState::new(),
            state: HostState::boot().unwrap(),
            folder,
        }
    }
    fn path(&self) -> String {
        let path = self.folder.to_str().unwrap();
        path.trim_start_matches(r"\\?\").to_owned()
    }
    fn select(&self) -> String {
        offer_place(&main_window(), &self.state, &self.path()).unwrap()
    }
    fn begin(&self, caller: &Caller, selection: &str) -> Result<String, WizardFailure> {
        let args = WizardBeginArgs {
            location_kind: "new".into(),
            selection: selection.into(),
            name: "Demo".into(),
            purpose: None,
        };
        begin(caller, &self.app, &self.state, &args).map(|view| view.token)
    }
    fn step(&self, caller: &Caller, token: &str) -> Result<String, WizardFailure> {
        let args = WizardApplyStepArgs {
            token: token.into(),
            step: WizardStepDto::Preview,
            patch: WizardDraftPatch::default(),
        };
        apply_step(caller, &self.state, args).map(|answer| answer.view.location_preview)
    }
    /// Every command that continues a wizard; what each of them answers.
    fn try_all(&self, caller: &Caller, token: &str) -> Vec<WizardFailure> {
        let preferences = WizardPreparePreferencesArgs {
            token: token.into(),
            choice: "skip".into(),
            preset_id: None,
            imported_json: None,
        };
        let answers = [
            self.step(caller, token).map(|_| ()),
            prepare_preferences(caller, &self.state, &preferences).map(|_| ()),
            commit(caller, &self.state, &args(token)).map(|_| ()),
            cancel(caller, &self.state, &args(token)),
        ];
        answers
            .into_iter()
            .map(|a| a.expect_err("refused"))
            .collect()
    }
    fn is_empty(&self) -> bool {
        std::fs::read_dir(&self.folder).unwrap().next().is_none()
    }
}

#[test]
fn session_from_selection_to_project() {
    let desk = Desk::new();
    let window = main_window();
    let token = desk.begin(&window, &desk.select()).unwrap();
    let place = desk.step(&window, &token).unwrap();
    assert_eq!(place, format!(r"{}\Demo", desk.path()));
    let receipt = commit(&window, &desk.state, &args(&token)).unwrap();
    assert_eq!(receipt.project_root, place);
    assert!(desk.folder.join("Demo/.sgenaxis").is_dir());
    for failure in desk.try_all(&window, &token) {
        assert_eq!(failure.code, WizardFailureCode::SessionEnded);
    }
}

#[test]
fn session_callers() {
    let desk = Desk::new();
    let selection = desk.select();
    for other in others() {
        assert!(offer_place(&other, &desk.state, &desk.path()).is_none());
        assert_eq!(
            desk.begin(&other, &selection),
            Err(WizardFailure::refused())
        );
    }
    let token = desk.begin(&main_window(), &selection).unwrap();
    for other in others() {
        for failure in desk.try_all(&other, &token) {
            assert_eq!(failure, WizardFailure::refused());
        }
    }
    assert!(desk.is_empty());
    // Nothing of that touched the wizard.
    desk.step(&main_window(), &token).unwrap();
    cancel(&main_window(), &desk.state, &args(&token)).unwrap();
}

#[test]
fn session_selections() {
    let desk = Desk::new();
    let window = main_window();
    let used = desk.select();
    let token = desk.begin(&window, &used).unwrap();
    for selection in [used.as_str(), &token, &desk.path(), "", "place-1"] {
        let failure = desk.begin(&window, selection).expect_err("no such place");
        assert!(failure.message.contains("重新選擇"), "{failure:?}");
    }
    // A path is not an argument at all.
    let old = serde_json::json!({ "locationKind": "new", "parent": desk.path(), "name": "Demo" });
    assert!(serde_json::from_value::<WizardBeginArgs>(old).is_err());
    assert!(desk.is_empty());
}

#[test]
fn session_after_reload_and_close() {
    let desk = Desk::new();
    let window = main_window();
    let selection = desk.select();
    let token = desk.begin(&window, &desk.select()).unwrap();
    release_window(&desk.state, "ui-editor");
    desk.step(&window, &token).unwrap();
    release_window(&desk.state, "main");
    for failure in desk.try_all(&window, &token) {
        assert_eq!(failure.code, WizardFailureCode::SessionEnded);
    }
    desk.begin(&window, &selection).expect_err("gone too");
    desk.begin(&window, &desk.select()).expect("a new start");
    assert!(desk.is_empty());
}

#[test]
fn session_many() {
    let desk = Desk::new();
    let window = main_window();
    let mut tokens = std::collections::HashSet::new();
    for _ in 0..MAX_SESSIONS {
        assert!(tokens.insert(desk.begin(&window, &desk.select()).unwrap()));
    }
    let failure = desk.begin(&window, &desk.select()).expect_err("full");
    assert!(failure.message.contains("太多"), "{failure:?}");
    let first = tokens.iter().next().unwrap();
    cancel(&window, &desk.state, &args(first)).unwrap();
    desk.begin(&window, &desk.select()).unwrap();
}

#[test]
fn session_of_another_window() {
    let desk = Desk::new();
    let authority = DefinitionAuthorityContext {
        selection_id: "selection".into(),
        session_id: "session".into(),
        owner_window: "second".into(),
    };
    let location = DefinitionLocation::NewProject {
        canonical_parent: desk.path(),
        single_name: "Demo".into(),
    };
    let begin = {
        let mut store = desk.state.wizard.lock().unwrap();
        wizard_begin(&OsRandom, &mut store, authority, location, "Demo", "").unwrap()
    };
    for failure in desk.try_all(&main_window(), &begin.token) {
        assert_eq!(failure.code, WizardFailureCode::SessionEnded);
    }
    assert_eq!(desk.state.wizard.lock().unwrap().len(), 1);
    assert!(desk.is_empty());
}
