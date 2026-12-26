//! T07 (PD-ALERT-RUNTICK-M2-01): run-tick with PR/CI, thresholds, state and degrade.
//! Only temporary files are written; the real docs/board.json is never touched.
use eluslot_alert_monitor::adapters::boardjson::BoardJsonFile;
use eluslot_alert_monitor::adapters::config::ConfigFile;
use eluslot_alert_monitor::adapters::github::{FakeGitHub, FakeScenario, GhCliGitHub, GhRunner};
use eluslot_alert_monitor::adapters::state::{MemoryState, StateFile};
use eluslot_alert_monitor::adapters::tick_scheduled::ScheduledTick;
use eluslot_alert_monitor::app::run_tick::{run_tick, TickOutcome};
use eluslot_alert_monitor::core::snapshot::{CardStatus, Thresholds};
use eluslot_alert_monitor::ports::*;
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

const NOW: &str = "2026-12-19T12:00:00+08:00";
const PAST_SEVERE: &str = "2026-12-19T07:00:00+08:00"; // 300 min
const PAST_WARN: &str = "2026-12-19T09:30:00+08:00"; // 150 min
const FRESH: &str = "2026-12-19T11:30:00+08:00"; // 30 min
const REPO: &str = "owner/name";
const TOKEN: &str = "ghp_SECRETTOKEN1234567890";

struct FakeClock;
impl ClockPort for FakeClock {
    fn now_rfc3339(&self) -> String {
        NOW.to_string()
    }
}

/// `(warn, severe)` for In Progress; In Review / In QA use 240/720.
struct FakeThreshold(u64, u64);
const THRESH: FakeThreshold = FakeThreshold(120, 240);
impl ThresholdConfigPort for FakeThreshold {
    fn thresholds(&self, status: CardStatus) -> Thresholds {
        let (warn_minutes, severe_minutes) = match status {
            CardStatus::InReview | CardStatus::InQA => (240, 720),
            _ => (self.0, self.1),
        };
        Thresholds {
            warn_minutes,
            severe_minutes,
        }
    }
    fn github_budget_seconds(&self) -> u64 {
        120
    }
}

fn url(n: u64) -> String {
    format!("https://github.com/{REPO}/pull/{n}")
}

fn card(id: &str, updated_at: &str, pr_url: Option<&str>) -> CardView {
    CardView {
        id: id.into(),
        status: "In Progress".into(),
        light: "Green".into(),
        updated_at: updated_at.into(),
        pr_url: pr_url.map(String::from),
    }
}

fn status(ci: CiState, checks_running: bool) -> GitHubStatus {
    GitHubStatus {
        pr_number: Some(1),
        pr_merged: false,
        ci,
        checks_running,
        main_ci_after_merge: None,
        branch_owner: None,
    }
}

/// Answers per PR number and records every query.
#[derive(Default)]
struct StubGitHub {
    answers: HashMap<u64, Result<GitHubStatus, PortError>>,
    queries: RefCell<Vec<u64>>,
}
impl StubGitHub {
    fn with(answers: Vec<(u64, Result<GitHubStatus, PortError>)>) -> Self {
        Self {
            answers: answers.into_iter().collect(),
            queries: Default::default(),
        }
    }
    fn queries(&self) -> Vec<u64> {
        self.queries.borrow().clone()
    }
}
impl GitHubStatusPort for StubGitHub {
    fn ci_status(&self, _branch: &str) -> Result<GitHubStatus, PortError> {
        panic!("cards are matched by PR number, not branch")
    }
    fn repo(&self) -> &str {
        REPO
    }
    fn pr_status(&self, number: u64) -> Result<GitHubStatus, PortError> {
        self.queries.borrow_mut().push(number);
        self.answers
            .get(&number)
            .cloned()
            .unwrap_or_else(|| Ok(status(CiState::None, false)))
    }
}

fn down() -> Result<GitHubStatus, PortError> {
    Err(PortError::Unavailable(format!("HTTP 401 {TOKEN}")))
}

struct FakeBoard(Vec<CardView>);
impl BoardReadPort for FakeBoard {
    fn cards(&self) -> Result<Vec<CardView>, PortError> {
        Ok(self.0.clone())
    }
}

