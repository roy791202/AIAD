//! T21 (PD-ALERT-BOARD-GUARD-01): the monitor judges only a plain, current `main` and
//! changes nothing in git. Every repository is made here, with a bare one on the same
//! disk as `origin`; no server outside this computer is asked.
#![cfg(windows)]
mod common;
use common::{git, isolate, try_git};
use eluslot_alert_monitor::adapters::boardjson::BoardJsonFile;
use eluslot_alert_monitor::adapters::git_guard::{is_allowed, Git, GitError};
use eluslot_alert_monitor::adapters::github::FakeGitHub;
use eluslot_alert_monitor::adapters::runner::{run, Files, Outside, TOKEN_VAR};
use eluslot_alert_monitor::ports::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::io::Read;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime};

const EXE: &str = env!("CARGO_BIN_EXE_alert-monitor");
const BASELINE: &str = "2026-01-05T09:00:00Z";
const STALE: &str = "2026-01-05T10:00:00Z";
const NOW: &str = "2026-01-06T12:00:00Z";
const LAST_SUCCESS: &str = r#"{"lastSuccessTickAt":"2026-01-05T11:00:00Z"}"#;

fn board_text(items: Vec<Value>) -> String {
    let board = json!({ "version": 1, "project": "p", "updatedAt": STALE, "items": items });
    serde_json::to_string_pretty(&board).unwrap()
}
fn item(id: &str, pr: Option<u64>) -> Value {
    json!({
        "id": id, "level": "Task", "title": "t", "status": "In Progress", "light": "Green",
        "createdAt": "2026-01-01T00:00:00Z", "updatedAt": STALE,
        "prUrl": pr.map(|n| format!("https://github.com/owner/name/pull/{n}"))
    })
}

