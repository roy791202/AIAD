use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use eluslot_adapters::compose::boxed_deploy_fake;
use eluslot_adapters::{BoxedPorts, FakeFileSystem};
use eluslot_ports::{FileSystemPort, FolderIdentityPort, PathPort, PortError};
use serde_json::{json, Value};

use crate::settings::{same_project, HostSettings, HOST_SETTINGS_FILE, HOST_SETTINGS_VERSION};
use crate::{CompositionRoot, FolderChecks, APP_NAME};

const TOOLS: [(&str, &str, &str); 4] = [
    ("Claude", "claude", "Claude"),
    ("CursorAgent", "cursor_agent", "cursor-agent"),
    ("Codex", "codex", "Codex"),
    ("Antigravity", "antigravity", "Antigravity"),
];

/// Files of which some operations fail.
#[derive(Clone, Default)]
struct Files {
    inner: FakeFileSystem,
    unreadable: Arc<AtomicBool>,
    unwritable: bool,
}

impl FileSystemPort for Files {
    fn exists(&self, path: &str) -> Result<bool, PortError> {
        // As the real one: what cannot be read is reported as missing.
        Ok(!self.unreadable.load(Ordering::Relaxed) && self.inner.exists(path)?)
    }
    fn read_to_string(&self, path: &str) -> Result<String, PortError> {
        self.read(path)
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
    }
    fn read(&self, path: &str) -> Result<Vec<u8>, PortError> {
        if self.unreadable.load(Ordering::Relaxed) {
            return Err(PortError::PermissionDenied(path.into()));
        }
        self.inner.read(path)
    }
    fn write_atomic(&self, path: &str, contents: &[u8]) -> Result<(), PortError> {
        if self.unwritable {
            return Err(PortError::PermissionDenied(path.into()));
        }
        self.inner.write_atomic(path, contents)
    }
    fn create_new(&self, path: &str, contents: &[u8]) -> Result<(), PortError> {
        if self.unwritable {
            return Err(PortError::PermissionDenied(path.into()));
        }
        self.inner.create_new(path, contents)
    }
    fn create_dir_all(&self, path: &str) -> Result<(), PortError> {
        if self.unwritable {
            return Err(PortError::PermissionDenied(path.into()));
        }
        self.inner.create_dir_all(path)
    }
    fn is_file(&self, path: &str) -> Result<bool, PortError> {
        self.inner.is_file(path)
    }
    fn remove_file(&self, path: &str) -> Result<(), PortError> {
        self.inner.remove_file(path)
    }
}

fn settings_path() -> String {
    let path = BoxedPorts::fake().path;
    path.join(&path.config_dir(APP_NAME).unwrap(), &[HOST_SETTINGS_FILE])
}

/// The app, when it has looked at the project folder.
fn boot(files: &Files) -> CompositionRoot {
    let mut root = just_started(files);
    if root.live_waits() {
        let _ = look(&mut root);
    }
    root
}

/// What is asked before every start of a tool, and once after the start of the app.
fn look(root: &mut CompositionRoot) -> Result<(), String> {
    let asked = root.live_check().unwrap();
    let found = FolderChecks::new(root.ports.folders.clone()).ask(&asked.project);
    root.finish_live_check(&asked, &found)
}

fn just_started(files: &Files) -> CompositionRoot {
    let mut ports = BoxedPorts::fake();
    ports.fs = Box::new(files.clone());
    ports.folders = Arc::new(files.inner.clone());
    CompositionRoot::boot_with_ports_deploy_labels(ports, boxed_deploy_fake(), false, None)
        .expect("the app starts")
}

fn holding(bytes: impl AsRef<[u8]>) -> Files {
    let files = Files::default();
    files.inner.seed(&settings_path(), bytes);
    files
}

fn on_disk(files: &Files) -> Vec<u8> {
    files.inner.read(&settings_path()).unwrap()
}

/// As [`FakeFileSystem`] tells this folder from others.
fn folder_of(path: &str) -> String {
    FakeFileSystem::new().folder_identity(path).unwrap()
}

/// Settings in which no value is a default.
fn own() -> Value {
    json!({
        "version": HOST_SETTINGS_VERSION, "ui_theme": "dark", "locale": "zh-TW",
        "project_root": "/work/one", "board_path": "boards/one.json", "agent_active": true,
        "live_folder": folder_of("/work/one"),
        "agent": {
            "cli": {
                "selected": "Codex", "live_approved": true,
                "claude": { "path": "/tools/claude.exe", "args": ["-a"] },
                "cursor_agent": { "path": "/tools/cursor.exe", "args": ["-b"] },
                "codex": { "path": "/tools/codex.exe", "args": ["-c"] },
                "antigravity": { "path": "/tools/anti.exe", "args": ["-d"] },
            },
            "mcp": {
                "transport": "LocalHttpSse", "server_name": "team", "endpoint": "http://127.0.0.1:3920/sse",
                "approved_tools": ["read"], "secret_token": "own-secret",
            },
        },
    })
}

fn with(pointer: &str, value: Value) -> Value {
    let mut settings = own();
    *settings.pointer_mut(pointer).unwrap() = value;
    settings
}

fn in_memory(root: &CompositionRoot) -> Value {
    serde_json::to_value(root.host_settings()).unwrap()
}

/// As it is when Live is off.
fn live_off(mut settings: Value) -> Value {
    settings["agent_active"] = json!(false);
    settings["agent"]["cli"]["live_approved"] = json!(false);
    settings["live_folder"] = json!("");
    settings
}