#[derive(Default)]
struct RecordingBoardWrite {
    lights: Vec<(String, WritableLight)>,
    texts: Vec<String>,
    conflicts_left: usize,
}
impl BoardWritePort for RecordingBoardWrite {
    fn set_light(&mut self, id: &str, l: WritableLight, reason: &str) -> Result<(), PortError> {
        self.lights.push((id.into(), l));
        self.texts.push(reason.into());
        Ok(())
    }
    fn append_note(&mut self, _: &str, text: &str) -> Result<(), PortError> {
        self.texts.push(text.into());
        Ok(())
    }
    fn append_history(&mut self, _: &str, note: &str) -> Result<(), PortError> {
        self.texts.push(note.into());
        Ok(())
    }
    fn create_fix_card(&mut self, _: &FixCardSpec) -> Result<String, PortError> {
        panic!("not this task")
    }
    fn commit(&mut self) -> CommitReport {
        let conflict = self.conflicts_left > 0;
        self.conflicts_left = self.conflicts_left.saturating_sub(1);
        CommitReport {
            conflict,
            ..Default::default()
        }
    }
}

fn tick_with(
    cards: Vec<CardView>,
    github: &dyn GitHubStatusPort,
) -> (TickOutcome, RecordingBoardWrite, MemoryState) {
    let mut write = RecordingBoardWrite::default();
    let mut state = MemoryState::default();
    let out = run_tick(
        &FakeBoard(cards),
        &mut write,
        &FakeClock,
        &THRESH,
        github,
        &mut state,
    );
    (out, write, state)
}

/// One card's own problem: reported, but not a GitHub outage.
fn assert_card_problem(out: &TickOutcome, state: &MemoryState, card_id: &str) {
    assert!(out.skipped.iter().any(|i| i.card_id == card_id), "{out:?}");
    assert_eq!(out.degraded, None, "{out:?}");
    assert_eq!(state.degraded().unwrap(), None);
    assert_eq!(state.last_success_tick().unwrap().as_deref(), Some(NOW));
}

fn lights(w: &RecordingBoardWrite) -> Vec<(&str, WritableLight)> {
    w.lights.iter().map(|(i, l)| (i.as_str(), *l)).collect()
}

// ---- temp files ----

