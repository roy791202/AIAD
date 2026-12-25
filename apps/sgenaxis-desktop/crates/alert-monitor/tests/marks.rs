//! T22 (PD-ALERT-MARKS-01): what the monitor must not lose survives a board that is put
//! back and a run that is killed at any step. Only temporary project folders are used
//! and GitHub is never asked.
#![cfg(windows)]
mod common;
use eluslot_alert_monitor::adapters::boardjson::BoardJsonFile;
use eluslot_alert_monitor::adapters::github::{FakeGitHub, FakeScenario};
use eluslot_alert_monitor::adapters::instance_lock::InstanceLock;
use eluslot_alert_monitor::adapters::marks::Memory;
use eluslot_alert_monitor::adapters::runner::{run, Files, Outside, TOKEN_VAR};
use eluslot_alert_monitor::ports::*;
use serde_json::{json, Value};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

const EXE: &str = env!("CARGO_BIN_EXE_alert-monitor");
const BASELINE: &str = "2026-01-05T09:00:00Z";
/// The last real progress of the cards.
const STALE: &str = "2026-01-05T20:00:00Z";
const AT_3: &str = "2026-01-06T03:00:00Z";
const AT_3_30: &str = "2026-01-06T03:30:00Z";
const AT_9: &str = "2026-01-06T09:00:00Z";

struct Project(PathBuf);
impl Project {
    /// Switched on, with an empty memory and card T-1 long past the severe threshold.
    fn new() -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("alert-marks-{}-{n}", std::process::id()));
        fs::create_dir_all(dir.join("docs")).unwrap();
        fs::create_dir_all(dir.join("tools/board/runtime/alert-monitor")).unwrap();
        common::plain_main(&dir);
        let p = Self(dir);
        p.set_mode("write");
        let baseline = json!({ "enabledAt": BASELINE }).to_string();
        fs::write(p.files().baseline, baseline).unwrap();
        common::empty_marks(&p.files().marks);
        p.write_board(vec![item("T-1", STALE)]);
        p
    }
    fn files(&self) -> Files {
        Files::under(&self.0)
    }
    fn set_mode(&self, mode: &str) {
        let config = json!({
            "repo": "owner/name",
            "github_tick_budget_seconds": 120,
            "alert_monitor": { "enabled": true, "mode": mode },
            "thresholds": {
                "in_progress": { "warn_minutes": 120, "severe_minutes": 240 },
                "review_qa": { "warn_minutes": 240, "severe_minutes": 420 }
            }
        });
        fs::write(self.files().config, config.to_string()).unwrap();
    }
    fn write_board(&self, items: Vec<Value>) {
        let board = json!({ "version": 1, "project": "p", "updatedAt": STALE, "items": items });
        fs::write(
            self.files().board,
            serde_json::to_string_pretty(&board).unwrap(),
        )
        .unwrap();
    }
    fn board(&self) -> Vec<u8> {
        fs::read(self.files().board).unwrap()
    }
    fn card(&self, index: usize) -> Value {
        serde_json::from_slice::<Value>(&self.board()).unwrap()["items"][index].clone()
    }
    fn memory(&self) -> Vec<u8> {
        fs::read(self.files().marks).unwrap()
    }
    fn marks(&self) -> Value {
        serde_json::from_slice(&self.memory()).unwrap()
    }
    /// Since when the monitor remembers the card to be Red.
    fn red_since(&self, id: &str) -> Option<String> {
        Memory::load(&self.files().marks)
            .expect("a usable memory")
            .red_since(id)
            .map(String::from)
    }
    fn reason(&self) -> String {
        let text = fs::read_to_string(self.files().last_run).expect("last-run.json");
        let run: Value = serde_json::from_str(&text).unwrap();
        run["manual"]["reason"].as_str().unwrap().into()
    }
    fn args(&self, command: &str) -> [OsString; 3] {
        [command.into(), "--root".into(), self.0.clone().into()]
    }
    /// The real program.
    fn launch(&self, command: &str) -> (Option<i32>, String) {
        common::isolate();
        let done = Command::new(EXE)
            .args(self.args(command))
            .env_remove(TOKEN_VAR)
            .output()
            .unwrap();
        let text = [done.stdout, done.stderr].concat();
        (done.status.code(), String::from_utf8(text).unwrap())
    }
    fn tick(&self, fake: &Fake) -> (u8, String) {
        common::isolate();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run(&self.args("tick"), fake, &mut out, &mut err);
        (code, String::from_utf8([out, err].concat()).unwrap())
    }
    /// `state.json`, if there is one.
    fn state(&self) -> Option<Value> {
        let text = fs::read_to_string(self.files().state).ok()?;
        Some(serde_json::from_str(&text).unwrap())
    }
    fn tick_at(&self, now: &'static str) {
        let (code, text) = self.tick(&Fake::at(now));
        assert_eq!(code, 0, "{text}");
    }
    /// Make the next saving of `marks.json` fail: its temporary file cannot be made.
    fn block_memory(&self) -> PathBuf {
        let name = format!("marks.json.{}.tmp", std::process::id());
        let blocked = self.files().marks.with_file_name(name);
        fs::create_dir(&blocked).unwrap();
        blocked
    }
    /// The board and the memory tell the same about T-1, set to Red once.
    fn assert_in_step(&self, step: &str) {
        let (card, marks) = (self.card(0), self.marks());
        assert_eq!(card["light"], "Red", "{step}");
        for key in ["notes", "history"] {
            assert_eq!(card[key].as_array().unwrap().len(), 1, "{step}: {card}");
        }
        assert_eq!(marks["pending"], json!([]), "{step}");
        assert_eq!(marks["written"].as_array().unwrap().len(), 1, "{step}");
        let (mark, history) = (&marks["written"][0], &card["history"][0]);
        assert_eq!(mark["cardId"], card["id"], "{step}");
        for at in [&mark["at"], &history["at"], &card["notes"][0]["at"]] {
            assert_eq!(*at, card["updatedAt"], "{step}");
        }
        assert_eq!(
            (&mark["light"], &mark["reason"], &mark["notes"][0]),
            (
                &card["light"],
                &card["lightReason"],
                &card["notes"][0]["text"]
            ),
            "{step}"
        );
        assert_eq!(mark["from"], history["from"], "{step}");
        assert_eq!(
            history["note"].as_str().unwrap(),
            format!(
                "{}; progress-at={}",
                mark["history"][0].as_str().unwrap(),
                mark["progressAt"].as_str().unwrap()
            ),
            "{step}"
        );
        assert_eq!(
            self.red_since("T-1").as_deref(),
            card["updatedAt"].as_str(),
            "{step}"
        );
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn item(id: &str, updated: &str) -> Value {
    json!({
        "id": id, "level": "Task", "title": "t", "status": "In Progress", "light": "Green",
        "createdAt": "2026-01-01T00:00:00Z", "updatedAt": updated
    })
}
fn with(id: &str, updated: &str, key: &str, value: Value) -> Value {
    let mut card = item(id, updated);
    card[key] = value;
    card
}
fn with_pr(id: &str) -> Value {
    let url = "https://github.com/owner/name/pull/1";
    with(id, STALE, "prUrl", json!(url))
}

// ---- the entry function with something happening in between ----

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Step {
    /// Judged; nothing noted yet.
    Staged,
    /// Right before the board is written.
    BeforeWrite,
    /// Right after the board was written.
    AfterWrite,
    /// After the commit, seen by the next look at the clock.
    Committed,
}
type Event = Rc<dyn Fn(Step)>;

struct At(&'static str);
impl ClockPort for At {
    fn now_rfc3339(&self) -> String {
        self.0.into()
    }
}

/// A clock that moves on by a second with every look.
struct Moving(AtomicUsize);
impl ClockPort for Moving {
    fn now_rfc3339(&self) -> String {
        let n = self.0.fetch_add(1, Ordering::SeqCst);
        format!("2026-01-06T03:{:02}:{:02}Z", n / 60, n % 60)
    }
}

struct Told(Rc<dyn ClockPort>, Event);
impl ClockPort for Told {
    fn now_rfc3339(&self) -> String {
        (self.1)(Step::Committed);
        self.0.now_rfc3339()
    }
}

#[derive(Clone)]
struct Board(BoardJsonFile, Event);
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
        (self.1)(Step::Staged);
        self.0.append_history(id, note)
    }
    fn create_fix_card(&mut self, fix: &FixCardSpec) -> Result<String, PortError> {
        self.0.create_fix_card(fix)
    }
    fn commit(&mut self) -> CommitReport {
        (self.1)(Step::BeforeWrite);
        let report = self.0.commit();
        (self.1)(Step::AfterWrite);
        report
    }
}

