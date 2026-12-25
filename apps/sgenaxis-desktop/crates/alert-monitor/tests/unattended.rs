//! T17 (PD-ALERT-SINGLE-RUN-01): one run at a time, and a token that stays in the
//! environment. Only temporary project folders are used and GitHub is never asked.
//!
//! Nothing here waits for a fixed time. A run is kept "still working" by not reading
//! what it prints: it reports thousands of cards, the pipe fills up and it stops
//! there, holding the lock, until the test reads on.
#![cfg(windows)]
mod common;
use eluslot_alert_monitor::adapters::boardjson::BoardJsonFile;
use eluslot_alert_monitor::adapters::clock::SystemClock;
use eluslot_alert_monitor::adapters::github::{GhCliGitHub, GhRunner};
use eluslot_alert_monitor::adapters::instance_lock::{InstanceLock, LockError};
use eluslot_alert_monitor::adapters::runner::{run, Files, Outside, TOKEN_VAR};
use eluslot_alert_monitor::ports::ClockPort;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

const BASELINE: &str = "2026-01-05T09:00:00Z";
const STALE: &str = "2026-01-05T10:00:00Z";
const REPO: &str = "owner/name";
const TOKEN: &str = "ghp_SECRETTOKEN1234567890";
const EXE: &str = env!("CARGO_BIN_EXE_alert-monitor");

