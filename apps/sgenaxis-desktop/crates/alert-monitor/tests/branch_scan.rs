//! T25 (PD-ALERT-BRANCH-SCAN-01): which branches there are and which Task each one
//! belongs to. Every repository is made here, with a bare one on the same disk as
//! `origin`; no server outside this computer is asked.
#![cfg(windows)]
mod common;
use common::git;
use eluslot_alert_monitor::adapters::git_branches::{scan, BranchScan, ScanError, Skipped};
use eluslot_alert_monitor::adapters::git_guard::{is_allowed, Git, GitError};
use eluslot_alert_monitor::core::rules::branch_task::{
    drop_unstarted, task_of_branch, Branch, MainTask, PullTitle,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

// ---- 08-2: names only, no git ----

const DEMO: [&str; 2] = ["PD-DEMO-01", "PD-DEMO-02"];

fn open(title: &str) -> PullTitle<'_> {
    PullTitle { title, open: true }
}

#[test]
fn s_alert_08_2_task_of_branch() {
    let closed = PullTitle {
        title: "PD-DEMO-01",
        open: false,
    };
    let one = Some("PD-DEMO-01");
    type Row<'a> = (&'a str, &'a [PullTitle<'a>], Option<&'a str>);
    let rows: [Row; 19] = [
        // The table of the feature.
        ("feature/pd-demo-01-add-button", &[], one),
        ("claude/pd-demo-01-dbea61", &[], one),
        (
            "claude/funny-name-9a2e48",
            &[open("feat: x [PD-DEMO-01]")],
            one,
        ),
        ("feature/pd-demo-012-other", &[], None),
        ("worktree-agent-a795c429c152e40af", &[], None),
        ("docs/pd-demo-01-and-pd-demo-02", &[], None),
        ("feature/pd-demo-01-x", &[open("PD-DEMO-02")], None),
        // Where an id may stand.
        ("Feature/Pd-DEMO-01", &[], one),
        ("PD-DEMO-01", &[], one),
        ("pd-demo-01_x", &[], one),
        ("feature/xpd-demo-01", &[], None),
        ("工單pd-demo-01修正", &[], one),
        ("pd-demo-01/pd-demo-01", &[], one),
        // Titles.
        ("feature/pd-demo-01-x", &[open("fix [pd-demo-01]")], one),
        ("feature/pd-demo-01-x", &[open("no id")], one),
        ("x", &[open("PD-DEMO-01 and PD-DEMO-02")], None),
        (
            "feature/pd-demo-01-x",
            &[open("PD-DEMO-01 and PD-DEMO-02")],
            None,
        ),
        ("x", &[open("PD-DEMO-01"), open("PD-DEMO-02")], None),
        ("x", &[closed], None),
    ];
    for (branch, pulls, task) in rows {
        assert_eq!(task_of_branch(branch, pulls, &DEMO), task, "{branch}");
        assert_eq!(task_of_branch(branch, pulls, &[]), None, "{branch}");
    }
}

#[test]
fn should_take_the_longer_of_two_ids_at_the_same_place() {
    let ids = ["PD-A-01", "PD-A-01-FIX", "A-01"];
    let task = |name: &str| task_of_branch(name, &[], &ids);
    assert_eq!(task("feature/pd-a-01-fix-2"), Some("PD-A-01-FIX"));
    assert_eq!(task("feature/pd-a-01-x"), Some("PD-A-01"));
    assert_eq!(task("feature/a-01"), Some("A-01"));
    // Elsewhere in the name the shorter one counts for itself.
    assert_eq!(task("pd-a-01-fix/pd-a-01"), None);
    // Neither contains the other.
    assert_eq!(task_of_branch("a-b-c", &[], &["A-B", "B-C"]), None);
    // An entry without an id, and one that is there twice.
    let odd = ["", "PD-A-01", "PD-A-01"];
    assert_eq!(task_of_branch("pd-a-01", &[], &odd), Some("PD-A-01"));
}