struct TempDir(PathBuf);
impl TempDir {
    fn new() -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "alert-runtick-m2-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn file(&self, name: &str, text: &str) -> PathBuf {
        let p = self.0.join(name);
        fs::write(&p, text).unwrap();
        p
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn item(id: &str, updated: &str, extra: Value) -> Value {
    let mut v = json!({
        "id": id, "level": "Task", "title": "t", "status": "In Progress", "light": "Green",
        "createdAt": "2026-12-01T00:00:00+08:00", "updatedAt": updated
    });
    for (k, x) in extra.as_object().unwrap() {
        v[k] = x.clone();
    }
    v
}

fn board(d: &TempDir, items: Vec<Value>) -> PathBuf {
    let text = serde_json::to_string_pretty(&json!({
        "version": 1, "project": "p", "updatedAt": NOW, "items": items
    }))
    .unwrap();
    d.file("board.json", &text)
}

fn file_tick(
    path: &Path,
    github: &dyn GitHubStatusPort,
    state: &mut dyn MonitorStatePort,
) -> TickOutcome {
    let read = BoardJsonFile::new(path, Rc::new(FakeClock));
    let mut write = read.clone();
    ScheduledTick::new()
        .run(&read, &mut write, &FakeClock, &THRESH, github, state)
        .unwrap()
}

// ---- 06-tdd §3 integration table ----

#[test]
fn s_alert_02_5_github_unavailable_degrades() {
    let d = TempDir::new();
    let p = board(
        &d,
        vec![item("T-1", PAST_SEVERE, json!({ "prUrl": url(5) }))],
    );
    let before = fs::read_to_string(&p).unwrap();
    let mut state = StateFile::new(d.0.join("state.json"));

    let mut github = FakeGitHub::new().with_repo(REPO);
    github.set_pr(5, FakeScenario::Unavailable);
    let out = file_tick(&p, &github, &mut state);
    assert_eq!(fs::read_to_string(&p).unwrap(), before, "no light changed");
    assert!(out.is_success(), "degraded is not a crash: {out:?}");
    assert!(out.degraded.is_some());
    let (at, reason) = state.degraded().unwrap().expect("record kept");
    assert_eq!(at, NOW);
    assert!(reason.contains("GitHub"), "{reason}");
    assert_eq!(state.last_success_tick().unwrap(), None);

    // Next tick, GitHub is back: judged normally.
    github.set_pr(5, FakeScenario::None);
    let out = file_tick(&p, &github, &mut state);
    assert!(out.degraded.is_none());
    let v: Value = serde_json::from_str(&fs::read_to_string(&p).unwrap()).unwrap();
    assert_eq!(v["items"][0]["light"], "Red");
    assert_eq!(state.degraded().unwrap(), None);
    assert_eq!(state.last_success_tick().unwrap().as_deref(), Some(NOW));
}

#[test]
fn s_alert_02_8_no_secret_in_board() {
    let d = TempDir::new();
    let p = board(
        &d,
        vec![
            item("T-1", PAST_SEVERE, json!({ "prUrl": url(1) })),
            item("T-2", PAST_SEVERE, json!({ "prUrl": url(2) })),
        ],
    );
    let github = StubGitHub::with(vec![
        (1, Ok(status(CiState::Red, false))),
        (2, Err(PortError::Rejected(format!("bad {TOKEN}")))),
    ]);
    let state_path = d.0.join("state.json");
    let out = file_tick(&p, &github, &mut StateFile::new(&state_path));
    let board_text = fs::read_to_string(&p).unwrap();
    assert!(board_text.contains("\"Red\""), "the tick did write notes");
    for text in [
        board_text,
        fs::read_to_string(&state_path).expect("degraded record"),
        format!("{out:?}"),
    ] {
        assert!(!text.contains(TOKEN), "{text}");
    }
}

#[test]
fn s_alert_02_9_no_session_source_consulted() {
    // Heartbeat-like card data changes nothing: only updatedAt and PR/CI count.
    let d = TempDir::new();
    let beat = json!({ "heartbeatAt": NOW, "sessionAlive": true });
    let p = board(&d, vec![item("T-1", PAST_SEVERE, beat)]);
    file_tick(&p, &StubGitHub::default(), &mut MemoryState::default());
    let v: Value = serde_json::from_str(&fs::read_to_string(&p).unwrap()).unwrap();
    assert_eq!(v["items"][0]["light"], "Red");
    // And no port or use case names such a source.
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for file in ["ports/mod.rs", "app/run_tick.rs", "core/snapshot.rs"] {
        for line in fs::read_to_string(src.join(file)).unwrap().lines() {
            let code = line.split("//").next().unwrap().to_lowercase();
            for word in ["session", "heartbeat", "liveness"] {
                assert!(!code.contains(word), "{file}: {line}");
            }
        }
    }
}

// ---- card → PR → signal ----

#[test]
fn should_query_the_pr_in_the_card_url_and_treat_no_url_as_no_pr() {
    let github = StubGitHub::with(vec![(12, Ok(status(CiState::Running, true)))]);
    let (out, w, _) = tick_with(
        vec![
            card(
                "A",
                PAST_SEVERE,
                Some("https://github.com/Owner/Name/pull/12"),
            ),
            card("B", PAST_SEVERE, None),
        ],
        &github,
    );
    assert_eq!(github.queries(), vec![12]);
    assert_eq!(
        lights(&w),
        vec![("A", WritableLight::Yellow), ("B", WritableLight::Red)]
    );
    assert!(out.degraded.is_none());
}

#[test]
fn should_hold_and_never_query_a_malformed_or_foreign_pr_url() {
    for bad in [
        "",
        "not a url",
        "http://github.com/owner/name/pull/5",
        "https://github.com/other/name/pull/5",
        "https://github.com/owner/other/pull/5",
        "https://github.com.evil.example/owner/name/pull/5",
        "https://user@github.com/owner/name/pull/5",
        "https://github.com/owner/name/issues/5",
        "https://github.com/owner/name/pull/",
        "https://github.com/owner/name/pull/0",
        "https://github.com/owner/name/pull/+5",
        "https://github.com/owner/name/pull/5x",
        "https://github.com/owner/name/pull/5/files",
        "https://github.com/owner/name/pull/5?x=1",
        "https://github.com/owner/name/pull/99999999999999999999",
        "https://github.com/owner/name/pull/9223372036854775808",
        "https://github.com/owner/name/pull/05",
        "https://github.com/owner/name/pull/00",
    ] {
        let github = StubGitHub::default();
        let (out, w, state) = tick_with(vec![card("T-1", PAST_SEVERE, Some(bad))], &github);
        assert!(github.queries().is_empty(), "queried for {bad:?}");
        assert!(w.lights.is_empty(), "judged {bad:?}");
        assert_card_problem(&out, &state, "T-1");
    }
    // Without a configured repository nothing matches.
    let (out, w, _) = tick_with(
        vec![card("T-1", PAST_SEVERE, Some("https://github.com//pull/5"))],
        &FakeGitHub::new(),
    );
    assert!(w.lights.is_empty() && out.skipped.len() == 1);
}

#[test]
fn should_count_a_running_check_as_progress_even_after_another_failed() {
    let github = StubGitHub::with(vec![
        (1, Ok(status(CiState::Red, true))),
        (2, Ok(status(CiState::Red, false))),
        (3, Ok(status(CiState::Green, false))),
        (4, Ok(status(CiState::Running, false))),
    ]);
    let cards = (1..=4)
        .map(|n| card(&format!("T-{n}"), PAST_SEVERE, Some(&url(n))))
        .collect();
    let (_, w, _) = tick_with(cards, &github);
    assert_eq!(
        lights(&w),
        vec![
            ("T-1", WritableLight::Yellow),
            ("T-2", WritableLight::Red),
            ("T-3", WritableLight::Red),
            ("T-4", WritableLight::Yellow),
        ]
    );
}

/// Leaving a failed read out of the snapshot would judge on age alone and turn
/// these cards Red.
#[test]
fn should_enter_every_failed_read_as_unavailable() {
    for failure in [
        PortError::Unavailable("timed out".into()),
        PortError::Rejected("no permission".into()),
    ] {
        let github = StubGitHub::with(vec![(1, Err(failure.clone()))]);
        let (out, w, state) = tick_with(vec![card("T-1", PAST_SEVERE, Some(&url(1)))], &github);
        assert_eq!(github.queries(), vec![1]);
        assert!(w.lights.is_empty() && w.texts.is_empty(), "{failure}");
        if matches!(failure, PortError::Rejected(_)) {
            assert_card_problem(&out, &state, "T-1");
        } else {
            assert!(out.degraded.is_some(), "{failure}");
            assert_eq!(state.last_success_tick().unwrap(), None);
        }
    }
}

// ---- query volume ----

#[test]
fn should_query_only_watched_cards_past_warn_and_not_red() {
    let mut red = card("RED", PAST_SEVERE, Some(&url(2)));
    red.light = "Red".into();
    let mut done = card("DONE", PAST_SEVERE, Some(&url(3)));
    done.status = "Done".into();
    let mut yellow = card("YELLOW", PAST_WARN, Some(&url(4)));
    yellow.light = "Yellow".into();
    let github = StubGitHub::default();
    let (_, w, _) = tick_with(
        vec![
            card("FRESH", FRESH, Some(&url(1))),
            red,
            done,
            yellow,
            card("EDGE", "2026-12-19T10:00:00+08:00", Some(&url(5))),
            card("UNDER", "2026-12-19T10:01:00+08:00", Some(&url(6))),
        ],
        &github,
    );
    assert_eq!(github.queries(), vec![4, 5]);
    assert_eq!(lights(&w), vec![("EDGE", WritableLight::Yellow)]);
}

#[test]
fn should_query_each_pr_once_per_tick_even_when_recomputing() {
    let github = StubGitHub::default();
    let cards = vec![
        card("A", PAST_SEVERE, Some(&url(7))),
        card("B", PAST_SEVERE, Some(&url(7))),
    ];
    let mut write = RecordingBoardWrite {
        conflicts_left: 1,
        ..Default::default()
    };
    run_tick(
        &FakeBoard(cards),
        &mut write,
        &FakeClock,
        &THRESH,
        &github,
        &mut MemoryState::default(),
    );
    assert_eq!(github.queries(), vec![7]);
    assert_eq!(write.lights.len(), 4, "both cards, both passes");
}

#[test]
fn should_stop_querying_once_github_as_a_whole_is_unavailable() {
    let github = StubGitHub::with(vec![(1, down()), (2, down()), (3, down())]);
    let cards = vec![
        card("A", PAST_SEVERE, Some(&url(1))),
        card("B", PAST_SEVERE, Some(&url(2))),
        card("C", PAST_SEVERE, Some(&url(3))),
        card("NOPR", PAST_SEVERE, None),
    ];
    let (out, w, _) = tick_with(cards, &github);
    assert_eq!(github.queries(), vec![1]);
    // A card that does not depend on GitHub is still judged.
    assert_eq!(lights(&w), vec![("NOPR", WritableLight::Red)]);
    assert!(out.degraded.is_some());
}

#[test]
fn should_carry_on_past_a_single_unreadable_pr() {
    let github = StubGitHub::with(vec![(1, Err(PortError::Rejected("not found".into())))]);
    let cards = vec![
        card("A", PAST_SEVERE, Some(&url(1))),
        card("B", PAST_SEVERE, Some(&url(2))),
    ];
    let (_, w, _) = tick_with(cards, &github);
    assert_eq!(github.queries(), vec![1, 2]);
    assert_eq!(lights(&w), vec![("B", WritableLight::Red)]);
}

// ---- thresholds ----

fn config_json(thresholds: Value) -> String {
    json!({ "repo": REPO, "thresholds": thresholds, "github_tick_budget_seconds": 120 }).to_string()
}

fn minutes(warn: Value, severe: Value) -> Value {
    json!({ "warn_minutes": warn, "severe_minutes": severe })
}

#[test]
fn should_load_the_example_config_with_the_owner_thresholds() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("alert-monitor.example.json");
    let c = ConfigFile::load(&path).expect("example config");
    assert_eq!(c.repo(), "owner/name");
    assert_eq!(c.github_budget_seconds(), 120);
    let pair = |s| {
        let t = c.thresholds(s);
        (t.warn_minutes, t.severe_minutes)
    };
    assert_eq!(pair(CardStatus::InProgress), (120, 240));
    assert_eq!(pair(CardStatus::InReview), (240, 720));
    assert_eq!(pair(CardStatus::InQA), (240, 720));
}

