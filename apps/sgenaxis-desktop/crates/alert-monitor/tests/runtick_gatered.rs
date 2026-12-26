//! T10 (PD-ALERT-FIXCARD-01): when the CI of `main` turns red after a merge, a FIX card is
//! opened on the board of the folder, once. Every repository is made here, with a bare one
//! on the same disk as `origin`; GitHub is a list of made-up answers.
#![cfg(windows)]
mod common;
use common::{git, isolate, try_git};
use eluslot_alert_monitor::adapters::boardjson::BoardJsonFile;
use eluslot_alert_monitor::adapters::github::{GhCliGitHub, GhRunner};
use eluslot_alert_monitor::adapters::runner::{run, Files, Outside};
use eluslot_alert_monitor::app::fix_card::{fix_cards, FixCardOutcome, FixCards};
use eluslot_alert_monitor::app::run_tick::parse_rfc3339;
use eluslot_alert_monitor::core::snapshot::{CardStatus, Thresholds};
use eluslot_alert_monitor::ports::*;
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

const BASELINE: &str = "2026-01-06T00:00:00Z";
const AT_3: &str = "2026-01-06T03:00:00Z";
const AT_4: &str = "2026-01-06T04:00:00Z";
const AT_5: &str = "2026-01-06T05:00:00Z";
const TOKEN: &str = "ghp_FAKEtoken0123456789";
const RECOVERED: &str = "CI 已恢復";

/// The commit of pull request `n`.
fn sha(n: u64) -> String {
    format!("{n:x}abcdef").repeat(8)[..40].to_string()
}
fn id(n: u64) -> String {
    format!("FIX-PR{n}-{}", &sha(n)[..8])
}
fn hour(n: u64) -> String {
    format!("2026-01-06T{:02}:{:02}:00Z", n / 60, n % 60)
}

fn item(id: &str) -> Value {
    json!({
        "id": id, "level": "Task", "title": "看板", "status": "Todo", "light": "Green",
        "createdAt": "2026-01-01T00:00:00Z", "updatedAt": "2026-01-01T00:00:00Z"
    })
}
fn board_value(items: Vec<Value>) -> Value {
    json!({ "version": 1, "project": "p", "updatedAt": AT_3, "items": items })
}
fn pretty(board: &Value) -> String {
    serde_json::to_string_pretty(board).unwrap() + "\n"
}

/// What GitHub says. Pull request `n` was merged `n` minutes after midnight.
#[derive(Default)]
struct GitHub {
    pulls: RefCell<Vec<Value>>,
    runs: RefCell<Vec<Value>>,
    /// More runs than it gives.
    more: Cell<bool>,
    /// Which questions fail, by a part of the address.
    down: RefCell<Option<&'static str>>,
    asked: RefCell<Vec<(String, Duration)>>,
}
impl GitHub {
    fn pull(&self, n: u64) {
        self.pulls.borrow_mut().push(json!({
            "number": n, "state": "closed", "title": "@all evil.com", "merged_at": hour(n),
            "merge_commit_sha": sha(n), "user": { "login": "octo-cat" },
            "head": { "ref": format!("feature/{n}") }, "base": { "ref": "main" }
        }));
    }
    /// The run of `workflow` for the commit of pull request `n`; once more replaces it.
    fn run(&self, n: u64, workflow: u64, result: &str) {
        let is_done = !["in_progress", "queued", "waiting"].contains(&result);
        let (status, conclusion) = match is_done {
            true => ("completed", json!(result)),
            false => (result, Value::Null),
        };
        let run = json!({
            "id": n * 100 + workflow, "workflow_id": workflow, "name": "@all evil.com",
            "event": "push", "head_branch": "main", "head_sha": sha(n), "status": status,
            "conclusion": conclusion, "created_at": hour(n)
        });
        let mut runs = self.runs.borrow_mut();
        runs.retain(|r| r["id"] != run["id"]);
        runs.insert(0, run);
    }
    /// Pull requests in the order of their numbers, with the result of one workflow.
    fn merged(&self, results: &[(u64, &str)]) {
        for (n, result) in results {
            self.pull(*n);
            self.run(*n, 1, result);
        }
    }
}

#[derive(Clone, Default)]
struct Gh(Rc<GitHub>);
impl GhRunner for Gh {
    fn run(&self, args: &[&str], token: &str) -> Result<String, String> {
        self.run_within(args, token, Duration::MAX)
    }
    fn run_within(&self, args: &[&str], token: &str, limit: Duration) -> Result<String, String> {
        assert_eq!(&args[..3], ["api", "--method", "GET"], "only reading");
        let path = args[3].to_string();
        self.0.asked.borrow_mut().push((path.clone(), limit));
        if self.0.down.borrow().is_some_and(|part| path.contains(part)) {
            return Err(format!("HTTP 401: bad credentials for {token}"));
        }
        let (pulls, runs) = (self.0.pulls.borrow(), self.0.runs.borrow());
        if path.starts_with("repos/owner/name/pulls?state=closed&base=main&") {
            Ok(json!(*pulls).to_string())
        } else {
            let start = "repos/owner/name/actions/runs?branch=main&event=push&";
            assert!(path.starts_with(start), "{path}");
            let total = runs.len() + usize::from(self.0.more.get());
            Ok(json!({ "total_count": total, "workflow_runs": *runs }).to_string())
        }
    }
}

