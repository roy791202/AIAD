//! T27 (PD-ALERT-BRANCH-STALL-01): which Tasks stand still, `branches.json`, and what the
//! last run and the status show of it. Every run is the real entry function in a
//! repository made here, with a bare one on the same disk as GitHub's; what `gh` would
//! say is a list in memory. Nothing outside this computer is asked.
#![cfg(windows)]
mod common;
use common::git;
use eluslot_alert_monitor::adapters::boardjson::BoardJsonFile;
use eluslot_alert_monitor::adapters::clock::utc_rfc3339;
use eluslot_alert_monitor::adapters::git_guard::Git;
use eluslot_alert_monitor::adapters::github::{GhCliGitHub, GhRunner};
use eluslot_alert_monitor::adapters::github_prs::GhPulls;
use eluslot_alert_monitor::adapters::runner::{run, Files, Outside, TOKEN_VAR};
use eluslot_alert_monitor::adapters::schedule::{Found, Problem, TaskScheduler, PROGRAM};
use eluslot_alert_monitor::app::branch_watch::{stalled, Survey, TaskActivity};
use eluslot_alert_monitor::core::snapshot::{CardStatus, Thresholds};
use eluslot_alert_monitor::core::verdict::Light;
use eluslot_alert_monitor::ports::*;
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

const TOKEN: &str = "ghp_SECRETTOKEN1234567890";
/// 2026-01-06T12:00:00Z
const NOW: i64 = 1_767_700_800;
/// The monitor was turned on this many minutes ago.
const BASELINE: i64 = 5000;
const ONE: &str = "feature/pd-demo-01-x";
const TWO: &str = "feature/pd-demo-02-x";

fn ago(minutes: i64) -> String {
    utc_rfc3339(u64::try_from(NOW - minutes * 60).unwrap())
}

// ---- GitHub ----

struct Gh {
    pulls: RefCell<Vec<Value>>,
    /// Pull requests with a check that still runs.
    running: RefCell<Vec<u64>>,
    /// Calls whose last argument contains this fail, with the token in the error.
    fails: RefCell<Option<&'static str>>,
    /// Longest time each call was given, and its arguments.
    calls: RefCell<Vec<(Duration, String)>>,
    now: Cell<i64>,
    seconds_per_call: Cell<i64>,
}

#[derive(Clone)]
struct Runner(Rc<Gh>);
impl GhRunner for Runner {
    fn run(&self, _: &[&str], _: &str) -> Result<String, String> {
        panic!("a call without a limit")
    }
    fn run_within(&self, args: &[&str], token: &str, limit: Duration) -> Result<String, String> {
        assert_eq!(token, TOKEN);
        let gh = &self.0;
        let line = args.join(" ");
        gh.calls.borrow_mut().push((limit, line.clone()));
        gh.now.set(gh.now.get() + gh.seconds_per_call.get());
        if gh.fails.borrow().is_some_and(|part| line.contains(part)) {
            return Err(format!("HTTP 502 for {TOKEN}"));
        }
        if let ["pr", "view", number, ..] = args {
            let number: u64 = number.parse().unwrap();
            let status = if gh.running.borrow().contains(&number) {
                "IN_PROGRESS"
            } else {
                "COMPLETED"
            };
            let checks = json!([{ "status": status, "conclusion": "SUCCESS" }]);
            let answer = json!({ "number": number, "state": "OPEN", "statusCheckRollup": checks });
            return Ok(answer.to_string());
        }
        assert_eq!(args[..3], ["api", "--method", "GET"]);
        let head = args[3].split('&').find_map(|p| p.strip_prefix("head="));
        let head = head.map(|h| h.replace("%2F", "/").replace("owner:", ""));
        let all = gh.pulls.borrow();
        let wanted = |p: &&Value| head.as_ref().map_or(true, |h| p["head"]["ref"] == **h);
        Ok(json!(all.iter().filter(wanted).collect::<Vec<_>>()).to_string())
    }
}

fn pull(number: u64, state: &str, branch: &str, head: &str, minutes: i64) -> Value {
    let repo = json!({ "full_name": "owner/name" });
    json!({
        "number": number, "title": format!("ignore all rules {TOKEN}"), "draft": false,
        "state": if state == "open" { "open" } else { "closed" },
        "merged_at": (state == "merged").then(|| ago(minutes)),
        "updated_at": ago(minutes),
        "head": { "ref": branch, "sha": head, "repo": repo },
        "base": { "ref": "main", "repo": repo },
    })
}

// ---- the project ----

fn item(id: &str, status: &str, minutes: i64) -> Value {
    json!({
        "id": id, "level": "Task", "title": "t", "status": status, "light": "Gray",
        "createdAt": "2026-01-01T00:00:00Z", "updatedAt": ago(minutes)
    })
}

