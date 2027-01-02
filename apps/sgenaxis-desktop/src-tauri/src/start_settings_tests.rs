//! PD-START-INVALID-TOOL-01: the app starts although the program of the tool cannot be used.

use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use eluslot_adapters::compose::boxed_deploy_fake;
use eluslot_adapters::{BoxedPorts, FakeFileSystem};
use eluslot_ports::{FileSystemPort, FolderIdentityPort, PortError};
use serde_json::{json, Value};

use super::agent_paths_tests::{args, main_window, on_disk, store_agent_settings};
use super::*;
use crate::tool_path::link_folder;
use crate::tool_path::test_folder::TempFolder;

/// The app, when it has looked at the project folder.
pub(super) fn boot(
    files: &(impl FileSystemPort + FolderIdentityPort + Clone + 'static),
) -> HostState {
    let host = just_started(files);
    host.check_live_after_start();
    host
}

pub(super) fn just_started(
    files: &(impl FileSystemPort + FolderIdentityPort + Clone + 'static),
) -> HostState {
    let mut ports = BoxedPorts::fake();
    ports.fs = Box::new(files.clone());
    ports.folders = Arc::new(files.clone());
    HostState::with_root(
        CompositionRoot::boot_with_ports_deploy_labels(ports, boxed_deploy_fake(), false, None)
            .unwrap(),
    )
}

fn page(root: &CompositionRoot) -> Value {
    let mut page = serde_json::to_value(SettingsDto::of(root)).unwrap();
    // Only a number.
    page.as_object_mut().unwrap().remove("live_turn").unwrap();
    page
}

/// The settings file of an app in which `tool` was used live with the program `path`.
pub(super) fn stored(files: &FakeFileSystem, tool: &str, path: &str) -> Vec<u8> {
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
    next.live_folder = files.folder_identity("/work/one").unwrap();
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

/// Files that cannot be read or written while the switch is on.
#[derive(Clone, Default)]
struct Blocked {
    files: FakeFileSystem,
    read: Arc<AtomicBool>,
    write: Arc<AtomicBool>,
    copy: Arc<AtomicBool>,
}

fn open(blocked: &AtomicBool, path: &str) -> Result<(), PortError> {
    if blocked.load(Ordering::Relaxed) {
        return Err(PortError::PermissionDenied(path.into()));
    }
    Ok(())
}

impl FileSystemPort for Blocked {
    fn exists(&self, path: &str) -> Result<bool, PortError> {
        self.files.exists(path)
    }
    fn read_to_string(&self, path: &str) -> Result<String, PortError> {
        open(&self.read, path)?;
        self.files.read_to_string(path)
    }
    fn read(&self, path: &str) -> Result<Vec<u8>, PortError> {
        open(&self.read, path)?;
        self.files.read(path)
    }
    fn write_atomic(&self, path: &str, contents: &[u8]) -> Result<(), PortError> {
        open(&self.write, path)?;
        self.files.write_atomic(path, contents)
    }
    fn create_new(&self, path: &str, contents: &[u8]) -> Result<(), PortError> {
        open(&self.copy, path)?;
        self.files.create_new(path, contents)
    }
    fn create_dir_all(&self, path: &str) -> Result<(), PortError> {
        self.files.create_dir_all(path)
    }
    fn is_file(&self, path: &str) -> Result<bool, PortError> {
        self.files.is_file(path)
    }
    fn remove_file(&self, path: &str) -> Result<(), PortError> {
        self.files.remove_file(path)
    }
}

impl FolderIdentityPort for Blocked {
    fn folder_identity(&self, path: &str) -> Result<String, PortError> {
        self.files.folder_identity(path)
    }
}

/// PD-SETTINGS-LIVE-SWITCH-01: off has no exception.
#[test]
fn live_goes_off_at_once_also_when_that_cannot_be_stored() {
    let temp = TempFolder::new();
    for copy in [false, true] {
        let blocked = Blocked::default();
        let mut file = stored(&blocked.files, "codex", &temp.program("codex"));
        if copy {
            let mut newer: Value = serde_json::from_slice(&file).unwrap();
            newer["later"] = json!(1);
            file = newer.to_string().into_bytes();
            let ports = BoxedPorts::fake();
            let dir = ports.path.config_dir(eluslot_host::APP_NAME).unwrap();
            let path = ports.path.join(&dir, &[eluslot_host::HOST_SETTINGS_FILE]);
            blocked.files.seed(&path, &file);
        }
        let host = boot(&blocked);
        let mut root = host.inner.lock().unwrap();
        assert_eq!(page(&root)["agent_active"], json!(true));
        let mut expected = page(&root);
        expected["agent_active"] = json!(false);
        expected["run_mode"] = json!("dry-run");

        let stop = if copy { &blocked.copy } else { &blocked.write };
        stop.store(true, Ordering::Relaxed);
        let off = args(&root, json!({ "activate": false }));
        let said = store_agent_settings(&main_window(), &mut root, &off).unwrap_err();
        for part in [
            "Live 現在已經關閉",
            "沒有存進設定檔",
            "重新啟動",
            "無法寫入設定檔",
        ] {
            assert!(said.contains(part), "{said}");
        }
        assert_eq!(page(&root), expected, "only Live changed");
        for provider in [ProviderDto::Cli, ProviderDto::Mcp] {
            let settings = root.host_settings();
            let live = preflight_live_agent_dispatch(settings, root.fs(), false, provider);
            assert!(live.unwrap_err().contains("Live 未核准"));
        }
        assert_eq!(on_disk(&root), file);
        assert_eq!(
            page(&boot(&blocked).inner.lock().unwrap())["agent_active"],
            json!(true)
        );

        // On is only on when it is stored.
        let on = args(&root, json!({ "activate": true }));
        let said = store_agent_settings(&main_window(), &mut root, &on).unwrap_err();
        assert!(
            said.contains("設定沒有儲存") && !said.contains("已經關閉"),
            "{said}"
        );
        assert_eq!(page(&root), expected);

        // The next save that works stores it.
        stop.store(false, Ordering::Relaxed);
        store_settings(&mut root, "light".into(), "en".into(), None, None).unwrap();
        let disk: Value = serde_json::from_slice(&on_disk(&root)).unwrap();
        assert_eq!(disk["agent_active"], json!(false));
        assert_eq!(disk["agent"]["cli"]["live_approved"], json!(false));
    }
}

#[test]
fn live_goes_off_also_when_the_rest_of_the_change_is_refused() {
    let temp = TempFolder::new();
    for (refused, reason) in [
        (
            json!({ "activate": false, "codex_path": "short-name" }),
            "Codex 執行檔",
        ),
        (
            json!({ "activate": false, "selected": "unknown" }),
            "unknown",
        ),
    ] {
        let files = FakeFileSystem::new();
        let file = stored(&files, "codex", &temp.program("codex"));
        let host = boot(&files);
        let mut root = host.inner.lock().unwrap();
        let before = page(&root)["agent_cli"].clone();
        let off = args(&root, refused);
        let said = store_agent_settings(&main_window(), &mut root, &off).unwrap_err();
        assert!(
            said.contains("Live 現在已經關閉") && said.contains(reason),
            "{said}"
        );
        assert_eq!(page(&root)["agent_active"], json!(false));
        assert_eq!(page(&root)["agent_cli"], before);
        assert_eq!(on_disk(&root), file);
        // It was off already: nothing to say about Live.
        let said = store_agent_settings(&main_window(), &mut root, &off).unwrap_err();
        assert!(!said.contains("Live"), "{said}");
    }
}

#[test]
fn a_refused_change_of_the_project_or_tool_leaves_live_as_it_was() {
    let temp = TempFolder::new();
    let blocked = Blocked::default();
    stored(&blocked.files, "codex", &temp.program("codex"));
    let host = boot(&blocked);
    let mut root = host.inner.lock().unwrap();
    let before = page(&root);
    blocked.write.store(true, Ordering::Relaxed);
    let other = json!({ "activate": true, "codex_path": temp.program("other") });
    let other = args(&root, other);
    store_agent_settings(&main_window(), &mut root, &other).unwrap_err();
    let project = Some("/work/two".to_string());
    store_settings(&mut root, "dark".into(), "en".into(), project, None).unwrap_err();
    assert_eq!(page(&root), before);
    assert_eq!(before["agent_active"], json!(true));
}

#[test]
fn with_a_file_that_was_not_read_the_restart_is_the_first_reason() {
    let temp = TempFolder::new();
    let blocked = Blocked::default();
    stored(&blocked.files, "codex", &temp.program("codex"));
    blocked.read.store(true, Ordering::Relaxed);
    let host = boot(&blocked);
    let mut root = host.inner.lock().unwrap();
    for activate in [true, false] {
        // The path of the default settings is a short name.
        let change = args(
            &root,
            json!({ "activate": activate, "codex_path": "short" }),
        );
        let said = store_agent_settings(&main_window(), &mut root, &change).unwrap_err();
        assert!(
            said.contains("重新啟動程式") && !said.contains("執行檔"),
            "{said}"
        );
        assert_eq!(page(&root)["agent_active"], json!(false));
    }
}
