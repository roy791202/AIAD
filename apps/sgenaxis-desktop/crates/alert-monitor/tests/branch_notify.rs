//! T28 (PD-ALERT-BRANCH-NOTIFY-01): one Telegram message for each stall of a Task's
//! branches. Every run is the real entry function in a repository made here, with a bare
//! one on the same disk as GitHub's; what `gh` would say is a list in memory, and every
//! message goes to another one. Nothing outside this computer is asked.
#![cfg(windows)]
mod common;
use common::git;
use eluslot_alert_monitor::adapters::boardjson::BoardJsonFile;
use eluslot_alert_monitor::adapters::clock::utc_rfc3339;
use eluslot_alert_monitor::adapters::github::{GhCliGitHub, GhRunner};
use eluslot_alert_monitor::adapters::github_prs::GhPulls;
use eluslot_alert_monitor::adapters::runner::{run, telegram_secrets, Files, Outside};
use eluslot_alert_monitor::adapters::telegram::{ChannelError, TelegramChannel, TelegramNotifier};
use eluslot_alert_monitor::app::escalate::MAX_MESSAGE;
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

const GH_TOKEN: &str = "ghp_SECRETTOKEN1234567890";
const TOKEN: &str = "123456789:FAKE-token_for-tests_only";
const SECRET: &str = "FAKE-token_for-tests_only";
const CHAT: &str = "-1009876543210";
/// 2026-01-06T12:00:00Z
const NOW: i64 = 1_767_700_800;
const ONE: &str = "feature/pd-demo-01-x";
const TWO: &str = "feature/pd-demo-02-x";
const THREE: &str = "feature/pd-demo-03-x";
/// Red after 240 minutes, and that for 60.
const DUE: i64 = 300;
/// The same with an open pull request: red after 720.
const DUE_WITH_PR: i64 = 780;

fn at(minutes: i64) -> String {
    utc_rfc3339(u64::try_from(NOW + minutes * 60).unwrap())
}

// ---- GitHub and Telegram ----

type Answer = Box<dyn Fn(&World, &str) -> Result<(), ChannelError>>;

struct World {
    now: Cell<i64>,
    pulls: RefCell<Vec<Value>>,
    /// Checks of the pull requests; one that passed if there are none.
    checks: RefCell<Vec<(u64, Value)>>,
    is_github_down: Cell<bool>,
    seconds_per_call: Cell<i64>,
    /// Happens while GitHub is asked for the checks of a pull request.
    meanwhile: RefCell<Option<Box<dyn Fn()>>>,
    has_telegram: Cell<bool>,
    answer: RefCell<Answer>,
    sent: RefCell<Vec<String>>,
    tried: Cell<usize>,
}

#[derive(Clone)]
struct Runner(Rc<World>);
impl GhRunner for Runner {
    fn run(&self, _: &[&str], _: &str) -> Result<String, String> {
        panic!("a call without a limit")
    }
    fn run_within(&self, args: &[&str], _: &str, _: Duration) -> Result<String, String> {
        let world = &self.0;
        world
            .now
            .set(world.now.get() + world.seconds_per_call.get());
        if world.is_github_down.get() {
            return Err("HTTP 502".into());
        }
        if let ["pr", "view", number, ..] = args {
            if let Some(happens) = &*world.meanwhile.borrow() {
                happens();
            }
            let number: u64 = number.parse().unwrap();
            let checks = world.checks.borrow();
            let own = checks.iter().find(|(n, _)| *n == number);
            let passed = json!([{ "status": "COMPLETED", "conclusion": "SUCCESS" }]);
            let checks = own.map_or(passed, |(_, checks)| checks.clone());
            let answer = json!({ "number": number, "state": "OPEN", "statusCheckRollup": checks });
            return Ok(answer.to_string());
        }
        assert_eq!(args[..3], ["api", "--method", "GET"]);
        let head = args[3].split('&').find_map(|p| p.strip_prefix("head="));
        let head = head.map(|h| h.replace("%2F", "/").replace("owner:", ""));
        let all = world.pulls.borrow();
        let wanted = |p: &&Value| head.as_ref().map_or(true, |h| p["head"]["ref"] == **h);
        Ok(json!(all.iter().filter(wanted).collect::<Vec<_>>()).to_string())
    }
}

struct Channel(Rc<World>);
impl TelegramChannel for Channel {
    fn send_text(&mut self, text: &str) -> Result<(), ChannelError> {
        let world = &self.0;
        world.tried.set(world.tried.get() + 1);
        (world.answer.borrow())(world, text)?;
        world.sent.borrow_mut().push(text.into());
        Ok(())
    }
}

/// Last changed `minutes` after [`NOW`].
fn pull(number: u64, state: &str, branch: &str, head: &str, minutes: i64) -> Value {
    let repo = json!({ "full_name": "owner/name" });
    json!({
        "number": number, "title": "PR TITLE https://evil.example/x", "draft": false,
        "state": if state == "open" { "open" } else { "closed" },
        "merged_at": (state == "merged").then(|| at(minutes)),
        "updated_at": at(minutes),
        "head": { "ref": branch, "sha": head, "repo": repo },
        "base": { "ref": "main", "repo": repo },
    })
}

// ---- the project ----

fn item(id: &str, status: &str) -> Value {
    json!({
        "id": id, "level": "Task", "title": "CARD TITLE", "status": status, "light": "Gray",
        "createdAt": "2026-01-01T00:00:00Z", "updatedAt": at(-9000)
    })
}

