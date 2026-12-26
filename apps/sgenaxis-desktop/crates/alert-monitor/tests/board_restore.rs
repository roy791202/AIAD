//! T23 (PD-ALERT-BOARD-RESTORE-01): the Owner puts the board back so that git can update
//! it. Only marks of the monitor may go. Every repository is made here, with a bare one
//! on the same disk as `origin`; the marks are made by the program itself.
#![cfg(windows)]
mod common;
use common::{git, isolate, try_git};
use eluslot_alert_monitor::adapters::boardjson::BoardJsonFile;
use eluslot_alert_monitor::adapters::git_guard::Git;
use eluslot_alert_monitor::adapters::github::FakeGitHub;
use eluslot_alert_monitor::adapters::instance_lock::InstanceLock;
use eluslot_alert_monitor::adapters::marks::Memory;
use eluslot_alert_monitor::adapters::runner::{run, Files, Outside, TOKEN_VAR};
use eluslot_alert_monitor::ports::*;
use serde_json::{json, Value};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::Write;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::SystemTime;

const EXE: &str = env!("CARGO_BIN_EXE_alert-monitor");
const BASELINE: &str = "2026-01-05T09:00:00Z";
const AT_3: &str = "2026-01-06T03:00:00Z";
/// `YELLOW-RED` has passed the severe threshold by now.
const AT_4_20: &str = "2026-01-06T04:20:00Z";
const AT_5: &str = "2026-01-06T05:00:00Z";
const AT_9: &str = "2026-01-06T09:00:00Z";

fn item(id: &str, updated: &str) -> Value {
    json!({
        "id": id, "level": "Task", "title": "看板", "status": "In Progress", "light": "Green",
        "createdAt": "2026-01-01T00:00:00Z", "updatedAt": updated
    })
}

/// Marked at 03:00: Red, Yellow, and Yellow that is Red at 04:20. The first has entries
/// of a person, one of them older and by "monitor". The last is never marked.
fn items() -> Vec<Value> {
    let mut red = item("RED", "2026-01-05T20:00:00Z");
    red["lightReason"] = json!("fine");
    red["notes"] = json!([{ "at": "2026-01-05T20:00:00Z", "by": "dev", "text": "a note" }]);
    red["history"] = json!([{
        "at": "2026-01-05T20:00:00Z", "from": "Backlog", "to": "In Progress",
        "by": "monitor", "note": "started; progress-at=2026-01-05T19:00:00Z"
    }]);
    let mut done = item("DONE", "2026-01-05T20:00:00Z");
    done["status"] = json!("Done");
    vec![
        red,
        item("YELLOW", "2026-01-06T00:30:00Z"),
        item("YELLOW-RED", "2026-01-06T00:00:00Z"),
        done,
    ]
}
fn board_text(items: Vec<Value>) -> String {
    let board = json!({ "version": 1, "project": "p", "updatedAt": AT_3, "items": items });
    serde_json::to_string_pretty(&board).unwrap() + "\n"
}

type Tree = BTreeMap<String, (Vec<u8>, SystemTime)>;

