//! T08 (PD-ALERT-CONVERGE-01): one stall is written once, however many ticks see it.
//! Only temporary files are written; the real docs/board.json is never touched.
use eluslot_alert_monitor::adapters::boardjson::BoardJsonFile;
use eluslot_alert_monitor::adapters::github::{FakeGitHub, FakeScenario};
use eluslot_alert_monitor::adapters::state::StateFile;
use eluslot_alert_monitor::adapters::tick_scheduled::ScheduledTick;
use eluslot_alert_monitor::app::run_tick::TickOutcome;
use eluslot_alert_monitor::core::rules::converge::{converge, Convergence};
use eluslot_alert_monitor::core::snapshot::{CardStatus, Thresholds};
use eluslot_alert_monitor::core::verdict::{Light, Verdict};
use eluslot_alert_monitor::ports::*;
use serde_json::{json, Value};
use std::cell::Cell;
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Last real progress of every card; with 120/240 min Yellow is due 12:00, Red 14:00.
const PROGRESS: &str = "2026-12-19T10:00:00+08:00";
const YELLOW_DUE: &str = "2026-12-19T12:00:00+08:00";
const RED_DUE: &str = "2026-12-19T14:00:00+08:00";
const LATER: [&str; 3] = [
    "2026-12-19T14:05:00+08:00",
    "2026-12-19T19:00:00+08:00",
    "2026-12-23T09:00:00+08:00",
];
const REPO: &str = "owner/name";

struct FixedClock(&'static str);
impl ClockPort for FixedClock {
    fn now_rfc3339(&self) -> String {
        self.0.into()
    }
}

struct Limits;
impl ThresholdConfigPort for Limits {
    fn thresholds(&self, _: CardStatus) -> Thresholds {
        Thresholds {
            warn_minutes: 120,
            severe_minutes: 240,
        }
    }
    fn github_budget_seconds(&self) -> u64 {
        120
    }
}

/// The board, with someone else's edit landing after the n-th read.
struct Meddler<'a> {
    inner: BoardJsonFile,
    reads: Cell<usize>,
    after_read: &'a dyn Fn(usize),
}
impl BoardReadPort for Meddler<'_> {
    fn cards(&self) -> Result<Vec<CardView>, PortError> {
        let cards = self.inner.cards()?;
        self.reads.set(self.reads.get() + 1);
        (self.after_read)(self.reads.get());
        Ok(cards)
    }
}

/// A board and a monitor state file in a directory of their own.
struct Bench(PathBuf);
impl Drop for Bench {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Bench {
    fn new(cards: Vec<Value>) -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "alert-converge-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir_all(&dir).unwrap();
        let board = json!({ "version": 1, "project": "p", "updatedAt": PROGRESS, "items": cards });
        let bench = Self(dir);
        bench.write(&serde_json::to_string_pretty(&board).unwrap());
        bench
    }
    fn state(&self) -> PathBuf {
        self.0.join("state.json")
    }
    fn text(&self) -> String {
        fs::read_to_string(self.0.join("board.json")).unwrap()
    }
    fn write(&self, text: &str) {
        fs::write(self.0.join("board.json"), text).unwrap();
    }
    fn card(&self) -> Value {
        serde_json::from_str::<Value>(&self.text()).unwrap()["items"][0].clone()
    }
    /// One launch of the monitor: nothing in memory survives from the tick before.
    fn tick(&self, now: &'static str, github: &FakeGitHub) -> TickOutcome {
        self.meddled_tick(now, github, &|_| {})
    }
    fn meddled_tick(
        &self,
        now: &'static str,
        github: &FakeGitHub,
        after_read: &dyn Fn(usize),
    ) -> TickOutcome {
        let clock = FixedClock(now);
        let inner = BoardJsonFile::new(self.0.join("board.json"), Rc::new(FixedClock(now)));
        let mut write = inner.clone();
        let read = Meddler {
            inner,
            reads: Cell::new(0),
            after_read,
        };
        let mut state = StateFile::new(self.state());
        let out = ScheduledTick::new()
            .run(&read, &mut write, &clock, &Limits, github, &mut state)
            .unwrap();
        assert!(out.is_success(), "{out:?}");
        out
    }
}

fn card(id: &str, light: &str) -> Value {
    json!({
        "id": id, "level": "Task", "title": "t", "status": "In Progress", "light": light,
        "createdAt": "2026-12-01T00:00:00+08:00", "updatedAt": PROGRESS,
        "prUrl": format!("https://github.com/{REPO}/pull/5")
    })
}

fn github(ci: FakeScenario) -> FakeGitHub {
    let mut g = FakeGitHub::new().with_repo(REPO);
    g.set_pr(5, ci);
    g
}

fn count(card: &Value, key: &str) -> usize {
    card[key].as_array().map_or(0, Vec::len)
}

fn judged(out: &TickOutcome) -> Vec<(&str, Light)> {
    out.verdicts
        .verdicts
        .iter()
        .map(|v| match v {
            Verdict::SetLight { card_id, light, .. } => (card_id.as_str(), *light),
        })
        .collect()
}

/// What may happen to the monitor's own state between two ticks.
fn state_accidents() -> [fn(&Bench); 3] {
    [
        |_| {},
        |b| fs::remove_file(b.state()).unwrap(),
        |b| fs::write(b.state(), "{ half").unwrap(),
    ]
}

