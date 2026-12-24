//! T26 (PD-ALERT-BRANCH-PR-01): pull requests, the last activity of a Task and what
//! is left out. GitHub is a list in memory behind the runner of `gh`; repositories
//! are made here and nothing outside this computer is asked.
#![cfg(windows)]
mod common;
use common::git;
use eluslot_alert_monitor::adapters::git_guard::Git;
use eluslot_alert_monitor::adapters::github::{GhCliGitHub, GhRunner};
use eluslot_alert_monitor::adapters::github_prs::GhPulls;
use eluslot_alert_monitor::app::branch_watch::{
    survey, OpenPull, Sources, Survey, TaskActivity, Undecided, Why,
};
use eluslot_alert_monitor::app::run_tick::parse_rfc3339;
use eluslot_alert_monitor::core::rules::branch_task::{Branch, MainTask};
use eluslot_alert_monitor::ports::*;
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

const TOKEN: &str = "ghp_made-up-token";
const REPO: &str = "owner/name";
const ONE: &str = "PD-DEMO-01";
const TWO: &str = "PD-DEMO-02";
const NAME: &str = "feature/pd-demo-01-x";
/// The monitor was switched on 2000 minutes ago.
const BASELINE: i64 = 2000;
/// 2026-01-06T12:00:00Z
const NOW: i64 = 1_767_700_800;

/// The time `minutes` ago, as GitHub writes it.
fn ago(minutes: i64) -> String {
    let at = NOW - minutes * 60;
    let (days, secs) = (at.div_euclid(86_400), at.rem_euclid(86_400));
    // Days since 2025-12-01; no test goes back further.
    let day = days - 20_423;
    let (year, month, day) = match day {
        0..=30 => (2025, 12, day + 1),
        _ => (2026, 1, day - 30),
    };
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    let text = format!("{year}-{month:02}-{day:02}T{h:02}:{m:02}:{s:02}Z");
    assert_eq!(parse_rfc3339(&text), Some(at), "{text}");
    text
}

/// Id of a made-up commit.
fn sha(n: u64) -> String {
    format!("{n:040x}")
}

// ---- GitHub ----

fn pull(number: u64, state: &str, branch: &str, head: &str, updated: i64) -> Value {
    let merged = state == "merged";
    json!({
        "number": number, "title": "a title", "draft": false,
        "state": if state == "open" { "open" } else { "closed" },
        "merged_at": merged.then(|| ago(updated)),
        "updated_at": ago(updated),
        "head": { "ref": branch, "sha": head, "repo": { "full_name": REPO } },
        "base": { "ref": "main", "repo": { "full_name": REPO } },
    })
}

fn titled(mut pull: Value, title: &str) -> Value {
    pull["title"] = title.into();
    pull
}

/// `None`: the real answer.
type Said = Option<Result<String, String>>;

struct Gh {
    pulls: Vec<Value>,
    /// Numbers of the pull requests with a check that still runs.
    running: Vec<u64>,
    /// What `gh` says instead of an answer, by the last argument.
    fails: Box<dyn Fn(&str) -> Said>,
    calls: RefCell<Vec<Vec<String>>>,
    clock: Clock,
    seconds_per_call: i64,
}

impl Gh {
    /// Everything after `gh api … repos/owner/name/pulls?`.
    fn list(&self, query: &str) -> String {
        let mut keys: BTreeMap<&str, &str> = BTreeMap::new();
        for pair in query.split('&') {
            let (key, value) = pair.split_once('=').expect("key=value");
            assert!(keys.insert(key, value).is_none(), "{query}");
        }
        assert_eq!(keys["state"], "all");
        assert_eq!((keys["sort"], keys["direction"]), ("updated", "desc"));
        let size: usize = keys["per_page"].parse().unwrap();
        let page: usize = keys["page"].parse().unwrap();
        assert!((1..=100).contains(&size) && page >= 1);
        let head = keys.get("head").map(|h| {
            let h = decoded(h);
            h.strip_prefix("owner:").expect("owner:branch").to_string()
        });
        let mut found: Vec<&Value> = self
            .pulls
            .iter()
            .filter(|p| !head.as_deref().is_some_and(|h| p["head"]["ref"] != h))
            .collect();
        found.sort_by_key(|p| std::cmp::Reverse(p["updated_at"].as_str().unwrap().to_string()));
        let part: Vec<_> = found.iter().skip(size * (page - 1)).take(size).collect();
        json!(part).to_string()
    }
}

fn decoded(text: &str) -> String {
    let mut bytes = Vec::new();
    let mut rest = text.bytes();
    while let Some(b) = rest.next() {
        if b == b'%' {
            let hex = [rest.next().unwrap(), rest.next().unwrap()];
            let hex = std::str::from_utf8(&hex).unwrap().to_string();
            bytes.push(u8::from_str_radix(&hex, 16).unwrap());
        } else {
            assert!(
                b.is_ascii_alphanumeric() || b"-._~:/".contains(&b),
                "{text}"
            );
            bytes.push(b);
        }
    }
    String::from_utf8(bytes).unwrap()
}

