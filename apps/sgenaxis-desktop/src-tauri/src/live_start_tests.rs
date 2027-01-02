//! PD-SETTINGS-LIVE-SWITCH-01: no command starts a tool that the host does not allow now.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use eluslot_adapters::{FakeFileSystem, FakeProcess, StdFileSystem};
use eluslot_ports::{
    FileSystemPort, FolderIdentityPort, PortError, ProcessId, ProcessOutput, ProcessPort,
};
use serde_json::json;

use super::agent_paths_tests::{args, main_window, store_agent_settings};
use super::start_settings_tests::{boot, stored};
use super::*;
use crate::dto::ChunkDto;
use crate::tool_path::{link_folder, test_folder::TempFolder};

/// The project that the settings of the tests are bound to.
const PROJECT: &str = "/work/one";

pub(super) type Route = fn(&App, ProviderDto, bool, Option<&str>) -> Result<StartRunResult, String>;

/// Every command that starts a run. `every_command_that_starts_a_run_is_known` fails if one is
/// missing here.
pub(super) const ROUTES: [(&str, Route); 2] = [
    ("start_run", |app, provider, dry_run, project| {
        let args = StartRunArgs {
            provider,
            dry_run,
            work_item_id: Some("w-live".into()),
            project_root: project.map(Into::into),
            worktree_fingerprint: Some("fp:live".into()),
            guard: None,
        };
        start_checked(&app.app, &app.host, args, DispatchHost::start_run)
    }),
    ("start_implementation", |app, provider, dry_run, project| {
        let guard = json!({
            "envelope": {
                "id": "LIVE-01", "approved": true, "primary_module": "GUARD",
                "integration_modules": [], "allowed_paths": ["packages/guard/**"],
                "protected_paths": [], "module_path_prefixes": [["GUARD", "packages/guard"]]
            },
            "red": "behavioral",
            "change_paths": []
        });
        let args = StartImplementationArgs {
            guard: serde_json::from_value(guard).unwrap(),
            provider,
            dry_run,
            work_item_id: Some("w-live".into()),
            project_root: project.map(Into::into),
            worktree_fingerprint: Some("fp:live".into()),
        };
        start_checked(&app.app, &app.host, args, DispatchHost::start_implementation)
    }),
];

type OnStart = Box<dyn Fn() + Send>;

/// Instead of the real programs: remembers what was started, and where.
#[derive(Clone)]
struct Tools {
    fake: FakeProcess,
    started: Arc<Mutex<Vec<(String, String)>>>,
    on_start: Arc<Mutex<Option<OnStart>>>,
}

impl ProcessPort for Tools {
    fn start(
        &mut self,
        program: &str,
        args: &[&str],
        cwd: Option<&str>,
    ) -> Result<ProcessId, PortError> {
        if let Some(act) = self.on_start.lock().unwrap().as_ref() {
            act();
        }
        let what = (program.to_owned(), cwd.unwrap_or_default().to_owned());
        self.started.lock().unwrap().push(what);
        self.fake.start(program, args, cwd)
    }
    fn try_wait(&mut self, id: ProcessId) -> Result<Option<i32>, PortError> {
        self.fake.try_wait(id)
    }
    fn cancel(&mut self, id: ProcessId) -> Result<(), PortError> {
        self.fake.cancel(id)
    }
    fn try_read(&mut self, id: ProcessId) -> Result<ProcessOutput, PortError> {
        self.fake.try_read(id)
    }
}

pub(super) struct App {
    pub(super) app: AppState,
    pub(super) host: HostState,
    tools: Tools,
    pub(super) tool: String,
    files: FakeFileSystem,
    temp: TempFolder,
}

/// An app with Live on, for the tool `codex` and [`PROJECT`].
fn live_app() -> App {
    let temp = TempFolder::new();
    let files = FakeFileSystem::new();
    let tool = temp.program("codex");
    stored(&files, "codex", &tool);
    let host = boot(&files);
    assert!(host.inner.lock().unwrap().host_settings().agent_active);
    app_of(temp, files, tool, host)
}

pub(super) fn app_of(
    temp: TempFolder,
    files: FakeFileSystem,
    tool: String,
    host: HostState,
) -> App {
    let tools = Tools {
        fake: FakeProcess::new(),
        started: Arc::default(),
        on_start: Arc::default(),
    };
    let app = AppState::new();
    let process = tools.clone();
    app.host
        .lock()
        .unwrap()
        .set_live_process(move || Box::new(process.clone()));
    App {
        app,
        host,
        tools,
        tool,
        files,
        temp,
    }
}