/// `work` is the Owner's folder, `other` somebody else's clone, `origin.git` GitHub.
struct Project(PathBuf, Rc<World>);
impl std::ops::Deref for Project {
    type Target = World;
    fn deref(&self) -> &World {
        &self.1
    }
}
impl Project {
    /// With the Tasks PD-DEMO-01 to 04, all Todo, and Telegram on.
    fn new(mode: &str) -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::SeqCst);
        let dir = format!("alert notify 分支 {}-{n}", std::process::id());
        let dir = std::env::temp_dir().join(dir);
        fs::create_dir_all(dir.join("origin.git")).unwrap();
        git(&dir.join("origin.git"), &["init", "-q", "--bare"]);
        git(&dir, &["clone", "-q", "origin.git", "other"]);
        let world = World {
            now: Cell::new(NOW),
            pulls: RefCell::default(),
            checks: RefCell::default(),
            is_github_down: Cell::default(),
            seconds_per_call: Cell::default(),
            meanwhile: RefCell::default(),
            has_telegram: Cell::new(true),
            answer: RefCell::new(Box::new(|_, _| Ok(()))),
            sent: RefCell::default(),
            tried: Cell::default(),
        };
        let p = Self(dir, Rc::new(world));
        fs::write(p.at("other/.gitignore"), "tools/board/runtime/\n").unwrap();
        p.push_board((1..5).map(|n| item(&format!("PD-DEMO-0{n}"), "Todo")));
        git(&p.0, &["clone", "-q", "origin.git", "work"]);
        fs::create_dir_all(p.files().config.parent().unwrap()).unwrap();
        p.settings(mode, true);
        let baseline = json!({ "enabledAt": at(-5000) });
        fs::write(p.files().baseline, baseline.to_string()).unwrap();
        common::empty_marks(&p.files().marks);
        p
    }
    fn at(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
    fn files(&self) -> Files {
        Files::under(&self.at("work"))
    }
    fn settings(&self, mode: &str, telegram: bool) {
        let config = json!({
            "repo": "owner/name",
            "github_tick_budget_seconds": 120,
            "alert_monitor": {
                "enabled": true, "mode": mode,
                "telegram_escalate": { "enabled": telegram, "escalate_after_red_minutes": 60 }
            },
            "thresholds": {
                "in_progress": { "warn_minutes": 120, "severe_minutes": 240 },
                "review_qa": { "warn_minutes": 240, "severe_minutes": 720 }
            }
        });
        fs::write(self.files().config, config.to_string()).unwrap();
    }
    fn push_board(&self, items: impl IntoIterator<Item = Value>) {
        let items: Vec<Value> = items.into_iter().collect();
        let board = json!({ "version": 1, "project": "p", "updatedAt": at(0), "items": items });
        fs::create_dir_all(self.at("other/docs")).unwrap();
        let text = serde_json::to_string_pretty(&board).unwrap();
        fs::write(self.at("other/docs/board.json"), text).unwrap();
        let other = self.at("other");
        git(&other, &["add", "-A"]);
        git(&other, &["commit", "-q", "--allow-empty", "-m", "board"]);
        git(&other, &["push", "-q", "origin", "HEAD:refs/heads/main"]);
    }
    /// A commit of `minutes` after [`NOW`] on top of `parent`, as the last one of `name`.
    fn commit(&self, name: &str, parent: &str, minutes: i64) -> String {
        common::isolate();
        let done = Command::new("git")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .envs(["AUTHOR", "COMMITTER"].map(|w| (format!("GIT_{w}_NAME"), "Test")))
            .envs(["AUTHOR", "COMMITTER"].map(|w| (format!("GIT_{w}_EMAIL"), "t@example.invalid")))
            .env(
                "GIT_COMMITTER_DATE",
                format!("{} +0800", NOW + minutes * 60),
            )
            .arg("-C")
            .arg(self.at("work"))
            .args(["commit-tree", "-m", "x", "-p", parent, "HEAD^{tree}"])
            .output()
            .unwrap();
        assert!(done.status.success(), "{done:?}");
        let id: String = String::from_utf8(done.stdout).unwrap().trim().into();
        git(&self.at("work"), &["branch", "-f", name, &id]);
        id
    }
    /// A branch on this computer with one commit of its own.
    fn branch(&self, name: &str, minutes: i64) -> String {
        self.commit(name, "origin/main", minutes)
    }
    fn answering(&self, f: impl Fn(&World, &str) -> Result<(), ChannelError> + 'static) {
        *self.answer.borrow_mut() = Box::new(f);
    }
    /// One run `minutes` after [`NOW`].
    fn tick(&self, minutes: i64) -> (u8, String) {
        self.now.set(NOW + minutes * 60);
        let args: [OsString; 3] = ["tick".into(), "--root".into(), self.at("work").into()];
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run(&args, self, &mut out, &mut err);
        let text = String::from_utf8([out, err].concat()).unwrap();
        for secret in telegram_secrets(TOKEN, CHAT) {
            assert!(!text.contains(&secret), "{text}");
        }
        (code, text)
    }
    /// Exit code and how many messages were delivered by now.
    fn count(&self, minutes: i64) -> (u8, usize) {
        let (code, text) = self.tick(minutes);
        println!("{text}");
        (code, self.sent.borrow().len())
    }
    fn json(path: PathBuf) -> Value {
        serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
    }
    /// Kind and key of what was reported.
    fn events(&self) -> Vec<(String, String)> {
        let marks = Self::json(self.files().marks);
        let text = |v: &Value| v.as_str().unwrap().to_string();
        let events = marks["events"].as_array().unwrap().iter();
        events
            .map(|e| (text(&e["kind"]), text(&e["key"])))
            .collect()
    }
    fn last_run(&self) -> Value {
        Self::json(self.files().last_run)["manual"].clone()
    }
    /// The temporary file of `marks.json`: as a folder it makes saving fail.
    fn blocker(&self) -> PathBuf {
        let name = format!("marks.json.{}.tmp", std::process::id());
        self.files().marks.with_file_name(name)
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        // Git marks its object files read-only; Windows refuses to delete those.
        let _ = Command::new("cmd")
            .args(["/c", "rmdir", "/s", "/q"])
            .arg(&self.0)
            .output();
    }
}