#[test]
fn should_apply_configured_thresholds_inclusively() {
    let d = TempDir::new();
    let text = config_json(json!({
        "in_progress": minutes(json!(10), json!(20)),
        "review_qa": minutes(json!(240), json!(720)),
    }));
    let config = ConfigFile::load(&d.file("c.json", &text)).expect("config");
    for (status, at, expected) in [
        ("In Review", "2026-12-19T08:01:00+08:00", None),
        (
            "In Review",
            "2026-12-19T08:00:00+08:00",
            Some(WritableLight::Yellow),
        ),
        (
            "In QA",
            "2026-12-19T00:01:00+08:00",
            Some(WritableLight::Yellow),
        ),
        (
            "In QA",
            "2026-12-19T00:00:00+08:00",
            Some(WritableLight::Red),
        ),
        (
            "In Progress",
            "2026-12-19T11:50:00+08:00",
            Some(WritableLight::Yellow),
        ),
        (
            "In Progress",
            "2026-12-19T11:40:00+08:00",
            Some(WritableLight::Red),
        ),
    ] {
        let mut c = card("T-1", at, None);
        c.status = status.into();
        let mut w = RecordingBoardWrite::default();
        run_tick(
            &FakeBoard(vec![c]),
            &mut w,
            &FakeClock,
            &config,
            &StubGitHub::default(),
            &mut MemoryState::default(),
        );
        assert_eq!(w.lights.first().map(|l| l.1), expected, "{status} {at}");
    }
}

