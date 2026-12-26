//! T14 (PD-ALERT-LIVENESS-01): the board tells whether the monitor is alive. In write mode
//! `docs/board.json` has a field `monitor` next to the cards, a copy of what `state.json`
//! says. Every repository is made here, with a bare one on the same disk as `origin`.
#![cfg(windows)]
mod common;
use common::{git, isolate, try_git};
use eluslot_alert_monitor::adapters::boardjson::BoardJsonFile;
use eluslot_alert_monitor::adapters::github::{GhCliGitHub, GhRunner};
use eluslot_alert_monitor::adapters::runner::{run, Files, Outside};
use eluslot_alert_monitor::ports::*;
use serde_json::{json, Value};
use std::cell::Cell;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

const BASELINE: &str = "2026-01-05T09:00:00Z";
const AT_3: &str = "2026-01-06T03:00:00Z";
const AT_4: &str = "2026-01-06T04:00:00Z";
const AT_5: &str = "2026-01-06T05:00:00Z";
const TOKEN: &str = "ghp_FAKEtoken0123456789";
const PR: &str = "https://github.com/owner/name/pull/1";

fn item(id: &str, updated: &str) -> Value {
    json!({
        "id": id, "level": "Task", "title": "看板", "status": "In Progress", "light": "Green",
        "createdAt": "2026-01-01T00:00:00Z", "updatedAt": updated
    })
}
/// Nothing to say about it until 07:00.
fn fresh() -> Value {
    item("FRESH", "2026-01-06T05:00:00Z")
}
/// Stale, and GitHub has to be asked about it.
fn with_pull() -> Value {
    let mut card = item("PULL", "2026-01-05T20:00:00Z");
    card["prUrl"] = json!(PR);
    card
}
fn board_value(items: Vec<Value>) -> Value {
    json!({ "version": 1, "project": "p", "updatedAt": AT_3, "items": items })
}
fn pretty(board: &Value) -> String {
    serde_json::to_string_pretty(board).unwrap() + "\n"
}
fn alive(at: &str) -> Value {
    json!({ "lastSuccessTick": at, "degraded": null })
}