impl GhRunner for &Gh {
    fn run(&self, _args: &[&str], _token: &str) -> Result<String, String> {
        panic!("a call without a limit")
    }
    fn run_within(&self, args: &[&str], token: &str, limit: Duration) -> Result<String, String> {
        assert_eq!(token, TOKEN);
        assert!(!limit.is_zero() && limit <= Duration::from_secs(30));
        let words: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        self.calls.borrow_mut().push(words);
        self.clock.0.set(self.clock.0.get() + self.seconds_per_call);
        let last = if args[0] == "pr" {
            args[2]
        } else {
            args[args.len() - 1]
        };
        if let Some(answer) = (self.fails)(last) {
            return answer;
        }
        match args {
            ["api", "--method", "GET", path] => {
                let query = path
                    .strip_prefix("repos/owner/name/pulls?")
                    .expect("the list");
                Ok(self.list(query))
            }
            ["pr", "view", number, "--repo", REPO, "--json", _] => {
                let number: u64 = number.parse().unwrap();
                let status = if self.running.contains(&number) {
                    "IN_PROGRESS"
                } else {
                    "COMPLETED"
                };
                let check = json!({ "status": status, "conclusion": "SUCCESS" });
                let checks = json!([check]);
                Ok(
                    json!({ "number": number, "state": "OPEN", "statusCheckRollup": checks })
                        .to_string(),
                )
            }
            _ => panic!("not a call that only reads: {args:?}"),
        }
    }
}

#[derive(Default)]
struct Clock(Cell<i64>);
impl ClockPort for Clock {
    fn now_rfc3339(&self) -> String {
        // Only seconds are added.
        let text = ago(0);
        let secs = self.0.get();
        format!("{}{:02}:{:02}Z", &text[..14], secs / 60, secs % 60)
    }
}

// ---- branches without git ----

struct Known {
    scan: Result<BranchScan, PortError>,
    /// Tips and the older commits they contain.
    contains: Vec<(String, String)>,
    /// Commits that are not on this computer.
    missing: Vec<String>,
}
impl BranchPort for Known {
    fn scan(&self) -> Result<BranchScan, PortError> {
        self.scan.clone()
    }
    fn contains(&self, tip: &str, commit: &str) -> Result<Option<bool>, PortError> {
        if [tip, commit]
            .iter()
            .any(|id| self.missing.iter().any(|m| m == id))
        {
            return Ok(None);
        }
        let known = (tip.to_string(), commit.to_string());
        Ok(Some(tip == commit || self.contains.contains(&known)))
    }
}

struct World {
    known: Known,
    gh: Gh,
    token: Option<String>,
    budget: u64,
    ci_last_seen: BTreeMap<String, i64>,
}

fn task(id: &str, status: &str, updated: i64) -> MainTask {
    MainTask {
        id: id.into(),
        status: status.into(),
        updated_at: ago(updated),
    }
}

fn branch(name: &str, tip: u64, minutes: i64) -> Branch {
    let ids = [ONE, TWO, "PD-DEMO-03", "PD-DEMO-04"];
    let lower = name.to_lowercase();
    let task = ids.iter().find(|id| lower.contains(&id.to_lowercase()));
    Branch {
        name: name.into(),
        tip: sha(tip),
        at: Some(NOW - minutes * 60),
        has_commits: true,
        task: task.map(|t| t.to_string()),
    }
}

impl World {
    /// Both Tasks are Todo.
    fn new(branches: &[Branch], pulls: &[Value]) -> Self {
        let scan = BranchScan {
            tasks: vec![task(ONE, "Todo", 3000), task(TWO, "Todo", 3000)],
            branches: branches.to_vec(),
            skipped: vec![],
            unusable_cards: vec![],
        };
        Self {
            known: Known {
                scan: Ok(scan),
                contains: vec![],
                missing: vec![],
            },
            gh: Gh {
                pulls: pulls.to_vec(),
                running: vec![],
                fails: Box::new(|_| None),
                calls: RefCell::default(),
                clock: Clock::default(),
                seconds_per_call: 1,
            },
            token: Some(TOKEN.into()),
            budget: 120,
            ci_last_seen: BTreeMap::new(),
        }
    }
    fn scan(&mut self) -> &mut BranchScan {
        self.known.scan.as_mut().unwrap()
    }
    fn status(mut self, status: &str, updated: i64) -> Self {
        self.scan().tasks[0] = task(ONE, status, updated);
        self
    }
    fn fails(mut self, f: impl Fn(&str) -> Said + 'static) -> Self {
        self.gh.fails = Box::new(f);
        self
    }
    fn survey_with(&self, branches: &dyn BranchPort) -> Result<Survey, String> {
        self.gh.clock.0.set(0);
        self.gh.calls.borrow_mut().clear();
        let pulls = GhPulls::new(&self.gh, self.token.clone(), REPO);
        let ci = GhCliGitHub::new(&self.gh, self.token.clone()).with_repo(REPO);
        let found = survey(&Sources {
            branches,
            pulls: &pulls,
            ci: &ci,
            clock: &self.gh.clock,
            baseline: NOW - BASELINE * 60,
            budget_seconds: self.budget,
            ci_last_seen: &self.ci_last_seen,
        });
        let said = format!("{found:?} {pulls:?} {:?}", self.gh.calls.borrow());
        assert!(!said.contains(TOKEN), "{said}");
        found
    }
    fn survey(&self) -> Result<Survey, String> {
        self.survey_with(&self.known)
    }
    fn found(&self) -> Survey {
        let found = self.survey().expect("a survey");
        assert_eq!(found.now, NOW);
        found
    }
    /// The paths of the calls to `gh api`.
    fn asked(&self) -> Vec<String> {
        let calls = self.gh.calls.borrow();
        let api = calls.iter().filter(|c| c[0] == "api");
        api.map(|c| c[3].clone()).collect()
    }
}