struct Now(Rc<World>);
impl ClockPort for Now {
    fn now_rfc3339(&self) -> String {
        utc_rfc3339(u64::try_from(self.0.now.get()).unwrap())
    }
}

impl Outside for Project {
    type Board = BoardJsonFile;
    type GitHub = GhCliGitHub<Runner>;
    fn clock(&self) -> Rc<dyn ClockPort> {
        Rc::new(Now(self.1.clone()))
    }
    fn token(&self) -> Option<String> {
        Some(GH_TOKEN.into())
    }
    fn board(&self, path: &Path, clock: Rc<dyn ClockPort>) -> BoardJsonFile {
        BoardJsonFile::new(path, clock)
    }
    fn github(&self, repo: &str, token: Option<String>) -> GhCliGitHub<Runner> {
        GhCliGitHub::new(Runner(self.1.clone()), token).with_repo(repo)
    }
    fn pulls(&self, repo: &str, token: Option<String>) -> Box<dyn PullRequestPort> {
        Box::new(GhPulls::new(Runner(self.1.clone()), token, repo))
    }
    fn notifier(&self) -> Result<Box<dyn NotifierPort>, PortError> {
        if !self.has_telegram.get() {
            return Err(PortError::Rejected("SOME_VAR is not set".into()));
        }
        let secrets = telegram_secrets(TOKEN, CHAT);
        let channel = Channel(self.1.clone());
        Ok(Box::new(TelegramNotifier::new(channel, secrets)))
    }
}

fn down() -> Result<(), ChannelError> {
    Err(ChannelError::Unavailable("telegram is down".into()))
}

const MERGE: &str = "CI 綠，等你合併";
const QUIET: &str = "沒有動靜";

// ---- 08-10 ----

#[test]
fn s_alert_08_10_one_message_per_stall() {
    for mode in ["observe", "write"] {
        let p = Project::new(mode);
        p.branch(ONE, 0);
        let board = fs::read(p.files().board).unwrap();
        for minutes in [DUE, DUE, DUE + 15] {
            assert_eq!(p.count(minutes), (0, 1), "{mode} {minutes}");
        }
        let expected = "【EluSlot 監控】工單的分支停住了\n\
             工單：「PD-DEMO-01」\n\
             分支：「feature/pd-demo-01-x」\n\
             PR：沒有\n\
             沒有活動：300 分鐘\n\
             沒有動靜";
        assert_eq!(*p.sent.borrow(), [expected]);
        let key = |minutes: i64| {
            let key = format!("PD-DEMO-01@{}", NOW + minutes * 60);
            ("branch".to_string(), key)
        };
        assert_eq!(p.events(), [key(0)]);
        // Something happens, and then nothing again.
        p.branch(ONE, DUE + 20);
        for (minutes, sent) in [(DUE - 1, 1), (DUE, 2), (DUE + 15, 2)] {
            assert_eq!(p.count(DUE + 20 + minutes), (0, sent), "{mode} {minutes}");
        }
        assert_eq!(p.events(), [key(0), key(DUE + 20)]);
        assert_eq!(fs::read(p.files().board).unwrap(), board, "{mode}");
    }
}

/// PD-CARD-01 is a card that has been red for hours: only that of a board that is up to
/// date is reported, and only in write mode.
#[test]
fn s_alert_08_10_sent_while_board_out_of_date() {
    for mode in ["observe", "write"] {
        let p = Project::new(mode);
        let mut card = item("PD-CARD-01", "In Progress");
        (card["light"], card["lightReason"]) = (json!("Red"), json!("stuck"));
        card["updatedAt"] = json!(at(-4000));
        p.push_board([card, item("PD-DEMO-01", "Todo")]);
        git(&p.at("work"), &["pull", "-q", "--ff-only"]);
        let mut marks = Project::json(p.files().marks);
        marks["redStarts"] = json!([{
            "cardId": "PD-CARD-01", "progressAt": at(-4000), "status": "In Progress",
            "since": at(-3000)
        }]);
        fs::write(p.files().marks, marks.to_string()).unwrap();
        p.push_board([
            Project::json(p.at("other/docs/board.json"))["items"][0].clone(),
            item("PD-DEMO-01", "Todo"),
            item("PD-DEMO-02", "Todo"),
        ]);
        p.branch(ONE, 0);
        let board = fs::read(p.files().board).unwrap();
        for _ in 0..2 {
            assert_eq!(p.count(DUE), (6, 1), "{mode}");
        }
        assert!(p.sent.borrow()[0].contains("「PD-DEMO-01」"), "{mode}");
        assert_eq!(fs::read(p.files().board).unwrap(), board, "{mode}");
        // Failing changes nothing about the board being out of date.
        p.branch(ONE, DUE);
        p.answering(|_, _| down());
        assert_eq!(p.count(2 * DUE), (6, 1), "{mode}");
        assert_eq!(p.last_run()["degraded"], true);
        assert_eq!(p.last_run()["notDeliveredMessages"], 1);
        // Up to date again, the card is reported as well, in write mode.
        p.answering(|_, _| Ok(()));
        git(&p.at("work"), &["pull", "-q", "--ff-only"]);
        let cards = usize::from(mode == "write");
        assert_eq!(p.count(2 * DUE), (0, 2 + cards), "{mode}");
        let kinds: Vec<String> = p.events().into_iter().map(|(kind, _)| kind).collect();
        assert_eq!(kinds.iter().filter(|k| *k == "card").count(), cards);
        assert_eq!(kinds.iter().filter(|k| *k == "branch").count(), 2);
    }
}

