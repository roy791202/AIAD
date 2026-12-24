//! T15 (PD-ALERT-BASELINE-01): main switch and baseline of the monitor.
//! Only temporary files are written; the real docs/board.json is never touched.
use eluslot_alert_monitor::adapters::baseline::{
    disable, enable, Baseline, Enabled, SinceBaseline,
};
use eluslot_alert_monitor::adapters::boardjson::BoardJsonFile;
use eluslot_alert_monitor::adapters::config::{read_switch, ConfigFile};
use eluslot_alert_monitor::adapters::github::{FakeGitHub, FakeScenario};
use eluslot_alert_monitor::adapters::state::MemoryState;
use eluslot_alert_monitor::adapters::tick_scheduled::ScheduledTick;
use eluslot_alert_monitor::app::run_tick::TickOutcome;
use eluslot_alert_monitor::ports::*;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

const T1: &str = "2027-01-05T09:00:00Z";
const T2: &str = "2027-01-06T09:00:00Z";
const T3: &str = "2027-01-07T09:00:00Z";
const REPO: &str = "owner/name";
const SECRET: &str = "ghp_SECRETTOKEN1234567890";
const NO_LONGER_FOLLOWED: &str = "no longer followed";

struct At(&'static str);
impl ClockPort for At {
    fn now_rfc3339(&self) -> String {
        self.0.to_string()
    }
}

/// A temporary project folder with a config, a board and room for a baseline.
struct Root(PathBuf);
impl Root {
    fn new(config: &str) -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "alert-baseline-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir_all(&dir).unwrap();
        let root = Self(dir);
        fs::write(root.config(), config).unwrap();
        root.write_board(vec![item("T-1", "2026-11-01T00:00:00Z", 1)]);
        root
    }
    fn config(&self) -> PathBuf {
        self.0.join("config.json")
    }
    fn baseline(&self) -> PathBuf {
        self.0.join("baseline.json")
    }
    fn board(&self) -> PathBuf {
        self.0.join("board.json")
    }
    fn write_board(&self, items: Vec<Value>) {
        let board = json!({ "version": 1, "project": "p", "updatedAt": T1, "items": items });
        fs::write(self.board(), serde_json::to_string_pretty(&board).unwrap()).unwrap();
    }
    fn enable(&self, at: &'static str) -> Result<Enabled, PortError> {
        enable(&self.config(), &self.baseline(), &At(at))
    }
    fn is_on(&self) -> bool {
        read_switch(&self.config()).expect("switch")
    }
    fn load(&self, at: &'static str) -> Result<Baseline, PortError> {
        Baseline::load(&self.baseline(), &At(at))
    }
    fn baseline_at(&self, now: &'static str) -> String {
        self.load(now).expect("baseline").enabled_at().to_string()
    }
    /// What a tick does: no usable baseline, no judging.
    fn tick(&self, now: &'static str, github: &FakeGitHub) -> Result<TickOutcome, PortError> {
        let baseline = self.load(now)?;
        let board = BoardJsonFile::new(self.board(), Rc::new(At(now)));
        let mut write = board.clone();
        ScheduledTick::new().run(
            &SinceBaseline::new(board, baseline),
            &mut write,
            &At(now),
            &ConfigFile::load(&self.config())?,
            github,
            &mut MemoryState::default(),
        )
    }
    /// Every file (and folder) here with its bytes.
    fn files(&self) -> Vec<(PathBuf, Option<Vec<u8>>)> {
        let mut all: Vec<_> = fs::read_dir(&self.0)
            .unwrap()
            .map(|e| e.unwrap().path())
            .map(|p| (p.clone(), fs::read(&p).ok()))
            .collect();
        all.sort();
        all
    }
}
impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn settings() -> Value {
    json!({
        "repo": REPO,
        "github_tick_budget_seconds": 120,
        "alert_monitor": { "enabled": false },
        "thresholds": {
            "in_progress": { "warn_minutes": 120, "severe_minutes": 240 },
            "review_qa": { "warn_minutes": 240, "severe_minutes": 720 }
        }
    })
}