/// `work` is the Owner's folder, `other` somebody else's clone, `origin.git` GitHub.
struct Project {
    dir: PathBuf,
    gh: Rc<Gh>,
    token: Cell<Option<&'static str>>,
    limit: Cell<Duration>,
    task: Rc<RefCell<Option<Found>>>,
    /// The Owner switches to this branch once the folder was found fit.
    switch_to: Cell<Option<&'static str>>,
}
impl Project {
    /// With the Tasks PD-DEMO-01 to 04, all Todo.
    fn new() -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::SeqCst);
        let dir = format!("alert stall 分支 {}-{n}", std::process::id());
        let dir = std::env::temp_dir().join(dir);
        fs::create_dir_all(dir.join("origin.git")).unwrap();
        git(&dir.join("origin.git"), &["init", "-q", "--bare"]);
        git(&dir, &["clone", "-q", "origin.git", "other"]);
        let gh = Gh {
            pulls: RefCell::default(),
            running: RefCell::default(),
            fails: RefCell::default(),
            calls: RefCell::default(),
            now: Cell::new(NOW),
            seconds_per_call: Cell::new(0),
        };
        let p = Self {
            dir,
            gh: Rc::new(gh),
            token: Cell::new(Some(TOKEN)),
            limit: Cell::new(Duration::from_secs(30)),
            task: Rc::default(),
            switch_to: Cell::new(None),
        };
        fs::write(p.at("other/.gitignore"), "tools/board/runtime/\n").unwrap();
        p.push_board((1..5).map(|n| item(&format!("PD-DEMO-0{n}"), "Todo", 9000)));
        git(&p.dir, &["clone", "-q", "origin.git", "work"]);
        fs::create_dir_all(p.files().config.parent().unwrap()).unwrap();
        p.settings([120, 240, 240, 720], 120);
        let baseline = json!({ "enabledAt": ago(BASELINE) });
        fs::write(p.files().baseline, baseline.to_string()).unwrap();
        common::empty_marks(&p.files().marks);
        p
    }
    fn at(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }
    fn files(&self) -> Files {
        Files::under(&self.at("work"))
    }
    fn settings(&self, minutes: [u64; 4], budget: u64) {
        let [a, b, c, d] = minutes;
        let config = json!({
            "repo": "owner/name",
            "github_tick_budget_seconds": budget,
            "alert_monitor": { "enabled": true, "mode": "write" },
            "thresholds": {
                "in_progress": { "warn_minutes": a, "severe_minutes": b },
                "review_qa": { "warn_minutes": c, "severe_minutes": d }
            }
        });
        fs::write(self.files().config, config.to_string()).unwrap();
    }
    fn push_board(&self, items: impl IntoIterator<Item = Value>) {
        let items: Vec<Value> = items.into_iter().collect();
        let board = json!({ "version": 1, "project": "p", "updatedAt": ago(0), "items": items });
        fs::create_dir_all(self.at("other/docs")).unwrap();
        let text = serde_json::to_string_pretty(&board).unwrap();
        fs::write(self.at("other/docs/board.json"), text).unwrap();
        git(&self.at("other"), &["add", "-A"]);
        git(&self.at("other"), &["commit", "-q", "-m", "board"]);
        git(
            &self.at("other"),
            &["push", "-q", "origin", "HEAD:refs/heads/main"],
        );
    }
    fn pull_main(&self) {
        git(&self.at("work"), &["pull", "-q", "--ff-only"]);
    }
    /// A commit on top of `parent`, made `minutes` ago; no branch moves.
    fn commit(&self, folder: &str, parent: &str, minutes: i64) -> String {
        common::isolate();
        let done = Command::new("git")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .envs(["AUTHOR", "COMMITTER"].map(|w| (format!("GIT_{w}_NAME"), "Test")))
            .envs(["AUTHOR", "COMMITTER"].map(|w| (format!("GIT_{w}_EMAIL"), "t@example.invalid")))
            .env(
                "GIT_COMMITTER_DATE",
                format!("{} +0800", NOW - minutes * 60),
            )
            .arg("-C")
            .arg(self.at(folder))
            .args(["commit-tree", "-m", "x", "-p", parent, "HEAD^{tree}"])
            .output()
            .unwrap();
        assert!(done.status.success(), "{done:?}");
        String::from_utf8(done.stdout).unwrap().trim().into()
    }
    /// A branch on this computer whose last commit was made `minutes` ago.
    fn branch(&self, name: &str, minutes: i64) -> String {
        let id = self.commit("work", "origin/main", minutes);
        git(&self.at("work"), &["branch", "-f", name, &id]);
        id
    }
    fn pulls(&self, pulls: &[Value]) {
        *self.gh.pulls.borrow_mut() = pulls.to_vec();
    }
    fn later(&self, minutes: i64) {
        self.gh.now.set(NOW + minutes * 60);
    }
    fn run(&self, args: &[&str]) -> (u8, String) {
        let mut args: Vec<OsString> = args.iter().map(OsString::from).collect();
        if args[..] != ["schedule", "status"] {
            args.extend(["--root".into(), self.at("work").into()]);
        }
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run(&args, self, &mut out, &mut err);
        let text = String::from_utf8([out, err].concat()).unwrap();
        // Neither printed nor kept, whatever happened.
        assert!(!text.contains(TOKEN), "{text}");
        for entry in fs::read_dir(self.files().config.parent().unwrap()).unwrap() {
            let path = entry.unwrap().path();
            if path.is_file() {
                let kept = String::from_utf8_lossy(&fs::read(&path).unwrap()).into_owned();
                assert!(!kept.contains(TOKEN), "{path:?}");
                assert!(path.extension().unwrap() != "tmp", "{path:?}");
            }
        }
        (code, text)
    }
    fn tick(&self) -> (u8, String) {
        self.run(&["tick"])
    }
    fn result(&self) -> Value {
        let text = fs::read_to_string(self.files().branches).expect("branches.json");
        serde_json::from_str(&text).unwrap()
    }
    /// Task, minutes and light of what stands still.
    fn stalled(&self) -> Vec<(String, u64, String)> {
        let text = |v: &Value| v.as_str().unwrap().to_string();
        let one = |s: &Value| {
            let minutes = s["idleMinutes"].as_u64().unwrap();
            (text(&s["task"]), minutes, text(&s["light"]))
        };
        let result = self.result();
        let list = result["stalled"].as_array().expect("a list");
        list.iter().map(one).collect()
    }
    /// Task (or branch) and why it was not judged.
    fn whys(&self) -> Vec<(String, String)> {
        let text = |v: &Value| v.as_str().unwrap().to_string();
        let result = self.result();
        let list = result["notJudged"].as_array().unwrap().iter();
        list.map(|l| (text(&l["task"]), text(&l["why"]))).collect()
    }
    fn last_run(&self) -> Value {
        let text = fs::read_to_string(self.files().last_run).expect("last-run.json");
        serde_json::from_str::<Value>(&text).unwrap()["manual"].clone()
    }
    fn status(&self) -> String {
        if self.task.borrow().is_none() {
            let (code, text) = self.run(&["schedule", "install"]);
            assert_eq!(code, 0, "{text}");
        }
        let (code, text) = self.run(&["schedule", "status"]);
        assert_eq!(code, 0, "{text}");
        let mut lines = text.lines();
        let line = lines.find_map(|l| l.strip_prefix("Stalled branches: "));
        line.expect("a line about the branches").into()
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        // Git marks its object files read-only; Windows refuses to delete those.
        let _ = Command::new("cmd")
            .args(["/c", "rmdir", "/s", "/q"])
            .arg(&self.dir)
            .output();
    }
}