#[test]
fn s_alert_02_6_persisting_stall_noted_once() {
    for (ci, light) in [
        (FakeScenario::None, "Red"),
        (FakeScenario::Running, "Yellow"),
    ] {
        for accident in state_accidents() {
            let b = Bench::new(vec![card("T-1", "Green")]);
            let gh = github(ci);
            b.tick(RED_DUE, &gh);
            let c = b.card();
            assert_eq!(c["light"], light);
            assert_eq!((count(&c, "notes"), count(&c, "history")), (1, 1));
            let settled = b.text();
            for now in LATER {
                accident(&b);
                b.tick(now, &gh);
                assert_eq!(b.text(), settled, "{light} rewritten at {now}");
            }
        }
    }
}

#[test]
fn s_alert_02_7_cross_level_single_new_note() {
    for accident in state_accidents() {
        let b = Bench::new(vec![card("T-1", "Green")]);
        let gh = github(FakeScenario::None);
        b.tick(YELLOW_DUE, &gh);
        let yellow = b.card();
        assert_eq!(yellow["light"], "Yellow");
        accident(&b);
        b.tick(RED_DUE, &gh);
        let red = b.card();
        assert_eq!(red["light"], "Red");
        assert_eq!((count(&red, "notes"), count(&red, "history")), (2, 2));
        assert_eq!(red["notes"][0], yellow["notes"][0]);
        assert_eq!(red["history"][0], yellow["history"][0]);
        assert_eq!(red["notes"][1]["by"], "monitor");
        let entry = &red["history"][1];
        assert_eq!(
            (&entry["from"], &entry["to"], &entry["by"]),
            (&json!("Yellow"), &json!("Red"), &json!("monitor"))
        );
        let settled = b.text();
        for now in LATER {
            accident(&b);
            b.tick(now, &gh);
            assert_eq!(b.text(), settled, "rewritten at {now}");
        }
    }
}

#[test]
fn should_note_a_flapping_signal_once_and_stay_red() {
    let b = Bench::new(vec![card("T-1", "Green")]);
    b.tick(RED_DUE, &github(FakeScenario::None));
    let settled = b.text();
    for ci in [
        FakeScenario::Running,
        FakeScenario::None,
        FakeScenario::Unavailable,
    ] {
        b.tick(LATER[0], &github(ci));
        assert_eq!(b.text(), settled, "{ci:?}");
    }
}

#[test]
fn should_add_one_note_when_a_board_conflict_forces_a_recompute() {
    let b = Bench::new(vec![card("T-1", "Green")]);
    let gh = github(FakeScenario::None);
    b.tick(YELLOW_DUE, &gh);
    let theirs = b.text().replace("\"t\"", "\"their edit\"");
    b.meddled_tick(RED_DUE, &gh, &|n| {
        if n == 1 {
            b.write(&theirs);
        }
    });
    let c = b.card();
    assert_eq!(
        (&c["title"], &c["light"]),
        (&json!("their edit"), &json!("Red"))
    );
    assert_eq!((count(&c, "notes"), count(&c, "history")), (2, 2));
}

#[test]
fn should_add_nothing_when_another_monitor_wrote_the_same_crossing_first() {
    let gh = github(FakeScenario::None);
    let b = Bench::new(vec![card("T-1", "Green")]);
    b.tick(YELLOW_DUE, &gh);
    let yellow = b.text();
    b.tick(RED_DUE, &gh);
    let theirs = b.text();
    b.write(&yellow);
    let out = b.meddled_tick(RED_DUE, &gh, &|n| {
        if n == 1 {
            b.write(&theirs);
        }
    });
    assert_eq!(b.text(), theirs);
    // The first pass's verdict is void: by now the card was already Red.
    assert_eq!(judged(&out), vec![]);
}

/// `converge` is the only place that decides whether a verdict writes.
#[test]
fn should_write_exactly_when_converge_says_so() {
    for (text, light) in [
        ("Gray", None),
        ("Green", None),
        ("Blue", None),
        ("Yellow", Some(Light::Yellow)),
        ("Red", Some(Light::Red)),
    ] {
        for (ci, next) in [
            (FakeScenario::Running, Light::Yellow),
            (FakeScenario::None, Light::Red),
        ] {
            let b = Bench::new(vec![card("T-1", text)]);
            let before = b.text();
            b.tick(RED_DUE, &github(ci));
            let wrote = b.text() != before;
            let expected = converge(light, next) == Convergence::Write;
            assert_eq!(wrote, expected, "{text} -> {next:?}");
        }
    }
}

/// GitHub is not asked about a Red card, so the tick has no judgement of it to report.
#[test]
fn should_not_report_a_verdict_for_a_card_that_is_already_red() {
    let mut fresh_red = card("FRESH-RED", "Red");
    fresh_red["updatedAt"] = json!(RED_DUE);
    let mut warn_red = card("WARN-RED", "Red");
    warn_red["updatedAt"] = json!(YELLOW_DUE);
    let mut odd_red = card("ODD-RED", "Red");
    odd_red["updatedAt"] = json!("yesterday");
    let b = Bench::new(vec![
        card("RED", "Red"),
        fresh_red,
        warn_red,
        odd_red,
        card("STALE", "Green"),
    ]);
    let gh = github(FakeScenario::Running);
    let out = b.tick(RED_DUE, &gh);
    assert_eq!(judged(&out), vec![("STALE", Light::Yellow)]);
    assert_eq!(gh.queries(), vec![5]);
    // Its unreadable time is still reported.
    let skipped: Vec<&str> = out.skipped.iter().map(|i| i.card_id.as_str()).collect();
    assert_eq!(skipped, vec!["ODD-RED"]);

    let only_red = Bench::new(vec![card("RED", "Red")]);
    let gh = github(FakeScenario::Running);
    assert!(only_red.tick(RED_DUE, &gh).verdicts.is_empty());
    assert!(gh.queries().is_empty());
}
