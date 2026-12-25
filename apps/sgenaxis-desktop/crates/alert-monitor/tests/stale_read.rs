//! T24 (PD-ALERT-STALE-READ-01): while the board in the project folder is out of date, the
//! board of `main` on GitHub is judged instead, and nothing but the monitor's own files
//! changes. Every repository is made here, with a bare one on the same disk as `origin`.
#![cfg(windows)]
mod common;
use common::{git, isolate};
use eluslot_alert_monitor::adapters::boardjson::BoardJsonFile;
use eluslot_alert_monitor::adapters::github::{FakeGitHub, FakeScenario};
use eluslot_alert_monitor::adapters::runner::{run, Files, Outside, TOKEN_VAR};
use eluslot_alert_monitor::ports::ClockPort;
use serde_json::{json, Value};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

const EXE: &str = env!("CARGO_BIN_EXE_alert-monitor");
const BASELINE: &str = "2026-01-05T09:00:00Z";
const OLD: &str = "2026-01-05T08:00:00Z";
const STALE: &str = "2026-01-05T10:00:00Z";
const LAST_SUCCESS: &str = r#"{"lastSuccessTickAt":"2026-01-05T11:00:00Z"}"#;
const FROM_MAIN: &str = "main, read only";

fn item(id: &str, updated: &str) -> Value {
    json!({
        "id": id, "level": "Task", "title": "t", "status": "In Progress", "light": "Green",
        "createdAt": "2026-01-01T00:00:00Z", "updatedAt": updated, "prUrl": null
    })
}
fn with_pr(id: &str, number: u64) -> Value {
    let mut card = item(id, STALE);
    card["prUrl"] = json!(format!("https://github.com/owner/name/pull/{number}"));
    card
}
fn board_text(items: Vec<Value>) -> String {
    let board = json!({ "version": 1, "project": "p", "updatedAt": STALE, "items": items });
    serde_json::to_string_pretty(&board).unwrap()
}