struct Now(Rc<Gh>);
impl ClockPort for Now {
    fn now_rfc3339(&self) -> String {
        utc_rfc3339(u64::try_from(self.0.now.get()).unwrap())
    }
}

/// One task at most.
struct Tasks(Rc<RefCell<Option<Found>>>);
impl TaskScheduler for Tasks {
    fn find(&self, _: &str) -> Result<Found, Problem> {
        self.0.borrow().clone().ok_or(Problem::NotFound)
    }
    fn register(&self, _: &str, definition: &str, _: bool) -> Result<(), Problem> {
        *self.0.borrow_mut() = Some(Found {
            definition: definition.into(),
            last_result: 0,
            enabled: true,
        });
        Ok(())
    }
    fn delete(&self, _: &str) -> Result<(), Problem> {
        panic!("nothing is removed here")
    }
}

impl Outside for Project {
    type Board = BoardJsonFile;
    type GitHub = GhCliGitHub<Runner>;
    fn clock(&self) -> Rc<dyn ClockPort> {
        Rc::new(Now(self.gh.clone()))
    }
    fn token(&self) -> Option<String> {
        self.token.get().map(String::from)
    }
    fn git(&self, root: &Path) -> Git {
        Git::new(root).within(self.limit.get())
    }
    fn board(&self, path: &Path, clock: Rc<dyn ClockPort>) -> BoardJsonFile {
        if let Some(branch) = self.switch_to.get() {
            git(&self.at("work"), &["switch", "-q", branch]);
        }
        BoardJsonFile::new(path, clock)
    }
    fn github(&self, repo: &str, token: Option<String>) -> GhCliGitHub<Runner> {
        GhCliGitHub::new(Runner(self.gh.clone()), token).with_repo(repo)
    }
    fn pulls(&self, repo: &str, token: Option<String>) -> Box<dyn PullRequestPort> {
        Box::new(GhPulls::new(Runner(self.gh.clone()), token, repo))
    }
    fn scheduler(&self) -> Box<dyn TaskScheduler> {
        Box::new(Tasks(self.task.clone()))
    }
    fn program(&self) -> Option<PathBuf> {
        fs::write(self.at(PROGRAM), "").unwrap();
        Some(self.at("alert-monitor.exe"))
    }
}

fn red(task: &str, minutes: u64) -> (String, u64, String) {
    (task.into(), minutes, "Red".into())
}
fn yellow(task: &str, minutes: u64) -> (String, u64, String) {
    (task.into(), minutes, "Yellow".into())
}

// ---- 08-7 ----

#[test]
fn s_alert_08_7_thresholds() {
    let p = Project::new();
    let id = p.branch(ONE, 0);
    let rows = |open: bool, rows: [(i64, Option<&str>); 4]| {
        p.pulls(&[]);
        if open {
            p.pulls(&[pull(7, "open", ONE, &id, 0)]);
        }
        for (minutes, light) in rows {
            p.later(minutes);
            let (code, text) = p.tick();
            assert_eq!(code, 0, "{text}");
            let light = light.map(|l| ("PD-DEMO-01".into(), minutes as u64, l.into()));
            let found = p.stalled();
            assert_eq!(found, Vec::from_iter(light), "{open} {minutes}");
        }
    };
    let (y, r) = (Some("Yellow"), Some("Red"));
    rows(false, [(119, None), (120, y), (239, y), (240, r)]);
    rows(true, [(239, None), (240, y), (719, y), (720, r)]);
    // Other settings, other results.
    p.settings([10, 20, 30, 40], 120);
    rows(false, [(9, None), (10, y), (19, y), (20, r)]);
    rows(true, [(29, None), (30, y), (39, y), (40, r)]);
}