impl App {
    /// A file that counts as a program, also for the settings.
    pub(super) fn program(&self, name: &str) -> String {
        let path = self.temp.program(name);
        self.files.seed(&path, b"");
        path
    }

    pub(super) fn started(&self) -> Vec<(String, String)> {
        self.tools.started.lock().unwrap().clone()
    }

    /// The program ends, and its run is read to the end.
    pub(super) fn finish(&self, run: u64) {
        let id = self.tools.fake.last_id().unwrap();
        self.tools.fake.finish(id, 0).unwrap();
        let mut host = self.app.host.lock().unwrap();
        let chunks = host.poll_chunks(run).unwrap().chunks;
        assert!(
            chunks.iter().any(|c| matches!(
                c,
                ChunkDto::Exited { classification, .. } if classification == "success"
            )),
            "{chunks:?}"
        );
    }

    pub(super) fn change_agent(&self, change: serde_json::Value) -> Result<SettingsDto, String> {
        let args = args(&self.host.inner.lock().unwrap(), change);
        set_agent_settings(&main_window(), &self.host, &args)
    }

    pub(super) fn change_project(&self, project: &str) -> Result<SettingsDto, String> {
        let mut root = self.host.inner.lock().unwrap();
        store_settings(&mut root, "dark".into(), "en".into(), None, Some(project.into()))
    }

    fn nothing_is_wired(&self) {
        let host = self.app.host.lock().unwrap();
        let cli = host.cli_settings();
        assert!(!cli.live_approved && cli.codex.path != self.tool, "{cli:?}");
        let mcp = host.mcp_settings();
        assert!(mcp.endpoint.is_empty() && mcp.secret_token.is_none());
    }
}

/// The ways in which Live ends, and the project that is open then.
type End = (&'static str, fn(&App), &'static str);
const ENDS: [End; 5] = [
    ("off", |app| drop(app.change_agent(json!({ "activate": false })).unwrap()), PROJECT),
    (
        "off, and not stored",
        |app| {
            // The other change is refused; off is not.
            let change = json!({ "activate": false, "codex_path": "short-name" });
            app.change_agent(change).unwrap_err();
        },
        PROJECT,
    ),
    ("project", |app| drop(app.change_project("/work/two").unwrap()), "/work/two"),
    (
        "tool",
        |app| {
            let claude = app.program("claude");
            let change = json!({ "selected": "claude", "claude_path": claude });
            app.change_agent(change).unwrap();
        },
        PROJECT,
    ),
    (
        "path",
        |app| {
            let other = app.program("other");
            app.change_agent(json!({ "codex_path": other })).unwrap();
        },
        PROJECT,
    ),
];

#[test]
fn no_command_starts_a_tool_after_live_ended() {
    for (first, run) in ROUTES {
        for (how, end, project) in ENDS {
            let app = live_app();
            let one = run(&app, ProviderDto::Cli, false, None).unwrap();
            assert!(!one.dry_run);
            let started = app.started();
            assert_eq!(started, [(app.tool.clone(), PROJECT.to_string())]);
            app.finish(one.run_id);
            end(&app);
            app.nothing_is_wired();
            for (second, again) in ROUTES {
                for provider in [ProviderDto::Cli, ProviderDto::Mcp] {
                    for root in [None, Some(PROJECT), Some(project)] {
                        let said = again(&app, provider, false, root).unwrap_err();
                        assert!(said.contains("Live 未核准"), "{first}, {how}, {second}: {said}");
                    }
                }
                assert_eq!(app.started(), started, "{first}, {how}, {second}");
                // To simulate is always possible.
                let dry = again(&app, ProviderDto::Cli, true, None).unwrap();
                assert!(dry.dry_run);
                app.app.host.lock().unwrap().poll_chunks(dry.run_id).unwrap();
            }
            assert_eq!(app.started(), started);
        }
    }
}