#[test]
fn s_alert_08_10_reason_wording() {
    let done = |conclusion: &str| json!({ "status": "COMPLETED", "conclusion": conclusion });
    let (green, red) = (done("SUCCESS"), done("FAILURE"));
    // Draft and checks of each pull request.
    type Pulls = Vec<(bool, Value)>;
    let cases: Vec<(&str, Pulls, &str)> = vec![
        ("green", vec![(false, json!([green]))], MERGE),
        ("draft", vec![(true, json!([green]))], QUIET),
        ("red", vec![(false, json!([green, red]))], QUIET),
        ("no checks", vec![(false, json!([]))], QUIET),
        ("no pull request", vec![], QUIET),
        // Not all of them wait to be merged.
        (
            "two",
            vec![(false, json!([green])), (false, json!([red]))],
            QUIET,
        ),
        (
            "two green ones",
            vec![(false, json!([green])), (false, json!([green]))],
            MERGE,
        ),
    ];
    for (name, pulls, ending) in cases {
        let p = Project::new("observe");
        let branches = [ONE, "feature/pd-demo-01-y"];
        let mut numbers = Vec::new();
        p.branch(ONE, 0);
        for (n, (draft, checks)) in pulls.iter().enumerate() {
            let id = p.branch(branches[n], 0);
            let number = 7 + n as u64;
            let mut pull = pull(number, "open", branches[n], &id, 0);
            pull["draft"] = json!(draft);
            p.pulls.borrow_mut().push(pull);
            p.checks.borrow_mut().push((number, checks.clone()));
            numbers.push(number.to_string());
        }
        let due = if pulls.is_empty() { DUE } else { DUE_WITH_PR };
        assert_eq!(p.count(due - 1), (0, 0), "{name}");
        assert_eq!(p.count(due), (0, 1), "{name}");
        let text = p.sent.borrow()[0].clone();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.last(), Some(&ending), "{name}: {text}");
        let numbers = match numbers.is_empty() {
            true => "沒有".into(),
            false => numbers.join("、"),
        };
        assert!(
            lines.contains(&&*format!("PR：{numbers}")),
            "{name}: {text}"
        );
        assert!(lines.contains(&&*format!("沒有活動：{due} 分鐘")), "{text}");
        assert!(!text.contains("TITLE"), "{name}: {text}");
    }
}

/// The checks have to be those of the latest commit, wherever it is. The pull request is
/// open and green in every case, and `head` is what the list of GitHub gives as its head.
#[test]
fn should_only_call_the_latest_commit_green() {
    /// Makes the branches and returns `head`.
    type Prepare = fn(&Project) -> String;
    const OTHER: &str = "feature/pd-demo-01-y";
    fn push(p: &Project, id: &str) {
        let to = format!("+{id}:refs/heads/{ONE}");
        git(&p.at("work"), &["push", "-q", "origin", &to]);
    }
    fn delete(p: &Project, name: &str) {
        git(&p.at("work"), &["branch", "-q", "-D", name]);
    }
    let cases: [(&str, &str, Prepare); 15] = [
        ("pushed", MERGE, |p| {
            let id = p.branch(ONE, -20);
            push(p, &id);
            id
        }),
        ("only on GitHub", MERGE, |p| {
            let id = p.branch(ONE, -20);
            push(p, &id);
            delete(p, ONE);
            id
        }),
        ("one more commit that is not pushed", QUIET, |p| {
            let id = p.branch(ONE, -20);
            push(p, &id);
            p.commit(ONE, &id, -10);
            id
        }),
        ("the list is behind", QUIET, |p| {
            let id = p.branch(ONE, -20);
            push(p, &p.commit(ONE, &id, -10));
            delete(p, ONE);
            id
        }),
        ("this computer is behind", MERGE, |p| {
            let old = p.branch(ONE, -20);
            let id = p.commit(OTHER, &old, -10);
            delete(p, OTHER);
            push(p, &id);
            id
        }),
        ("the branches are behind the list", MERGE, |p| {
            let old = p.branch(ONE, -20);
            push(p, &old);
            let id = p.commit(OTHER, &old, -10);
            delete(p, OTHER);
            id
        }),
        ("diverged, the newer one is here", QUIET, |p| {
            let id = p.branch(ONE, -20);
            push(p, &id);
            p.branch(ONE, -10);
            id
        }),
        ("diverged, the older one is here", QUIET, |p| {
            let id = p.branch(ONE, -10);
            push(p, &id);
            p.branch(ONE, -20);
            id
        }),
        ("a commit that is not here", QUIET, |p| {
            p.branch(ONE, -20);
            "1".repeat(40)
        }),
        ("git cannot tell", QUIET, |p| {
            p.branch(ONE, -20);
            // It is there, but no commit.
            git(&p.at("work"), &["rev-parse", "HEAD^{tree}"])
        }),
        ("no such branch", QUIET, |p| {
            let id = p.branch(ONE, -20);
            delete(p, ONE);
            p.branch(OTHER, -30);
            id
        }),
        ("a newer branch without a pull request", QUIET, |p| {
            p.branch(OTHER, -10);
            p.branch(ONE, -20)
        }),
        ("one of the same second", QUIET, |p| {
            let id = p.branch(ONE, -20);
            p.commit(OTHER, &id, -20);
            id
        }),
        ("an older branch without a pull request", MERGE, |p| {
            p.branch(OTHER, -30);
            p.branch(ONE, -20)
        }),
        ("a copy without a pull request", MERGE, |p| {
            let id = p.branch(ONE, -20);
            git(&p.at("work"), &["branch", "-q", OTHER, &id]);
            id
        }),
    ];
    for (name, ending, prepare) in cases {
        let p = Project::new("observe");
        let head = prepare(&p);
        p.pulls.borrow_mut().push(pull(7, "open", ONE, &head, 0));
        assert_eq!(p.count(DUE_WITH_PR), (0, 1), "{name}");
        let text = p.sent.borrow()[0].clone();
        assert!(text.contains("PR：7\n"), "{name}: {text}");
        assert_eq!(text.lines().last(), Some(ending), "{name}: {text}");
    }
}