/// `work` is the Owner's folder, `other` somebody else's clone, `origin.git` GitHub's.
struct Repo {
    dir: PathBuf,
    gh: Gh,
}
impl Repo {
    fn new() -> Self {
        Self::with(&pretty(&board_value(vec![item("OLD")])))
    }
    fn with(board: &str) -> Self {
        isolate();
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::SeqCst);
        let dir = format!("alert fix 看板 {}-{n}", std::process::id());
        let r = Self {
            dir: std::env::temp_dir().join(dir),
            gh: Gh::default(),
        };
        fs::create_dir_all(r.dir.join("origin.git")).unwrap();
        git(&r.dir.join("origin.git"), &["init", "-q", "--bare"]);
        for name in ["other", "work"] {
            let crlf = "core.autocrlf=false";
            git(&r.dir, &["clone", "-q", "-c", crlf, "origin.git", name]);
            if name == "other" {
                r.put(".gitignore", "tools/board/runtime/\n");
                r.push(board);
            }
        }
        let files = r.files();
        fs::create_dir_all(files.config.parent().unwrap()).unwrap();
        r.set("write", json!({ "enabled": true }));
        let baseline = json!({ "enabledAt": BASELINE }).to_string();
        fs::write(files.baseline, baseline).unwrap();
        common::empty_marks(&files.marks);
        r
    }
    /// `fix` is `alert_monitor.fix_cards`; null leaves it out.
    fn set(&self, mode: &str, fix: Value) {
        let mut monitor = json!({ "enabled": true, "mode": mode });
        if !fix.is_null() {
            monitor["fix_cards"] = fix;
        }
        let config = json!({
            "repo": "owner/name",
            "github_tick_budget_seconds": 120,
            "alert_monitor": monitor,
            "thresholds": {
                "in_progress": { "warn_minutes": 120, "severe_minutes": 240 },
                "review_qa": { "warn_minutes": 240, "severe_minutes": 720 }
            }
        });
        fs::write(self.files().config, config.to_string()).unwrap();
    }
    fn files(&self) -> Files {
        Files::under(&self.work())
    }
    fn work(&self) -> PathBuf {
        self.dir.join("work")
    }
    fn put(&self, file: &str, text: &str) {
        let path = self.dir.join("other").join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    /// Somebody else brings this board to `main` on GitHub.
    fn push(&self, board: &str) {
        self.put("docs/board.json", board);
        let other = self.dir.join("other");
        git(&other, &["add", "-A"]);
        git(&other, &["commit", "-q", "-m", "board"]);
        git(&other, &["push", "-q", "origin", "HEAD:refs/heads/main"]);
    }
    fn pull(&self) {
        let (ok, text) = try_git(&self.work(), &["pull", "-q", "--ff-only"]);
        assert!(ok, "{text}");
    }
    fn board(&self) -> String {
        fs::read_to_string(self.files().board).unwrap()
    }
    fn json(&self) -> Value {
        serde_json::from_str(self.board().trim_start_matches('\u{feff}')).unwrap()
    }
    fn marks(&self) -> Value {
        serde_json::from_slice(&fs::read(self.files().marks).unwrap()).unwrap()
    }
    fn last_run(&self) -> Value {
        serde_json::from_slice(&fs::read(self.files().last_run).unwrap()).unwrap()
    }
    fn edit(&self, change: impl FnOnce(&mut Value)) {
        let mut board = self.json();
        change(&mut board);
        fs::write(self.files().board, pretty(&board)).unwrap();
    }
    /// Ids of the FIX cards on the board.
    fn fixes(&self) -> Vec<String> {
        let board = self.json();
        let ids = board["items"].as_array().unwrap().iter();
        ids.map(|c| c["id"].as_str().unwrap().to_string())
            .filter(|id| id.starts_with("FIX-"))
            .collect()
    }
    fn card(&self, id: &str) -> Value {
        let board = self.json();
        let mut cards = board["items"].as_array().unwrap().iter();
        cards.find(|c| c["id"] == id).expect("the card").clone()
    }
    fn notes(&self, id: &str) -> Vec<String> {
        let card = self.card(id);
        let notes = card["notes"].as_array().unwrap().iter();
        notes
            .map(|n| n["text"].as_str().unwrap().to_string())
            .collect()
    }
    fn recoveries(&self, id: &str) -> usize {
        let notes = self.notes(id);
        notes.iter().filter(|n| n.starts_with(RECOVERED)).count()
    }
    fn run(&self, args: &[&str], fake: &Fake) -> (u8, String) {
        let mut args: Vec<OsString> = args.iter().map(OsString::from).collect();
        args.extend(["--root".into(), self.work().into()]);
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run(&args, fake, &mut out, &mut err);
        let text = String::from_utf8([out, err].concat()).unwrap();
        assert!(!text.contains(TOKEN), "{text}");
        (code, text)
    }
    fn fake(&self, now: &'static str) -> Fake {
        Fake {
            now,
            gh: self.gh.clone(),
            before_write: Rc::new(|| {}),
        }
    }
    fn tick(&self, now: &'static str, code: u8) -> String {
        let (got, text) = self.run(&["tick"], &self.fake(now));
        assert_eq!(got, code, "{text}");
        text
    }
    fn restore(&self, code: u8) -> String {
        let (got, text) = self.run(&["board", "restore"], &self.fake(AT_5));
        assert_eq!(got, code, "{text}");
        text
    }
}
impl Drop for Repo {
    fn drop(&mut self) {
        // Git marks its object files read-only; Windows refuses to delete those.
        let _ = Command::new("cmd")
            .args(["/c", "rmdir", "/s", "/q"])
            .arg(&self.dir)
            .output();
    }
}

struct Clock(&'static str);
impl ClockPort for Clock {
    fn now_rfc3339(&self) -> String {
        self.0.into()
    }
}

struct Fake {
    now: &'static str,
    gh: Gh,
    /// Right before the board writes something new.
    before_write: Rc<dyn Fn()>,
}

#[derive(Clone)]
struct Board {
    inner: BoardJsonFile,
    before_write: Rc<dyn Fn()>,
    is_new: Rc<Cell<bool>>,
}
impl BoardReadPort for Board {
    fn cards(&self) -> Result<Vec<CardView>, PortError> {
        self.inner.cards()
    }
}
impl BoardWritePort for Board {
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
        self.is_new.set(true);
        self.inner.create_fix_card(fix)
    }
    fn commit(&mut self) -> CommitReport {
        if self.is_new.take() {
            (self.before_write)();
        }
        self.inner.commit()
    }
}
impl Outside for Fake {
    type Board = Board;
    type GitHub = GhCliGitHub<Gh>;
    fn clock(&self) -> Rc<dyn ClockPort> {
        Rc::new(Clock(self.now))
    }
    fn token(&self) -> Option<String> {
        Some(TOKEN.into())
    }
    fn board(&self, path: &Path, clock: Rc<dyn ClockPort>) -> Board {
        Board {
            inner: BoardJsonFile::new(path, clock),
            before_write: self.before_write.clone(),
            is_new: Rc::default(),
        }
    }
    fn github(&self, repo: &str, token: Option<String>) -> Self::GitHub {
        GhCliGitHub::new(self.gh.clone(), token).with_repo(repo)
    }
    fn main_ci(&self, repo: &str, token: Option<String>) -> Box<dyn MainCiPort> {
        Box::new(self.github(repo, token))
    }
    fn notifier(&self) -> Result<Box<dyn NotifierPort>, PortError> {
        panic!("somebody would be notified")
    }
}

