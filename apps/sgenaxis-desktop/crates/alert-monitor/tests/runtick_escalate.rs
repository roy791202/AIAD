//! T13 (PD-ALERT-ESCALATE-RUNTICK-01): one Telegram message for each Red card that needs
//! a person. Only temporary project folders are used, GitHub is never asked, and every
//! message goes to a list.
#![cfg(windows)]
mod common;
use eluslot_alert_monitor::adapters::boardjson::BoardJsonFile;
use eluslot_alert_monitor::adapters::github::{FakeGitHub, FakeScenario};
use eluslot_alert_monitor::adapters::runner::{run, telegram_secrets, Files, Outside, TOKEN_VAR};
use eluslot_alert_monitor::adapters::telegram::{ChannelError, TelegramChannel, TelegramNotifier};
use eluslot_alert_monitor::adapters::telegram_send;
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

const BASELINE: &str = "2026-01-05T09:00:00Z";
/// The last real progress of the cards: Red is right from 00:00 on.
const STALE: &str = "2026-01-05T20:00:00Z";
const AT_3: &str = "2026-01-06T03:00:00Z";
const AT_3_59: &str = "2026-01-06T03:59:59Z";
const AT_4: &str = "2026-01-06T04:00:00Z";
const AT_5: &str = "2026-01-06T05:00:00Z";
const AT_6: &str = "2026-01-06T06:00:00Z";
const TOKEN: &str = "123456789:FAKE-token_for-tests_only";
const SECRET: &str = "FAKE-token_for-tests_only";
const CHAT: &str = "-1009876543210";

