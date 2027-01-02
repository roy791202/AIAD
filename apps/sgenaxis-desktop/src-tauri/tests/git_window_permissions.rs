//! PD-GIT-MAIN-WINDOW-01, PD-WINDOW-COMMANDS-01: which windows can call which commands.
//!
//! Reads the permissions and capabilities as the build puts them into the App.
use serde_json::Value;
use std::collections::BTreeSet;

type Names = BTreeSet<String>;

const GIT_READ_ONLY: [&str; 2] = ["git_workbench_diff", "git_workbench_summary"];

/// Everything that a window other than `main` needs and may call. A command that is not here, also a new
/// one, is for `main` only. Do not add one that changes a Git repository.
const OTHER_WINDOWS: &[&str] = &[
    "git_workbench_diff",
    "git_workbench_summary",
    "host_get_settings",
    "host_project_preferences_load",
    "load_local_board",
    "uidesign_ask_agent",
    "uidesign_build_preview",
    "uidesign_load_design",
    "uidesign_save_design",
    // PD-WINDOW-RELOAD-CLOSE-01: a window answers for its own close, and only for that.
    "window_close_told",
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

/// Every command that the App registers.
fn registered() -> Names {
    let text = include_str!("../src/lib.rs");
    let text = text.split("generate_handler![").nth(1).unwrap();
    let text = text.split(']').next().unwrap();
    let names = text.split(',').map(|part| part.trim());
    let names = names.filter_map(|part| part.rsplit("::").next());
    names.filter(|n| !n.is_empty()).map(Into::into).collect()
}

fn git_commands() -> Names {
    let all = registered().into_iter();
    all.filter(|name| name.contains("git")).collect()
}

/// PD-BATCH-TAGS-PERMISSION-01: registered, but no window calls them, so no window may.
const NOT_USED_BY_A_WINDOW: &[&str] = &[
    "accept_work_item",
    "complete_work_item",
    "ports_status",
    "spec_approve",
    "spec_get_projection",
    "spec_get_revision",
    "spec_load_fixture",
    "spec_revise",
    "spec_try_set_contract",
];

/// The scripts of the windows. All windows load the same ones.
fn scripts() -> String {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui");
    let mut text = String::new();
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "js") {
            text += &std::fs::read_to_string(path).unwrap();
        }
    }
    text
}

/// The names in `invoke("…")`.
fn invoked(scripts: &str) -> Names {
    let calls = scripts.split("nvoke(").skip(1);
    let names = calls.filter_map(|rest| {
        let rest = rest.trim_start();
        let quote = rest.chars().next().filter(|c| "\"'`".contains(*c))?;
        rest[1..].split(quote).next()
    });
    names.map(Into::into).collect()
}

#[test]
fn every_command_that_the_windows_call_has_a_permission() {
    let (main, _) = reachable();
    let (all, scripts) = (registered(), scripts());
    let calls = invoked(&scripts);
    assert!(calls.contains("batch_work_tags") && calls.len() > 50);
    let unknown: Vec<_> = calls.difference(&all).collect();
    assert!(unknown.is_empty(), "not registered: {unknown:?}");
    // Also a name that only reaches `invoke` in a variable.
    let named = |name: &&String| {
        let quoted = ['"', '\'', '`'].map(|q| format!("{q}{name}{q}"));
        quoted.iter().any(|q| scripts.contains(q))
    };
    let refused: Vec<_> = all
        .iter()
        .filter(named)
        .filter(|n| !main.contains(*n))
        .collect();
    assert!(refused.is_empty(), "called without permission: {refused:?}");
}