// ---- 03-1, 03-6 ----

#[test]
fn s_alert_03_1_red_main_after_merge_opens_fix_card() {
    let r = Repo::new();
    r.gh.0.merged(&[(7, "success"), (8, "failure")]);
    let text = r.tick(AT_3, 0);
    assert!(text.contains(&id(8)), "{text}");
    let card = r.card(&id(8));
    let of = |key: &str| card[key].as_str().unwrap().to_string();
    assert_eq!((of("level"), of("status")), ("Task".into(), "Todo".into()));
    assert_eq!(of("owner"), "octo-cat");
    assert!(of("lightReason").contains("gate-red"), "{card}");
    assert_eq!(
        (of("createdAt"), of("updatedAt")),
        (AT_3.into(), AT_3.into())
    );
    let notes = r.notes(&id(8)).join("\n");
    assert!(
        notes.contains("https://github.com/owner/name/pull/8"),
        "{notes}"
    );
    let ci = "https://github.com/owner/name/actions/runs/801";
    assert!(notes.contains(ci), "{notes}");
    assert_eq!(card["history"][0]["to"], "Todo");
    assert_eq!(
        (&card["history"][0]["by"], &card["notes"][0]["by"]),
        (&json!("monitor"), &json!("monitor"))
    );
    // Two questions, within the time of the check.
    let asked = r.gh.0.asked.borrow();
    assert_eq!(asked.len(), 2);
    assert!(asked.iter().all(|(_, t)| *t <= Duration::from_secs(30)));
}

#[test]
fn s_alert_03_6_fix_card_red_never_blue() {
    let r = Repo::new();
    r.gh.0.merged(&[(8, "failure")]);
    r.tick(AT_3, 0);
    r.gh.0.merged(&[(9, "success")]);
    r.tick(AT_4, 0);
    let card = r.card(&id(8));
    assert_eq!(
        (&card["light"], &card["status"]),
        (&json!("Red"), &json!("Todo"))
    );
    for key in ["approvedBy", "parentId", "completedAt"] {
        assert_eq!(card.get(key), None, "{key}");
    }
    assert!(!r.board().contains("Blue") && !r.board().contains("Done"));
}

/// Nothing that others can choose is on the card, but a name GitHub could have given.
#[test]
fn should_not_repeat_what_others_wrote() {
    let r = Repo::new();
    r.gh.0.merged(&[(8, "failure")]);
    r.tick(AT_3, 0);
    for text in ["@all", "evil.com", "feature/8"] {
        assert!(!r.board().contains(text), "{text}");
        assert!(!r.marks().to_string().contains(text), "{text}");
    }
    let names = [
        json!({ "login": "a\u{202e}b" }),
        json!({ "login": "evil.com" }),
        json!({ "login": "-x" }),
        json!({ "login": "" }),
        json!({ "login": "x".repeat(60) }),
        Value::Null,
    ];
    for user in names {
        let r = Repo::new();
        r.gh.0.merged(&[(8, "failure")]);
        r.gh.0.pulls.borrow_mut()[0]["user"] = user.clone();
        r.tick(AT_3, 0);
        assert_eq!(r.card(&id(8)).get("owner"), None, "{user}");
        let notes = r.notes(&id(8)).join("\n");
        assert!(notes.contains("owner unresolved"), "{notes}");
    }
    let r = Repo::new();
    r.gh.0.merged(&[(8, "failure")]);
    r.gh.0.pulls.borrow_mut()[0]["user"] = json!({ "login": "dependabot[bot]" });
    r.tick(AT_3, 0);
    assert_eq!(r.card(&id(8))["owner"], "dependabot[bot]");
}

// ---- which pull request ----