/// `work` is the Owner's folder, `other` somebody else's clone, `origin.git` GitHub.
struct Repo(PathBuf);
impl Repo {
    fn new() -> Self {
        Self::with("false", &board_text(items()))
    }
    fn with(autocrlf: &str, board: &str) -> Self {
        isolate();
        std::env::remove_var(TOKEN_VAR);
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::SeqCst);
        let dir = format!("alert restore 看板 {}-{n}", std::process::id());
        let r = Self(std::env::temp_dir().join(dir));
        fs::create_dir_all(r.0.join("origin.git")).unwrap();
        git(&r.0.join("origin.git"), &["init", "-q", "--bare"]);
        let clone = |name: &str, autocrlf: &str| {
            let setting = format!("core.autocrlf={autocrlf}");
            git(&r.0, &["clone", "-q", "-c", &setting, "origin.git", name]);
        };
        clone("other", "false");
        r.put("other", ".gitignore", "tools/board/runtime/\n");
        r.push(board);
        clone("work", autocrlf);
        let files = r.files();
        fs::create_dir_all(files.config.parent().unwrap()).unwrap();
        r.set("write", true);
        let baseline = json!({ "enabledAt": BASELINE }).to_string();
        fs::write(files.baseline, baseline).unwrap();
        common::empty_marks(&files.marks);
        r
    }
    fn marked() -> Self {
        let r = Self::new();
        r.tick_at(AT_3);
        r
    }
    fn set(&self, mode: &str, enabled: bool) {
        let config = json!({
            "repo": "owner/name",
            "github_tick_budget_seconds": 120,
            "alert_monitor": { "enabled": enabled, "mode": mode },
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
    fn git(&self, args: &[&str]) -> String {
        git(&self.work(), args)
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
    fn push_new_board(&self) {
        let mut items = items();
        items.push(item("NEW", "2026-01-06T02:00:00Z"));
        self.push(&board_text(items));
    }
    fn board(&self) -> Vec<u8> {
        fs::read(self.files().board).unwrap()
    }
    fn json(&self) -> Value {
        serde_json::from_slice(&self.board()).unwrap()
    }
    fn write(&self, board: &Value) {
        let text = serde_json::to_string_pretty(board).unwrap() + "\n";
        fs::write(self.files().board, text).unwrap();
    }
    fn card(&self, id: &str) -> Value {
        let board = self.json();
        let cards = board["items"].as_array().unwrap();
        cards.iter().find(|c| c["id"] == id).unwrap().clone()
    }
    /// The board changed by a person.
    fn edit(&self, change: impl FnOnce(&mut Value)) {
        let mut board = self.json();
        change(&mut board);
        self.write(&board);
    }
    fn memory(&self) -> Memory {
        Memory::load(&self.files().marks).expect("a usable memory")
    }
    fn red_since(&self, id: &str) -> Option<String> {
        self.memory().red_since(id).map(String::from)
    }
    fn marks(&self) -> Value {
        serde_json::from_slice(&fs::read(self.files().marks).unwrap()).unwrap()
    }
    fn backups(&self) -> Vec<Vec<u8>> {
        let folder = self.files().marks.with_file_name("backups");
        let Ok(entries) = fs::read_dir(folder) else {
            return Vec::new();
        };
        let read = |e: std::io::Result<fs::DirEntry>| {
            let path = e.unwrap().path();
            assert_eq!(path.extension().unwrap(), "json", "{path:?}");
            fs::read(path).unwrap()
        };
        entries.map(read).collect()
    }
    /// Nothing but the board is in its folder.
    fn assert_no_leftovers(&self) {
        let names: Vec<_> = fs::read_dir(self.work().join("docs"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["board.json"]);
    }
    fn tree(&self) -> Tree {
        fn walk(dir: &Path, root: &Path, out: &mut Tree) {
            for entry in fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(&path, root, out);
                } else {
                    let name = path.strip_prefix(root).unwrap().to_str().unwrap();
                    let time = fs::metadata(&path).unwrap().modified().unwrap();
                    out.insert(name.replace('\\', "/"), (fs::read(&path).unwrap(), time));
                }
            }
        }
        let mut out = Tree::new();
        walk(&self.work(), &self.work(), &mut out);
        out
    }
    /// The real program.
    fn launch(&self, args: &[&str]) -> (i32, String) {
        let done = Command::new(EXE)
            .args(args)
            .arg("--root")
            .arg(self.work())
            .output()
            .unwrap();
        let text = String::from_utf8([done.stdout, done.stderr].concat()).unwrap();
        (done.status.code().unwrap(), text)
    }
    fn restore(&self) -> (i32, String) {
        self.launch(&["board", "restore"])
    }
    fn restored(&self) -> String {
        let (code, text) = self.restore();
        assert_eq!(code, 0, "{text}");
        text
    }
    fn with_fake(&self, args: &[&str], fake: &Fake, out: &mut dyn Write) -> u8 {
        let mut args: Vec<OsString> = args.iter().map(OsString::from).collect();
        args.extend(["--root".into(), self.work().into()]);
        run(&args, fake, out, &mut Vec::new())
    }
    fn tick_at(&self, now: &'static str) {
        let code = self.with_fake(&["tick"], &Fake::at(now), &mut Vec::new());
        assert_eq!(code, 0);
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

// ---- the program with something happening in between ----

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Step {
    /// `tick` wrote the board and has not noted that yet.
    Marked,
    /// `board restore` looks at the clock to name the backup.
    BeforeBackup,
    /// It looks at the folder again; backup and new board are ready.
    BeforeSwap,
    /// It has looked at everything; what follows is a last quick look.
    BeforeLastLook,
    /// It says something for the first time after the board has changed.
    AfterSwap,
}
type Event = Rc<dyn Fn(Step)>;

struct Clock(&'static str, Event);
impl ClockPort for Clock {
    fn now_rfc3339(&self) -> String {
        (self.1)(Step::BeforeBackup);
        self.0.into()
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
        self.0.append_history(id, note)
    }
    fn create_fix_card(&mut self, fix: &FixCardSpec) -> Result<String, PortError> {
        self.0.create_fix_card(fix)
    }
    fn commit(&mut self) -> CommitReport {
        let report = self.0.commit();
        (self.1)(Step::Marked);
        report
    }
}

struct Fake {
    now: &'static str,
    event: Event,
    looks: Cell<usize>,
}
impl Fake {
    fn at(now: &'static str) -> Self {
        Self {
            now,
            event: Rc::new(|_| {}),
            looks: Cell::new(0),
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
impl Outside for Fake {
    type Board = Board;
    type GitHub = FakeGitHub;
    fn clock(&self) -> Rc<dyn ClockPort> {
        Rc::new(Clock(self.now, self.event.clone()))
    }
    fn token(&self) -> Option<String> {
        None
    }
    fn git(&self, root: &Path) -> Git {
        self.looks.set(self.looks.get() + 1);
        match self.looks.get() {
            2 => (self.event)(Step::BeforeSwap),
            3 => (self.event)(Step::BeforeLastLook),
            _ => {}
        }
        Git::new(root)
    }
    fn board(&self, path: &Path, clock: Rc<dyn ClockPort>) -> Board {
        Board(BoardJsonFile::new(path, clock), self.event.clone())
    }
    fn github(&self, repo: &str, _token: Option<String>) -> FakeGitHub {
        FakeGitHub::new().with_repo(repo)
    }
}

/// Tells when something is said after the board has changed.
struct Listener<'a>(&'a Repo, Vec<u8>, Event);
impl Write for Listener<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if self.0.board() != self.1 {
            (self.2)(Step::AfterSwap);
        }
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

const KILL_AT: &str = "ALERT_RESTORE_TEST_KILL_AT";
const KILL_ROOT: &str = "ALERT_RESTORE_TEST_ROOT";
const KILLED: i32 = 99;

/// Not a test of its own: the process that [`killed_at`] starts, which ends in the
/// middle of a run. Does nothing when it is run with the others.
#[test]
fn process_that_is_killed() {
    let (Ok(name), Ok(root)) = (std::env::var(KILL_AT), std::env::var(KILL_ROOT)) else {
        return;
    };
    let steps = [
        Step::Marked,
        Step::BeforeBackup,
        Step::BeforeSwap,
        Step::AfterSwap,
    ];
    let step = steps.into_iter().find(|s| format!("{s:?}") == name);
    let step = step.unwrap();
    // `Repo` would remove the folder; this one belongs to the test.
    let r = std::mem::ManuallyDrop::new(Repo(root.into()));
    let fake = Fake::at(AT_3).on(step, || std::process::exit(KILLED));
    let args: &[&str] = match step {
        Step::Marked => &["tick"],
        _ => &["board", "restore"],
    };
    let mut out = Listener(&r, r.board(), fake.event.clone());
    r.with_fake(args, &fake, &mut out);
}

fn killed_at(r: &Repo, step: Step) {
    let done = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "process_that_is_killed"])
        .env(KILL_AT, format!("{step:?}"))
        .env(KILL_ROOT, &r.0)
        .output()
        .unwrap();
    assert_eq!(done.status.code(), Some(KILLED), "{step:?}: {done:?}");
}

// ---- 07-7 ----

#[test]
fn s_alert_07_7_restore_marks_only() {
    for autocrlf in ["false", "true"] {
        let r = Repo::with(autocrlf, &board_text(items()));
        let main = r.board();
        assert_eq!(main.contains(&b'\r'), autocrlf == "true");
        r.git(&["branch", "topic"]);
        r.put("work", "staged.txt", "x");
        r.git(&["add", "staged.txt"]);
        r.put("work", "untracked.txt", "x");
        r.put("work", ".gitignore", "tools/board/runtime/\nchanged\n");
        r.tick_at(AT_3);
        r.tick_at(AT_4_20);
        let marked = r.board();
        for (id, light, notes) in [("RED", "Red", 2), ("YELLOW", "Yellow", 1)] {
            assert_eq!(r.card(id)["light"], light);
            assert_eq!(r.card(id)["notes"].as_array().unwrap().len(), notes);
        }
        let twice = r.card("YELLOW-RED");
        assert_eq!(twice["light"], "Red");
        assert_eq!(twice["history"].as_array().unwrap().len(), 2);
        // GitHub is not asked: there is none.
        fs::rename(r.0.join("origin.git"), r.0.join("away")).unwrap();
        let (before, facts) = (r.tree(), r.marks());

        let text = r.restored();
        assert_eq!(r.board(), main, "autocrlf {autocrlf}");
        assert_eq!(r.backups(), [marked]);
        assert_eq!(r.marks(), facts);
        assert_eq!(r.red_since("RED").as_deref(), Some(AT_3));
        assert_eq!(r.red_since("YELLOW-RED").as_deref(), Some(AT_4_20));
        for word in ["RED", "YELLOW-RED", "backups", "git pull --ff-only"] {
            assert!(text.contains(word), "{word}: {text}");
        }
        let mut after = r.tree();
        after.retain(|name, _| !name.contains("/backups/"));
        for name in before.keys().chain(after.keys()) {
            let is_board = name == "docs/board.json";
            assert!(is_board || before.get(name) == after.get(name), "{name}");
        }
        let status = r.git(&["status", "--porcelain"]);
        assert_eq!(status, "M .gitignore\nA  staged.txt\n?? untracked.txt");
    }
}

#[test]
fn s_alert_07_7_then_update_and_judge() {
    let r = Repo::marked();
    r.push_new_board();
    let pull = ["pull", "-q", "--ff-only"];
    let marked = r.board();
    assert!(!try_git(&r.work(), &pull).0, "the marks are in the way");
    assert_eq!(r.board(), marked);
    r.restored();
    r.git(&pull);
    assert_eq!(r.json()["items"].as_array().unwrap().len(), 5);
    r.tick_at(AT_5);
    assert_eq!(r.card("RED")["light"], "Red");
    assert_eq!(r.card("RED")["updatedAt"], AT_5);
    assert_eq!(r.card("RED")["notes"].as_array().unwrap().len(), 2);
    assert_eq!(r.red_since("RED").as_deref(), Some(AT_3));
    // And again, though some marks are remembered that are no longer on the board.
    r.restored();
    assert_eq!(r.git(&["status", "--porcelain"]), "");
    assert_eq!(r.backups().len(), 2);
}

#[test]
fn s_alert_07_7_edge_states() {
    // No marks at all.
    let r = Repo::new();
    let before = r.board();
    let text = r.restored();
    assert!(text.contains("Nothing to put back"), "{text}");
    assert_eq!((r.board(), r.backups().len()), (before.clone(), 0));

    // On another branch, or on none.
    for args in [
        ["switch", "-q", "-c", "topic"],
        ["checkout", "-q", "--detach", "HEAD"],
    ] {
        r.tick_at(AT_3);
        assert_ne!(r.board(), before);
        r.git(&args);
        r.restored();
        assert_eq!(r.board(), before);
        r.git(&["switch", "-q", "main"]);
    }

    // The monitor is working.
    let r = Repo::marked();
    let marked = r.board();
    let lock = InstanceLock::acquire(&r.files().lock).unwrap();
    for args in [
        &["board", "restore"][..],
        &["board", "restore", "--dry-run"],
    ] {
        let (code, text) = r.launch(args);
        assert_eq!(code, 4, "{text}");
    }
    assert_eq!((r.board(), r.backups().len()), (marked.clone(), 0));
    drop(lock);

    // The backup cannot be made.
    let folder = r.files().marks.with_file_name("backups");
    fs::write(&folder, "").unwrap();
    let (code, text) = r.restore();
    assert_eq!(code, 2, "{text}");
    assert!(text.contains("backup"), "{text}");
    assert_eq!(r.board(), marked);
    r.assert_no_leftovers();
    fs::remove_file(folder).unwrap();

    // Another program has the board open and shares nothing, or only reading.
    const SHARE_READ: u32 = 1;
    for share in [0, SHARE_READ] {
        let held = File::options()
            .read(true)
            .share_mode(share)
            .open(r.files().board)
            .unwrap();
        let (code, text) = r.restore();
        assert_eq!(code, 2, "{share}: {text}");
        assert!(text.contains("docs/board.json"), "{text}");
        drop(held);
        assert_eq!(r.board(), marked);
        r.assert_no_leftovers();
    }
    r.restored();
    assert_eq!(r.board(), before);
}

/// The write is finished here in either mode: once the board is put back, nothing tells
/// any more that and when the card was set to Red (03 §3.4).
#[test]
fn s_alert_07_7_after_interrupted_write() {
    for (mode, out_of_date) in [
        ("write", false),
        ("write", true),
        ("observe", false),
        ("observe", true),
    ] {
        let r = Repo::new();
        let main = r.board();
        killed_at(&r, Step::Marked);
        assert_ne!(r.board(), main);
        assert_eq!(r.marks()["pending"].as_array().unwrap().len(), 3);
        assert_eq!(r.red_since("RED"), None);
        r.set(mode, true);
        if out_of_date {
            r.push_new_board();
        }
        if mode == "observe" {
            // A run in this mode leaves it open.
            r.launch(&["tick"]);
            assert_eq!(r.marks()["pending"].as_array().unwrap().len(), 3);
        }
        r.restored();
        assert_eq!(r.board(), main);
        assert_eq!(r.marks()["pending"], json!([]));
        assert_eq!(r.red_since("RED").as_deref(), Some(AT_3), "{mode}");
        r.git(&["pull", "-q", "--ff-only"]);
        r.set("write", true);
        r.tick_at(AT_5);
        assert_eq!(r.card("RED")["light"], "Red");
        assert_eq!(r.red_since("RED").as_deref(), Some(AT_3), "{mode}");
    }
}

#[test]
fn s_alert_07_7_killed_at_each_step() {
    for step in [Step::BeforeBackup, Step::BeforeSwap, Step::AfterSwap] {
        let r = Repo::new();
        let main = r.board();
        // The write before was interrupted as well.
        killed_at(&r, Step::Marked);
        let marked = r.board();
        killed_at(&r, step);
        let is_back = step == Step::AfterSwap;
        assert_eq!(r.board(), if is_back { &main[..] } else { &marked[..] });
        assert_eq!(r.backups().is_empty(), step == Step::BeforeBackup);
        r.restored();
        assert_eq!(r.board(), main, "{step:?}");
        assert!(r.backups().iter().all(|b| *b == marked), "{step:?}");
        assert!(!r.backups().is_empty());
        r.assert_no_leftovers();
        assert_eq!(r.marks()["pending"], json!([]), "{step:?}");
        assert_eq!(r.red_since("RED").as_deref(), Some(AT_3), "{step:?}");
        r.tick_at(AT_5);
        assert_eq!(r.card("RED")["light"], "Red");
        assert_eq!(r.red_since("RED").as_deref(), Some(AT_3), "{step:?}");
    }
}

/// Marked, put back and marked again within one second: the memory has every mark twice.
#[test]
fn should_put_back_marks_that_were_made_again_at_the_same_time() {
    let r = Repo::marked();
    r.restored();
    r.tick_at(AT_3);
    r.restored();
    assert_eq!(r.git(&["status", "--porcelain"]), "");
    assert_eq!(r.backups().len(), 2);
}

/// Two boards put back within one second.
#[test]
fn should_never_write_over_a_backup() {
    let r = Repo::new();
    let mut marked = Vec::new();
    for now in [AT_3, AT_5] {
        r.tick_at(now);
        marked.push(r.board());
        let code = r.with_fake(&["board", "restore"], &Fake::at(AT_9), &mut Vec::new());
        assert_eq!(code, 0);
    }
    let mut kept = r.backups();
    kept.sort();
    marked.sort();
    assert_eq!(kept, marked);
}

/// Git may keep its notes about the files in a second file.
#[test]
fn should_keep_the_line_ends_if_git_noted_no_size() {
    let r = Repo::with("true", &board_text(items()));
    let main = r.board();
    r.git(&["update-index", "--split-index"]);
    r.tick_at(AT_3);
    r.restored();
    assert_eq!(r.board(), main);
    assert_eq!(r.git(&["status", "--porcelain"]), "");
}

/// Then the board that is there tells the line ends. Whether git agrees would only be shown
/// by a command the monitor may not use.
#[test]
fn should_not_promise_that_git_is_content_if_it_noted_no_size() {
    let lf = board_text(items());
    let crlf = lf.replace('\n', "\r\n");
    // Setting, line ends of the marked board, whether git calls it changed afterwards.
    let rows = [
        ("true", &crlf, false),
        ("false", &lf, false),
        ("true", &lf, true),
        ("false", &crlf, true),
    ];
    for (autocrlf, expected, is_changed) in rows {
        let is_crlf = *expected == crlf;
        let name = format!("autocrlf={autocrlf}, CRLF: {is_crlf}");
        let r = Repo::with(autocrlf, &lf);
        r.git(&["update-index", "--split-index"]);
        r.tick_at(AT_3);
        let marked = String::from_utf8(r.board()).unwrap().replace('\r', "");
        let ends = if is_crlf { "\r\n" } else { "\n" };
        fs::write(r.files().board, marked.replace('\n', ends)).unwrap();
        let text = r.restored();
        assert_eq!(r.board(), expected.as_bytes(), "{name}");
        let status = r.git(&["status", "--porcelain"]);
        assert_eq!(!status.is_empty(), is_changed, "{name}: {status}");
        assert!(
            text.contains("git restore docs/board.json"),
            "{name}: {text}"
        );
        assert!(!text.contains("is the one of the last commit"), "{text}");
        // What it says helps. The look it asks for first shows line ends alone as nothing,
        // and whatever else was changed since.
        let (look, restore) = ("git diff --ignore-cr-at-eol", "git restore");
        let at = |words: &str| {
            text.find(words)
                .unwrap_or_else(|| panic!("{words}: {text}"))
        };
        assert!(at(look) < at(restore), "{text}");
        assert!(text.contains("not in the backup"), "{text}");
        let changed = || {
            let shown = r.git(&["diff", "--ignore-cr-at-eol", "docs/board.json"]);
            shown.lines().any(|l| l.starts_with("@@"))
        };
        assert!(!changed(), "{name}");
        let back = r.board();
        let edited = String::from_utf8(back.clone()).unwrap();
        fs::write(r.files().board, edited.replacen("a note", "mine", 1)).unwrap();
        assert!(changed(), "{name}");
        fs::write(r.files().board, back).unwrap();
        r.git(&["restore", "docs/board.json"]);
        assert_eq!(r.git(&["status", "--porcelain"]), "", "{name}");
    }
}

/// The board server commits by itself (03 §3.4). What is committed stays.
#[test]
fn should_leave_marks_that_are_committed() {
    let r = Repo::marked();
    r.git(&["commit", "-q", "-a", "-m", "board"]);
    let committed = r.board();
    r.git(&["push", "-q", "origin", "main"]);
    r.tick_at(AT_4_20);
    assert_ne!(r.board(), committed);
    r.restored();
    assert_eq!(r.board(), committed);
}

/// Contents are compared, not layout; the backup has the original.
#[test]
fn should_put_back_a_board_that_was_only_laid_out_anew() {
    let lf = board_text(items());
    let crlf = lf.replace('\n', "\r\n");
    let half = lf.replacen('\n', "\r\n", 3);
    let bom = format!("\u{feff}{lf}");
    let flat = serde_json::from_str::<Value>(&lf).unwrap().to_string();
    let rows = [
        ("mixed line ends", "true", &lf, &half, &crlf),
        ("LF instead of CRLF", "true", &lf, &lf, &crlf),
        ("CRLF instead of LF", "false", &lf, &crlf, &lf),
        ("one line", "false", &lf, &flat, &lf),
        ("with a mark in front", "false", &lf, &bom, &lf),
        ("CRLF in the commit", "false", &crlf, &half, &crlf),
        ("CRLF in the commit, LF here", "false", &crlf, &lf, &crlf),
    ];
    for (name, autocrlf, committed, here, expected) in rows {
        let r = Repo::with(autocrlf, committed);
        fs::write(r.files().board, here).unwrap();
        r.restored();
        assert_eq!(r.board(), expected.as_bytes(), "{name}");
        assert_eq!(r.backups(), [here.as_bytes()], "{name}");
        assert_eq!(r.git(&["status", "--porcelain"]), "", "{name}");
    }
}

// ---- 07-8 ----

#[test]
fn s_alert_07_8_person_changes_stop() {
    type Change = fn(&mut Value);
    let rows: [(&str, Change, &[&str]); 19] = [
        (
            "status of another card",
            |b| b["items"][3]["status"] = json!("QA"),
            &["DONE", "status"],
        ),
        (
            "note on a marked card",
            |b| {
                let note = json!({ "at": AT_4_20, "by": "dev", "text": "mine" });
                b["items"][0]["notes"].as_array_mut().unwrap().push(note);
            },
            &["RED", "notes"],
        ),
        (
            "note that claims to be the monitor's",
            |b| {
                let note = json!({ "at": AT_4_20, "by": "monitor", "text": "mine" });
                b["items"][0]["notes"].as_array_mut().unwrap().push(note);
            },
            &["RED", "notes"],
        ),
        (
            "the same with the time of a mark",
            |b| {
                let note = json!({ "at": AT_3, "by": "monitor", "text": "mine" });
                b["items"][0]["notes"].as_array_mut().unwrap().push(note);
            },
            &["RED", "notes"],
        ),
        (
            "words of the monitor's note",
            |b| b["items"][0]["notes"][1]["text"] = json!("mine"),
            &["RED", "notes"],
        ),
        (
            "monitor's note deleted",
            |b| b["items"][1]["notes"] = json!([]),
            &["YELLOW", "notes"],
        ),
        (
            "older note deleted",
            |b| {
                b["items"][0]["notes"].as_array_mut().unwrap().remove(0);
            },
            &["RED", "notes"],
        ),
        (
            "light after the monitor",
            |b| b["items"][0]["light"] = json!("Green"),
            &["RED", "light"],
        ),
        (
            "reason after the monitor",
            |b| b["items"][0]["lightReason"] = json!("mine"),
            &["RED", "lightReason"],
        ),
        (
            "title of a marked card",
            |b| b["items"][1]["title"] = json!("mine"),
            &["YELLOW", "title"],
        ),
        (
            "field added",
            |b| b["items"][3]["mine"] = json!(null),
            &["DONE", "mine"],
        ),
        (
            "field removed",
            |b| {
                b["items"][3].as_object_mut().unwrap().remove("title");
            },
            &["DONE", "title"],
        ),
        (
            "card added",
            |b| {
                let card = item("MINE", AT_3);
                b["items"].as_array_mut().unwrap().push(card);
            },
            &["MINE", "added"],
        ),
        (
            "card doubled",
            |b| {
                let card = b["items"][3].clone();
                b["items"].as_array_mut().unwrap().push(card);
            },
            &["DONE", "added"],
        ),
        (
            "card removed",
            |b| {
                b["items"].as_array_mut().unwrap().remove(3);
            },
            &["DONE", "removed"],
        ),
        (
            "cards in another order",
            |b| b["items"].as_array_mut().unwrap().swap(0, 3),
            &["order"],
        ),
        (
            "field of the board",
            |b| b["project"] = json!("mine"),
            &["project"],
        ),
        ("cards are no list", |b| b["items"] = json!({}), &["items"]),
        ("not an object", |b| *b = json!([1]), &["docs/board.json"]),
    ];
    let r = Repo::marked();
    let marked = r.json();
    let mut rows: Vec<(&str, String, &[&str])> = rows
        .into_iter()
        .map(|(name, change, words)| {
            let mut board = marked.clone();
            change(&mut board);
            (name, serde_json::to_string_pretty(&board).unwrap(), words)
        })
        .collect();
    let broken = String::from_utf8(r.board()).unwrap().replacen('}', "", 1);
    rows.push(("not JSON", broken, &["docs/board.json", "JSON"]));
    let facts = r.marks();
    for (name, text, words) in rows {
        fs::write(r.files().board, &text).unwrap();
        let (code, said) = r.restore();
        assert_eq!(code, 1, "{name}: {said}");
        for word in words {
            assert!(said.contains(word), "{name}: {word}: {said}");
        }
        assert_eq!(r.board(), text.as_bytes(), "{name}");
        assert!(r.backups().is_empty(), "{name}");
        assert_eq!(r.marks(), facts, "{name}");
        r.assert_no_leftovers();
    }

    // The board is staged, with or without a further change; or it is gone.
    r.write(&marked);
    r.git(&["add", "docs/board.json"]);
    let staged = r.git(&["ls-files", "-s"]);
    for text in [r.board(), board_text(items()).into_bytes()] {
        fs::write(r.files().board, &text).unwrap();
        let (code, said) = r.restore();
        assert_eq!(code, 1, "{said}");
        assert!(said.contains("staged"), "{said}");
        assert_eq!((r.board(), r.backups().len()), (text, 0));
        assert_eq!(r.git(&["ls-files", "-s"]), staged);
    }
    r.git(&["reset", "-q"]);
    fs::remove_file(r.files().board).unwrap();
    let (code, said) = r.restore();
    assert_eq!(code, 1, "{said}");
    assert!(said.contains("docs/board.json"), "{said}");
    assert!(!r.files().board.exists());
}

/// What a person did before the monitor is partly covered by the mark on top of it.
#[test]
fn s_alert_07_8_person_changes_below_a_mark_stop() {
    type Change = fn(&mut Value);
    let rows: [(&str, Change); 4] = [
        ("light", |c| c["light"] = json!("Yellow")),
        ("time of the update", |c| {
            c["updatedAt"] = json!("2026-01-05T21:00:00Z");
        }),
        ("status", |c| c["status"] = json!("In Review")),
        ("note", |c| {
            c["notes"] = json!([{ "at": AT_3, "by": "dev", "text": "mine" }]);
        }),
    ];
    for (name, change) in rows {
        let r = Repo::new();
        r.edit(|b| change(&mut b["items"][0]));
        r.tick_at(AT_9);
        assert_eq!(r.card("RED")["light"], "Red", "{name}");
        let marked = r.board();
        let (code, text) = r.restore();
        assert_eq!(code, 1, "{name}: {text}");
        assert!(text.contains("RED"), "{name}: {text}");
        assert_eq!((r.board(), r.backups().len()), (marked, 0), "{name}");
    }
}

#[test]
fn s_alert_07_8_change_during_restore_stops() {
    type Change = fn(&Path);
    fn append(root: &Path, text: &str) {
        let mut file = File::options()
            .append(true)
            .open(root.join("docs/board.json"))
            .unwrap();
        file.write_all(text.as_bytes()).unwrap();
    }
    let rows: [(&str, Change); 6] = [
        ("a card", |root| {
            let path = root.join("docs/board.json");
            let text = fs::read_to_string(&path).unwrap();
            fs::write(path, text.replacen("a note", "my note", 1)).unwrap();
        }),
        ("one space", |root| append(root, " ")),
        ("the board is gone", |root| {
            fs::remove_file(root.join("docs/board.json")).unwrap();
        }),
        ("HEAD", |root| {
            git(root, &["commit", "-q", "--allow-empty", "-m", "x"]);
        }),
        ("staged", |root| {
            git(root, &["add", "docs/board.json"]);
        }),
        ("a merge", |root| {
            fs::write(root.join(".git/MERGE_HEAD"), "").unwrap();
        }),
    ];
    for (name, change) in rows {
        let r = Repo::marked();
        let root = r.work();
        let after: Rc<Cell<Option<Vec<u8>>>> = Rc::default();
        let seen = after.clone();
        let fake = Fake::at(AT_5).on(Step::BeforeSwap, move || {
            change(&root);
            seen.set(fs::read(root.join("docs/board.json")).ok());
        });
        let code = r.with_fake(&["board", "restore"], &fake, &mut Vec::new());
        assert_eq!(code, 2, "{name}");
        assert_eq!(fake.looks.get(), 2, "{name}");
        assert_eq!(fs::read(r.files().board).ok(), after.take(), "{name}");
        assert_eq!(r.backups().len(), 1, "{name}: the backup stays");
        if name != "the board is gone" {
            r.assert_no_leftovers();
        }
    }
}

/// The long look takes several calls of git; this happens after the last of them.
#[test]
fn s_alert_07_8_change_after_the_long_look_stops() {
    type Change = fn(&Path);
    let rows: [(&str, Change); 5] = [
        ("add", |root| {
            git(root, &["add", "docs/board.json"]);
        }),
        ("add and commit", |root| {
            git(root, &["add", "docs/board.json"]);
            git(root, &["commit", "-q", "-m", "board"]);
        }),
        ("empty commit", |root| {
            git(root, &["commit", "-q", "--allow-empty", "-m", "x"]);
        }),
        ("git is still at work", |root| {
            fs::write(root.join(".git/index.lock"), "").unwrap();
        }),
        ("edit", |root| {
            let mut file = File::options()
                .append(true)
                .open(root.join("docs/board.json"))
                .unwrap();
            file.write_all(b" ").unwrap();
        }),
    ];
    for (name, change) in rows {
        let r = Repo::marked();
        let root = r.work();
        let after: Rc<Cell<Option<Vec<u8>>>> = Rc::default();
        let seen = after.clone();
        let fake = Fake::at(AT_5).on(Step::BeforeLastLook, move || {
            change(&root);
            seen.set(fs::read(root.join("docs/board.json")).ok());
        });
        let code = r.with_fake(&["board", "restore"], &fake, &mut Vec::new());
        assert_eq!(code, 2, "{name}");
        assert_eq!(Some(r.board()), after.take(), "{name}");
        assert_eq!(r.backups().len(), 1, "{name}: the backup stays");
        r.assert_no_leftovers();
    }
}

/// Left behind by a git that was ended, it stays until somebody removes it.
#[test]
fn should_name_the_lock_of_git() {
    let r = Repo::marked();
    let marked = r.board();
    let lock = r.work().join(".git/index.lock");
    fs::write(&lock, "").unwrap();
    let (code, text) = r.restore();
    assert_eq!(code, 2, "{text}");
    for words in ["index.lock", "no git", "not put back"] {
        assert!(text.contains(words), "{words}: {text}");
    }
    assert!(!text.contains("changed meanwhile"), "{text}");
    assert_eq!(r.board(), marked);
    assert!(lock.exists(), "not the monitor's to remove");
    r.assert_no_leftovers();

    // Any other reason does not blame it.
    fs::remove_file(&lock).unwrap();
    let root = r.work();
    let fake = Fake::at(AT_5).on(Step::BeforeLastLook, move || {
        git(&root, &["commit", "-q", "--allow-empty", "-m", "x"]);
    });
    let args: Vec<OsString> = ["board", "restore", "--root"].map(OsString::from).into();
    let args = [args, vec![r.work().into()]].concat();
    let mut said = Vec::new();
    assert_eq!(run(&args, &fake, &mut Vec::new(), &mut said), 2);
    let said = String::from_utf8(said).unwrap();
    assert!(said.contains("changed meanwhile"), "{said}");
    assert!(!said.contains("index.lock"), "{said}");
}

#[test]
fn should_refuse_while_a_merge_or_rebase_is_not_finished() {
    let rows = [
        ("MERGE_HEAD", "merge"),
        ("rebase-merge", "rebase"),
        ("rebase-apply", "rebase"),
        ("CHERRY_PICK_HEAD", "cherry-pick"),
        ("REVERT_HEAD", "revert"),
        ("sequencer", "cherry-pick or revert"),
    ];
    let r = Repo::marked();
    let marked = r.board();
    for (file, word) in rows {
        let path = r.work().join(".git").join(file);
        fs::write(&path, "").unwrap();
        let (code, text) = r.restore();
        assert_eq!(code, 5, "{file}: {text}");
        assert!(text.contains(word), "{text}");
        assert_eq!((r.board(), r.backups().len()), (marked.clone(), 0));
        fs::remove_file(path).unwrap();
    }
    // A real one, stopped by a conflict in another file.
    r.restored();
    r.put("work", "file", "a");
    r.git(&["add", "file"]);
    r.git(&["commit", "-q", "-m", "a"]);
    r.git(&["switch", "-q", "-c", "topic", "HEAD~1"]);
    r.put("work", "file", "b");
    r.git(&["add", "file"]);
    r.git(&["commit", "-q", "-m", "b"]);
    assert!(!try_git(&r.work(), &["merge", "main"]).0);
    let (code, text) = r.restore();
    assert_eq!(code, 5, "{text}");
    assert!(text.contains("merge"), "{text}");
}

#[test]
fn should_refuse_what_cannot_be_compared() {
    // Not the top of a git folder.
    let r = Repo::marked();
    let marked = r.board();
    fs::rename(r.work().join(".git"), r.0.join("git")).unwrap();
    assert_eq!(r.restore().0, 5);
    fs::rename(r.0.join("git"), r.work().join(".git")).unwrap();

    // Without a usable memory nobody knows whose the marks are.
    let facts = fs::read(r.files().marks).unwrap();
    for text in [None, Some("{"), Some("")] {
        match text {
            None => fs::remove_file(r.files().marks).unwrap(),
            Some(text) => fs::write(r.files().marks, text).unwrap(),
        }
        let (code, said) = r.restore();
        assert_eq!(code, 1, "{said}");
        assert!(said.contains("marks.json"), "{said}");
        assert_eq!((r.board(), r.backups().len()), (marked.clone(), 0));
    }
    fs::write(r.files().marks, facts).unwrap();

    // The last commit has no board, or not one that can be read.
    r.push("no board");
    let git_marked = |r: &Repo| {
        assert_eq!(r.restore().0, 2);
        assert_eq!((r.board(), r.backups().len()), (marked.clone(), 0));
    };
    r.git(&["fetch", "-q", "origin"]);
    r.git(&["reset", "-q", "origin/main"]);
    git_marked(&r);
    r.git(&["rm", "-q", "--cached", "docs/board.json"]);
    r.git(&["commit", "-q", "-m", "gone"]);
    git_marked(&r);
}

// ---- 07-9 ----

#[test]
fn s_alert_07_9_dry_run() {
    let dry = ["board", "restore", "--dry-run"];
    // Only marks, still open from an interrupted write.
    let r = Repo::new();
    killed_at(&r, Step::Marked);
    assert_eq!(r.marks()["pending"].as_array().unwrap().len(), 3);
    fs::remove_file(r.files().lock).unwrap();
    let before = r.tree();
    let (code, text) = r.launch(&dry);
    assert_eq!(code, 0, "{text}");
    for word in [
        "RED",
        "YELLOW",
        "YELLOW-RED",
        "Green -> Red",
        "Green -> Yellow",
    ] {
        assert!(text.contains(word), "{word}: {text}");
    }
    assert!(!text.contains("DONE"), "{text}");
    assert!(text.contains("Close programs"), "{text}");
    assert!(r.tree() == before, "nothing is changed or made");
    assert!(!r.files().marks.with_file_name("backups").exists());

    // And changes of a person.
    r.edit(|b| {
        b["items"][3]["status"] = json!("QA");
        b["items"][1]["title"] = json!("mine");
        b["project"] = json!("mine");
    });
    let before = r.tree();
    let (code, text) = r.launch(&dry);
    assert_eq!(code, 1, "{text}");
    for word in ["Green -> Red", "DONE: status", "YELLOW: title", "project"] {
        assert!(text.contains(word), "{word}: {text}");
    }
    assert!(!text.contains("mine"), "fields are named, not repeated");
    assert!(r.tree() == before);

    // Nothing at all.
    let r = Repo::new();
    let before = r.tree();
    let (code, text) = r.launch(&dry);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("Nothing to put back"), "{text}");
    assert!(r.tree() == before);
}

// ---- the command ----

#[test]
fn should_work_whether_the_monitor_is_on_or_not() {
    for (mode, enabled) in [("write", false), ("observe", true)] {
        let r = Repo::marked();
        r.set(mode, enabled);
        r.restored();
        assert_eq!(r.git(&["status", "--porcelain"]), "");
    }
}

#[test]
fn should_refuse_other_arguments_without_repeating_them() {
    let r = Repo::marked();
    let before = r.tree();
    let rows: [&[&str]; 8] = [
        &["board"],
        &["board", "SECRET"],
        &["board", "restore", "SECRET"],
        &["board", "restore", "--force"],
        &["board", "restore", "--scheduled"],
        &["board", "restore", "--dry-run", "--dry-run"],
        &["board", "restore", "--root", "C:\\"],
        &["tick", "--dry-run"],
    ];
    for args in rows {
        let (code, text) = r.launch(args);
        assert_eq!(code, 1, "{args:?}: {text}");
        assert!(!text.contains("SECRET"), "{text}");
        assert!(r.tree() == before, "{args:?}");
    }
    for root in [&[][..], &["--root"], &["--root", "docs"]] {
        let done = Command::new(EXE)
            .args(["board", "restore"])
            .args(root)
            .output()
            .unwrap();
        assert_eq!(done.status.code(), Some(1));
        assert!(String::from_utf8(done.stderr).unwrap().contains("--root"));
    }
}

#[test]
fn should_explain_the_restore_in_the_help() {
    for args in [&["--help"][..], &["board", "restore", "--help"]] {
        let done = Command::new(EXE).args(args).output().unwrap();
        assert_eq!(done.status.code(), Some(0));
        let help = String::from_utf8(done.stdout).unwrap();
        for word in ["board restore --root", "backups", "Close programs"] {
            assert!(help.contains(word), "{word}: {help}");
        }
    }
}

/// Text from the board must not reach the terminal as commands to it.
#[test]
fn should_show_control_characters_of_the_board_escaped() {
    let r = Repo::marked();
    r.edit(|b| b["items"][3]["id"] = json!("\u{1b}[2J"));
    let (code, text) = r.restore();
    assert_eq!(code, 1);
    assert!(!text.contains('\u{1b}') && text.contains("[2J"), "{text}");
}