/// The parts of names that the scripts put together: `"batch_" + x`, `x + "_tags"`, `` `git_${x}` ``.
fn parts(scripts: &str) -> Names {
    let name = |c: char| c.is_ascii_lowercase() || c == '_';
    let mut found = Names::new();
    for (at, mark) in scripts.match_indices(['"', '\'', '`', '}']) {
        let rest = &scripts[at + 1..];
        let part = &rest[..rest.find(|c| !name(c)).unwrap_or(rest.len())];
        let (before, after) = (scripts[..at].trim_end(), &rest[part.len()..]);
        let joined = match mark {
            "`" | "}" if after.starts_with("${") || mark == "}" && after.starts_with('`') => true,
            "}" => false,
            _ => {
                let end = after.strip_prefix(mark).map(str::trim_start);
                end.is_some_and(|end| {
                    end.starts_with('+') || end.starts_with(".concat(") || before.ends_with('+')
                })
            }
        };
        if joined && part.len() > 3 && part.contains('_') {
            found.insert(part.into());
        }
    }
    found
}

/// Else the test above would not see that a window calls a command without a permission.
#[test]
fn no_script_puts_the_name_of_a_closed_command_together() {
    for (script, part) in [
        (r#"const n = "accept_" + "work_item""#, "accept_"),
        (r#"n + '_item'"#, "_item"),
        ("`ports_${x}`", "ports_"),
        ("`${x}_revision`", "_revision"),
        (r#""spec_".concat(x)"#, "spec_"),
    ] {
        assert!(parts(script).contains(part), "{script}");
    }
    let parts = parts(&scripts());
    for closed in NOT_USED_BY_A_WINDOW {
        let of = |p: &&String| closed.starts_with(p.as_str()) || closed.ends_with(p.as_str());
        let used: Vec<_> = parts.iter().filter(of).collect();
        assert!(used.is_empty(), "{closed} from {used:?}");
    }
}

/// Every other call has the name of its command in it.
#[test]
fn only_these_calls_take_the_name_from_a_variable() {
    let scripts = scripts();
    let calls = scripts.split("nvoke(").skip(1).map(str::trim_start);
    let mut names: Vec<_> = calls
        .map(|rest| rest.split([',', ')']).next().unwrap().trim())
        .filter(|name| !name.is_empty() && !name.starts_with(['"', '\'', '`']))
        .collect();
    names.sort_unstable();
    assert_eq!(names, ["cmd", "command", "invokeName", "invokeName"]);
}

#[test]
fn every_permission_is_for_a_registered_command() {
    let (main, others) = reachable();
    let all = registered();
    let unknown: Vec<_> = main.union(&others).filter(|n| !all.contains(*n)).collect();
    assert!(unknown.is_empty(), "{unknown:?}");
}

#[test]
fn a_command_without_permission_is_one_that_no_window_uses() {
    let closed: Vec<_> = registered().difference(&reachable().0).cloned().collect();
    assert_eq!(closed, NOT_USED_BY_A_WINDOW);
}

#[test]
fn only_the_main_window_adds_tags() {
    let (main, others) = reachable();
    assert!(main.contains("batch_work_tags") && !others.contains("batch_work_tags"));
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
    assert!(others.iter().eq(OTHER_WINDOWS), "needed there: {others:?}");
}

#[test]
fn the_main_window_reaches_every_command_with_a_permission() {
    let acl = built("acl-manifests.json");
    let app = &acl["__app-acl__"];
    let mut all = Names::new();
    for name in app["permissions"].as_object().unwrap().keys() {
        commands(app, name, &mut all);
    }
    assert!(all.len() > OTHER_WINDOWS.len());
    let missing: Vec<_> = all.difference(&reachable().0).cloned().collect();
    assert!(missing.is_empty(), "{missing:?}");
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

#[test]
fn only_the_main_window_reaches_the_edit_menu() {
    let (main, others) = reachable();
    for name in [
        "edit_clear",
        "edit_get_projection",
        "edit_redo",
        "edit_select_all",
        "edit_undo",
    ] {
        assert!(main.contains(name) && !others.contains(name), "{name}");
    }
}

/// A capability in the configuration would not be in the files read here.
#[test]
fn the_configuration_has_no_capability_of_its_own() {
    let text = include_str!("../tauri.conf.json");
    let configuration: Value = serde_json::from_str(text).unwrap();
    assert!(configuration["app"]["security"]["capabilities"].is_null());
}