/// Results from the oldest merge on, and whose card is opened.
#[test]
fn should_blame_only_what_turned_main_red() {
    type Case<'a> = (&'a [(u64, &'a str)], Option<u64>);
    let cases: [Case; 16] = [
        (&[(7, "success"), (8, "success")], None),
        (&[(7, "failure"), (8, "failure")], Some(7)),
        (&[(7, "success"), (8, "failure"), (9, "failure")], Some(8)),
        (
            &[(7, "success"), (8, "failure"), (9, "in_progress")],
            Some(8),
        ),
        // Over already.
        (&[(7, "failure"), (8, "success")], None),
        (&[(8, "timed_out")], Some(8)),
        (&[(8, "startup_failure")], Some(8)),
        // None of these says that the commit is bad.
        (&[(8, "cancelled")], None),
        (&[(8, "skipped")], None),
        (&[(8, "neutral")], None),
        (&[(8, "action_required")], None),
        (&[(8, "something new")], None),
        (&[(8, "in_progress")], None),
        // Nor that it is good.
        (&[(7, "failure"), (8, "cancelled"), (9, "failure")], Some(7)),
        (&[(7, "failure"), (8, "skipped"), (9, "failure")], Some(7)),
        // It could be the one before.
        (&[(6, "success"), (7, "queued"), (8, "failure")], None),
    ];
    for (results, expected) in cases {
        let r = Repo::new();
        r.gh.0.merged(results);
        r.tick(AT_3, 0);
        let expected: Vec<String> = expected.into_iter().map(id).collect();
        assert_eq!(r.fixes(), expected, "{results:?}");
    }
}

/// One failed workflow is enough, even if others are still running; all have to pass.
#[test]
fn should_look_at_every_workflow() {
    let r = Repo::new();
    r.gh.0.merged(&[(7, "success"), (8, "success")]);
    r.gh.0.run(8, 2, "failure");
    r.gh.0.run(8, 3, "in_progress");
    r.tick(AT_3, 0);
    assert_eq!(r.fixes(), [id(8)]);
    assert!(r.notes(&id(8))[0].contains("/actions/runs/802"));
    // Green, but not completely.
    r.gh.0.run(9, 1, "success");
    r.gh.0.run(9, 2, "cancelled");
    r.tick(AT_4, 0);
    assert_eq!(r.recoveries(&id(8)), 0);
    r.gh.0.run(9, 2, "skipped");
    r.tick(AT_4, 0);
    assert_eq!(r.recoveries(&id(8)), 1);
}

#[test]
fn should_wait_until_the_earlier_commit_is_decided() {
    for (result, expected) in [("failure", 7), ("success", 8), ("cancelled", 8)] {
        let r = Repo::new();
        r.gh.0
            .merged(&[(6, "success"), (7, "in_progress"), (8, "failure")]);
        let text = r.tick(AT_3, 0);
        assert!(text.contains("still running"), "{text}");
        r.gh.0.run(7, 1, result);
        r.tick(AT_4, 0);
        assert_eq!(r.fixes(), [id(expected)], "{result}");
    }
}

#[test]
fn should_not_blame_what_was_merged_before_the_monitor_was_on() {
    let r = Repo::new();
    r.gh.0.merged(&[(8, "failure"), (9, "failure")]);
    r.gh.0.pulls.borrow_mut()[0]["merged_at"] = json!("2026-01-05T23:59:59Z");
    let before = r.board();
    r.tick(AT_3, 0);
    assert_eq!(r.board(), before);
    r.gh.0.pulls.borrow_mut()[0]["merged_at"] = json!(BASELINE);
    r.tick(AT_3, 0);
    assert_eq!(r.fixes(), [id(8)]);
}

/// The specification does not say who would have to fix it.
#[test]
fn should_only_report_a_commit_without_a_pull_request() {
    let r = Repo::new();
    r.gh.0.pull(7);
    r.gh.0.run(7, 1, "success");
    r.gh.0.run(8, 1, "failure");
    let before = r.board();
    let text = r.tick(AT_3, 0);
    assert_eq!(r.board(), before);
    assert!(text.contains(&sha(8)[..8]), "{text}");
    assert!(text.contains("no FIX card"), "{text}");
}

/// If the oldest runs are not there, the first one may not be the first red one.
#[test]
fn should_not_guess_beyond_what_github_lists() {
    let r = Repo::new();
    r.gh.0.merged(&[(8, "failure")]);
    r.gh.0.more.set(true);
    let before = r.board();
    r.tick(AT_3, 0);
    assert_eq!(r.board(), before);
}

/// 03-3: an open pull request, or one that was closed, is not on main.
#[test]
fn s_alert_03_3_open_pr_failing_opens_nothing() {
    let r = Repo::new();
    r.gh.0.merged(&[(8, "failure")]);
    r.gh.0.pulls.borrow_mut()[0]["merged_at"] = Value::Null;
    let before = r.board();
    r.tick(AT_3, 0);
    assert_eq!(r.board(), before);
}

// ---- 03-2 ----

#[test]
fn s_alert_03_2_same_gate_red_no_duplicate_card() {
    let r = Repo::new();
    r.gh.0.merged(&[(7, "success"), (8, "failure")]);
    r.tick(AT_3, 0);
    let (board, marks) = (r.board(), r.marks());
    r.tick(AT_4, 0);
    assert_eq!(
        (r.board(), r.marks()["fixCards"].clone()),
        (board, marks["fixCards"].clone())
    );
    // Still the same when the next merges are red as well.
    r.gh.0.merged(&[(9, "failure")]);
    r.tick(AT_4, 0);
    assert_eq!(r.fixes(), [id(8)]);
    // Another workflow turns out red for an earlier commit that had passed.
    r.gh.0.run(7, 2, "failure");
    r.tick(AT_5, 0);
    assert_eq!(r.fixes(), [id(8)]);
}

/// Somebody brought it to `main` with the same id, for example from another computer.
#[test]
fn should_not_open_one_that_is_on_the_board() {
    let mut fix = item(&id(8));
    fix["title"] = json!("mine");
    let r = Repo::with(&pretty(&board_value(vec![fix])));
    r.gh.0.merged(&[(8, "failure"), (9, "failure")]);
    let before = r.board();
    r.tick(AT_3, 0);
    assert_eq!(r.board(), before);
}

#[test]
fn should_not_open_one_again_that_a_person_deleted() {
    let r = Repo::new();
    let main = r.board();
    r.gh.0.merged(&[(8, "failure")]);
    r.tick(AT_3, 0);
    assert_eq!(r.fixes(), [id(8)]);
    fs::write(r.files().board, &main).unwrap();
    r.tick(AT_4, 0);
    assert_eq!(r.board(), main);
}

/// Red, green, red again.
#[test]
fn should_open_another_card_for_another_event() {
    let r = Repo::new();
    r.gh.0.merged(&[(7, "failure")]);
    r.tick(AT_3, 0);
    r.gh.0.merged(&[(8, "success"), (9, "failure")]);
    r.tick(AT_4, 0);
    assert_eq!(r.fixes(), [id(7), id(9)]);
}

// ---- 03-4 ----

#[test]
fn s_alert_03_4_ci_recovered_monitor_does_not_resolve() {
    let r = Repo::new();
    r.gh.0.merged(&[(8, "failure")]);
    r.tick(AT_3, 0);
    let mut before = r.card(&id(8));
    // Not concluded is not recovered.
    r.gh.0.merged(&[(9, "in_progress")]);
    r.tick(AT_4, 0);
    assert_eq!(r.card(&id(8)), before);
    r.gh.0.run(9, 1, "success");
    r.tick(AT_4, 0);
    assert_eq!(r.recoveries(&id(8)), 1);
    let mut after = r.card(&id(8));
    before["notes"] = Value::Null;
    after["notes"] = Value::Null;
    assert_eq!(after, before, "only a note");
    let board = r.board();
    r.tick(AT_5, 0);
    assert_eq!(r.board(), board, "only one");
}

/// Run again, the same commit can pass.
#[test]
fn should_note_that_the_same_commit_passed_later() {
    let r = Repo::new();
    r.gh.0.merged(&[(7, "success"), (8, "failure")]);
    r.tick(AT_3, 0);
    // The last result is now one from before.
    r.gh.0.run(8, 1, "in_progress");
    r.tick(AT_4, 0);
    assert_eq!(r.recoveries(&id(8)), 0);
    r.gh.0.run(8, 1, "success");
    r.tick(AT_4, 0);
    assert_eq!(r.recoveries(&id(8)), 1);
}

#[test]
fn should_leave_a_closed_or_deleted_card_alone() {
    for is_closed in [true, false] {
        let r = Repo::new();
        r.gh.0.merged(&[(8, "failure")]);
        r.tick(AT_3, 0);
        r.edit(|b| {
            let items = b["items"].as_array_mut().unwrap();
            if is_closed {
                items[1]["status"] = json!("Done");
                items[1]["light"] = json!("Blue");
            } else {
                items.pop();
            }
        });
        let before = r.board();
        r.gh.0.merged(&[(9, "success")]);
        r.tick(AT_4, 0);
        assert_eq!(r.board(), before);
    }
}

// ---- GitHub ----

#[test]
fn should_not_judge_what_github_does_not_say() {
    for part in ["/pulls?", "/actions/runs?"] {
        let r = Repo::new();
        r.gh.0.merged(&[(8, "failure")]);
        *r.gh.0.down.borrow_mut() = Some(part);
        let before = r.board();
        r.tick(AT_3, 3);
        assert_eq!(r.board(), before);
        assert_eq!(r.last_run()["manual"]["degraded"], true);
        let state: Value = serde_json::from_slice(&fs::read(r.files().state).unwrap()).unwrap();
        assert_eq!(state["lastSuccessTick"], Value::Null);
        assert_eq!(state["degraded"]["at"], AT_3);
        // The next check makes up for it.
        *r.gh.0.down.borrow_mut() = None;
        r.tick(AT_4, 0);
        assert_eq!(r.fixes(), [id(8)]);
    }
}

#[test]
fn should_not_judge_an_answer_it_does_not_understand() {
    type Change = fn(&GitHub);
    let changes: [Change; 9] = [
        |g| g.runs.borrow_mut()[0]["head_sha"] = json!("abc"),
        |g| g.runs.borrow_mut()[0]["status"] = Value::Null,
        |g| g.runs.borrow_mut()[0]["created_at"] = json!("today"),
        |g| g.runs.borrow_mut()[0]["event"] = json!("pull_request"),
        |g| g.runs.borrow_mut()[0]["head_branch"] = json!("other"),
        |g| g.runs.borrow_mut()[0]["id"] = json!("801"),
        |g| g.pulls.borrow_mut()[0]["merge_commit_sha"] = json!("main; rm"),
        |g| g.pulls.borrow_mut()[0]["base"]["ref"] = json!("other"),
        |g| g.pulls.borrow_mut()[0]["merged_at"] = json!("today"),
    ];
    for (n, change) in changes.into_iter().enumerate() {
        let r = Repo::new();
        r.gh.0.merged(&[(8, "failure")]);
        change(&r.gh.0);
        let before = r.board();
        r.tick(AT_3, 3);
        assert_eq!(r.board(), before, "{n}");
    }
}

/// The same workflow ran twice for one commit: the later one counts, in any order.
#[test]
fn should_count_the_latest_run_of_a_workflow() {
    for is_reversed in [false, true] {
        let r = Repo::new();
        r.gh.0.merged(&[(8, "failure")]);
        let mut later = r.gh.0.runs.borrow()[0].clone();
        later["id"] = json!(900);
        later["conclusion"] = json!("success");
        r.gh.0.runs.borrow_mut().push(later);
        if is_reversed {
            r.gh.0.runs.borrow_mut().reverse();
        }
        r.tick(AT_3, 0);
        assert_eq!(r.fixes(), [""; 0]);
    }
}

/// `fix_cards` alone, with ports that count what they are asked.
#[derive(Default)]
struct Ports {
    conflicts: usize,
    asked: Cell<usize>,
    created: usize,
    commits: usize,
}
struct Writes<'a>(&'a mut Ports);
struct Asked<'a>(&'a Cell<usize>);
impl MainCiPort for Asked<'_> {
    fn merged_pulls(&self, limit: Duration) -> Result<Vec<MergedPull>, PortError> {
        assert_eq!(limit, Duration::from_secs(5));
        self.0.set(self.0.get() + 1);
        Ok(vec![MergedPull {
            number: 8,
            author: None,
            branch: "x".into(),
            commit: sha(8),
            merged_at: AT_3.into(),
        }])
    }
    fn main_runs(&self, _: Duration) -> Result<MainRuns, PortError> {
        self.0.set(self.0.get() + 1);
        let runs = vec![MainRun {
            id: 1,
            commit: sha(8),
            created_at: AT_3.into(),
            result: RunResult::Failed,
        }];
        Ok(MainRuns {
            runs,
            is_complete: true,
        })
    }
}
struct Empty;
impl BoardReadPort for Empty {
    fn cards(&self) -> Result<Vec<CardView>, PortError> {
        Ok(Vec::new())
    }
}
impl FixCardPort for Empty {
    fn fix_cards(&self) -> Vec<KnownFixCard> {
        Vec::new()
    }
}
impl ThresholdConfigPort for Empty {
    fn thresholds(&self, _: CardStatus) -> Thresholds {
        unreachable!()
    }
    fn github_budget_seconds(&self) -> u64 {
        60
    }
}
impl BoardWritePort for Writes<'_> {
    fn set_light(&mut self, _: &str, _: WritableLight, _: &str) -> Result<(), PortError> {
        unreachable!()
    }
    fn append_note(&mut self, _: &str, _: &str) -> Result<(), PortError> {
        unreachable!()
    }
    fn append_history(&mut self, _: &str, _: &str) -> Result<(), PortError> {
        unreachable!()
    }
    fn create_fix_card(&mut self, fix: &FixCardSpec) -> Result<String, PortError> {
        self.0.created += 1;
        Ok(fix.id())
    }
    fn commit(&mut self) -> CommitReport {
        self.0.commits += 1;
        CommitReport {
            conflict: self.0.commits <= self.0.conflicts,
            ..CommitReport::default()
        }
    }
}