/// Starting, loading a board and closing change nothing on the disk.
fn start_and_close(files: &Files) -> CompositionRoot {
    let before = on_disk(files);
    let mut root = boot(files);
    let mut next = root.host_settings().clone();
    next.board_path = "boards/loaded.json".into();
    root.set_host_settings_unasked(next).unwrap();
    assert_eq!(root.host_settings().board_path, "boards/loaded.json");
    root.shutdown().unwrap();
    assert!(root.lifecycle.is_stopped());
    assert_eq!(on_disk(files), before, "the file is as it was");
    assert_eq!(files.inner.write_count(), 0);
    boot(files)
}

#[test]
fn a_missing_tool_turns_live_off_for_this_session_only() {
    for (selected, key, name) in TOOLS {
        for path in ["/gone/tool.exe", "", "  "] {
            let mut stored = with("/agent/cli/selected", json!(selected));
            stored["agent"]["cli"][key]["path"] = json!(path);
            let files = holding(stored.to_string());
            let root = start_and_close(&files);
            assert_eq!(in_memory(&root), live_off(stored));
            assert!(!root.host_settings().cli_settings_for_exec().live_approved);
            let notice = root.start_notice().unwrap();
            assert!(notice.contains("Live") && notice.contains(name), "{notice}");
            let reason = if path.trim().is_empty() { "還沒有填路徑" } else { "找不到" };
            assert!(notice.contains(reason), "{notice}");
        }
    }
}

#[test]
fn a_wrong_connection_turns_live_off_for_this_session_only() {
    for endpoint in ["", "http://127.0.0.1:8788/sse", "http://127.0.0.1:8787"] {
        let stored = with("/agent/mcp/endpoint", json!(endpoint));
        let files = holding(stored.to_string());
        files.inner.seed("/tools/codex.exe", b"");
        let root = start_and_close(&files);
        assert_eq!(in_memory(&root), live_off(stored));
        assert!(root.start_notice().unwrap().contains("MCP"));
    }
}

#[test]
fn valid_settings_start_as_they_are_and_without_a_notice() {
    for stored in [own(), live_off(with("/agent/cli/codex/path", json!("/gone.exe")))] {
        let files = holding(stored.to_string());
        files.inner.seed("/tools/codex.exe", b"");
        let before = on_disk(&files);
        let mut root = boot(&files);
        assert_eq!(in_memory(&root), stored);
        assert_eq!(root.start_notice(), None);
        root.shutdown().unwrap();
        assert_eq!(on_disk(&files), before);
        // A board that the app loads is stored, as before.
        let mut root = boot(&files);
        let mut next = root.host_settings().clone();
        next.board_path = "boards/loaded.json".into();
        root.set_host_settings_unasked(next).unwrap();
        assert_eq!(boot(&files).host_settings().board_path, "boards/loaded.json");
    }
}

#[test]
fn a_further_check_of_the_tool_can_turn_live_off() {
    let files = holding(own().to_string());
    files.inner.seed("/tools/codex.exe", b"");
    let mut root = boot(&files);
    root.check_live_tool(&|path| {
        assert_eq!(path, "/tools/codex.exe");
        Ok(())
    });
    assert!(root.host_settings().agent_active && root.start_notice().is_none());
    root.check_live_tool(&|_| Err("這個路徑不是檔案".into()));
    assert_eq!(in_memory(&root), live_off(own()));
    let notice = root.start_notice().unwrap();
    assert!(notice.contains("Codex 執行檔：這個路徑不是檔案"), "{notice}");
    // Live is off now: nothing to check.
    root.check_live_tool(&|_| panic!("not asked"));
    assert_eq!(root.start_notice().unwrap(), notice);
    root.shutdown().unwrap();
    assert_eq!(on_disk(&files), own().to_string().into_bytes());
}

#[test]
fn live_can_be_turned_on_again_when_the_path_is_valid() {
    let files = holding(own().to_string());
    let mut root = boot(&files);
    let mut next = root.host_settings().clone();
    assert!(next.try_activate_agent(root.fs()).is_err(), "still missing");
    files.inner.seed("/tools/codex.exe", b"");
    next.try_activate_agent(root.fs()).unwrap();
    next.live_folder = folder_of("/work/one");
    root.set_host_settings(next).unwrap();
    assert_eq!(root.start_notice(), None);
    assert_eq!(in_memory(&boot(&files)), own());
}

#[test]
fn a_saved_setting_keeps_the_notice_until_the_tool_settings_change() {
    let files = holding(own().to_string());
    let mut root = boot(&files);
    let mut next = root.host_settings().clone();
    next.ui_theme = "light".into();
    root.set_host_settings(next.clone()).unwrap();
    assert!(root.start_notice().is_some());
    let mut stored = live_off(own());
    stored["ui_theme"] = json!("light");
    assert_eq!(serde_json::from_slice::<Value>(&on_disk(&files)).unwrap(), stored);
    assert_eq!(files.inner.write_count(), 1, "the file is not damaged, no copy");
    next.agent.cli.codex.path = "/tools/new.exe".into();
    root.set_host_settings(next).unwrap();
    assert_eq!(root.start_notice(), None);
}

fn damaged() -> Vec<Vec<u8>> {
    let whole = own().to_string();
    [
        "", "   ", "{", "null", "[]", "5", "\"text\"", "not json",
        &whole[..whole.len() / 2],
    ]
    .iter()
    .map(|text| text.as_bytes().to_vec())
    .chain([vec![0xff, 0xfe, 0x00], vec![0; 64]])
    .collect()
}