/// `work` is the Owner's folder, `other` somebody else's clone, `origin.git` GitHub.
struct Repo(PathBuf);
impl Repo {
    fn new(mode: &str) -> Self {
        isolate();
        std::env::remove_var(TOKEN_VAR);
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::SeqCst);
        let dir = format!("alert guard 看板 {}-{n}", std::process::id());
        let r = Self(std::env::temp_dir().join(dir));
        fs::create_dir_all(r.0.join("origin.git")).unwrap();
        git(&r.0.join("origin.git"), &["init", "-q", "--bare"]);
        git(&r.0, &["clone", "-q", "origin.git", "other"]);
        r.put(
            "other",
            "docs/board.json",
            &board_text(vec![item("T-1", None)]),
        );
        r.put("other", ".gitignore", "tools/board/runtime/\n");
        r.push("first");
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
    fn put(&self, clone: &str, file: &str, text: &str) {
        let path = self.0.join(clone).join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    /// Commit everything in `other` and push it.
    fn push(&self, message: &str) {
        let other = self.0.join("other");
        git(&other, &["add", "-A"]);
        git(&other, &["commit", "-q", "-m", message]);
        git(&other, &["push", "-q", "origin", "HEAD:refs/heads/main"]);
    }
    fn push_new_board(&self) {
        let items = vec![item("T-1", None), item("T-2", None)];
        self.put("other", "docs/board.json", &board_text(items));
        self.push("new board");
    }
    fn commit_in_work(&self, file: &str) {
        self.put("work", file, "x");
        git(&self.work(), &["add", file]);
        git(&self.work(), &["commit", "-q", "-m", file]);
    }
    fn board(&self) -> Vec<u8> {
        fs::read(self.files().board).unwrap()
    }
    fn is_marked(&self) -> bool {
        String::from_utf8(self.board()).unwrap().contains("\"Red\"")
    }
    fn state(&self) -> String {
        fs::read_to_string(self.files().state).unwrap()
    }
    fn last_run(&self) -> Value {
        let text = fs::read_to_string(self.files().last_run).expect("last-run.json");
        serde_json::from_str::<Value>(&text).unwrap()["manual"].clone()
    }
    fn command(&self, root: &Path) -> Command {
        let mut c = Command::new(EXE);
        c.arg("tick").arg("--root").arg(root);
        c
    }
    /// The real program, and the reason it recorded.
    fn launch(&self) -> (i32, String) {
        self.finish(&mut self.command(&self.work()))
    }
    fn finish(&self, c: &mut Command) -> (i32, String) {
        let done = c.output().unwrap();
        let text = String::from_utf8([done.stdout, done.stderr].concat()).unwrap();
        (done.status.code().unwrap(), text)
    }
    fn in_process(&self, fake: &Fake) -> (u8, String) {
        let args: [OsString; 3] = ["tick".into(), "--root".into(), self.work().into()];
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run(&args, fake, &mut out, &mut err);
        (code, String::from_utf8([out, err].concat()).unwrap())
    }
    /// Not judged: nothing written but the record of the run.
    fn assert_not_judged(&self, before: &[u8], reason: &str) {
        self.assert_judged("none", before, reason);
    }
    /// The board in the folder was not judged; `judged` says what was instead.
    fn assert_judged(&self, judged: &str, before: &[u8], reason: &str) {
        assert_eq!(self.board(), before, "{reason}");
        assert_eq!(self.state(), LAST_SUCCESS, "{reason}");
        assert!(!self.files().observed.exists(), "{reason}");
        let run = self.last_run();
        assert_eq!(run["judged"], judged, "{reason}");
        let recorded = run["reason"].as_str().unwrap();
        assert!(recorded.contains(reason), "{recorded} / {reason}");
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

struct At;
impl ClockPort for At {
    fn now_rfc3339(&self) -> String {
        NOW.into()
    }
}

type Event = Rc<dyn Fn()>;

/// The real board file; `event` happens right after it was read.
#[derive(Clone)]
struct Board(BoardJsonFile, Event);
impl BoardReadPort for Board {
    fn cards(&self) -> Result<Vec<CardView>, PortError> {
        let cards = self.0.cards();
        (self.1)();
        cards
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
        self.0.commit()
    }
}

struct Fake {
    event: Event,
    limit: Duration,
}
impl Fake {
    fn new(event: impl Fn() + 'static) -> Self {
        Self {
            event: Rc::new(event),
            limit: Duration::from_secs(30),
        }
    }
}
impl Outside for Fake {
    type Board = Board;
    type GitHub = FakeGitHub;
    fn clock(&self) -> Rc<dyn ClockPort> {
        Rc::new(At)
    }
    fn token(&self) -> Option<String> {
        None
    }
    fn git(&self, root: &Path) -> Git {
        Git::new(root).within(self.limit)
    }
    fn board(&self, path: &Path, clock: Rc<dyn ClockPort>) -> Board {
        Board(BoardJsonFile::new(path, clock), self.event.clone())
    }
    fn github(&self, repo: &str, _token: Option<String>) -> FakeGitHub {
        FakeGitHub::new().with_repo(repo)
    }
}

// ---- 07-1 ----

#[test]
fn s_alert_07_1_only_current_board_is_judged() {
    let newer = |r: &Repo| {
        r.put("other", "README", "x");
        r.push("other file");
    };
    let there_and_back = |r: &Repo| {
        let old = fs::read_to_string(r.0.join("other/docs/board.json")).unwrap();
        r.push_new_board();
        r.put("other", "docs/board.json", &old);
        r.push("back");
    };
    type Change<'a> = (&'a str, &'a dyn Fn(&Repo), i32);
    let rows: [Change; 5] = [
        ("same commit", &|_| {}, 0),
        ("newer, same board", &newer, 0),
        ("board changed and changed back", &there_and_back, 0),
        ("different board", &Repo::push_new_board, 6),
        (
            "board deleted on main",
            &|r| {
                fs::remove_file(r.0.join("other/docs/board.json")).unwrap();
                r.push("gone");
            },
            2,
        ),
    ];
    for (name, change, code) in rows {
        let r = Repo::new("write");
        change(&r);
        let before = r.board();
        let (got, text) = r.launch();
        assert_eq!(got, code, "{name}: {text}");
        assert_eq!(r.is_marked(), code == 0, "{name}");
        if code != 0 {
            // The board of main is judged instead (S-ALERT-07-10), if there is one (07-11).
            let (judged, reason) = match code {
                6 => ("main, read only", "the board is out of date"),
                _ => ("none", "the board of main on GitHub could not be used"),
            };
            r.assert_judged(judged, &before, reason);
            assert!(text.contains("git pull --ff-only"), "{text}");
            // Once the Owner has updated, it goes on.
            if name == "different board" {
                git(&r.work(), &["pull", "-q", "--ff-only"]);
                assert_eq!(r.launch().0, 0);
                assert!(r.is_marked());
            }
        } else {
            assert_ne!(r.state(), LAST_SUCCESS, "{name}");
        }
    }
}

/// `origin/main` as last known equals the last commit in every row.
#[test]
fn s_alert_07_1_fetch_failure_is_not_current() {
    let no_folder = |r: &Repo| fs::rename(r.0.join("origin.git"), r.0.join("away")).unwrap();
    let no_origin = |r: &Repo| {
        git(&r.work(), &["config", "remote.origin.url", ""]);
    };
    let locked = |r: &Repo| {
        r.put("other", "README", "x");
        r.push("other file");
        r.put("work", ".git/refs/remotes/origin/main.lock", "");
    };
    type Change<'a> = (&'a str, &'a dyn Fn(&Repo));
    let rows: [Change; 3] = [
        ("folder gone", &no_folder),
        ("no address", &no_origin),
        ("ref locked", &locked),
    ];
    for (name, change) in rows {
        let r = Repo::new("write");
        change(&r);
        let before = r.board();
        let (code, text) = r.launch();
        assert_eq!(code, 2, "{name}: {text}");
        r.assert_not_judged(&before, "main on GitHub could not be read");
        assert!(text.contains("git fetch origin"), "{text}");
    }
}

/// A server on this computer that takes the call and never answers.
#[test]
fn s_alert_07_1_fetch_that_takes_too_long_is_ended() {
    let r = Repo::new("write");
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("git://{}/x", server.local_addr().unwrap());
    git(&r.work(), &["config", "remote.origin.url", &url]);
    let before = r.board();
    let mut fake = Fake::new(|| {});
    fake.limit = Duration::from_secs(3);
    let start = Instant::now();
    let (code, text) = r.in_process(&fake);
    assert_eq!(code, 2, "{text}");
    assert!(start.elapsed() < Duration::from_secs(20));
    r.assert_not_judged(&before, "did not answer in time");
    // It was asked, and the caller is gone: its end of the connection is closed.
    server.set_nonblocking(true).unwrap();
    let (mut call, _) = server.accept().expect("a call");
    call.set_nonblocking(false).unwrap();
    call.set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    if let Err(e) = call.read_to_end(&mut Vec::new()) {
        assert_eq!(e.kind(), std::io::ErrorKind::ConnectionReset, "{e}");
    }
}

#[test]
fn s_alert_07_1_observe_checks_too() {
    let r = Repo::new("observe");
    r.push_new_board();
    let old = json!({ "cards": [] }).to_string();
    fs::write(r.files().observed, &old).unwrap();
    let before = r.board();
    let (code, text) = r.in_process(&Fake::new(|| {}));
    assert_eq!(code, 6, "{text}");
    assert_eq!(fs::read_to_string(r.files().observed).unwrap(), old);
    assert_eq!((r.board(), r.state()), (before, LAST_SUCCESS.into()));
}

// ---- 07-2 ----

/// Two commits that change one line differently, the second on branch `side`.
/// `git replace` shows another commit in place of the last one.
#[test]
fn should_not_be_deceived_by_a_replaced_commit() {
    let r = Repo::new("write");
    r.push_new_board();
    let work = r.work();
    git(&work, &["fetch", "-q"]);
    git(&work, &["replace", "HEAD", "origin/main"]);
    let id = |object: &str| git(&work, &["rev-parse", object]);
    assert_eq!(
        id("HEAD:docs/board.json"),
        id("origin/main:docs/board.json"),
        "the trap works"
    );
    let before = r.board();
    let (code, text) = r.launch();
    assert_eq!(code, 6, "{text}");
    r.assert_judged("main, read only", &before, "out of date");
}

fn two_sides(r: &Repo) {
    let w = r.work();
    git(&w, &["switch", "-q", "-c", "side"]);
    r.commit_in_work("same.txt");
    git(&w, &["switch", "-q", "main"]);
    r.put("other", "same.txt", "y");
    r.push("their line");
    git(&w, &["pull", "-q", "--ff-only"]);
}
fn conflict(r: &Repo, args: &[&str]) {
    let (ok, text) = try_git(&r.work(), args);
    assert!(!ok && text.to_lowercase().contains("conflict"), "{text}");
}

#[test]
fn s_alert_07_2_not_a_plain_main() {
    type Change = fn(&Repo);
    let rows: [(&str, Change); 11] = [
        ("another branch", |r| {
            git(&r.work(), &["switch", "-q", "-c", "topic"]);
        }),
        ("no branch", |r| {
            git(&r.work(), &["switch", "-q", "--detach"]);
        }),
        ("not on GitHub", |r| r.commit_in_work("local.txt")),
        // What the board server does with a light it finds.
        ("not on GitHub", |r| {
            fs::write(r.files().board, board_text(vec![])).unwrap();
            git(&r.work(), &["commit", "-q", "-am", "board: auto"]);
        }),
        ("a merge is not finished", |r| {
            two_sides(r);
            conflict(r, &["merge", "side"]);
        }),
        ("a rebase is not finished", |r| {
            two_sides(r);
            git(&r.work(), &["switch", "-q", "side"]);
            conflict(r, &["rebase", "main"]);
        }),
        ("a rebase is not finished", |r| {
            two_sides(r);
            git(&r.work(), &["switch", "-q", "side"]);
            conflict(r, &["rebase", "--apply", "main"]);
        }),
        ("a cherry-pick is not finished", |r| {
            two_sides(r);
            conflict(r, &["cherry-pick", "side"]);
        }),
        ("a revert is not finished", |r| {
            r.put("other", "same.txt", "1");
            r.push("one");
            r.put("other", "same.txt", "2");
            r.push("two");
            git(&r.work(), &["pull", "-q", "--ff-only"]);
            conflict(r, &["revert", "--no-edit", "HEAD~1"]);
        }),
        ("not the top", |r| {
            // The project folder has no repository of its own but lies in one.
            let away = r.0.join("away.git");
            fs::rename(r.work().join(".git"), away).unwrap();
            git(&r.0, &["init", "-q"]);
        }),
        ("main has no commit", |r| {
            fs::rename(r.work().join(".git"), r.0.join("away.git")).unwrap();
            git(&r.work(), &["init", "-q"]);
        }),
    ];
    for (reason, change) in rows {
        let r = Repo::new("write");
        change(&r);
        let before = r.board();
        let (code, text) = r.launch();
        assert_eq!(code, 5, "{reason}: {text}");
        r.assert_not_judged(&before, reason);
        assert!(text.contains("git ") || text.contains("--root"), "{text}");
    }
}

#[test]
fn s_alert_07_2_no_repository_at_all() {
    let r = Repo::new("write");
    fs::rename(r.work().join(".git"), r.0.join("away.git")).unwrap();
    let before = r.board();
    let (code, text) = r.launch();
    assert_eq!(code, 5, "{text}");
    r.assert_not_judged(&before, "not the top");
}

/// Development happens in linked folders; they have another branch checked out.
#[test]
fn should_refuse_a_linked_working_folder_on_another_branch() {
    let r = Repo::new("write");
    let linked = r.0.join("linked");
    let path = linked.to_str().unwrap();
    git(&r.work(), &["worktree", "add", "-q", "-b", "topic", path]);
    let own = Files::under(&linked);
    fs::create_dir_all(own.config.parent().unwrap()).unwrap();
    fs::copy(r.files().config, &own.config).unwrap();
    fs::copy(r.files().baseline, &own.baseline).unwrap();
    common::empty_marks(&own.marks);
    let (code, text) = r.finish(&mut r.command(&linked));
    assert_eq!(code, 5, "{text}");
    assert!(text.contains("another branch"), "{text}");
    // An unfinished merge there does not concern the main folder.
    fs::write(r.work().join(".git/worktrees/linked/MERGE_HEAD"), "x").unwrap();
    assert_eq!(r.launch().0, 0);
}

// ---- 07-3 ----

/// Every file with its bytes and modification time.
fn snapshot(root: &Path) -> BTreeMap<String, (Vec<u8>, SystemTime)> {
    fn walk(dir: &Path, root: &Path, out: &mut BTreeMap<String, (Vec<u8>, SystemTime)>) {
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
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

/// Commit and name below `place` of every ref there.
fn refs_in(repo: &Path, place: &str) -> Vec<String> {
    let all = git(
        repo,
        &["for-each-ref", "--format=%(objectname) %(refname)", place],
    );
    all.lines().map(|l| l.replacen(place, "", 1)).collect()
}

/// Where refs are: of the Owner, and the monitor's own copy of GitHub's branches.
const HEADS: &str = "refs/heads/";
const REMOTES: &str = "refs/remotes/";
const TAGS: &str = "refs/tags/";
const OWN_COPY: &str = "refs/alert-monitor/heads/";

/// The refs of `work`. After a run only `origin/main` and the copy may differ, and both
/// are exactly what GitHub has.
struct Refs([Vec<String>; 3]);
impl Refs {
    fn of(r: &Repo) -> Self {
        Self([HEADS, REMOTES, TAGS].map(|place| refs_in(&r.work(), place)))
    }
    fn assert_kept(&self, r: &Repo, name: &str) {
        let [heads, remotes, tags] = &self.0;
        let (w, github) = (r.work(), r.0.join("origin.git"));
        assert_eq!(refs_in(&w, HEADS), *heads, "{name}");
        assert_eq!(refs_in(&w, TAGS), *tags, "{name}");
        let main = git(&github, &["rev-parse", "refs/heads/main"]);
        let current = |line: &String| match line.ends_with(" origin/main") {
            true => format!("{main} origin/main"),
            false => line.clone(),
        };
        let expected: Vec<String> = remotes.iter().map(current).collect();
        assert_eq!(refs_in(&w, REMOTES), expected, "{name}");
        assert_eq!(refs_in(&w, OWN_COPY), refs_in(&github, HEADS), "{name}");
        let places = [HEADS, REMOTES, TAGS, OWN_COPY];
        for line in refs_in(&w, "refs/") {
            let line = line.replacen(' ', " refs/", 1);
            let known = |place: &&str| line.contains(&format!(" {place}"));
            assert!(places.iter().any(known), "{name}: {line}");
        }
    }
}

#[test]
fn s_alert_07_3_git_state_unchanged() {
    let r = Repo::new("write");
    let w = r.work();
    git(&w, &["branch", "topic"]);
    git(&w, &["tag", "kept"]);
    git(&w, &["remote", "set-head", "origin", "--delete"]);
    r.put("work", ".gitignore", "tools/board/runtime/\nchanged\n");
    r.put("work", "staged.txt", "x");
    git(&w, &["add", "staged.txt"]);
    r.put("work", "untracked.txt", "x");
    let start = snapshot(&w);
    let (refs, all) = (git(&w, &["show-ref"]), Refs::of(&r));
    let mut moved = false;
    for (name, code) in [("marks", 0), ("degraded", 3), ("out of date", 6)] {
        match name {
            "degraded" => {
                let items = vec![item("T-1", None), item("T-9", Some(1))];
                fs::write(r.files().board, board_text(items)).unwrap();
            }
            "out of date" => {
                r.push_new_board();
                git(
                    &r.0.join("other"),
                    &[
                        "push",
                        "-q",
                        "origin",
                        "HEAD:refs/heads/new",
                        "HEAD:refs/tags/v1",
                    ],
                );
                moved = true;
            }
            _ => {}
        }
        let (got, text) = r.launch();
        assert_eq!(got, code, "{name}: {text}");
        let now = snapshot(&w);
        for file in start.keys().chain(now.keys()) {
            let expected = file == "docs/board.json"
                || file.starts_with("tools/board/runtime/alert-monitor/")
                || file.starts_with(".git/objects/") && now.contains_key(file)
                // What is in them is compared below.
                || file.starts_with(&format!(".git/{OWN_COPY}"))
                || moved && file.ends_with("refs/remotes/origin/main");
            assert!(
                expected || start.get(file) == now.get(file),
                "{name}: {file}"
            );
        }
        assert!(!w.join(".git/FETCH_HEAD").exists());
        all.assert_kept(&r, name);
    }
    assert_ne!(git(&w, &["show-ref"]), refs, "only here origin/main moved");
    let status = git(&w, &["status", "--porcelain"]);
    let expected = " M .gitignore\n M docs/board.json\nA  staged.txt\n?? untracked.txt";
    assert_eq!(status, expected.trim());
}

/// The Owner's own fetch settings also move other refs; the monitor's fetch must not.
#[test]
fn s_alert_07_3_fetch_settings_move_no_other_ref() {
    let r = Repo::new("observe");
    let w = r.work();
    for (key, value) in [
        ("remote.origin.fetch", "+refs/heads/*:refs/heads/copy/*"),
        (
            "remote.origin.fetch",
            "+refs/heads/main:refs/remotes/mine/main",
        ),
    ] {
        git(&w, &["config", "--add", key, value]);
    }
    git(&w, &["config", "fetch.prune", "true"]);
    // It follows `origin/main` by itself.
    git(&w, &["remote", "set-head", "origin", "--delete"]);
    git(&w, &["branch", "copy/main"]);
    git(&w, &["branch", "copy/kept"]);
    git(&w, &["tag", "kept"]);
    let (before, remote) = (Refs::of(&r), "refs/remotes/origin/main");
    let old = git(&w, &["rev-parse", remote]);
    r.put("other", "README", "x");
    r.push("other file");
    let (code, text) = r.launch();
    assert_eq!(code, 0, "{text}");
    assert_ne!(git(&w, &["rev-parse", remote]), old, "it was fetched");
    before.assert_kept(&r, "own settings");
}

#[test]
fn s_alert_07_3_git_allow_list() {
    let nowhere = Git::new("C:/no such folder");
    let fetch = "fetch --refmap= --no-tags --no-write-fetch-head --no-recurse-submodules \
                 --no-auto-maintenance origin +refs/heads/main:refs/remotes/origin/main";
    for line in [
        fetch,
        "rev-parse --show-toplevel",
        "rev-parse --verify -q HEAD",
        "rev-parse --git-path MERGE_HEAD --git-path sequencer",
        "symbolic-ref -q HEAD",
        "merge-base --is-ancestor a b",
        "cat-file blob HEAD:docs/board.json",
        "diff --cached --quiet",
        "diff --cached --quiet -- docs/board.json",
    ] {
        let args: Vec<_> = line.split_whitespace().collect();
        assert!(is_allowed(&args), "{line}");
        assert_ne!(nowhere.run(&args), Err(GitError::NotAllowed), "{line}");
    }
    let refused = [
        "",
        "commit -m x",
        "push",
        "pull --ff-only",
        "reset --hard",
        "checkout main",
        "switch main",
        "restore docs/board.json",
        "stash",
        "add docs/board.json",
        "merge origin/main",
        "rebase main",
        "clean -fd",
        "gc",
        "config --list",
        "update-ref refs/heads/main HEAD",
        "worktree list",
        "status",
        "-c alias.x=!calc x",
        // The same names, but not only reading, or running something.
        "fetch",
        "fetch origin",
        "fetch --all",
        &fetch.replace("--refmap= ", ""),
        &fetch.replace("--no-tags", "--tags"),
        &fetch.replace("--no-write-fetch-head ", ""),
        &fetch.replace(" origin ", " upstream "),
        &fetch.replace("+refs/heads/main:", "+refs/heads/*:"),
        &fetch.replace("refs/remotes/origin/main", "refs/heads/main"),
        &format!("{fetch} --upload-pack=calc"),
        "symbolic-ref HEAD refs/heads/topic",
        "symbolic-ref -d HEAD",
        "symbolic-ref -q HEAD refs/heads/topic",
        "rev-parse",
        "rev-parse --verify -q --parseopt",
        "rev-parse --git-path",
        "merge-base a b",
        "merge-base --is-ancestor a --all",
        "cat-file --textconv HEAD:x",
        "cat-file --filters HEAD:x",
        "cat-file blob --batch",
        "diff",
        "diff --cached",
        "diff --cached --quiet --ext-diff",
        "diff --cached --quiet --output=x",
        "diff --cached --quiet --",
    ];
    for line in refused {
        let args: Vec<_> = line.split_whitespace().collect();
        assert!(!is_allowed(&args), "{line}");
        assert_eq!(nowhere.run(&args), Err(GitError::NotAllowed), "{line}");
    }
}

#[test]
fn s_alert_07_3_branch_change_stops_writes() {
    type Change = fn(&Path);
    let rows: [(&str, Change); 5] = [
        ("changed during the check", |w| {
            git(w, &["switch", "-q", "-c", "topic"]);
        }),
        ("changed during the check", |w| {
            git(w, &["commit", "-q", "--allow-empty", "-m", "x"]);
        }),
        ("changed during the check", |w| {
            git(w, &["switch", "-q", "--detach"]);
        }),
        ("a rebase is not finished", |w| {
            fs::create_dir(w.join(".git/rebase-merge")).unwrap();
        }),
        ("a merge is not finished", |w| {
            fs::write(w.join(".git/MERGE_HEAD"), "x").unwrap();
        }),
    ];
    for mode in ["write", "observe"] {
        for (reason, change) in rows {
            let r = Repo::new(mode);
            let (before, work) = (r.board(), r.work());
            let (code, text) = r.in_process(&Fake::new(move || change(&work)));
            assert_eq!(code, 5, "{reason}: {text}");
            r.assert_not_judged(&before, reason);
            let near = fs::read_dir(r.work().join("docs")).unwrap().count();
            assert_eq!(near, 1, "no temporary file is left");
        }
        // Without a change the same run writes.
        let r = Repo::new(mode);
        assert_eq!(r.in_process(&Fake::new(|| {})).0, 0);
        assert!(r.is_marked() || r.files().observed.exists());
    }
}

/// The address uses ssh, so git starts a program of ours that writes down what git
/// hands on and how git itself was started. Git calls it twice: with `-G`, to learn
/// which ssh it is, and then to connect. Only the second call is written down: the list
/// of programs takes seconds, and twice that under load outlasts the limit of the fetch.
#[test]
fn s_alert_07_3_git_gets_no_token() {
    let r = Repo::new("write");
    let seen = r.0.join("seen");
    fs::create_dir(&seen).unwrap();
    // Written under other names first, so that what is there is complete.
    let script = "[ \"$1\" = -G ] && exit 1\nenv > env.tmp\n\
        powershell.exe -NoProfile -Command \"Get-CimInstance Win32_Process \
        -Filter 'Name=\\\"git.exe\\\"' | ForEach-Object CommandLine\" > lines.tmp 2> error.txt\n\
        mv lines.tmp lines.txt\nmv env.tmp env.txt\nexit 1\n";
    let dump = seen.join("dump.sh");
    let here = seen.to_str().unwrap().replace('\\', "/");
    fs::write(&dump, format!("cd '{here}'\n{script}")).unwrap();
    let url = "ssh://example.invalid/x";
    git(&r.work(), &["config", "remote.origin.url", url]);
    let secrets = [
        (TOKEN_VAR, "ghp_SECRETaaaa"),
        ("ALERT_MONITOR_TELEGRAM_TOKEN", "SECRETbbbb"),
        ("ALERT_MONITOR_TELEGRAM_CHAT_ID", "SECRETcccc"),
    ];
    let ssh = format!("sh '{here}/dump.sh'");
    let (code, text) = r.finish(
        r.command(&r.work())
            .envs(secrets)
            .env("GIT_SSH_COMMAND", ssh)
            .env("GIT_OPTIONAL_LOCKS", "1"),
    );
    assert_eq!(code, 2, "{text}");
    let read =
        |name: &str| fs::read(seen.join(name)).map(|b| String::from_utf8_lossy(&b).into_owned());
    let error = read("error.txt");
    let env = read("env.txt").unwrap_or_else(|_| {
        let reason = r.last_run()["reason"].clone();
        panic!("our program did not finish: {reason}, {error:?}")
    });
    for set in [
        "GIT_OPTIONAL_LOCKS=0",
        "GIT_TERMINAL_PROMPT=0",
        "GCM_INTERACTIVE=never",
    ] {
        assert!(env.lines().any(|l| l == set), "{set}");
    }
    let lines = read("lines.txt").unwrap();
    // The fetch of this test, not that of another one running at the same time.
    let work = r.work();
    let ours = work.to_str().unwrap().rsplit(' ').next().unwrap();
    let is_our_fetch = |l: &str| l.contains(ours) && l.contains("--no-write-fetch-head");
    assert!(
        lines.lines().any(is_our_fetch),
        "{ours}: {lines:?} {error:?}"
    );
    for text in [env, lines, text] {
        assert!(!text.contains("SECRET") && !text.contains("ALERT_MONITOR_TELEGRAM"));
    }
}

/// Settings of the repository that name programs, directly and through an include.
#[test]
fn should_start_nothing_that_the_repository_names() {
    let r = Repo::new("write");
    let w = r.work();
    let ran = r.0.join("ran");
    fs::create_dir(&ran).unwrap();
    let place = ran.to_str().unwrap().replace('\\', "/");
    let mark = |name: &str| format!("touch '{place}/{name}'; ");
    let hook = |name: &str| format!("#!/bin/sh\n{}", mark(name));
    for name in ["reference-transaction", "post-index-change", "pre-auto-gc"] {
        r.put("work", &format!(".git/hooks/{name}"), &hook("default-hook"));
        r.put("work", &format!(".git/named/{name}"), &hook("named-hook"));
    }
    let upload = format!("{}git-upload-pack", mark("uploadpack"));
    let set = |key: &str, value: &str| {
        git(&w, &["config", "--file", ".git/more", key, value]);
    };
    set("core.fsmonitor", &mark("fsmonitor"));
    set("core.hooksPath", ".git/named");
    set("core.pager", &mark("pager"));
    set("pager.rev-parse", &mark("pager"));
    set("diff.external", &mark("diff"));
    set("alias.rev-parse", &format!("!{}", mark("alias")));
    set("alias.fetch", &format!("!{}", mark("alias")));
    set("remote.origin.uploadpack", &upload);
    set("fetch.writeCommitGraph", "true");
    git(&w, &["config", "include.path", "more"]);
    r.put("other", "README", "x");
    r.push("other file");
    let (code, text) = r.launch();
    assert_eq!(code, 0, "{text}");
    assert!(r.is_marked());
    let started = || fs::read_dir(&ran).unwrap().count();
    assert_eq!(started(), 0, "{:?}", fs::read_dir(&ran).unwrap().next());
    assert!(!w.join(".git/objects/info/commit-graphs").exists());
    // The trap works: plain git walks into it.
    r.put("other", "README", "y");
    r.push("again");
    git(&w, &["fetch", "-q"]);
    git(&w, &["status"]);
    assert!(started() >= 3, "{}", started());
}

/// `where.exe` stands in for a planted program: it ends with an error.
#[test]
fn should_not_run_a_git_program_from_the_project_or_the_current_folder() {
    let r = Repo::new("write");
    let w = r.work();
    let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
    for place in ["git.exe", "docs/git.exe", "tools/git.exe"] {
        r.put("work", place, "");
        fs::copy(system.join("where.exe"), w.join(place)).unwrap();
    }
    let door = r.0.join("door");
    junction(&door, &w);
    let real = std::env::var_os("PATH").unwrap();
    let bad = [
        PathBuf::from("."),
        "docs".into(),
        w.clone(),
        w.join("tools"),
        door,
    ];
    let all = bad.iter().cloned().chain(std::env::split_paths(&real));
    let path = std::env::join_paths(all).unwrap();
    let (code, text) = r.finish(r.command(&w).current_dir(&w).env("PATH", path));
    assert_eq!(code, 0, "{text}");
    assert!(r.is_marked());

    // The current folder is not looked in either when it is not the project.
    let elsewhere = r.0.join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    fs::copy(w.join("git.exe"), elsewhere.join("git.exe")).unwrap();
    let all = std::iter::once(".".into()).chain(std::env::split_paths(&real));
    let path = std::env::join_paths(all).unwrap();
    let (code, text) = r.finish(r.command(&w).current_dir(&elsewhere).env("PATH", path));
    assert_eq!(code, 0, "{text}");

    let r2 = Repo::new("write");
    let before = r2.board();
    let only = std::env::join_paths([r2.work(), system]).unwrap();
    fs::copy(w.join("git.exe"), r2.work().join("git.exe")).unwrap();
    let (code, text) = r2.finish(r2.command(&r2.work()).current_dir(&w).env("PATH", only));
    assert_eq!(code, 2, "{text}");
    r2.assert_not_judged(&before, "git could not be found");
}

#[test]
fn should_not_be_led_to_another_repository_by_variables() {
    let (r, other) = (Repo::new("write"), Repo::new("write"));
    git(&r.work(), &["switch", "-q", "-c", "topic"]);
    let theirs = other.work();
    let (code, text) = r.finish(
        r.command(&r.work())
            .env("GIT_DIR", theirs.join(".git"))
            .env("GIT_WORK_TREE", r.work())
            .env("GIT_COMMON_DIR", theirs.join(".git"))
            .env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", "core.worktree")
            .env("GIT_CONFIG_VALUE_0", &theirs),
    );
    assert_eq!(code, 5, "{text}");
    assert!(text.contains("another branch"), "{text}");
}

fn junction(from: &Path, to: &Path) {
    let done = Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .args([from, to])
        .output()
        .unwrap();
    assert!(done.status.success(), "{done:?}");
}

/// The folders of these tests have spaces and Chinese characters in their names.
#[test]
fn should_accept_a_junction_to_the_project_folder() {
    let r = Repo::new("write");
    let door = r.0.join("捷徑 door");
    junction(&door, &r.work());
    let (code, text) = r.finish(&mut r.command(&door));
    assert_eq!(code, 0, "{text}");
    assert!(r.is_marked());
    fs::remove_dir(&door).unwrap();
}

// ---- what the Owner is told ----

/// Left over from T19: which of the two files was the problem.
#[test]
fn should_tell_an_unreadable_board_from_an_unusable_record() {
    let r = Repo::new("observe");
    let board = r.board();
    fs::write(r.files().board, "{").unwrap();
    assert_eq!(r.launch().0, 2);
    let reason = r.last_run()["reason"].to_string();
    assert!(reason.contains("board") && !reason.contains("observed"));
    fs::write(r.files().board, board).unwrap();
    fs::write(r.files().observed, "{").unwrap();
    assert_eq!(r.launch().0, 2);
    let reason = r.last_run()["reason"].to_string();
    assert!(!reason.contains("board") && reason.contains("observed.json"));
}

#[test]
fn should_explain_the_new_exit_codes_and_still_warn() {
    let done = Command::new(EXE).arg("--help").output().unwrap();
    let help = String::from_utf8(done.stdout).unwrap();
    for word in ["  5  ", "  6  ", "git fetch", "git pull --ff-only"] {
        assert!(help.contains(word), "{word}: {help}");
    }
    assert!(help.contains("Do not use it on a real board yet"), "{help}");
    assert!(!help.contains("not check first"), "{help}");
}