/// Task, minutes without activity, whether it has an open pull request.
fn judged(found: &Survey) -> Vec<(&str, i64, bool)> {
    let one = |t: &TaskActivity| -> (String, i64, bool) {
        let idle = (found.now - t.last_activity) / 60;
        (t.task.clone(), idle, !t.open_pulls.is_empty())
    };
    let all = found.active.iter().map(|t| (t, one(t)));
    all.map(|(t, (_, idle, pull))| (t.task.as_str(), idle, pull))
        .collect()
}

fn whys(found: &Survey) -> Vec<(&str, Why)> {
    found
        .left_out
        .iter()
        .map(|l| (l.task.as_str(), l.why))
        .collect()
}

// ---- 08-4 ----

#[test]
fn s_alert_08_4_finished_work() {
    let old = [branch(NAME, 1, 900)];
    let other = "claude/accept-pd-demo-01";
    let both = [branch(NAME, 1, 900), branch(other, 2, 800)];
    let state = |state: &str| [pull(7, state, NAME, &sha(1), 850)];
    let judges = 1500;
    let rows = [
        // The table of the feature.
        (
            "squash-merged",
            World::new(&old, &state("merged")),
            Why::Finished,
        ),
        ("closed", World::new(&old, &state("closed")), Why::Finished),
        (
            "other branch merged",
            World::new(&both, &state("merged")),
            Why::Merged,
        ),
        (
            "Done",
            World::new(&old, &[]).status("Done", 3000),
            Why::Done,
        ),
        (
            "before the baseline",
            World::new(&[branch(NAME, 1, BASELINE + 1)], &[]),
            Why::BeforeBaseline,
        ),
        (
            "the board judges it",
            World::new(&old, &[]).status("In Progress", judges),
            Why::JudgedOnBoard,
        ),
        (
            "the board judges it from the baseline on",
            World::new(&old, &[]).status("In Progress", BASELINE),
            Why::JudgedOnBoard,
        ),
        // More.
        (
            "merged before the baseline",
            World::new(
                &[branch(NAME, 1, 2500), branch(other, 2, 800)],
                &[pull(7, "merged", NAME, &sha(1), 2400)],
            ),
            Why::Merged,
        ),
        (
            "merged, and its branch is gone",
            World::new(&[branch(other, 2, 800)], &state("merged")),
            Why::Merged,
        ),
        (
            "In Review",
            World::new(&old, &[]).status("In Review", 1),
            Why::NotInDevelopment,
        ),
        (
            "In QA",
            World::new(&old, &[]).status("In QA", 1),
            Why::NotInDevelopment,
        ),
        (
            "Blocked",
            World::new(&old, &[]).status("Blocked", 1),
            Why::NotInDevelopment,
        ),
        (
            "Done with a PR",
            World::new(&old, &state("open")).status("Done", 1),
            Why::Done,
        ),
    ];
    for (name, world, why) in rows {
        let found = world.found();
        assert_eq!(judged(&found), [], "{name}");
        assert_eq!(whys(&found), [(ONE, why)], "{name}");
        assert_eq!(found.undecided, [], "{name}");
    }
}

#[test]
fn s_alert_08_4_work_that_is_judged() {
    let closed = [pull(7, "closed", NAME, &sha(1), 850)];
    let again = "claude/pd-demo-01-again";
    let both = [branch(NAME, 1, 900), branch(again, 2, 800)];
    let merged = pull(7, "merged", NAME, &sha(1), 850);
    let open = pull(8, "open", again, &sha(2), 700);
    let rows = [
        (
            "closed, then a new branch",
            World::new(&both, &closed),
            (800, false),
        ),
        (
            "merged, and another one is open",
            World::new(&both, &[merged, open]),
            (700, true),
        ),
        (
            "In Progress since before the baseline",
            World::new(&both[..1], &[]).status("In Progress", BASELINE + 1),
            (900, false),
        ),
        (
            "Backlog",
            World::new(&both[..1], &[]).status("Backlog", 1),
            (900, false),
        ),
        (
            "at the baseline",
            World::new(&[branch(NAME, 1, BASELINE)], &[]),
            (BASELINE, false),
        ),
        // The commits are old, the pull request is not.
        (
            "talked about since the baseline",
            World::new(
                &[branch(NAME, 1, 2500)],
                &[pull(7, "open", NAME, &sha(1), 100)],
            ),
            (100, true),
        ),
        // Commits that were not pushed yet; the pull request is not in the list.
        (
            "an old pull request",
            World::new(
                &[branch(NAME, 1, 300)],
                &[pull(7, "open", NAME, &sha(9), 2500)],
            ),
            (300, true),
        ),
    ];
    for (name, world, (idle, has_pull)) in rows {
        let found = world.found();
        assert_eq!(judged(&found), [(ONE, idle, has_pull)], "{name}");
        assert_eq!(found.undecided, [], "{name}");
    }
}

/// A branch that had several pull requests: the last one decides.
#[test]
fn should_compare_a_branch_with_its_last_pull_request() {
    let mine = [branch(NAME, 3, 700)];
    let pulls = [
        pull(9, "closed", NAME, &sha(2), 850),
        pull(7, "merged", NAME, &sha(1), 800),
    ];
    let mut world = World::new(&mine, &pulls).status("In Review", 100);
    world.known.contains = vec![(sha(3), sha(1))];
    assert_eq!(whys(&world.found()), [(ONE, Why::HeadDiverged)]);
    world.known.contains.push((sha(3), sha(2)));
    assert_eq!(judged(&world.found()), [(ONE, 700, false)]);
    // It is also over if it is what an earlier one had.
    world.known.contains = vec![(sha(1), sha(3))];
    assert_eq!(whys(&world.found()), [(ONE, Why::Finished)]);
}

