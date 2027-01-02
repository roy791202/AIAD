//! PD-SETTINGS-LIVE-SWITCH-01: a project folder that does not answer stops nothing.

use std::fs;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Condvar};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use eluslot_adapters::FakeFileSystem;
use eluslot_ports::{FolderIdentityPort, PortError};
use serde_json::{json, Value};

use super::agent_paths_tests::on_disk;
use super::live_start_tests::{app_of, App, ROUTES};
use super::start_settings_tests::{just_started, stored};
use super::*;
use crate::tool_path::test_folder::TempFolder;

/// Who asks which folder it is waits while `silent` is on.
struct Drive {
    files: FakeFileSystem,
    silent: Mutex<bool>,
    changed: Condvar,
    asked: AtomicU32,
}

impl Drive {
    fn answers(&self) {
        *self.silent.lock().unwrap() = false;
        self.changed.notify_all();
    }

    fn is_silent(&self) {
        *self.silent.lock().unwrap() = true;
    }

    fn asked(&self) -> u32 {
        self.asked.load(Ordering::SeqCst)
    }
}

impl FolderIdentityPort for Drive {
    fn folder_identity(&self, path: &str) -> Result<String, PortError> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let silent = self.silent.lock().unwrap();
        drop(self.changed.wait_while(silent, |silent| *silent).unwrap());
        self.files.folder_identity(path)
    }
}

/// The app just after its start, with Live on in the file and a drive that does not answer.
fn starting(limit: Duration) -> (Arc<App>, Arc<Drive>) {
    let temp = TempFolder::new();
    let files = FakeFileSystem::new();
    let tool = temp.program("codex");
    stored(&files, "codex", &tool);
    let drive = Arc::new(Drive {
        files: files.clone(),
        silent: Mutex::new(true),
        changed: Condvar::new(),
        asked: AtomicU32::new(0),
    });
    let mut host = just_started(&files);
    host.folders = FolderChecks::with_limit(drive.clone(), limit);
    (Arc::new(app_of(temp, files, tool, host)), drive)
}

/// The same, with Live on and checked, or off.
fn running(live: bool, limit: Duration) -> (Arc<App>, Arc<Drive>) {
    let (app, drive) = starting(limit);
    drive.answers();
    app.host.check_live_after_start();
    if !live {
        app.change_agent(json!({ "activate": false })).unwrap();
    }
    assert_eq!(shown(&app).agent_active, live);
    drive.is_silent();
    drive.asked.store(0, Ordering::SeqCst);
    (app, drive)
}

/// Longer than any test waits for something that has to be quick.
const LONG: Duration = Duration::from_secs(60);
const SHORT: Duration = Duration::from_secs(1);

fn at_once<T>(what: &str, work: impl FnOnce() -> T) -> T {
    let begun = Instant::now();
    let done = work();
    let took = begun.elapsed();
    assert!(took < Duration::from_secs(3), "{what}: {took:?}");
    done
}

fn shown(app: &App) -> SettingsDto {
    at_once("reading the settings", || {
        SettingsDto::of(&app.host.inner.lock().unwrap())
    })
}

fn file(app: &App) -> Value {
    serde_json::from_slice(&on_disk(&app.host.inner.lock().unwrap())).unwrap()
}

fn save_theme(app: &App, theme: &str) -> SettingsDto {
    at_once("a save", || {
        let mut root = app.host.inner.lock().unwrap();
        store_settings(&mut root, theme.into(), "en".into(), None, None).unwrap()
    })
}

/// Turns Live on as the page does: for what it showed, and nothing else.
fn turn_on(app: &App) -> Result<SettingsDto, String> {
    let turn = shown(app).live_turn;
    app.change_agent(json!({ "activate": true, "live_turn": turn }))
}

fn off(app: &App) {
    let now = at_once("off", || {
        app.change_agent(json!({ "activate": false })).unwrap()
    });
    assert!(!now.agent_active && !now.live_check);
}

/// Something that waits for the folder, in a thread of its own.
type Work = fn(&App) -> Result<bool, String>;
const START_OF_THE_APP: Work = |app| {
    app.host.check_live_after_start();
    Ok(false)
};
const TURN_ON: Work = |app| turn_on(app).map(|_| false);
const START_RUN: Work = |app| ROUTES[0].1(app, ProviderDto::Cli, false, None).map(|_| true);
const START_IMPLEMENTATION: Work =
    |app| ROUTES[1].1(app, ProviderDto::Cli, false, None).map(|_| true);