#[test]
fn a_tool_is_wired_for_one_start_only() {
    for (name, run) in ROUTES {
        let app = live_app();
        app.nothing_is_wired();
        let one = run(&app, ProviderDto::Cli, false, None).unwrap();
        app.nothing_is_wired();
        // While it runs there is no second one, and that leaves nothing behind either.
        for provider in [ProviderDto::Cli, ProviderDto::Mcp] {
            let said = run(&app, provider, false, None).unwrap_err();
            assert!(said.to_lowercase().contains("busy"), "{name}: {said}");
            app.nothing_is_wired();
        }
        app.finish(one.run_id);
        // There is no real MCP connection in this version.
        let said = run(&app, ProviderDto::Mcp, false, None).unwrap_err();
        assert!(said.contains("NOT RUN"), "{said}");
        app.nothing_is_wired();
        let two = run(&app, ProviderDto::Cli, false, None).unwrap();
        app.finish(two.run_id);
        assert_eq!(app.started().len(), 2);

        // Without the host there is no start, whatever a command asks for.
        let mut dispatch = app.app.host.lock().unwrap();
        for provider in [ProviderDto::Cli, ProviderDto::Mcp] {
            let args = StartRunArgs {
                provider,
                dry_run: false,
                work_item_id: Some("w-live".into()),
                project_root: Some(PROJECT.into()),
                worktree_fingerprint: Some("fp:live".into()),
                guard: None,
            };
            assert!(dispatch.start_run(args).unwrap_err().contains("NOT RUN"));
        }
        drop(dispatch);
        assert_eq!(app.started().len(), 2);
    }
}

#[test]
fn a_running_job_goes_on_when_live_ends() {
    for (_, run) in ROUTES {
        for (how, end, _) in ENDS {
            let app = live_app();
            let one = run(&app, ProviderDto::Cli, false, None).unwrap();
            end(&app);
            let id = app.tools.fake.last_id().unwrap();
            assert_eq!(app.tools.fake.clone().try_wait(id).unwrap(), None, "{how}");
            app.tools.fake.push_stdout(id, "still here").unwrap();
            let mut host = app.app.host.lock().unwrap();
            let chunks = host.poll_chunks(one.run_id).unwrap().chunks;
            drop(host);
            let said = |c: &ChunkDto| matches!(c, ChunkDto::Chunk { text, .. } if text == "still here");
            assert!(chunks.iter().any(said), "{how}: {chunks:?}");
            app.finish(one.run_id);
        }
    }
}

#[test]
fn live_is_for_the_open_project_only() {
    for (name, run) in ROUTES {
        let app = live_app();
        for other in ["/work/two", "/work/one/inner", "/work", "/work/one2", "one"] {
            let said = run(&app, ProviderDto::Cli, false, Some(other)).unwrap_err();
            assert!(said.contains("Live 只用於目前開啟的專案"), "{name}: {said}");
            app.nothing_is_wired();
            let dry = run(&app, ProviderDto::Cli, true, Some(other)).unwrap();
            app.app.host.lock().unwrap().poll_chunks(dry.run_id).unwrap();
        }
        assert!(app.started().is_empty());
        for (count, same) in [PROJECT, "/work/one/", " /work/one "].iter().enumerate() {
            let one = run(&app, ProviderDto::Cli, false, Some(same)).unwrap();
            app.finish(one.run_id);
            // In the folder that the user said yes to, as it is written there.
            assert_eq!(app.started()[count], (app.tool.clone(), PROJECT.to_string()));
        }

        // The new project is not confirmed, and after that the old one is not any more.
        app.change_project("/work/two").unwrap();
        app.change_agent(json!({ "activate": true })).unwrap();
        run(&app, ProviderDto::Cli, false, Some(PROJECT)).unwrap_err();
        let two = run(&app, ProviderDto::Cli, false, Some("/work/two")).unwrap();
        app.finish(two.run_id);
        assert_eq!(app.started().last().unwrap().1, "/work/two");
    }
}

/// Files in memory, but the folders of the computer.
#[derive(Clone)]
struct RealFolders(FakeFileSystem);

impl FileSystemPort for RealFolders {
    fn exists(&self, path: &str) -> Result<bool, PortError> {
        self.0.exists(path)
    }
    fn read_to_string(&self, path: &str) -> Result<String, PortError> {
        self.0.read_to_string(path)
    }
    fn read(&self, path: &str) -> Result<Vec<u8>, PortError> {
        self.0.read(path)
    }
    fn write_atomic(&self, path: &str, contents: &[u8]) -> Result<(), PortError> {
        self.0.write_atomic(path, contents)
    }
    fn create_dir_all(&self, path: &str) -> Result<(), PortError> {
        self.0.create_dir_all(path)
    }
    fn is_file(&self, path: &str) -> Result<bool, PortError> {
        self.0.is_file(path)
    }
    fn remove_file(&self, path: &str) -> Result<(), PortError> {
        self.0.remove_file(path)
    }
}