/// So many others moved that the list ends before the old ones of the Task.
#[test]
fn should_ask_for_old_pull_requests_that_the_list_does_not_reach() {
    let others = (100..200).map(|n| pull(n, "closed", "x", &sha(n), BASELINE + 1));
    let with = |old: Value| others.clone().chain([old]).collect::<Vec<_>>();
    // Another branch of the Task moved, the merged one did not.
    let both = [
        branch(NAME, 1, 2500),
        branch("claude/accept-pd-demo-01", 2, 800),
    ];
    let world = World::new(&both, &with(pull(7, "merged", NAME, &sha(1), 2400)));
    assert_eq!(whys(&world.found()), [(ONE, Why::Merged)]);
    // Only its checks moved.
    let mut world = World::new(&both[..1], &with(pull(7, "open", NAME, &sha(1), 2400)));
    assert_eq!(whys(&world.found()), [(ONE, Why::BeforeBaseline)]);
    world.ci_last_seen = BTreeMap::from([(ONE.into(), NOW - 45 * 60)]);
    assert_eq!(judged(&world.found()), [(ONE, 45, true)]);
}

/// Git at a chosen committer time.
fn git_at(dir: &Path, minutes: i64, args: &[&str]) {
    common::isolate();
    let mut cmd = Command::new("git");
    for who in ["AUTHOR", "COMMITTER"] {
        cmd.env(format!("GIT_{who}_NAME"), "Test")
            .env(format!("GIT_{who}_EMAIL"), "t@example.invalid")
            .env(
                format!("GIT_{who}_DATE"),
                format!("{} +0000", NOW - minutes * 60),
            );
    }
    cmd.env("GIT_CONFIG_NOSYSTEM", "1")
        .arg("-C")
        .arg(dir)
        .args(args);
    let done = cmd.output().expect("git");
    assert!(done.status.success(), "git {args:?}: {done:?}");
}