#[test]
fn should_report_a_missing_or_invalid_setting_by_name() {
    let good = minutes(json!(120), json!(240));
    let with = |bad: Value| config_json(json!({ "in_progress": good.clone(), "review_qa": bad }));
    let cases = [
        ("{".to_string(), "JSON"),
        (json!({ "thresholds": {} }).to_string(), "repo"),
        (
            json!({ "repo": "no-slash", "thresholds": {} }).to_string(),
            "repo",
        ),
        (
            json!({ "repo": "a/b/c", "thresholds": {} }).to_string(),
            "repo",
        ),
        (
            config_json(json!({ "in_progress": good.clone() })),
            "review_qa",
        ),
        (
            with(json!({ "warn_minutes": 1 })),
            "review_qa.severe_minutes",
        ),
        (with(minutes(json!(0), json!(5))), "review_qa.warn_minutes"),
        (
            with(minutes(json!("5"), json!(9))),
            "review_qa.warn_minutes",
        ),
        (
            with(minutes(json!(5), json!(-9))),
            "review_qa.severe_minutes",
        ),
        (
            with(minutes(json!(5.5), json!(9))),
            "review_qa.warn_minutes",
        ),
        (with(minutes(json!(9), json!(9))), "review_qa"),
        (with(minutes(json!(10), json!(9))), "review_qa"),
    ];
    let d = TempDir::new();
    for (text, named) in cases {
        let err = ConfigFile::load(&d.file("c.json", &text)).expect_err(&text);
        assert!(err.to_string().contains(named), "{text}: {err}");
    }
    let err = ConfigFile::load(&d.0.join("absent.json")).expect_err("missing file");
    assert!(err.to_string().contains("NotFound"), "{err}");
}