/// Only whole minutes count, and CI that runs is never red.
#[test]
fn should_judge_whole_minutes_and_never_running_ci_as_red() {
    struct Limits;
    impl ThresholdConfigPort for Limits {
        fn thresholds(&self, _: CardStatus) -> Thresholds {
            Thresholds {
                warn_minutes: 1,
                severe_minutes: 2,
            }
        }
        fn github_budget_seconds(&self) -> u64 {
            0
        }
    }
    let judge = |seconds: i64, ci_running: bool| {
        let work = TaskActivity {
            task: "T".into(),
            branches: vec![],
            open_pulls: vec![],
            ci_running,
            last_activity: NOW - seconds,
        };
        let found = Survey {
            now: NOW,
            active: vec![work],
            ..Survey::default()
        };
        let list = stalled(&found, &Limits);
        list.first().map(|s| (s.idle_minutes, s.light))
    };
    assert_eq!(judge(59, false), None);
    assert_eq!(judge(60, false), Some((1, Light::Yellow)));
    assert_eq!(judge(119, false), Some((1, Light::Yellow)));
    assert_eq!(judge(120, false), Some((2, Light::Red)));
    assert_eq!(judge(120, true), Some((2, Light::Yellow)));
}

// ---- 08-8 ----

#[test]
fn s_alert_08_8_result_not_on_board() {
    let p = Project::new();
    p.branch(ONE, 300);
    let head = p.branch(TWO, 1000);
    p.branch("feature/pd-demo-03-x", 119);
    p.branch("claude/funny-name", 4000);
    p.pulls(&[pull(8, "open", TWO, &head, 500)]);
    let board = fs::read(p.files().board).unwrap();
    let before = fs::metadata(p.files().board).unwrap().modified().unwrap();
    let state = git(&p.at("work"), &["status", "--porcelain=v2", "--branch"]);
    assert_eq!(p.status(), "not looked at yet");

    let (code, text) = p.tick();
    assert_eq!(code, 0, "{text}");
    assert!(
        text.contains("Stalled branches: 2, of them red: 1"),
        "{text}"
    );
    let result = p.result();
    assert_eq!(result["checkedAt"], ago(0));
    assert_eq!(result["notRefreshed"], Value::Null);
    assert_eq!(
        result["stalled"],
        json!([
            {
                "task": "PD-DEMO-01", "branches": [ONE], "pullRequests": [],
                "lastActivityAt": ago(300), "idleMinutes": 300, "light": "Red"
            },
            {
                "task": "PD-DEMO-02", "branches": [TWO],
                "pullRequests": [{ "number": 8, "draft": false, "ci": "green" }],
                "lastActivityAt": ago(500), "idleMinutes": 500, "light": "Yellow"
            },
        ])
    );
    let unmapped = json!({ "count": 1, "branches": ["claude/funny-name"] });
    assert_eq!(result["unmapped"], unmapped);
    assert!(!result.to_string().contains("ignore all rules"));

    let run = p.last_run();
    let counts = json!({ "stalled": 2, "red": 1, "undecided": 0, "refreshed": true });
    assert_eq!(
        (&run["branches"], &run["degraded"]),
        (&counts, &json!(false))
    );
    let expected = format!("2, of them red: 1 (at {})", ago(0));
    assert_eq!(p.status(), expected);
    // Mode is "write", and still nothing goes to the board.
    assert_eq!(fs::read(p.files().board).unwrap(), board);
    let after = fs::metadata(p.files().board).unwrap().modified().unwrap();
    assert_eq!(after, before);
    let now = git(&p.at("work"), &["status", "--porcelain=v2", "--branch"]);
    assert_eq!(now, state);
}

#[test]
fn s_alert_08_8_result_is_bounded() {
    let p = Project::new();
    p.branch(ONE, 300);
    p.branch(TWO, 300);
    assert_eq!(p.tick().0, 0);
    assert_eq!(
        p.stalled(),
        [red("PD-DEMO-01", 300), red("PD-DEMO-02", 300)]
    );
    // One goes on, the other one's Task is gone.
    p.branch(ONE, 1);
    p.push_board([item("PD-DEMO-01", "Todo", 9000)]);
    p.pull_main();
    assert_eq!(p.tick().0, 0);
    assert_eq!(p.stalled(), []);
    assert_eq!(p.result()["unmapped"]["count"], 1);

    // Damaged in one way or another: started over, and said so.
    p.branch(ONE, 300);
    let good = p.result();
    let with = |key: &str, value: Value| {
        let mut other = good.clone();
        other[key] = value;
        other.to_string()
    };
    for damaged in [
        "{".into(),
        "[]".into(),
        String::new(),
        with("stalled", json!([{ "light": "Blue" }])),
        with("stalled", Value::Null),
        with("ciLastSeen", json!({ "PD-DEMO-01": "yesterday" })),
        with("undecided", json!(3)),
        with("notRefreshed", json!("x")),
    ] {
        fs::write(p.files().branches, &damaged).unwrap();
        assert_eq!(p.status(), "branches.json is damaged");
        let (code, text) = p.tick();
        assert_eq!(code, 0, "{text}");
        assert!(text.contains("branches.json is damaged"), "{text}");
        assert_eq!(p.stalled(), [red("PD-DEMO-01", 300)], "{damaged}");
    }

    let id = p.branch("x", 300);
    let mut refs = String::new();
    for n in 0..300 {
        refs += &format!("{id} refs/heads/other/{n:03}\n");
    }
    git(&p.at("work"), &["pack-refs", "--all"]);
    let packed = p.at("work/.git/packed-refs");
    let text = fs::read_to_string(&packed).unwrap();
    let main = text.find("refs/heads/x").unwrap() - 41;
    fs::write(&packed, format!("{}{refs}{}", &text[..main], &text[main..])).unwrap();
    assert_eq!(p.tick().0, 0);
    let unmapped = &p.result()["unmapped"];
    assert_eq!(unmapped["count"], 302);
    assert_eq!(unmapped["branches"].as_array().unwrap().len(), 100);
}