struct Fake {
    clock: Rc<dyn ClockPort>,
    github: FakeScenario,
    event: Event,
}
impl Fake {
    fn at(now: &'static str) -> Self {
        Self {
            clock: Rc::new(At(now)),
            github: FakeScenario::None,
            event: Rc::new(|_| {}),
        }
    }
    fn on(mut self, step: Step, event: impl Fn() + 'static) -> Self {
        self.event = Rc::new(move |now| {
            if now == step {
                event();
            }
        });
        self
    }
}
/// `fake`, but `marks.json` cannot be saved any more once the board was written and that
/// was noted.
fn blocked_after_commit(p: &Project, mut fake: Fake) -> (Fake, PathBuf) {
    let (board, before) = (p.files().board, p.board());
    let blocked = p.block_memory();
    fs::remove_dir(&blocked).unwrap();
    let made = blocked.clone();
    fake = fake.on(Step::Committed, move || {
        if fs::read(&board).unwrap() != before && !made.exists() {
            fs::create_dir(&made).unwrap();
        }
    });
    (fake, blocked)
}
impl Outside for Fake {
    type Board = Board;
    type GitHub = FakeGitHub;
    fn clock(&self) -> Rc<dyn ClockPort> {
        Rc::new(Told(self.clock.clone(), self.event.clone()))
    }
    fn token(&self) -> Option<String> {
        None
    }
    fn board(&self, path: &Path, clock: Rc<dyn ClockPort>) -> Board {
        Board(BoardJsonFile::new(path, clock), self.event.clone())
    }
    fn github(&self, repo: &str, _token: Option<String>) -> FakeGitHub {
        let mut github = FakeGitHub::new().with_repo(repo);
        github.set_pr(1, self.github);
        github
    }
}

// ---- 07-4: the Red start survives losing the light ----

#[test]
fn s_alert_07_4_red_start_survives() {
    // The same stall still goes on.
    let p = Project::new();
    let main = p.board();
    p.tick_at(AT_3);
    p.assert_in_step("first");
    assert_eq!(p.red_since("T-1").as_deref(), Some(AT_3));
    fs::write(p.files().board, &main).unwrap();
    p.tick_at(AT_3_30);
    let card = p.card(0);
    assert_eq!(
        (&card["light"], &card["updatedAt"]),
        (&json!("Red"), &json!(AT_3_30))
    );
    assert_eq!(card["notes"].as_array().unwrap().len(), 1);
    let note = card["history"][0]["note"].as_str().unwrap();
    assert!(note.ends_with(&format!("; progress-at={STALE}")), "{note}");
    assert_eq!(p.red_since("T-1").as_deref(), Some(AT_3));
    assert_eq!(p.marks()["written"].as_array().unwrap().len(), 2);

    // GitHub cannot be read.
    let p = Project::new();
    p.write_board(vec![with_pr("T-1")]);
    let main = p.board();
    p.tick_at(AT_3);
    fs::write(p.files().board, &main).unwrap();
    let mut offline = Fake::at(AT_3_30);
    offline.github = FakeScenario::Unavailable;
    assert_eq!(p.tick(&offline).0, 3);
    assert_eq!(p.board(), main);
    assert_eq!(p.red_since("T-1").as_deref(), Some(AT_3));

    // Updated on main since then.
    let p = Project::new();
    p.tick_at(AT_3);
    p.write_board(vec![item("T-1", "2026-01-06T03:10:00Z")]);
    let main = p.board();
    p.tick_at(AT_3_30);
    assert_eq!(p.board(), main);
    assert_eq!(p.red_since("T-1"), None);
}

#[test]
fn s_alert_07_4_red_on_main_first_seen() {
    let p = Project::new();
    p.write_board(vec![
        with("T-1", STALE, "light", json!("Red")),
        with("OLD", "2026-01-04T00:00:00Z", "light", json!("Red")),
    ]);
    let main = p.board();
    for now in [AT_3, AT_3_30, AT_9] {
        p.tick_at(now);
        assert_eq!(p.red_since("T-1").as_deref(), Some(AT_3), "{now}");
    }
    assert_eq!(p.red_since("OLD"), None, "before the baseline");
    assert_eq!(p.board(), main);
    assert_eq!(p.marks()["written"], json!([]), "the monitor wrote nothing");
}