#[test]
fn should_fail_the_tick_on_unusable_thresholds_from_the_port() {
    for bad in [
        FakeThreshold(0, 240),
        FakeThreshold(240, 240),
        FakeThreshold(300, 240),
    ] {
        let github = StubGitHub::default();
        let mut w = RecordingBoardWrite::default();
        let mut state = MemoryState::default();
        let out = run_tick(
            &FakeBoard(vec![card("T-1", PAST_SEVERE, Some(&url(1)))]),
            &mut w,
            &FakeClock,
            &bad,
            &github,
            &mut state,
        );
        assert!(
            matches!(&out.failure, Some(PortError::Rejected(m)) if m.contains("threshold")),
            "{out:?}"
        );
        assert!(w.lights.is_empty() && github.queries().is_empty());
        assert_eq!(state.last_success_tick().unwrap(), None);
    }
}

// ---- monitor state file ----

#[test]
fn should_keep_state_across_processes_and_recover_from_damage() {
    let d = TempDir::new();
    let path = d.0.join("state.json");
    assert_eq!(StateFile::new(&path).last_success_tick().unwrap(), None);
    StateFile::new(&path).record_success_tick("t1").unwrap();
    StateFile::new(&path)
        .record_degraded_tick("t2", "why")
        .unwrap();
    let s = StateFile::new(&path);
    assert_eq!(s.last_success_tick().unwrap().as_deref(), Some("t1"));
    assert_eq!(s.degraded().unwrap(), Some(("t2".into(), "why".into())));
    StateFile::new(&path).record_success_tick("t3").unwrap();
    assert_eq!(StateFile::new(&path).degraded().unwrap(), None);
    assert_eq!(fs::read_dir(&d.0).unwrap().count(), 1, "no temp file left");

    fs::write(&path, "{ half").unwrap();
    assert!(StateFile::new(&path).last_success_tick().is_err());
    StateFile::new(&path).record_success_tick("t4").unwrap();
    assert_eq!(
        StateFile::new(&path)
            .last_success_tick()
            .unwrap()
            .as_deref(),
        Some("t4")
    );
}

#[test]
fn should_warn_but_finish_when_state_cannot_be_saved() {
    let d = TempDir::new();
    let mut state = StateFile::new(d.0.join("missing-dir").join("state.json"));
    let p = board(&d, vec![item("T-1", PAST_SEVERE, json!({}))]);
    let out = file_tick(&p, &StubGitHub::default(), &mut state);
    assert!(out.is_success());
    assert!(out.warnings.iter().any(|w| w.contains("state")), "{out:?}");
}

// ---- board adapter ----

#[test]
fn should_read_pr_url_as_written() {
    let d = TempDir::new();
    let p = board(
        &d,
        vec![
            item("A", FRESH, json!({ "prUrl": url(3) })),
            item("B", FRESH, json!({})),
            item("C", FRESH, json!({ "prUrl": null })),
            item("D", FRESH, json!({ "prUrl": 3 })),
        ],
    );
    let cards = BoardJsonFile::new(&p, Rc::new(FakeClock)).cards().unwrap();
    assert_eq!(cards[0].pr_url.as_deref(), Some(url(3).as_str()));
    assert_eq!(cards[1].pr_url, None);
    assert_eq!(cards[2].pr_url, None);
    // Present but unreadable is not "no PR".
    assert_eq!(cards[3].pr_url.as_deref(), Some("3"));
}