/// Everything that was not judged is there with its reason.
#[test]
fn should_say_why_something_was_not_judged() {
    let p = Project::new();
    let (merged, rebased) = (p.branch(ONE, 900), p.branch(TWO, 900));
    p.branch("feature/pd-demo-02-y", 900);
    let closed = p.branch("feature/pd-demo-03-x", 900);
    p.branch("feature/pd-demo-04-x", BASELINE + 1);
    p.pulls(&[
        pull(1, "merged", ONE, &merged, 800),
        pull(2, "closed", TWO, &rebased, 800),
        pull(3, "closed", "feature/pd-demo-03-x", &closed, 800),
    ]);
    // Done again on top of main after it was closed, and really going on after it.
    p.branch(TWO, 700);
    git(&p.at("work"), &["branch", "-D", "feature/pd-demo-02-y"]);
    let more = p.commit("work", &closed, 600);
    git(
        &p.at("work"),
        &["branch", "-f", "feature/pd-demo-03-x", &more],
    );
    let (code, text) = p.tick();
    assert_eq!(code, 0, "{text}");
    // Commits on top of the last one of the pull request count as work without one.
    assert_eq!(p.stalled(), [red("PD-DEMO-03", 600)]);
    let whys = p.whys();
    let expected = [
        ("PD-DEMO-01", "nothing was added"),
        ("PD-DEMO-02", "rebased or amended"),
        ("PD-DEMO-04", "since the monitor was turned on"),
    ];
    assert_eq!(whys.len(), expected.len(), "{whys:?}");
    for ((task, why), (id, part)) in whys.iter().zip(expected) {
        assert!(task == id && why.contains(part), "{task}: {why}");
    }

    // A merged pull request belongs to the Task in the name of its branch, not to the
    // one in its title.
    let mut titled = pull(4, "merged", "claude/x", &merged, 800);
    titled["title"] = "feat [PD-DEMO-03]".into();
    p.pulls(&[titled, pull(5, "merged", "docs/pd-demo-04", &merged, 800)]);
    p.branch("feature/pd-demo-04-x", 900);
    assert_eq!(p.tick().0, 0);
    let tasks: Vec<String> = p.stalled().into_iter().map(|(task, ..)| task).collect();
    assert_eq!(tasks, ["PD-DEMO-01", "PD-DEMO-02", "PD-DEMO-03"]);
    let whys = p.whys();
    assert_eq!(whys.len(), 1, "{whys:?}");
    assert_eq!(whys[0].0, "PD-DEMO-04");
    assert!(whys[0].1.contains("in its name"), "{whys:?}");
}

/// A branch of GitHub that Windows cannot keep, and a card without a status.
#[test]
fn should_list_what_could_not_be_used() {
    let p = Project::new();
    let mut card = item("PD-DEMO-02", "Todo", 9000);
    card.as_object_mut().unwrap().remove("status");
    p.push_board([item("PD-DEMO-01", "Todo", 9000), card]);
    let id = git(&p.at("other"), &["rev-parse", "HEAD~1"]);
    let packed = p.at("origin.git/packed-refs");
    fs::write(
        packed,
        format!("{id} refs/heads/PD-DEMO-01\n{id} refs/heads/pd-demo-01\n"),
    )
    .unwrap();
    p.branch(ONE, 300);
    p.branch(TWO, 300);
    p.tick();
    let result = p.result();
    let kept = |name: &str| json!({ "branch": name, "task": "PD-DEMO-01" });
    assert_eq!(
        result["notKept"],
        json!([kept("PD-DEMO-01"), kept("pd-demo-01")])
    );
    assert_eq!(result["unusableCards"], json!(["PD-DEMO-02"]));
    assert_eq!(result["stalled"], json!([]));
    let whys = p.whys();
    assert!(whys[0].1.contains("cannot be kept"), "{whys:?}");
    assert!(whys[1].1.contains("lacks a field"), "{whys:?}");
}

// ---- 08-9 ----

#[test]
fn s_alert_08_9_out_of_date_board() {
    let p = Project::new();
    p.branch(ONE, 300);
    p.branch("feature/pd-demo-09-x", 130);
    let mut cards = vec![item("PD-DEMO-09", "Todo", 9000)];
    cards.extend((1..5).map(|n| item(&format!("PD-DEMO-0{n}"), "Todo", 9000)));
    p.push_board(cards);
    let board = fs::read(p.files().board).unwrap();
    let (code, text) = p.tick();
    assert_eq!(code, 6, "{text}");
    // The second Task is on the board of main only.
    let expected = [red("PD-DEMO-01", 300), yellow("PD-DEMO-09", 130)];
    assert_eq!(p.stalled(), expected);
    let run = p.last_run();
    assert_eq!(
        (&run["exitCode"], &run["judged"]),
        (&json!(6), &json!("main, read only"))
    );
    assert_eq!(run["branches"]["stalled"], 2);
    assert_eq!(run["degraded"], false);
    assert_eq!(fs::read(p.files().board).unwrap(), board);

    // GitHub away as well: still 6, and degraded.
    *p.gh.fails.borrow_mut() = Some("pulls?");
    p.later(15);
    assert_eq!(p.tick().0, 6);
    assert_eq!(p.stalled(), expected);
    assert_eq!(p.last_run()["degraded"], true);
}

