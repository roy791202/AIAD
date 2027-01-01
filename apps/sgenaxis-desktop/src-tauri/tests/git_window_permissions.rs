//! PD-GIT-MAIN-WINDOW-01: which windows can call the commands that change a Git repository.
//!
//! Reads the permissions and capabilities as the build puts them into the App.
use serde_json::Value;
use std::collections::BTreeSet;

type Names = BTreeSet<String>;

const GIT_READ_ONLY: [&str; 2] = ["git_workbench_diff", "git_workbench_summary"];

/// Everything that a window other than `main` may call. A command that is not here, also a new
/// one, is for `main` only. Do not add one that changes a Git repository.
const OTHER_WINDOWS: &[&str] = &[
    "arch_get_projection",
    "cancel_run",
    "deploy_check",
    "deploy_status",
    "file_save",
    "get_board",
    "get_evidence_summary",
    "git_workbench_diff",
    "git_workbench_summary",
    "guard_check_changes",
    "guard_check_start",
    "host_create_project_directory",
    "host_create_project_with_preferences",
    "host_get_phase",
    "host_get_settings",
    "host_new_project_directory",
    "host_pick_project_directory",
    "host_project_preferences_load",
    "host_project_preferences_pick_import",
    "host_project_preferences_presets",
    "host_project_preferences_save",
    "host_request_shutdown",
    "host_set_settings",
    "import_preview",
    "list_artifacts",
    "list_commands",
    "listen_get_projection",
    "load_local_board",
    "poll_chunks",
    "project_document_adopt",
    "project_document_prepare",
    "project_pd_report",
    "scene_load",
    "scene_save",
    "set_task_zone",
    "start_implementation",
    "start_run",
    "uidesign_ask_agent",
    "uidesign_build_preview",
    "uidesign_load_design",
    "uidesign_open_package",
    "uidesign_package_status",
    "uidesign_save_design",
    "upsert_task",
    "wizard_apply_step",
    "wizard_begin",
    "wizard_cancel",
    "wizard_commit",
    "wizard_prepare_preferences",
];

fn built(file: &str) -> Value {
    let path = std::path::Path::new(env!("OUT_DIR")).join(file);
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn strings(list: &Value) -> Vec<&str> {
    let list = list.as_array().into_iter().flatten();
    list.map(|item| item.as_str().unwrap()).collect()
}

/// The commands of a permission, or of a set of them.
fn commands(app: &Value, name: &str, found: &mut Names) {
    if let Some(set) = app["permission_sets"].get(name) {
        for part in strings(&set["permissions"]) {
            commands(app, part, found);
        }
        return;
    }
    let permission = app["permissions"].get(name);
    let permission = permission.unwrap_or_else(|| panic!("unknown permission {name}"));
    assert_eq!(strings(&permission["commands"]["deny"]), [""; 0], "{name}");
    for command in strings(&permission["commands"]["allow"]) {
        found.insert(command.into());
    }
}

/// What `main` can call, and what any other window or page can call.
fn reachable() -> (Names, Names) {
    let acl = built("acl-manifests.json");
    let app = &acl["__app-acl__"];
    let (mut main, mut others) = (Names::new(), Names::new());
    for capability in built("capabilities.json").as_object().unwrap().values() {
        let only_main = capability["windows"] == serde_json::json!(["main"])
            && strings(&capability["webviews"]).is_empty()
            && capability["remote"].is_null();
        let found = if only_main { &mut main } else { &mut others };
        for entry in capability["permissions"].as_array().unwrap() {
            let name = entry.as_str().or(entry["identifier"].as_str()).unwrap();
            // `core:…` and the like are not commands of this App.
            if !name.contains(':') {
                commands(app, name, found);
            }
        }
    }
    (main, others)
}

/// Every Git command that the App registers.
fn git_commands() -> Names {
    let text = include_str!("../src/lib.rs");
    let text = text.split("generate_handler![").nth(1).unwrap();
    let text = text.split(']').next().unwrap();
    let names = text.split(',').map(|part| part.trim());
    let names = names.filter_map(|part| part.rsplit("::").next());
    names
        .filter(|name| name.contains("git"))
        .map(Into::into)
        .collect()
}

#[test]
fn other_windows_reach_only_the_listed_commands() {
    let (_, others) = reachable();
    assert!(!others.is_empty());
    let extra: Vec<_> = others
        .iter()
        .filter(|name| !OTHER_WINDOWS.contains(&name.as_str()))
        .collect();
    assert!(extra.is_empty(), "for the main window only: {extra:?}");
}

#[test]
fn the_list_has_no_command_that_changes_a_repository() {
    let git = OTHER_WINDOWS.iter().filter(|name| name.contains("git"));
    assert!(git.eq(&GIT_READ_ONLY));
}

#[test]
fn the_main_window_reaches_every_git_command() {
    let (main, _) = reachable();
    let all = git_commands();
    assert!(all.contains("git_write_commit") && all.len() > GIT_READ_ONLY.len());
    let missing: Vec<_> = all.difference(&main).collect();
    assert!(missing.is_empty(), "{missing:?}");
}

/// A capability in the configuration would not be in the files read here.
#[test]
fn the_configuration_has_no_capability_of_its_own() {
    let text = include_str!("../tauri.conf.json");
    let configuration: Value = serde_json::from_str(text).unwrap();
    assert!(configuration["app"]["security"]["capabilities"].is_null());
}