struct Project(PathBuf);
impl Project {
    /// Switched on, with one card long past the severe threshold.
    fn new() -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "alert-unattended-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir_all(dir.join("docs")).unwrap();
        fs::create_dir_all(dir.join("tools/board/runtime/alert-monitor")).unwrap();
        common::plain_main(&dir);
        let p = Self(dir);
        p.write_config(&settings());
        let baseline = json!({ "enabledAt": BASELINE });
        fs::write(p.files().baseline, baseline.to_string()).unwrap();
        common::empty_marks(&p.files().marks);
        p.write_board(vec![item("T-1", STALE, None)]);
        p
    }
    fn files(&self) -> Files {
        Files::under(&self.0)
    }
    fn lock_file(&self) -> PathBuf {
        self.files().config.with_file_name("monitor.lock")
    }
    fn write_config(&self, config: &Value) {
        fs::write(self.files().config, config.to_string()).unwrap();
    }
    fn write_board(&self, items: Vec<Value>) {
        let board = json!({ "version": 1, "project": "p", "updatedAt": STALE, "items": items });
        fs::write(self.files().board, board.to_string()).unwrap();
    }
    fn last_run(&self) -> Value {
        let text = fs::read_to_string(self.files().last_run).expect("last-run.json");
        serde_json::from_str::<Value>(&text).unwrap()["manual"].clone()
    }
    /// Every file but the lock, with its bytes.
    fn all(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        fn walk(dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for entry in fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(&path, out);
                } else if path.file_name() != Some(OsStr::new("monitor.lock")) {
                    out.insert(path.clone(), fs::read(&path).unwrap());
                }
            }
        }
        let mut out = BTreeMap::new();
        walk(&self.0, &mut out);
        out
    }
    /// The real program. The usual token variables are set and must not be used.
    fn command(&self, command: &str) -> Command {
        let mut c = Command::new(EXE);
        c.arg(command)
            .arg("--root")
            .arg(&self.0)
            .env_remove(TOKEN_VAR)
            .envs([("GH_TOKEN", TOKEN), ("GITHUB_TOKEN", TOKEN)]);
        c
    }
    fn launch(&self, command: &str) -> (Option<i32>, String) {
        ended(self.command(command).output().expect("start the program"))
    }
    /// A run that holds the lock and cannot finish until its output is read.
    fn start_working_run(&self) -> Child {
        let unreadable = (0..5000).map(|n| item(&format!("CARD-{n}"), "no time", None));
        self.write_board(unreadable.collect());
        let mut child = self
            .command("tick")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("start the program");
        // It prints only after it has taken the lock.
        let mut first = [0];
        let err = child.stderr.as_mut().unwrap();
        err.read_exact(&mut first).expect("the run reports cards");
        child
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn ended(done: Output) -> (Option<i32>, String) {
    let text = [done.stdout, done.stderr].concat();
    (done.status.code(), String::from_utf8(text).unwrap())
}

fn settings() -> Value {
    json!({
        "repo": REPO,
        "github_tick_budget_seconds": 120,
        "alert_monitor": { "enabled": true, "mode": "write" },
        "thresholds": {
            "in_progress": { "warn_minutes": 120, "severe_minutes": 240 },
            "review_qa": { "warn_minutes": 240, "severe_minutes": 720 }
        }
    })
}

fn item(id: &str, updated: &str, pr: Option<u64>) -> Value {
    let mut v = json!({
        "id": id, "level": "Task", "title": "t", "status": "In Progress", "light": "Green",
        "createdAt": "2026-01-01T00:00:00Z", "updatedAt": updated
    });
    if let Some(n) = pr {
        v["prUrl"] = json!(format!("https://github.com/{REPO}/pull/{n}"));
    }
    v
}

// ---- 06-7: one run at a time ----

#[test]
fn s_alert_06_7_second_run_exits_4() {
    let p = Project::new();
    assert_eq!(p.launch("tick").0, Some(0));
    let lock = InstanceLock::acquire(&p.lock_file()).expect("free after the run");
    let before = p.all();
    let (code, text) = p.launch("tick");
    assert_eq!(code, Some(4), "{text}");
    assert!(text.contains("another run"), "{text}");
    assert_eq!(p.all(), before);
    // Not even a missing board is noticed: it is not read.
    let board = fs::read(p.files().board).unwrap();
    fs::remove_file(p.files().board).unwrap();
    assert_eq!(p.launch("tick").0, Some(4));
    fs::write(p.files().board, board).unwrap();
    drop(lock);
    let (code, text) = p.launch("tick");
    assert_eq!(code, Some(0), "{text}");
}

/// Two real runs of the program at the same time.
#[test]
fn s_alert_06_7_first_run_finishes_normally() {
    let p = Project::new();
    let first = p.start_working_run();
    let before = p.all();
    let (code, text) = p.launch("tick");
    assert_eq!(code, Some(4), "{text}");
    assert_eq!(p.all(), before);
    let (code, text) = ended(first.wait_with_output().unwrap());
    assert_eq!(code, Some(0));
    assert!(text.contains("CARD-4999"), "it was not cut short");
    let run = p.last_run();
    assert_eq!(
        (&run["exitCode"], &run["skippedCards"]),
        (&json!(0), &json!(5000))
    );
    assert_eq!(p.launch("tick").0, Some(0));
}

#[test]
fn s_alert_06_7_other_root_is_independent() {
    let (busy, free) = (Project::new(), Project::new());
    let _lock = InstanceLock::acquire(&busy.lock_file()).unwrap();
    let (code, text) = free.launch("tick");
    assert_eq!(code, Some(0), "{text}");
}

#[test]
fn s_alert_06_7_bad_settings_keep_running_record() {
    let mut no_threshold = settings();
    no_threshold["thresholds"]["review_qa"] = json!({});
    for bad in [no_threshold.to_string(), "{".into()] {
        let p = Project::new();
        assert_eq!(p.launch("tick").0, Some(0));
        let lock = InstanceLock::acquire(&p.lock_file()).unwrap();
        fs::write(p.files().config, &bad).unwrap();
        let before = p.all();
        let (code, text) = p.launch("tick");
        assert_eq!(code, Some(4), "{bad}: {text}");
        assert_eq!(p.all(), before, "{bad}");
        drop(lock);
        assert_eq!(p.launch("tick").0, Some(1), "{bad}");
        assert_eq!(p.last_run()["exitCode"], 1, "{bad}");
    }
}

#[test]
fn should_let_the_owner_turn_it_off_while_a_run_is_working() {
    let p = Project::new();
    let running = p.start_working_run();
    let (code, text) = p.launch("disable");
    assert_eq!(code, Some(0), "{text}");
    // Off is answered before the lock is looked at.
    let (code, text) = p.launch("tick");
    assert_eq!(code, Some(0), "{text}");
    assert!(text.contains("off"), "{text}");
    assert_eq!(ended(running.wait_with_output().unwrap()).0, Some(0));
    assert_eq!(
        p.last_run()["skippedCards"],
        5000,
        "the working run finished"
    );
}

#[test]
fn should_exit_2_and_write_nothing_when_the_lock_file_cannot_be_opened() {
    let folder = Project::new();
    fs::create_dir(folder.lock_file()).unwrap();
    let read_only = Project::new();
    fs::write(read_only.lock_file(), "").unwrap();
    let writable = fs::metadata(read_only.lock_file()).unwrap().permissions();
    let mut locked = writable.clone();
    locked.set_readonly(true);
    fs::set_permissions(read_only.lock_file(), locked).unwrap();
    for p in [&folder, &read_only] {
        let before = p.all();
        let (code, text) = p.launch("tick");
        assert_eq!(code, Some(2), "{text}");
        assert!(text.contains("monitor.lock"), "{text}");
        assert_eq!(p.all(), before);
    }
    fs::set_permissions(read_only.lock_file(), writable).unwrap();
    let (code, text) = read_only.launch("tick");
    assert_eq!(code, Some(0), "an existing lock file is not a lock: {text}");
}

/// Before the first setup even the folder of the lock is absent; that is a problem
/// with the settings.
#[test]
fn should_still_report_missing_settings_when_their_folder_is_missing() {
    let p = Project::new();
    fs::remove_dir_all(p.files().config.parent().unwrap()).unwrap();
    let before = p.all();
    let (code, text) = p.launch("tick");
    assert_eq!(code, Some(1), "{text}");
    assert!(text.contains("config"), "{text}");
    assert_eq!(p.all(), before);
}

#[test]
fn should_tell_a_held_lock_from_one_that_cannot_be_opened() {
    let p = Project::new();
    let held = InstanceLock::acquire(&p.lock_file()).unwrap();
    let busy = InstanceLock::acquire(&p.lock_file()).expect_err("held");
    assert_eq!(busy, LockError::Busy);
    drop(held);
    InstanceLock::acquire(&p.lock_file()).expect("released on drop");
    let nowhere = InstanceLock::acquire(&p.0.join("absent/monitor.lock"));
    assert!(matches!(nowhere, Err(LockError::Failed(_))));
}

// ---- 06-8: a killed run blocks nobody ----

const HOLDER: &str = "ALERT_TEST_HOLDS_LOCK";
const GRANDCHILD: &str = "ALERT_TEST_OUTLIVES_HOLDER";

fn play(role: &str, var: &str, value: &OsStr) -> Command {
    let mut c = Command::new(std::env::current_exe().unwrap());
    c.args(["--exact", role, "--nocapture"])
        .env_remove(HOLDER)
        .env(var, value);
    c
}

/// Not a check of its own: takes the lock, starts a process the way `gh` is started,
/// and is then killed by the test.
#[test]
fn lock_holder() {
    let Some(path) = std::env::var_os(HOLDER) else {
        return;
    };
    let _lock = InstanceLock::acquire(Path::new(&path)).expect("lock");
    // Same pipes as this process, so the test can talk to it after the kill.
    let mut child = play("grandchild", GRANDCHILD, OsStr::new("1"))
        .spawn()
        .unwrap();
    child.wait().unwrap();
}

/// Not a check of its own: answers every line until its input is closed.
#[test]
fn grandchild() {
    if std::env::var_os(GRANDCHILD).is_none() {
        return;
    }
    println!("\nstarted");
    for line in std::io::stdin().lines() {
        println!("\nanswer {}", line.unwrap());
    }
    // The test has closed the pipes: nothing is left to report to.
    std::process::exit(0);
}

#[test]
fn s_alert_06_8_killed_run_does_not_block() {
    let p = Project::new();
    let mut holder = play("lock_holder", HOLDER, p.lock_file().as_os_str())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut to_grandchild = holder.stdin.take().unwrap();
    let mut lines = BufReader::new(holder.stdout.take().unwrap()).lines();
    let mut wait_for = |wanted: &str| {
        let found = lines.by_ref().map(Result::unwrap).any(|l| l == wanted);
        assert!(found, "{wanted:?} never came");
    };
    wait_for("started");
    assert_eq!(p.launch("tick").0, Some(4), "the holder is working");

    holder.kill().unwrap();
    holder.wait().unwrap();
    assert!(p.lock_file().exists(), "left behind");
    let (code, text) = p.launch("tick");
    assert_eq!(code, Some(0), "{text}");
    // The process it had started was alive all along.
    writeln!(to_grandchild, "still there").unwrap();
    wait_for("answer still there");
}

#[test]
fn s_alert_06_8_killed_program_does_not_block() {
    let p = Project::new();
    let mut run = p.start_working_run();
    assert_eq!(p.launch("tick").0, Some(4));
    run.kill().unwrap();
    run.wait().unwrap();
    p.write_board(vec![item("T-1", STALE, None)]);
    let (code, text) = p.launch("tick");
    assert_eq!(code, Some(0), "{text}");
    assert_eq!(p.last_run()["exitCode"], 0);
}

// ---- 06-9: the token ----

struct FakeGh(Result<String, String>);
impl GhRunner for FakeGh {
    fn run(&self, args: &[&str], token: &str) -> Result<String, String> {
        assert_eq!(token, TOKEN);
        assert!(!args.join(" ").contains(TOKEN));
        self.0.clone()
    }
}

struct Fake(Result<String, String>);
impl Outside for Fake {
    type Board = BoardJsonFile;
    type GitHub = GhCliGitHub<FakeGh>;
    fn clock(&self) -> Rc<dyn ClockPort> {
        Rc::new(SystemClock)
    }
    fn token(&self) -> Option<String> {
        Some(TOKEN.into())
    }
    fn board(&self, path: &Path, clock: Rc<dyn ClockPort>) -> BoardJsonFile {
        BoardJsonFile::new(path, clock)
    }
    fn github(&self, repo: &str, token: Option<String>) -> Self::GitHub {
        GhCliGitHub::new(FakeGh(self.0.clone()), token).with_repo(repo)
    }
}

#[test]
fn s_alert_06_9_token_never_leaves_environment() {
    let open = json!({ "number": 1, "state": "OPEN", "statusCheckRollup": [] }).to_string();
    for (answer, code) in [
        (Ok(open), 0),
        (Err(format!("HTTP 401: bad credentials {TOKEN}")), 3),
        (Err(format!("pull request {TOKEN} not found")), 0),
        (Err("no such host".into()), 3),
    ] {
        let p = Project::new();
        p.write_board(vec![item("T-1", STALE, Some(1))]);
        let args: [OsString; 3] = ["tick".into(), "--root".into(), p.0.clone().into()];
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let got = run(&args, &Fake(answer.clone()), &mut out, &mut err);
        let shown = String::from_utf8([out, err].concat()).unwrap();
        assert_eq!(got, code, "{answer:?}: {shown}");
        assert!(!shown.contains(TOKEN), "{shown}");
        for (path, bytes) in p.all() {
            let text = String::from_utf8_lossy(&bytes).into_owned();
            assert!(!text.contains(TOKEN), "{}", path.display());
        }
        if code == 3 {
            assert!(shown.contains(TOKEN_VAR), "where to look: {shown}");
        }
        let run = p.last_run();
        assert_eq!(
            (&run["tokenSet"], &run["tokenUsable"]),
            (&json!(true), &json!(true))
        );
    }
}

#[test]
fn s_alert_06_9_missing_token_matters_only_when_needed() {
    let p = Project::new();
    p.write_board(vec![item("T-1", STALE, Some(1))]);
    let (code, text) = p.launch("tick");
    assert_eq!(code, Some(3), "{text}");
    let run = p.last_run();
    for shown in [text, run["reason"].to_string()] {
        assert!(
            shown.contains(TOKEN_VAR) && shown.contains("not set"),
            "{shown}"
        );
    }
    assert_eq!(run["tokenSet"], false);

    p.write_board(vec![item("T-1", STALE, None)]);
    let (code, text) = p.launch("tick");
    assert_eq!(code, Some(0), "{text}");
    assert!(!text.contains(TOKEN_VAR), "{text}");
    assert_eq!(p.last_run()["tokenSet"], false);
}

/// A token that cannot be used is not the same as none, and its value is not shown.
#[test]
fn should_report_an_unusable_token_value_without_showing_it() {
    let half_a_character = OsString::from_wide(&[0x67, 0x68, 0x70, 0xD800, 0x5A, 0x5A]);
    for bad in [half_a_character, "ghp ZZ".into(), "ghp_ZZ\n".into()] {
        let p = Project::new();
        p.write_board(vec![item("T-1", STALE, Some(1))]);
        let launch = || ended(p.command("tick").env(TOKEN_VAR, &bad).output().unwrap());
        let (code, text) = launch();
        assert_eq!(code, Some(3), "{text}");
        let run = p.last_run();
        for shown in [&text, &run["reason"].to_string()] {
            assert!(shown.contains(TOKEN_VAR), "{shown}");
            assert!(shown.contains("not a usable value"), "{shown}");
        }
        assert_eq!(
            (&run["tokenSet"], &run["tokenUsable"]),
            (&json!(true), &json!(false))
        );
        assert!(!text.contains("ZZ") && !run.to_string().contains("ZZ"));

        // Still worth saying when no card needs GitHub, but not a failure.
        p.write_board(vec![item("T-1", STALE, None)]);
        let (code, text) = launch();
        assert_eq!(code, Some(0), "{text}");
        assert!(text.contains("not a usable value"), "{text}");
    }
}