/// A newer branch with a green pull request of its own is no reason against the other.
#[test]
fn should_call_two_pull_requests_green_when_both_are() {
    let p = Project::new("observe");
    let other = "feature/pd-demo-01-y";
    let (old, new) = (p.branch(ONE, -20), p.branch(other, -10));
    let pulls = [
        pull(7, "open", ONE, &old, 0),
        pull(8, "open", other, &new, 0),
    ];
    p.pulls.borrow_mut().extend(pulls);
    assert_eq!(p.count(DUE_WITH_PR), (0, 1));
    assert_eq!(p.sent.borrow()[0].lines().last(), Some(MERGE));
}

/// Both are green, and one of the branches has a commit that was not pushed.
#[test]
fn should_not_call_two_pull_requests_green_when_one_is_behind() {
    let other = "feature/pd-demo-01-y";
    for behind in [ONE, other] {
        let p = Project::new("observe");
        for (number, name) in [(7, ONE), (8, other)] {
            let id = p.branch(name, -20);
            let to = format!("{id}:refs/heads/{name}");
            git(&p.at("work"), &["push", "-q", "origin", &to]);
            if name == behind {
                p.commit(name, &id, -10);
            }
            p.pulls
                .borrow_mut()
                .push(pull(number, "open", name, &id, 0));
        }
        assert_eq!(p.count(DUE_WITH_PR), (0, 1), "{behind}");
        let text = p.sent.borrow()[0].clone();
        assert!(text.contains("PR：7、8\n"), "{behind}: {text}");
        assert_eq!(text.lines().last(), Some(QUIET), "{behind}: {text}");
    }
}

/// The scan was fine and gave the head of the pull request, but then git cannot read the
/// branches of this computer any more. The stall itself is known and reported.
#[test]
fn should_not_call_it_green_when_the_local_branch_cannot_be_read() {
    for (is_damaged, ending) in [(false, MERGE), (true, QUIET)] {
        let p = Project::new("observe");
        let id = p.branch(ONE, 0);
        p.pulls.borrow_mut().push(pull(7, "open", ONE, &id, 0));
        let work = p.at("work");
        *p.meanwhile.borrow_mut() = Some(Box::new(move || {
            if is_damaged {
                fs::write(work.join(".git/packed-refs"), "damaged\n").unwrap();
                let (is_read, text) = common::try_git(&work, &["for-each-ref", "refs/heads"]);
                assert!(!is_read, "{text}");
            }
        }));
        assert_eq!(p.count(DUE_WITH_PR), (0, 1), "{is_damaged}");
        let text = p.sent.borrow()[0].clone();
        assert!(text.contains("PR：7\n"), "{is_damaged}: {text}");
        assert_eq!(text.lines().last(), Some(ending), "{is_damaged}: {text}");
        assert_eq!(p.events().len(), 1, "{is_damaged}");
    }
}

/// Git is only asked while there is time left, and the stall is reported without it.
#[test]
fn should_not_call_it_green_without_time_to_check() {
    for (seconds, ending) in [(59, MERGE), (60, QUIET)] {
        let p = Project::new("observe");
        let id = p.branch(ONE, 0);
        p.pulls.borrow_mut().push(pull(7, "open", ONE, &id, 0));
        // The list and the checks: 120 seconds are all there is.
        p.seconds_per_call.set(seconds);
        assert_eq!(p.count(DUE_WITH_PR), (0, 1));
        let text = p.sent.borrow()[0].clone();
        assert_eq!(text.lines().last(), Some(ending), "{seconds}: {text}");
    }
}