#[test]
fn a_damaged_file_starts_with_defaults_and_stays() {
    for bytes in damaged() {
        let files = holding(&bytes);
        let root = start_and_close(&files);
        assert_eq!(root.host_settings(), &HostSettings::defaults());
        let notice = root.start_notice().unwrap();
        assert!(notice.contains(&settings_path()), "{notice}");
        assert!(notice.contains("預設"), "{notice}");
    }
}

#[test]
fn a_save_over_a_damaged_file_keeps_a_copy_of_it() {
    let copy = |n: u32| format!("{}.old-{n}", settings_path());
    for bytes in damaged() {
        let files = holding(&bytes);
        files.inner.seed(&copy(1), b"an earlier copy");
        let mut root = boot(&files);
        let mut next = root.host_settings().clone();
        next.ui_theme = "dark".into();
        root.set_host_settings(next.clone()).unwrap();
        assert_eq!(files.inner.read(&copy(1)).unwrap(), b"an earlier copy");
        assert_eq!(files.inner.read(&copy(2)).unwrap(), bytes);
        assert_eq!(root.start_notice(), None);
        // The next save is an ordinary one.
        next.ui_theme = "light".into();
        root.set_host_settings(next).unwrap();
        assert!(files.inner.read(&copy(3)).is_err());
        let again = boot(&files);
        assert_eq!((again.host_settings().ui_theme.as_str(), again.start_notice()), ("light", None));
    }
}

#[test]
fn a_save_without_a_copy_does_not_touch_a_damaged_file() {
    let mut files = holding("{");
    files.unwritable = true;
    let mut root = boot(&files);
    let next = HostSettings { ui_theme: "dark".into(), ..HostSettings::defaults() };
    assert!(root.set_host_settings(next).is_err());
    assert_eq!(on_disk(&files), b"{");
    assert_eq!(root.host_settings().ui_theme, "system");
    assert!(root.start_notice().is_some());
}

#[test]
fn an_unreadable_file_starts_with_defaults_and_is_never_replaced() {
    let files = holding(own().to_string());
    files.unreadable.store(true, Ordering::Relaxed);
    let mut root = start_and_close(&files);
    assert_eq!(root.host_settings(), &HostSettings::defaults());
    let notice = root.start_notice().unwrap();
    assert!(notice.contains(&settings_path()) && notice.contains("重新啟動程式"), "{notice}");
    assert!(!notice.contains("舊檔"), "{notice}");
    // Also not when it can be read again: the app does not know what is in it.
    for unreadable in [true, false] {
        files.unreadable.store(unreadable, Ordering::Relaxed);
        let next = root.host_settings().clone();
        let error = root.set_host_settings(next).unwrap_err().to_string();
        assert!(error.contains("重新啟動程式"), "{error}");
        assert_eq!(on_disk(&files), own().to_string().into_bytes());
        assert_eq!(files.inner.write_count(), 0);
        assert!(files.inner.read(&format!("{}.old-1", settings_path())).is_err());
    }
    files.inner.seed("/tools/codex.exe", b"");
    let again = boot(&files);
    assert_eq!((in_memory(&again), again.start_notice()), (own(), None));
}

#[test]
fn without_a_place_for_the_file_the_app_starts_and_says_so() {
    let files = Files { unwritable: true, ..Files::default() };
    let mut root = boot(&files);
    assert_eq!(root.host_settings(), &HostSettings::defaults());
    let notice = root.start_notice().unwrap();
    assert!(notice.contains("無法建立") && notice.contains(&settings_path()), "{notice}");
    root.shutdown().unwrap();
}

/// A computer that does not say where settings belong.
struct NoPlace;

impl PathPort for NoPlace {
    fn config_dir(&self, _: &str) -> Result<String, PortError> {
        Err(PortError::Other("no home".into()))
    }
    fn cache_dir(&self, _: &str) -> Result<String, PortError> {
        Err(PortError::Other("no home".into()))
    }
    fn join(&self, base: &str, parts: &[&str]) -> String {
        format!("{base}/{}", parts.join("/"))
    }
    fn normalize(&self, path: &str) -> String {
        path.into()
    }
}

#[test]
fn without_a_folder_for_settings_the_app_starts_and_writes_nowhere() {
    let files = Files::default();
    let mut ports = BoxedPorts::fake();
    ports.fs = Box::new(files.clone());
    ports.path = Box::new(NoPlace);
    let mut root =
        CompositionRoot::boot_with_ports_deploy_labels(ports, boxed_deploy_fake(), false, None)
            .unwrap();
    assert!(root.start_notice().unwrap().contains("找不到存放設定的資料夾"));
    let next = root.host_settings().clone();
    assert!(root.set_host_settings(next).is_err());
    assert_eq!(files.inner.write_count(), 0);
}

#[test]
fn a_damaged_file_that_is_gone_later_needs_no_copy() {
    let files = holding("{");
    let mut root = boot(&files);
    files.inner.remove_file(&settings_path()).unwrap();
    let next = root.host_settings().clone();
    root.set_host_settings(next).unwrap();
    assert_eq!(root.start_notice(), None);
    assert!(files.inner.read(&format!("{}.old-1", settings_path())).is_err());
}

#[test]
fn after_a_save_by_the_user_a_loaded_board_is_stored_again() {
    for stored in [own().to_string(), "{".into()] {
        let files = holding(stored);
        let mut root = boot(&files);
        let mut next = root.host_settings().clone();
        root.set_host_settings(next.clone()).unwrap();
        next.board_path = "boards/loaded.json".into();
        root.set_host_settings_unasked(next).unwrap();
        assert_eq!(boot(&files).host_settings().board_path, "boards/loaded.json");
    }
}