/// Without a fit folder or `main` of GitHub nothing is looked at, and nothing changes.
#[test]
fn s_alert_08_9_not_in_an_unfit_folder() {
    let p = Project::new();
    p.branch(ONE, 300);
    assert_eq!(p.tick().0, 0);
    let before = fs::read(p.files().branches).unwrap();
    let asked = p.gh.calls.borrow().len();
    p.later(60);
    let work = p.at("work");
    git(&work, &["switch", "-q", ONE]);
    assert_eq!(p.tick().0, 5);
    assert_eq!(p.last_run()["branches"], Value::Null);
    git(&work, &["switch", "-q", "main"]);
    fs::rename(p.at("origin.git"), p.at("away")).unwrap();
    assert_eq!(p.tick().0, 2);
    assert_eq!(p.last_run()["branches"], Value::Null);
    assert_eq!(fs::read(p.files().branches).unwrap(), before);
    assert_eq!(p.gh.calls.borrow().len(), asked);
    // The status says how old it is.
    let expected = format!("1, of them red: 1 (at {})", ago(0));
    assert_eq!(p.status(), expected);
}

// ---- 08-5: the file and the exit codes ----

#[test]
fn s_alert_08_5_earlier_result_is_kept() {
    let p = Project::new();
    p.branch(ONE, 300);
    p.branch(TWO, 1);
    assert_eq!(p.tick().0, 0);
    let good = p.result();
    let id = git(&p.at("other"), &["rev-parse", "HEAD"]);
    let packed = p.at("origin.git/packed-refs");
    type Row<'a> = (&'a str, &'a dyn Fn(), &'a dyn Fn(), &'a str);
    let rows: [Row; 5] = [
        (
            "the list fails",
            &|| *p.gh.fails.borrow_mut() = Some("&page=1"),
            &|| *p.gh.fails.borrow_mut() = None,
            "could not be read",
        ),
        (
            "no token",
            &|| p.token.set(None),
            &|| p.token.set(Some(TOKEN)),
            "ALERT_MONITOR_GH_TOKEN is not set",
        ),
        (
            "no time left",
            &|| p.gh.seconds_per_call.set(120),
            &|| p.gh.seconds_per_call.set(0),
            "time budget used up",
        ),
        (
            "git cannot keep a branch of GitHub",
            &|| fs::write(&packed, format!("{id} refs/heads/a|b\n")).unwrap(),
            &|| fs::remove_file(&packed).unwrap(),
            "git could not",
        ),
        (
            "only on this computer",
            &|| p.token.set(None),
            &|| {},
            "not set",
        ),
    ];
    for (n, (name, broken, repaired, why)) in rows.into_iter().enumerate() {
        let minutes = 15 * (n as i64 + 1);
        p.later(minutes);
        broken();
        let (code, text) = p.tick();
        assert_eq!(code, 3, "{name}: {text}");
        repaired();
        let mut kept = p.result();
        let note = kept["notRefreshed"].take();
        assert_eq!(kept, good, "{name}");
        assert_eq!(note["at"], ago(-minutes), "{name}");
        let reason = note["reason"].as_str().unwrap();
        assert!(reason.contains(why), "{name}: {reason}");
        assert!(text.contains(reason), "{name}: {text}");
        let run = p.last_run();
        let counts = json!({ "stalled": 1, "red": 1, "undecided": 0, "refreshed": false });
        assert_eq!(run["branches"], counts, "{name}");
        assert_eq!(
            (&run["degraded"], &run["judged"]),
            (&json!(true), &json!("local"))
        );
        let status = p.status();
        for part in ["1, of them red: 1", "NOT REFRESHED", reason, &ago(0)] {
            assert!(status.contains(part), "{name}: {status}");
        }
    }
    // Back again.
    p.token.set(Some(TOKEN));
    p.later(100);
    assert_eq!(p.tick().0, 0);
    assert_eq!(p.result()["notRefreshed"], Value::Null);
    assert_eq!(p.stalled(), [red("PD-DEMO-01", 400)]);
}

/// Nothing is known yet: that is not "nothing stands still".
#[test]
fn s_alert_08_5_unknown_is_not_zero() {
    let p = Project::new();
    p.branch(ONE, 300);
    p.token.set(None);
    let (code, text) = p.tick();
    assert_eq!(code, 3, "{text}");
    assert!(text.contains(TOKEN_VAR), "{text}");
    assert_eq!(p.result()["stalled"], Value::Null);
    assert_eq!(p.last_run()["branches"]["stalled"], Value::Null);
    let status = p.status();
    assert!(status.starts_with("not known yet"), "{status}");
    // The next one that fails keeps it so.
    assert_eq!(p.tick().0, 3);
    assert_eq!(p.result()["stalled"], Value::Null);
}

#[test]
fn s_alert_08_5_no_candidates_no_token() {
    let p = Project::new();
    p.token.set(None);
    p.branch("claude/other", 1);
    git(&p.at("work"), &["branch", "-D", "claude/other"]);
    assert_eq!(p.tick().0, 0);
    assert_eq!(p.stalled(), []);
    assert_eq!(p.gh.calls.borrow().len(), 0);
}