/// `work` is the Owner's folder, `other` somebody else's clone, `origin.git` GitHub.
struct Repo(PathBuf);
impl Repo {
    fn new(items: Vec<Value>) -> Self {
        Self::with(&pretty(&board_value(items)))
    }
    fn with(board: &str) -> Self {
        isolate();
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::SeqCst);
        let dir = format!("alert alive 看板 {}-{n}", std::process::id());
        let r = Self(std::env::temp_dir().join(dir));
        fs::create_dir_all(r.0.join("origin.git")).unwrap();
        git(&r.0.join("origin.git"), &["init", "-q", "--bare"]);
        for name in ["other", "work"] {
            let crlf = "core.autocrlf=false";
            git(&r.0, &["clone", "-q", "-c", crlf, "origin.git", name]);
            if name == "other" {
                r.put("other", ".gitignore", "tools/board/runtime/\n");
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
    /// `show` is `alert_monitor.show_on_board`; null leaves it out.
    fn set(&self, mode: &str, show: Value) {
        let mut monitor = json!({ "enabled": true, "mode": mode });
        if !show.is_null() {
            monitor["show_on_board"] = show;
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
    fn work(&self) -> PathBuf {
        self.0.join("work")
    }
    fn files(&self) -> Files {
        Files::under(&self.work())
    }
    fn put(&self, clone: &str, file: &str, text: &str) {
        let path = self.0.join(clone).join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    /// Somebody else brings this board to `main` on GitHub.
    fn push(&self, board: &str) {
        self.put("other", "docs/board.json", board);
        let other = self.0.join("other");
        git(&other, &["add", "-A"]);
        git(&other, &["commit", "-q", "-m", "board"]);
        git(&other, &["push", "-q", "origin", "HEAD:refs/heads/main"]);
    }
    fn board(&self) -> String {
        fs::read_to_string(self.files().board).unwrap()
    }
    fn json(&self) -> Value {
        serde_json::from_str(&self.board()).unwrap()
    }
    fn state(&self) -> Value {
        serde_json::from_slice(&fs::read(self.files().state).unwrap()).unwrap()
    }
    fn marks(&self) -> Value {
        serde_json::from_slice(&fs::read(self.files().marks).unwrap()).unwrap()
    }
    fn edit(&self, change: impl FnOnce(&mut Value)) {
        let mut board = self.json();
        change(&mut board);
        fs::write(self.files().board, pretty(&board)).unwrap();
    }
    fn run(&self, args: &[&str], fake: &Fake) -> (u8, String) {
        let mut args: Vec<OsString> = args.iter().map(OsString::from).collect();
        args.extend(["--root".into(), self.work().into()]);
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run(&args, fake, &mut out, &mut err);
        (code, String::from_utf8([out, err].concat()).unwrap())
    }
    fn tick(&self, now: &'static str, code: u8) -> String {
        let (got, text) = self.run(&["tick"], &Fake::at(now));
        assert_eq!(got, code, "{text}");
        text
    }
    fn restore(&self, code: u8) -> String {
        let (got, text) = self.run(&["board", "restore"], &Fake::at(AT_5));
        assert_eq!(got, code, "{text}");
        text
    }
    fn assert_no_leftovers(&self) {
        let names: Vec<_> = fs::read_dir(self.work().join("docs"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["board.json"]);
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

struct Clock(&'static str);
impl ClockPort for Clock {
    fn now_rfc3339(&self) -> String {
        self.0.into()
    }
}

/// A `gh` that fails and repeats the token it was given.
struct Leaking;
impl GhRunner for Leaking {
    fn run(&self, _args: &[&str], token: &str) -> Result<String, String> {
        Err(format!("HTTP 401: bad credentials for {token}"))
    }
}

type Event = Rc<dyn Fn()>;
struct Fake {
    now: &'static str,
    /// Happens as soon as the check itself is done with the board.
    after_check: Event,
    /// Writing what the check found fails, and nothing else.
    check_fails: bool,
}
impl Fake {
    fn at(now: &'static str) -> Self {
        Self {
            now,
            after_check: Rc::new(|| {}),
            check_fails: false,
        }
    }
}

/// Tells when the check has written the board.
#[derive(Clone)]
struct Board(BoardJsonFile, Event, Rc<Cell<bool>>, bool);
impl BoardReadPort for Board {
    fn cards(&self) -> Result<Vec<CardView>, PortError> {
        self.0.cards()
    }
}
impl BoardWritePort for Board {
    fn set_light(&mut self, id: &str, l: WritableLight, why: &str) -> Result<(), PortError> {
        self.0.set_light(id, l, why)
    }
    fn append_note(&mut self, id: &str, text: &str) -> Result<(), PortError> {
        self.0.append_note(id, text)
    }
    fn append_history(&mut self, id: &str, note: &str) -> Result<(), PortError> {
        self.0.append_history(id, note)
    }
    fn create_fix_card(&mut self, _: &FixCardSpec) -> Result<String, PortError> {
        panic!("a FIX card")
    }
    fn commit(&mut self) -> CommitReport {
        if self.3 {
            return CommitReport {
                failure: Some(PortError::Unavailable("disk".into())),
                ..Default::default()
            };
        }
        let report = self.0.commit();
        if !self.2.replace(true) {
            (self.1)();
        }
        report
    }
}
impl Outside for Fake {
    type Board = Board;
    type GitHub = GhCliGitHub<Leaking>;
    fn clock(&self) -> Rc<dyn ClockPort> {
        Rc::new(Clock(self.now))
    }
    fn token(&self) -> Option<String> {
        Some(TOKEN.into())
    }
    fn board(&self, path: &Path, clock: Rc<dyn ClockPort>) -> Board {
        let board = BoardJsonFile::new(path, clock);
        Board(
            board,
            self.after_check.clone(),
            Rc::default(),
            self.check_fails,
        )
    }
    fn github(&self, repo: &str, token: Option<String>) -> Self::GitHub {
        GhCliGitHub::new(Leaking, token).with_repo(repo)
    }
    fn notifier(&self) -> Result<Box<dyn NotifierPort>, PortError> {
        panic!("somebody would be notified")
    }
}

// ---- 05-1 ----

#[test]
fn s_alert_05_1_successful_tick_records_last_tick() {
    let r = Repo::new(vec![fresh()]);
    r.tick(AT_3, 0);
    assert_eq!(r.state()["lastSuccessTick"], AT_3);
    assert_eq!(r.json()["monitor"], alive(AT_3));
    r.tick(AT_4, 0);
    assert_eq!(r.json()["monitor"], alive(AT_4));
    r.assert_no_leftovers();
}

/// Only the new field differs, in the style of the file.
#[test]
fn should_change_nothing_else_in_the_file() {
    let value = board_value(vec![fresh()]);
    let field = |at: &str| {
        let lines = [
            ",",
            "  \"monitor\": {",
            "    \"degraded\": null,",
            &format!("    \"lastSuccessTick\": \"{at}\""),
            "  }",
            "}",
            "",
        ];
        lines.join("\n")
    };
    let compact =
        |at: &str| format!(",\"monitor\":{{\"degraded\":null,\"lastSuccessTick\":\"{at}\"}}}}");
    let crlf = |text: String| text.replace('\n', "\r\n");
    let lines = pretty(&value);
    let start = lines.strip_suffix("\n}\n").unwrap().to_string();
    let line = value.to_string();
    let short = line.strip_suffix('}').unwrap();
    let boards: [(String, [String; 2]); 4] = [
        (
            lines.clone(),
            [AT_3, AT_4].map(|t| start.clone() + &field(t)),
        ),
        (
            crlf(lines.clone()),
            [AT_3, AT_4].map(|t| crlf(start.clone() + &field(t))),
        ),
        (
            format!("\u{feff}{lines}"),
            [AT_3, AT_4].map(|t| format!("\u{feff}{start}{}", field(t))),
        ),
        (
            line.clone(),
            [AT_3, AT_4].map(|t| short.to_string() + &compact(t)),
        ),
    ];
    for (board, [first, second]) in boards {
        let r = Repo::with(&board);
        r.tick(AT_3, 0);
        assert_eq!(r.board(), first);
        r.tick(AT_4, 0);
        assert_eq!(r.board(), second);
    }
}

// ---- 05-2, 05-4 ----

#[test]
fn s_alert_05_2_degraded_tick_not_counted_success() {
    let r = Repo::new(vec![fresh()]);
    r.tick(AT_3, 0);
    r.edit(|b| b["items"].as_array_mut().unwrap().push(with_pull()));
    r.tick(AT_4, 3);
    let field = r.json()["monitor"].clone();
    assert_eq!(field["lastSuccessTick"], AT_3);
    assert_eq!(field["degraded"]["at"], AT_4);
    assert_eq!(field["degraded"]["reason"], "GitHub unavailable");
    assert_eq!(r.state()["degraded"], field["degraded"]);
    // Well again.
    r.edit(|b| b["items"] = json!([fresh()]));
    r.tick(AT_5, 0);
    assert_eq!(r.json()["monitor"], alive(AT_5));
}

#[test]
fn should_say_that_no_check_ever_succeeded() {
    let r = Repo::new(vec![with_pull()]);
    r.tick(AT_3, 3);
    assert_eq!(r.json()["monitor"]["lastSuccessTick"], Value::Null);
    assert_eq!(r.json()["monitor"]["degraded"]["at"], AT_3);
}

#[test]
fn s_alert_05_4_liveness_text_no_secret() {
    let r = Repo::new(vec![with_pull()]);
    let text = r.tick(AT_3, 3);
    let state = fs::read_to_string(r.files().state).unwrap();
    for text in [text, state, r.board()] {
        assert!(!text.contains(TOKEN), "{text}");
        assert!(!text.contains("bad credentials"), "{text}");
    }
}

// ---- 05-3 ----

#[test]
fn s_alert_05_3_liveness_never_blue_no_false_alert() {
    let r = Repo::new(vec![fresh(), with_pull()]);
    let (before, mut marks) = (r.json(), r.marks());
    // The fake panics if anybody is notified or a FIX card is made.
    r.tick(AT_3, 3);
    let mut after = r.json();
    let field = after.as_object_mut().unwrap().remove("monitor");
    assert!(field.is_some());
    assert_eq!(after, before, "no card and no other field");
    marks["shown"] = json!([field.unwrap()]);
    assert_eq!(r.marks(), marks, "only what the board shows");
}

// ---- when the board is not written ----

#[test]
fn should_not_write_the_board_when_observing() {
    let r = Repo::new(vec![fresh()]);
    r.set("observe", json!({ "enabled": true }));
    let before = r.board();
    r.tick(AT_3, 0);
    assert_eq!(r.board(), before);
    assert_eq!(r.state()["lastSuccessTick"], AT_3);
}

#[test]
fn should_stop_at_the_last_check_when_the_board_is_not_judged() {
    type Accident = fn(&Repo);
    let accidents: [(&str, u8, Accident); 3] = [
        ("another branch", 5, |r| {
            git(&r.work(), &["checkout", "-q", "-b", "topic"]);
        }),
        ("out of date", 6, |r| {
            r.push(&pretty(&board_value(vec![fresh(), item("NEW", AT_3)])));
        }),
        ("no GitHub", 2, |r| {
            fs::rename(r.0.join("origin.git"), r.0.join("away")).unwrap();
        }),
    ];
    for (name, code, accident) in accidents {
        let r = Repo::new(vec![fresh()]);
        r.tick(AT_3, 0);
        let before = r.board();
        accident(&r);
        r.tick(AT_4, code);
        assert_eq!(r.board(), before, "{name}");
        assert_eq!(r.json()["monitor"], alive(AT_3), "{name}");
    }
}

#[test]
fn should_not_write_when_the_check_failed() {
    let r = Repo::new(vec![fresh()]);
    r.tick(AT_3, 0);
    r.edit(|b| b["items"] = json!([item("STALE", "2026-01-05T20:00:00Z")]));
    let before = r.board();
    // As a folder it makes saving `marks.json` fail.
    let blocker = format!("marks.json.{}.tmp", std::process::id());
    fs::create_dir(r.files().marks.with_file_name(blocker)).unwrap();
    r.tick(AT_4, 2);
    assert_eq!(r.board(), before);
}

/// The board and `marks.json` could be written, and still are not.
#[test]
fn should_not_write_after_a_failure_that_is_over() {
    let r = Repo::new(vec![fresh()]);
    for show in [true, false] {
        r.set("write", json!({ "enabled": true }));
        r.tick(AT_3, 0);
        r.set("write", json!({ "enabled": show }));
        let before = (r.board(), r.marks());
        let fake = Fake {
            check_fails: true,
            ..Fake::at(AT_4)
        };
        let (code, text) = r.run(&["tick"], &fake);
        assert_eq!(code, 2, "{text}");
        assert_eq!((r.board(), r.marks()), before, "{show}");
    }
}

/// A card that could not be marked is exit code 2 as well, whatever GitHub says.
#[test]
fn should_not_write_when_a_card_could_not_be_marked() {
    let mut broken = item("BROKEN", "2026-01-05T20:00:00Z");
    broken["notes"] = json!("not a list");
    for others in [vec![], vec![with_pull()]] {
        let r = Repo::new([vec![broken.clone()], others.clone()].concat());
        r.tick(AT_3, 2);
        assert_eq!(r.json().get("monitor"), None);
        // Nor does it change one from before.
        r.edit(|b| b["items"] = json!([fresh()]));
        r.tick(AT_3, 0);
        r.edit(|b| b["items"] = json!([vec![broken.clone()], others].concat()));
        for show in [true, false] {
            r.set("write", json!({ "enabled": show }));
            r.tick(AT_4, 2);
            assert_eq!(r.json()["monitor"], alive(AT_3), "{show}");
        }
    }
}

/// The field says what is saved, never more.
#[test]
fn should_not_write_what_state_json_does_not_say() {
    let r = Repo::new(vec![fresh()]);
    r.tick(AT_3, 0);
    let blocker = format!("state.json.{}.tmp", std::process::id());
    fs::create_dir(r.files().state.with_file_name(blocker)).unwrap();
    let text = r.tick(AT_4, 0);
    assert!(text.contains("monitor state not saved"), "{text}");
    assert_eq!(r.json()["monitor"], alive(AT_3));
}

/// What a person saves meanwhile stays; the check itself is not a failure.
#[test]
fn should_leave_the_board_alone_when_the_folder_changes_meanwhile() {
    let r = Rc::new(Repo::new(vec![fresh()]));
    let before = r.board();
    let there = r.work();
    let fake = Fake {
        after_check: Rc::new(move || {
            git(&there, &["checkout", "-q", "-b", "topic"]);
        }),
        ..Fake::at(AT_3)
    };
    let (code, text) = r.run(&["tick"], &fake);
    assert_eq!((code, r.board()), (0, before), "{text}");
    assert!(
        text.contains("warning: the state of the monitor on the board was not updated"),
        "{text}"
    );
    r.assert_no_leftovers();
}

#[test]
fn should_warn_only_when_the_board_cannot_be_written() {
    let r = Repo::new(vec![fresh()]);
    let before = r.board();
    let blocker = format!("board.json.monitor-{}.tmp", std::process::id());
    let blocker = r.files().board.with_file_name(blocker);
    fs::create_dir(&blocker).unwrap();
    let text = r.tick(AT_3, 0);
    assert!(
        text.contains("warning: the state of the monitor on the board was not updated"),
        "{text}"
    );
    assert_eq!(r.board(), before);
    fs::remove_dir(blocker).unwrap();
    r.tick(AT_4, 0);
    assert_eq!(r.json()["monitor"], alive(AT_4));
}

// ---- board restore ----

#[test]
fn should_take_the_field_off_with_board_restore() {
    let r = Repo::new(vec![fresh(), item("STALE", "2026-01-05T20:00:00Z")]);
    let main = r.board();
    r.tick(AT_3, 0);
    r.tick(AT_4, 0);
    assert_eq!(r.json()["items"][1]["light"], "Red");
    let dry = {
        let (code, text) = r.run(&["board", "restore", "--dry-run"], &Fake::at(AT_5));
        assert_eq!(code, 0, "{text}");
        text
    };
    let text = r.restore(0);
    for text in [dry, text] {
        assert!(text.contains("the state of the monitor"), "{text}");
    }
    assert_eq!(r.board(), main);
    r.push(&pretty(&board_value(vec![fresh()])));
    assert!(try_git(&r.work(), &["pull", "-q", "--ff-only"]).0);
    r.tick(AT_5, 0);
    assert_eq!(r.json()["monitor"], alive(AT_5));
}

/// The field alone is in the way of git as well.
#[test]
fn should_restore_when_only_the_field_changed() {
    let r = Repo::new(vec![fresh()]);
    let main = r.board();
    r.tick(AT_3, 0);
    assert_eq!(r.json()["monitor"], alive(AT_3));
    // Out of date meanwhile: nothing is written, and it is still the monitor's.
    r.push(&pretty(&board_value(vec![])));
    r.tick(AT_4, 6);
    r.restore(0);
    assert_eq!(r.board(), main);
}

#[test]
fn should_refuse_a_field_that_a_person_changed() {
    let changes: [fn(&mut Value); 4] = [
        |b| b["monitor"]["lastSuccessTick"] = json!(AT_5),
        |b| b["monitor"]["note"] = json!("mine"),
        |b| b["monitor"] = Value::Null,
        |b| b["project"] = json!("mine"),
    ];
    for (n, change) in changes.into_iter().enumerate() {
        let r = Repo::new(vec![fresh()]);
        r.tick(AT_3, 0);
        r.edit(change);
        let before = r.board();
        let text = r.restore(1);
        let name = if n == 3 { "  project" } else { "  monitor" };
        assert!(text.contains(name), "{text}");
        assert_eq!(r.board(), before);
    }
}

/// What `board restore` refuses to undo, a check does not replace either.
#[test]
fn should_leave_what_a_person_put_there() {
    let changes: [fn(&mut Value); 4] = [
        |b| b["monitor"] = json!("mine"),
        |b| b["monitor"] = Value::Null,
        |b| b["monitor"]["note"] = json!("mine"),
        |b| b["monitor"]["lastSuccessTick"] = json!(AT_5),
    ];
    for change in changes {
        let r = Repo::new(vec![fresh()]);
        let main = r.board();
        r.tick(AT_3, 0);
        r.edit(change);
        let before = (r.board(), r.marks());
        for at in [AT_4, AT_5] {
            let text = r.tick(at, 0);
            assert!(text.contains("the field was not written by it"), "{text}");
            assert_eq!((r.board(), r.marks()), before);
        }
        // As the help says: once it is gone, the next check writes its own.
        r.edit(|b| {
            b.as_object_mut().unwrap().remove("monitor");
        });
        r.tick(AT_5, 0);
        assert_eq!(r.json()["monitor"], alive(AT_5));
        r.restore(0);
        assert_eq!(r.board(), main);
    }
}

/// Whichever came last, `state.json` or the board, an ended run leaves nothing that
/// `board restore` would take for the work of a person.
#[test]
fn should_know_the_field_when_a_check_ended_between_the_two_files() {
    let r = Repo::new(vec![fresh()]);
    let main = r.board();
    r.tick(AT_3, 0);
    let older = r.board();
    assert_eq!(r.json()["monitor"], alive(AT_3));
    // As the check is ended before, or cannot do, the write of the board: twice.
    for at in [AT_4, AT_5] {
        let blocker = format!("board.json.monitor-{}.tmp", std::process::id());
        let blocker = r.files().board.with_file_name(blocker);
        fs::create_dir(&blocker).unwrap();
        r.tick(at, 0);
        fs::remove_dir(blocker).unwrap();
        assert_eq!(r.board(), older);
        assert_eq!(r.state()["lastSuccessTick"], at);
    }
    r.restore(0);
    assert_eq!(r.board(), main);
}

/// Also if it was there before the monitor ever wrote one.
#[test]
fn should_leave_a_committed_field_of_somebody_else() {
    let mut board = board_value(vec![fresh()]);
    board["monitor"] = alive("2026-01-01T00:00:00Z");
    let r = Repo::with(&pretty(&board));
    let main = (r.board(), r.marks());
    let text = r.tick(AT_3, 0);
    assert!(text.contains("the field was not written by it"), "{text}");
    assert_eq!((r.board(), r.marks()), main);
}

/// It is `marks.json` that knows what is the monitor's.
#[test]
fn should_take_the_field_off_without_a_usable_state_file() {
    for damage in [None, Some("{ not json"), Some("{}")] {
        let r = Repo::new(vec![fresh()]);
        let main = r.board();
        r.tick(AT_3, 0);
        match damage {
            None => fs::remove_file(r.files().state).unwrap(),
            Some(text) => fs::write(r.files().state, text).unwrap(),
        }
        r.restore(0);
        assert_eq!(r.board(), main, "{damage:?}");
    }
}

/// `marks.json` of before this field.
#[test]
fn should_read_the_older_marks_file() {
    let r = Repo::new(vec![fresh()]);
    assert_eq!(r.marks().get("shown"), None);
    let main = r.board();
    r.tick(AT_3, 0);
    assert_eq!(r.marks()["shown"], json!([alive(AT_3)]));
    r.restore(0);
    assert_eq!(r.board(), main);
}

/// Without a note of it, it is not written.
#[test]
fn should_not_write_what_marks_json_cannot_note() {
    let r = Repo::new(vec![fresh()]);
    let before = r.board();
    let blocker = format!("marks.json.{}.tmp", std::process::id());
    fs::create_dir(r.files().marks.with_file_name(blocker)).unwrap();
    let text = r.tick(AT_3, 0);
    assert!(text.contains("was not updated"), "{text}");
    assert_eq!(r.board(), before);
}

// ---- alert_monitor.show_on_board ----

#[test]
fn should_change_nothing_unless_switched_on() {
    let off = json!({ "enabled": false });
    for show in [Value::Null, json!({}), off] {
        let r = Repo::new(vec![fresh()]);
        r.set("write", show.clone());
        let (board, marks) = (r.board(), r.marks());
        let written = || fs::metadata(r.files().board).unwrap().modified().unwrap();
        let before = written();
        r.tick(AT_3, 0);
        assert_eq!((r.board(), r.marks()), (board, marks), "{show}");
        assert_eq!(written(), before, "{show}");
        assert_eq!(r.state()["lastSuccessTick"], AT_3);
    }
}

/// Then `marks.json` stays one that an older program can read as well.
#[test]
fn should_keep_the_older_marks_file_unless_switched_on() {
    let r = Repo::new(vec![item("STALE", "2026-01-05T20:00:00Z")]);
    r.set("write", Value::Null);
    r.tick(AT_3, 0);
    assert_eq!(r.marks()["written"].as_array().unwrap().len(), 1);
    assert_eq!(r.marks().get("shown"), None);
}

#[test]
fn should_refuse_an_unusable_switch() {
    let cases = [
        (json!(true), "show_on_board must be an object"),
        (json!({ "enabled": "yes" }), "show_on_board.enabled must be"),
        (json!({ "enabled": null }), "show_on_board.enabled must be"),
        (json!({ "on": true }), "show_on_board.on is not a supported"),
    ];
    for (show, why) in cases {
        let r = Repo::new(vec![fresh()]);
        r.set("write", show);
        let before = r.board();
        let text = r.tick(AT_3, 1);
        assert!(text.contains(why), "{text}");
        assert_eq!(r.board(), before);
    }
}

#[test]
fn should_be_off_in_the_example() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("alert-monitor.example.json");
    let example: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    let show = &example["alert_monitor"]["show_on_board"];
    assert_eq!(show, &json!({ "enabled": false }));
}

/// The next finished check takes the old field off, also a degraded one, and leaves the
/// file as it was before.
#[test]
fn should_take_the_field_off_once_switched_off() {
    for (card, code) in [(fresh(), 0), (with_pull(), 3)] {
        let r = Repo::new(vec![card]);
        let main = r.board();
        r.tick(AT_3, code);
        assert!(r.json().get("monitor").is_some());
        r.set("write", Value::Null);
        r.tick(AT_4, code);
        assert_eq!(r.board(), main);
        let marks = r.marks();
        r.tick(AT_5, code);
        assert_eq!((r.board(), r.marks()), (main.clone(), marks));
        // And on again.
        r.set("write", json!({ "enabled": true }));
        r.tick(AT_5, code);
        r.restore(0);
        assert_eq!(r.board(), main);
    }
}

#[test]
fn should_take_the_field_off_in_every_layout() {
    let value = board_value(vec![fresh()]);
    let boards = [
        pretty(&value).replace('\n', "\r\n"),
        format!("\u{feff}{}", pretty(&value)),
        value.to_string(),
    ];
    for board in boards {
        let r = Repo::with(&board);
        r.tick(AT_3, 0);
        assert_ne!(r.board(), board);
        r.set("write", Value::Null);
        r.tick(AT_4, 0);
        assert_eq!(r.board(), board);
    }
}

/// Wherever a program that sorts the fields put it.
#[test]
fn should_take_the_field_off_at_any_place() {
    let r = Repo::new(vec![fresh()]);
    r.tick(AT_3, 0);
    let field = r.json()["monitor"].to_string();
    let (items, project) = (json!([fresh()]).to_string(), r#""project":"p""#);
    let places = [
        format!(r#"{{ "monitor": {field}, "items":{items},{project} }}"#),
        format!(r#"{{ "items":{items} , "monitor": {field},{project} }}"#),
        format!(r#"{{ "items":{items},{project}, "monitor": {field} }}"#),
    ];
    let expected = [
        format!(r#"{{ "items":{items},{project} }}"#),
        format!(r#"{{ "items":{items},{project} }}"#),
        format!(r#"{{ "items":{items},{project} }}"#),
    ];
    r.set("write", Value::Null);
    for (place, expected) in places.iter().zip(expected) {
        fs::write(r.files().board, place).unwrap();
        r.tick(AT_4, 0);
        assert_eq!(r.board(), expected);
    }
}

/// What a person wrote there stays, and so does everything while observing.
#[test]
fn should_take_off_only_its_own_field() {
    let r = Repo::new(vec![fresh()]);
    r.tick(AT_3, 0);
    let own = r.board();
    for mode in ["observe", "write"] {
        r.set(mode, Value::Null);
        if mode == "write" {
            r.edit(|b| b["monitor"]["lastSuccessTick"] = json!("mine"));
        }
        let before = r.board();
        r.tick(AT_4, 0);
        assert_eq!(r.board(), before, "{mode}");
    }
    // Observing, `board restore` takes it off.
    fs::write(r.files().board, own).unwrap();
    r.set("observe", Value::Null);
    r.restore(0);
    assert_eq!(r.json().get("monitor"), None);
}

/// A program that commits for the Owner may have committed the field.
#[test]
fn should_restore_after_taking_off_a_committed_field() {
    let r = Repo::new(vec![fresh()]);
    r.tick(AT_3, 0);
    let committed = r.board();
    r.push(&committed);
    r.restore(0);
    assert!(try_git(&r.work(), &["pull", "-q", "--ff-only"]).0);
    assert_eq!(r.board(), committed);
    r.set("write", Value::Null);
    r.tick(AT_4, 0);
    assert_eq!(r.json().get("monitor"), None);
    r.restore(0);
    assert_eq!(r.board(), committed);
    // A person who removes it, before the monitor did, is not overruled.
    let r = Repo::with(&committed);
    r.edit(|b| {
        b.as_object_mut().unwrap().remove("monitor");
    });
    r.restore(1);
}

/// `state.json` of before this field: the time is kept.
#[test]
fn should_read_the_older_state_file() {
    let r = Repo::new(vec![with_pull()]);
    let old = json!({ "lastSuccessTick": AT_3, "degraded": null }).to_string();
    fs::write(r.files().state, old).unwrap();
    r.tick(AT_4, 3);
    assert_eq!(r.json()["monitor"]["lastSuccessTick"], AT_3);
}