/// The check began `seconds` ago, of the 60 it has for GitHub.
fn alone(ports: &mut Ports, seconds: i64, is_github_down: bool) -> FixCardOutcome {
    let asked = Cell::new(0);
    let out = fix_cards(FixCards {
        read: &Empty,
        write: &mut Writes(ports),
        known: &Empty,
        ci: &Asked(&asked),
        clock: &Clock(AT_4),
        thresholds: &Empty,
        repo: "owner/name",
        since: parse_rfc3339(BASELINE),
        began: parse_rfc3339(AT_4).map(|t| t - seconds),
        is_github_down,
    });
    ports.asked = asked;
    out
}

#[test]
fn should_ask_only_within_the_time_of_the_check() {
    for (seconds, is_down, asked) in [(55, false, 2), (60, false, 0), (55, true, 0)] {
        let mut ports = Ports::default();
        let out = alone(&mut ports, seconds, is_down);
        assert_eq!((ports.asked.get(), ports.created), (asked, asked / 2));
        assert_eq!(out.is_degraded, asked == 0);
        assert_eq!(out.failure, None);
    }
}

#[test]
fn should_give_up_when_the_board_changes_again() {
    for (conflicts, commits) in [(0, 1), (1, 2), (2, 2)] {
        let mut ports = Ports {
            conflicts,
            ..Ports::default()
        };
        let out = alone(&mut ports, 55, false);
        assert_eq!((ports.commits, ports.asked.get()), (commits, 2));
        assert_eq!(out.failure.is_some(), conflicts == 2);
        assert_eq!(out.messages.len(), usize::from(conflicts < 2));
    }
}