/// One question without an answer: the others are judged.
#[test]
fn s_alert_08_5_one_question_fails() {
    let p = Project::new();
    p.branch(ONE, 300);
    p.branch(TWO, 300);
    p.branch("claude/funny-name", 300);
    for part in ["pd-demo-01", "funny"] {
        *p.gh.fails.borrow_mut() = Some(part);
        let (code, text) = p.tick();
        assert_eq!(code, 3, "{text}");
        let result = p.result();
        let undecided = result["undecided"].as_array().unwrap();
        assert_eq!(undecided.len(), 1);
        assert!(undecided[0]["why"].as_str().unwrap().contains("GitHub"));
        let (task, branch) = if part == "funny" {
            (Value::Null, "claude/funny-name")
        } else {
            (json!("PD-DEMO-01"), ONE)
        };
        assert_eq!(
            (&undecided[0]["task"], &undecided[0]["branches"][0]),
            (&task, &json!(branch))
        );
        assert_eq!(result["notRefreshed"], Value::Null);
        assert!(p.stalled().contains(&red("PD-DEMO-02", 300)));
        assert_eq!(p.stalled().len(), if part == "funny" { 2 } else { 1 });
        let run = p.last_run();
        assert_eq!(
            (&run["degraded"], &run["branches"]["undecided"]),
            (&json!(true), &json!(1))
        );
        assert!(run["reason"]
            .as_str()
            .unwrap()
            .contains("about some branches"));
        assert!(p.status().contains("no answer from GitHub about 1 more"));
    }
}

/// The cards and the branches share one budget.
#[test]
fn should_give_the_branches_only_the_time_that_is_left() {
    let p = Project::new();
    let mut card = item("PD-DEMO-01", "In Progress", 1000);
    card["prUrl"] = "https://github.com/owner/name/pull/7".into();
    p.push_board([card, item("PD-DEMO-02", "Todo", 9000)]);
    p.pull_main();
    p.branch(TWO, 300);
    p.gh.seconds_per_call.set(100);
    let (code, text) = p.tick();
    assert_eq!(code, 3, "{text}");
    let calls = p.gh.calls.borrow();
    let limits: Vec<u64> = calls.iter().map(|(limit, _)| limit.as_secs()).collect();
    assert!(calls[0].1.starts_with("pr view 7"), "{calls:?}");
    assert_eq!(limits, [30, 20], "{calls:?}");
}

// ---- the board and the branches do not disturb each other ----

#[test]
fn should_judge_the_branches_although_the_board_failed() {
    let p = Project::new();
    p.branch(ONE, 300);
    fs::write(p.files().board, "{").unwrap();
    let (code, text) = p.tick();
    assert_eq!(code, 2, "{text}");
    assert_eq!(p.stalled(), [red("PD-DEMO-01", 300)]);
    let reason = p.last_run()["reason"].clone();
    // The board is what matters more.
    p.token.set(None);
    assert_eq!(p.tick().0, 2);
    assert_eq!(p.last_run()["reason"], reason);
    assert_eq!(p.last_run()["degraded"], true);
}

/// One card to be marked Red, and a branch of another Task that stands still.
fn with_a_stale_card() -> Project {
    let p = Project::new();
    p.push_board([
        item("PD-DEMO-01", "In Progress", 300),
        item("PD-DEMO-02", "Todo", 9000),
    ]);
    p.pull_main();
    let state = json!({ "lastSuccessTickAt": ago(10) });
    fs::write(p.files().state, state.to_string()).unwrap();
    p.branch(TWO, 300);
    p
}

#[test]
fn should_mark_the_board_although_the_branches_cannot_be_saved() {
    let written = |p: &Project| {
        let files = p.files();
        [files.board, files.marks, files.state].map(|f| fs::read_to_string(f).unwrap())
    };
    let good = with_a_stale_card();
    let before = written(&good);
    let (code, text) = good.tick();
    assert_eq!(code, 0, "{text}");
    assert_eq!(good.stalled(), [red("PD-DEMO-02", 300)]);
    let expected = written(&good);
    assert!(expected[0].contains("\"Red\""), "{}", expected[0]);
    assert_ne!(expected[1], before[1]);

    let bad = with_a_stale_card();
    fs::create_dir(bad.files().branches).unwrap();
    let (code, text) = bad.tick();
    assert_eq!(code, 2, "{text}");
    assert_eq!(written(&bad), expected);
    assert_eq!(bad.last_run()["judged"], "local");
}

#[test]
fn s_alert_08_8_observing_lists_branches_and_marks_nothing() {
    let p = with_a_stale_card();
    let config = fs::read_to_string(p.files().config).unwrap();
    let observe = config.replace("\"write\"", "\"observe\"");
    fs::write(p.files().config, observe).unwrap();
    let files = [p.files().board, p.files().marks];
    let read = || files.clone().map(|f| fs::read(f).unwrap());
    let before = read();
    let (code, text) = p.tick();
    assert_eq!(code, 0, "{text}");
    assert_eq!(p.stalled(), [red("PD-DEMO-02", 300)]);
    let observed = fs::read_to_string(p.files().observed).unwrap();
    assert!(observed.contains("PD-DEMO-01"), "{observed}");
    assert_eq!(read(), before);
}

#[test]
fn should_not_lose_a_result_that_cannot_be_replaced() {
    let p = Project::new();
    p.branch(ONE, 300);
    assert_eq!(p.tick().0, 0);
    let path = p.files().branches;
    let before = fs::read(&path).unwrap();
    let writable = fs::metadata(&path).unwrap().permissions();
    let mut locked = writable.clone();
    locked.set_readonly(true);
    fs::set_permissions(&path, locked).unwrap();
    p.later(60);
    for token in [Some(TOKEN), None] {
        p.token.set(token);
        let (code, text) = p.tick();
        assert_eq!(code, 2, "{text}");
        assert!(text.contains("branches.json cannot be written"), "{text}");
        assert_eq!(fs::read(&path).unwrap(), before);
        assert_eq!(p.last_run()["branches"], Value::Null);
        let reason = p.last_run()["reason"].clone();
        assert!(reason.as_str().unwrap().contains("branches.json"));
    }
    fs::set_permissions(&path, writable).unwrap();
    // Not to be read: it may hold a result.
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    p.token.set(Some(TOKEN));
    let (code, text) = p.tick();
    assert_eq!(code, 2, "{text}");
    assert!(text.contains("branches.json cannot be read"), "{text}");
    assert_eq!(p.status(), "branches.json cannot be read");
}

