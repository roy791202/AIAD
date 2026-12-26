//! T19 (PD-ALERT-OBSERVE-01): observe mode records what would be marked and marks
//! nothing. Only temporary project folders are used; GitHub is never asked.
#![cfg(windows)]
mod common;
use eluslot_alert_monitor::adapters::baseline::disable;
use eluslot_alert_monitor::adapters::boardjson::BoardJsonFile;
use eluslot_alert_monitor::adapters::config::ConfigFile;
use eluslot_alert_monitor::adapters::github::{FakeGitHub, FakeScenario};
use eluslot_alert_monitor::adapters::instance_lock::{InstanceLock, LockError};
use eluslot_alert_monitor::adapters::runner::{run, Files, Outside, TOKEN_VAR};
use eluslot_alert_monitor::ports::*;
use serde_json::{json, Value};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::SystemTime;

const BASELINE: &str = "2026-01-05T09:00:00Z";
const REPO: &str = "owner/name";
const SECRET: &str = "ghp_SECRETTOKEN1234567890";
const EXE: &str = env!("CARGO_BIN_EXE_alert-monitor");

struct Project(PathBuf);
impl Project {
    /// Switched on, with `mode` as given; `None` leaves it out.
    fn new(mode: Option<Value>) -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "alert-observe-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir_all(dir.join("docs")).unwrap();
        fs::create_dir_all(dir.join("tools/board/runtime/alert-monitor")).unwrap();
        common::plain_main(&dir);
        let p = Self(dir);
        p.write_config(mode);
        let baseline = json!({ "enabledAt": BASELINE });
        fs::write(p.files().baseline, baseline.to_string()).unwrap();
        common::empty_marks(&p.files().marks);
        p
    }
    fn files(&self) -> Files {
        Files::under(&self.0)
    }
    fn write_config(&self, mode: Option<Value>) {
        let mut config = json!({
            "repo": REPO,
            "github_tick_budget_seconds": 120,
            "alert_monitor": { "enabled": true },
            "thresholds": {
                "in_progress": { "warn_minutes": 120, "severe_minutes": 240 },
                "review_qa": { "warn_minutes": 240, "severe_minutes": 720 }
            }
        });
        if let Some(mode) = mode {
            config["alert_monitor"]["mode"] = mode;
        }
        fs::write(self.files().config, config.to_string()).unwrap();
    }
    fn write_board(&self, items: Vec<Value>) {
        let board = json!({ "version": 1, "project": "p", "updatedAt": BASELINE, "items": items });
        fs::write(
            self.files().board,
            serde_json::to_string_pretty(&board).unwrap(),
        )
        .unwrap();
    }
    /// Bytes and modification time of the board, and what lies next to it.
    fn board(&self) -> (Vec<u8>, SystemTime, Vec<OsString>) {
        let path = self.files().board;
        let mut near: Vec<_> = fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        near.sort();
        let modified = fs::metadata(&path).unwrap().modified().unwrap();
        (fs::read(&path).unwrap(), modified, near)
    }
    fn light(&self, index: usize) -> Value {
        let board: Value = serde_json::from_slice(&self.board().0).unwrap();
        board["items"][index]["light"].clone()
    }
    fn observed(&self) -> Vec<Value> {
        let text = fs::read_to_string(self.files().observed).expect("observed.json");
        let file: Value = serde_json::from_str(&text).unwrap();
        file["cards"].as_array().unwrap().clone()
    }
    /// `(card, light, first seen, last seen)` of every entry.
    fn seen(&self) -> Vec<[String; 4]> {
        let text = |e: &Value, key: &str| e[key].as_str().unwrap().to_string();
        self.observed()
            .iter()
            .map(|e| ["cardId", "light", "firstSeenAt", "lastSeenAt"].map(|k| text(e, k)))
            .collect()
    }
    fn own_files(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        fs::read_dir(self.files().config.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.is_file())
            .map(|p| (p.clone(), fs::read(&p).unwrap()))
            .collect()
    }
    fn args(&self, command: &str) -> [OsString; 3] {
        [command.into(), "--root".into(), self.0.clone().into()]
    }
    /// The real program.
    fn launch(&self, command: &str) -> (Option<i32>, String) {
        let done = Command::new(EXE)
            .args(self.args(command))
            .env_remove(TOKEN_VAR)
            .output()
            .unwrap();
        let text = [done.stdout, done.stderr].concat();
        (done.status.code(), String::from_utf8(text).unwrap())
    }
    /// The same entry function at a chosen time.
    fn tick_at(&self, now: &'static str) -> (u8, String) {
        self.tick(&Fake::at(now))
    }
    fn tick(&self, fake: &Fake) -> (u8, String) {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run(&self.args("tick"), fake, &mut out, &mut err);
        (code, String::from_utf8([out, err].concat()).unwrap())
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

struct At(&'static str);
impl ClockPort for At {
    fn now_rfc3339(&self) -> String {
        self.0.into()
    }
}

/// The real board file; every attempt to write to it is counted.
#[derive(Clone)]
struct GuardedBoard {
    inner: BoardJsonFile,
    touched: Rc<Cell<usize>>,
}
impl GuardedBoard {
    fn touch(&self) {
        self.touched.set(self.touched.get() + 1);
    }
}
impl BoardReadPort for GuardedBoard {
    fn cards(&self) -> Result<Vec<CardView>, PortError> {
        self.inner.cards()
    }
}
impl BoardWritePort for GuardedBoard {
    fn set_light(&mut self, id: &str, l: WritableLight, why: &str) -> Result<(), PortError> {
        self.touch();
        self.inner.set_light(id, l, why)
    }
    fn append_note(&mut self, id: &str, text: &str) -> Result<(), PortError> {
        self.touch();
        self.inner.append_note(id, text)
    }
    fn append_history(&mut self, id: &str, note: &str) -> Result<(), PortError> {
        self.touch();
        self.inner.append_history(id, note)
    }
    fn create_fix_card(&mut self, fix: &FixCardSpec) -> Result<String, PortError> {
        self.touch();
        self.inner.create_fix_card(fix)
    }
    fn commit(&mut self) -> CommitReport {
        self.touch();
        self.inner.commit()
    }
}

struct Fake {
    now: &'static str,
    touched: Rc<Cell<usize>>,
    github: FakeScenario,
    /// Turn the monitor off right before the lock is taken.
    off_before_lock: Option<PathBuf>,
}
impl Fake {
    fn at(now: &'static str) -> Self {
        Self {
            now,
            touched: Rc::default(),
            github: FakeScenario::None,
            off_before_lock: None,
        }
    }
}
impl Outside for Fake {
    type Board = GuardedBoard;
    type GitHub = FakeGitHub;
    fn clock(&self) -> Rc<dyn ClockPort> {
        Rc::new(At(self.now))
    }
    fn token(&self) -> Option<String> {
        None
    }
    fn lock(&self, path: &Path) -> Result<InstanceLock, LockError> {
        if let Some(config) = &self.off_before_lock {
            disable(config).unwrap();
        }
        InstanceLock::acquire(path)
    }
    fn board(&self, path: &Path, clock: Rc<dyn ClockPort>) -> GuardedBoard {
        GuardedBoard {
            inner: BoardJsonFile::new(path, clock),
            touched: self.touched.clone(),
        }
    }
    fn github(&self, repo: &str, _token: Option<String>) -> FakeGitHub {
        let mut github = FakeGitHub::new().with_repo(repo);
        github.set_pr(1, self.github);
        github
    }
}

fn observe() -> Option<Value> {
    Some(json!("observe"))
}

// Two cards at 12:00: one past warn (150 min), one past severe (300 min).
const WARN: &str = "2026-01-06T09:30:00Z";
const SEVERE: &str = "2026-01-06T07:00:00Z";
const NOON: &str = "2026-01-06T12:00:00Z";

// ---- 06-13 ----

/// No Notifier exists in a tick yet (T13), so "no Telegram" holds by construction.
#[test]
fn s_alert_06_13_observe_writes_nothing() {
    let p = Project::new(observe());
    p.write_board(vec![
        item("W", WARN),
        item("S", SEVERE),
        item("FRESH", "2026-01-06T11:59:00Z"),
        item("OLD", "2026-01-04T00:00:00Z"),
    ]);
    let before = p.board();
    let fake = Fake::at(NOON);
    let (code, text) = p.tick(&fake);
    assert_eq!(code, 0, "{text}");
    assert_eq!(fake.touched.get(), 0, "the board writer is never called");
    assert_eq!(p.board(), before);
    let seen = p.seen();
    let row = |id: &str, light: &str| [id, light, NOON, NOON].map(String::from);
    assert_eq!(seen, [row("W", "Yellow"), row("S", "Red")]);
    for entry in p.observed() {
        assert!(!entry["reason"].as_str().unwrap().is_empty());
    }
    assert_eq!(p.observed()[1]["progressAt"], SEVERE);
}

/// The same with the real program and the real clock.
#[test]
fn should_leave_the_board_file_alone_when_the_program_observes() {
    let p = Project::new(observe());
    p.write_board(vec![item("S", SEVERE)]);
    let before = p.board();
    for _ in 0..2 {
        let (code, text) = p.launch("tick");
        assert_eq!(code, Some(0), "{text}");
        assert!(text.contains("observed.json"), "{text}");
        assert_eq!(p.board(), before, "bytes, time and folder");
    }
    assert_eq!(p.seen().len(), 1);
    let left: Vec<_> = p.own_files().into_keys().collect();
    assert!(
        !left.iter().any(|f| f.extension().unwrap() == "tmp"),
        "{left:?}"
    );
}

#[test]
fn should_observe_nothing_for_a_card_github_could_not_answer() {
    let p = Project::new(observe());
    let mut card = item("S", SEVERE);
    card["prUrl"] = json!(format!("https://github.com/{REPO}/pull/1"));
    p.write_board(vec![card]);
    let (code, text) = p.tick(&Fake {
        github: FakeScenario::Unavailable,
        ..Fake::at(NOON)
    });
    assert_eq!(code, 3, "{text}");
    assert!(!p.files().observed.exists(), "nothing to record");
}

// ---- 06-14 ----

#[test]
fn s_alert_06_14_one_entry_per_stall() {
    let p = Project::new(observe());
    p.write_board(vec![item("T", WARN)]);
    for now in [NOON, "2026-01-06T12:15:00Z", "2026-01-06T12:30:00Z"] {
        assert_eq!(p.tick_at(now).0, 0);
    }
    let yellow = ["T", "Yellow", NOON, "2026-01-06T12:30:00Z"].map(String::from);
    assert_eq!(p.seen(), std::slice::from_ref(&yellow));
    // Past the severe threshold: one more entry, and Yellow stays as it was.
    for now in ["2026-01-06T13:30:00Z", "2026-01-06T13:45:00Z"] {
        assert_eq!(p.tick_at(now).0, 0);
    }
    let red = ["T", "Red", "2026-01-06T13:30:00Z", "2026-01-06T13:45:00Z"].map(String::from);
    assert_eq!(p.seen(), [yellow.clone(), red.clone()]);
    // Updated, then stalled again: a new stall.
    p.write_board(vec![item("T", "2026-01-06T14:00:00Z")]);
    assert_eq!(p.tick_at("2026-01-06T14:05:00Z").0, 0);
    assert_eq!(p.seen().len(), 2, "updating alone adds nothing");
    let again = "2026-01-06T16:30:00Z";
    assert_eq!(p.tick_at(again).0, 0);
    let new = ["T", "Yellow", again, again].map(String::from);
    assert_eq!(p.seen(), [yellow, red, new]);
}

#[test]
fn should_take_two_spellings_of_one_time_for_one_stall() {
    let p = Project::new(observe());
    p.write_board(vec![item("T", WARN)]);
    p.tick_at(NOON);
    p.write_board(vec![item("T", "2026-01-06T17:30:00+08:00")]);
    p.tick_at("2026-01-06T12:15:00Z");
    assert_eq!(p.seen().len(), 1);
}

#[test]
fn should_keep_only_cards_that_are_still_on_the_board() {
    let p = Project::new(observe());
    p.write_board(vec![item("GONE", SEVERE), item("STAYS", SEVERE)]);
    p.tick_at(NOON);
    assert_eq!(p.seen().len(), 2);
    // Neither stalled any more nor judged, but still there.
    let mut done = item("STAYS", "2026-01-06T12:01:00Z");
    done["status"] = json!("Done");
    p.write_board(vec![done]);
    assert_eq!(p.tick_at("2026-01-06T12:15:00Z").0, 0);
    let ids: Vec<_> = p.seen().into_iter().map(|[id, ..]| id).collect();
    assert_eq!(ids, ["STAYS"]);
    // A board that cannot be read says nothing about which cards exist.
    let kept = fs::read(p.files().observed).unwrap();
    fs::write(p.files().board, "{").unwrap();
    assert_eq!(p.tick_at("2026-01-06T12:30:00Z").0, 2);
    assert_eq!(fs::read(p.files().observed).unwrap(), kept);
}

#[test]
fn s_alert_06_14_damaged_record_is_reported() {
    let p = Project::new(observe());
    let entry = |key: &str, value: Value| {
        let mut e = json!({ "cardId": "S", "progressAt": SEVERE, "light": "Red", "reason": "r",
            "firstSeenAt": NOON, "lastSeenAt": NOON });
        e[key] = value;
        json!({ "cards": [e] }).to_string()
    };
    for damaged in [
        "".to_string(),
        "{".into(),
        "null".into(),
        "{}".into(),
        json!({ "cards": [SECRET] }).to_string(),
        entry("light", json!("Blue")),
        entry("progressAt", json!("soon")),
        entry("cardId", json!(null)),
        entry("firstSeenAt", json!(5)),
    ] {
        // Also when this run has nothing to add.
        for updated in [SEVERE, NOON] {
            p.write_board(vec![item("S", updated)]);
            let board = p.board();
            fs::write(p.files().observed, &damaged).unwrap();
            let (code, text) = p.tick_at(NOON);
            assert_eq!(code, 2, "{damaged}: {text}");
            assert!(text.contains("observed.json"), "{text}");
            assert!(!text.contains(SECRET), "{text}");
            assert_eq!(fs::read_to_string(p.files().observed).unwrap(), damaged);
            assert_eq!(p.board(), board);
        }
    }
}

#[test]
fn should_exit_2_when_the_record_cannot_be_replaced() {
    let folder = Project::new(observe());
    fs::create_dir(folder.files().observed).unwrap();
    // Not even when this run has nothing to add.
    folder.write_board(vec![item("FRESH", NOON)]);
    let (code, text) = folder.tick_at(NOON);
    assert_eq!(code, 2, "{text}");
    assert!(text.contains("observed.json"), "{text}");
    fs::remove_file(folder.files().last_run).unwrap();
    fs::remove_file(folder.files().lock).unwrap();
    fs::remove_file(folder.files().branches).unwrap();
    let read_only = Project::new(observe());
    let empty = json!({ "cards": [] }).to_string();
    fs::write(read_only.files().observed, &empty).unwrap();
    let writable = fs::metadata(read_only.files().observed)
        .unwrap()
        .permissions();
    let mut locked = writable.clone();
    locked.set_readonly(true);
    fs::set_permissions(read_only.files().observed, locked).unwrap();
    for p in [&folder, &read_only] {
        p.write_board(vec![item("S", SEVERE)]);
        let (board, before) = (p.board(), p.own_files());
        let (code, text) = p.launch("tick");
        assert_eq!(code, Some(2), "{text}");
        assert!(text.contains("observed.json"), "{text}");
        assert_eq!(p.board(), board);
        // No other file is new, so no temporary one is left either.
        let mut new = p.own_files();
        new.retain(|path, _| !before.contains_key(path));
        let new: Vec<_> = new.into_keys().collect();
        let own = p.files();
        assert_eq!(new, [own.branches, own.last_run, own.lock]);
    }
    let kept = fs::read_to_string(read_only.files().observed).unwrap();
    assert_eq!(kept, empty);
    fs::set_permissions(read_only.files().observed, writable).unwrap();
}

/// Writing would refuse a card whose id is not unique, so observing does too.
#[test]
fn should_report_a_card_id_that_is_not_unique() {
    let p = Project::new(observe());
    p.write_board(vec![
        item("TWIN", SEVERE),
        item("TWIN", WARN),
        item("S", SEVERE),
    ]);
    let (code, text) = p.tick_at(NOON);
    assert_eq!(code, 2, "{text}");
    assert!(text.contains("TWIN"), "{text}");
    assert_eq!(p.seen().len(), 1, "the other card is recorded");
}

// ---- 06-15 ----

#[test]
fn s_alert_06_15_write_is_explicit() {
    for (mode, code, light) in [
        (None, 0, "Green"),
        (observe(), 0, "Green"),
        (Some(json!("write")), 0, "Red"),
        (Some(json!("Write")), 1, "Green"),
        (Some(json!("Observe")), 1, "Green"),
        (Some(json!("wirte")), 1, "Green"),
        (Some(json!(" write")), 1, "Green"),
        (Some(json!("")), 1, "Green"),
        (Some(json!(null)), 1, "Green"),
        (Some(json!(true)), 1, "Green"),
        (Some(json!(["write"])), 1, "Green"),
        (Some(json!({ "write": SECRET })), 1, "Green"),
        (Some(json!(SECRET)), 1, "Green"),
    ] {
        let p = Project::new(mode.clone());
        p.write_board(vec![item("S", SEVERE)]);
        let before = p.board();
        let (got, text) = p.launch("tick");
        assert_eq!(got, Some(code), "{mode:?}: {text}");
        assert_eq!(p.light(0), light, "{mode:?}");
        if light == "Green" {
            assert_eq!(p.board(), before, "{mode:?}");
        }
        assert_eq!(p.files().observed.exists(), code == 0 && light == "Green");
        if code == 1 {
            assert!(text.contains("alert_monitor.mode"), "{text}");
            assert!(!text.contains(SECRET), "{text}");
        }
    }
}

/// A misspelt or repeated name must not end up writing, nor be ignored.
#[test]
fn should_refuse_a_misspelt_or_repeated_mode_setting() {
    for (from, to) in [
        ("\"mode\"", "\"Mode\""),
        ("\"mode\"", "\"mode\":\"observe\",\"mode\""),
    ] {
        let p = Project::new(Some(json!("write")));
        p.write_board(vec![item("S", SEVERE)]);
        let before = p.board();
        let text = fs::read_to_string(p.files().config).unwrap();
        fs::write(p.files().config, text.replace(from, to)).unwrap();
        for command in ["tick", "enable"] {
            let (code, text) = p.launch(command);
            assert_eq!(code, Some(1), "{text}");
            assert!(text.contains("alert_monitor."), "{text}");
        }
        assert_eq!(p.board(), before);
    }
}

#[test]
fn should_mark_the_observed_cards_after_switching_to_write() {
    let p = Project::new(observe());
    p.write_board(vec![item("S", SEVERE)]);
    assert_eq!(p.launch("tick").0, Some(0));
    let observed = fs::read(p.files().observed).unwrap();
    p.write_config(Some(json!("write")));
    assert_eq!(p.launch("tick").0, Some(0));
    assert_eq!(p.light(0), "Red");
    assert_eq!(fs::read(p.files().observed).unwrap(), observed);
}

// ---- what the Owner is told ----

#[test]
fn should_say_in_enable_and_tick_what_the_mode_does() {
    let not_yet = "Do not use it on a real board yet";
    for (mode, says, never) in [
        (None, "observed.json", "WRITES"),
        (observe(), "observed.json", "WRITES"),
        (Some(json!("write")), "WRITES", "observed.json"),
    ] {
        let p = Project::new(mode);
        p.write_board(vec![item("S", SEVERE)]);
        fs::remove_file(p.files().baseline).unwrap();
        let (code, text) = p.launch("enable");
        assert_eq!(code, Some(0), "{text}");
        assert!(text.contains(says) && !text.contains(never), "{text}");
        assert!(text.contains(not_yet), "{text}");
    }
    let done = Command::new(EXE).arg("--help").output().unwrap();
    let help = String::from_utf8(done.stdout).unwrap();
    for word in [
        "alert_monitor.mode",
        "\"observe\"",
        "\"write\"",
        "observed.json",
        "WRITES",
        not_yet,
    ] {
        assert!(help.contains(word), "{word}: {help}");
    }
    assert!(!help.contains("no observe-only mode"), "{help}");
}

#[test]
fn should_ship_an_example_config_that_observes() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("alert-monitor.example.json");
    ConfigFile::load(&path).expect("example config");
    let text: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(text["alert_monitor"]["mode"], "observe");
    assert_eq!(text["alert_monitor"]["enabled"], false);
}

// ---- turned off just before the lock (left over from T17) ----

#[test]
fn should_do_nothing_when_turned_off_before_the_lock_was_taken() {
    for mode in ["observe", "write"] {
        let p = Project::new(Some(json!(mode)));
        p.write_board(vec![item("S", SEVERE)]);
        let before = p.board();
        let fake = Fake {
            off_before_lock: Some(p.files().config),
            ..Fake::at(NOON)
        };
        let (code, text) = p.tick(&fake);
        assert_eq!(code, 0, "{text}");
        assert!(text.contains("off"), "{text}");
        assert_eq!((p.board(), fake.touched.get()), (before, 0));
        for file in [p.files().observed, p.files().last_run, p.files().state] {
            assert!(!file.exists(), "{}", file.display());
        }
    }
}