/// `settings()` with `value` put at `path` (dot separated).
fn with(path: &str, value: Value) -> String {
    let mut v = settings();
    let pointer = format!("/{}", path.replace('.', "/"));
    let (parent, key) = pointer.rsplit_once('/').unwrap();
    v.pointer_mut(parent).unwrap()[key] = value;
    v.to_string()
}

fn without(path: &str) -> String {
    let mut v = settings();
    let pointer = format!("/{}", path.replace('.', "/"));
    let (parent, key) = pointer.rsplit_once('/').unwrap();
    let parent = v.pointer_mut(parent).unwrap().as_object_mut().unwrap();
    parent.remove(key).unwrap();
    v.to_string()
}

fn item(id: &str, updated: &str, pr: u64) -> Value {
    json!({
        "id": id, "level": "Task", "title": "t", "status": "In Progress", "light": "Green",
        "createdAt": "2026-10-01T00:00:00Z", "updatedAt": updated,
        "prUrl": format!("https://github.com/{REPO}/pull/{pr}")
    })
}

fn github(prs: std::ops::RangeInclusive<u64>) -> FakeGitHub {
    let mut g = FakeGitHub::new().with_repo(REPO);
    for n in prs {
        g.set_pr(n, FakeScenario::None);
    }
    g
}

fn card(path: &Path, index: usize) -> Value {
    let board: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    board["items"][index].clone()
}

// ---- 06-1: turning it on ----

#[test]
fn s_alert_06_1_enable_records_baseline_once() {
    let r = Root::new(&settings().to_string());
    let board = fs::read(r.board()).unwrap();
    assert!(!r.is_on());

    assert_eq!(r.enable(T1), Ok(Enabled::First));
    assert!(r.is_on());
    assert_eq!(r.baseline_at(T1), T1);
    let text: Value = serde_json::from_slice(&fs::read(r.baseline()).unwrap()).unwrap();
    assert_eq!(text, json!({ "enabledAt": T1 }));

    let before = r.files();
    assert_eq!(r.enable(T2), Ok(Enabled::Unchanged));
    assert_eq!(r.baseline_at(T2), T1);
    assert_eq!(r.files(), before, "turning it on twice writes nothing");

    let mut expected = settings();
    expected["alert_monitor"]["enabled"] = json!(true);
    let config: Value = serde_json::from_slice(&fs::read(r.config()).unwrap()).unwrap();
    assert_eq!(config, expected, "no other setting changed");
    assert_eq!(fs::read(r.board()).unwrap(), board);
}

/// Each step of `enable` failing in turn: never on without a usable baseline.
#[test]
fn s_alert_06_1_enable_interrupted_stays_off() {
    let temp = |name: &str| format!("{name}.{}.tmp", std::process::id());
    // A folder in the way makes writing or renaming that file fail.
    for (blocked, baseline_written) in [
        (temp("baseline.json"), false),
        ("baseline.json".to_string(), false),
        (temp("config.json"), true),
    ] {
        let r = Root::new(&settings().to_string());
        let config = fs::read(r.config()).unwrap();
        fs::create_dir_all(r.0.join(&blocked).join("x")).unwrap();
        r.enable(T1).expect_err(&blocked);
        assert!(!r.is_on(), "{blocked}");
        assert_eq!(fs::read(r.config()).unwrap(), config, "{blocked}");
        assert_eq!(r.load(T1).is_ok(), baseline_written, "{blocked}");
        // Once the obstacle is gone, a retry takes its own time, not the leftover.
        fs::remove_dir_all(r.0.join(&blocked)).unwrap();
        r.enable(T2).expect("retry");
        assert!(r.is_on());
        assert_eq!(r.baseline_at(T2), T2, "{blocked}");
        assert_eq!(r.files().len(), 3, "no temporary file left: {blocked}");
    }
}