/// A card with no room for another note is no reason to fail the check.
#[test]
fn should_only_warn_when_the_recovery_cannot_be_noted() {
    let r = Repo::new();
    r.gh.0.merged(&[(8, "failure")]);
    r.tick(AT_3, 0);
    r.edit(|b| {
        let note = b["items"][1]["notes"][0].clone();
        b["items"][1]["notes"] = json!(vec![note; 100]);
    });
    let before = r.board();
    r.gh.0.merged(&[(9, "success")]);
    let text = r.tick(AT_4, 0);
    assert!(text.contains(&format!("no note on {}", id(8))), "{text}");
    assert_eq!(r.board(), before);
}

// ---- alert_monitor.fix_cards ----

#[test]
fn should_ask_and_write_nothing_unless_switched_on() {
    let on = json!({ "enabled": true });
    let off = [Value::Null, json!({}), json!({ "enabled": false })];
    let cases = off.into_iter().map(|fix| ("write", fix));
    for (mode, fix) in cases.chain([("observe", on)]) {
        let r = Repo::new();
        r.gh.0.merged(&[(8, "failure")]);
        r.set(mode, fix.clone());
        let before = (r.board(), r.marks());
        r.tick(AT_3, 0);
        assert_eq!((r.board(), r.marks()), before, "{mode} {fix}");
        assert!(r.gh.0.asked.borrow().is_empty());
    }
}

#[test]
fn should_refuse_an_unusable_switch() {
    let cases = [
        (json!(true), "fix_cards must be an object"),
        (json!({ "enabled": 1 }), "fix_cards.enabled must be"),
        (json!({ "on": true }), "fix_cards.on is not a supported"),
    ];
    for (fix, why) in cases {
        let r = Repo::new();
        r.set("write", fix);
        let text = r.tick(AT_3, 1);
        assert!(text.contains(why), "{text}");
    }
}

#[test]
fn should_be_off_in_the_example() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("alert-monitor.example.json");
    let example: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    let fix = &example["alert_monitor"]["fix_cards"];
    assert_eq!(fix, &json!({ "enabled": false }));
}

/// Out of date, the board of main is judged, read only.
#[test]
fn should_open_nothing_while_the_board_is_out_of_date() {
    let r = Repo::new();
    r.gh.0.merged(&[(8, "failure")]);
    r.push(&pretty(&board_value(vec![item("OLD"), item("NEW")])));
    let before = (r.board(), r.marks());
    r.tick(AT_3, 6);
    assert_eq!((r.board(), r.marks()), before);
    assert!(r.gh.0.asked.borrow().is_empty());
}

// ---- the file ----

/// In the style of the file, and nothing else changes.
#[test]
fn should_change_nothing_else_in_the_file() {
    let value = board_value(vec![item("OLD")]);
    let lines = pretty(&value);
    let empty = pretty(&board_value(vec![]));
    let boards = [
        lines.clone(),
        lines.replace('\n', "\r\n"),
        format!("\u{feff}{lines}"),
        value.to_string(),
        empty.clone(),
        board_value(vec![]).to_string(),
    ];
    for board in boards {
        let r = Repo::with(&board);
        r.gh.0.merged(&[(8, "failure")]);
        r.tick(AT_3, 0);
        let after = r.board();
        assert_eq!(after.contains("\r\n"), board.contains("\r\n"));
        assert_eq!(after.starts_with('\u{feff}'), board.starts_with('\u{feff}'));
        // Like the same value written in one go, but for the order of the fields.
        let mut own: Vec<&str> = after.lines().map(|l| l.trim_end_matches(',')).collect();
        let whole = if board.lines().count() == 1 {
            r.json().to_string()
        } else {
            pretty(&r.json())
        };
        let mut other: Vec<&str> = whole.lines().map(|l| l.trim_end_matches(',')).collect();
        own.sort_unstable();
        other.sort_unstable();
        if own.len() > 1 {
            own[0] = own[0].trim_start_matches('\u{feff}');
            let last = own.len() - 1;
            own[last] = own[last].trim_start_matches('\u{feff}');
            own.sort_unstable();
            assert_eq!(own, other);
        }
        let mut cards = r.json()["items"].as_array().unwrap().clone();
        cards.pop();
        assert_eq!(
            json!(cards),
            serde_json::from_str::<Value>(board.trim_start_matches('\u{feff}')).unwrap()["items"]
        );
        r.restore(0);
        assert_eq!(r.board(), board);
    }
}