/// A card that is Yellow first is Red from the moment it is set to Red.
#[test]
fn s_alert_07_4_yellow_is_not_a_red_start() {
    let p = Project::new();
    p.write_board(vec![item("T-1", "2026-01-06T00:30:00Z")]);
    p.tick_at(AT_3);
    assert_eq!(p.card(0)["light"], "Yellow");
    assert_eq!(p.red_since("T-1"), None);
    p.tick_at(AT_9);
    assert_eq!(p.card(0)["light"], "Red");
    assert_eq!(p.red_since("T-1").as_deref(), Some(AT_9));
    let written = p.marks()["written"].clone();
    let lights: Vec<_> = written
        .as_array()
        .unwrap()
        .iter()
        .map(|m| &m["light"])
        .collect();
    assert_eq!(lights, ["Yellow", "Red"]);
}

/// The same time on the board and in the memory, though the clock moves on.
#[test]
fn s_alert_07_4_one_time_for_board_and_memory() {
    let p = Project::new();
    let mut fake = Fake::at(AT_3);
    fake.clock = Rc::new(Moving(AtomicUsize::new(0)));
    let (code, text) = p.tick(&fake);
    assert_eq!(code, 0, "{text}");
    p.assert_in_step("moving clock");
}

// ---- 07-4: killed in between ----

const KILL_AT: &str = "ALERT_MARKS_TEST_KILL_AT";
const KILL_ROOT: &str = "ALERT_MARKS_TEST_ROOT";
const KILLED: i32 = 99;
const STEPS: [Step; 4] = [
    Step::Staged,
    Step::BeforeWrite,
    Step::AfterWrite,
    Step::Committed,
];

/// Not a test of its own: the process that [`killed_at`] starts, which ends in the
/// middle of a run. Does nothing when it is run with the others.
#[test]
fn process_that_is_killed() {
    let (Ok(step), Ok(root)) = (std::env::var(KILL_AT), std::env::var(KILL_ROOT)) else {
        return;
    };
    let step = *STEPS.iter().find(|s| format!("{s:?}") == step).unwrap();
    // `Project` would remove the folder; this one belongs to the test.
    let p = std::mem::ManuallyDrop::new(Project(root.into()));
    let (board, before) = (p.files().board, p.board());
    let fake = Fake::at(AT_3).on(step, move || {
        // The clock is also asked before the commit.
        if step != Step::Committed || fs::read(&board).unwrap() != before {
            std::process::exit(KILLED);
        }
    });
    p.tick(&fake);
}

fn killed_at(p: &Project, step: Step) {
    let done = Command::new(std::env::current_exe().unwrap())
        .args(["process_that_is_killed", "--exact", "--nocapture"])
        .env(KILL_AT, format!("{step:?}"))
        .env(KILL_ROOT, &p.0)
        .output()
        .unwrap();
    assert_eq!(done.status.code(), Some(KILLED), "{step:?}: {done:?}");
}

#[test]
fn s_alert_07_4_killed_at_each_step() {
    for step in STEPS {
        let p = Project::new();
        let (main, empty) = (p.board(), p.memory());
        killed_at(&p, step);
        // Killed where it should be.
        let (was_written, pending) = (p.board() != main, p.marks()["pending"] != json!([]));
        let expected = match step {
            Step::Staged => (false, false),
            Step::BeforeWrite => (false, true),
            Step::AfterWrite => (true, true),
            Step::Committed => (true, false),
        };
        assert_eq!((was_written, pending), expected, "{step:?}");
        assert_eq!(p.memory() == empty, step == Step::Staged, "{step:?}");

        let (code, text) = p.launch("tick");
        assert_eq!(code, Some(0), "{step:?}: {text}");
        p.assert_in_step(&format!("{step:?}"));
        let first_write = p.card(0)["updatedAt"] == AT_3;
        assert_eq!(first_write, was_written, "{step:?}");
        let (board, memory) = (p.board(), p.memory());
        assert_eq!(p.launch("tick").0, Some(0));
        assert_eq!(
            (p.board(), p.memory()),
            (board, memory),
            "{step:?}: settled"
        );
    }
}

/// `origin/main` gets another board while the interrupted write is still open. Putting
/// the board back and updating (07-7) comes with T23.
#[test]
fn s_alert_07_4_killed_and_board_out_of_date() {
    let p = Project::new();
    killed_at(&p, Step::AfterWrite);
    let marked = p.board();
    let other = p.0.join("tools/other");
    let origin = p.0.join(".git/origin.git");
    common::git(
        &p.0,
        &[
            "clone",
            "-q",
            origin.to_str().unwrap(),
            other.to_str().unwrap(),
        ],
    );
    // T-1 is as it was: were it gone from main, its Red start would be forgotten.
    let newer = json!({ "items": [item("T-1", STALE), item("T-2", STALE)] });
    fs::write(other.join("docs/board.json"), newer.to_string()).unwrap();
    common::git(&other, &["commit", "-q", "-a", "-m", "new board"]);
    common::git(&other, &["push", "-q", "origin", "main"]);
    let (code, text) = p.launch("tick");
    assert_eq!(code, Some(6), "{text}");
    assert_eq!(p.board(), marked);
    p.assert_in_step("out of date");
    assert_eq!(p.red_since("T-1").as_deref(), Some(AT_3));
}

/// Finished before the folder is checked, and the check still decides about the run.
#[test]
fn s_alert_07_4_recovery_does_not_get_around_the_folder_check() {
    let p = Project::new();
    killed_at(&p, Step::AfterWrite);
    let marked = p.board();
    common::git(&p.0, &["symbolic-ref", "HEAD", "refs/heads/other"]);
    let (code, text) = p.launch("tick");
    assert_eq!(code, Some(5), "{text}");
    assert_eq!(p.board(), marked);
    p.assert_in_step("another branch");

    // Changed only after the check: neither the board nor the memory is written.
    let p = Project::new();
    let (main, empty) = (p.board(), p.memory());
    let root = p.0.clone();
    let fake = Fake::at(AT_3).on(Step::Staged, move || {
        common::git(&root, &["symbolic-ref", "HEAD", "refs/heads/other"]);
    });
    let (code, text) = p.tick(&fake);
    assert_eq!(code, 5, "{text}");
    assert_eq!((p.board(), p.memory()), (main, empty));
}