/// Opening a pull request is activity; the longer limit counts from there.
#[test]
fn s_alert_08_10_pr_opened_later() {
    let p = Project::new("observe");
    let id = p.branch(ONE, 0);
    assert_eq!(p.count(DUE), (0, 1));
    p.pulls.borrow_mut().push(pull(7, "open", ONE, &id, 310));
    assert_eq!(p.count(310 + DUE_WITH_PR - 1), (0, 1));
    assert_eq!(p.count(310 + DUE_WITH_PR), (0, 2));
    assert_eq!(p.count(310 + DUE_WITH_PR + 15), (0, 2));
    assert!(p.sent.borrow()[1].contains("PR：7\n"));
}

/// 03 §3.5: a finished one is not judged. Neither that nor a branch that is gone or comes
/// back is activity; a new commit is.
#[test]
fn should_not_report_a_stall_again_when_something_goes_away() {
    let p = Project::new("observe");
    let other = "feature/pd-demo-01-y";
    p.branch(ONE, 0);
    let last = p.branch(other, 5);
    assert_eq!(p.count(5 + DUE), (0, 1));
    // The one that was active last: what is left stands still for even longer.
    git(&p.at("work"), &["branch", "-q", "-D", other]);
    assert_eq!(p.count(20 + DUE), (0, 1), "a branch is gone");
    git(&p.at("work"), &["branch", "-q", "-D", ONE]);
    assert_eq!(p.count(25 + DUE), (0, 1), "all are gone");
    git(&p.at("work"), &["branch", "-q", other, &last]);
    assert_eq!(p.count(30 + DUE), (0, 1), "it is back");
    for state in ["merged", "closed"] {
        *p.pulls.borrow_mut() = vec![pull(7, state, other, &last, 31 + DUE)];
        assert_eq!(p.count(31 + 3 * DUE), (0, 1), "{state}");
    }
    assert_eq!(p.events().len(), 1);
    // Work goes on after it was closed.
    p.commit(other, &last, 31 + 3 * DUE);
    assert_eq!(p.count(31 + 4 * DUE - 1), (0, 1));
    assert_eq!(p.count(31 + 4 * DUE), (0, 2));
    assert_eq!(p.count(31 + 5 * DUE), (0, 2));
    assert_eq!(p.events().len(), 2);
}

/// One stall of each Task: that of another one is not hidden by it.
#[test]
fn should_report_each_task_on_its_own() {
    let p = Project::new("observe");
    p.branch(TWO, 10);
    assert_eq!(p.count(10 + DUE), (0, 1));
    p.branch(ONE, 0);
    assert_eq!(p.count(10 + DUE), (0, 2));
    assert!(p.sent.borrow()[1].contains("「PD-DEMO-01」"));
}

// ---- 08-11 ----

#[test]
fn s_alert_08_11_not_due() {
    type Prepare = fn(&Project);
    let cases: [(&str, i64, u8, Prepare); 8] = [
        ("yellow", 239, 0, |_| {}),
        ("red for 59 minutes", DUE - 1, 0, |_| {}),
        ("Telegram off", DUE, 0, |p| p.settings("write", false)),
        ("the monitor off", DUE, 0, |p| {
            let mut config = Project::json(p.files().config);
            config["alert_monitor"]["enabled"] = json!(false);
            fs::write(p.files().config, config.to_string()).unwrap();
        }),
        ("GitHub unreadable", DUE, 3, |p| p.is_github_down.set(true)),
        ("no time left for GitHub", DUE, 3, |p| {
            p.seconds_per_call.set(121);
            let id = git(&p.at("work"), &["rev-parse", ONE]);
            p.pulls.borrow_mut().push(pull(7, "open", ONE, &id, -4000));
        }),
        ("CI runs", DUE_WITH_PR, 0, |p| {
            let id = git(&p.at("work"), &["rev-parse", ONE]);
            p.pulls.borrow_mut().push(pull(7, "open", ONE, &id, 0));
            let runs = json!([{ "status": "IN_PROGRESS", "conclusion": "" }]);
            p.checks.borrow_mut().push((7, runs));
        }),
        ("the folder is not fit", DUE, 5, |p| {
            git(&p.at("work"), &["switch", "-q", "-c", "elsewhere"]);
        }),
    ];
    for (name, minutes, code, prepare) in cases {
        for mode in ["observe", "write"] {
            let p = Project::new(mode);
            p.branch(ONE, 0);
            // An earlier result in which it is red already.
            p.settings(mode, false);
            assert_eq!(p.count(DUE - 1), (0, 0));
            assert_eq!(
                Project::json(p.files().branches)["stalled"][0]["light"],
                "Red"
            );
            p.settings(mode, true);
            prepare(&p);
            let marks = fs::read(p.files().marks).unwrap();
            assert_eq!(p.count(minutes), (code, 0), "{mode}: {name}");
            assert_eq!(p.tried.get(), 0, "{mode}: {name}");
            assert_eq!(fs::read(p.files().marks).unwrap(), marks, "{mode}: {name}");
        }
    }
}

// ---- 08-12 ----

