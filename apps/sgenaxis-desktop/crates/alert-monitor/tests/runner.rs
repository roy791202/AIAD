//! T16 (PD-ALERT-RUNNER-01): the program, its file locations and its exit codes.
//! Every test has its own temporary project folder; no real board, settings folder
//! or GitHub is used.
mod common;
use eluslot_alert_monitor::adapters::boardjson::BoardJsonFile;
use eluslot_alert_monitor::adapters::clock::{utc_rfc3339, SystemClock};
use eluslot_alert_monitor::adapters::github::{GhCliGitHub, GhRunner};
use eluslot_alert_monitor::adapters::runner::{run, turn_on, Files, Outside, TOKEN_VAR};
use eluslot_alert_monitor::app::run_tick::parse_rfc3339;
use eluslot_alert_monitor::ports::*;
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

const T1: &str = "2026-01-05T09:00:00Z";
const STALE: &str = "2026-01-05T10:00:00Z";
const NOW: &str = "2026-01-06T09:00:00Z";
const LATER: &str = "2026-01-06T09:15:00Z";
const REPO: &str = "owner/name";
const TOKEN: &str = "ghp_SECRETTOKEN1234567890";
const EXE: &str = env!("CARGO_BIN_EXE_alert-monitor");

// ---- a temporary project ----

