//! PD-START-INVALID-TOOL-01: the app starts although the program of the tool cannot be used.

use std::fs;

use eluslot_adapters::compose::boxed_deploy_fake;
use eluslot_adapters::{BoxedPorts, FakeFileSystem};
use serde_json::{json, Value};

use super::agent_paths_tests::{args, main_window, on_disk};
use super::*;
use crate::tool_path::link_folder;
use crate::tool_path::test_folder::TempFolder;

fn boot(files: &FakeFileSystem) -> HostState {
    let mut ports = BoxedPorts::fake();
    ports.fs = Box::new(files.clone());
    HostState::with_root(
        CompositionRoot::boot_with_ports_deploy_labels(ports, boxed_deploy_fake(), false, None)
            .unwrap(),
    )
}

fn page(root: &CompositionRoot) -> Value {
    serde_json::to_value(SettingsDto::of(root)).unwrap()
}

/// The settings file of an app in which `tool` was used live with the program `path`.
fn stored(files: &FakeFileSystem, tool: &str, path: &str) -> Vec<u8> {
    let host = boot(files);
    let mut root = host.inner.into_inner().unwrap();
    let mut next = root.host_settings().clone();
    next.ui_theme = "dark".into();
    next.project_root = "/work/one".into();
    let kind = parse_cli_kind(tool).unwrap();
    next.agent.cli.selected = kind;
    next.agent.cli.config_mut(kind).path = path.into();
    next.agent_active = true;
    next.agent.cli.live_approved = true;
    files.seed(path, b"");
    root.set_host_settings(next).unwrap();
    on_disk(&root)
}

#[test]
fn a_program_that_cannot_be_used_turns_live_off_and_says_why() {
    let temp = TempFolder::new();
    let gone = temp.0.join("gone.exe").to_str().unwrap().to_owned();
    let folder = temp.0.join("folder.exe");
    fs::create_dir(&folder).unwrap();
    temp.program("folder.exe/inner");
    link_folder(&temp.0.join("link"), &folder);
    let inner = format!("inner{}", std::env::consts::EXE_SUFFIX);
    let linked = temp.0.join("link").join(inner);
    let renamed = temp.file("tool.exe.txt", b"text");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&renamed, fs::Permissions::from_mode(0o644)).unwrap();
    }
    let good = temp.program("good");
    for (tool, name) in [
        ("claude", "Claude"),
        ("cursor-agent", "cursor-agent"),
        ("codex", "Codex"),
        ("antigravity", "Antigravity"),
    ] {
        for (path, reason) in [
            (gone.as_str(), "找不到這個檔案"),
            (folder.to_str().unwrap(), "不是檔案"),
            (linked.to_str().unwrap(), "連結"),
            (renamed.as_str(), "不是執行檔"),
            ("short-name", "完整路徑"),
        ] {
            let files = FakeFileSystem::new();
            let file = stored(&files, tool, path);
            let host = boot(&files);
            let mut root = host.inner.lock().unwrap();
            let shown = page(&root);
            assert_eq!(shown["agent_active"], json!(false), "{path}");
            assert_eq!(shown["run_mode"], json!("dry-run"));
            assert_eq!(shown["ui_theme"], json!("dark"));
            assert_eq!(shown["project_root"], json!("/work/one"));
            assert_eq!(shown["agent_cli"]["selected"], json!(tool));
            let key = format!("{}_path", tool.replace('-', "_"));
            assert_eq!(shown["agent_cli"][&key], json!(path), "{tool}");
            let notice = shown["start_notice"].as_str().unwrap();
            let expected = format!("{name} 執行檔：");
            assert!(notice.contains(&expected) && notice.contains(reason), "{notice}");

            // Nothing can be started, and nothing is written by itself.
            for provider in [ProviderDto::Cli, ProviderDto::Mcp] {
                let settings = root.host_settings();
                let live = preflight_live_agent_dispatch(settings, root.fs(), false, provider);
                assert!(live.unwrap_err().contains("Live 未核准"));
            }
            files.seed("/work/one/boards/b.json", r#"{"items":[]}"#);
            let loaded = load_local_board_core(
                &Mutex::new(DispatchHost::new()),
                &mut root,
                LoadLocalBoardArgs {
                    path: Some("boards/b.json".into()),
                    project_root: None,
                    persist_path: true,
                },
            )
            .unwrap();
            assert_ne!(loaded.status, "error", "{:?}", loaded.message);
            assert_eq!(root.host_settings().board_path, "boards/b.json");
            assert_eq!(on_disk(&root), file, "{path}");

            // The same program is refused, a valid one is accepted.
            let live = args(&root, json!({ "activate": true }));
            let error = store_agent_settings(&main_window(), &mut root, &live).unwrap_err();
            assert!(error.contains(reason), "{error}");
            assert_eq!(on_disk(&root), file, "{path}");
            files.seed(&good, b"");
            let live = args(&root, json!({ "activate": true, key: good }));
            store_agent_settings(&main_window(), &mut root, &live).unwrap();
            let shown = page(&root);
            assert_eq!(shown["agent_active"], json!(true));
            assert_eq!(shown["start_notice"], Value::Null);
        }
    }
}

#[test]
fn a_program_that_can_be_used_keeps_live_on() {
    let temp = TempFolder::new();
    let files = FakeFileSystem::new();
    let file = stored(&files, "codex", &temp.program("codex"));
    let host = boot(&files);
    let root = host.inner.lock().unwrap();
    assert_eq!(page(&root)["agent_active"], json!(true));
    assert_eq!(page(&root)["start_notice"], Value::Null);
    assert_eq!(on_disk(&root), file);
}

#[test]
fn a_file_that_could_not_be_read_asks_for_a_restart() {
    let reason = settings_reason(eluslot_host::HostError::SettingsUnread);
    let said = not_saved(reason);
    assert!(said.contains("重新啟動程式") && said.contains("設定沒有儲存"), "{said}");
    assert!(!said.contains("無法寫入") && !said.contains('（'), "{said}");
}

#[test]
fn the_notice_stays_after_another_setting_is_saved() {
    let files = FakeFileSystem::new();
    stored(&files, "claude", "short-name");
    let host = boot(&files);
    let mut root = host.inner.lock().unwrap();
    let saved = store_settings(&mut root, "light".into(), "en".into(), None, None).unwrap();
    assert!(saved.start_notice.unwrap().contains("Claude"));
}