/// Gap left by T03 acceptance: the format check on `progress-at` must be covered.
#[test]
fn should_ignore_a_malformed_progress_at_and_report_updated_at() {
    let d = TempDir::new();
    let history =
        json!([{ "by": "monitor", "at": PAST_SEVERE, "note": "x; progress-at=yesterday" }]);
    let p = board(
        &d,
        vec![item("T-1", PAST_SEVERE, json!({ "history": history }))],
    );
    let cards = BoardJsonFile::new(&p, Rc::new(FakeClock)).cards().unwrap();
    assert_eq!(cards[0].updated_at, PAST_SEVERE);
}

// ---- wired with the real GitHub adapter ----

struct StubGh(RefCell<usize>);
impl GhRunner for StubGh {
    fn run(&self, _args: &[&str], _token: &str) -> Result<String, String> {
        *self.0.borrow_mut() += 1;
        Ok(json!({
            "number": 9, "state": "OPEN", "mergedAt": null,
            "statusCheckRollup": [
                { "status": "COMPLETED", "conclusion": "FAILURE" },
                { "status": "QUEUED", "conclusion": "" }
            ]
        })
        .to_string())
    }
}

#[test]
fn should_judge_a_board_card_through_the_gh_adapter() {
    let d = TempDir::new();
    let p = board(
        &d,
        vec![item("T-1", PAST_SEVERE, json!({ "prUrl": url(9) }))],
    );
    let github = GhCliGitHub::new(StubGh(RefCell::new(0)), Some(TOKEN.into())).with_repo(REPO);
    assert!(file_tick(&p, &github, &mut MemoryState::default()).is_success());
    assert_eq!(*github.runner().0.borrow(), 1);
    let v: Value = serde_json::from_str(&fs::read_to_string(&p).unwrap()).unwrap();
    assert_eq!(v["items"][0]["light"], "Yellow");
}

// ---- card problems versus outages ----

fn numbered(range: std::ops::RangeInclusive<u64>) -> Vec<CardView> {
    range
        .map(|n| card(&format!("T-{n}"), PAST_SEVERE, Some(&url(n))))
        .collect()
}

fn odd() -> Result<GitHubStatus, PortError> {
    Err(PortError::Unclassified(format!("odd {TOKEN}")))
}

#[test]
fn should_keep_single_card_problems_out_of_the_degraded_state() {
    let github = StubGitHub::with(vec![(2, Err(PortError::Rejected("not found".into())))]);
    let mut cards = numbered(2..=3);
    cards.push(card("BAD", PAST_SEVERE, Some("nonsense")));
    let (out, w, state) = tick_with(cards, &github);
    assert_eq!(github.queries(), vec![2, 3]);
    assert_eq!(lights(&w), vec![("T-3", WritableLight::Red)]);
    assert_card_problem(&out, &state, "T-2");
    assert_card_problem(&out, &state, "BAD");
    assert!(out.is_success());
}

#[test]
fn should_call_it_an_outage_after_three_unclassified_failures_in_a_row() {
    let github = StubGitHub::with((1..=5).map(|n| (n, odd())).collect());
    let (out, w, state) = tick_with(numbered(1..=5), &github);
    assert_eq!(github.queries(), vec![1, 2, 3]);
    assert!(w.lights.is_empty());
    assert!(out.degraded.is_some());
    assert!(state.degraded().unwrap().is_some());
    assert_eq!(state.last_success_tick().unwrap(), None);
    let listed: Vec<&str> = out.skipped.iter().map(|i| i.card_id.as_str()).collect();
    assert_eq!(listed, vec!["T-1", "T-2"]);
    assert!(!format!("{out:?}").contains(TOKEN));
}

#[test]
fn should_restart_the_count_when_github_answers() {
    for answer in [
        Ok(status(CiState::None, false)),
        Err(PortError::Rejected("not found".into())),
    ] {
        let github = StubGitHub::with(vec![
            (1, odd()),
            (2, odd()),
            (3, answer),
            (4, odd()),
            (5, odd()),
        ]);
        let (out, _, _) = tick_with(numbered(1..=5), &github);
        assert_eq!(github.queries(), vec![1, 2, 3, 4, 5]);
        assert_eq!(out.degraded, None);
    }
}