/// On with a damaged baseline and the repair fails: still refused, not "fine".
#[test]
fn should_keep_refusing_when_replacing_an_unusable_baseline_fails() {
    let r = Root::new(&with("alert_monitor.enabled", json!(true)));
    fs::write(r.baseline(), "damaged").unwrap();
    let temp =
        r.0.join(format!("baseline.json.{}.tmp", std::process::id()));
    fs::create_dir_all(&temp).unwrap();
    r.enable(T1).expect_err("cannot write");
    assert_eq!(fs::read_to_string(r.baseline()).unwrap(), "damaged");
    let gh = github(1..=1);
    r.tick(T1, &gh).expect_err("no judging");
    assert!(gh.queries().is_empty());
}

#[test]
fn s_alert_06_1_enable_refuses_unusable_config() {
    for (text, named) in [
        (
            without("thresholds.review_qa.severe_minutes"),
            "review_qa.severe_minutes",
        ),
        (without("repo"), "repo"),
        (
            with("alert_monitor.enabled", json!("true")),
            "alert_monitor.enabled",
        ),
        (
            with("alert_monitor.mode", json!("observe")),
            "alert_monitor.mode",
        ),
        ("{".to_string(), "JSON"),
    ] {
        let r = Root::new(&text);
        let before = r.files();
        let err = r.enable(T1).expect_err(&text).to_string();
        assert!(err.contains(named), "{text}: {err}");
        assert_eq!(r.files(), before, "nothing written: {text}");
    }
}

#[test]
fn s_alert_06_1_reenable_takes_new_baseline_and_says_so() {
    let r = Root::new(&settings().to_string());
    let first = r.enable(T1).unwrap();
    assert!(!first.to_string().contains(NO_LONGER_FOLLOWED), "{first}");
    disable(&r.config()).unwrap();
    assert!(!r.is_on());
    assert_eq!(r.baseline_at(T2), T1, "turning off keeps the baseline");

    let again = r.enable(T3).unwrap();
    assert_eq!(again, Enabled::Again);
    assert!(again.to_string().contains(NO_LONGER_FOLLOWED), "{again}");
    assert!(r.is_on());
    assert_eq!(r.baseline_at(T3), T3);
}