#[test]
fn an_unasked_change_follows_the_same_rules() {
    let mut root = boot(&holding(own().to_string()));
    let before = root.host_settings().clone();
    let wrong = HostSettings { board_path: "http://x".into(), ..before.clone() };
    assert!(root.set_host_settings_unasked(wrong).is_err());
    assert_eq!(root.host_settings(), &before);
    root.shutdown().unwrap();
    assert!(root.set_host_settings_unasked(before).is_err());
}

#[test]
fn a_wrong_value_is_replaced_alone_and_named() {
    for (pointer, value) in [
        ("/version", json!("four")),
        ("/ui_theme", json!("neon")),
        ("/ui_theme", json!(3)),
        ("/locale", json!("")),
        ("/locale", Value::Null),
        ("/project_root", json!("https://example.com/p")),
        ("/board_path", json!("http://127.0.0.1:8788/")),
        ("/board_path", json!(["a"])),
    ] {
        let stored = with(pointer, value);
        let files = holding(stored.to_string());
        files.inner.seed("/tools/codex.exe", b"");
        let root = start_and_close(&files);
        let mut expected = own();
        let defaults = serde_json::to_value(HostSettings::defaults()).unwrap();
        *expected.pointer_mut(pointer).unwrap() = defaults.pointer(pointer).unwrap().clone();
        assert_eq!(in_memory(&root), expected, "{pointer}");
        let notice = root.start_notice().unwrap();
        assert!(notice.contains(&pointer[1..].replace('/', ".")), "{notice}");
        assert!(notice.contains(&settings_path()), "{notice}");
    }
}

#[test]
fn a_wrong_tool_value_also_turns_live_off() {
    for (pointer, value) in [
        ("/agent/cli/selected", json!("OtherTool")),
        ("/agent/cli/claude/path", json!(7)),
        ("/agent/cli/codex/args", json!("-c")),
        ("/agent/mcp/transport", json!("Pigeon")),
        ("/agent/mcp/secret_token", json!({ "hidden": "own-secret" })),
        ("/agent_active", json!("yes")),
    ] {
        let stored = with(pointer, value);
        let files = holding(stored.to_string());
        // Whatever tool is used instead, it must not start.
        files.inner.seed("/tools/claude.exe", b"");
        files.inner.seed("/tools/codex.exe", b"");
        files.inner.seed("claude", b"");
        let root = start_and_close(&files);
        let mut expected = live_off(own());
        let defaults = serde_json::to_value(HostSettings::defaults()).unwrap();
        *expected.pointer_mut(pointer).unwrap() = defaults.pointer(pointer).unwrap().clone();
        assert_eq!(in_memory(&root), expected, "{pointer}");
        let notice = root.start_notice().unwrap();
        assert!(notice.contains(&pointer[1..].replace('/', ".")), "{notice}");
        assert!(!notice.contains("own-secret"));
        assert_eq!(notice.contains("Live"), pointer != "/agent_active", "{notice}");
    }
    // A whole part that is something else.
    let files = holding(with("/agent", json!("none")).to_string());
    let root = start_and_close(&files);
    assert_eq!(root.host_settings().agent, HostSettings::defaults().agent);
    assert!(!root.host_settings().agent_active);
    assert_eq!(root.host_settings().locale, "zh-TW");
}