#[test]
fn s_alert_08_12_failure_is_retried() {
    for mode in ["observe", "write"] {
        let p = Project::new(mode);
        p.branch(ONE, 0);
        p.branch(TWO, 0);
        p.answering(|_, _| down());
        let (code, text) = p.tick(DUE);
        assert_eq!(code, 3, "{text}");
        assert!(text.contains("not sent PD-DEMO-01: "), "{text}");
        assert!(text.contains("telegram is down"), "{text}");
        // The next one would fail as well.
        assert_eq!((p.tried.get(), p.events()), (1, vec![]));
        let run = p.last_run();
        assert_eq!(run["reason"], "a Telegram message could not be delivered");
        assert_eq!(
            (&run["degraded"], &run["notDeliveredMessages"]),
            (&json!(true), &json!(1))
        );
        p.answering(|_, _| Ok(()));
        assert_eq!(p.count(DUE + 15), (0, 2), "{mode}");
        assert_eq!(p.count(DUE + 30), (0, 2), "{mode}");

        // Delivered, but not remembered: no further one, and this one comes again.
        let p = Project::new(mode);
        p.branch(ONE, 0);
        p.branch(TWO, 0);
        let (blocker, made) = (p.blocker(), p.blocker());
        p.answering(move |_, _| {
            fs::create_dir(&made).unwrap();
            Ok(())
        });
        assert_eq!(p.count(DUE), (2, 1), "{mode}");
        assert_eq!(p.last_run()["reason"], "marks.json could not be written");
        assert_eq!(p.events(), []);
        // As long as it cannot be saved, nothing is sent.
        p.answering(|_, _| Ok(()));
        assert_eq!(p.count(DUE), (2, 1), "{mode}");
        assert_eq!(p.tried.get(), 1);
        fs::remove_dir(blocker).unwrap();
        assert_eq!(p.count(DUE + 15), (0, 3), "{mode}");
        assert_eq!(p.count(DUE + 30), (0, 3), "{mode}");
    }
}

/// Exit code 2 also while the board is out of date: the message will come again.
#[test]
fn should_fail_when_a_delivery_is_not_saved_while_the_board_is_out_of_date() {
    let p = Project::new("observe");
    p.push_board([item("PD-DEMO-01", "Todo"), item("PD-DEMO-09", "Todo")]);
    p.branch(ONE, 0);
    let made = p.blocker();
    p.answering(move |_, _| {
        fs::create_dir(&made).unwrap();
        Ok(())
    });
    assert_eq!(p.count(DUE), (2, 1));
}

#[test]
fn should_go_on_after_a_message_that_is_refused() {
    let p = Project::new("observe");
    for name in [ONE, TWO, THREE] {
        p.branch(name, 0);
    }
    p.answering(|_, text| match text.contains("PD-DEMO-02") {
        true => Err(ChannelError::Rejected("refused".into())),
        false => Ok(()),
    });
    assert_eq!(p.count(DUE), (3, 2));
    p.answering(|_, _| Ok(()));
    assert_eq!(p.count(DUE), (0, 3));
    assert!(p.sent.borrow()[2].contains("「PD-DEMO-02」"));
}

/// One minute for all messages of a run, those about cards included.
#[test]
fn should_limit_the_time_for_messages() {
    let p = Project::new("observe");
    for name in [ONE, TWO, THREE] {
        p.branch(name, 0);
    }
    p.answering(|world, _| {
        world.now.set(world.now.get() + 30);
        Ok(())
    });
    assert_eq!(p.count(DUE), (3, 2));
    assert_eq!(p.last_run()["notDeliveredMessages"], 1);
    assert_eq!(p.count(DUE + 15), (0, 3));

    let p = Project::new("write");
    let mut card = item("PD-CARD-01", "In Progress");
    (card["light"], card["lightReason"]) = (json!("Red"), json!("stuck"));
    card["updatedAt"] = json!(at(-4000));
    p.push_board([card, item("PD-DEMO-01", "Todo")]);
    git(&p.at("work"), &["pull", "-q", "--ff-only"]);
    p.branch(ONE, 0);
    assert_eq!(p.count(DUE - 60), (0, 0), "red from now on");
    p.answering(|world, _| {
        world.now.set(world.now.get() + 60);
        Ok(())
    });
    assert_eq!(p.count(DUE), (3, 1));
    assert!(p.sent.borrow()[0].contains("PD-CARD-01"));
}

#[test]
fn should_say_that_telegram_is_not_set_up() {
    let p = Project::new("observe");
    p.has_telegram.set(false);
    p.branch(ONE, 0);
    // Without anything to report it is no problem.
    assert_eq!(p.count(DUE - 1), (0, 0));
    let (code, text) = p.tick(DUE);
    assert_eq!(code, 3, "{text}");
    assert!(text.contains("SOME_VAR is not set"), "{text}");
    // Whether the id holds a secret is not known then.
    assert!(!text.contains("PD-DEMO-01"), "{text}");
}

// ---- text of others ----

#[test]
fn should_leave_nothing_to_tap_on_in_names_of_branches() {
    let p = Project::new("observe");
    let name = "feature/pd-demo-01-evil.com/@bot/#tag/$TSLA/」！；是/start";
    let id = p.branch(name, 0);
    let mut pull = pull(7, "open", name, &id, 0);
    pull["title"] = json!("PR TITLE http://evil.example @bot");
    p.pulls.borrow_mut().push(pull);
    assert_eq!(p.count(DUE_WITH_PR), (0, 1));
    let text = p.sent.borrow()[0].clone();
    let line = text.lines().nth(2).unwrap();
    assert_eq!(
        line,
        "分支：「feature/pd-demo-01-evil[.]com/[@]bot/[#]tag/[$]TSLA/』！；是[/]start」"
    );
    assert_eq!(text.lines().count(), 6, "{text}");
    assert!(!text.contains("TITLE"), "{text}");
}