/// The kinds of names 03 §3.5 found in this project.
#[test]
fn s_alert_08_2_real_branch_names() {
    let ids = [
        "PD-ALERT-BRANCH-SCAN-01",
        "PD-ALERT-GUARD-CHECK-01",
        "PD-DA-SHELL-01",
        "PD-BASELINE-GAP-DOC-01",
        "PD-RELEASE-REC-01",
    ];
    for (name, task) in [
        ("feature/pd-alert-branch-scan-01-refs", Some(ids[0])),
        ("claude/pd-alert-guard-check-01-0a1b2c", Some(ids[1])),
        ("claude/accept-pd-da-shell-01", Some(ids[2])),
        ("docs/PD-BASELINE-GAP-DOC-01", Some(ids[3])),
        ("review/PD-RELEASE-REC-01", Some(ids[4])),
        ("worktree-agent-a795c429c152e40af", None),
        ("claude/tdd-feature-testing-limits-098985", None),
        ("cursor/setup-dev-environment-1a2b", None),
        ("pr-150-verify", None),
        // Its card is not on the board of main yet.
        ("feature/PD-GIT-SPARSE-CORE-01", None),
    ] {
        assert_eq!(task_of_branch(name, &[], &ids), task, "{name}");
    }
}

// ---- a repository ----

const OLD: i64 = 1_767_600_000;
const NEW: i64 = OLD + 3_600;
const NAME: &str = "feature/pd-demo-01-x";

/// Git at a chosen committer time. The author time is a different one.
fn git_at(dir: &Path, at: i64, args: &[&str]) {
    common::isolate();
    let who = ["AUTHOR", "COMMITTER"].map(|w| (format!("GIT_{w}_NAME"), "Test"));
    let mail = ["AUTHOR", "COMMITTER"].map(|w| (format!("GIT_{w}_EMAIL"), "t@example.invalid"));
    let done = Command::new("git")
        .envs(who)
        .envs(mail)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_COMMITTER_DATE", format!("{at} +0800"))
        .env("GIT_AUTHOR_DATE", format!("{} +0000", at - 999_999))
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("git");
    assert!(done.status.success(), "git {args:?}: {done:?}");
}

fn item(id: &str, level: &str, status: &str) -> Value {
    json!({ "id": id, "level": level, "status": status, "updatedAt": "2026-01-05T10:00:00+08:00" })
}

/// `work` is the Owner's folder, `linked` a second one of the same repository,
/// `other` somebody else's clone and `origin.git` GitHub.
struct Repo(PathBuf);
impl Repo {
    fn new() -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::SeqCst);
        let dir = format!("alert scan 分支 {}-{n}", std::process::id());
        let r = Self(std::env::temp_dir().join(dir));
        fs::create_dir_all(r.dir("origin.git")).unwrap();
        git(&r.dir("origin.git"), &["init", "-q", "--bare"]);
        git(&r.0, &["clone", "-q", "origin.git", "other"]);
        r.push_board(&json!({ "items": [
            item("S-DEMO", "Story", "Backlog"),
            item("PD-DEMO-01", "Task", "Backlog"),
            item("PD-DEMO-02", "Task", "Todo"),
        ] }));
        git(&r.0, &["clone", "-q", "origin.git", "work"]);
        let linked = r.dir("linked");
        let path = linked.to_str().unwrap();
        git(&r.dir("work"), &["worktree", "add", "-q", "--detach", path]);
        r
    }
    fn dir(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
    fn push_board(&self, board: &Value) {
        self.push_board_text(&board.to_string());
    }
    fn push_board_text(&self, text: &str) {
        let other = self.dir("other");
        fs::create_dir_all(other.join("docs")).unwrap();
        fs::write(other.join("docs/board.json"), text).unwrap();
        git(&other, &["add", "-A"]);
        git(&other, &["commit", "-q", "-m", "board"]);
        git(&other, &["push", "-q", "origin", "HEAD:refs/heads/main"]);
    }
    /// One more commit on `branch`, made in `folder`; returns its id.
    fn commit(&self, folder: &str, branch: &str, at: i64) -> String {
        let dir = self.dir(folder);
        let was = git(&dir, &["rev-parse", "--abbrev-ref", "HEAD"]);
        if !common::try_git(&dir, &["switch", "-q", branch]).0 {
            git(&dir, &["switch", "-q", "--no-track", "-c", branch]);
        }
        git_at(&dir, at, &["commit", "-q", "--allow-empty", "-m", "x"]);
        let id = git(&dir, &["rev-parse", "HEAD"]);
        if folder != "linked" && was != branch {
            git(&dir, &["switch", "-q", &was]);
        }
        id
    }
    fn push(&self, folder: &str, branch: &str) {
        git(&self.dir(folder), &["push", "-q", "origin", branch]);
    }
    fn git(&self) -> Git {
        Git::new(self.dir("work"))
    }
    /// As a run does it: `main` first, then the branches.
    fn scan(&self) -> Result<BranchScan, ScanError> {
        self.git().check().expect("a plain main");
        scan(&self.git())
    }
    fn branches(&self) -> Vec<Branch> {
        self.scan().expect("a scan").branches
    }
}
impl Drop for Repo {
    fn drop(&mut self) {
        let _ = Command::new("cmd")
            .args(["/c", "rmdir", "/s", "/q"])
            .arg(&self.0)
            .output();
    }
}