/// Every way to ask for the folder, and the state of the app in which it happens.
fn waiting() -> Vec<(
    &'static str,
    Arc<App>,
    Arc<Drive>,
    JoinHandle<Result<bool, String>>,
)> {
    let all: [(&str, Work, (Arc<App>, Arc<Drive>)); 6] = [
        ("the start of the app", START_OF_THE_APP, starting(LONG)),
        ("turning on", TURN_ON, running(false, LONG)),
        ("a start", START_RUN, running(true, LONG)),
        ("the other start", START_IMPLEMENTATION, running(true, LONG)),
        (
            "a start just after the start of the app",
            START_RUN,
            starting(LONG),
        ),
        (
            "turning on just after the start of the app",
            TURN_ON,
            starting(LONG),
        ),
    ];
    let begin = |(what, work, (app, drive)): (&'static str, Work, (Arc<App>, Arc<Drive>))| {
        let inside = app.clone();
        let thread = thread::spawn(move || work(&inside));
        let begun = Instant::now();
        while drive.asked() == 0 {
            assert!(begun.elapsed() < LONG, "{what}: it has to ask");
            thread::yield_now();
        }
        (what, app, drive, thread)
    };
    all.map(begin).into()
}

#[test]
fn settings_are_saved_and_the_app_closes_while_the_folder_does_not_answer() {
    for (what, app, drive, thread) in waiting() {
        let live = shown(&app).agent_active;
        for theme in ["light", "dark"] {
            let now = save_theme(&app, theme);
            assert_eq!(
                (now.ui_theme.as_str(), now.agent_active),
                (theme, live),
                "{what}"
            );
        }
        let change = json!({ "activate": null, "server_name": "other" });
        let now = at_once("a save of the tools", || app.change_agent(change).unwrap());
        assert_eq!(now.agent_active, live, "{what}");
        assert_eq!(drive.asked(), 1, "{what}: nobody asks for the folder again");

        // None of it stops what was asked for, and both are stored.
        drive.answers();
        let started = thread.join().unwrap().unwrap();
        assert_eq!(app.started().len(), usize::from(started), "{what}");
        let now = shown(&app);
        assert!(
            now.agent_active && !now.live_check && now.start_notice.is_none(),
            "{what}"
        );
        assert_eq!(now.agent_mcp.server_name, "other");
        assert_eq!(file(&app)["agent_active"], json!(true));
        assert_eq!(file(&app)["agent"]["mcp"]["server_name"], json!("other"));
    }
    for (what, app, drive, thread) in waiting() {
        at_once(what, || app.host.inner.lock().unwrap().shutdown().unwrap());
        drive.answers();
        let _ = thread.join().unwrap();
    }
}

/// Live is on in the file, so the same changes are refused as when it is on here.
#[test]
fn until_the_folder_is_checked_no_change_is_stored_that_live_does_not_allow() {
    for (app, drive) in [starting(LONG), running(true, LONG)] {
        let before = file(&app);
        let change = json!({ "activate": null, "endpoint": "" });
        let said = app.change_agent(change).unwrap_err();
        assert!(said.contains("MCP 端點不可空白"), "{said}");
        assert_eq!(file(&app), before);
        drive.answers();
    }
}