struct Project(PathBuf);
impl Project {
    fn empty() -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "alert-runner-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir_all(dir.join("docs")).unwrap();
        fs::create_dir_all(dir.join("tools/board/runtime/alert-monitor")).unwrap();
        common::plain_main(&dir);
        Self(dir)
    }
    /// `config`, a baseline at `T1` and one card long past the severe threshold.
    fn with(config: &str) -> Self {
        let p = Self::empty();
        fs::write(p.files().config, config).unwrap();
        fs::write(p.files().baseline, json!({ "enabledAt": T1 }).to_string()).unwrap();
        common::empty_marks(&p.files().marks);
        p.write_board(vec![item("T-1", STALE, None)]);
        p
    }
    fn on() -> Self {
        Self::with(&settings(json!(true)).to_string())
    }
    fn files(&self) -> Files {
        Files::under(&self.0)
    }
    fn write_board(&self, items: Vec<Value>) {
        let board = json!({ "version": 1, "project": "p", "updatedAt": T1, "items": items });
        fs::write(
            self.files().board,
            serde_json::to_string_pretty(&board).unwrap(),
        )
        .unwrap();
    }
    fn board(&self) -> String {
        fs::read_to_string(self.files().board).unwrap()
    }
    fn last_run(&self) -> Value {
        let text = fs::read_to_string(self.files().last_run).expect("last-run.json");
        serde_json::from_str(&text).unwrap()
    }
    /// Every file below the project folder with its bytes.
    fn all(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        fn walk(dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for entry in fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(&path, out);
                } else {
                    out.insert(path.clone(), fs::read(&path).unwrap());
                }
            }
        }
        let mut out = BTreeMap::new();
        walk(&self.0, &mut out);
        out
    }
    fn args(&self, command: &[&str]) -> Vec<OsString> {
        let mut args: Vec<OsString> = command.iter().map(OsString::from).collect();
        args.push("--root".into());
        args.push(self.0.clone().into());
        args
    }
    fn launch(&self, command: &[&str]) -> Ended {
        launch(&self.args(command), &self.0)
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn settings(enabled: Value) -> Value {
    json!({
        "repo": REPO,
        "github_tick_budget_seconds": 120,
        "alert_monitor": { "enabled": enabled, "mode": "write" },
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

// ---- the real program ----

struct Ended {
    code: Option<i32>,
    out: String,
    err: String,
}
impl Ended {
    fn text(&self) -> String {
        format!("{}{}", self.out, self.err)
    }
}

/// Start the program without its token variable. The usual ones are set and must
/// not be used instead.
fn launch(args: &[OsString], working_dir: &Path) -> Ended {
    let done = Command::new(EXE)
        .args(args)
        .current_dir(working_dir)
        .env_remove(TOKEN_VAR)
        .envs([("GH_TOKEN", TOKEN), ("GITHUB_TOKEN", TOKEN)])
        .output()
        .expect("start the program");
    Ended {
        code: done.status.code(),
        out: String::from_utf8(done.stdout).unwrap(),
        err: String::from_utf8(done.stderr).unwrap(),
    }
}

// ---- the same entry function with fakes ----

struct At(&'static str);
impl ClockPort for At {
    fn now_rfc3339(&self) -> String {
        self.0.into()
    }
}

#[derive(Default)]
struct Counts {
    reads: Cell<usize>,
    writes: Cell<usize>,
    github: RefCell<Vec<String>>,
    tokens: Cell<usize>,
}

/// The real board file, counted; `broken` makes every write fail.
#[derive(Clone)]
struct CountingBoard {
    inner: BoardJsonFile,
    counts: Rc<Counts>,
    broken: bool,
}
impl BoardReadPort for CountingBoard {
    fn cards(&self) -> Result<Vec<CardView>, PortError> {
        self.counts.reads.set(self.counts.reads.get() + 1);
        self.inner.cards()
    }
}
impl BoardWritePort for CountingBoard {
    fn set_light(&mut self, id: &str, l: WritableLight, why: &str) -> Result<(), PortError> {
        self.inner.set_light(id, l, why)
    }
    fn append_note(&mut self, id: &str, text: &str) -> Result<(), PortError> {
        self.inner.append_note(id, text)
    }
    fn append_history(&mut self, id: &str, note: &str) -> Result<(), PortError> {
        self.inner.append_history(id, note)
    }
    fn create_fix_card(&mut self, fix: &FixCardSpec) -> Result<String, PortError> {
        self.inner.create_fix_card(fix)
    }
    fn commit(&mut self) -> CommitReport {
        self.counts.writes.set(self.counts.writes.get() + 1);
        if self.broken {
            return CommitReport {
                failure: Some(PortError::Unavailable("disk full".into())),
                ..CommitReport::default()
            };
        }
        self.inner.commit()
    }
}

/// `gh` that always answers the same, and records its arguments.
struct FakeGh {
    answer: Result<String, String>,
    counts: Rc<Counts>,
}
impl GhRunner for FakeGh {
    fn run(&self, args: &[&str], token: &str) -> Result<String, String> {
        assert_eq!(token, TOKEN);
        self.counts.github.borrow_mut().push(args.join(" "));
        self.answer.clone()
    }
}

struct Fake {
    now: &'static str,
    token: Option<&'static str>,
    gh: Result<String, String>,
    broken_board: bool,
    counts: Rc<Counts>,
}
impl Default for Fake {
    fn default() -> Self {
        Self {
            now: NOW,
            token: Some(TOKEN),
            gh: Ok(json!({ "number": 1, "state": "OPEN", "statusCheckRollup": [] }).to_string()),
            broken_board: false,
            counts: Rc::default(),
        }
    }
}
impl Outside for Fake {
    type Board = CountingBoard;
    type GitHub = GhCliGitHub<FakeGh>;
    fn clock(&self) -> Rc<dyn ClockPort> {
        Rc::new(At(self.now))
    }
    fn token(&self) -> Option<String> {
        self.counts.tokens.set(self.counts.tokens.get() + 1);
        self.token.map(String::from)
    }
    fn board(&self, path: &Path, clock: Rc<dyn ClockPort>) -> CountingBoard {
        CountingBoard {
            inner: BoardJsonFile::new(path, clock),
            counts: self.counts.clone(),
            broken: self.broken_board,
        }
    }
    fn github(&self, repo: &str, token: Option<String>) -> GhCliGitHub<FakeGh> {
        let gh = FakeGh {
            answer: self.gh.clone(),
            counts: self.counts.clone(),
        };
        GhCliGitHub::new(gh, token).with_repo(repo)
    }
}

fn in_process(p: &Project, command: &[&str], fake: &Fake) -> (u8, String) {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run(&p.args(command), fake, &mut out, &mut err);
    out.extend(err);
    (code, String::from_utf8(out).unwrap())
}

// ---- 06-4: one launch, one tick, one exit code ----

#[test]
fn s_alert_06_4_one_tick_then_exit_code() {
    let now = SystemClock.now_rfc3339();
    let fresh = |p: &Project| p.write_board(vec![item("T-1", &now, None)]);
    let needs_github = |p: &Project| p.write_board(vec![item("T-1", STALE, Some(1))]);
    let no_board = |p: &Project| fs::remove_file(p.files().board).unwrap();
    type Prepare<'a> = &'a dyn Fn(&Project);
    let rows: [(&str, Prepare, i32); 3] = [
        ("fresh cards", &fresh, 0),
        ("GitHub needed, no token", &needs_github, 3),
        ("no board", &no_board, 2),
    ];
    for (name, prepare, code) in rows {
        let p = Project::on();
        prepare(&p);
        let before = p.all();
        let ended = p.launch(&["tick"]);
        assert_eq!(ended.code, Some(code), "{name}: {}", ended.text());
        let run = &p.last_run()["manual"];
        assert_eq!(run["exitCode"], code, "{name}");
        assert!(!run["reason"].as_str().unwrap().is_empty(), "{name}");
        let at = parse_rfc3339(run["at"].as_str().unwrap()).expect("time");
        assert!(at >= parse_rfc3339(&now).unwrap(), "{name}");
        assert_eq!(run["degraded"], json!(code == 3), "{name}");
        assert_eq!(run["tokenSet"], json!(false), "{name}");
        let board = p.files().board;
        assert_eq!(p.all().get(&board), before.get(&board), "{name}");
    }
}

#[test]
fn should_judge_the_board_once_per_launch_with_the_token_and_repository() {
    let p = Project::on();
    p.write_board(vec![
        item("T-1", STALE, Some(1)),
        item("OLD", "2026-01-04T00:00:00Z", Some(2)),
    ]);
    let fake = Fake::default();
    let (code, text) = in_process(&p, &["tick"], &fake);
    assert_eq!(code, 0, "{text}");
    assert_eq!((fake.counts.reads.get(), fake.counts.writes.get()), (1, 1));
    let asked = fake.counts.github.borrow();
    assert_eq!(
        asked.len(),
        1,
        "the card before the baseline is not looked up"
    );
    assert!(asked[0].contains(REPO), "{asked:?}");
    let board: Value = serde_json::from_str(&p.board()).unwrap();
    assert_eq!(board["items"][0]["light"], "Red");
    assert_eq!(board["items"][1]["light"], "Green");
    let state = fs::read_to_string(p.files().state).unwrap();
    assert!(state.contains(NOW), "{state}");
}

#[test]
fn s_alert_06_4_failure_wins_over_degraded() {
    let p = Project::on();
    p.write_board(vec![item("T-1", STALE, Some(1)), item("T-2", STALE, None)]);
    let fake = Fake {
        gh: Err("HTTP 401".into()),
        broken_board: true,
        ..Fake::default()
    };
    let (code, text) = in_process(&p, &["tick"], &fake);
    assert_eq!(code, 2, "{text}");
    let run = &p.last_run()["manual"];
    assert_eq!(
        (&run["exitCode"], &run["degraded"]),
        (&json!(2), &json!(true))
    );
}

#[test]
fn should_exit_2_when_one_card_cannot_be_written() {
    let p = Project::on();
    p.write_board(vec![
        item("T-1", STALE, None),
        item("TWIN", STALE, None),
        item("TWIN", STALE, None),
    ]);
    let (code, text) = in_process(&p, &["tick"], &Fake::default());
    assert_eq!(code, 2, "{text}");
    assert!(p.board().contains("\"Red\""), "the other card is written");
    assert!(p.last_run()["manual"]["notWrittenCards"].as_u64() > Some(0));
}

#[test]
fn s_alert_06_4_last_run_is_overwritten() {
    let p = Project::on();
    in_process(&p, &["tick"], &Fake::default());
    fs::remove_file(p.files().board).unwrap();
    let later = |now| Fake {
        now,
        ..Fake::default()
    };
    in_process(&p, &["tick"], &later(LATER));
    let runs = p.last_run();
    assert_eq!(runs["manual"]["at"], LATER);
    assert_eq!(runs["manual"]["exitCode"], 2);
    assert_eq!(runs["scheduled"], Value::Null);
    // A scheduled run has its own place and leaves the manual one alone.
    in_process(&p, &["tick", "--scheduled"], &later(NOW));
    let after = p.last_run();
    assert_eq!(after["scheduled"]["at"], NOW);
    assert_eq!(after["manual"], runs["manual"]);
    in_process(&p, &["tick"], &later(NOW));
    assert_eq!(p.last_run()["scheduled"], after["scheduled"]);
    // A damaged record is started over.
    fs::write(p.files().last_run, "{").unwrap();
    in_process(&p, &["tick"], &later(NOW));
    assert_eq!(p.last_run()["manual"]["at"], NOW);
}

#[test]
fn should_only_warn_when_the_last_run_cannot_be_recorded() {
    let p = Project::on();
    fs::create_dir_all(p.files().last_run.join("x")).unwrap();
    let (code, text) = in_process(&p, &["tick"], &Fake::default());
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("warning: last-run.json"), "{text}");
}

#[test]
fn should_keep_external_and_card_text_out_of_the_last_run() {
    for (answer, code) in [
        (format!("HTTP 401 BADTEXT {TOKEN}"), 3),
        (format!("BADTEXT 404 {TOKEN}"), 0),
    ] {
        let p = Project::on();
        p.write_board(vec![
            item("BADTEXT\u{1b}[2J", STALE, Some(1)),
            item("T-2", "BADTEXT", None),
        ]);
        let fake = Fake {
            gh: Err(answer),
            ..Fake::default()
        };
        let (got, text) = in_process(&p, &["tick"], &fake);
        assert_eq!(got, code, "{text}");
        let run = p.last_run()["manual"].to_string();
        assert!(!run.contains("BADTEXT"), "{run}");
        assert!(p.last_run()["manual"]["skippedCards"].as_u64() > Some(0));
        assert_eq!(p.last_run()["manual"]["tokenSet"], true);
        assert!(!text.contains('\u{1b}'), "{text:?}");
        for shown in p.all().into_values().chain([text.into_bytes()]) {
            assert!(!String::from_utf8_lossy(&shown).contains(TOKEN));
        }
        let asked = fake.counts.github.borrow().join(" ");
        assert!(!asked.is_empty() && !asked.contains(TOKEN), "{asked}");
    }
}

// ---- 06-5: off means nothing happens ----

#[test]
fn s_alert_06_5_off_touches_nothing() {
    let mut absent = settings(json!(true));
    absent.as_object_mut().unwrap().remove("alert_monitor");
    let turned_off = Project::on();
    let fake = Fake::default();
    assert_eq!(in_process(&turned_off, &["disable"], &fake).0, 0);
    for p in [
        Project::with(&absent.to_string()),
        Project::with(&settings(json!(false)).to_string()),
        turned_off,
    ] {
        p.write_board(vec![item("T-1", STALE, Some(1))]);
        let before = p.all();
        let fake = Fake::default();
        let (code, text) = in_process(&p, &["tick"], &fake);
        assert_eq!(code, 0, "{text}");
        assert!(text.contains("off"), "{text}");
        let c = &fake.counts;
        assert_eq!((c.reads.get(), c.writes.get(), c.tokens.get()), (0, 0, 0));
        assert!(c.github.borrow().is_empty());
        assert_eq!(p.all(), before, "no file added or changed");
    }
}

#[test]
fn s_alert_06_5_off_ignores_other_settings() {
    let p = Project::with(&json!({ "alert_monitor": { "enabled": false } }).to_string());
    fs::remove_file(p.files().baseline).unwrap();
    fs::remove_file(p.files().board).unwrap();
    let ended = p.launch(&["tick"]);
    assert_eq!(ended.code, Some(0), "{}", ended.text());
    assert!(ended.out.contains("off"), "{}", ended.out);
}

// ---- 06-6: unusable settings ----

#[test]
fn s_alert_06_6_unusable_settings_exit_1() {
    let change = |f: &dyn Fn(&mut Value)| {
        let mut v = settings(json!(true));
        f(&mut v);
        v.to_string()
    };
    let rows = [
        ("{".to_string(), "JSON"),
        (
            change(&|v| v["alert_monitor"]["enabled"] = json!("true")),
            "alert_monitor.enabled",
        ),
        (
            change(&|v| v["thresholds"]["review_qa"] = json!({ "warn_minutes": 1 })),
            "thresholds.review_qa.severe_minutes",
        ),
        (
            change(&|v| v["github_token"] = json!(TOKEN)),
            "github_token",
        ),
        (
            change(&|v| v["alert_monitor"]["mode"] = json!("Write")),
            "alert_monitor.mode",
        ),
    ];
    let check = |p: &Project, named: &str| {
        let board = p.board();
        let ended = p.launch(&["tick"]);
        assert_eq!(ended.code, Some(1), "{named}: {}", ended.text());
        assert!(ended.err.contains(named), "{named}: {}", ended.err);
        assert!(!ended.text().contains(TOKEN), "{named}");
        assert_eq!(p.board(), board, "{named}");
        let run = p.last_run()["manual"].clone();
        assert_eq!(
            (&run["exitCode"], &run["judged"]),
            (&json!(1), &json!("none"))
        );
        assert!(!run.to_string().contains(TOKEN));
    };
    for (config, named) in rows {
        check(&Project::with(&config), named);
    }
    let p = Project::on();
    fs::remove_file(p.files().config).unwrap();
    check(&p, "config");
    let p = Project::on();
    fs::remove_file(p.files().baseline).unwrap();
    check(&p, "baseline is missing");
    assert!(!p.files().baseline.exists());
    let p = Project::on();
    fs::write(p.files().baseline, "damaged").unwrap();
    check(&p, "baseline is not readable");
}

#[test]
fn should_not_reach_board_or_github_with_unusable_settings() {
    let p = Project::with(&settings(json!("true")).to_string());
    let no_baseline = Project::on();
    fs::remove_file(no_baseline.files().baseline).unwrap();
    for p in [p, no_baseline] {
        let fake = Fake::default();
        assert_eq!(in_process(&p, &["tick"], &fake).0, 1);
        assert_eq!((fake.counts.reads.get(), fake.counts.writes.get()), (0, 0));
        assert!(fake.counts.github.borrow().is_empty());
    }
}

#[test]
fn s_alert_06_6_unusable_arguments_exit_1() {
    let p = Project::on();
    let root = p.0.to_str().unwrap();
    let absent = p.0.join("absent");
    let file = p.files().board;
    let before = p.all();
    let rows: Vec<(Vec<&str>, &str)> = vec![
        (vec![], "command"),
        (vec!["tick"], "--root"),
        (vec!["tick", "--root"], "--root"),
        (vec!["tick", "--root", "."], "absolute"),
        (vec!["tick", "--root", ""], "absolute"),
        (vec!["tick", "--root", absent.to_str().unwrap()], "--root"),
        (vec!["tick", "--root", file.to_str().unwrap()], "--root"),
        (vec!["tick", "--root", root, "--root", root], "--root"),
        (vec![TOKEN, "--root", root], "command"),
        (vec!["--root", root, "tick"], "command"),
        (vec!["tick", "--root", root, "--token", TOKEN], "--root"),
        (vec!["enable", "--root", root, "--scheduled"], "--scheduled"),
    ];
    for (args, named) in rows {
        let args: Vec<OsString> = args.into_iter().map(OsString::from).collect();
        // Started inside the project: that must not stand in for --root.
        let ended = launch(&args, &p.0);
        assert_eq!(ended.code, Some(1), "{args:?}: {}", ended.text());
        assert!(ended.err.contains(named), "{args:?}: {}", ended.err);
        assert!(!ended.text().contains(TOKEN), "{}", ended.text());
        assert_eq!(p.all(), before, "{args:?}");
    }
}

#[test]
fn s_alert_06_6_working_directory_is_not_used() {
    let (here, chosen) = (Project::on(), Project::on());
    let untouched = here.all();
    let ended = launch(&chosen.args(&["tick"]), &here.0);
    assert_eq!(ended.code, Some(0), "{}", ended.text());
    assert_eq!(here.all(), untouched);
    assert!(chosen.board().contains("\"Red\""));
    assert_eq!(chosen.last_run()["manual"]["exitCode"], 0);
}

// ---- enable, disable, help ----

#[test]
fn should_enable_and_disable_from_the_command_line() {
    let p = Project::with(&settings(json!(false)).to_string());
    fs::remove_file(p.files().baseline).unwrap();
    let board = p.board();
    let ended = p.launch(&["enable"]);
    assert_eq!(ended.code, Some(0), "{}", ended.text());
    assert!(ended.out.contains("WARNING"), "{}", ended.out);
    let text = fs::read_to_string(p.files().baseline).unwrap();
    let baseline: Value = serde_json::from_str(&text).unwrap();
    assert!(parse_rfc3339(baseline["enabledAt"].as_str().unwrap()).is_some());
    // The old card is older than the baseline just taken.
    assert_eq!(p.launch(&["tick"]).code, Some(0));
    assert_eq!(p.launch(&["disable"]).code, Some(0));
    assert_eq!(fs::read_to_string(p.files().baseline).unwrap(), text);
    assert!(p.launch(&["enable"]).out.contains("no longer followed"));
    assert_eq!(p.board(), board);

    let bad = Project::with(&json!({ "alert_monitor": {} }).to_string());
    let before = bad.all();
    let ended = bad.launch(&["enable"]);
    assert_eq!(ended.code, Some(1));
    assert!(ended.err.contains("repo"), "{}", ended.err);
    assert_eq!(bad.all(), before);
}

#[test]
fn should_exit_2_when_the_switch_cannot_be_written() {
    let p = Project::with(&settings(json!(false)).to_string());
    fs::remove_file(p.files().baseline).unwrap();
    fs::create_dir_all(p.files().baseline.join("x")).unwrap();
    let ended = p.launch(&["enable"]);
    assert_eq!(ended.code, Some(2), "{}", ended.text());
    assert!(p.launch(&["tick"]).out.contains("off"));
}

/// Writing the baseline over the settings would destroy them.
#[test]
fn should_refuse_one_file_for_settings_and_baseline() {
    let p = Project::with(&settings(json!(false)).to_string());
    let files = p.files();
    assert_ne!(files.config, files.baseline);
    let before = p.all();
    let other_spelling = files
        .config
        .parent()
        .unwrap()
        .join("./../alert-monitor/config.json");
    for baseline in [files.config.clone(), other_spelling] {
        let shared = Files {
            baseline,
            ..files.clone()
        };
        let err = turn_on(&shared, &At(NOW)).expect_err("one file");
        assert!(matches!(err, PortError::Rejected(_)), "{err}");
        assert!(err.to_string().contains("different files"), "{err}");
        assert_eq!(p.all(), before);
    }
}

#[test]
fn should_explain_everything_in_the_help_and_change_nothing() {
    let p = Project::on();
    let before = p.all();
    for args in [vec!["--help"], vec!["-h"], vec!["tick", "--help"]] {
        let args: Vec<OsString> = args.into_iter().map(OsString::from).collect();
        let done = Command::new(EXE)
            .args(&args)
            .env(TOKEN_VAR, TOKEN)
            .current_dir(&p.0)
            .output()
            .unwrap();
        assert_eq!(done.status.code(), Some(0));
        let text = String::from_utf8(done.stdout).unwrap();
        for word in [
            "tick",
            "enable",
            "disable",
            "--root",
            "--scheduled",
            "--help",
            TOKEN_VAR,
            "WARNING",
            "WRITES",
            "docs/board.json",
            "config.json",
            "Exit codes",
        ] {
            assert!(text.contains(word), "{word}: {text}");
        }
        assert!(!text.contains(TOKEN));
    }
    assert_eq!(p.all(), before);
}

// ---- clock ----

#[test]
fn should_format_utc_seconds() {
    for (secs, text) in [
        (0, "1970-01-01T00:00:00Z"),
        (951_782_399, "2000-02-28T23:59:59Z"),
        (951_782_400, "2000-02-29T00:00:00Z"),
        (951_868_800, "2000-03-01T00:00:00Z"),
        (1_798_761_599, "2026-12-31T23:59:59Z"),
        (4_107_542_400, "2100-03-01T00:00:00Z"),
    ] {
        assert_eq!(utc_rfc3339(secs), text);
    }
    // Every day of four centuries reads back as itself.
    for day in 0..146_097u64 {
        let secs = day * 86_400 + 45_296;
        assert_eq!(parse_rfc3339(&utc_rfc3339(secs)), Some(secs as i64));
    }
    assert!(SystemClock.now_rfc3339().ends_with('Z'));
}