impl FolderIdentityPort for RealFolders {
    fn folder_identity(&self, path: &str) -> Result<String, PortError> {
        StdFileSystem::new().folder_identity(path)
    }
}

/// The ways in which another folder comes to the path of the project.
type Replace = (&'static str, fn(&Path));
const REPLACES: [Replace; 3] = [
    ("the link leads to another folder", |temp| {
        #[cfg(windows)]
        fs::remove_dir(temp.join("project")).unwrap();
        #[cfg(unix)]
        fs::remove_file(temp.join("project")).unwrap();
        link_folder(&temp.join("project"), &temp.join("other"));
    }),
    ("a new folder", |temp| {
        fs::rename(temp.join("project"), temp.join("old")).unwrap();
        fs::create_dir(temp.join("project")).unwrap();
    }),
    ("no folder", |temp| fs::rename(temp.join("project"), temp.join("old")).unwrap()),
];

#[test]
fn no_tool_is_started_in_another_folder_at_the_path_of_the_project() {
    for (name, run) in ROUTES {
        for (at, (how, replace)) in REPLACES.into_iter().enumerate() {
            let temp = TempFolder::new();
            let (real, other) = (temp.0.join("real"), temp.0.join("other"));
            let project = temp.0.join("project");
            fs::create_dir(&real).unwrap();
            fs::create_dir(&other).unwrap();
            match at {
                0 => link_folder(&project, &real),
                _ => fs::create_dir(&project).unwrap(),
            }
            let files = RealFolders(FakeFileSystem::new());
            let tool = temp.program("codex");
            stored(&files.0, "codex", &tool);
            let host = boot(&files);
            let app = app_of(temp, files.0.clone(), tool, host);
            let path = project.to_str().unwrap();
            app.change_project(path).unwrap();
            app.change_agent(json!({ "activate": true })).unwrap();

            // Work in the folder is no reason.
            let one = run(&app, ProviderDto::Cli, false, None).unwrap();
            fs::write(project.join("new.txt"), b"").unwrap();
            fs::rename(project.join("new.txt"), project.join("renamed.txt")).unwrap();
            app.finish(one.run_id);
            let two = run(&app, ProviderDto::Cli, false, Some(path)).unwrap();

            // A job that is running goes on.
            replace(&app.temp.0);
            app.finish(two.run_id);
            assert_eq!(app.started().len(), 2);
            let restarted = boot(&files);
            assert!(!restarted.inner.lock().unwrap().host_settings().agent_active);
            let said = run(&app, ProviderDto::Cli, false, None).unwrap_err();
            assert!(said.contains("沒有啟動工具：Live 已關閉"), "{name}, {how}: {said}");
            app.nothing_is_wired();
            {
                let root = app.host.inner.lock().unwrap();
                assert!(!root.host_settings().agent_active, "{how}");
                assert!(said.ends_with(&root.start_notice().unwrap()));
            }
            for (_, again) in ROUTES {
                for provider in [ProviderDto::Cli, ProviderDto::Mcp] {
                    let said = again(&app, provider, false, Some(path)).unwrap_err();
                    assert!(said.contains("Live 未核准"), "{said}");
                }
            }
            assert_eq!(app.started().len(), 2, "{name}, {how}");
            // The user can say yes to the folder that is there now.
            let on = app.change_agent(json!({ "activate": true }));
            if how == "no folder" {
                assert!(on.unwrap_err().contains("找不到專案資料夾"));
            } else {
                on.unwrap();
                let three = run(&app, ProviderDto::Cli, false, None).unwrap();
                app.finish(three.run_id);
                assert_eq!(app.started().len(), 3);
            }
            if at == 0 {
                fs::remove_dir(&project).or_else(|_| fs::remove_file(&project)).unwrap();
            }
        }
    }
}

/// A start that had to wait for the work of another command looks at the folder again.
#[test]
fn an_old_answer_about_the_folder_does_not_count() {
    for (name, run) in ROUTES {
        let app = live_app();
        let dispatch = app.app.host.lock().unwrap();
        std::thread::scope(|scope| {
            let late = scope.spawn(|| run(&app, ProviderDto::Cli, false, None));
            // It has the settings now.
            while app.host.inner.try_lock().is_ok() {
                std::thread::yield_now();
            }
            // It has asked for the folder, and waits for the dispatch.
            std::thread::sleep(std::time::Duration::from_millis(1500));
            app.files.set_folder_identity(PROJECT, Ok("another one"));
            drop(dispatch);
            let said = late.join().unwrap().unwrap_err();
            assert!(said.contains("Live 已關閉"), "{name}: {said}");
        });
        assert!(app.started().is_empty());
    }
}

#[test]
fn without_a_project_nothing_is_started() {
    for (_, run) in ROUTES {
        let app = live_app();
        {
            let mut root = app.host.inner.lock().unwrap();
            let mut next = root.host_settings().clone();
            next.project_root = String::new();
            root.set_host_settings(next).unwrap();
        }
        app.change_agent(json!({ "activate": true })).unwrap();
        for project in [None, Some(PROJECT), Some("/")] {
            run(&app, ProviderDto::Cli, false, project).unwrap_err();
        }
        assert!(app.started().is_empty());
    }
}

/// Live cannot end between the check and the start: while the tool is started, nobody else has
/// the settings. So it ends before, and then nothing is started, or after the start.
#[test]
fn live_does_not_end_between_the_check_and_the_start() {
    for (name, run) in ROUTES {
        let app = Arc::new(live_app());
        let seen = Arc::new(Mutex::new(None));
        let (inside, result) = (Arc::downgrade(&app), seen.clone());
        *app.tools.on_start.lock().unwrap() = Some(Box::new(move || {
            let app = inside.upgrade().unwrap();
            *result.lock().unwrap() = Some(app.host.inner.try_lock().is_err());
        }));
        let one = run(&app, ProviderDto::Cli, false, None).unwrap();
        assert_eq!(*seen.lock().unwrap(), Some(true), "{name}");
        *app.tools.on_start.lock().unwrap() = None;
        app.finish(one.run_id);

        // A start that was asked for before, and comes after the end of Live.
        let dispatch = app.app.host.lock().unwrap();
        let settings = app.host.inner.lock().unwrap();
        std::thread::scope(|scope| {
            let late = scope.spawn(|| run(&app, ProviderDto::Cli, false, Some(PROJECT)));
            let mut settings = settings;
            let off = args(&settings, json!({ "activate": false }));
            store_agent_settings(&main_window(), &mut settings, &off).unwrap();
            drop(settings);
            drop(dispatch);
            let said = late.join().unwrap().unwrap_err();
            assert!(said.contains("Live 未核准"), "{name}: {said}");
        });
        assert_eq!(app.started().len(), 1);
    }
}

#[test]
fn a_tool_that_is_gone_is_not_started() {
    for (_, run) in ROUTES {
        let app = live_app();
        app.files.remove_file(&app.tool).unwrap();
        let said = run(&app, ProviderDto::Cli, false, None).unwrap_err();
        assert!(said.contains("路徑無效"), "{said}");
        assert!(app.started().is_empty());
    }
}

// --- The source ------------------------------------------------------------------------------

/// Without comments and without what is in texts.
fn code(text: &str) -> String {
    let lines = text.lines().filter(|line| !line.trim_start().starts_with("//"));
    let text = lines.collect::<Vec<_>>().join("\n").replace("\\\"", "");
    text.split('"').step_by(2).collect::<Vec<_>>().join("\"\"")
}

/// Without the test modules that are in the file itself.
fn product(text: &str) -> String {
    let text = text.replace("\r\n", "\n");
    let mut parts = text.split("\n#[cfg(test)]\nmod ");
    let mut left = parts.next().unwrap().to_owned();
    for part in parts {
        let header = part.lines().next().unwrap();
        let after = match header.ends_with('{') {
            true => part.split_once("\n}\n").map_or("", |(_, after)| after),
            false => part,
        };
        left.push('\n');
        left.push_str(after);
    }
    left
}

fn sources() -> Vec<(String, String)> {
    sources_in("src")
}

fn sources_in(folder: &str) -> Vec<(String, String)> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join(folder);
    let files = fs::read_dir(folder).unwrap().map(|file| file.unwrap().path());
    let named = files.map(|path| {
        let name = path.file_name().unwrap().to_str().unwrap().to_owned();
        let text = match path.is_dir() {
            true => panic!("{name}: look into folders too"),
            false => fs::read_to_string(&path).unwrap(),
        };
        (name, product(&text))
    });
    named.filter(|(name, _)| !name.ends_with("_tests.rs")).collect()
}