/// The light that was written may be gone again, or the board be changed by others.
#[test]
fn s_alert_07_4_only_what_is_on_the_board_is_kept() {
    // Put back before the next run: as if it had not been written.
    let p = Project::new();
    let main = p.board();
    killed_at(&p, Step::AfterWrite);
    fs::write(p.files().board, &main).unwrap();
    p.tick_at(AT_3_30);
    p.assert_in_step("put back");
    assert_eq!(p.red_since("T-1").as_deref(), Some(AT_3_30));

    // The same words by somebody else are not the monitor's.
    let p = Project::new();
    killed_at(&p, Step::BeforeWrite);
    let mark = p.marks()["pending"][0].clone();
    let note = json!([{ "at": AT_3, "by": "AIAD", "text": mark["notes"][0] }]);
    p.write_board(vec![with("T-1", STALE, "notes", note)]);
    p.tick_at(AT_3_30);
    assert_eq!(p.red_since("T-1").as_deref(), Some(AT_3_30));
    assert_eq!(p.marks()["written"].as_array().unwrap().len(), 1);

    // Somebody took the light away afterwards: it was the monitor's nevertheless.
    let p = Project::new();
    killed_at(&p, Step::AfterWrite);
    let mut card = p.card(0);
    card["light"] = json!("Green");
    p.write_board(vec![card]);
    p.tick_at(AT_3_30);
    assert_eq!(p.red_since("T-1").as_deref(), Some(AT_3));
    assert_eq!(p.marks()["written"].as_array().unwrap().len(), 2);
}

/// Without a readable board nobody can tell what was written: nothing is dropped.
#[test]
fn s_alert_07_4_unreadable_board_keeps_the_interrupted_write() {
    let p = Project::new();
    killed_at(&p, Step::AfterWrite);
    let (marked, open) = (p.board(), p.memory());
    for damaged in [&b""[..], b"{", b"{}"] {
        fs::write(p.files().board, damaged).unwrap();
        let (code, text) = p.launch("tick");
        assert_eq!(code, Some(2), "{text}");
        assert!(text.contains("the board cannot be read"), "{text}");
        assert_eq!(p.memory(), open);
        assert_eq!(p.board(), damaged);
    }
    fs::write(p.files().board, marked).unwrap();
    assert_eq!(p.launch("tick").0, Some(0));
    p.assert_in_step("readable again");
}

/// Somebody saves the board at the last moment: the tick starts over once.
#[test]
fn s_alert_07_4_a_conflict_leaves_no_trace() {
    let p = Project::new();
    let board = p.files().board;
    let fake = Fake::at(AT_3).on(Step::BeforeWrite, move || {
        let text = fs::read_to_string(&board).unwrap();
        if !text.contains("T-2") {
            let more = text.replace("\"T-1\"", "\"T-1\", \"comment\": \"T-2\"");
            fs::write(&board, more).unwrap();
        }
    });
    let (code, text) = p.tick(&fake);
    assert_eq!(code, 0, "{text}");
    assert_eq!(p.card(0)["comment"], "T-2");
    p.assert_in_step("conflict");

    // Never quiet: nothing written, nothing remembered as written.
    let p = Project::new();
    let board = p.files().board;
    let fake = Fake::at(AT_3).on(Step::BeforeWrite, move || {
        let text = fs::read_to_string(&board).unwrap();
        fs::write(&board, text + "\n").unwrap();
    });
    assert_eq!(p.tick(&fake).0, 2);
    let marks = p.marks();
    for key in ["pending", "written", "redStarts"] {
        assert_eq!(marks[key], json!([]), "{key}");
    }
}

/// A card the board refuses is not remembered as written.
#[test]
fn s_alert_07_4_a_refused_card_is_not_remembered() {
    let p = Project::new();
    let full: Vec<Value> = (0..100)
        .map(|n| json!({ "at": STALE, "by": "AIAD", "text": format!("{n}") }))
        .collect();
    let twice = item("TWICE", STALE);
    p.write_board(vec![
        item("T-1", STALE),
        with("FULL", STALE, "notes", json!(full)),
        twice.clone(),
        twice,
    ]);
    let (code, text) = p.tick(&Fake::at(AT_3));
    assert_eq!(code, 2, "{text}");
    p.assert_in_step("others refused");
    for id in ["FULL", "TWICE"] {
        assert_eq!(p.red_since(id), None, "{id}");
    }
}

// ---- 07-5: a new stall is a new event ----

#[test]
fn s_alert_07_5_new_stall_new_start() {
    let progressed = "2026-01-06T03:10:00Z";
    // Progress, then stalled again; once seen in between and once not.
    for seen in [true, false] {
        let p = Project::new();
        p.tick_at(AT_3);
        p.write_board(vec![item("T-1", progressed)]);
        if seen {
            p.tick_at(AT_3_30);
            assert_eq!(p.red_since("T-1"), None);
        }
        p.tick_at(AT_9);
        assert_eq!(p.card(0)["light"], "Red");
        assert_eq!(p.red_since("T-1").as_deref(), Some(AT_9), "{seen}");
    }

    // Another status, with the same time.
    let p = Project::new();
    p.tick_at(AT_3);
    p.write_board(vec![with("T-1", STALE, "status", json!("In Review"))]);
    p.tick_at(AT_9);
    assert_eq!(p.card(0)["light"], "Red");
    assert_eq!(p.red_since("T-1").as_deref(), Some(AT_9));

    // Gone from the board and back.
    let p = Project::new();
    let main = p.board();
    p.tick_at(AT_3);
    p.write_board(vec![item("T-2", AT_3)]);
    p.tick_at(AT_3_30);
    assert_eq!(p.red_since("T-1"), None);
    fs::write(p.files().board, main).unwrap();
    p.tick_at(AT_9);
    assert_eq!(p.red_since("T-1").as_deref(), Some(AT_9));
}

/// Not Red any more by this tick's own judgement; the same instant written another way
/// is no progress.
#[test]
fn s_alert_07_5_leaving_red_ends_the_stall() {
    let p = Project::new();
    p.write_board(vec![with_pr("T-1")]);
    let main = p.board();
    p.tick_at(AT_3);
    fs::write(p.files().board, &main).unwrap();
    let mut running = Fake::at(AT_3_30);
    running.github = FakeScenario::Running;
    assert_eq!(p.tick(&running).0, 0);
    assert_eq!(p.card(0)["light"], "Yellow");
    assert_eq!(p.red_since("T-1"), None);

    let p = Project::new();
    p.tick_at(AT_3);
    p.write_board(vec![item("T-1", "2026-01-06T04:00:00+08:00")]);
    p.tick_at(AT_9);
    assert_eq!(p.red_since("T-1").as_deref(), Some(AT_3));
}