/// The last guard, whatever asks for the card.
#[test]
fn should_refuse_a_card_that_cannot_be_on_the_board() {
    let mut first = item(&id(8));
    first["title"] = json!("mine");
    let r = Repo::with(&pretty(&board_value(vec![first])));
    let good = FixCardSpec {
        pr: 9,
        commit: sha(9),
        title: "t".into(),
        owner: String::new(),
        reason: "r".into(),
        notes: vec![],
        opened_at: None,
    };
    let mut board = BoardJsonFile::new(r.files().board, Rc::new(Clock(AT_3)));
    type Change = fn(&mut FixCardSpec);
    let changes: [Change; 6] = [
        |f| f.pr = 0,
        |f| f.commit = "abc".into(),
        |f| f.title = String::new(),
        |f| f.reason = "x".repeat(201),
        |f| f.owner = "x".repeat(201),
        |f| f.opened_at = Some("today".into()),
    ];
    for change in changes {
        let mut bad = good.clone();
        change(&mut bad);
        assert!(board.create_fix_card(&bad).is_err(), "{bad:?}");
    }
    board.cards().unwrap();
    let taken = FixCardSpec {
        pr: 8,
        commit: sha(8),
        ..good.clone()
    };
    for fix in [&taken, &good, &good] {
        board.create_fix_card(fix).unwrap();
    }
    let report = board.commit();
    let rejected: Vec<_> = report.rejected.iter().map(|(id, _)| id.clone()).collect();
    assert_eq!(rejected, [id(8), id(9)]);
    assert_eq!(r.fixes(), [id(8), id(9)]);
}

/// What a person saves meanwhile stays, and the card comes as well.
#[test]
fn should_try_once_more_when_the_board_changes_meanwhile() {
    let r = Rc::new(Repo::new());
    r.gh.0.merged(&[(8, "failure")]);
    let path = r.files().board;
    let is_done = Cell::new(false);
    let fake = Fake {
        before_write: Rc::new(move || {
            if !is_done.replace(true) {
                let value = board_value(vec![item("OLD"), item("MINE")]);
                fs::write(&path, pretty(&value)).unwrap();
            }
        }),
        ..r.fake(AT_3)
    };
    let (code, text) = r.run(&["tick"], &fake);
    assert_eq!(code, 0, "{text}");
    assert_eq!(r.card("MINE")["id"], "MINE");
    assert_eq!(r.fixes(), [id(8)]);
}

#[test]
fn should_stop_when_another_branch_is_checked_out_meanwhile() {
    let r = Repo::new();
    r.gh.0.merged(&[(8, "failure")]);
    let before = r.board();
    let there = r.work();
    // The fake GitHub is asked before the board is written.
    git(&there, &["branch", "topic"]);
    let head = there.join(".git/HEAD");
    let gh = r.gh.clone();
    *gh.0.down.borrow_mut() = None;
    struct Switching(Gh, PathBuf);
    impl GhRunner for Switching {
        fn run(&self, args: &[&str], token: &str) -> Result<String, String> {
            fs::write(&self.1, "ref: refs/heads/topic\n").unwrap();
            self.0.run(args, token)
        }
    }
    struct Moving(Fake, PathBuf);
    impl Outside for Moving {
        type Board = Board;
        type GitHub = GhCliGitHub<Gh>;
        fn clock(&self) -> Rc<dyn ClockPort> {
            self.0.clock()
        }
        fn token(&self) -> Option<String> {
            self.0.token()
        }
        fn board(&self, path: &Path, clock: Rc<dyn ClockPort>) -> Board {
            self.0.board(path, clock)
        }
        fn github(&self, repo: &str, token: Option<String>) -> Self::GitHub {
            self.0.github(repo, token)
        }
        fn main_ci(&self, repo: &str, token: Option<String>) -> Box<dyn MainCiPort> {
            let runner = Switching(self.0.gh.clone(), self.1.clone());
            Box::new(GhCliGitHub::new(runner, token).with_repo(repo))
        }
    }
    let args: Vec<OsString> = vec!["tick".into(), "--root".into(), there.into()];
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run(&args, &Moving(r.fake(AT_3), head), &mut out, &mut err);
    assert_eq!(code, 5, "{}", String::from_utf8_lossy(&err));
    assert_eq!(r.board(), before);
    assert_eq!(r.marks()["fixCards"], json!([]));
}

// ---- marks.json: noted first, then written ----

/// As if the program ended right before or right after the board was written.
#[test]
fn should_know_the_card_after_an_interruption() {
    for is_written in [true, false] {
        let r = Repo::new();
        let main = r.board();
        r.gh.0.merged(&[(8, "failure")]);
        r.tick(AT_3, 0);
        let mut marks = r.marks();
        assert_eq!(marks["fixCards"][0]["state"], "written");
        marks["fixCards"][0]["state"] = json!("pending");
        fs::write(r.files().marks, marks.to_string()).unwrap();
        if !is_written {
            fs::write(r.files().board, &main).unwrap();
        }
        let before = r.board();
        r.tick(AT_4, 0);
        assert_eq!(r.fixes(), [id(8)]);
        assert_eq!(r.board() == before, is_written);
        assert_eq!(r.marks()["fixCards"][0]["state"], "written");
        assert_eq!(r.marks()["fixCards"].as_array().unwrap().len(), 1);
        // `board restore` finishes it as well.
        let mut marks = r.marks();
        marks["fixCards"][0]["state"] = json!("pending");
        fs::write(r.files().marks, marks.to_string()).unwrap();
        r.restore(0);
        assert_eq!(r.board(), main);
    }
}

#[test]
fn should_not_open_what_marks_json_cannot_note() {
    let r = Repo::new();
    r.gh.0.merged(&[(8, "failure")]);
    // Something to write only once the check itself is saved.
    let before = r.board();
    let blocker = format!("marks.json.{}.tmp", std::process::id());
    fs::create_dir(r.files().marks.with_file_name(blocker)).unwrap();
    let text = r.tick(AT_3, 2);
    assert!(text.contains("marks.json"), "{text}");
    assert_eq!(r.board(), before);
}