/// The functions whose line starts with so many spaces, with their text.
fn functions(text: &str, indent: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    for (at, line) in lines.iter().enumerate() {
        let Some(rest) = line.strip_prefix(indent).filter(|r| !r.starts_with([' ', '/'])) else {
            continue;
        };
        let Some((_, rest)) = rest.split_once("fn ") else {
            continue;
        };
        let name = rest.split(['(', '<']).next().unwrap().to_owned();
        let end = format!("{indent}}}");
        let body = lines[at..].iter().take_while(|line| **line != end);
        found.push((name, body.copied().collect::<Vec<_>>().join("\n")));
    }
    found
}

fn names_call(text: &str, name: &str) -> bool {
    let is_part = |c: char| c.is_alphanumeric() || c == '_';
    text.match_indices(name).any(|(at, _)| {
        !text[..at].ends_with(is_part) && !text[at + name.len()..].starts_with(is_part)
    })
}

/// If this fails: a new way to start a run has to go through `start_checked`, and into `ROUTES`.
#[test]
fn every_command_that_starts_a_run_is_known() {
    let sources = sources();
    let dispatch = &sources.iter().find(|(name, _)| name == "dispatch.rs").unwrap().1;
    // All of `DispatchHost` that comes to a start of EXEC in the end.
    let methods = functions(dispatch, "    ");
    let mut starts = BTreeSet::from(["exec.start_run".to_owned()]);
    loop {
        let more: Vec<String> = methods
            .iter()
            .filter(|(name, text)| {
                let text = code(text);
                let body = text.split_once('{').map_or("", |(_, body)| body);
                !starts.contains(name) && starts.iter().any(|start| names_call(body, start))
            })
            .map(|(name, _)| name.clone())
            .collect();
        if more.is_empty() {
            break;
        }
        starts.extend(more);
    }
    let known = ["exec.start_run", "start_run_ungated", "start_run", "start_implementation"];
    assert_eq!(starts, known.map(String::from).into());

    let mut commands = BTreeSet::new();
    for (file, text) in &sources {
        for (name, body) in functions(text, "") {
            let text_only = code(&body);
            let inner = text_only.split_once('{').map_or("", |(_, inner)| inner);
            // `run` only registers the commands.
            let is_list = file == "lib.rs" && name == "run";
            if is_list || file == "dispatch.rs" || !known[1..].iter().any(|start| names_call(inner, start)) {
                continue;
            }
            let at = text.find(&format!("fn {name}(")).unwrap();
            assert!(text[..at].trim_end().ends_with("#[tauri::command]\npub async"), "{file}: {name}");
            assert!(body.contains("\n        start_checked(&state, &host_state, args, "), "{name}");
            assert!(!body.contains(".lock()"), "{name}: {body}");
            commands.insert(name);
        }
    }
    assert_eq!(commands, ROUTES.map(|(name, _)| name.to_owned()).into());
}