// ---- 07-6: no usable memory, no run ----

#[test]
fn s_alert_07_6_unusable_memory_stops() {
    let good = Project::new();
    good.tick_at(AT_3);
    let good = String::from_utf8(good.memory()).unwrap();
    let change = |from: &str, to: &str| {
        let changed = good.replacen(from, to, 1);
        assert_ne!(changed, good, "{from}");
        changed.into_bytes()
    };
    let unreadable = "not readable";
    let rows: [(&str, Option<Vec<u8>>, &str); 15] = [
        ("missing", None, "is missing"),
        ("empty", Some(vec![]), unreadable),
        ("damaged", Some(b"damaged".to_vec()), unreadable),
        (
            "cut off",
            Some(good.as_bytes()[..good.len() / 2].to_vec()),
            unreadable,
        ),
        ("not text", Some(vec![0xff, 0xfe, 0]), unreadable),
        (
            "newer",
            Some(change("\"version\": 1", "\"version\": 2")),
            "unknown format",
        ),
        (
            "no version",
            Some(change("\"version\": 1", "\"v\": 1")),
            "unknown format",
        ),
        (
            "version as text",
            Some(change("\"version\": 1", "\"version\": \"1\"")),
            "unknown format",
        ),
        (
            "repeated key",
            Some(change("\"events\": [],", "\"events\": [], \"events\": [],")),
            unreadable,
        ),
        (
            "repeated key inside",
            Some(change(
                "\"since\":",
                "\"since\": \"2026-01-01T00:00:00Z\", \"since\":",
            )),
            unreadable,
        ),
        (
            "unknown key",
            Some(change("\"events\": [],", "\"events\": [], \"x\": 1,")),
            unreadable,
        ),
        (
            "missing key",
            Some(change("\"events\": [],", "")),
            unreadable,
        ),
        (
            "impossible time",
            Some(change(AT_3, "2026-13-06T03:00:00Z")),
            unreadable,
        ),
        (
            "impossible light",
            Some(change("\"light\": \"Red\"", "\"light\": \"Blue\"")),
            unreadable,
        ),
        (
            "wrong kind",
            Some(change("\"pending\": []", "\"pending\": {}")),
            unreadable,
        ),
    ];
    for mode in ["write", "observe"] {
        for (problem, content, named) in &rows {
            let p = Project::new();
            p.set_mode(mode);
            match content {
                None => fs::remove_file(p.files().marks).unwrap(),
                Some(bytes) => fs::write(p.files().marks, bytes).unwrap(),
            }
            let board = p.board();
            let (code, text) = p.tick(&Fake::at(AT_3));
            assert_eq!(code, 1, "{mode}, {problem}: {text}");
            for part in ["marks.json", named, "enable"] {
                assert!(text.contains(part), "{problem}, {part}: {text}");
            }
            assert_eq!(p.reason(), "marks.json is not usable", "{problem}");
            assert_eq!(p.board(), board, "{problem}");
            assert_eq!(fs::read(p.files().marks).ok(), *content, "{problem}");
            assert!(!p.files().observed.exists() && !p.files().state.exists());
        }
    }
}