#[test]
fn should_forget_the_card_when_the_board_cannot_be_written() {
    let r = Repo::new();
    r.gh.0.merged(&[(8, "failure")]);
    let before = r.board();
    let blocker = format!("board.json.monitor-{}.tmp", std::process::id());
    let blocker = r.files().board.with_file_name(blocker);
    fs::create_dir(&blocker).unwrap();
    r.tick(AT_3, 2);
    assert_eq!(
        (r.board(), r.marks()["fixCards"].clone()),
        (before, json!([]))
    );
    fs::remove_dir(blocker).unwrap();
    r.tick(AT_4, 0);
    assert_eq!(r.fixes(), [id(8)]);
}

/// An entry the monitor could not have written might hide that a card was opened.
#[test]
fn should_refuse_a_damaged_entry() {
    let r = Repo::new();
    r.gh.0.merged(&[(8, "failure")]);
    r.tick(AT_3, 0);
    let good = r.marks();
    type Change = fn(&mut Value);
    let changes: [Change; 8] = [
        |f| f[0]["state"] = json!("gone"),
        |f| f[0]["commit"] = json!("abc"),
        |f| f[0]["pr"] = json!("8"),
        |f| f[0]["at"] = json!("today"),
        |f| f[0]["x"] = json!(1),
        |f| f[0]["notes"][0]["at"] = Value::Null,
        |f| {
            f[0].as_object_mut().unwrap().remove("title");
        },
        |f| {
            let same = f[0].clone();
            f.as_array_mut().unwrap().push(same);
        },
    ];
    for (n, change) in changes.into_iter().enumerate() {
        let mut marks = good.clone();
        change(&mut marks["fixCards"]);
        fs::write(r.files().marks, marks.to_string()).unwrap();
        let text = r.tick(AT_4, 1);
        assert!(text.contains("marks.json is not"), "{n}: {text}");
    }
}

// ---- board restore ----

#[test]
fn should_put_the_same_card_back_after_board_restore() {
    let r = Repo::new();
    let main = r.board();
    r.gh.0.merged(&[(8, "failure")]);
    r.tick(AT_3, 0);
    r.gh.0.merged(&[(9, "success")]);
    r.tick(AT_4, 0);
    let card = r.card(&id(8));
    assert_eq!(r.recoveries(&id(8)), 1);
    let (code, text) = r.run(&["board", "restore", "--dry-run"], &r.fake(AT_5));
    assert_eq!(code, 0, "{text}");
    assert!(text.contains(&id(8)), "{text}");
    assert_eq!(r.marks()["fixCards"][0]["state"], "written");
    r.restore(0);
    assert_eq!(r.board(), main);
    assert_eq!(r.marks()["fixCards"][0]["state"], "takenOff");
    r.push(&pretty(&board_value(vec![item("OLD"), item("NEW")])));
    r.pull();
    // Also if GitHub gives no answer.
    *r.gh.0.down.borrow_mut() = Some("/pulls?");
    r.tick(AT_5, 3);
    assert_eq!(r.card(&id(8)), card);
    assert_eq!(r.marks()["fixCards"][0]["state"], "written");
    *r.gh.0.down.borrow_mut() = None;
    let board = r.board();
    r.tick(AT_5, 0);
    assert_eq!(r.board(), board);
    // And off once more.
    r.restore(0);
    assert_eq!(r.fixes(), [""; 0]);
}

/// The restore ended after it was noted; then a person deletes the card.
#[test]
fn should_cancel_the_note_if_the_card_is_still_there() {
    let r = Repo::new();
    let main = r.board();
    r.gh.0.merged(&[(8, "failure")]);
    r.tick(AT_3, 0);
    let on_board = r.board();
    r.restore(0);
    assert_eq!(r.marks()["fixCards"][0]["state"], "takenOff");
    fs::write(r.files().board, on_board).unwrap();
    r.tick(AT_4, 0);
    assert_eq!(r.marks()["fixCards"][0]["state"], "written");
    fs::write(r.files().board, &main).unwrap();
    r.tick(AT_5, 0);
    assert_eq!(r.board(), main);
}

/// The Owner brought it to `main` with the same id.
#[test]
fn should_leave_a_card_to_a_person_once_it_is_on_main() {
    let r = Repo::new();
    r.gh.0.merged(&[(8, "failure")]);
    r.tick(AT_3, 0);
    let mut board = r.json();
    r.restore(0);
    board["items"][1]["status"] = json!("In Progress");
    r.push(&pretty(&board));
    r.pull();
    let before = r.board();
    r.tick(AT_4, 0);
    assert_eq!(r.board(), before);
    r.restore(0);
    assert_eq!(r.board(), before);
}

#[test]
fn should_refuse_to_remove_a_card_that_a_person_changed() {
    type Change = fn(&mut Value);
    let changes: [Change; 5] = [
        |c| c["status"] = json!("In Progress"),
        |c| c["owner"] = json!("me"),
        |c| c["remark"] = json!("mine"),
        |c| c["notes"][0]["text"] = json!("mine"),
        |c| {
            let note = json!({ "at": AT_4, "by": "me", "text": "mine" });
            c["notes"].as_array_mut().unwrap().push(note);
        },
    ];
    for change in changes {
        let r = Repo::new();
        r.gh.0.merged(&[(8, "failure")]);
        r.tick(AT_3, 0);
        r.edit(|b| change(&mut b["items"][1]));
        let before = (r.board(), r.marks());
        let text = r.restore(1);
        assert!(text.contains(&format!("  {}: ", id(8))), "{text}");
        assert_eq!((r.board(), r.marks()), before);
    }
    // One the monitor never opened.
    let r = Repo::new();
    r.edit(|b| b["items"].as_array_mut().unwrap().push(item(&id(8))));
    r.restore(1);
}

/// It still knows its cards when it opens none any more.
#[test]
fn should_restore_while_switched_off() {
    let r = Repo::new();
    let main = r.board();
    r.gh.0.merged(&[(8, "failure")]);
    r.tick(AT_3, 0);
    let board = r.board();
    r.set("write", Value::Null);
    r.tick(AT_4, 0);
    assert_eq!(r.board(), board);
    r.restore(0);
    assert_eq!(r.board(), main);
    r.tick(AT_5, 0);
    assert_eq!(r.board(), main);
}