/// `work` is the Owner's folder, `other` somebody else's, `origin.git` GitHub.
struct Repo(PathBuf);
impl Repo {
    fn new() -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::SeqCst);
        let dir = format!("alert pr 分支 {}-{n}", std::process::id());
        let r = Self(std::env::temp_dir().join(dir));
        fs::create_dir_all(r.dir("origin.git")).unwrap();
        git(&r.dir("origin.git"), &["init", "-q", "--bare"]);
        git(&r.0, &["clone", "-q", "origin.git", "other"]);
        r.push_board("Todo");
        git(&r.0, &["clone", "-q", "origin.git", "work"]);
        r
    }
    fn dir(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
    /// Eight Tasks of one status.
    fn push_board(&self, status: &str) {
        let card = |n| {
            json!({ "id": format!("PD-DEMO-{n:02}"), "level": "Task", "status": status,
                    "updatedAt": ago(3000) })
        };
        let board = json!({ "items": (1..9).map(card).collect::<Vec<_>>() });
        let other = self.dir("other");
        git(&other, &["switch", "-q", "-C", "main"]);
        fs::create_dir_all(other.join("docs")).unwrap();
        fs::write(other.join("docs/board.json"), board.to_string()).unwrap();
        git(&other, &["add", "-A"]);
        git(&other, &["commit", "-q", "--allow-empty", "-m", "board"]);
        git(&other, &["push", "-q", "-f", "origin", "main"]);
    }
    /// A commit on top of `parent`; no branch moves.
    fn commit(&self, folder: &str, parent: &str, minutes: i64) -> String {
        static N: AtomicUsize = AtomicUsize::new(0);
        let dir = self.dir(folder);
        let name = format!("tmp-{}", N.fetch_add(1, Ordering::SeqCst));
        git(&dir, &["switch", "-q", "--detach", parent]);
        git_at(
            &dir,
            minutes,
            &["commit", "-q", "--allow-empty", "-m", &name],
        );
        let id = git(&dir, &["rev-parse", "HEAD"]);
        git(&dir, &["switch", "-q", "main"]);
        id
    }
    fn here(&self, branch: &str, id: &str) {
        git(&self.dir("work"), &["branch", "-f", branch, id]);
    }
    fn on_github(&self, folder: &str, branch: &str, id: &str) {
        let to = format!("+{id}:refs/heads/{branch}");
        git(&self.dir(folder), &["push", "-q", "origin", &to]);
    }
    fn git(&self) -> Git {
        let git = Git::new(self.dir("work"));
        let _ = git.check();
        git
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

#[test]
fn s_alert_08_4_head_sha_decides() {
    let r = Repo::new();
    let name = |n: u64| format!("feature/pd-demo-{n:02}-x");
    let base = r.commit("work", "main", 900);
    let head = r.commit("work", &base, 890);
    let more = r.commit("work", &head, 700);
    let apart = r.commit("work", &base, 600);
    r.on_github("work", "keep", &head);
    // What somebody pushed and then removed again is not on this computer.
    let gone = r.commit("other", "main", 890);
    for (n, tip) in [(1, &head), (2, &base), (3, &more), (4, &base), (5, &apart)] {
        r.here(&name(n), tip);
    }
    let one = |n: u64| format!("PD-DEMO-{n:02}");
    for state in ["merged", "closed"] {
        let pulls = [&head, &head, &head, &gone, &head];
        let pulls = pulls.iter().zip(1..);
        let pulls = pulls.map(|(head, n)| pull(n, state, &name(n), head, 850));
        let world = World::new(&[], &pulls.collect::<Vec<_>>());
        for status in ["Todo", "In Review", "Done"] {
            r.push_board(status);
            let found = world.survey_with(&r.git()).expect("a survey");
            if status == "Done" {
                assert_eq!(judged(&found), [], "{state}");
                assert!(whys(&found).iter().all(|w| w.1 == Why::Done));
                continue;
            }
            assert_eq!(
                judged(&found),
                [("PD-DEMO-03", 700, false)],
                "{state} {status}"
            );
            let expected = [
                (one(1), Why::Finished),
                (one(2), Why::Finished),
                (one(4), Why::HeadMissing),
                (one(5), Why::HeadDiverged),
            ];
            let whys = whys(&found).into_iter().map(|(t, w)| (t.to_string(), w));
            assert_eq!(whys.collect::<Vec<_>>(), expected, "{state} {status}");
        }
    }
}

/// Of a branch that is here and on GitHub with commits of the same second, only one
/// is compared with the pull request.
#[test]
fn should_not_be_misled_by_two_tips_of_the_same_second() {
    let r = Repo::new();
    let base = r.commit("work", "main", 800);
    let head = r.commit("work", &base, 800);
    let more = r.commit("work", &head, 800);
    let apart = r.commit("work", &base, 800);
    // Here, on GitHub, and what is found.
    let rows = [
        (1, &base, &head, Some(Why::Finished)),
        (2, &head, &head, Some(Why::Finished)),
        (3, &apart, &head, Some(Why::HeadDiverged)),
        (4, &head, &more, None),
        (5, &more, &head, None),
    ];
    let name = |n: u64| format!("feature/pd-demo-{n:02}-x");
    for (n, here, there, _) in rows {
        r.here(&name(n), here);
        r.on_github("work", &name(n), there);
    }
    let pulls = rows.map(|(n, ..)| pull(n, "merged", &name(n), &head, 790));
    let found = World::new(&[], &pulls).survey_with(&r.git()).unwrap();
    for (n, .., why) in rows {
        let id = format!("PD-DEMO-{n:02}");
        let left_out = whys(&found).into_iter().find(|w| w.0 == id).map(|w| w.1);
        assert_eq!(left_out, why, "{id}");
        let is_judged = judged(&found).contains(&(&id, 800, false));
        assert_eq!(is_judged, why.is_none(), "{id}");
    }
}

#[test]
fn s_alert_08_4_other_repo_pr_ignored() {
    let from = |state: &str, repo: Value| {
        let mut p = titled(pull(7, state, NAME, &sha(1), 100), TWO);
        p["head"]["repo"] = repo;
        p
    };
    let fork = json!({ "full_name": "somebody/name" });
    for (name, foreign) in [
        ("open in a fork", from("open", fork.clone())),
        ("merged from a fork", from("merged", fork.clone())),
        ("open, fork deleted", from("open", Value::Null)),
        ("merged, fork deleted", from("merged", Value::Null)),
    ] {
        let mine = [branch(NAME, 1, 800)];
        let found = World::new(&mine, std::slice::from_ref(&foreign)).found();
        assert_eq!(judged(&found), [(ONE, 800, false)], "{name}");
        // Its own pull request still counts.
        let own = pull(8, "open", NAME, &sha(1), 700);
        let found = World::new(&mine, &[foreign, own]).found();
        assert_eq!(judged(&found), [(ONE, 700, true)], "{name}");
    }
    // Nor does a fork give a branch a Task.
    let nobody = [branch("claude/funny-name", 1, 800)];
    let mut foreign = pull(7, "open", "claude/funny-name", &sha(1), 100);
    foreign["head"]["repo"] = fork;
    let found = World::new(&nobody, &[titled(foreign, ONE)]).found();
    assert_eq!(found.active, []);
    assert_eq!(found.unmapped, ["claude/funny-name"]);
}

/// GitHub answers under the new name after a repository was renamed.
#[test]
fn should_know_its_own_pull_requests_after_the_repository_was_renamed() {
    let mut own = pull(8, "open", NAME, &sha(1), 700);
    for side in ["head", "base"] {
        own[side]["repo"]["full_name"] = "owner/new-name".into();
    }
    let found = World::new(&[branch(NAME, 1, 800)], &[own]).found();
    assert_eq!(judged(&found), [(ONE, 700, true)]);
}

// ---- Tasks ----

#[test]
fn should_find_the_task_in_the_title_of_an_open_pull_request() {
    let funny = "claude/funny-name";
    let survey = |name: &str, state: &str, title: &str| {
        let p = titled(pull(7, state, name, &sha(1), 700), title);
        World::new(&[branch(name, 1, 800)], &[p]).found()
    };
    assert_eq!(
        judged(&survey(funny, "open", "x [pd-demo-01]")),
        [(ONE, 700, true)]
    );
    for (name, state, title) in [
        (funny, "closed", ONE),
        (funny, "merged", ONE),
        (funny, "open", "PD-DEMO-01 PD-DEMO-02"),
        (funny, "open", "nothing"),
        // Name and title disagree.
        (NAME, "open", TWO),
    ] {
        let found = survey(name, state, title);
        assert_eq!(found.unmapped, [name], "{state} {title}");
        assert_eq!((found.active, found.left_out), (vec![], vec![]), "{title}");
    }
}

#[test]
fn should_count_an_unstarted_branch_only_without_any_pull_request() {
    let mut idle = branch(NAME, 1, 800);
    idle.has_commits = false;
    let found = World::new(&[idle.clone()], &[]).found();
    assert_eq!(judged(&found), [(ONE, 800, false)]);
    // Of another branch, which is gone.
    let gone = "claude/pd-demo-01-gone";
    for state in ["closed", "merged"] {
        let world = World::new(&[idle.clone()], &[pull(7, state, gone, &sha(2), 100)]);
        assert_eq!(world.found().active, [], "{state}");
    }
}

#[test]
fn should_not_judge_what_the_scan_could_not_tell() {
    // GitHub has a branch of the Task that this computer cannot keep.
    let mut world = World::new(&[branch(NAME, 1, 800), branch("x/pd-demo-02", 2, 700)], &[]);
    let skipped = |name: &str, task: Option<&str>| Skipped {
        name: name.into(),
        task: task.map(String::from),
    };
    world.scan().skipped = vec![skipped("PD-demo-01", Some(ONE))];
    let found = world.found();
    assert_eq!(judged(&found), [(TWO, 700, false)]);
    assert_eq!(whys(&found), [(ONE, Why::BranchNotKept)]);
    assert_eq!(found.not_kept, [skipped("PD-demo-01", Some(ONE))]);
    // Only its pull request tells the Task.
    world.scan().skipped = vec![skipped("Funny", None)];
    world.gh.pulls = vec![titled(pull(7, "open", "Funny", &sha(3), 700), ONE)];
    assert_eq!(whys(&world.found()), [(ONE, Why::BranchNotKept)]);
    // The card of the Task is damaged.
    let mut world = World::new(&[branch(NAME, 1, 800)], &[]);
    world.scan().tasks.remove(0);
    world.scan().unusable_cards = vec![ONE.into()];
    let found = world.found();
    assert_eq!(whys(&found), [(ONE, Why::CardUnusable)]);
    assert_eq!(found.unusable_cards, [ONE]);
}

// ---- 08-5 ----

/// What the use case says; the result file and exit codes come with T27.
#[test]
fn s_alert_08_5_branch_fetch_fails() {
    let r = Repo::new();
    let id = r.commit("work", "main", 800);
    r.here(NAME, &id);
    let world = World::new(&[], &[]);
    let found = world.survey_with(&r.git()).unwrap();
    assert_eq!(judged(&found), [(ONE, 800, false)]);
    let git = r.git();
    fs::rename(r.dir("origin.git"), r.dir("away")).unwrap();
    let why = world.survey_with(&git).unwrap_err();
    assert_eq!(why, "the branches on GitHub could not be fetched");
    assert_eq!(world.asked(), [""; 0], "no use asking GitHub");
}

#[test]
fn s_alert_08_5_github_unreadable() {
    let world = || {
        let mut pulls = vec![pull(1, "open", NAME, &sha(1), 800)];
        pulls.extend((2..151).map(|n| pull(n, "closed", "x", &sha(n), 100)));
        let branches = [branch(NAME, 1, 900), branch("x/pd-demo-02", 2, 800)];
        World::new(&branches, &pulls)
    };
    assert_eq!(judged(&world().found()).len(), 2);
    let said = || Some(Err(format!("HTTP 502 {TOKEN} secret")));
    let page = |n: u32, answer: fn() -> Said| {
        move |path: &str| path.ends_with(&format!("&page={n}")).then(answer).flatten()
    };
    let without = |key: &'static str| {
        let mut damaged = pull(9, "open", NAME, &sha(1), 100);
        match key.split_once('/') {
            Some((outer, inner)) => damaged[outer][inner].take(),
            None => damaged[key].take(),
        };
        let text = json!([damaged]).to_string();
        world().fails(move |path| path.ends_with("&page=1").then(|| Ok(text.clone())))
    };
    let mut no_token = world();
    no_token.token = None;
    let mut empty_token = world();
    empty_token.token = Some(String::new());
    // Two pages, one check and the question for the other branch.
    let mut slow = world();
    slow.gh.seconds_per_call = 40;
    let mut spent = world();
    spent.budget = 0;
    for (name, world) in [
        ("all fails", world().fails(move |_| said())),
        (
            "page 2 fails",
            world().fails(page(2, || Some(Err("x".into())))),
        ),
        (
            "time limit",
            world().fails(page(1, || Some(Err("gh timed out".into())))),
        ),
        (
            "not JSON",
            world().fails(page(2, || Some(Ok("<html>".into())))),
        ),
        ("no list", world().fails(page(1, || Some(Ok("{}".into()))))),
        ("no number", without("number")),
        ("no state", without("state")),
        ("no time", without("updated_at")),
        ("no draft", without("draft")),
        ("no title", without("title")),
        ("no head", without("head/sha")),
        ("no name", without("head/ref")),
        ("no base", without("base/repo")),
        ("no token", no_token),
        ("empty token", empty_token),
        ("time used up on the way", slow),
        ("no time at all", spent),
    ] {
        let why = world.survey().expect_err(name);
        assert!(why.contains("GitHub"), "{name}: {why}");
        for word in ["502", "secret", TOKEN, "html"] {
            assert!(!why.contains(word), "{name}: {why}");
        }
    }
}

#[test]
fn s_alert_08_5_one_question_fails() {
    let branches = [
        branch(NAME, 1, 900),
        branch("claude/pd-demo-01-y", 3, 850),
        branch("x/pd-demo-02", 2, 800),
    ];
    let undecided = |task: &str, branches: &[&str]| Undecided {
        task: Some(task.into()),
        branches: branches.iter().map(|b| b.to_string()).collect(),
    };
    let one = [undecided(ONE, &[NAME, "claude/pd-demo-01-y"])];
    // The question for one branch.
    let fails = |path: &str| path.contains("pd-demo-01-x").then(|| Err("x".into()));
    let found = World::new(&branches, &[]).fails(fails).found();
    assert_eq!(judged(&found), [(TWO, 800, false)]);
    assert_eq!(found.undecided, one);
    // The checks of one pull request.
    let pulls = [pull(7, "open", NAME, &sha(1), 700)];
    let fails = |arg: &str| (arg == "7").then(|| Err("x".into()));
    let found = World::new(&branches, &pulls).fails(fails).found();
    assert_eq!(judged(&found), [(TWO, 800, false)]);
    assert_eq!(found.undecided, one);
    // A branch that belongs to no Task by its name.
    let lone = [branch("funny", 5, 900), branch("x/pd-demo-02", 2, 800)];
    let fails = |path: &str| path.contains("funny").then(|| Err("x".into()));
    let found = World::new(&lone, &[]).fails(fails).found();
    assert_eq!(judged(&found), [(TWO, 800, false)]);
    let nobody = Undecided {
        task: None,
        branches: vec!["funny".into()],
    };
    assert_eq!((found.undecided, found.unmapped), (vec![nobody], vec![]));
    // GitHub as a whole goes away after the list.
    let fails = |path: &str| path.contains("head=").then(|| Err("x".into()));
    let world = World::new(&branches, &[]).fails(fails);
    assert!(world.survey().unwrap_err().contains("GitHub"));
}

#[test]
fn s_alert_08_5_no_candidates_no_token() {
    let mut other = branch("feature/pd-demo-01-other", 2, 100);
    other.has_commits = false;
    for branches in [vec![], vec![branch(NAME, 1, 900)], vec![other]] {
        let mut world = World::new(&branches, &[]).status("Done", 100);
        world.token = None;
        let found = world.found();
        assert_eq!((found.active, found.undecided), (vec![], vec![]));
        assert_eq!(*world.gh.calls.borrow(), [[""; 0]; 0]);
    }
}

// ---- 08-6 ----

#[test]
fn s_alert_08_6_latest_activity() {
    let second = branch("claude/pd-demo-01-y", 2, 10);
    let mine = [branch(NAME, 1, 800)];
    let open = |updated: i64| [pull(7, "open", NAME, &sha(1), updated)];
    let mut running = World::new(&mine, &open(800));
    running.gh.running = vec![7];
    let mut just_ended = World::new(&mine, &open(800));
    just_ended.ci_last_seen = BTreeMap::from([(ONE.into(), NOW - 45 * 60), (TWO.into(), NOW)]);
    let mut long_ended = World::new(&mine, &open(30));
    long_ended.ci_last_seen = just_ended.ci_last_seen.clone();
    for (name, world, idle, ci) in [
        (
            "updated 800 minutes ago",
            World::new(&mine, &open(800)),
            800,
            CiState::Green,
        ),
        (
            "updated 30 minutes ago",
            World::new(&mine, &open(30)),
            30,
            CiState::Green,
        ),
        ("CI is running", running, 0, CiState::Running),
        (
            "a second branch",
            World::new(&[mine[0].clone(), second], &open(800)),
            10,
            CiState::Green,
        ),
        ("CI just ended", just_ended, 45, CiState::Green),
        (
            "CI ended before the last update",
            long_ended,
            30,
            CiState::Green,
        ),
    ] {
        let found = world.found();
        assert_eq!(judged(&found), [(ONE, idle, true)], "{name}");
        let one = &found.active[0];
        let expected = OpenPull {
            number: 7,
            draft: false,
            ci,
        };
        assert_eq!(one.open_pulls, [expected], "{name}");
        assert_eq!(one.ci_running, ci == CiState::Running, "{name}");
    }
}

#[test]
fn s_alert_08_6_unusable_times() {
    let mut unknown = branch("claude/pd-demo-01-y", 2, 0);
    unknown.at = None;
    let later = branch("claude/pd-demo-01-y", 2, -1);
    let mine = branch(NAME, 1, 800);
    let pulls = [pull(7, "open", NAME, &sha(1), -1)];
    let mut card = World::new(std::slice::from_ref(&mine), &[]).status("In Progress", 3000);
    card.scan().tasks[0].updated_at = "yesterday".into();
    for (name, world) in [
        (
            "a commit later than now",
            World::new(std::slice::from_ref(&later), &[]),
        ),
        ("no time", World::new(&[unknown.clone()], &[])),
        // The Task may well be moving.
        ("one of two later", World::new(&[mine.clone(), later], &[])),
        (
            "one of two unknown",
            World::new(&[mine.clone(), unknown], &[]),
        ),
        (
            "a pull request later than now",
            World::new(std::slice::from_ref(&mine), &pulls),
        ),
        ("In Progress since when?", card),
    ] {
        let found = world.found();
        assert_eq!(found.active, [], "{name}");
        assert_eq!(whys(&found), [(ONE, Why::TimeUnusable)], "{name}");
    }
    // Exactly now is no future.
    let found = World::new(&[branch(NAME, 1, 0)], &[]).found();
    assert_eq!(judged(&found), [(ONE, 0, false)]);
}

// ---- what GitHub is asked ----

#[test]
fn should_read_the_list_as_far_as_the_baseline_and_not_further() {
    let list = |page: u32| {
        format!(
            "repos/owner/name/pulls?state=all&sort=updated&direction=desc&per_page=100&page={page}"
        )
    };
    let mine = [branch(NAME, 1, 900)];
    // All of them are of `NAME`, so no branch is asked for.
    let pulls = |newer: u64, older: u64| -> Vec<Value> {
        let one = |n: u64, updated| pull(n, "closed", NAME, &sha(1), updated);
        let newer = (1..=newer).map(|n| one(n, 100));
        newer
            .chain((1001..1001 + older).map(|n| one(n, 2500)))
            .collect()
    };
    for (newer, older, pages) in [
        (1, 0, 1),
        (99, 0, 1),
        // It cannot be told that this was all.
        (100, 0, 2),
        (120, 200, 2),
        (100, 200, 2),
        (99, 200, 1),
        (250, 0, 3),
    ] {
        let world = World::new(&mine, &pulls(newer, older));
        assert_eq!(whys(&world.found()), [(ONE, Why::Finished)]);
        let expected: Vec<String> = (1..=pages).map(list).collect();
        assert_eq!(world.asked(), expected, "{newer} {older}");
    }
    // Every page of a branch counts, too: the last one has the open pull request.
    let mut many = pulls(0, 130);
    many.push(pull(5, "open", NAME, &sha(1), 2600));
    let world = World::new(&mine, &many);
    assert_eq!(judged(&world.found()), [(ONE, 900, true)]);
    assert_eq!(world.asked().len(), 3);
}

#[test]
fn should_ask_once_for_each_branch_that_the_list_does_not_have() {
    let odd = "分支/a&b=c#%+d e?";
    let branches = [
        branch(NAME, 1, 900),
        branch(odd, 2, 900),
        // Before the baseline: a pull request that moved since would be in the list.
        branch("ancient", 3, 2500),
        branch("x/pd-demo-02", 4, 800),
    ];
    let world = World::new(&branches, &[pull(7, "open", "x/pd-demo-02", &sha(4), 700)]);
    let found = world.found();
    assert_eq!(judged(&found), [(ONE, 900, false), (TWO, 700, true)]);
    assert_eq!(found.unmapped, [odd, "ancient"]);
    let asked = world.asked();
    let heads = asked.iter().filter_map(|p| p.split_once("&head=owner:"));
    let heads: Vec<String> = heads
        .map(|(_, h)| decoded(h.split('&').next().unwrap()))
        .collect();
    assert_eq!(heads, [NAME, odd]);
    // The list, two branches and the checks of one pull request.
    assert_eq!(world.gh.calls.borrow().len(), 4);
}

#[test]
fn should_not_ask_about_a_repository_that_is_none() {
    let world = World::new(&[], &[]);
    for repo in ["", "name", "a/b/c", "a/b?x=1", "../b", "/b", "a/", "a b/c"] {
        let pulls = GhPulls::new(&world.gh, Some(TOKEN.into()), repo);
        let answer = pulls.pulls(None, 1, Duration::from_secs(9));
        assert!(matches!(answer, Err(PortError::Unavailable(_))), "{repo}");
    }
    assert_eq!(world.gh.calls.borrow().len(), 0);
}

#[test]
fn should_not_repeat_what_github_said() {
    for answer in [
        Err(format!("HTTP 401 {TOKEN}")),
        Ok(format!("<html>{TOKEN}")),
    ] {
        let world = World::new(&[], &[]).fails(move |_| Some(answer.clone()));
        let pulls = GhPulls::new(&world.gh, Some(TOKEN.into()), REPO);
        let why = pulls.pulls(None, 1, Duration::from_secs(9)).unwrap_err();
        let why = format!("{why:?} {why}");
        for word in ["401", "html", TOKEN] {
            assert!(!why.contains(word), "{why}");
        }
    }
}

#[test]
fn should_carry_what_the_list_says() {
    let mut draft = pull(7, "open", NAME, &sha(1), 700);
    draft["draft"] = true.into();
    let merged = pull(8, "merged", NAME, &sha(2), 800);
    let mut lost = pull(9, "closed", NAME, &sha(3), 900);
    lost["head"]["repo"] = Value::Null;
    let world = World::new(&[], &[draft, merged, lost]);
    let pulls = GhPulls::new(&world.gh, Some(TOKEN.into()), REPO);
    let page = pulls.pulls(None, 1, Duration::from_secs(9)).unwrap();
    assert!(page.is_last);
    let expected = |number, state, draft, head: u64, updated, repo: Option<&str>| PullRequest {
        number,
        title: "a title".into(),
        state,
        draft,
        branch: NAME.into(),
        head_sha: sha(head),
        head_repo: repo.map(String::from),
        base_repo: REPO.into(),
        updated_at: ago(updated),
    };
    let all = [
        expected(7, PullState::Open, true, 1, 700, Some(REPO)),
        expected(8, PullState::Merged, false, 2, 800, Some(REPO)),
        expected(9, PullState::Closed, false, 3, 900, None),
    ];
    assert_eq!(page.pulls, all);
    // An id that git would take for an option.
    let mut odd = pull(1, "open", NAME, "--all", 1);
    odd["head"]["sha"] = "--all".into();
    let world = World::new(&[], &[odd]);
    let pulls = GhPulls::new(&world.gh, Some(TOKEN.into()), REPO);
    assert!(pulls.pulls(None, 1, Duration::from_secs(9)).is_err());
}