/// Switched on without `marks.json`: the real program stops and says what to do.
#[test]
fn s_alert_07_6_missing_memory_tells_what_to_do() {
    let p = Project::new();
    fs::remove_file(p.files().marks).unwrap();
    let board = p.board();
    let (code, text) = p.launch("tick");
    assert_eq!(code, Some(1), "{text}");
    for part in [
        "marks.json is missing although the monitor is on",
        "Put it back",
        "alert-monitor enable",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
    assert_eq!(p.board(), board);
    assert!(!p.files().marks.exists());
    // What it says works, and the baseline stays.
    let baseline = fs::read(p.files().baseline).unwrap();
    let (code, text) = p.launch("enable");
    assert_eq!(code, Some(0), "{text}");
    assert!(text.contains("marks.json"), "{text}");
    assert_eq!(fs::read(p.files().baseline).unwrap(), baseline);
    assert_eq!(p.launch("tick").0, Some(0));
    p.assert_in_step("after enable");
}

#[test]
fn s_alert_07_6_enable_creates_once() {
    let p = Project::new();
    let files = p.files();
    // First time: no baseline, no memory, switched off.
    assert_eq!(p.launch("disable").0, Some(0));
    fs::remove_file(&files.baseline).unwrap();
    fs::remove_file(&files.marks).unwrap();
    assert_eq!(p.launch("enable").0, Some(0));
    let marks = p.marks();
    assert_eq!(marks["version"], 1);
    for key in ["pending", "written", "redStarts", "events", "fixCards"] {
        assert_eq!(marks[key], json!([]), "{key}");
    }

    // Used, then enabled again and turned off and on: kept as it is.
    fs::write(
        &files.baseline,
        json!({ "enabledAt": BASELINE }).to_string(),
    )
    .unwrap();
    p.tick_at(AT_3);
    let used = p.memory();
    assert_eq!(p.launch("enable").0, Some(0));
    assert_eq!(p.memory(), used);
    assert_eq!(p.launch("disable").0, Some(0));
    assert_eq!(p.launch("tick").0, Some(0));
    assert_eq!(p.launch("enable").0, Some(0));
    assert_eq!(p.memory(), used);

    // Damaged: refused, nothing changed, on or off.
    for on in [true, false] {
        if !on {
            assert_eq!(p.launch("disable").0, Some(0));
        }
        for bad in ["", "damaged", "{\"version\":2}"] {
            fs::write(&files.marks, bad).unwrap();
            let before = (
                fs::read(&files.config).unwrap(),
                fs::read(&files.baseline).unwrap(),
            );
            let (code, text) = p.launch("enable");
            assert_eq!(code, Some(1), "{bad:?}: {text}");
            assert!(text.contains("marks.json"), "{text}");
            let after = (
                fs::read(&files.config).unwrap(),
                fs::read(&files.baseline).unwrap(),
            );
            assert_eq!(after, before);
            assert_eq!(p.memory(), bad.as_bytes());
        }
    }
}

/// Off and on again takes a new baseline: the stalled card is not judged any more, and
/// what is known about it is kept until it makes progress.
#[test]
fn s_alert_07_6_off_and_on_keeps_the_memory() {
    let p = Project::new();
    let main = p.board();
    p.tick_at(AT_3);
    // As `disable` and `enable` leave it.
    let baseline = json!({ "enabledAt": AT_3_30 }).to_string();
    fs::write(p.files().baseline, baseline).unwrap();
    let used = p.memory();
    p.tick_at(AT_3_30);
    assert_eq!(p.memory(), used);
    fs::write(p.files().board, &main).unwrap();
    p.tick_at(AT_9);
    assert_eq!((p.board(), p.memory()), (main, used));
    p.write_board(vec![item("T-1", "2026-01-06T04:00:00Z")]);
    p.tick_at(AT_9);
    assert_eq!(p.red_since("T-1").as_deref(), Some(AT_9));
}

#[test]
fn s_alert_07_6_no_intent_no_write() {
    // It cannot be noted: the board is not written.
    let p = Project::new();
    let (main, empty) = (p.board(), p.memory());
    let blocked = p.block_memory();
    let (code, text) = p.tick(&Fake::at(AT_3));
    assert_eq!(code, 2, "{text}");
    assert!(text.contains("marks.json cannot be written"), "{text}");
    assert_eq!(p.reason(), "marks.json could not be written");
    assert_eq!((p.board(), p.memory()), (main, empty));
    fs::remove_dir(blocked).unwrap();
    p.tick_at(AT_3_30);
    p.assert_in_step("noted later");

    // The board is written, but that cannot be noted: the next run does.
    let p = std::rc::Rc::new(Project::new());
    let inner = p.clone();
    let blocked = Rc::new(std::cell::RefCell::new(None));
    let made = blocked.clone();
    let fake = Fake::at(AT_3).on(Step::AfterWrite, move || {
        *made.borrow_mut() = Some(inner.block_memory());
    });
    let (code, text) = p.tick(&fake);
    assert_eq!(code, 2, "{text}");
    assert_eq!(p.reason(), "marks.json could not be written");
    assert_eq!(p.card(0)["light"], "Red");
    assert_eq!(p.marks()["pending"].as_array().unwrap().len(), 1);
    // Still not possible: said again, and nothing is judged.
    let open = p.memory();
    let (code, text) = p.tick(&Fake::at(AT_3_30));
    assert_eq!(code, 2, "{text}");
    assert!(text.contains("marks.json cannot be written"), "{text}");
    assert_eq!(p.memory(), open);
    fs::remove_dir(blocked.take().unwrap()).unwrap();
    p.tick_at(AT_3_30);
    p.assert_in_step("noted by the next run");
    assert_eq!(p.red_since("T-1").as_deref(), Some(AT_3));
}

// ---- the check is a success only when all of it is saved ----

/// Since when a card has been Red could not be saved: the last success stays where it
/// was, and the next run notes it.
#[test]
fn s_alert_07_6_unsaved_red_start_is_no_success() {
    for was_successful in [false, true] {
        let p = Project::new();
        if was_successful {
            p.write_board(vec![item("T-1", AT_3)]);
            p.tick_at(AT_3);
            assert_eq!(p.state().unwrap()["lastSuccessTick"], AT_3);
        }
        p.write_board(vec![with("T-1", STALE, "light", json!("Red"))]);
        let (state, board, memory) = (p.state(), p.board(), p.memory());
        let blocked = p.block_memory();
        let (code, text) = p.tick(&Fake::at(AT_3_30));
        assert_eq!(code, 2, "{text}");
        assert!(text.contains("marks.json cannot be written"), "{text}");
        assert_eq!(p.reason(), "marks.json could not be written");
        assert_eq!(p.state(), state, "not a success");
        assert_eq!((p.board(), p.memory()), (board, memory));
        fs::remove_dir(blocked).unwrap();
        p.tick_at(AT_9);
        assert_eq!(p.red_since("T-1").as_deref(), Some(AT_9));
        assert_eq!(p.state().unwrap()["lastSuccessTick"], AT_9);
    }

    // Without GitHub it is not recorded as degraded either; saved, it is.
    let p = Project::new();
    let red = with("T-1", STALE, "light", json!("Red"));
    p.write_board(vec![red, with_pr("T-2")]);
    let mut offline = Fake::at(AT_3);
    offline.github = FakeScenario::Unavailable;
    let blocked = p.block_memory();
    assert_eq!(p.tick(&offline).0, 2);
    assert_eq!(p.state(), None);
    fs::remove_dir(blocked).unwrap();
    assert_eq!(p.tick(&offline).0, 3);
    let state = p.state().unwrap();
    assert_eq!(state["degraded"]["at"], AT_3, "{state}");
    assert_eq!(state["lastSuccessTick"], Value::Null);
}

/// What this run wrote to the board is neither lost nor written again.
#[test]
fn s_alert_07_6_unsaved_red_start_keeps_what_was_written() {
    let p = Project::new();
    let red = with("T-2", STALE, "light", json!("Red"));
    p.write_board(vec![item("T-1", STALE), red]);
    let (fake, blocked) = blocked_after_commit(&p, Fake::at(AT_3));
    let (code, text) = p.tick(&fake);
    assert_eq!(code, 2, "{text}");
    assert_eq!(p.reason(), "marks.json could not be written");
    assert_eq!(p.state(), None);
    p.assert_in_step("written and noted");
    assert_eq!(p.red_since("T-2"), None);
    let board = p.board();
    fs::remove_dir(blocked).unwrap();
    p.tick_at(AT_3_30);
    p.assert_in_step("next run");
    assert_eq!(p.board(), board);
    assert_eq!(p.red_since("T-1").as_deref(), Some(AT_3));
    assert_eq!(p.red_since("T-2").as_deref(), Some(AT_3_30));
    assert_eq!(p.state().unwrap()["lastSuccessTick"], AT_3_30);
}

/// Setting a card to Yellow ends its Red start together with that write, so a failure
/// afterwards, or an interruption, cannot leave the old one for the next Red.
#[test]
fn s_alert_07_5_yellow_ends_the_red_start_at_once() {
    let p = Project::new();
    p.write_board(vec![
        with_pr("T-1"),
        with("T-2", STALE, "light", json!("Red")),
    ]);
    let main = p.board();
    p.tick_at(AT_3);
    assert_eq!(p.red_since("T-1").as_deref(), Some(AT_3));
    // T-2 made progress: something to save after the write.
    let mut cards = serde_json::from_slice::<Value>(&main).unwrap()["items"].clone();
    cards[1]["updatedAt"] = json!("2026-01-06T03:10:00Z");
    p.write_board(cards.as_array().unwrap().clone());
    let mut running = Fake::at(AT_3_30);
    running.github = FakeScenario::Running;
    let (running, blocked) = blocked_after_commit(&p, running);
    let (code, text) = p.tick(&running);
    assert_eq!(code, 2, "{text}");
    assert_eq!(p.card(0)["light"], "Yellow");
    assert_eq!(p.red_since("T-1"), None);
    assert_eq!(p.red_since("T-2").as_deref(), Some(AT_3), "not saved");
    fs::remove_dir(blocked).unwrap();
    p.tick_at(AT_9);
    assert_eq!(p.card(0)["light"], "Red");
    assert_eq!(p.red_since("T-1").as_deref(), Some(AT_9));
}

// ---- what a killed run leaves in the folder ----

/// Number of a process that has ended.
fn ended_pid() -> u32 {
    let mut child = Command::new("cmd").args(["/c", "exit"]).spawn().unwrap();
    let pid = child.id();
    child.wait().unwrap();
    pid
}

#[test]
fn should_remove_own_temporary_file_of_an_ended_process() {
    let p = Project::new();
    let own = p.files().marks.parent().unwrap().to_path_buf();
    let (gone, other) = (ended_pid(), ended_pid());
    let running = std::process::id();
    let left = own.join(format!("marks.json.{gone}.tmp"));
    fs::write(&left, "cut o").unwrap();
    // Ended too, but Windows still knows it: this test holds a handle to it.
    let mut held = Command::new("cmd").args(["/c", "exit"]).spawn().unwrap();
    held.wait().unwrap();
    let left_held = own.join(format!("marks.json.{}.tmp", held.id()));
    fs::write(&left_held, "").unwrap();
    let kept = [
        own.join(format!("marks.json.{running}.tmp")),
        own.join(format!("config.json.{gone}.tmp")),
        own.join(format!("marks.json.{gone}.tmp.bak")),
        own.join(format!("marks.json.0{gone}.tmp")),
        own.join(format!("my-marks.json.{gone}.tmp")),
        own.join("marks.json..tmp"),
        own.join("marks.json.0.tmp"),
        own.join("marks.json.+4.tmp"),
        own.join("marks.json.copy.tmp"),
        own.join("marks.json.tmp"),
        p.0.join(format!("docs/marks.json.{gone}.tmp")),
        p.0.join(format!("marks.json.{gone}.tmp")),
    ];
    for path in &kept {
        fs::write(path, "keep").unwrap();
    }
    let folder = own.join(format!(
        "marks.json.{}.tmp",
        if other == gone { 4_000_000_000 } else { other }
    ));
    fs::create_dir(&folder).unwrap();

    // The file may be all there is of a memory that cannot be used.
    let memory = p.memory();
    fs::write(p.files().marks, "damaged").unwrap();
    assert_eq!(p.launch("tick").0, Some(1));
    assert!(left.exists(), "unusable memory");
    fs::write(p.files().marks, &memory).unwrap();
    // Observing changes only its own files.
    p.set_mode("observe");
    assert_eq!(p.launch("tick").0, Some(0));
    assert!(left.exists(), "observe");
    // Another run is still working.
    p.set_mode("write");
    let lock = InstanceLock::acquire(&p.files().lock).unwrap();
    assert_eq!(p.launch("tick").0, Some(4));
    assert!(left.exists(), "locked");
    drop(lock);

    let (code, text) = p.launch("tick");
    assert_eq!(code, Some(0), "{text}");
    assert!(!left.exists(), "left behind");
    assert!(!left_held.exists(), "left behind, still known");
    drop(held);
    assert!(!text.contains("could not remove"), "{text}");
    for path in &kept {
        assert_eq!(fs::read(path).unwrap(), b"keep", "{}", path.display());
    }
    assert!(folder.is_dir());
}

/// It cannot be removed: said, and the check goes on.
#[test]
fn should_go_on_when_a_temporary_file_cannot_be_removed() {
    use std::os::windows::fs::OpenOptionsExt;
    let p = Project::new();
    let left = p
        .files()
        .marks
        .with_file_name(format!("marks.json.{}.tmp", ended_pid()));
    let open = fs::File::options()
        .write(true)
        .create(true)
        .truncate(true)
        .share_mode(0)
        .open(&left)
        .unwrap();
    let (code, text) = p.launch("tick");
    assert_eq!(code, Some(0), "{text}");
    assert!(
        text.contains("warning: could not remove marks.json."),
        "{text}"
    );
    p.assert_in_step("not removed");
    drop(open);
}

// ---- each part of the comparisons on its own ----

/// One part of an interrupted write on the board is enough, but only the monitor's own,
/// on that card, with that time.
#[test]
fn should_recognize_an_interrupted_write_by_any_one_part() {
    let p = Project::new();
    killed_at(&p, Step::AfterWrite);
    let (card, open) = (p.card(0), Memory::load(&p.files().marks).unwrap());
    let is_known = |card: &Value| {
        p.write_board(vec![item("T-0", STALE), card.clone()]);
        let recovered = open.recovered(&p.files().board).unwrap();
        assert_eq!(
            recovered.written().is_empty(),
            recovered.red_since("T-1").is_none()
        );
        !recovered.written().is_empty()
    };
    let bare = item("T-1", STALE);
    assert!(!is_known(&bare), "nothing of it");
    let light: &[&str] = &["light", "lightReason", "updatedAt"];
    for part in [light, &["history"], &["notes"]] {
        let mut only = bare.clone();
        for key in part {
            only[*key] = card[*key].clone();
        }
        assert!(is_known(&only), "only {part:?}");
        let mut elsewhere = only.clone();
        elsewhere["id"] = json!("T-2");
        assert!(!is_known(&elsewhere), "{part:?} of another card");
        // Another time, with everything else the same.
        let text = only.to_string();
        let later = text.replace(AT_3, AT_3_30);
        assert_ne!(later, text);
        assert!(
            !is_known(&serde_json::from_str(&later).unwrap()),
            "{part:?} at another time"
        );
    }
    // Only the time.
    assert!(
        !is_known(&with("T-1", AT_3, "comment", json!(""))),
        "only the time"
    );
    let wrong = [
        ("light", "light", json!("Yellow")),
        ("light", "lightReason", json!("another")),
        ("history", "by", json!("AIAD")),
        ("history", "note", json!("another")),
        ("notes", "by", json!("AIAD")),
        ("notes", "text", json!("another")),
    ];
    for (part, key, value) in wrong {
        let mut only = bare.clone();
        if part == "light" {
            for key in light {
                only[*key] = card[*key].clone();
            }
            only[key] = value;
        } else {
            only[part] = card[part].clone();
            only[part][0][key] = value;
        }
        assert!(!is_known(&only), "{part} with another {key}");
    }
}

/// Two Red starts of one card: which one is right cannot be told.
#[test]
fn s_alert_07_6_repeated_red_start_is_unusable() {
    let p = Project::new();
    p.tick_at(AT_3);
    let good = p.marks();
    for key in ["same", "since", "progressAt", "status"] {
        let mut marks = good.clone();
        let mut again = marks["redStarts"][0].clone();
        match key {
            "status" => again[key] = json!("In Review"),
            "same" => {}
            _ => again[key] = json!(AT_3_30),
        }
        let starts = marks["redStarts"].as_array_mut().unwrap();
        starts.push(again);
        let bad = marks.to_string();
        fs::write(p.files().marks, &bad).unwrap();
        let board = p.board();
        let (code, text) = p.tick(&Fake::at(AT_3_30));
        assert_eq!(code, 1, "{key}: {text}");
        assert!(text.contains("not readable"), "{key}: {text}");
        assert_eq!((p.board(), p.memory()), (board, bad.into_bytes()), "{key}");
    }
    // Those of two cards are fine.
    let mut marks = good;
    let mut other = marks["redStarts"][0].clone();
    other["cardId"] = json!("T-2");
    marks["redStarts"].as_array_mut().unwrap().push(other);
    fs::write(p.files().marks, marks.to_string()).unwrap();
    p.tick_at(AT_3_30);
}

/// A card the check could not judge keeps its Red start; one that was judged and has no
/// light to be set loses it, and so does one only its age made Red.
#[test]
fn s_alert_07_5_only_a_judgement_ends_the_red_start() {
    let p = Project::new();
    let in_review = || with("T-2", STALE, "status", json!("In Review"));
    p.write_board(vec![item("T-1", STALE), in_review()]);
    p.tick_at(AT_3);
    assert_eq!(p.red_since("T-2").as_deref(), Some(AT_3));
    let config = fs::read_to_string(p.files().config).unwrap();
    // Far below longer thresholds there is no verdict.
    let longer = |status: &str| {
        let mut config: Value = serde_json::from_str(&config).unwrap();
        let limits = &mut config["thresholds"][status];
        assert!(limits.is_object(), "{status}");
        *limits = json!({ "warn_minutes": 8000, "severe_minutes": 9000 });
        fs::write(p.files().config, config.to_string()).unwrap();
    };
    longer("review_qa");
    // T-1 is skipped: its pull request is not one of this repository.
    let url = "https://github.com/other/name/pull/1";
    let skipped = with("T-1", STALE, "prUrl", json!(url));
    p.write_board(vec![skipped, in_review()]);
    let (code, text) = p.tick(&Fake::at(AT_3_30));
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("skipped T-1"), "{text}");
    assert_eq!(p.card(0)["light"], "Green");
    assert_eq!(p.red_since("T-1").as_deref(), Some(AT_3), "skipped");
    assert_eq!(p.red_since("T-2"), None, "judged");
    // T-1 is judged as well.
    longer("in_progress");
    p.write_board(vec![item("T-1", STALE)]);
    p.tick_at(AT_9);
    assert_eq!(p.card(0)["light"], "Green");
    assert_eq!(p.red_since("T-1"), None);
    fs::write(p.files().config, config).unwrap();
    p.tick_at("2026-01-06T10:00:00Z");
    assert_eq!(p.red_since("T-1").as_deref(), Some("2026-01-06T10:00:00Z"));
}