fn branch(name: &str, tip: &str, at: i64, task: Option<&str>) -> Branch {
    Branch {
        name: name.into(),
        tip: tip.into(),
        at: Some(at),
        has_commits: true,
        task: task.map(String::from),
    }
}

// ---- 08-1 ----

#[test]
fn s_alert_08_1_seen_wherever_committed() {
    type Work = fn(&Repo) -> String;
    let rows: [(&str, Work, i64); 6] = [
        ("never pushed", |r| r.commit("work", NAME, OLD), OLD),
        ("another worktree", |r| r.commit("linked", NAME, OLD), OLD),
        (
            "only on GitHub",
            |r| {
                let id = r.commit("other", NAME, OLD);
                r.push("other", NAME);
                id
            },
            OLD,
        ),
        (
            "on both",
            |r| {
                let id = r.commit("work", NAME, OLD);
                r.push("work", NAME);
                id
            },
            OLD,
        ),
        (
            "newer on GitHub",
            |r| {
                r.commit("work", NAME, OLD);
                let id = r.commit("other", NAME, NEW);
                r.push("other", NAME);
                id
            },
            NEW,
        ),
        (
            "newer here",
            |r| {
                r.commit("other", NAME, OLD);
                r.push("other", NAME);
                r.commit("work", NAME, NEW)
            },
            NEW,
        ),
    ];
    for (name, work, at) in rows {
        let r = Repo::new();
        let tip = work(&r);
        let expected = branch(NAME, &tip, at, Some("PD-DEMO-01"));
        assert_eq!(r.branches(), [expected], "{name}");
    }
}

#[test]
fn s_alert_08_1_branch_without_commits() {
    let r = Repo::new();
    let work = r.dir("work");
    git_at(&work, OLD, &["branch", NAME]);
    // On GitHub only and without commits: nobody works on it here.
    let there = "HEAD:refs/heads/feature/pd-demo-02-y";
    git(&r.dir("other"), &["push", "-q", "origin", there]);
    let tip = git(&work, &["rev-parse", "main"]);
    let mut unstarted = branch(NAME, &tip, OLD, Some("PD-DEMO-01"));
    unstarted.has_commits = false;
    let found = r.branches();
    assert_eq!(found, [unstarted]);
    // It does not count once there is a pull request for the Task.
    for (task, left) in [("PD-DEMO-02", 1), ("PD-DEMO-01", 0)] {
        let mut found = found.clone();
        drop_unstarted(&mut found, |t| t == task);
        assert_eq!(found.len(), left, "{task}");
    }
    // Nor once another branch of the Task has commits.
    let id = r.commit("other", "claude/pd-demo-01-a", NEW);
    r.push("other", "claude/pd-demo-01-a");
    let other = branch("claude/pd-demo-01-a", &id, NEW, Some("PD-DEMO-01"));
    assert_eq!(r.branches(), [other]);
}

/// Git may keep no record of when branches moved.
#[test]
fn should_list_an_unstarted_branch_without_a_known_time() {
    let r = Repo::new();
    let work = r.dir("work");
    git(&work, &["config", "core.logAllRefUpdates", "false"]);
    git(&work, &["branch", NAME]);
    let found = r.branches();
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].at, found[0].has_commits), (None, false));
}

#[test]
fn should_list_branches_of_no_task_only_with_commits() {
    let r = Repo::new();
    let work = r.dir("work");
    git(&work, &["branch", "nobody"]);
    let id = r.commit("work", "分支/某人", OLD);
    assert_eq!(r.branches(), [branch("分支/某人", &id, OLD, None)]);
}