#[test]
fn an_older_file_keeps_what_it_has() {
    // Parts that were added later are missing.
    let files = holding(r#"{"version":1,"ui_theme":"dark","locale":"ja"}"#);
    let root = boot(&files);
    let expected = HostSettings {
        version: 1,
        ui_theme: "dark".into(),
        locale: "ja".into(),
        ..HostSettings::defaults()
    };
    assert_eq!((root.host_settings(), root.start_notice()), (&expected, None));

    for (pointer, key, live) in [
        ("", "version", true),
        ("", "ui_theme", true),
        ("/agent/cli", "antigravity", false),
        ("/agent/cli/codex", "args", false),
        ("/agent/cli", "selected", false),
        ("/agent/mcp", "approved_tools", false),
        ("", "agent", false),
    ] {
        let mut stored = own();
        stored.pointer_mut(pointer).unwrap().as_object_mut().unwrap().remove(key);
        let files = holding(stored.to_string());
        for program in ["/tools/codex.exe", "/tools/claude.exe"] {
            files.inner.seed(program, b"");
        }
        let root = start_and_close(&files);
        let mut expected = if live { own() } else { live_off(own()) };
        let whole = format!("{pointer}/{key}");
        let defaults = serde_json::to_value(HostSettings::defaults()).unwrap();
        *expected.pointer_mut(&whole).unwrap() = defaults.pointer(&whole).unwrap().clone();
        assert_eq!(in_memory(&root), expected, "{whole}");
        assert!(root.start_notice().is_some(), "{whole}");
    }
}

#[test]
fn a_file_from_an_editor_starts() {
    let bytes = format!("\u{feff}{}", own());
    let files = holding(&bytes);
    files.inner.seed("/tools/codex.exe", b"");
    let mut root = boot(&files);
    assert_eq!((in_memory(&root), root.start_notice()), (own(), None));
    root.shutdown().unwrap();
    assert_eq!(on_disk(&files), bytes.into_bytes());
}

#[test]
fn a_file_with_more_than_this_version_knows_is_kept() {
    let more = |pointer: &str| {
        let mut file = own();
        file.pointer_mut(pointer).unwrap()["later"] = json!("own-secret");
        file
    };
    for stored in [
        with("/version", json!(HOST_SETTINGS_VERSION + 1)),
        more(""),
        more("/agent"),
        more("/agent/cli/codex"),
        more("/agent/mcp"),
    ] {
        let bytes = stored.to_string().into_bytes();
        let files = holding(&bytes);
        files.inner.seed("/tools/codex.exe", b"");
        let mut root = start_and_close(&files);
        // All that this version knows is used, Live too.
        let mut expected = own();
        expected["version"] = stored["version"].clone();
        assert_eq!(in_memory(&root), expected);
        let notice = root.start_notice().unwrap();
        for part in ["較新的版本", "舊檔", &settings_path()] {
            assert!(notice.contains(part), "{notice}");
        }
        assert!(!notice.contains("own-secret") && !notice.contains("Live"), "{notice}");
        let next = root.host_settings().clone();
        root.set_host_settings(next).unwrap();
        let copy = format!("{}.old-1", settings_path());
        assert_eq!(files.inner.read(&copy).unwrap(), bytes);
        assert_eq!(root.start_notice(), None);
    }
}

/// PD-SETTINGS-LIVE-SWITCH-01: the user says yes to Live for one project and one tool.
type Save = fn(&mut CompositionRoot, HostSettings) -> Result<(), crate::HostError>;
const SAVES: [Save; 2] = [
    CompositionRoot::set_host_settings,
    CompositionRoot::set_host_settings_unasked,
];

fn live_files(stored: &Value) -> Files {
    let files = holding(stored.to_string());
    for tool in ["claude", "cursor", "codex", "anti", "new"] {
        files.inner.seed(&format!("/tools/{tool}.exe"), b"");
    }
    files
}

fn changed(root: &CompositionRoot, pointer: &str, value: &str) -> HostSettings {
    let mut next = in_memory(root);
    *next.pointer_mut(pointer).unwrap() = json!(value);
    serde_json::from_value(next).unwrap()
}

#[test]
fn live_ends_with_the_project_or_tool_that_it_was_turned_on_for() {
    for (pointer, value, why) in [
        ("/project_root", "/work/two", "專案"),
        ("/project_root", "", "專案"),
        ("/agent/cli/selected", "Claude", "工具"),
        ("/agent/cli/codex/path", "/tools/new.exe", "工具"),
        // It would not be allowed with Live, which ends here.
        ("/agent/cli/codex/path", "/gone.exe", "工具"),
    ] {
        for save in SAVES {
            let files = live_files(&own());
            let mut root = boot(&files);
            assert!(root.host_settings().agent_active);
            let next = changed(&root, pointer, value);
            save(&mut root, next).unwrap();
            let expected = live_off(with(pointer, json!(value)));
            assert_eq!(in_memory(&root), expected, "{pointer}");
            assert_eq!(
                serde_json::from_slice::<Value>(&on_disk(&files)).unwrap(),
                expected
            );
            assert_eq!(files.inner.write_count(), 1, "both changes are one write");
            let notice = root.start_notice().unwrap();
            assert!(
                notice.contains("Live 已關閉") && notice.contains(why),
                "{notice}"
            );
        }
    }
}

#[test]
fn live_ends_with_the_tool_also_if_the_other_one_has_the_same_program() {
    let mut stored = own();
    stored["agent"]["cli"]["claude"] = stored["agent"]["cli"]["codex"].clone();
    let mut root = boot(&live_files(&stored));
    let next = changed(&root, "/agent/cli/selected", "Claude");
    root.set_host_settings(next).unwrap();
    assert!(!root.host_settings().agent_active);
}

#[test]
fn live_stays_when_something_else_is_saved() {
    for (pointer, value) in [
        ("/ui_theme", "light"),
        ("/board_path", "boards/other.json"),
        ("/project_root", "/work/one"),
        ("/agent/cli/claude/path", "/tools/new.exe"),
        ("/agent/mcp/server_name", "other"),
    ] {
        for save in SAVES {
            let files = live_files(&own());
            let mut root = boot(&files);
            let next = changed(&root, pointer, value);
            save(&mut root, next).unwrap();
            assert_eq!(in_memory(&root), with(pointer, json!(value)), "{pointer}");
            assert_eq!(root.start_notice(), None);
            assert_eq!(
                in_memory(&boot(&files)),
                with(pointer, json!(value)),
                "after a restart"
            );
        }
    }
}

#[test]
fn another_way_to_write_the_project_is_no_other_project() {
    let windows = cfg!(windows);
    for (one, other, same) in [
        ("/work/one", "/work/one", true),
        ("/work/one", "/work/one/", true),
        ("/work/one", " /work/one// ", true),
        ("/work/one", "/work/One", windows),
        ("/work/one", "\\work\\one\\", windows),
        ("C:/work/one", "c:\\Work\\ONE", windows),
        ("C:/", "C:\\", windows),
        ("/", "//", false),
        // Not the same folder, or not certain.
        ("C:/", "C:", false),
        ("/", "", false),
        ("/work/one", "/work/one.", false),
        ("/work/one", "/work/one2", false),
        ("/work/one", "/work/two/../one", false),
        ("/work/one", "/work//one", false),
        ("/work/k", "/work/\u{212a}", false),
        ("/work/\u{e9}", "/work/\u{c9}", false),
        ("", "/work/one", false),
    ] {
        assert_eq!(same_project(one, other), same, "{one:?} {other:?}");
        assert_eq!(same_project(other, one), same, "{other:?} {one:?}");
        if one == "/work/one" && !other.is_empty() {
            for save in SAVES {
                let files = live_files(&own());
                let mut root = boot(&files);
                let next = changed(&root, "/project_root", other);
                save(&mut root, next).unwrap();
                assert_eq!(root.host_settings().agent_active, same, "{other:?}");
                assert_eq!(root.start_notice().is_none(), same, "{other:?}");
                assert_eq!(root.host_settings().project_root, other);
            }
        }
    }
}

/// Another folder at the path of the project, and what is said about it.
fn replaced() -> [(Result<&'static str, PortError>, &'static str); 3] {
    [
        (Ok("another one"), "已經不是開啟 Live 時的那一個"),
        (Err(PortError::NotFound("/work/one".into())), "找不到專案資料夾"),
        (Err(PortError::PermissionDenied("/work/one".into())), "無法確認專案資料夾"),
    ]
}

#[test]
fn live_ends_when_another_folder_is_at_the_path_of_the_project() {
    for (now, why) in replaced() {
        // Seen before a start of a tool.
        let files = live_files(&own());
        let mut root = boot(&files);
        assert_eq!(look(&mut root), Ok(()));
        assert_eq!((in_memory(&root), files.inner.write_count()), (own(), 0));
        files.inner.set_folder_identity("/work/one", now.clone());
        let said = look(&mut root).unwrap_err();
        assert!(said.contains("Live 已關閉") && said.contains(why), "{said}");
        assert_eq!(in_memory(&root), live_off(own()));
        assert_eq!(root.start_notice(), Some(said));
        // Also when the folder is back, and after a restart.
        files.inner.set_folder_identity("/work/one", Ok(&folder_of("/work/one")));
        assert_eq!(in_memory(&boot(&files)), live_off(own()));

        // Seen at the start of the app. The file stays.
        let files = live_files(&own());
        files.inner.set_folder_identity("/work/one", now.clone());
        let root = start_and_close(&files);
        assert_eq!(in_memory(&root), live_off(own()));
        assert!(root.start_notice().unwrap().contains(why));

        // When something else is saved nobody looks; that does not confirm the new folder.
        for save in SAVES {
            let files = live_files(&own());
            let mut root = boot(&files);
            files.inner.set_folder_identity("/work/one", now.clone());
            let next = changed(&root, "/ui_theme", "light");
            save(&mut root, next).unwrap();
            assert_eq!(in_memory(&root), with("/ui_theme", json!("light")));
            assert_eq!(files.inner.write_count(), 1);
            assert!(look(&mut root).unwrap_err().contains(why));
            assert_eq!(in_memory(&root), live_off(with("/ui_theme", json!("light"))));
        }
    }
}

#[test]
fn live_ends_also_if_that_cannot_be_stored() {
    let mut files = live_files(&own());
    files.unwritable = true;
    let mut root = boot(&files);
    files.inner.set_folder_identity("/work/one", Ok("another one"));
    let said = look(&mut root).unwrap_err();
    assert_eq!(in_memory(&root), live_off(own()));
    assert_eq!(root.start_notice(), Some(said));
    assert_eq!(on_disk(&files), own().to_string().into_bytes());
    assert_eq!(in_memory(&boot(&files)), live_off(own()), "after a restart");
}

#[test]
fn live_from_an_older_version_is_not_confirmed() {
    let mut without = own();
    without.as_object_mut().unwrap().remove("live_folder");
    for stored in [without, with("/live_folder", json!("")), with("/live_folder", json!(7))] {
        let root = start_and_close(&live_files(&stored));
        assert_eq!(in_memory(&root), live_off(own()));
        let notice = root.start_notice().unwrap();
        assert!(notice.contains("還沒有確認過這個專案資料夾"), "{notice}");
    }
    // Live off: there is nothing to confirm and nothing to say.
    let mut off = live_off(own());
    off.as_object_mut().unwrap().remove("live_folder");
    let root = boot(&live_files(&off));
    assert_eq!((in_memory(&root), root.start_notice()), (live_off(own()), None));
}

#[test]
fn live_is_turned_on_only_with_a_folder() {
    let turn_on = |root: &mut CompositionRoot, folder: &str| {
        let mut next = root.host_settings().clone();
        next.try_activate_agent(root.fs()).unwrap();
        next.live_folder = folder.into();
        root.set_host_settings(next)
    };
    let files = live_files(&live_off(own()));
    let mut root = boot(&files);
    let said = turn_on(&mut root, "").unwrap_err().to_string();
    assert_eq!(said, "還沒有確認過這個專案資料夾");
    assert_eq!((in_memory(&root), files.inner.write_count()), (live_off(own()), 0));
    files.inner.set_folder_identity("/work/one", Ok("another one"));
    turn_on(&mut root, "another one").unwrap();
    assert_eq!(root.host_settings().live_folder, "another one");
    assert_eq!(look(&mut root), Ok(()));
    assert_eq!(in_memory(&boot(&files)), in_memory(&root), "after a restart");
    // While Live is on, no change brings another folder.
    turn_on(&mut root, "a third one").unwrap();
    assert_eq!(root.host_settings().live_folder, "another one");
}

#[test]
fn until_the_folder_is_checked_live_is_off_here_and_on_in_the_file() {
    let files = live_files(&own());
    let mut root = just_started(&files);
    assert!(root.live_waits());
    assert_eq!((in_memory(&root), root.start_notice()), (live_off(own()), None));
    assert_eq!(serde_json::to_value(root.stored_settings()).unwrap(), own());
    assert_eq!(look(&mut root), Ok(()));
    assert!(!root.live_waits());
    assert_eq!((in_memory(&root), root.start_notice()), (own(), None));
    assert_eq!(files.inner.write_count(), 0);

    for save in SAVES {
        // Another setting is saved meanwhile.
        let files = live_files(&own());
        let mut root = just_started(&files);
        let stored = with("/ui_theme", json!("light"));
        let next = changed(&root, "/ui_theme", "light");
        save(&mut root, next).unwrap();
        assert_eq!((in_memory(&root), root.live_waits()), (live_off(stored.clone()), true));
        assert_eq!(serde_json::from_slice::<Value>(&on_disk(&files)).unwrap(), stored);
        // A change that Live does not allow is refused, as when it is on.
        let wrong = changed(&root, "/agent/mcp/endpoint", "");
        save(&mut root, wrong).unwrap_err();
        assert_eq!(look(&mut root), Ok(()));
        assert_eq!(in_memory(&root), stored);

        // Another project or tool meanwhile.
        for (pointer, value, why) in [
            ("/project_root", "/work/two", "專案"),
            ("/agent/cli/selected", "Claude", "工具"),
            ("/agent/cli/codex/path", "/tools/new.exe", "工具"),
        ] {
            let files = live_files(&own());
            let mut root = just_started(&files);
            let asked = root.live_check().unwrap();
            let next = changed(&root, pointer, value);
            save(&mut root, next).unwrap();
            let ended = live_off(with(pointer, json!(value)));
            assert_eq!((in_memory(&root), root.live_waits()), (ended.clone(), false));
            assert_eq!(serde_json::from_slice::<Value>(&on_disk(&files)).unwrap(), ended);
            let notice = root.start_notice();
            assert!(notice.as_ref().unwrap().contains(why), "{notice:?}");
            let late = root.finish_live_check(&asked, &Ok(folder_of("/work/one")));
            assert!(late.unwrap_err().contains("剛剛已經改變"));
            assert_eq!((in_memory(&root), root.start_notice()), (ended, notice));
        }
    }
}

#[test]
fn a_tool_that_cannot_be_used_ends_live_also_before_the_folder_is_checked() {
    let files = live_files(&own());
    let mut root = just_started(&files);
    let asked = root.live_check().unwrap();
    root.check_live_tool(&|_| Err("這個路徑不是檔案".into()));
    assert!(!root.live_waits());
    root.finish_live_check(&asked, &Ok(folder_of("/work/one"))).unwrap_err();
    assert_eq!(in_memory(&root), live_off(own()));
    assert!(root.start_notice().unwrap().contains("這個路徑不是檔案"));
}

/// The answer comes late: Live was turned off, or is for something else now.
#[test]
fn an_answer_to_an_earlier_question_changes_nothing() {
    type Change = fn(&mut CompositionRoot);
    let off: Change = |root| {
        assert!(root.end_live_now());
        let next = root.host_settings().clone();
        root.set_host_settings(next).unwrap();
    };
    let on_again: Change = |root| {
        root.end_live_now();
        let mut next = root.host_settings().clone();
        next.try_activate_agent(root.fs()).unwrap();
        next.live_folder = "another one".into();
        root.set_host_settings(next).unwrap();
    };
    let other_project: Change = |root| {
        let next = changed(root, "/project_root", "/work/two");
        root.set_host_settings(next).unwrap();
    };
    for start in [boot, just_started] {
        for change in [off, on_again, other_project] {
            for found in [Ok(folder_of("/work/one")), Ok("x".into()), Err("slow")] {
                let files = live_files(&own());
                let mut root = start(&files);
                let asked = root.live_check().unwrap();
                change(&mut root);
                let before = (in_memory(&root), root.start_notice(), on_disk(&files));
                let said = root.finish_live_check(&asked, &found).unwrap_err();
                assert!(said.contains("剛剛已經改變"), "{said}");
                let after = (in_memory(&root), root.start_notice(), on_disk(&files));
                assert_eq!(before, after);
                assert!(!root.live_waits());
                files.inner.set_folder_identity("/work/one", Ok("another one"));
                assert_eq!(in_memory(&boot(&files))["agent_active"], before.0["agent_active"]);
            }
        }
    }
}

#[test]
fn a_folder_that_does_not_answer_ends_live() {
    let files = live_files(&own());
    let mut root = just_started(&files);
    let asked = root.live_check().unwrap();
    let said = root.finish_live_check(&asked, &Err("專案資料夾太久沒有回應")).unwrap_err();
    assert!(said.starts_with("Live 已關閉，因為專案資料夾太久沒有回應"), "{said}");
    assert_eq!((in_memory(&root), root.start_notice()), (live_off(own()), Some(said)));
    // The file stays: the drive may be there at the next start.
    assert_eq!(files.inner.write_count(), 0);
    assert_eq!(in_memory(&boot(&files)), own());
}

#[test]
fn a_change_that_is_not_stored_leaves_live_as_it_was() {
    let mut files = live_files(&own());
    files.unwritable = true;
    let mut root = boot(&files);
    let next = changed(&root, "/project_root", "/work/two");
    assert!(root.set_host_settings(next).is_err());
    let wrong = changed(&root, "/project_root", "https://example.com");
    assert!(root.set_host_settings(wrong).is_err());
    assert_eq!(in_memory(&root), own());
    assert_eq!(root.start_notice(), None);
}

#[test]
fn live_can_be_turned_on_for_the_new_project_and_the_notice_goes() {
    let files = live_files(&own());
    let mut root = boot(&files);
    let next = changed(&root, "/project_root", "/work/two");
    root.set_host_settings(next).unwrap();
    // Another save keeps the notice, also for another project: Live is still off.
    let next = changed(&root, "/project_root", "/work/three");
    root.set_host_settings(next).unwrap();
    assert!(root.start_notice().unwrap().contains("專案"));
    let mut next = root.host_settings().clone();
    next.try_activate_agent(root.fs()).unwrap();
    next.live_folder = folder_of("/work/three");
    root.set_host_settings(next).unwrap();
    assert_eq!(root.start_notice(), None);
    assert_eq!(
        in_memory(&boot(&files)),
        {
            let mut stored = with("/project_root", json!("/work/three"));
            stored["live_folder"] = json!(folder_of("/work/three"));
            stored
        }
    );
}

#[test]
fn live_also_ends_while_the_file_cannot_be_used_as_it_is() {
    let files = live_files(&with("/locale", json!("")));
    let before = on_disk(&files);
    let mut root = boot(&files);
    assert!(root.host_settings().agent_active);
    let other = changed(&root, "/board_path", "boards/other.json");
    root.set_host_settings_unasked(other).unwrap();
    assert!(root.host_settings().agent_active);
    let next = changed(&root, "/project_root", "/work/two");
    root.set_host_settings_unasked(next).unwrap();
    assert!(!root.host_settings().agent_active);
    for _ in 0..2 {
        let notice = root.start_notice().unwrap();
        assert!(
            notice.contains("換了專案") && notice.contains("locale"),
            "{notice}"
        );
        let other = changed(&root, "/board_path", "boards/more.json");
        root.set_host_settings_unasked(other).unwrap();
    }
    assert_eq!(on_disk(&files), before);
}

#[test]
fn live_stays_off_while_the_file_is_not_known() {
    let files = live_files(&own());
    files.unreadable.store(true, Ordering::Relaxed);
    let mut root = boot(&files);
    // Also when it can be read again.
    files.unreadable.store(false, Ordering::Relaxed);
    let notice = root.start_notice();
    assert!(!root.host_settings().agent_active);
    let on: HostSettings = serde_json::from_value(own()).unwrap();
    let mut off = on.clone();
    off.revoke_agent_live();
    for next in [on, off, changed(&root, "/project_root", "/work/two")] {
        let error = root.set_host_settings(next).unwrap_err().to_string();
        assert!(error.contains("重新啟動程式"), "{error}");
        assert_eq!(root.host_settings(), &HostSettings::defaults());
        assert_eq!(root.start_notice(), notice);
    }
    assert_eq!(on_disk(&files), own().to_string().into_bytes());
    assert_eq!(files.inner.write_count(), 0);
}

#[test]
fn the_save_that_ends_live_also_keeps_a_copy_first() {
    let stored = with("/version", json!(HOST_SETTINGS_VERSION + 1));
    let copy = format!("{}.old-1", settings_path());
    for (pointer, value, ends) in [
        ("/agent_active", json!(false), false),
        ("/project_root", json!("/work/two"), true),
        ("/agent/cli/selected", json!("Claude"), true),
        ("/agent/cli/codex/path", json!("/tools/new.exe"), true),
    ] {
        let next = |root: &CompositionRoot| {
            let mut next = in_memory(root);
            *next.pointer_mut(pointer).unwrap() = value.clone();
            serde_json::from_value::<HostSettings>(next).unwrap()
        };
        let files = live_files(&stored);
        let mut root = boot(&files);
        assert!(root.host_settings().agent_active);
        let asked = next(&root);
        root.set_host_settings(asked).unwrap();
        assert!(!root.host_settings().agent_active, "{pointer}");
        assert_eq!(
            files.inner.read(&copy).unwrap(),
            stored.to_string().into_bytes()
        );
        let disk: Value = serde_json::from_slice(&on_disk(&files)).unwrap();
        assert_eq!(disk, in_memory(&root));
        assert_eq!(disk.pointer(pointer), Some(&value));
        let notice = root.start_notice();
        assert_eq!(notice.is_some(), ends, "{notice:?}");
        assert!(
            !notice.unwrap_or_default().contains("較新的版本"),
            "it is done"
        );

        // Without the copy nothing changes.
        let mut files = live_files(&stored);
        files.unwritable = true;
        let mut root = boot(&files);
        let (before, notice) = (in_memory(&root), root.start_notice());
        let asked = next(&root);
        root.set_host_settings(asked).unwrap_err();
        assert_eq!((in_memory(&root), root.start_notice()), (before, notice));
        assert_eq!(on_disk(&files), stored.to_string().into_bytes());
    }
}

#[test]
fn what_is_said_of_the_file_and_of_live_is_shown_together() {
    let files = live_files(&with("/version", json!(HOST_SETTINGS_VERSION + 1)));
    let mut root = boot(&files);
    let of_file = root.start_notice().unwrap();
    let next = changed(&root, "/project_root", "/work/two");
    root.set_host_settings_unasked(next).unwrap();
    let both = root.start_notice().unwrap();
    let of_live = both.strip_prefix(&format!("{of_file}\n")).unwrap();
    assert!(
        of_live.starts_with("Live 已關閉，因為換了專案"),
        "{of_live}"
    );
    assert_eq!(files.inner.write_count(), 0);
    let next = changed(&root, "/ui_theme", "light");
    root.set_host_settings(next).unwrap();
    assert_eq!(
        root.start_notice().as_deref(),
        Some(of_live),
        "the file is stored now"
    );
}

/// S-BOARD-LIVE-JSON-02-5: the board path is the one thing that is stored at the start.
#[test]
fn in_a_healthy_file_only_the_board_path_changes() {
    let files = holding(own().to_string());
    files.inner.seed("/tools/codex.exe", b"");
    let mut root = boot(&files);
    let mut next = root.host_settings().clone();
    next.board_path = "docs/board.json".into();
    root.set_host_settings_unasked(next).unwrap();
    root.shutdown().unwrap();
    let disk: Value = serde_json::from_slice(&on_disk(&files)).unwrap();
    assert_eq!(disk, with("/board_path", json!("docs/board.json")));
    assert!(files.inner.read(&format!("{}.old-1", settings_path())).is_err());
}