// ---- time budget of one tick ----

/// Each query takes `cost` seconds of the clock it shares.
struct SlowGitHub {
    seconds: Rc<Cell<u64>>,
    cost: u64,
    limits: RefCell<Vec<(u64, u64)>>,
}
impl GitHubStatusPort for SlowGitHub {
    fn ci_status(&self, _branch: &str) -> Result<GitHubStatus, PortError> {
        unreachable!()
    }
    fn repo(&self) -> &str {
        REPO
    }
    fn pr_status(&self, _number: u64) -> Result<GitHubStatus, PortError> {
        unreachable!("the tick passes a time limit")
    }
    fn pr_status_within(&self, number: u64, limit: Duration) -> Result<GitHubStatus, PortError> {
        self.limits.borrow_mut().push((number, limit.as_secs()));
        self.seconds.set(self.seconds.get() + self.cost);
        Ok(status(CiState::None, false))
    }
}

struct TickingClock(Rc<Cell<u64>>);
impl ClockPort for TickingClock {
    fn now_rfc3339(&self) -> String {
        let s = self.0.get();
        format!("2026-12-19T12:{:02}:{:02}+08:00", s / 60, s % 60)
    }
}

#[test]
fn should_hold_the_remaining_cards_once_the_tick_budget_is_spent() {
    let seconds = Rc::new(Cell::new(0));
    let github = SlowGitHub {
        seconds: seconds.clone(),
        cost: 50,
        limits: Default::default(),
    };
    // A board conflict recomputes; the budget is not granted again.
    let mut write = RecordingBoardWrite {
        conflicts_left: 1,
        ..Default::default()
    };
    let mut state = MemoryState::default();
    let out = run_tick(
        &FakeBoard(numbered(1..=5)),
        &mut write,
        &TickingClock(seconds),
        &THRESH,
        &github,
        &mut state,
    );
    assert_eq!(*github.limits.borrow(), vec![(1, 30), (2, 30), (3, 20)]);
    assert!(out
        .degraded
        .as_deref()
        .is_some_and(|r| r.contains("time budget")));
    let listed: Vec<&str> = out.skipped.iter().map(|i| i.card_id.as_str()).collect();
    assert_eq!(listed, vec!["T-4", "T-5"]);
    assert!(write
        .lights
        .iter()
        .all(|(id, _)| id != "T-4" && id != "T-5"));
    assert!(state.degraded().unwrap().is_some());
}

#[test]
fn should_require_a_usable_tick_budget_in_the_config() {
    let pairs = json!({
        "in_progress": minutes(json!(120), json!(240)),
        "review_qa": minutes(json!(240), json!(720)),
    });
    let with = |budget: Option<Value>| {
        let mut v = json!({ "repo": REPO, "thresholds": pairs.clone() });
        if let Some(b) = budget {
            v["github_tick_budget_seconds"] = b;
        }
        v.to_string()
    };
    let d = TempDir::new();
    for bad in [
        None,
        Some(json!(0)),
        Some(json!(29)),
        Some(json!("120")),
        Some(json!(-1)),
    ] {
        let err = ConfigFile::load(&d.file("c.json", &with(bad.clone()))).expect_err("budget");
        assert!(
            err.to_string().contains("github_tick_budget_seconds"),
            "{bad:?}: {err}"
        );
    }
    let c = ConfigFile::load(&d.file("c.json", &with(Some(json!(30))))).expect("lowest");
    assert_eq!(c.github_budget_seconds(), 30);
}

#[test]
fn should_fail_the_tick_on_an_unusable_budget_from_the_port() {
    struct Short;
    impl ThresholdConfigPort for Short {
        fn thresholds(&self, status: CardStatus) -> Thresholds {
            THRESH.thresholds(status)
        }
        fn github_budget_seconds(&self) -> u64 {
            29
        }
    }
    let github = StubGitHub::default();
    let mut w = RecordingBoardWrite::default();
    let out = run_tick(
        &FakeBoard(numbered(1..=1)),
        &mut w,
        &FakeClock,
        &Short,
        &github,
        &mut MemoryState::default(),
    );
    assert!(
        matches!(&out.failure, Some(PortError::Rejected(m)) if m.contains("budget")),
        "{out:?}"
    );
    assert!(w.lights.is_empty() && github.queries().is_empty());
}