#[test]
fn should_replace_an_unusable_baseline_when_the_owner_enables_again() {
    for damaged in [
        None,
        Some("{"),
        Some(r#"{"enabledAt":"2030-01-01T00:00:00Z"}"#),
    ] {
        let r = Root::new(&with("alert_monitor.enabled", json!(true)));
        if let Some(text) = damaged {
            fs::write(r.baseline(), text).unwrap();
        }
        let done = r.enable(T2).unwrap();
        assert_eq!(done, Enabled::BaselineReplaced, "{damaged:?}");
        assert!(done.to_string().contains(NO_LONGER_FOLLOWED), "{done}");
        assert_eq!(r.baseline_at(T2), T2);
    }
}

#[test]
fn should_refuse_to_enable_when_the_clock_is_unusable() {
    let r = Root::new(&settings().to_string());
    let before = r.files();
    r.enable("2027-01-05T09:00:00").expect_err("no offset");
    assert_eq!(r.files(), before);
}

// ---- the switch ----

#[test]
fn should_read_an_absent_switch_as_off_and_reject_anything_but_a_boolean() {
    let off = [
        "{}".to_string(),
        without("alert_monitor"),
        with("alert_monitor", json!({})),
        with("alert_monitor.enabled", json!(false)),
        // While off, nothing else is checked.
        json!({ "alert_monitor": { "enabled": false, "x": 1 }, "github_token": SECRET })
            .to_string(),
    ];
    for text in off {
        assert_eq!(read_switch(&Root::new(&text).config()), Ok(false), "{text}");
    }
    let on = with("alert_monitor.enabled", json!(true));
    assert_eq!(read_switch(&Root::new(&on).config()), Ok(true));

    let mut bad: Vec<String> = [
        json!("true"),
        json!(1),
        json!(null),
        json!([true]),
        json!({}),
    ]
    .into_iter()
    .map(|v| with("alert_monitor.enabled", v))
    .collect();
    bad.extend([json!(true), json!(null), json!([])].map(|v| with("alert_monitor", v)));
    // Two answers to the same question are no answer.
    bad.push(r#"{"alert_monitor":{"enabled":false,"enabled":true}}"#.into());
    bad.push(r#"{"alert_monitor":{"enabled":false},"alert_monitor":{"enabled":true}}"#.into());
    for text in bad {
        let r = Root::new(&text);
        let err = read_switch(&r.config()).expect_err(&text).to_string();
        assert!(err.contains("alert_monitor"), "{text}: {err}");
        ConfigFile::load(&r.config()).expect_err(&text);
    }
    for text in ["", "[]", "true", "{"] {
        read_switch(&Root::new(text).config()).expect_err(text);
    }
    let r = Root::new("{}");
    let err = read_switch(&r.0.join("absent.json")).expect_err("missing file");
    assert!(err.to_string().contains("NotFound"), "{err}");
}

/// Only the switch changes: layout, order, line endings and BOM stay.
#[test]
fn should_edit_only_the_switch_in_the_config_text() {
    let rest =
        "\"thresholds\" : {\r\n\t\"review_qa\": {\"severe_minutes\":720,\"warn_minutes\":240},\r\n\
                \"in_progress\": {\"warn_minutes\":120,\"severe_minutes\":240}},\r\n\
                \"github_tick_budget_seconds\":120, \"repo\": \"o/enabled\"\r\n}\r\n";
    let text =
        |on: bool| format!("\u{feff}{{ \"alert_monitor\": {{\"\\u0065nabled\" :{on} }},{rest}");
    let r = Root::new(&text(false));
    r.enable(T1).unwrap();
    assert_eq!(fs::read_to_string(r.config()).unwrap(), text(true));
    disable(&r.config()).unwrap();
    assert_eq!(fs::read_to_string(r.config()).unwrap(), text(false));

    // Without the switch it is added; every other setting is kept.
    for text in [without("alert_monitor"), with("alert_monitor", json!({}))] {
        let r = Root::new(&text);
        r.enable(T1).unwrap();
        assert!(r.is_on(), "{text}");
        let config: Value = serde_json::from_slice(&fs::read(r.config()).unwrap()).unwrap();
        let mut expected = settings();
        expected["alert_monitor"]["enabled"] = json!(true);
        assert_eq!(config, expected);
    }
}

#[test]
fn should_turn_off_even_when_other_settings_are_unusable() {
    let mut v: Value = serde_json::from_str(&with("alert_monitor.enabled", json!(true))).unwrap();
    v["repo"] = json!(null);
    let r = Root::new(&v.to_string());
    disable(&r.config()).unwrap();
    assert!(!r.is_on());
    v["alert_monitor"]["enabled"] = json!(false);
    let config: Value = serde_json::from_slice(&fs::read(r.config()).unwrap()).unwrap();
    assert_eq!(config, v);
    let before = r.files();
    disable(&r.config()).unwrap();
    assert_eq!(r.files(), before);
}

#[test]
fn should_report_a_failed_disable_and_stay_usable() {
    let r = Root::new(&settings().to_string());
    r.enable(T1).unwrap();
    let temp = r.0.join(format!("config.json.{}.tmp", std::process::id()));
    fs::create_dir_all(&temp).unwrap();
    disable(&r.config()).expect_err("cannot write");
    assert!(r.is_on());
    assert_eq!(r.baseline_at(T2), T1);
}

// ---- unknown settings ----

#[test]
fn should_reject_an_unknown_setting_at_any_level_by_its_full_name() {
    for path in [
        "github_token",
        "Repo",
        "alert_monitor.mode",
        "alert_monitor.secret",
        "thresholds.in_qa",
        "thresholds.in_progress.token",
        "thresholds.review_qa.warn_minute",
    ] {
        for value in [json!(SECRET), json!({ "nested": SECRET }), json!([SECRET])] {
            let r = Root::new(&with(path, value));
            let before = r.files();
            let err = ConfigFile::load(&r.config()).expect_err(path);
            for shown in [err.to_string(), format!("{err:?}")] {
                assert!(shown.contains(path), "{path}: {shown}");
                assert!(!shown.contains(SECRET), "{shown}");
            }
            r.enable(T1).expect_err(path);
            assert_eq!(r.files(), before, "{path}");
        }
    }
    let twice = settings().to_string().replacen('{', r#"{"repo":"a/b","#, 1);
    let err = ConfigFile::load(&Root::new(&twice).config()).expect_err("repo twice");
    assert!(err.to_string().contains("repo"), "{err}");
}

#[test]
fn should_never_show_the_value_of_a_wrong_setting() {
    for path in [
        "repo",
        "github_tick_budget_seconds",
        "alert_monitor",
        "alert_monitor.enabled",
        "thresholds",
        "thresholds.in_progress",
        "thresholds.in_progress.warn_minutes",
    ] {
        for value in [json!(SECRET), json!({ "x": SECRET }), json!([SECRET])] {
            let r = Root::new(&with(path, value));
            let err = r.enable(T1).expect_err(path);
            assert!(!format!("{err} {err:?}").contains(SECRET), "{path}: {err}");
        }
    }
}

#[test]
fn should_ship_an_example_config_that_is_valid_and_off() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("alert-monitor.example.json");
    ConfigFile::load(&path).expect("example config");
    let text: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(text["alert_monitor"]["enabled"], json!(false));
    assert_eq!(read_switch(&path), Ok(false));
}

// ---- 06-2: only cards updated since the baseline ----

#[test]
fn s_alert_06_2_only_cards_since_baseline() {
    let rows = [
        ("2026-11-01T00:00:00Z", false),
        ("2027-01-05T08:59:59Z", false),
        ("2027-01-05T09:00:00Z", true),
        ("2027-01-05T17:00:00+08:00", true),
        ("2027-01-05T09:00:01Z", true),
    ];
    let r = Root::new(&settings().to_string());
    let items = rows.iter().zip(1..);
    r.write_board(
        items
            .map(|((at, _), n)| item(&format!("T-{n}"), at, n))
            .collect(),
    );
    let before: Vec<Value> = (0..rows.len()).map(|i| card(&r.board(), i)).collect();
    r.enable(T1).unwrap();
    let gh = github(1..=5);
    let out = r.tick(T2, &gh).unwrap();
    assert!(out.is_success() && out.skipped.is_empty(), "{out:?}");
    for (i, (at, judged)) in rows.iter().enumerate() {
        let after = card(&r.board(), i);
        if *judged {
            assert_eq!(after["light"], "Red", "{at}");
        } else {
            assert_eq!(after, before[i], "{at}");
        }
    }
    assert_eq!(gh.queries(), vec![3, 4, 5]);
}

#[test]
fn s_alert_06_2_monitor_own_write_is_not_an_update() {
    let written = "2027-01-05T10:00:00Z"; // after the baseline
    let own = |progress: &str, pr: u64| {
        let mut v = item(&format!("T-{pr}"), written, pr);
        v["light"] = json!("Yellow");
        v["lightReason"] = json!("stalled");
        v["history"] = json!([{ "at": written, "from": "In Progress", "to": "In Progress",
            "by": "monitor", "note": format!("light; progress-at={progress}") }]);
        v
    };
    let r = Root::new(&settings().to_string());
    r.write_board(vec![
        own("2027-01-05T08:00:00Z", 1),
        own("2027-01-05T09:30:00Z", 2),
    ]);
    let before = card(&r.board(), 0);
    r.enable(T1).unwrap();
    let gh = github(1..=2);
    r.tick(T2, &gh).unwrap();
    assert_eq!(card(&r.board(), 0), before);
    assert_eq!(
        card(&r.board(), 1)["light"],
        "Red",
        "real progress since then"
    );
    assert_eq!(gh.queries(), vec![2]);
}

#[test]
fn s_alert_06_2_unreadable_updated_at_is_skipped() {
    let r = Root::new(&settings().to_string());
    r.write_board(vec![
        item("T-1", "yesterday", 1),
        item("T-2", "2027-01-05T10:00:00", 2),
    ]);
    let before = fs::read(r.board()).unwrap();
    r.enable(T1).unwrap();
    let out = r.tick(T2, &github(1..=2)).unwrap();
    let skipped: Vec<_> = out.skipped.iter().map(|i| i.card_id.as_str()).collect();
    assert_eq!(skipped, ["T-1", "T-2"]);
    assert_eq!(fs::read(r.board()).unwrap(), before);
}

#[test]
fn should_pass_on_a_board_that_cannot_be_read() {
    let r = Root::new(&settings().to_string());
    r.enable(T1).unwrap();
    fs::remove_file(r.board()).unwrap();
    let out = r.tick(T2, &github(1..=1)).unwrap();
    assert!(out.failure.is_some(), "{out:?}");
}

// ---- 06-3: no usable baseline, no judging ----

#[test]
fn s_alert_06_3_unusable_baseline_stops() {
    let at = |time: &str| Some(json!({ "enabledAt": time }).to_string());
    let rows = [
        (None, "missing"),
        (Some("{".to_string()), "not readable"),
        (Some(String::new()), "not readable"),
        (Some("null".to_string()), "not readable"),
        (Some("{}".to_string()), "not readable"),
        (Some(r#"{"enabledAt":5}"#.to_string()), "not readable"),
        // Two times are no time, however the second key is spelled.
        (
            Some(format!(r#"{{"enabledAt":"{T2}","enabledAt":"{T1}"}}"#)),
            "not readable",
        ),
        (
            Some(format!(r#"{{"\u0065nabledAt":"{T2}","enabledAt":"{T1}"}}"#)),
            "not readable",
        ),
        (at("soon"), "not a time with offset"),
        (at(""), "not a time with offset"),
        (at("2027-01-05T09:00:00"), "not a time with offset"),
        (at("2027-01-06T09:00:01Z"), "later than now"),
        (at("2027-01-06T09:00:00-00:01"), "later than now"),
    ];
    for (text, problem) in rows {
        let r = Root::new(&with("alert_monitor.enabled", json!(true)));
        if let Some(text) = &text {
            fs::write(r.baseline(), text).unwrap();
        }
        let before = r.files();
        let gh = github(1..=1);
        let err = r.tick(T2, &gh).expect_err(problem).to_string();
        assert!(
            err.contains("baseline") && err.contains(problem),
            "{text:?}: {err}"
        );
        assert!(gh.queries().is_empty());
        assert_eq!(r.files(), before, "{text:?}");
    }
    // A folder in its place is unreadable, not missing.
    let r = Root::new(&settings().to_string());
    fs::create_dir(r.baseline()).unwrap();
    let err = r.load(T2).expect_err("folder").to_string();
    assert!(err.contains("not readable"), "{err}");
    // Exactly now is not in the future.
    let r = Root::new(&settings().to_string());
    fs::write(r.baseline(), at(T2).unwrap()).unwrap();
    assert_eq!(r.baseline_at(T2), T2);
    r.load("not a time")
        .expect_err("cannot compare with an unusable clock");
}

#[test]
fn should_not_repeat_baseline_content_in_an_error() {
    for text in [
        json!({ "enabledAt": SECRET }).to_string(),
        json!({ "token": SECRET }).to_string(),
        SECRET.to_string(),
    ] {
        let r = Root::new(&settings().to_string());
        fs::write(r.baseline(), text).unwrap();
        let err = r.load(T2).expect_err("damaged");
        assert!(!format!("{err} {err:?}").contains(SECRET), "{err}");
    }
}