// ---- observe mode, and what later tasks rely on ----

#[test]
fn s_alert_07_6_observe_does_not_change_the_memory() {
    // Nothing remembered, cards that would be marked or are Red already.
    let p = Project::new();
    p.set_mode("observe");
    p.write_board(vec![
        item("T-1", STALE),
        with("T-2", STALE, "light", json!("Red")),
    ]);
    let (main, empty) = (p.board(), p.memory());
    p.tick_at(AT_3);
    assert!(p.files().observed.exists());
    assert_eq!((p.board(), p.memory()), (main, empty));

    // A Red start of a card that made progress, and an interrupted write.
    for step in [Step::Committed, Step::AfterWrite] {
        let p = Project::new();
        killed_at(&p, step);
        p.set_mode("observe");
        let memory = p.memory();
        p.tick_at(AT_3_30);
        p.write_board(vec![item("T-1", "2026-01-06T03:10:00Z")]);
        p.tick_at(AT_9);
        assert_eq!(p.memory(), memory, "{step:?}");
    }
}

/// `board restore` (T23) asks before it changes anything; a dry run saves nothing.
#[test]
fn should_recover_in_memory_without_saving() {
    let p = Project::new();
    killed_at(&p, Step::AfterWrite);
    let open = p.memory();
    let memory = Memory::load(&p.files().marks).unwrap();
    assert!(memory.written().is_empty());
    let recovered = memory.recovered(&p.files().board).unwrap();
    assert_eq!(recovered.red_since("T-1"), Some(AT_3));
    assert_eq!(recovered.written()[0].card_id, "T-1");
    assert_eq!(p.memory(), open);
}

/// Entries of later tasks are carried along.
#[test]
fn should_keep_events_and_fix_cards() {
    let p = Project::new();
    let mut marks = p.marks();
    marks["events"] = json!([{ "key": "T-1|1" }]);
    marks["fixCards"] = json!([{ "pr": 7, "commit": "abc", "id": "FIX-1" }]);
    fs::write(p.files().marks, marks.to_string()).unwrap();
    p.tick_at(AT_3);
    p.assert_in_step("with entries");
    let after = p.marks();
    assert_eq!(
        (&after["events"], &after["fixCards"]),
        (&marks["events"], &marks["fixCards"])
    );
}