/// Neither a branch nor a tag that looks like `origin/main` may stand in for it.
#[test]
fn should_not_mistake_another_ref_for_main() {
    let r = Repo::new();
    let work = r.dir("work");
    let id = r.commit("work", "origin/main", OLD);
    git(&work, &["tag", "origin/main", &id]);
    assert_eq!(r.branches(), [branch("origin/main", &id, OLD, None)]);
}

/// `main` moves on GitHub between the two fetches.
#[test]
fn should_not_list_main_itself() {
    let r = Repo::new();
    r.git().check().unwrap();
    r.push_board(&json!({ "items": [] }));
    let found = scan(&r.git()).unwrap();
    assert_eq!(found.branches, []);
    assert_eq!(found.tasks.len(), 2, "the board of the first fetch");
}

// ---- the Tasks of main ----

#[test]
fn should_read_the_tasks_of_main_and_not_of_the_working_folder() {
    let r = Repo::new();
    fs::write(r.dir("work").join("docs/board.json"), "{").unwrap();
    let task = |id: &str, status: &str| MainTask {
        id: id.into(),
        status: status.into(),
        updated_at: "2026-01-05T10:00:00+08:00".into(),
    };
    let first = [task("PD-DEMO-01", "Backlog"), task("PD-DEMO-02", "Todo")];
    assert_eq!(r.scan().unwrap().tasks, first);
    // The folder is behind now, which `check` reports; the branches are still read.
    let items = json!([item("PD-NEW-01", "Task", "In Progress")]);
    let text = format!("\u{feff}{}", json!({ "items": items }));
    r.push_board_text(&text);
    assert_eq!(r.git().check().unwrap_err().code, 6);
    let tasks = scan(&r.git()).unwrap().tasks;
    assert_eq!(tasks, [task("PD-NEW-01", "In Progress")]);
}

#[test]
fn should_report_a_board_of_main_that_cannot_be_used() {
    let r = Repo::new();
    for text in ["", "{", "[]", "{}", r#"{"items":{}}"#] {
        r.push_board_text(text);
        let _ = r.git().check();
        assert_eq!(scan(&r.git()), Err(ScanError::BoardUnusable), "{text}");
    }
}

/// One damaged card says nothing about the others.
#[test]
fn should_leave_out_only_the_cards_of_main_that_lack_a_field() {
    let r = Repo::new();
    let lacks = |id: &str, key: &str| {
        let mut card = item(id, "Task", "Todo");
        card[key].take();
        card
    };
    let good = item("PD-DEMO-01", "Task", "Todo");
    r.push_board(&json!({ "items": [
        lacks("PD-DEMO-01-FIX", "status"),
        good,
        lacks("PD-DEMO-02", "updatedAt"),
        lacks("PD-DEMO-03", "id"),
        lacks("PD-DEMO-04", "level"),
        item("S-DEMO", "Story", "Backlog"),
        7,
    ] }));
    // The name means the damaged card, not the one whose id is the beginning.
    r.commit("other", "feature/pd-demo-01-fix", OLD);
    r.push("other", "feature/pd-demo-01-fix");
    let _ = r.git().check();
    let found = scan(&r.git()).expect("a scan");
    let ids: Vec<&str> = found.tasks.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["PD-DEMO-01"]);
    let left_out = [
        "PD-DEMO-01-FIX",
        "PD-DEMO-02",
        "item 4",
        "PD-DEMO-04",
        "item 7",
    ];
    assert_eq!(found.unusable_cards, left_out);
    assert_eq!(found.branches[0].task.as_deref(), Some("PD-DEMO-01-FIX"));
}