/// The answer comes after Live was turned off, or is for something else.
#[test]
fn a_late_answer_does_not_turn_live_on_or_start_anything() {
    type Change = (&'static str, fn(&App));
    let changes: [Change; 3] = [
        ("off", off),
        ("project", |app| {
            drop(at_once("project", || {
                app.change_project("/work/two").unwrap()
            }))
        }),
        ("tool", |app| {
            let other = app.program("other");
            let change = json!({ "activate": null, "codex_path": other });
            at_once("tool", || app.change_agent(change).unwrap());
        }),
    ];
    for (how, change) in changes {
        for (what, app, drive, thread) in waiting() {
            change(&app);
            assert!(!shown(&app).agent_active, "{what}, {how}");
            let before = file(&app);
            assert_eq!(before["agent_active"], json!(false));
            drive.answers();
            match thread.join().unwrap() {
                Err(said) => {
                    let why = ["Live 未核准", "剛剛已經改變"];
                    assert!(
                        why.iter().any(|why| said.contains(why)),
                        "{what}, {how}: {said}"
                    )
                }
                // The start of the app has nobody to tell.
                done => assert_eq!((what, done), ("the start of the app", Ok(false))),
            }
            let now = shown(&app);
            assert!(!now.agent_active && !now.live_check, "{what}, {how}");
            assert_eq!(file(&app), before, "{what}, {how}");
            assert!(app.started().is_empty(), "{what}, {how}");
        }
    }
}

#[test]
fn a_folder_that_takes_too_long_means_off_with_a_reason() {
    let slow = "專案資料夾太久沒有回應";
    // Turned on: it stays off, and nothing is stored.
    let (app, drive) = running(false, SHORT);
    let before = file(&app);
    let said = turn_on(&app).unwrap_err();
    assert!(
        said.contains(slow) && said.contains("設定沒有儲存"),
        "{said}"
    );
    assert!(!shown(&app).agent_active);
    assert_eq!(file(&app), before);
    drive.answers();

    for (name, run) in ROUTES {
        for late in [false, true] {
            // Started: also if the start of the app has not got its answer yet.
            let (app, drive) = if late {
                starting(SHORT)
            } else {
                running(true, SHORT)
            };
            let said = run(&app, ProviderDto::Cli, false, None).unwrap_err();
            assert!(
                said.starts_with("沒有啟動工具：Live 已關閉") && said.contains(slow),
                "{name}: {said}"
            );
            let now = shown(&app);
            assert!(!now.agent_active && !now.live_check);
            assert!(said.ends_with(&now.start_notice.unwrap()));
            assert_eq!(file(&app)["agent_active"], json!(late), "as at every start");
            drive.answers();
            assert!(app.started().is_empty());
        }
    }

    // The app starts: off, and the file stays as it is.
    let (app, drive) = starting(SHORT);
    let before = file(&app);
    let now = shown(&app);
    assert!(!now.agent_active && now.live_check && now.start_notice.is_none());
    app.host.check_live_after_start();
    let now = shown(&app);
    assert!(!now.agent_active && !now.live_check);
    assert!(now.start_notice.unwrap().contains(slow));
    assert_eq!(file(&app), before);
    drive.answers();
}

#[test]
fn repeated_clicks_do_not_pile_up() {
    let (app, drive) = running(true, SHORT);
    let begun = Instant::now();
    let all: Vec<_> = (0..12)
        .map(|n| {
            let app = app.clone();
            thread::spawn(move || ROUTES[n % 2].1(&app, ProviderDto::Cli, false, None))
        })
        .collect();
    for one in all {
        one.join().unwrap().unwrap_err();
    }
    // Live is off now. Turned on again and again:
    for _ in 0..5 {
        turn_on(&app).unwrap_err();
    }
    assert!(
        begun.elapsed() < Duration::from_secs(20),
        "{:?}",
        begun.elapsed()
    );
    assert_eq!(
        drive.asked(),
        1,
        "one call for the path, also when nobody waits for it any more"
    );
    drive.answers();
    assert!(app.started().is_empty() && !shown(&app).agent_active);
}

#[test]
fn live_is_turned_on_only_for_what_the_page_showed() {
    let (app, drive) = running(false, LONG);
    drive.answers();
    let turn = shown(&app).live_turn;
    // A click on off that is done first, although it came later.
    off(&app);
    let on = json!({ "activate": true, "live_turn": turn });
    let said = app.change_agent(on.clone()).unwrap_err();
    assert!(
        said.contains("剛剛已經改變") && said.contains("設定沒有儲存"),
        "{said}"
    );
    assert_eq!(drive.asked(), 0);
    // Nothing but the mode is changed.
    let before = file(&app);
    let mut on = on;
    on["live_turn"] = json!(shown(&app).live_turn);
    on["claude_path"] = json!("typed");
    on["server_name"] = json!("typed");
    assert!(app.change_agent(on).unwrap().agent_active);
    let mut expected = before;
    expected["agent_active"] = json!(true);
    expected["agent"]["cli"]["live_approved"] = json!(true);
    expected["live_folder"] = json!(app.host.inner.lock().unwrap().host_settings().live_folder);
    assert_ne!(expected["live_folder"], json!(""));
    assert_eq!(file(&app), expected);
}

#[test]
fn another_window_cannot_change_the_tools() {
    let (app, drive) = running(false, LONG);
    let args = super::agent_paths_tests::args(
        &app.host.inner.lock().unwrap(),
        json!({ "activate": true }),
    );
    let other = Caller {
        label: "other".into(),
        ..super::agent_paths_tests::main_window()
    };
    let said = set_agent_settings(&other, &app.host, &args).unwrap_err();
    assert!(said.contains("只有主視窗"), "{said}");
    assert_eq!(drive.asked(), 0);
}

#[test]
fn a_dry_run_asks_for_no_folder() {
    for app_of in [starting, |limit| running(true, limit)] {
        let (app, drive) = app_of(LONG);
        for (_, run) in ROUTES {
            let run = at_once("a dry run", || {
                run(&app, ProviderDto::Cli, true, None).unwrap()
            });
            app.app
                .host
                .lock()
                .unwrap()
                .poll_chunks(run.run_id)
                .unwrap();
        }
        assert_eq!(drive.asked(), 0);
    }
}

/// The real adapter: a folder that is there is known at once.
#[test]
fn a_usual_folder_is_known_at_once() {
    let temp = TempFolder::new();
    fs::create_dir(temp.0.join("project")).unwrap();
    let path = temp.0.join("project").to_str().unwrap().to_owned();
    let checks = FolderChecks::new(Arc::new(eluslot_adapters::StdFileSystem::new()));
    at_once("a folder", || checks.ask(&path).unwrap());
}