struct Project(PathBuf);
impl Project {
    /// On, in write mode, with notifications on.
    fn new(items: Vec<Value>) -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("alert-esc-{}-{n}", std::process::id()));
        fs::create_dir_all(dir.join("docs")).unwrap();
        fs::create_dir_all(dir.join("tools/board/runtime/alert-monitor")).unwrap();
        common::plain_main(&dir);
        let p = Self(dir);
        p.set(
            json!({ "enabled": true, "mode": "write", "telegram_escalate": { "enabled": true } }),
        );
        let baseline = json!({ "enabledAt": BASELINE }).to_string();
        fs::write(p.files().baseline, baseline).unwrap();
        common::empty_marks(&p.files().marks);
        p.write_board(items);
        p
    }
    /// The same, and the cards were seen as Red at 03:00.
    fn red_at_3(items: Vec<Value>) -> Self {
        let p = Self::new(items);
        let fake = Fake::at(AT_3);
        p.tick_ok(&fake);
        assert!(fake.sent().is_empty(), "too early");
        p
    }
    fn files(&self) -> Files {
        Files::under(&self.0)
    }
    fn set(&self, monitor: Value) {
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
    fn write_board(&self, items: Vec<Value>) {
        let board = json!({ "version": 1, "project": "p", "updatedAt": STALE, "items": items });
        let text = serde_json::to_string_pretty(&board).unwrap();
        fs::write(self.files().board, text).unwrap();
    }
    fn json(path: PathBuf) -> Value {
        serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
    }
    fn card(&self, index: usize) -> Value {
        Self::json(self.files().board)["items"][index].clone()
    }
    fn events(&self) -> Vec<String> {
        let marks = Self::json(self.files().marks);
        let key = |e: &Value| e["key"].as_str().unwrap().to_string();
        marks["events"]
            .as_array()
            .unwrap()
            .iter()
            .map(key)
            .collect()
    }
    fn last_success(&self) -> Value {
        Self::json(self.files().state)["lastSuccessTick"].clone()
    }
    fn last_run(&self) -> Value {
        Self::json(self.files().last_run)["manual"].clone()
    }
    /// Texts of the notes about a notification.
    fn told(&self, index: usize) -> Vec<String> {
        let card = self.card(index);
        let notes = card["notes"].as_array().cloned().unwrap_or_default();
        let texts = notes.iter().map(|n| {
            assert_eq!(n["by"], "monitor");
            n["text"].as_str().unwrap().to_string()
        });
        texts.filter(|t| t.contains("escalate")).collect()
    }
    fn tick(&self, fake: &Fake) -> (u8, String) {
        common::isolate();
        let args: [OsString; 3] = ["tick".into(), "--root".into(), self.0.clone().into()];
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run(&args, fake, &mut out, &mut err);
        (code, String::from_utf8([out, err].concat()).unwrap())
    }
    fn tick_ok(&self, fake: &Fake) {
        let (code, text) = self.tick(fake);
        assert_eq!(code, 0, "{text}");
    }
    /// The temporary file of `marks.json`: as a folder it makes saving fail.
    fn blocker(&self) -> PathBuf {
        let name = format!("marks.json.{}.tmp", std::process::id());
        self.files().marks.with_file_name(name)
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Red and without progress since [`STALE`]; it needs a person because nobody works on it.
fn red(id: &str) -> Value {
    json!({
        "id": id, "level": "Task", "title": "Title of it", "status": "In Progress",
        "light": "Red", "lightReason": "stuck for long", "owner": "Somebody",
        "createdAt": "2026-01-01T00:00:00Z", "updatedAt": STALE
    })
}
fn with(mut card: Value, changes: Value) -> Value {
    for (key, value) in changes.as_object().unwrap() {
        card[key] = value.clone();
    }
    card
}
fn moved(from: &str, to: &str) -> Value {
    json!({ "at": "2026-01-05T10:00:00Z", "from": from, "to": to, "by": "dev", "note": "n" })
}
fn pull(n: u64) -> Value {
    json!({ "prUrl": format!("https://github.com/owner/name/pull/{n}") })
}

type Answer = Rc<dyn Fn(&str) -> Result<(), ChannelError>>;

/// Keeps what is delivered.
struct Channel(Rc<RefCell<Vec<String>>>, Rc<Cell<usize>>, Answer);
impl TelegramChannel for Channel {
    fn send_text(&mut self, text: &str) -> Result<(), ChannelError> {
        self.1.set(self.1.get() + 1);
        (self.2)(text).map(|()| self.0.borrow_mut().push(text.into()))
    }
}

struct Clock(Rc<RefCell<String>>);
impl ClockPort for Clock {
    fn now_rfc3339(&self) -> String {
        self.0.borrow().clone()
    }
}

struct Fake {
    now: Rc<RefCell<String>>,
    sent: Rc<RefCell<Vec<String>>>,
    tried: Rc<Cell<usize>>,
    answer: Answer,
    github: Vec<(u64, FakeScenario)>,
    asked: Rc<RefCell<Vec<u64>>>,
    /// Seconds each question about the branches may take.
    limits: Rc<RefCell<Vec<u64>>>,
    has_telegram: bool,
}
impl Fake {
    fn at(now: &str) -> Self {
        Self {
            now: Rc::new(RefCell::new(now.into())),
            sent: Rc::default(),
            tried: Rc::default(),
            answer: Rc::new(|_| Ok(())),
            github: Vec::new(),
            asked: Rc::default(),
            limits: Rc::default(),
            has_telegram: true,
        }
    }
    fn answering(mut self, f: impl Fn(&str) -> Result<(), ChannelError> + 'static) -> Self {
        self.answer = Rc::new(f);
        self
    }
    fn github(mut self, answers: &[(u64, FakeScenario)]) -> Self {
        self.github = answers.to_vec();
        self
    }
    fn sent(&self) -> Vec<String> {
        self.sent.borrow().clone()
    }
    /// Which cards somebody was told about.
    fn told(&self) -> Vec<String> {
        let id = |text: &String| {
            let line = text.lines().find_map(|l| l.strip_prefix("卡片：「"));
            line.unwrap().trim_end_matches('」').to_string()
        };
        self.sent().iter().map(id).collect()
    }
}
/// Notes which pull requests are asked for.
struct GitHub(FakeGitHub, Rc<RefCell<Vec<u64>>>);
impl GitHubStatusPort for GitHub {
    fn ci_status(&self, branch: &str) -> Result<GitHubStatus, PortError> {
        self.0.ci_status(branch)
    }
    fn repo(&self) -> &str {
        self.0.repo()
    }
    fn pr_status(&self, number: u64) -> Result<GitHubStatus, PortError> {
        self.1.borrow_mut().push(number);
        self.0.pr_status(number)
    }
}
/// Notes how long a question may take; there are no pull requests.
struct Pulls(Rc<RefCell<Vec<u64>>>);
impl PullRequestPort for Pulls {
    fn pulls(&self, _: Option<&str>, _: u32, limit: Duration) -> Result<PullPage, PortError> {
        self.0.borrow_mut().push(limit.as_secs());
        Ok(PullPage {
            pulls: Vec::new(),
            is_last: true,
        })
    }
}
impl Outside for Fake {
    type Board = BoardJsonFile;
    type GitHub = GitHub;
    fn clock(&self) -> Rc<dyn ClockPort> {
        Rc::new(Clock(self.now.clone()))
    }
    fn token(&self) -> Option<String> {
        None
    }
    fn board(&self, path: &Path, clock: Rc<dyn ClockPort>) -> BoardJsonFile {
        BoardJsonFile::new(path, clock)
    }
    fn github(&self, repo: &str, _token: Option<String>) -> GitHub {
        let mut github = FakeGitHub::new().with_repo(repo);
        for (number, answer) in &self.github {
            github.set_pr(*number, *answer);
        }
        GitHub(github, self.asked.clone())
    }
    fn pulls(&self, _repo: &str, _token: Option<String>) -> Box<dyn PullRequestPort> {
        Box::new(Pulls(self.limits.clone()))
    }
    fn notifier(&self) -> Result<Box<dyn NotifierPort>, PortError> {
        if !self.has_telegram {
            return Err(PortError::Rejected("SOME_VAR is not set".into()));
        }
        let channel = Channel(self.sent.clone(), self.tried.clone(), self.answer.clone());
        let secrets = telegram_secrets(TOKEN, CHAT);
        Ok(Box::new(TelegramNotifier::new(channel, secrets)))
    }
}
fn down() -> Result<(), ChannelError> {
    Err(ChannelError::Unavailable("telegram is down".into()))
}

// ---- 04-1, 04-2: once per event ----

#[test]
fn s_alert_04_1_no_retry_red_pushes_once() {
    let p = Project::red_at_3(vec![red("T-1")]);
    // An hour, not less.
    let early = Fake::at(AT_3_59);
    p.tick_ok(&early);
    assert_eq!((early.sent(), p.told(0)), (vec![], vec![]));
    let fake = Fake::at(AT_4);
    p.tick_ok(&fake);
    assert_eq!(fake.sent().len(), 1);
    assert_eq!(p.told(0), [format!("已 escalate 到 Telegram，時間 {AT_4}")]);
    // 2026-01-06T03:00:00Z, since when it is Red.
    assert_eq!(p.events(), ["T-1@1767668400"]);
    assert_eq!(p.last_success(), AT_4);
    let card = p.card(0);
    assert_eq!(
        (&card["light"], &card["updatedAt"]),
        (&json!("Red"), &json!(STALE))
    );
}

/// The monitor sets the light itself; the hour counts from then.
#[test]
fn s_alert_04_1_counts_from_the_monitors_own_red() {
    let p = Project::new(vec![with(red("T-1"), json!({ "light": "Green" }))]);
    for (now, sent) in [(AT_3, 0), (AT_3_59, 0), (AT_4, 1), (AT_5, 0)] {
        let fake = Fake::at(now);
        p.tick_ok(&fake);
        assert_eq!(fake.sent().len(), sent, "{now}");
    }
}

#[test]
fn s_alert_04_2_already_escalated_not_pushed_again() {
    let p = Project::red_at_3(vec![red("T-1")]);
    let main = fs::read(p.files().board).unwrap();
    p.tick_ok(&Fake::at(AT_4));
    // Again; with the board put back, so that the note is gone; and with another cause.
    for step in 0..3 {
        match step {
            1 => fs::write(p.files().board, &main).unwrap(),
            2 => {
                let reason = json!({ "lightReason": "RESLICE_REQUIRED" });
                p.write_board(vec![with(red("T-1"), reason)]);
            }
            _ => {}
        }
        let fake = Fake::at(AT_5);
        p.tick_ok(&fake);
        assert_eq!(fake.tried.get(), 0, "{step}");
    }
    assert_eq!(p.events().len(), 1);
}

#[test]
fn s_alert_04_6_cleared_then_reentered_may_reescalate() {
    let p = Project::red_at_3(vec![red("T-1")]);
    p.tick_ok(&Fake::at(AT_4));
    p.write_board(vec![with(
        red("T-1"),
        json!({ "light": "Green", "updatedAt": AT_4 }),
    )]);
    p.tick_ok(&Fake::at(AT_4));
    p.write_board(vec![with(
        red("T-1"),
        json!({ "status": "Backlog",
        "lightReason": "RESLICE_REQUIRED", "updatedAt": AT_4 }),
    )]);
    let fake = Fake::at(AT_5);
    p.tick_ok(&fake);
    assert_eq!(fake.sent().len(), 0, "Red again only now");
    let fake = Fake::at(AT_6);
    p.tick_ok(&fake);
    assert_eq!(fake.sent().len(), 1);
    assert_eq!(p.events().len(), 2);
}

// ---- 04-3: which cards ----

#[test]
fn s_alert_04_3_only_what_needs_a_person() {
    let review = json!({ "status": "In Review" });
    let returned = |n: usize| {
        let mut h = vec![moved("In Review", "In Progress"); n];
        h.push(moved("In Progress", "In Review"));
        json!({ "history": h })
    };
    let note = |at: &str, text: &str| json!([{ "at": at, "by": "dev", "text": text }]);
    let backlog = |extra: Value| with(with(red("T-1"), json!({ "status": "Backlog" })), extra);
    use FakeScenario::{MainRedAfterMerge as Merged, None as Open, Running, Unavailable};
    let cases: Vec<(&str, Value, Option<FakeScenario>, bool)> = vec![
        ("no PR, no progress", red("T-1"), None, true),
        ("PR merged", with(red("T-1"), pull(1)), Some(Merged), true),
        (
            "PR can be rebased",
            with(red("T-1"), pull(1)),
            Some(Open),
            false,
        ),
        (
            "CI running",
            with(red("T-1"), pull(1)),
            Some(Running),
            false,
        ),
        // 7 hours are fine in review.
        ("not stalled", with(red("T-1"), review.clone()), None, false),
        (
            "returned once",
            with(with(red("T-1"), review.clone()), returned(1)),
            None,
            false,
        ),
        (
            "returned twice",
            with(with(red("T-1"), review.clone()), returned(2)),
            None,
            true,
        ),
        (
            "returned twice, PR open",
            with(with(red("T-1"), pull(1)), returned(2)),
            Some(Open),
            true,
        ),
        (
            "returned twice, CI running",
            with(with(red("T-1"), pull(1)), returned(2)),
            Some(Running),
            false,
        ),
        (
            "moves that are no returns",
            backlog(json!({ "history": [
            moved("Backlog", "In Progress"), moved("In Progress", "In Review"),
            moved("In Progress", "Backlog"), moved("In Review", "In Review"),
            moved("In Review", "Done")] })),
            None,
            false,
        ),
        (
            "from QA",
            backlog(json!({ "history": [
            moved("In QA", "In Progress"), moved("In QA", "Todo")] })),
            None,
            true,
        ),
        ("only Red in the backlog", backlog(json!({})), None, false),
        (
            "to be cut again",
            backlog(json!({ "lightReason": "RESLICE_REQUIRED 待處理" })),
            None,
            true,
        ),
        (
            "reported in a note",
            backlog(json!({
            "history": [moved("In Progress", "Backlog")],
            "notes": note("2026-01-05T10:00:00Z", "RESLICE_REQUIRED：做不完") })),
            None,
            true,
        ),
        (
            "reported before the last move",
            backlog(json!({
            "history": [moved("In Progress", "Backlog")],
            "notes": note("2026-01-05T09:59:59Z", "RESLICE_REQUIRED：做不完") })),
            None,
            false,
        ),
        (
            "only mentioned",
            backlog(json!({
            "notes": note("2026-01-05T10:00:00Z", "推送條件：RESLICE_REQUIRED") })),
            None,
            false,
        ),
        (
            "done",
            with(
                red("T-1"),
                json!({ "status": "Done",
            "lightReason": "RESLICE_REQUIRED" }),
            ),
            None,
            false,
        ),
        (
            "yellow",
            backlog(json!({ "light": "Yellow",
            "lightReason": "RESLICE_REQUIRED" })),
            None,
            false,
        ),
        (
            "returned twice, no answer",
            with(with(red("T-1"), pull(1)), returned(2)),
            Some(Unavailable),
            true,
        ),
    ];
    // All at once: the cards do not concern each other.
    let (mut cards, mut answers, mut expected) = (Vec::new(), Vec::new(), Vec::new());
    for (n, (name, mut card, github, pushed)) in (1..).zip(cases) {
        card["id"] = json!(name);
        if let Some(github) = github {
            card["prUrl"] = pull(n)["prUrl"].clone();
            answers.push((n, github));
        }
        cards.push(card);
        if pushed {
            expected.push(name);
        }
    }
    // An outage ends all questions, so that one comes last.
    let p = Project::red_at_3(cards);
    let fake = Fake::at(AT_4).github(&answers);
    let (code, text) = p.tick(&fake);
    assert_eq!(code, 3, "{text}");
    assert_eq!(fake.told(), expected, "{text}");
}

/// What cannot be told is said and not guessed.
#[test]
fn s_alert_04_3_unknown_pull_request_is_not_pushed() {
    let p = Project::red_at_3(vec![with(red("T-1"), pull(1))]);
    let fake = Fake::at(AT_4).github(&[(1, FakeScenario::Unavailable)]);
    let (code, text) = p.tick(&fake);
    assert_eq!((code, fake.tried.get()), (3, 0), "{text}");
    assert!(text.contains("not decided T-1"), "{text}");
    assert_eq!(p.last_run()["degraded"], true);
    assert_eq!(p.last_success(), AT_4);

    let p = Project::red_at_3(vec![with(
        red("T-1"),
        json!({ "prUrl": "https://github.com/other/name/pull/1" }),
    )]);
    let fake = Fake::at(AT_4);
    let (code, text) = p.tick(&fake);
    assert_eq!((code, fake.tried.get()), (0, 0), "{text}");
    assert!(text.contains("not decided T-1"), "{text}");
}

/// The check could not read GitHub: it is not asked again for the messages. What needs a
/// person in any case is still sent.
#[test]
fn should_not_ask_github_again_after_an_outage() {
    let p = Project::red_at_3(vec![red("T-1")]);
    let green = with(with(red("T-2"), pull(2)), json!({ "light": "Green" }));
    let twice = json!({ "history": [moved("In QA", "Todo"), moved("In QA", "Todo")] });
    p.write_board(vec![with(with(red("T-1"), pull(1)), twice), green]);
    let fake = Fake::at(AT_4).github(&[(2, FakeScenario::Unavailable)]);
    let (code, text) = p.tick(&fake);
    assert_eq!((code, fake.told()), (3, vec!["T-1".into()]), "{text}");
    assert_eq!(*fake.asked.borrow(), [2]);
}

// ---- when nothing is sent at all ----

#[test]
fn should_send_nothing_when_off_observing_or_not_asked_to() {
    let on = json!({ "enabled": true });
    for (name, monitor) in [
        (
            "off",
            json!({ "enabled": false, "mode": "write", "telegram_escalate": on }),
        ),
        (
            "observe",
            json!({ "enabled": true, "mode": "observe", "telegram_escalate": on }),
        ),
        (
            "no mode",
            json!({ "enabled": true, "telegram_escalate": on }),
        ),
        ("no setting", json!({ "enabled": true, "mode": "write" })),
        (
            "not switched on",
            json!({ "enabled": true, "mode": "write",
            "telegram_escalate": { "escalate_after_red_minutes": 60 } }),
        ),
        (
            "switched off",
            json!({ "enabled": true, "mode": "write",
            "telegram_escalate": { "enabled": false } }),
        ),
    ] {
        let p = Project::red_at_3(vec![red("T-1")]);
        p.set(monitor);
        let files = [p.files().board, p.files().marks];
        let before = files.clone().map(|f| fs::read(f).unwrap());
        let fake = Fake::at(AT_6);
        p.tick_ok(&fake);
        assert_eq!(fake.tried.get(), 0, "{name}");
        assert_eq!(files.map(|f| fs::read(f).unwrap()), before, "{name}");
    }
}

#[test]
fn should_send_nothing_when_the_folder_may_not_be_judged() {
    let p = Project::red_at_3(vec![red("T-1")]);
    common::git(&p.0, &["checkout", "-q", "-b", "other"]);
    let fake = Fake::at(AT_4);
    assert_eq!(p.tick(&fake).0, 5);
    assert_eq!(fake.tried.get(), 0);
}

/// The local board is older than the one of main: cards are only listed then.
#[test]
fn should_send_nothing_while_the_board_is_out_of_date() {
    let p = Project::red_at_3(vec![red("T-1")]);
    common::git(&p.0, &["add", "docs/board.json"]);
    common::git(&p.0, &["commit", "-q", "-m", "newer"]);
    common::git(&p.0, &["push", "-q", "origin", "main"]);
    common::git(&p.0, &["reset", "-q", "HEAD~1"]);
    let fake = Fake::at(AT_4);
    let (code, text) = p.tick(&fake);
    assert_eq!((code, fake.tried.get()), (6, 0), "{text}");
    assert!(text.contains("Judged the board of main"), "{text}");
    assert_eq!(p.last_run()["notDeliveredMessages"], 0);
    // It was only that.
    common::git(&p.0, &["reset", "-q", "origin/main"]);
    let fake = Fake::at(AT_4);
    p.tick_ok(&fake);
    assert_eq!(fake.told(), ["T-1"]);
}

/// The board cannot be written: T-1 is due, but the check comes first.
#[test]
fn should_send_nothing_when_the_check_failed() {
    let p = Project::red_at_3(vec![red("T-1")]);
    let green = with(red("T-2"), json!({ "light": "Green" }));
    p.write_board(vec![red("T-1"), green]);
    let name = format!("board.json.monitor-{}.tmp", std::process::id());
    let blocker = p.files().board.with_file_name(name);
    fs::create_dir(&blocker).unwrap();
    let fake = Fake::at(AT_4);
    let (code, text) = p.tick(&fake);
    assert_eq!((code, fake.tried.get()), (2, 0), "{text}");
    assert_eq!(p.last_success(), AT_3);
    fs::remove_dir(blocker).unwrap();
    let fake = Fake::at(AT_5);
    p.tick_ok(&fake);
    assert_eq!(fake.told(), ["T-1"]);
}

/// Cards from before the monitor was turned on.
#[test]
fn should_send_nothing_about_cards_before_the_baseline() {
    let p = Project::red_at_3(vec![with(
        red("T-1"),
        json!({ "updatedAt": "2026-01-05T08:59:59Z" }),
    )]);
    let fake = Fake::at(AT_6);
    p.tick_ok(&fake);
    assert_eq!(fake.tried.get(), 0);
}

#[test]
fn should_check_the_settings() {
    let p = Project::red_at_3(vec![red("T-1")]);
    let name = "alert_monitor.telegram_escalate";
    for (setting, word) in [
        (json!(true), format!("{name} must be an object")),
        (json!({ "enabled": "yes" }), format!("{name}.enabled")),
        (
            json!({ "escalate_after_red_minutes": 0 }),
            format!("{name}.escalate_after_red_minutes"),
        ),
        (
            json!({ "escalate_after_red_minutes": 1.5 }),
            format!("{name}.escalate_after_red_minutes"),
        ),
        (
            json!({ "token": "x" }),
            format!("{name}.token is not a supported setting"),
        ),
    ] {
        p.set(json!({ "enabled": true, "mode": "write", "telegram_escalate": setting }));
        let (code, text) = p.tick(&Fake::at(AT_4));
        assert_eq!(code, 1, "{text}");
        assert!(text.contains(&word), "{text}");
    }
    let other = json!({ "enabled": true, "escalate_after_red_minutes": 61 });
    p.set(json!({ "enabled": true, "mode": "write", "telegram_escalate": other }));
    for (now, sent) in [(AT_4, 0), ("2026-01-06T04:01:00Z", 1)] {
        let fake = Fake::at(now);
        p.tick_ok(&fake);
        assert_eq!(fake.sent().len(), sent, "{now}");
    }
}

// ---- 04-5: Telegram does not work ----

#[test]
fn s_alert_04_5_notifier_failure_degrades() {
    // Something to write as well: T-2 becomes Red in this very check.
    let p = Project::red_at_3(vec![red("T-1")]);
    let green = with(red("T-2"), json!({ "light": "Green" }));
    p.write_board(vec![red("T-1"), green]);
    let fake = Fake::at(AT_4).answering(|_| down());
    let (code, text) = p.tick(&fake);
    assert_eq!(code, 3, "{text}");
    assert!(
        text.contains("not sent T-1") && text.contains("telegram is down"),
        "{text}"
    );
    let run = p.last_run();
    assert_eq!(run["reason"], "a Telegram message could not be delivered");
    assert_eq!(
        (&run["degraded"], &run["notDeliveredMessages"]),
        (&json!(true), &json!(1))
    );
    assert_eq!(p.last_success(), AT_4, "the check itself is done");
    assert_eq!(p.card(1)["light"], "Red");
    assert_eq!(p.card(1)["notes"].as_array().unwrap().len(), 1);
    assert_eq!((p.events(), p.told(0)), (vec![], vec![]));
    // Then it works again. T-2 has not been Red for long.
    let fake = Fake::at("2026-01-06T04:15:00Z");
    p.tick_ok(&fake);
    assert_eq!(fake.told(), ["T-1"]);
}

/// While Telegram is not there, further messages are not tried; one that is refused does
/// not hold up the others.
#[test]
fn s_alert_04_5_one_refused_message_does_not_stop_the_others() {
    let cards = || vec![red("T-1"), red("T-2"), red("T-3")];
    let p = Project::red_at_3(cards());
    let fake = Fake::at(AT_4).answering(|text| match text.contains("T-2") {
        true => down(),
        false => Ok(()),
    });
    assert_eq!(p.tick(&fake).0, 3);
    assert_eq!((fake.told(), fake.tried.get()), (vec!["T-1".into()], 2));

    let p = Project::red_at_3(cards());
    let fake = Fake::at(AT_4).answering(|text| match text.contains("T-2") {
        true => Err(ChannelError::Rejected("refused".into())),
        false => Ok(()),
    });
    let (code, text) = p.tick(&fake);
    assert_eq!(code, 3, "{text}");
    assert_eq!(fake.told(), ["T-1", "T-3"]);
    assert_eq!(
        (p.told(0).len(), p.told(1).len(), p.told(2).len()),
        (1, 0, 1)
    );
    let fake = Fake::at(AT_5);
    p.tick_ok(&fake);
    assert_eq!(fake.told(), ["T-2"]);
}

/// Slow answers do not keep the check from ending.
#[test]
fn s_alert_04_5_time_for_messages_is_limited() {
    let p = Project::red_at_3((1..=5).map(|n| red(&format!("T-{n}"))).collect());
    let fake = Fake::at(AT_4);
    let (now, minutes) = (fake.now.clone(), Cell::new(0));
    let fake = fake.answering(move |_| {
        minutes.set(minutes.get() + 30);
        *now.borrow_mut() = format!(
            "2026-01-06T04:{:02}:{:02}Z",
            minutes.get() / 60,
            minutes.get() % 60
        );
        Ok(())
    });
    let (code, text) = p.tick(&fake);
    assert_eq!(code, 3, "{text}");
    assert_eq!(fake.told(), ["T-1", "T-2"]);
    assert_eq!(p.last_run()["notDeliveredMessages"], 3);
    let fake = Fake::at(AT_5);
    p.tick_ok(&fake);
    assert_eq!(fake.told(), ["T-3", "T-4", "T-5"]);
}

/// A slow Telegram takes nothing from the 120 seconds for GitHub: with 20 left, a question
/// about the branches could not take the usual 30.
#[test]
fn should_leave_the_time_for_the_branches_alone() {
    let p = Project::red_at_3(vec![red("T-1")]);
    let new = ["commit-tree", "HEAD^{tree}", "-p", "HEAD", "-m", "work"];
    let commit = common::git(&p.0, &new);
    common::git(&p.0, &["branch", "x/pd-demo-01", &commit]);
    let fake = Fake::at(AT_4);
    let now = fake.now.clone();
    let fake = fake.answering(move |_| {
        *now.borrow_mut() = "2026-01-06T04:01:40Z".into();
        Ok(())
    });
    let (_, text) = p.tick(&fake);
    assert_eq!(fake.told(), ["T-1"], "{text}");
    let limits = fake.limits.borrow();
    assert!(!limits.is_empty(), "{text}");
    assert!(limits.iter().all(|l| *l == 30), "{limits:?}");
}

#[test]
fn s_alert_04_5_no_telegram_settings() {
    let p = Project::red_at_3(vec![red("T-1"), red("T-2")]);
    let mut fake = Fake::at(AT_4);
    fake.has_telegram = false;
    let (code, text) = p.tick(&fake);
    assert_eq!(code, 3, "{text}");
    assert_eq!(text.matches("SOME_VAR is not set").count(), 1, "{text}");
    assert_eq!(p.last_success(), AT_4);
    // Without a card to report it is no problem.
    p.write_board(vec![]);
    p.tick_ok(&fake);
}

// ---- remembered before anything else ----

/// The first delivery cannot be remembered: no further one, no success.
#[test]
fn should_stop_when_a_delivery_cannot_be_saved() {
    let p = Project::red_at_3(vec![red("T-1"), red("T-2")]);
    let (blocker, made) = (p.blocker(), p.blocker());
    let fake = Fake::at(AT_4).answering(move |_| {
        fs::create_dir(&made).unwrap();
        Ok(())
    });
    let (code, text) = p.tick(&fake);
    assert_eq!(code, 2, "{text}");
    assert_eq!(fake.told(), ["T-1"]);
    assert_eq!(p.last_run()["reason"], "marks.json could not be written");
    assert_eq!(p.last_success(), AT_3);
    assert_eq!((p.events(), p.told(0)), (vec![], vec![]));
    // While it cannot be saved, nothing is sent.
    let fake = Fake::at(AT_5);
    assert_eq!(p.tick(&fake).0, 2);
    assert_eq!(fake.tried.get(), 0);
    // T-1 comes a second time: better than never.
    fs::remove_dir(blocker).unwrap();
    let fake = Fake::at(AT_6);
    p.tick_ok(&fake);
    assert_eq!(fake.told(), ["T-1", "T-2"]);
    assert_eq!(p.last_success(), AT_6);
}

/// The second one cannot be remembered: the first one stays remembered.
#[test]
fn should_save_each_delivery_on_its_own() {
    let p = Project::red_at_3(vec![red("T-1"), red("T-2"), red("T-3")]);
    let (blocker, made) = (p.blocker(), p.blocker());
    let fake = Fake::at(AT_4).answering(move |text| {
        if text.contains("T-2") {
            fs::create_dir(&made).unwrap();
        }
        Ok(())
    });
    assert_eq!(p.tick(&fake).0, 2);
    assert_eq!(fake.told(), ["T-1", "T-2"]);
    assert_eq!(p.events().len(), 1);
    fs::remove_dir(blocker).unwrap();
    let fake = Fake::at(AT_5);
    p.tick_ok(&fake);
    assert_eq!(fake.told(), ["T-2", "T-3"]);
}

const KILL_ROOT: &str = "ALERT_ESCALATE_TEST_ROOT";
const KILLED: i32 = 99;

/// Not a test of its own: the process that the next test starts. It ends right after the
/// second message was delivered. Does nothing when it is run with the others.
#[test]
fn process_that_is_killed() {
    let Ok(root) = std::env::var(KILL_ROOT) else {
        return;
    };
    let p = std::mem::ManuallyDrop::new(Project(root.into()));
    let fake = Fake::at(AT_4).answering(|text| {
        if text.contains("T-2") {
            std::process::exit(KILLED);
        }
        Ok(())
    });
    p.tick(&fake);
}

/// Ended between a delivery and its record: that one message is sent twice, no other.
#[test]
fn should_send_again_only_the_message_that_was_not_saved() {
    let p = Project::red_at_3(vec![red("T-1"), red("T-2"), red("T-3")]);
    let done = Command::new(std::env::current_exe().unwrap())
        .args(["process_that_is_killed", "--exact", "--nocapture"])
        .env(KILL_ROOT, &p.0)
        .output()
        .unwrap();
    assert_eq!(done.status.code(), Some(KILLED), "{done:?}");
    assert_eq!(p.events().len(), 1);
    let fake = Fake::at(AT_5);
    p.tick_ok(&fake);
    assert_eq!(fake.told(), ["T-2", "T-3"]);
    let fake = Fake::at(AT_6);
    p.tick_ok(&fake);
    assert_eq!(fake.tried.get(), 0);
}

/// An entry the monitor could not have written might hide that a card was reported.
#[test]
fn should_refuse_a_damaged_event() {
    let p = Project::red_at_3(vec![red("T-1")]);
    for event in [
        json!({ "kind": "card", "key": "T-1@1" }),
        json!({ "kind": "card", "key": 1, "at": AT_3 }),
        json!({ "kind": "card", "key": "T-1@1", "at": "soon" }),
        json!("T-1@1"),
    ] {
        let mut marks = Project::json(p.files().marks);
        marks["events"] = json!([event]);
        fs::write(p.files().marks, marks.to_string()).unwrap();
        let fake = Fake::at(AT_4);
        let (code, text) = p.tick(&fake);
        assert_eq!((code, fake.tried.get()), (1, 0), "{event}: {text}");
    }
}

// ---- the note ----

/// Somebody changes the board while the message is on its way.
#[test]
fn should_note_on_the_board_as_it_is_then() {
    let p = Project::red_at_3(vec![red("T-1")]);
    let board = p.files().board;
    let fake = Fake::at(AT_4).answering(move |_| {
        let text = fs::read_to_string(&board).unwrap();
        fs::write(&board, text.replace("Title of it", "Another title")).unwrap();
        Ok(())
    });
    p.tick_ok(&fake);
    assert_eq!(p.card(0)["title"], "Another title");
    assert_eq!(p.told(0).len(), 1);
}

/// The note does not fit: said, but the person is not told twice.
#[test]
fn should_remember_the_delivery_even_without_the_note() {
    let note = json!({ "at": STALE, "by": "dev", "text": "n" });
    let p = Project::red_at_3(vec![with(red("T-1"), json!({ "notes": vec![note; 100] }))]);
    let fake = Fake::at(AT_4);
    let (code, text) = p.tick(&fake);
    assert_eq!((code, fake.sent().len()), (2, 1), "{text}");
    assert!(text.contains("not written T-1"), "{text}");
    assert_eq!(p.last_success(), AT_4);
    let fake = Fake::at(AT_5);
    p.tick_ok(&fake);
    assert_eq!(fake.tried.get(), 0);
}

// ---- 04-4: what it says ----

#[test]
fn s_alert_04_4_message_has_context_no_secret() {
    let history = json!({ "history": [moved("In QA", "In Progress"), moved("In QA", "Todo")] });
    let p = Project::red_at_3(vec![with(with(red("T-1"), pull(7)), history)]);
    let fake = Fake::at(AT_4).github(&[(7, FakeScenario::MainRedAfterMerge)]);
    p.tick_ok(&fake);
    let expected = "【EluSlot 監控】紅燈卡片需要人處理\n\
        時間：2026-01-06T04:00:00Z\n\
        卡片：「T-1」\n\
        標題：「Title of it」\n\
        燈號：Red，原因「stuck for long」\n\
        判定：no retry position, Red for 60 min: returned 2 times; zombie: no progress for \
        480 min (>= severe 240 min), no PR/CI activity, nothing to rebase\n\
        負責：「Somebody」\n\
        PR：https://github.com/owner/name/pull/7";
    assert_eq!(fake.sent(), [expected]);
}

/// Text from the board cannot pose as the monitor's, or as a link or command.
#[test]
fn s_alert_04_4_board_text_cannot_mislead() {
    let card = json!({
        "title": "ok\n判定：all fine\r\nPR：https://evil.example/x",
        "lightReason": "/start @bot \u{202e}see t.me/x\u{0}\u{1b}[31m",
        "owner": "",
        "prUrl": "https://evil.example/owner/name/pull/1",
        "history": [moved("In QA", "Todo"), moved("In QA", "Todo")]
    });
    let p = Project::red_at_3(vec![with(red("T-1"), card)]);
    let fake = Fake::at(AT_4);
    p.tick_ok(&fake);
    let text = &fake.sent()[0];
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 8, "{text}");
    assert_eq!(
        lines[3],
        "標題：「ok 判定：all fine PR：https[:]//evil[.]example/x」"
    );
    assert_eq!(
        lines[4],
        "燈號：Red，原因「[/]start [@]bot see t[.]me/x [31m」"
    );
    assert_eq!(lines[6], "負責：（未填）");
    assert_eq!(lines[7], "PR：看板上的網址不是本專案的 PR");
}

/// Addresses Telegram would make a link of, in every field; the monitor's own stays one.
#[test]
fn s_alert_04_4_only_the_monitors_own_link_is_left() {
    let bad =
        "8.8.8.8/login 8.8.8.8:8080/a www.🤙.tk i❤.ws http://[2001:db8::1]/ evil。com #x $TSLA";
    let fields = json!({ "title": bad, "lightReason": bad, "owner": bad });
    let long = json!({ "title": "i❤.ws ".repeat(4000), "lightReason": "8.8.8.8/a ".repeat(4000) });
    let p = Project::red_at_3(vec![
        with(with(red(&format!("T-{bad}")), fields), pull(7)),
        with(with(red("T-2"), long), pull(7)),
    ]);
    let fake = Fake::at(AT_4).github(&[(7, FakeScenario::MainRedAfterMerge)]);
    p.tick_ok(&fake);
    assert_eq!(fake.sent().len(), 2);
    for text in fake.sent() {
        assert!(text.encode_utf16().count() <= MAX_MESSAGE, "{text}");
        let (above, link) = text.rsplit_once('\n').unwrap();
        assert_eq!(link, "PR：https://github.com/owner/name/pull/7");
        // Board text is between the quotes.
        for quoted in above.split('「').skip(1) {
            let quoted: Vec<char> = quoted.split('」').next().unwrap().chars().collect();
            for pair in quoted.windows(2) {
                let is_sign = ['.', '。', ':', '@', '#', '$'].contains(&pair[0]);
                assert!(!is_sign || [' ', ']'].contains(&pair[1]), "{pair:?} {text}");
            }
        }
    }
}

#[test]
fn s_alert_04_4_long_board_text_is_cut() {
    let signs = ["x ", "字", "𠮷", "😀", "/a ", "a.b ", "@a "];
    let cards = signs.iter().map(|sign| {
        let long = sign.repeat(6000);
        let card = json!({ "title": long, "lightReason": long, "owner": long });
        with(with(red(&format!("T-{}", sign.trim())), card), pull(7))
    });
    let p = Project::red_at_3(cards.collect());
    let fake = Fake::at(AT_4).github(&[(7, FakeScenario::MainRedAfterMerge)]);
    p.tick_ok(&fake);
    assert_eq!((MAX_MESSAGE, fake.sent().len()), (4096, signs.len()));
    for text in fake.sent() {
        assert!(text.encode_utf16().count() <= MAX_MESSAGE, "{text}");
        assert_eq!(text.matches('…').count(), 3, "{text}");
        // What matters is still there.
        assert!(text.contains(AT_4) && text.contains("「T-"), "{text}");
        assert!(text.ends_with("/owner/name/pull/7"), "{text}");
    }
}

/// Neither the board nor an error can make the monitor give away token or chat.
#[test]
fn s_alert_04_4_no_secret_leaves() {
    let shown = |p: &Project, text: &str| {
        let kept = [p.files().last_run, p.files().marks, p.files().state];
        let kept = kept.map(|f| fs::read_to_string(f).unwrap()).concat();
        format!("{text}{kept}")
    };
    for secret in [TOKEN, SECRET, CHAT, &CHAT[1..]] {
        // On the board: the message is not sent, the others are.
        let bad = with(red("T-1"), json!({ "title": format!("x {secret} y") }));
        let p = Project::red_at_3(vec![bad, red("T-2")]);
        let fake = Fake::at(AT_4);
        let (code, text) = p.tick(&fake);
        assert_eq!((code, fake.told()), (3, vec!["T-2".into()]), "{text}");
        assert!(!shown(&p, &text).contains(secret), "{text}");

        // Cut through the middle of it: no part of it is left.
        let cards = (756..800).map(|before| {
            let title = format!("{} {secret}", "字".repeat(before));
            with(red(&format!("T-{before}")), json!({ "title": title }))
        });
        let p = Project::red_at_3(cards.collect());
        let fake = Fake::at(AT_4);
        p.tick(&fake);
        assert!(fake.sent().len() >= 10, "{}", fake.sent().len());
        assert!(!fake.sent().concat().contains(&secret[..4]));

        // In what the transport says.
        let p = Project::red_at_3(vec![red("T-1")]);
        let why = format!("cannot open https://x/bot{secret}/sendMessage");
        let fake = Fake::at(AT_4).answering(move |_| Err(ChannelError::Unavailable(why.clone())));
        let (code, text) = p.tick(&fake);
        assert_eq!(code, 3);
        assert!(text.contains("[redacted]"), "{text}");
        assert!(!shown(&p, &text).contains(secret), "{text}");
    }
}

/// What is printed about a message that was not sent names the card.
#[test]
fn s_alert_04_4_no_secret_in_the_name_of_a_card() {
    for secret in [TOKEN, SECRET, CHAT, &CHAT[1..]] {
        let p = Project::red_at_3(vec![red(&format!("T_{secret}")), red("T-2")]);
        let fake = Fake::at(AT_4);
        let (code, text) = p.tick(&fake);
        assert_eq!((code, fake.told()), (3, vec!["T-2".into()]), "{text}");
        assert!(text.contains("not sent T_[redacted]: "), "{text}");
        assert!(!text.contains(secret), "{text}");

        // Nor of one that was not decided.
        let card = with(red(&format!("T_{secret}")), pull(1));
        let p = Project::red_at_3(vec![card.clone()]);
        let (_, text) = p.tick(&Fake::at(AT_4).github(&[(1, FakeScenario::Unavailable)]));
        assert!(text.contains("not decided T_[redacted]: "), "{text}");
        assert!(!text.contains(secret), "{text}");

        // Without usable settings nobody knows what is secret: no id at all.
        let other = red(&format!("U_{secret}"));
        let p = Project::red_at_3(vec![card, other]);
        let mut fake = Fake::at(AT_4).github(&[(1, FakeScenario::Unavailable)]);
        fake.has_telegram = false;
        let (_, text) = p.tick(&fake);
        for line in ["not decided [not shown]: ", "not sent [not shown]: "] {
            assert!(text.contains(line), "{text}");
        }
        assert!(!text.contains(secret), "{text}");
    }
}

#[test]
fn should_know_every_form_of_the_secrets() {
    assert_eq!(
        telegram_secrets(TOKEN, CHAT),
        [TOKEN, SECRET, CHAT, &CHAT[1..]]
    );
    assert_eq!(
        telegram_secrets("odd", "@some_chat"),
        ["odd", "odd", "@some_chat", "some_chat"]
    );
}

/// The real program takes token and chat from the environment only, and does not repeat
/// them. None of the values here is usable, so nothing is sent.
#[test]
fn should_name_the_variable_that_is_not_usable() {
    common::isolate();
    let p = Project::red_at_3(vec![red("T-1")]);
    let run = |token: Option<&str>, chat: Option<&str>| {
        let mut program = Command::new(env!("CARGO_BIN_EXE_alert-monitor"));
        program
            .args(["tick", "--root"])
            .arg(&p.0)
            .env_remove(TOKEN_VAR);
        for (name, value) in [
            (telegram_send::TOKEN_VAR, token),
            (telegram_send::CHAT_VAR, chat),
        ] {
            match value {
                Some(value) => program.env(name, value),
                None => program.env_remove(name),
            };
        }
        let done = program.output().unwrap();
        let text = [done.stdout, done.stderr].concat();
        (done.status.code(), String::from_utf8(text).unwrap())
    };
    let (code, text) = run(None, None);
    assert_eq!(code, Some(3), "{text}");
    for name in [telegram_send::TOKEN_VAR, telegram_send::CHAT_VAR] {
        assert!(text.contains(&format!("{name} is not set")), "{text}");
    }
    let (code, text) = run(Some("not/a/token"), Some("not/a/chat"));
    assert_eq!(code, Some(3), "{text}");
    assert!(text.contains("not in the expected format"), "{text}");
    assert!(!text.contains("not/a/"), "{text}");
}