/// What `git replace` put in place of a commit or a file is not what is on GitHub.
#[test]
fn should_not_be_deceived_by_replaced_objects() {
    let r = Repo::new();
    let work = r.dir("work");
    let tip = r.commit("work", NAME, OLD);
    let newer = r.commit("work", "scratch", NEW);
    git(&work, &["branch", "-q", "-D", "scratch"]);
    git(&work, &["replace", &tip, &newer]);
    let board = git(&work, &["rev-parse", "origin/main:docs/board.json"]);
    fs::write(work.join("fake.json"), r#"{"items":[]}"#).unwrap();
    let fake = git(&work, &["hash-object", "-w", "fake.json"]);
    git(&work, &["replace", &board, &fake]);
    // The trap works.
    let shown = git(&work, &["log", "-1", "--format=%ct", NAME]);
    assert_eq!(shown, NEW.to_string());
    assert_eq!(git(&work, &["cat-file", "blob", &board]), r#"{"items":[]}"#);

    let found = r.scan().unwrap();
    assert_eq!(found.tasks.len(), 2);
    let expected = branch(NAME, &tip, OLD, Some("PD-DEMO-01"));
    assert_eq!(found.branches, [expected]);
}

// ---- when GitHub cannot be read ----

#[test]
fn should_tell_no_branches_from_branches_that_could_not_be_fetched() {
    let r = Repo::new();
    assert_eq!(r.branches(), []);
    r.commit("other", NAME, OLD);
    r.push("other", NAME);
    r.commit("work", "feature/pd-demo-02-y", OLD);
    assert_eq!(r.branches().len(), 2);
    // Neither the copy of last time nor the branch on this computer is used.
    fs::rename(r.dir("origin.git"), r.dir("away")).unwrap();
    assert_eq!(scan(&r.git()), Err(ScanError::NotFetched));
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("git://{}/x", server.local_addr().unwrap());
    git(&r.dir("work"), &["config", "remote.origin.url", &url]);
    let short = r.git().within(Duration::from_secs(3));
    assert_eq!(scan(&short), Err(ScanError::FetchTimedOut));
}

/// "Could not be read" is never "there is nothing".
#[test]
fn should_report_what_git_could_not_read() {
    let r = Repo::new();
    let work = r.dir("work");
    git(&work, &["branch", NAME]);
    r.git().check().unwrap();
    // Git refuses to show a reflog with this setting, but does everything else.
    git(&work, &["config", "diff.algorithm", "no-such"]);
    assert_eq!(scan(&r.git()), Err(ScanError::NotRead));
    git(&work, &["config", "--unset", "diff.algorithm"]);
    assert_eq!(scan(&r.git()).unwrap().branches.len(), 1);
    // Nothing to compare the branches with.
    git(&work, &["update-ref", "-d", "refs/remotes/origin/main"]);
    assert_eq!(scan(&r.git()), Err(ScanError::NotRead));
}

// ---- names this computer cannot keep ----

impl Repo {
    /// Give GitHub exactly these branches next to `main`. Written by hand: Windows
    /// cannot keep them one file each.
    fn set_github(&self, branches: &[(&str, &str)]) {
        let origin = self.dir("origin.git");
        let main = git(&origin, &["rev-parse", "main"]);
        let mut lines = vec![format!("{main} refs/heads/main")];
        lines.extend(
            branches
                .iter()
                .map(|(n, id)| format!("{id} refs/heads/{n}")),
        );
        lines.sort_by(|a, b| a[41..].cmp(&b[41..]));
        let text = lines.join("\n");
        let head = "# pack-refs with: peeled fully-peeled sorted ";
        fs::write(origin.join("packed-refs"), format!("{head}\n{text}\n")).unwrap();
        let _ = fs::remove_dir_all(origin.join("refs/heads"));
        fs::create_dir(origin.join("refs/heads")).unwrap();
    }
    /// Two commits that GitHub has, none of them in `main`.
    fn two_commits(&self) -> [String; 2] {
        let ids = [OLD, NEW].map(|at| self.commit("other", "source", at));
        self.push("other", "source");
        ids
    }
}

#[test]
fn should_name_the_branch_that_git_cannot_keep() {
    let r = Repo::new();
    let [a, b] = r.two_commits();
    let long = "l".repeat(300);
    let deep = format!("{0}/{0}", "m".repeat(200));
    for name in ["a|b", "it's\"x\"", "y<z", "aux", "x./y", &long, &deep] {
        r.set_github(&[(NAME, &a), (name, &b)]);
        for _ in 0..2 {
            let why = r.scan().expect_err(name);
            assert_eq!(why, ScanError::NotStored(name.into()));
            let text = why.to_string();
            assert!(text.contains(name), "{text}");
            assert!(!text.contains("alert scan"), "{text}");
        }
    }
    r.set_github(&[(NAME, &a)]);
    let expected = branch(NAME, &a, OLD, Some("PD-DEMO-01"));
    assert_eq!(r.branches(), [expected]);
}

#[test]
fn should_always_leave_out_the_same_branches_that_differ_only_in_case() {
    let r = Repo::new();
    let [a, b] = r.two_commits();
    let skipped = |name: &str, task: Option<&str>| Skipped {
        name: name.into(),
        task: task.map(String::from),
    };
    let two = Some("PD-DEMO-02");
    let rows = [
        [("PD-DEMO-02", two), ("pd-demo-02", two)],
        [("Main", None), ("main", None)],
    ];
    // Git would otherwise not write the full names.
    git(&r.dir("work"), &["config", "fetch.output", "compact"]);
    for row in rows {
        r.set_github(&[(NAME, &a)]);
        r.scan().unwrap();
        // They move, and one comes before the other.
        for (first, second) in [(&a, &b), (&a, &b), (&a, &b), (&b, &b), (&b, &a)] {
            let names = [(NAME, &**first), (row[0].0, first), (row[1].0, second)];
            let names = names.into_iter().filter(|(n, _)| *n != "main");
            r.set_github(&names.collect::<Vec<_>>());
            let found = r.scan().unwrap();
            let at = if first == &a { OLD } else { NEW };
            let expected = branch(NAME, first, at, Some("PD-DEMO-01"));
            assert_eq!(found.branches, [expected], "{row:?}");
            assert_eq!(found.skipped, row.map(|(n, t)| skipped(n, t)));
        }
    }
}

/// Git itself compares only ASCII letters without case. With others it keeps one of
/// the two and fails, 2.56 as if for a lock; that must never look like a complete list.
#[test]
fn should_never_silently_choose_between_names_in_other_letters() {
    let r = Repo::new();
    let [a, b] = r.two_commits();
    let odd = ["dé/É", "dé/é"];
    r.set_github(&[(NAME, &a)]);
    r.scan().unwrap();
    for (first, second) in [(&a, &b), (&a, &b), (&b, &b), (&b, &a)] {
        r.set_github(&[(NAME, &a), (odd[0], first), (odd[1], second)]);
        match r.scan() {
            Ok(found) => {
                assert_eq!(found.branches, [branch(NAME, &a, OLD, Some("PD-DEMO-01"))]);
                let skipped: Vec<&str> = found.skipped.iter().map(|s| s.name.as_str()).collect();
                assert_eq!(skipped, odd);
            }
            Err(ScanError::NotStored(name)) => assert!(odd.contains(&&*name), "{name}"),
            Err(other) => panic!("{other:?}"),
        }
    }
}

/// A branch and a folder of the same name but for the case.
#[test]
fn should_leave_out_a_branch_that_is_a_folder_of_others() {
    let r = Repo::new();
    let [a, b] = r.two_commits();
    r.set_github(&[("Demo", &a), ("demo/x", &b), (NAME, &a)]);
    for _ in 0..3 {
        let found = r.scan().unwrap();
        let names: Vec<&str> = found.branches.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["demo/x", NAME]);
        let skipped: Vec<&str> = found.skipped.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(skipped, ["Demo"]);
    }
}

/// Windows keeps `Dir/a` and `dir/b` in one folder, so git shows `Dir/b`.
#[test]
fn should_know_the_real_names_of_branches_whose_folders_differ_in_case() {
    let r = Repo::new();
    let [a, b] = r.two_commits();
    for (id, at) in [(&b, NEW), (&b, NEW), (&a, OLD), (&a, OLD)] {
        r.set_github(&[("Dir/a", &a), ("dir/b", id)]);
        let found = r.scan().unwrap();
        let expected = [
            branch("Dir/a", &a, OLD, None),
            branch("dir/b", id, at, None),
        ];
        assert_eq!(found.branches, expected);
        assert_eq!(found.skipped, []);
    }
}

/// Git cannot update a branch, here because of a lock. Its old commit stays and the others
/// are updated; only 2.56 says that a lock was the reason. What each version prints is
/// tested in `git_branches.rs`.
#[test]
fn should_not_use_an_old_commit_of_a_branch_that_moved() {
    let r = Repo::new();
    let [a, b] = r.two_commits();
    r.set_github(&[(NAME, &a), ("other", &a)]);
    assert_eq!(r.branches().len(), 2);
    let lock = format!("work/.git/refs/alert-monitor/heads/{NAME}.lock");
    fs::write(r.dir(&lock), "").unwrap();
    r.set_github(&[(NAME, &b), ("other", &b)]);
    match r.scan() {
        Ok(found) => {
            assert_eq!(found.branches, [branch("other", &b, NEW, None)]);
            assert_eq!(found.skipped.len(), 1);
            assert_eq!(found.skipped[0].name, NAME);
        }
        Err(why) => assert_eq!(why, ScanError::NotStored(NAME.into())),
    }
    fs::remove_file(r.dir(&lock)).unwrap();
    assert_eq!(r.branches().len(), 2);
}

/// Git gives the same exit code when something is missing on this computer.
#[test]
fn should_take_no_other_failure_for_names_that_differ_in_case() {
    let r = Repo::new();
    let [a, b] = r.two_commits();
    r.set_github(&[("Demo", &a), ("demo", &b)]);
    assert_eq!(r.scan().unwrap().skipped.len(), 2);
    // A branch whose commit is gone.
    let broken = r.dir("work").join(".git/refs/heads/broken");
    fs::write(&broken, "1".repeat(40)).unwrap();
    assert_eq!(scan(&r.git()), Err(ScanError::NotFetched));
    fs::remove_file(&broken).unwrap();
    assert_eq!(r.scan().unwrap().skipped.len(), 2);
    // Both are kept once git has put the first into its list of packed ones.
    git(&r.dir("work"), &["pack-refs", "--all"]);
    assert_eq!(r.scan().unwrap().skipped.len(), 2);
    fs::write(&broken, "1".repeat(40)).unwrap();
    assert_eq!(scan(&r.git()), Err(ScanError::NotFetched));
    fs::remove_file(&broken).unwrap();
    // Git cannot remove what is gone on GitHub.
    let lock = r.dir("work/.git/refs/alert-monitor/heads/demo.lock");
    fs::write(&lock, "").unwrap();
    r.set_github(&[(NAME, &a)]);
    assert!(scan(&r.git()).is_err());
}

// ---- 08-3 ----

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

#[test]
fn s_alert_08_3_nothing_changes() {
    let r = Repo::new();
    let work = r.dir("work");
    r.commit("other", "gone/pd-demo-01-a", OLD);
    r.push("other", "gone/pd-demo-01-a");
    r.commit("other", "stays", OLD);
    r.push("other", "stays");
    git(&work, &["fetch", "-q"]);
    fs::remove_file(work.join(".git/FETCH_HEAD")).unwrap();
    r.commit("linked", NAME, OLD);
    assert_eq!(r.branches().len(), 3);
    // GitHub moves on; the Owner's own copy of its branches stays behind.
    let other = r.dir("other");
    let gone = ":refs/heads/gone/pd-demo-01-a";
    git(&other, &["push", "-q", "origin", gone]);
    git(&other, &["branch", "-q", "-D", "gone/pd-demo-01-a"]);
    // The name of a folder of before is a branch now.
    r.commit("other", "gone", NEW);
    r.push("other", "gone");
    r.commit("other", "stays", NEW);
    r.push("other", "stays");
    git(&other, &["push", "-q", "origin", "HEAD:refs/tags/v1"]);
    // Settings that would make a fetch do more.
    git(&work, &["tag", "mine"]);
    for (key, value) in [
        ("fetch.prune", "true"),
        ("fetch.pruneTags", "true"),
        ("remote.origin.tagOpt", "--tags"),
        ("fetch.writeCommitGraph", "true"),
    ] {
        git(&work, &["config", key, value]);
    }
    let more = "+refs/heads/*:refs/heads/copy/*";
    git(&work, &["config", "--add", "remote.origin.fetch", more]);
    for folder in ["work", "linked"] {
        let dir = r.dir(folder);
        fs::write(dir.join("docs/board.json"), "changed").unwrap();
        fs::write(dir.join("staged.txt"), "x").unwrap();
        fs::write(dir.join("untracked.txt"), "x").unwrap();
        git(&dir, &["add", "staged.txt"]);
    }
    let before = snapshot(&work);
    let linked = snapshot(&r.dir("linked"));

    let mut names: Vec<_> = r.branches().into_iter().map(|b| (b.name, b.at)).collect();
    names.sort();
    let at = |name: &str, at: i64| (name.to_string(), Some(at));
    assert_eq!(names, [at(NAME, OLD), at("gone", NEW), at("stays", NEW)]);

    let after = snapshot(&work);
    for file in before.keys().chain(after.keys()) {
        let expected = file.starts_with(".git/refs/alert-monitor/heads/")
            || file.starts_with(".git/objects/")
                && after.contains_key(file)
                && !file.contains("/info/");
        assert!(
            expected || before.get(file) == after.get(file),
            "changed: {file}"
        );
    }
    assert_eq!(snapshot(&r.dir("linked")), linked);
}

#[test]
fn s_alert_08_3_allow_list_additions() {
    let nowhere = Git::new("C:/no such folder");
    let fetch = "fetch --refmap= --prune --no-tags --no-write-fetch-head \
                 --no-recurse-submodules --no-auto-maintenance origin \
                 +refs/heads/*:refs/alert-monitor/heads/*";
    let list = "for-each-ref --no-merged=refs/remotes/origin/main \
                --format=%(objectname)|%(committerdate:unix)|%(refname) refs/heads";
    let log = "reflog show -n 1 --date=unix --format=%gd refs/heads/x";
    let split = |line: &str| -> Vec<String> { line.split_whitespace().map(String::from).collect() };
    for line in [
        fetch,
        list,
        &list.replace("--no-merged", "--merged"),
        &list.replace(" refs/heads", " refs/alert-monitor/heads"),
        log,
    ] {
        let args = split(line);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        assert!(is_allowed(&args), "{line}");
        assert_ne!(nowhere.run(&args), Err(GitError::NotAllowed), "{line}");
    }
    for line in [
        "fetch --prune",
        "fetch --prune origin",
        &fetch.replace(":refs/alert-monitor/heads/*", ":refs/heads/*"),
        &fetch.replace(":refs/alert-monitor/heads/*", ":refs/remotes/origin/*"),
        &fetch.replace("--refmap= ", ""),
        &fetch.replace("--prune ", "--prune --prune-tags "),
        &fetch.replace("+refs/heads/*", "+refs/*"),
        "reflog",
        "reflog show",
        "reflog expire --expire=now --all",
        "reflog delete HEAD@{0}",
        &log.replace("refs/heads/x", "--all"),
        &log.replace("refs/heads/x", "HEAD"),
        // Would start the signature program.
        &list.replace("%(refname)", "%(signature)"),
        &log.replace("%gd", "%G?"),
        &list.replace(" refs/heads", " --stdin"),
        "for-each-ref",
    ] {
        let args = split(line);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        assert!(!is_allowed(&args), "{line}");
        assert_eq!(nowhere.run(&args), Err(GitError::NotAllowed), "{line}");
    }
}

/// The repository asks for signatures to be checked, with a program of its own.
#[test]
fn should_start_no_signature_program() {
    let r = Repo::new();
    let work = r.dir("work");
    let mark = r.0.join("ran.txt");
    let program = r.0.join("gpg.sh");
    let line = mark.to_str().unwrap().replace('\\', "/");
    fs::write(&program, format!("#!/bin/sh\ntouch '{line}'\n")).unwrap();
    let program = program.to_str().unwrap().replace('\\', "/");
    git(&work, &["config", "log.showSignature", "true"]);
    git(&work, &["config", "gpg.program", &program]);
    // main ends in a commit that has a (meaningless) signature.
    let other = r.dir("other");
    let text = common::git(&other, &["cat-file", "commit", "HEAD"]);
    let begin = "gpgsig -----BEGIN PGP SIGNATURE-----\n \n x\n -----END PGP SIGNATURE-----";
    let signed = text.replacen("\n\n", &format!("\n{begin}\n\n"), 1);
    fs::write(other.join("signed"), format!("{signed}\n")).unwrap();
    let id = git(&other, &["hash-object", "-t", "commit", "-w", "signed"]);
    let to = format!("{id}:refs/heads/main");
    git(&other, &["push", "-q", "-f", "origin", &to]);
    git(&work, &["fetch", "-q"]);
    git(&work, &["reset", "-q", "--hard", "origin/main"]);
    git(&work, &["branch", NAME]);
    assert_eq!(r.branches().len(), 1);
    assert!(!mark.exists());
    // The trap works.
    git(&work, &["reflog", "show", "-n", "1", "--format=%gd", NAME]);
    assert!(mark.exists());
}