#[test]
fn only_the_dispatch_has_what_starts_a_tool() {
    for (file, text) in sources() {
        let code = code(&text);
        for what in ["AgentRouter", "AgentAdapter", "StdProcess", "make_cli_adapter", "start_with("] {
            let is_here = file == "dispatch.rs" || (file == "live_start.rs" && what == "start_with(");
            assert!(is_here || !code.contains(what), "{file}: {what}");
        }
        // Only the check says that the host allowed it; the dispatch only reads it.
        let mut made = code.lines().filter(|l| l.contains("LiveTool::") && !l.ends_with(") => {"));
        assert!(file == "live_start.rs" || made.next().is_none(), "{file}");
    }
}

/// Everything in the program itself that can start another program, and why it needs no
/// `start_checked`. If this fails, something new does: an AI tool is started only by the
/// dispatch, for a command that goes through `start_checked`.
#[test]
fn all_that_starts_a_program_is_known() {
    let known = [
        // Runs `cargo` for a test of the candidate; no command gets there.
        ("dispatch.rs", "guard_run_capture_process", ".start("),
        // The report of this repository, in Python.
        ("pd_report_call.rs", "", "Command"),
        ("pd_report_call.rs", "", "process::"),
        ("pd_report_call.rs", "run_pd_report", "Command"),
        // Only the number of this process, for a name.
        ("pd_report_call.rs", "reserve_output_dir", "process::"),
        // A thread, no program: see there.
        ("folder_check.rs", "ask", ".spawn("),
        // Passes a start of the dispatch on, after it looked at the program.
        ("tool_path.rs", "start", ".start("),
    ];
    let mut sources = sources();
    // Only in the tests.
    let lib = &sources.iter().find(|(name, _)| name == "lib.rs").unwrap().1;
    assert!(!lib.contains("mod mcp_stdio"));
    sources.retain(|(name, _)| name != "mcp_stdio.rs");
    sources.extend(sources_in("../crates/sgenaxis-host/src"));
    let mut found = BTreeSet::new();
    for (file, text) in &sources {
        let mut inside = String::new();
        for line in code(text).lines() {
            if let Some((_, rest)) = line.split_once("fn ") {
                inside = rest.split(['(', '<']).next().unwrap().to_owned();
            }
            for what in ["Command", "process::", "ports.process", ".start(", ".spawn(", "::start("] {
                let is_word = what != "Command" || names_call(line, what);
                let is_other = what == ".start(" && line.contains("span.start()");
                if line.contains(what) && is_word && !is_other {
                    found.insert((file.clone(), inside.clone(), what));
                }
            }
        }
    }
    let known = known.map(|(file, inside, what)| (file.to_owned(), inside.to_owned(), what));
    assert_eq!(found, known.into());
}