/// `work` is the Owner's folder, `other` somebody else's clone, `origin.git` GitHub.
/// The card of the first board, `T-LOCAL`, has stood still for long.
struct Repo(PathBuf);
impl Repo {
    fn new(mode: &str) -> Self {
        isolate();
        std::env::remove_var(TOKEN_VAR);
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::SeqCst);
        let dir = format!("alert stale 看板 {}-{n}", std::process::id());
        let r = Self(std::env::temp_dir().join(dir));
        fs::create_dir_all(r.0.join("origin.git")).unwrap();
        git(&r.0.join("origin.git"), &["init", "-q", "--bare"]);
        git(&r.0, &["clone", "-q", "origin.git", "other"]);
        fs::write(r.0.join("other/.gitignore"), "tools/board/runtime/\n").unwrap();
        r.push(vec![item("T-LOCAL", STALE)]);
        git(&r.0, &["clone", "-q", "origin.git", "work"]);
        let files = r.files();
        fs::create_dir_all(files.config.parent().unwrap()).unwrap();
        let config = json!({
            "repo": "owner/name",
            "github_tick_budget_seconds": 120,
            "alert_monitor": { "enabled": true, "mode": mode },
            "thresholds": {
                "in_progress": { "warn_minutes": 120, "severe_minutes": 240 },
                "review_qa": { "warn_minutes": 240, "severe_minutes": 720 }
            }
        });
        fs::write(files.config, config.to_string()).unwrap();
        let baseline = json!({ "enabledAt": BASELINE }).to_string();
        fs::write(files.baseline, baseline).unwrap();
        common::empty_marks(&files.marks);
        fs::write(files.state, LAST_SUCCESS).unwrap();
        r
    }
    fn work(&self) -> PathBuf {
        self.0.join("work")
    }
    fn files(&self) -> Files {
        Files::under(&self.work())
    }
    fn own(&self, name: &str) -> PathBuf {
        self.files().config.with_file_name(name)
    }
    /// A new board on GitHub.
    fn push(&self, items: Vec<Value>) {
        self.push_bytes(board_text(items).as_bytes());
    }
    fn push_bytes(&self, board: &[u8]) {
        fs::create_dir_all(self.0.join("other/docs")).unwrap();
        fs::write(self.0.join("other/docs/board.json"), board).unwrap();
        self.push_all();
    }
    fn push_all(&self) {
        let other = self.0.join("other");
        git(&other, &["add", "-A"]);
        git(&other, &["commit", "-q", "-m", "board"]);
        git(&other, &["push", "-q", "origin", "HEAD:refs/heads/main"]);
    }
    /// The Owner updates the folder.
    fn pull(&self) {
        git(&self.work(), &["pull", "-q", "--ff-only"]);
    }
    fn commit_of_main(&self) -> String {
        git(
            &self.0.join("origin.git"),
            &["rev-parse", "refs/heads/main"],
        )
    }
    fn json(&self, name: &str) -> Value {
        let text = fs::read_to_string(self.own(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        serde_json::from_str(&text).unwrap()
    }
    fn last_run(&self) -> Value {
        self.json("last-run.json")["manual"].take()
    }
    /// `(card, light, first seen, last seen)` of `main-observed.json`.
    fn seen(&self) -> Vec<[String; 4]> {
        let all = self.json("main-observed.json");
        let text = |c: &Value, key: &str| c[key].as_str().unwrap().to_string();
        let keys = ["cardId", "light", "firstSeenAt", "lastSeenAt"];
        let cards = all["cards"].as_array().unwrap().iter();
        cards.map(|c| keys.map(|key| text(c, key))).collect()
    }
    /// `(card, since)` of `marks.json`.
    fn red_starts(&self) -> Vec<(String, String)> {
        let marks = self.json("marks.json");
        // What was not written to the board must not look as if it was.
        assert_eq!(
            (&marks["pending"], &marks["written"]),
            (&json!([]), &json!([]))
        );
        let text = |r: &Value, key: &str| r[key].as_str().unwrap().to_string();
        let starts = marks["redStarts"].as_array().unwrap().iter();
        starts
            .map(|r| (text(r, "cardId"), text(r, "since")))
            .collect()
    }
    /// The board, what git says of the folder, and the last successful check.
    fn untouched(&self) -> (Vec<u8>, String, String) {
        let git = |args: &[&str]| git(&self.work(), args);
        let state = [
            git(&["symbolic-ref", "HEAD"]),
            git(&["rev-parse", "HEAD"]),
            git(&["ls-files", "--stage"]),
            git(&["status", "--porcelain"]),
            git(&["stash", "list"]),
        ];
        (
            fs::read(self.files().board).unwrap(),
            state.join("\n"),
            fs::read_to_string(self.files().state).unwrap(),
        )
    }
    /// The real program with the real time.
    fn launch(&self) -> (i32, String) {
        let mut c = Command::new(EXE);
        let done = c
            .arg("tick")
            .arg("--root")
            .arg(self.work())
            .output()
            .unwrap();
        let text = String::from_utf8([done.stdout, done.stderr].concat()).unwrap();
        (done.status.code().unwrap(), text)
    }
    fn tick(&self, world: &World) -> (u8, String) {
        let args: [OsString; 3] = ["tick".into(), "--root".into(), self.work().into()];
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run(&args, world, &mut out, &mut err);
        (code, String::from_utf8([out, err].concat()).unwrap())
    }
    fn tick_at(&self, now: &'static str) -> (u8, String) {
        self.tick(&World {
            now,
            pr: FakeScenario::None,
        })
    }
}
impl Drop for Repo {
    fn drop(&mut self) {
        // Git marks its object files read-only; Windows refuses to delete those.
        let _ = Command::new("cmd")
            .args(["/c", "rmdir", "/s", "/q"])
            .arg(&self.0)
            .output();
    }
}

struct At(&'static str);
impl ClockPort for At {
    fn now_rfc3339(&self) -> String {
        self.0.into()
    }
}

/// `pr` is what GitHub says about pull request 7.
struct World {
    now: &'static str,
    pr: FakeScenario,
}
impl Outside for World {
    type Board = BoardJsonFile;
    type GitHub = FakeGitHub;
    fn clock(&self) -> Rc<dyn ClockPort> {
        Rc::new(At(self.now))
    }
    fn token(&self) -> Option<String> {
        None
    }
    fn board(&self, path: &Path, clock: Rc<dyn ClockPort>) -> BoardJsonFile {
        BoardJsonFile::new(path, clock)
    }
    fn github(&self, repo: &str, _token: Option<String>) -> FakeGitHub {
        let mut github = FakeGitHub::new().with_repo(repo);
        github.set_pr(7, self.pr);
        github
    }
}

// ---- 07-10 ----

#[test]
fn s_alert_07_10_judges_main_read_only() {
    for mode in ["write", "observe"] {
        let r = Repo::new(mode);
        r.push(vec![
            item("T-STALLED", STALE),
            item("T-BEFORE", OLD),
            item("T-FINE", "2026-01-06T11:30:00Z"),
        ]);
        fs::write(r.work().join("mine.txt"), "x").unwrap();
        let before = r.untouched();
        let (code, text) = r.tick_at("2026-01-06T12:00:00Z");
        assert_eq!(code, 6, "{mode}: {text}");
        assert_eq!(r.untouched(), before, "{mode}");
        assert!(!r.files().observed.exists(), "{mode}");

        let now = "2026-01-06T12:00:00Z";
        assert_eq!(r.seen(), [["T-STALLED", "Red", now, now]], "{mode}");
        let entry = r.json("main-observed.json")["cards"][0].take();
        assert_eq!(entry["progressAt"], STALE);
        assert!(entry["reason"].as_str().unwrap().contains("stalled"));
        let run = r.last_run();
        assert_eq!(run["exitCode"], 6, "{mode}");
        assert_eq!(run["judged"], FROM_MAIN, "{mode}");
        assert_eq!(run["commit"], json!(r.commit_of_main()), "{mode}");
        assert_eq!(run["degraded"], false, "{mode}");
        // The Owner is told what was judged, where the result is and what to do.
        for words in ["main-observed.json", "git pull --ff-only", "not changed"] {
            assert!(text.contains(words), "{mode}: {words}: {text}");
        }
    }
}

/// What the board says is taken byte for byte, whatever line ends git would write.
#[test]
fn s_alert_07_10_takes_the_board_of_the_commit() {
    let r = Repo::new("observe");
    let board = format!("\u{feff}{}", board_text(vec![item("看板", STALE)]));
    let board = board.replace('\n', "\r\n");
    git(&r.0.join("other"), &["config", "core.autocrlf", "false"]);
    git(&r.work(), &["config", "core.autocrlf", "input"]);
    r.push_bytes(board.as_bytes());
    assert_eq!(r.tick_at("2026-01-06T12:00:00Z").0, 6);
    assert_eq!(
        fs::read(r.own("main-board.json")).unwrap(),
        board.as_bytes()
    );
    assert_eq!(r.seen()[0][0], "看板");
}

#[test]
fn s_alert_07_10_records_once() {
    let r = Repo::new("write");
    let earlier = r#"{"cards":[]}"#;
    fs::write(r.files().observed, earlier).unwrap();
    r.push(vec![item("T-1", STALE)]);
    let (first, last) = ("2026-01-05T12:10:00Z", "2026-01-05T12:40:00Z");
    for now in [first, "2026-01-05T12:25:00Z", last] {
        assert_eq!(r.tick_at(now).0, 6);
    }
    let yellow = ["T-1", "Yellow", first, last];
    assert_eq!(r.seen(), [yellow]);
    assert_eq!(r.red_starts(), []);
    let red = "2026-01-05T14:10:00Z";
    assert_eq!(r.tick_at(red).0, 6);
    assert_eq!(r.seen(), [yellow, ["T-1", "Red", red, red]]);
    let observed = fs::read_to_string(r.files().observed).unwrap();
    assert_eq!(observed, earlier);
}

// ---- 07-11 ----

#[test]
fn s_alert_07_11_result_names_what_was_judged() {
    let newer = |r: &Repo| r.push(vec![item("T-1", STALE)]);
    let topic = |r: &Repo| {
        r.push(vec![item("T-1", STALE)]);
        git(&r.work(), &["switch", "-q", "-c", "topic"]);
    };
    let gone = |r: &Repo| {
        fs::remove_file(r.0.join("other/docs/board.json")).unwrap();
        r.push_all();
    };
    let cut = |r: &Repo| {
        let text = board_text(vec![item("T-1", STALE)]);
        r.push_bytes(&text.as_bytes()[..text.len() - 3]);
    };
    // Valid but for one byte: what git prints is not what is on GitHub.
    let not_text = |r: &Repo| {
        let mut card = item("T-1", STALE);
        card["title"] = json!("#");
        let mut bytes = board_text(vec![card]).into_bytes();
        let at = bytes.iter().position(|b| *b == b'#').unwrap();
        bytes[at] = 0xff;
        r.push_bytes(&bytes);
    };
    type Change<'a> = (&'a str, &'a dyn Fn(&Repo), i32, &'a str, bool);
    let rows: [Change; 9] = [
        ("current", &|_| {}, 0, "local", false),
        ("out of date", &newer, 6, FROM_MAIN, false),
        (
            "out of date, no GitHub",
            &|r| r.push(vec![with_pr("T-1", 7), item("T-2", STALE)]),
            6,
            FROM_MAIN,
            true,
        ),
        ("main: no board", &gone, 2, "none", true),
        ("main: empty", &|r| r.push_bytes(b""), 2, "none", true),
        ("main: no items", &|r| r.push_bytes(b"{}"), 2, "none", true),
        ("main: cut off", &cut, 2, "none", true),
        ("main: not text", &not_text, 2, "none", false),
        ("another branch", &topic, 5, "none", false),
    ];
    for (name, change, code, judged, degraded) in rows {
        let r = Repo::new("write");
        change(&r);
        let before = r.untouched();
        let (got, text) = r.launch();
        assert_eq!(got, code, "{name}: {text}");
        let run = r.last_run();
        assert_eq!(run["exitCode"], code, "{name}");
        assert_eq!(run["judged"], judged, "{name}");
        assert_eq!(run["degraded"], degraded, "{name}: {text}");
        let is_from_main = judged == FROM_MAIN;
        let commit = is_from_main.then(|| r.commit_of_main());
        assert_eq!(run["commit"], json!(commit), "{name}");
        assert_eq!(r.own("main-observed.json").exists(), is_from_main, "{name}");
        if code == 0 {
            assert_ne!(r.untouched().2, before.2, "{name}: the last success");
        } else {
            assert_eq!(r.untouched(), before, "{name}");
        }
        if code == 2 {
            let reason = run["reason"].as_str().unwrap();
            assert!(reason.contains("board of main"), "{name}: {reason}");
            assert_eq!(r.red_starts(), [], "{name}");
        }
        if name == "out of date, no GitHub" {
            assert_eq!(r.seen().len(), 1, "the other card is judged");
            assert!(text.contains(TOKEN_VAR), "{text}");
        }
    }
}

/// An earlier result stays, and is not passed off as this one.
#[test]
fn should_keep_the_earlier_result_if_the_board_of_main_is_not_usable() {
    let r = Repo::new("write");
    r.push(vec![item("T-1", STALE)]);
    assert_eq!(r.tick_at("2026-01-06T03:00:00Z").0, 6);
    let kept = || ["main-observed.json", "marks.json"].map(|n| fs::read(r.own(n)).unwrap());
    let earlier = kept();
    r.push_bytes(b"{");
    assert_eq!(r.tick_at("2026-01-06T03:15:00Z").0, 2);
    assert_eq!(kept(), earlier);
    let run = r.last_run();
    assert_eq!(
        (&run["judged"], &run["commit"]),
        (&json!("none"), &Value::Null)
    );
}

/// Neither is "nothing to see here": the numbers in the last-run record tell.
#[test]
fn should_report_cards_of_main_that_cannot_be_judged() {
    let r = Repo::new("write");
    r.push(vec![
        json!({ "id": "T-NO-STATUS" }),
        json!("x"),
        item("T-1", "soon"),
    ]);
    let (code, text) = r.tick_at("2026-01-06T12:00:00Z");
    assert_eq!(code, 6, "{text}");
    assert_eq!(r.last_run()["skippedCards"], 3, "{text}");
    for words in ["T-NO-STATUS", "item 2", "T-1"] {
        assert!(text.contains(words), "{words}: {text}");
    }

    // The same id twice: it cannot be told which one is meant.
    r.push(vec![
        item("T-1", STALE),
        item("T-1", STALE),
        item("T-2", STALE),
    ]);
    let (code, text) = r.tick_at("2026-01-06T12:15:00Z");
    assert_eq!(code, 2, "{text}");
    assert_ne!(r.last_run()["notWrittenCards"], 0);
    let cards: Vec<String> = r.seen().into_iter().map(|[id, ..]| id).collect();
    assert_eq!(cards, ["T-2"]);
    let starts: Vec<String> = r.red_starts().into_iter().map(|(id, _)| id).collect();
    assert_eq!(starts, ["T-2"]);
}

#[test]
fn should_fail_if_the_result_cannot_be_kept() {
    // A damaged one is never started over: since when is in it.
    let r = Repo::new("write");
    r.push(vec![item("T-1", STALE)]);
    fs::write(r.own("main-observed.json"), "{").unwrap();
    let (code, text) = r.tick_at("2026-01-06T12:00:00Z");
    assert_eq!(code, 2, "{text}");
    assert!(text.contains("main-observed.json is damaged"), "{text}");
    let damaged = fs::read_to_string(r.own("main-observed.json")).unwrap();
    assert_eq!(damaged, "{");
    let run = r.last_run();
    assert_eq!(run["judged"], "none");
    let reason = run["reason"].as_str().unwrap();
    assert!(reason.contains("main-observed.json"), "{reason}");
    assert_eq!(r.red_starts(), []);

    // A folder is in the way of the board, then nothing can replace marks.json.
    let r = Repo::new("write");
    r.push(vec![item("T-1", STALE)]);
    fs::create_dir(r.own("main-board.json")).unwrap();
    let (code, text) = r.tick_at("2026-01-06T12:00:00Z");
    assert_eq!(code, 2, "{text}");
    assert!(text.contains("main-board.json"), "{text}");
    fs::remove_dir(r.own("main-board.json")).unwrap();
    let read_only = |yes: bool| {
        let mut access = fs::metadata(r.files().marks).unwrap().permissions();
        access.set_readonly(yes);
        fs::set_permissions(r.files().marks, access).unwrap();
    };
    read_only(true);
    let (code, text) = r.tick_at("2026-01-06T12:00:00Z");
    read_only(false);
    assert_eq!(code, 2, "{text}");
    let run = r.last_run();
    assert!(run["reason"].as_str().unwrap().contains("marks.json"));
    assert_eq!(run["judged"], "none");
}

// ---- 07-12 ----

const AT_3: &str = "2026-01-06T03:00:00Z";
const AT_8_15: &str = "2026-01-06T08:15:00Z";

#[test]
fn s_alert_07_12_red_start_carries_over() {
    let r = Repo::new("write");
    r.push(vec![item("T-1", STALE)]);
    assert_eq!(r.tick_at(AT_3).0, 6);
    assert_eq!(r.tick_at("2026-01-06T03:15:00Z").0, 6);
    assert_eq!(r.red_starts(), [("T-1".into(), AT_3.into())]);
    r.pull();
    let (code, text) = r.tick_at(AT_8_15);
    assert_eq!(code, 0, "{text}");
    let board: Value = serde_json::from_slice(&fs::read(r.files().board).unwrap()).unwrap();
    let card = &board["items"][0];
    assert_eq!(
        (&card["light"], &card["updatedAt"]),
        (&json!("Red"), &json!(AT_8_15))
    );
    let start = r.json("marks.json")["redStarts"][0].take();
    assert_eq!(
        (&start["cardId"], &start["since"]),
        (&json!("T-1"), &json!(AT_3))
    );

    // Observing remembers nothing.
    let r = Repo::new("observe");
    r.push(vec![item("T-1", STALE)]);
    let marks = fs::read(r.files().marks).unwrap();
    assert_eq!(r.tick_at(AT_3).0, 6);
    assert_eq!(r.seen().len(), 1);
    assert_eq!(fs::read(r.files().marks).unwrap(), marks);
}

#[test]
fn s_alert_07_12_a_new_stall_has_a_new_start() {
    let r = Repo::new("write");
    r.push(vec![item("T-1", STALE)]);
    assert_eq!(r.tick_at(AT_3).0, 6);
    assert_eq!(r.red_starts(), [("T-1".into(), AT_3.into())]);
    r.push(vec![item("T-1", "2026-01-06T03:30:00Z")]);
    // Seen on main already: that stall is over.
    assert_eq!(r.tick_at("2026-01-06T03:45:00Z").0, 6);
    assert_eq!(r.red_starts(), []);
    r.pull();
    assert_eq!(r.tick_at(AT_8_15).0, 0);
    let start = r.json("marks.json")["redStarts"][0].take();
    assert_eq!(start["since"], AT_8_15);
}

/// The rules of `marks.json` are the same as for the board in the folder.
#[test]
fn s_alert_07_12_leaving_red_ends_it_and_no_answer_does_not() {
    let r = Repo::new("write");
    let mut red_on_main = item("T-RED", STALE);
    red_on_main["light"] = json!("Red");
    r.push(vec![with_pr("T-1", 7), red_on_main]);
    let at = |now, pr| r.tick(&World { now, pr }).0;
    assert_eq!(at(AT_3, FakeScenario::None), 6);
    let red_on_main = ("T-RED".to_string(), AT_3.to_string());
    let both = |mut starts: Vec<(String, String)>| {
        starts.sort();
        starts
    };
    let first = both(r.red_starts());
    assert_eq!(first, [("T-1".into(), AT_3.into()), red_on_main.clone()]);
    assert_eq!(at("2026-01-06T03:15:00Z", FakeScenario::Unavailable), 6);
    assert_eq!(r.last_run()["degraded"], true);
    assert_eq!(both(r.red_starts()), first);
    assert_eq!(at("2026-01-06T03:30:00Z", FakeScenario::Running), 6);
    assert_eq!(r.red_starts(), [red_on_main]);
    let again = "2026-01-06T03:45:00Z";
    assert_eq!(at(again, FakeScenario::None), 6);
    assert_eq!(both(r.red_starts())[0], ("T-1".into(), again.into()));
}

#[test]
fn should_explain_what_is_judged_while_the_board_is_out_of_date() {
    let done = Command::new(EXE).arg("--help").output().unwrap();
    let help = String::from_utf8(done.stdout).unwrap();
    for words in ["main-board.json", "main-observed.json", "read only"] {
        assert!(help.contains(words), "{words}: {help}");
    }
}