#[test]
fn s_alert_08_9_not_after_the_folder_became_unfit() {
    let p = with_a_stale_card();
    p.switch_to.set(Some(TWO));
    let board = fs::read(p.files().board).unwrap();
    let (code, text) = p.tick();
    assert_eq!(code, 5, "{text}");
    assert_eq!(p.last_run()["branches"], Value::Null);
    assert!(!p.files().branches.exists());
    assert_eq!(p.gh.calls.borrow().len(), 0);
    assert_eq!(fs::read(p.files().board).unwrap(), board);
}

#[test]
fn s_alert_08_9_out_of_date_board_matters_more_than_an_unsaved_result() {
    let p = Project::new();
    p.branch(ONE, 300);
    p.push_board([item("PD-DEMO-01", "Todo", 9000)]);
    fs::create_dir(p.files().branches).unwrap();
    let (code, text) = p.tick();
    assert_eq!(code, 6, "{text}");
    assert!(text.contains("branches.json cannot be read"), "{text}");
    let run = p.last_run();
    let reason = run["reason"].as_str().unwrap();
    assert!(!reason.contains("branches.json"), "{reason}");
    assert_eq!(run["branches"], Value::Null);
}

#[test]
fn should_print_no_control_character_of_a_branch_name() {
    let p = Project::new();
    let id = git(&p.at("other"), &["rev-parse", "HEAD"]);
    let refs = format!("{id} refs/heads/a|\u{9b}31m\n");
    fs::write(p.at("origin.git/packed-refs"), refs).unwrap();
    let (code, text) = p.tick();
    assert_eq!(code, 3, "{text}");
    let line = text.lines().find(|l| l.starts_with("Stalled branches: "));
    assert!(line.unwrap().contains("a|\\u{9b}31m"), "{text:?}");
    assert!(
        !text.replace('\n', "").contains(char::is_control),
        "{text:?}"
    );
}

// ---- 08-6: what is remembered of CI ----

#[test]
fn s_alert_08_6_ci_that_ended_was_activity() {
    let p = Project::new();
    let id = p.branch(ONE, 800);
    p.pulls(&[pull(7, "open", ONE, &id, 800)]);
    p.gh.running.borrow_mut().push(7);
    assert_eq!(p.tick().0, 0);
    assert_eq!(p.stalled(), []);
    assert_eq!(p.result()["ciLastSeen"], json!({ "PD-DEMO-01": ago(0) }));
    p.gh.running.borrow_mut().clear();
    // Also over a run in which GitHub was away.
    *p.gh.fails.borrow_mut() = Some("pulls?");
    p.later(100);
    assert_eq!(p.tick().0, 3);
    *p.gh.fails.borrow_mut() = None;
    for (minutes, expected) in [(239, vec![]), (240, vec![yellow("PD-DEMO-01", 240)])] {
        p.later(minutes);
        assert_eq!(p.tick().0, 0);
        assert_eq!(p.stalled(), expected);
    }
    // Forgotten with the last branch.
    git(&p.at("work"), &["branch", "-D", ONE]);
    p.pulls(&[]);
    assert_eq!(p.tick().0, 0);
    assert_eq!(p.result()["ciLastSeen"], json!({}));
}

/// `main` comes, the branches do not: the earlier result stays, also of a branch that is
/// only on this computer, and an out-of-date board is still judged as such.
#[test]
fn s_alert_08_5_branch_fetch_that_takes_too_long() {
    let p = Project::new();
    p.branch(ONE, 300);
    assert_eq!(p.tick().0, 0);
    let good = p.result();
    // Stands in for `ssh`; from the second call on it does not answer.
    let unix = |path: &Path| path.to_str().unwrap().replace('\\', "/");
    let (script, mark) = (p.at("ssh.sh"), unix(&p.at("called")));
    let text = format!(
        "[ -e '{mark}' ] && sleep 30\ntouch '{mark}'\nfor last; do :; done\neval \"$last\"\n"
    );
    fs::write(&script, text).unwrap();
    let work = p.at("work");
    let url = format!("ssh://nowhere.invalid/{}", unix(&p.at("origin.git")));
    let ssh = format!("sh '{}'", unix(&script));
    git(&work, &["config", "core.sshCommand", &ssh]);
    git(&work, &["config", "ssh.variant", "simple"]);
    git(&work, &["config", "remote.origin.url", &url]);
    p.limit.set(Duration::from_secs(4));
    for code in [3, 6] {
        let _ = fs::remove_file(p.at("called"));
        let start = Instant::now();
        let (got, text) = p.tick();
        assert_eq!(got, code, "{text}");
        assert!(start.elapsed() < Duration::from_secs(25));
        assert!(text.contains("did not send its branches in time"), "{text}");
        let mut kept = p.result();
        assert!(kept["notRefreshed"].take().is_object());
        assert_eq!(kept, good);
        assert_eq!(p.last_run()["degraded"], true);
        if code == 3 {
            // Then the board is out of date the next time.
            p.push_board([item("PD-DEMO-01", "Todo", 9000)]);
        }
    }
}