/// Which folder is at the project path can take minutes to find out. So it is asked only here, each
/// time in a thread that is not the main one and without a lock, and otherwise nowhere.
#[test]
fn the_folder_is_asked_for_only_where_nobody_waits() {
    let mut sources = sources();
    sources.extend(sources_in("../crates/sgenaxis-host/src"));
    let (mut reads, mut asks, mut callers) = (vec![], BTreeSet::new(), BTreeSet::new());
    for (file, text) in &sources {
        let mut inside = String::new();
        for line in code(text).lines() {
            if let Some((_, rest)) = line.split_once("fn ") {
                inside = rest.split(['(', '<']).next().unwrap().to_owned();
            }
            let here = (file.clone(), inside.clone());
            if line.contains("folder_identity") {
                reads.push(here.clone());
            }
            if line.contains(".ask(") || line.contains("FolderChecks::ask") {
                asks.insert(here.clone());
            }
            for what in ["start_checked(", "set_agent_settings(", "check_live_after_start("] {
                let other = line.contains("fn ") || line.contains(&format!("_{what}"));
                if line.contains(what) && !other {
                    callers.insert(here.clone());
                }
            }
        }
    }
    let known = |all: &[(&str, &str)]| -> BTreeSet<(String, String)> {
        all.iter().map(|(file, name)| (file.to_string(), name.to_string())).collect()
    };
    assert_eq!(reads, [("folder_check.rs".to_string(), "ask".to_string())]);
    let ask = [
        ("live_start.rs", "start_checked"),
        ("commands.rs", "set_agent_settings"),
        ("commands.rs", "check_live_after_start"),
    ];
    assert_eq!(asks, known(&ask));
    let call = [
        ("commands.rs", "start_run"),
        ("commands.rs", "start_implementation"),
        ("commands.rs", "host_set_agent_settings"),
        ("lib.rs", "run"),
    ];
    assert_eq!(callers, known(&call));

    let text = |name: &str| &sources.iter().find(|(file, _)| file == name).unwrap().1;
    let commands = functions(text("commands.rs"), "");
    for (_, name) in &call[..3] {
        let body = &commands.iter().find(|(known, _)| known == name).unwrap().1;
        assert!(body.starts_with("pub async fn "), "{name}");
        assert_eq!(body.matches("    off_the_main_thread(move || ").count(), 1, "{name}");
    }
    let spawned = "std::thread::spawn(move || app.state::<HostState>().check_live_after_start());";
    assert!(text("lib.rs").contains(spawned));
}