/// However many branches there are, the ending stays.
#[test]
fn should_keep_a_long_message_within_the_limit() {
    let p = Project::new("observe");
    for n in 0..40 {
        p.branch(&format!("x{n:02}/pd-demo-01-{}", "a.".repeat(60) + "b"), 0);
    }
    assert_eq!(p.count(DUE), (0, 1));
    let text = p.sent.borrow()[0].clone();
    assert!(text.encode_utf16().count() <= MAX_MESSAGE);
    assert!(text.contains("x00/pd-demo-01-a[.]a"), "{text}");
    assert!(text.contains('…'), "{text}");
    assert!(
        text.ends_with(&format!("沒有活動：300 分鐘\n{QUIET}")),
        "{text}"
    );
}

#[test]
fn should_neither_send_nor_print_a_secret() {
    // In a branch.
    let p = Project::new("observe");
    p.branch(&format!("feature/pd-demo-01-{SECRET}"), 0);
    p.branch(TWO, 0);
    let (code, text) = p.tick(DUE);
    assert_eq!(code, 3, "{text}");
    assert_eq!(p.sent.borrow().len(), 1);
    assert!(p.sent.borrow()[0].contains("「PD-DEMO-02」"));
    // In the id of a card; `tick` looks at what is printed.
    let id = format!("PD-{SECRET}");
    p.push_board([item(&id, "Todo")]);
    p.branch(&format!("feature/{id}"), 0);
    let (code, text) = p.tick(DUE);
    assert_eq!(code, 6, "{text}");
    assert!(text.contains("not sent PD-[redacted]: "), "{text}");
    assert_eq!(p.sent.borrow().len(), 1);
}

// ---- marks.json ----

/// A file of an earlier version, and everything else in it.
#[test]
fn should_keep_everything_else_in_marks_json() {
    let mark = json!({
        "cardId": "T-9", "progressAt": at(-4000), "status": "In Progress", "from": "Green",
        "light": "Red", "reason": "stuck", "notes": ["a"], "history": ["b"], "at": at(-3000)
    });
    let old = json!({
        "version": 1, "pending": [mark], "written": [mark],
        "redStarts": [{
            "cardId": "T-9", "progressAt": at(-4000), "status": "In Progress",
            "since": at(-3000)
        }],
        "events": [
            { "kind": "card", "key": format!("PD-DEMO-01@{NOW}"), "at": at(-1) },
            { "key": "T-1|1" }
        ],
        "fixCards": [{ "key": "x" }]
    });
    let mut newer = old.clone();
    newer["shown"] = json!([null, { "state": "ok" }]);
    for before in [old, newer] {
        let p = Project::new("observe");
        fs::write(p.files().marks, before.to_string()).unwrap();
        p.branch(ONE, 0);
        assert_eq!(p.count(DUE), (0, 1));
        assert_eq!(p.count(DUE), (0, 1));
        let mut expected = before.clone();
        let event = json!({ "kind": "branch", "key": format!("PD-DEMO-01@{NOW}"), "at": at(DUE) });
        expected["events"].as_array_mut().unwrap().push(event);
        assert_eq!(Project::json(p.files().marks), expected);
    }
}

/// An entry the monitor could not have written might hide that a stall was reported.
#[test]
fn should_refuse_a_damaged_branch_event() {
    for event in [
        json!({ "kind": "branch", "key": format!("PD-DEMO-01@{NOW}") }),
        json!({ "kind": "branch", "key": "PD-DEMO-01", "at": at(0) }),
        json!({ "kind": "branch", "key": "PD-DEMO-01@soon", "at": at(0) }),
        json!({ "kind": "branch", "key": format!("PD-DEMO-01@{NOW}"), "at": "soon" }),
        json!({ "kind": "branch", "key": format!("PD-DEMO-01@{NOW}"), "at": at(0), "x": 1 }),
    ] {
        let p = Project::new("observe");
        p.branch(ONE, 0);
        let mut marks = Project::json(p.files().marks);
        marks["events"] = json!([event]);
        fs::write(p.files().marks, marks.to_string()).unwrap();
        assert_eq!(p.count(DUE), (1, 0), "{event}");
    }
}

/// With a clock that was ahead for a while, a time in the future says nothing about now.
#[test]
fn should_not_be_silenced_by_a_time_in_the_future() {
    let p = Project::new("observe");
    let mut marks = Project::json(p.files().marks);
    let key = format!("PD-DEMO-01@{}", NOW + 9000 * 60);
    marks["events"] = json!([{ "kind": "branch", "key": key, "at": at(9500) }]);
    fs::write(p.files().marks, marks.to_string()).unwrap();
    p.branch(ONE, 0);
    assert_eq!(p.count(DUE), (0, 1));
    assert_eq!(p.count(DUE), (0, 1));
}

#[test]
fn should_explain_the_messages_about_branches() {
    let p = Project::new("observe");
    let (mut out, mut err) = (Vec::new(), Vec::new());
    assert_eq!(run(&["--help".into()], &p, &mut out, &mut err), 0);
    let help = String::from_utf8(out).unwrap();
    let help = help.split_whitespace().collect::<Vec<_>>().join(" ");
    for part in [
        "In both modes it sends one for each Task whose branches have stood still",
        "If many stand still at once, several messages come in a row",
        "If the clock of this computer was ahead for a while, one message may be left out",
    ] {
        assert!(help.contains(part), "{help}");
    }
}
