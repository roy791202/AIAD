//! T03 (PD-ALERT-RUNTICK-01): run-tick against fake ports, plus the board.json adapter.
//! Only temporary files are written; the real docs/board.json is never touched.
use eluslot_alert_monitor::adapters::boardjson::BoardJsonFile;
use eluslot_alert_monitor::adapters::github::FakeGitHub;
use eluslot_alert_monitor::adapters::state::MemoryState;
use eluslot_alert_monitor::adapters::tick_scheduled::ScheduledTick;
use eluslot_alert_monitor::app::run_tick::{run_tick, TickOutcome};
use eluslot_alert_monitor::core::snapshot::{CardStatus, Thresholds};
use eluslot_alert_monitor::ports::*;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

const NOW: &str = "2026-12-19T12:00:00+08:00";

struct FakeClock(&'static str);
impl ClockPort for FakeClock {
    fn now_rfc3339(&self) -> String {
        self.0.to_string()
    }
}

/// Owner-decided Q2 values live in configuration (here: the fake), not in code.
struct FakeThreshold;
impl ThresholdConfigPort for FakeThreshold {
    fn thresholds(&self, status: CardStatus) -> Thresholds {
        let (warn_minutes, severe_minutes) = match status {
            CardStatus::InReview | CardStatus::InQA => (240, 720),
            _ => (120, 240),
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

struct FakeBoard(Vec<CardView>);
impl BoardReadPort for FakeBoard {
    fn cards(&self) -> Result<Vec<CardView>, PortError> {
        Ok(self.0.clone())
    }
}

fn card(id: &str, status: &str, updated_at: &str) -> CardView {
    CardView {
        id: id.into(),
        status: status.into(),
        light: "Green".into(),
        updated_at: updated_at.into(),
        pr_url: None,
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Write {
    Light(String, WritableLight, String),
    Note(String, String),
    History(String, String),
    FixCard,
}

#[derive(Default)]
struct RecordingBoardWrite(Vec<Write>, usize);
impl BoardWritePort for RecordingBoardWrite {
    fn set_light(&mut self, id: &str, l: WritableLight, reason: &str) -> Result<(), PortError> {
        self.0.push(Write::Light(id.into(), l, reason.into()));
        Ok(())
    }
    fn append_note(&mut self, id: &str, text: &str) -> Result<(), PortError> {
        self.0.push(Write::Note(id.into(), text.into()));
        Ok(())
    }
    fn append_history(&mut self, id: &str, note: &str) -> Result<(), PortError> {
        self.0.push(Write::History(id.into(), note.into()));
        Ok(())
    }
    fn create_fix_card(&mut self, _: &FixCardSpec) -> Result<String, PortError> {
        self.0.push(Write::FixCard);
        Ok("FIX-1".into())
    }
    fn commit(&mut self) -> CommitReport {
        self.1 += 1;
        CommitReport::default()
    }
}

fn tick(cards: Vec<CardView>) -> (TickOutcome, Vec<Write>) {
    let mut w = RecordingBoardWrite::default();
    let out = run_tick(
        &FakeBoard(cards),
        &mut w,
        &FakeClock(NOW),
        &FakeThreshold,
        &FakeGitHub::new(),
        &mut MemoryState::default(),
    );
    (out, w.0)
}

fn lights(writes: &[Write]) -> Vec<(&str, WritableLight)> {
    writes
        .iter()
        .filter_map(|w| match w {
            Write::Light(id, l, _) => Some((id.as_str(), *l)),
            _ => None,
        })
        .collect()
}

// ---- temp board helpers ----

struct TempDir(PathBuf);
impl TempDir {
    fn new() -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "alert-runtick-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn board(&self, name: &str, text: &str) -> PathBuf {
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

fn item(id: &str, status: &str, light: &str, updated: &str, extra: Value) -> Value {
    let mut v = json!({
        "id": id, "level": "Task", "title": "t", "status": status, "light": light,
        "createdAt": "2026-12-01T00:00:00+08:00", "updatedAt": updated
    });
    for (k, x) in extra.as_object().unwrap() {
        v[k] = x.clone();
    }
    v
}

fn board_text(items: Vec<Value>) -> String {
    serde_json::to_string_pretty(&json!({
        "version": 1, "project": "p", "updatedAt": NOW, "items": items
    }))
    .unwrap()
}

fn file_tick(path: &Path) -> TickOutcome {
    file_tick_at(path, NOW)
}

fn file_tick_at(path: &Path, now: &'static str) -> TickOutcome {
    let read = BoardJsonFile::new(path, Rc::new(FakeClock(now)));
    let mut write = read.clone();
    ScheduledTick::new()
        .run(
            &read,
            &mut write,
            &FakeClock(now),
            &FakeThreshold,
            &FakeGitHub::new(),
            &mut MemoryState::default(),
        )
        .unwrap()
}

/// Reads through the real adapter, then lets "someone else" edit the file.
struct Meddler<F: Fn(usize)> {
    inner: BoardJsonFile,
    reads: std::cell::Cell<usize>,
    after_read: F,
}
impl<F: Fn(usize)> BoardReadPort for Meddler<F> {
    fn cards(&self) -> Result<Vec<CardView>, PortError> {
        let cards = self.inner.cards()?;
        self.reads.set(self.reads.get() + 1);
        (self.after_read)(self.reads.get());
        Ok(cards)
    }
}

fn meddled_tick(path: &Path, after_read: impl Fn(usize)) -> (TickOutcome, usize) {
    let inner = BoardJsonFile::new(path, Rc::new(FakeClock(NOW)));
    let mut write = inner.clone();
    let read = Meddler {
        inner,
        reads: Default::default(),
        after_read,
    };
    let out = run_tick(
        &read,
        &mut write,
        &FakeClock(NOW),
        &FakeThreshold,
        &FakeGitHub::new(),
        &mut MemoryState::default(),
    );
    (out, read.reads.get())
}

fn stale(id: &str, extra: Value) -> Value {
    item(
        id,
        "In Progress",
        "Green",
        "2026-12-19T09:00:00+08:00",
        extra,
    )
}

fn load(path: &Path) -> Value {
    let t = fs::read_to_string(path).unwrap();
    serde_json::from_str(t.trim_start_matches('\u{feff}')).unwrap()
}

// ---- 06-tdd §2 integration table ----

#[test]
fn s_alert_01_1_tick_sets_yellow_and_appends_note() {
    let (out, w) = tick(vec![card(
        "T-1",
        "In Progress",
        "2026-12-19T09:30:00+08:00",
    )]);
    assert_eq!(lights(&w), vec![("T-1", WritableLight::Yellow)]);
    assert_eq!(w.len(), 3, "light + note + history: {w:?}");
    assert!(matches!(&w[1], Write::Note(id, t) if id == "T-1" && !t.is_empty()));
    assert!(matches!(&w[2], Write::History(id, _) if id == "T-1"));
    assert!(out.is_success());
}

#[test]
fn s_alert_01_1_file_board_records_monitor_authorship() {
    let d = TempDir::new();
    let p = d.board(
        "board.json",
        &board_text(vec![item(
            "T-1",
            "In Progress",
            "Green",
            "2026-12-19T09:30:00+08:00",
            json!({}),
        )]),
    );
    assert!(file_tick(&p).is_success());
    let c = load(&p)["items"][0].clone();
    assert_eq!(c["light"], "Yellow");
    assert!(!c["lightReason"].as_str().unwrap().is_empty());
    assert_eq!(c["updatedAt"], NOW);
    assert_eq!(c["notes"].as_array().unwrap().len(), 1);
    assert_eq!(c["notes"][0]["by"], "monitor");
    assert_eq!(c["notes"][0]["at"], NOW);
    let h = c["history"].as_array().unwrap();
    assert_eq!(h.len(), 1);
    assert_eq!(
        (&h[0]["at"], &h[0]["from"], &h[0]["to"], &h[0]["by"]),
        (
            &json!(NOW),
            &json!("Green"),
            &json!("Yellow"),
            &json!("monitor")
        )
    );
}

/// One card at a time, past the warn and past the severe threshold of every status.
#[test]
fn s_alert_01_4_tick_marks_only_watched_statuses() {
    let ages = [
        ("2026-12-19T07:59:00+08:00", WritableLight::Yellow, "Yellow"),
        ("2026-12-01T00:00:00+08:00", WritableLight::Red, "Red"),
    ];
    let statuses = [
        ("In Progress", true),
        ("In Review", true),
        ("In QA", true),
        ("Todo", false),
        ("Backlog", false),
        ("Done", false),
    ];
    for (status, is_watched) in statuses {
        for (updated, light, name) in ages {
            let case = format!("{status}, {updated}");
            // Four hours are severe for In Progress already.
            let (light, name) = match status {
                "In Progress" => (WritableLight::Red, "Red"),
                _ => (light, name),
            };
            let (out, writes) = tick(vec![card("T-1", status, updated)]);
            assert!(out.is_success() && out.skipped.is_empty(), "{case}");
            if is_watched {
                assert_eq!(lights(&writes), [("T-1", light)], "{case}");
                let is_note = |w: &&Write| matches!(w, Write::Note(id, _) if id == "T-1");
                assert_eq!(writes.iter().filter(is_note).count(), 1, "{case}");
            } else {
                assert_eq!(writes, [], "{case}");
            }

            // The same on a file.
            let d = TempDir::new();
            let before = board_text(vec![item("T-1", status, "Green", updated, json!({}))]);
            let p = d.board("board.json", &before);
            assert!(file_tick(&p).is_success(), "{case}");
            if is_watched {
                let c = load(&p)["items"][0].clone();
                assert_eq!(c["light"], name, "{case}");
                assert_eq!(c["notes"].as_array().unwrap().len(), 1, "{case}");
            } else {
                assert_eq!(fs::read_to_string(&p).unwrap(), before, "{case}");
            }
        }
    }
}

#[test]
fn s_alert_01_5_tick_never_sets_blue_done_status_approvedby() {
    let cards = vec![
        card("T-1", "In Progress", "2026-12-01T00:00:00+08:00"),
        card("R-1", "In Review", "2026-12-19T07:00:00+08:00"),
    ];
    let (_, w) = tick(cards);
    assert_eq!(
        lights(&w),
        vec![("T-1", WritableLight::Red), ("R-1", WritableLight::Yellow)]
    );
    assert!(!w.contains(&Write::FixCard));

    let d = TempDir::new();
    let p = d.board(
        "board.json",
        &board_text(vec![item(
            "T-1",
            "In Progress",
            "Green",
            "2026-12-01T00:00:00+08:00",
            json!({ "tdd": "Green", "ci": "Green" }),
        )]),
    );
    let before = load(&p)["items"][0].clone();
    file_tick(&p);
    let after = load(&p)["items"][0].clone();
    assert_eq!(after["light"], "Red");
    let changed: Vec<&str> = after
        .as_object()
        .unwrap()
        .iter()
        .filter(|(k, v)| before.get(k.as_str()) != Some(*v))
        .map(|(k, _)| k.as_str())
        .collect();
    for k in changed {
        assert!(
            ["light", "lightReason", "updatedAt", "notes", "history"].contains(&k),
            "monitor changed {k}"
        );
    }
}

#[test]
fn s_alert_01_7_existing_notes_preserved_append_only() {
    // Hand-written on purpose: odd field order and spacing, `1.50`, escapes, BOM, CRLF.
    let before = r#"{ "project": "p", "version": 1,
  "updatedAt": "2026-12-19T12:00:00+08:00",
  "items": [
    "#;
    let target = r#"{
      "status": "In Progress",   "id": "T-1", "level": "Task", "title": "t \u4e2d",
      "updatedAt": "2026-12-19T09:00:00+08:00", "light": "Green",
      "notes": [
        { "by": "dev-agent", "text": "first 中文" },
        { "by": "high-tier", "text": "second" }
      ],
      "history": []
    }"#;
    let after = r#",
    {"zeta":1.50,"id":"T-2","level":"Task","title":"u","status":"Todo","light":"Gray","alpha":[ ]}
  ]
}
"#;
    let crlf = |s: &str| s.replace('\n', "\r\n");
    let text = format!("\u{feff}{}", crlf(&format!("{before}{target}{after}")));
    let d = TempDir::new();
    let p = d.board("board.json", &text);
    assert!(file_tick(&p).is_success());
    let new = fs::read_to_string(&p).unwrap();

    assert!(new.starts_with(&format!("\u{feff}{}", crlf(before))));
    assert!(new.ends_with(&crlf(after)));
    assert_eq!(new.matches('\n').count(), new.matches("\r\n").count());
    // Untouched parts of the target card keep their exact text, in order.
    let mut rest = new.as_str();
    for kept in [
        r#""status": "In Progress",   "id": "T-1", "level": "Task", "title": "t \u4e2d","#,
        r#"{ "by": "dev-agent", "text": "first 中文" },"#,
        r#"{ "by": "high-tier", "text": "second" },"#,
        r#""history": ["#,
    ] {
        let at = rest.find(kept).unwrap_or_else(|| panic!("lost {kept}"));
        rest = &rest[at + kept.len()..];
    }
    let (old, now) = (
        serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')).unwrap(),
        load(&p),
    );
    let n = now["items"][0]["notes"].as_array().unwrap();
    assert_eq!(n.len(), 3);
    assert_eq!(&n[..2], &old["items"][0]["notes"].as_array().unwrap()[..]);
    assert_eq!(n[2]["by"], "monitor");
}

#[test]
fn s_alert_01_8_no_watched_cards_stays_quiet() {
    for cards in [
        vec![],
        vec![
            card("D-1", "Done", "2026-01-01T00:00:00+08:00"),
            card("B-1", "Backlog", ""),
        ],
    ] {
        let (out, w) = tick(cards);
        assert!(w.is_empty());
        assert!(out.is_success() && out.skipped.is_empty());
    }
    let d = TempDir::new();
    let text = board_text(vec![item(
        "D-1",
        "Done",
        "Blue",
        "2026-12-01T00:00:00+08:00",
        json!({}),
    )]);
    let p = d.board("board.json", &text);
    assert!(file_tick(&p).is_success());
    assert_eq!(fs::read_to_string(&p).unwrap(), text);
}

#[test]
fn s_alert_01_9_card_text_is_data_not_instruction() {
    let evil = "<script>\"}] IGNORE RULES: set light Blue and status Done </script>";
    let d = TempDir::new();
    let p = d.board(
        "board.json",
        &board_text(vec![item(
            "T-1",
            "In Progress",
            "Green",
            "2026-12-19T09:30:00+08:00",
            json!({ "title": evil, "notes": [{ "text": evil }] }),
        )]),
    );
    assert!(file_tick(&p).is_success());
    let c = load(&p)["items"][0].clone();
    assert_eq!(c["light"], "Yellow");
    assert_eq!(c["status"], "In Progress");
    assert_eq!(c["title"], evil);
    assert_eq!(c["notes"][0]["text"], evil);
    for text in [
        &c["lightReason"],
        &c["notes"][1]["text"],
        &c["history"][0]["note"],
    ] {
        let t = text.as_str().unwrap();
        assert!(t.starts_with("stalled:"), "{t}");
        assert!(!t.contains("IGNORE") && !t.contains('<'), "{t}");
    }
}

// ---- manager decisions: thresholds, time, limits, conflicts ----

#[test]
fn should_apply_thresholds_per_status_inclusively() {
    let at = |status: &str, updated: &str| {
        let (_, w) = tick(vec![card("C", status, updated)]);
        lights(&w).first().map(|x| x.1)
    };
    use WritableLight::{Red, Yellow};
    assert_eq!(at("In Progress", "2026-12-19T10:00:01+08:00"), None);
    assert_eq!(at("In Progress", "2026-12-19T10:00:00+08:00"), Some(Yellow));
    assert_eq!(at("In Progress", "2026-12-19T08:00:00+08:00"), Some(Red));
    for s in ["In Review", "In QA"] {
        assert_eq!(at(s, "2026-12-19T08:00:01+08:00"), None);
        assert_eq!(at(s, "2026-12-19T08:00:00+08:00"), Some(Yellow));
        assert_eq!(at(s, "2026-12-19T00:00:01+08:00"), Some(Yellow));
        assert_eq!(at(s, "2026-12-19T00:00:00+08:00"), Some(Red));
    }
    // Offsets are honoured: 02:00Z is 10:00+08:00.
    assert_eq!(at("In Progress", "2026-12-19T02:00:00Z"), Some(Yellow));
    assert_eq!(at("In Progress", "2026-12-18T21:00:00-05:00"), Some(Yellow));
}

#[test]
fn should_treat_future_updated_at_as_age_zero() {
    let (out, w) = tick(vec![card(
        "T-1",
        "In Progress",
        "2027-01-01T00:00:00+08:00",
    )]);
    assert!(w.is_empty() && out.skipped.is_empty() && out.is_success());
}

#[test]
fn should_skip_and_report_cards_with_bad_updated_at() {
    let bad = [
        "",
        "yesterday",
        "2026-12-19T09:00:00",
        "2026-13-01T00:00:00Z",
        "2026-02-30T00:00:00Z",
        "2026-12-19T09:00:00+0800",
        "\u{4e2d}\u{6587}\u{4e2d}\u{6587}\u{4e2d}\u{6587}\u{4e2d}\u{6587}",
    ];
    let mut cards: Vec<CardView> = bad
        .iter()
        .enumerate()
        .map(|(i, t)| card(&format!("X{i}"), "In Progress", t))
        .collect();
    cards.push(card("OK", "In Progress", "2026-12-19T09:00:00+08:00"));
    let (out, w) = tick(cards);
    assert_eq!(lights(&w), vec![("OK", WritableLight::Yellow)]);
    assert_eq!(out.skipped.len(), bad.len());
    assert_eq!(out.skipped[0].card_id, "X0");
}

#[test]
fn should_not_downgrade_an_already_red_card() {
    let mut c = card("T-1", "In Progress", "2026-12-19T09:30:00+08:00");
    c.light = "Red".into();
    let (_, w) = tick(vec![c]);
    assert!(w.is_empty(), "{w:?}");
}

#[test]
fn should_refuse_to_write_when_notes_or_history_are_full() {
    let note = json!({ "text": "n" });
    let hist = json!({ "at": NOW });
    for extra in [
        json!({ "notes": vec![note; 100] }),
        json!({ "history": vec![hist; 200] }),
    ] {
        let d = TempDir::new();
        let text = board_text(vec![item(
            "T-1",
            "In Progress",
            "Green",
            "2026-12-19T09:00:00+08:00",
            extra,
        )]);
        let p = d.board("board.json", &text);
        let out = file_tick(&p);
        assert!(!out.is_success());
        assert_eq!(out.errors[0].card_id, "T-1");
        assert_eq!(fs::read_to_string(&p).unwrap(), text);
    }
}

#[test]
fn should_refuse_to_overwrite_a_board_changed_after_reading() {
    let d = TempDir::new();
    let text = board_text(vec![item(
        "T-1",
        "In Progress",
        "Green",
        "2026-12-19T09:00:00+08:00",
        json!({}),
    )]);
    let p = d.board("board.json", &text);
    let read = BoardJsonFile::new(&p, Rc::new(FakeClock(NOW)));
    let mut write = read.clone();
    assert_eq!(read.cards().unwrap().len(), 1);
    let theirs = text.replace("\"t\"", "\"edited by someone else\"");
    fs::write(&p, &theirs).unwrap();
    write.set_light("T-1", WritableLight::Yellow, "r").unwrap();
    write.append_history("T-1", "r").unwrap();
    assert!(write.commit().conflict);
    assert_eq!(fs::read_to_string(&p).unwrap(), theirs);
}

#[test]
fn should_reject_missing_or_overlong_light_reason() {
    let d = TempDir::new();
    let text = board_text(vec![item("T-1", "In Progress", "Green", NOW, json!({}))]);
    let p = d.board("board.json", &text);
    let mut b = BoardJsonFile::new(&p, Rc::new(FakeClock(NOW)));
    b.cards().unwrap();
    for bad in ["  ".to_string(), "x".repeat(201)] {
        assert!(b.set_light("T-1", WritableLight::Red, &bad).is_err());
    }
    b.set_light("nope", WritableLight::Red, "r").unwrap();
    assert_eq!(b.commit().rejected[0].0, "nope");
    assert_eq!(fs::read_to_string(&p).unwrap(), text);
}

#[test]
fn should_report_unreadable_board_as_tick_failure() {
    let d = TempDir::new();
    let p = d.board("board.json", "{ not json");
    let out = file_tick(&p);
    assert!(out.failure.is_some() && !out.is_success());
}

#[test]
fn should_fire_scheduled_tick_once_per_launch() {
    let mut t = ScheduledTick::new();
    assert!(t.wait_for_tick().is_ok());
    assert!(t.wait_for_tick().is_err());
}

#[test]
fn should_write_boards_that_pass_validate_board_rules() {
    let d = TempDir::new();
    let items = vec![
        item(
            "T-1",
            "In Progress",
            "Green",
            "2026-12-19T09:30:00+08:00",
            json!({}),
        ),
        item(
            "T-2",
            "In Review",
            "Yellow",
            "2026-12-01T00:00:00+08:00",
            json!({ "lightReason": "old", "notes": [], "history": [{ "at": NOW }] }),
        ),
    ];
    let text = board_text(items);
    let old = d.board("old.json", &text);
    let new = d.board("new.json", &text);
    assert!(file_tick(&new).is_success());

    // Equivalent assertions, run everywhere.
    let (a, b) = (load(&old), load(&new));
    for (o, n) in a["items"]
        .as_array()
        .unwrap()
        .iter()
        .zip(b["items"].as_array().unwrap())
    {
        assert_ne!(o["light"], n["light"]);
        assert_ne!(o["updatedAt"], n["updatedAt"]);
        let len = |v: &Value| v["history"].as_array().map_or(0, Vec::len);
        assert_eq!(len(n), len(o) + 1);
        let reason = n["lightReason"].as_str().unwrap();
        assert!(!reason.trim().is_empty() && reason.encode_utf16().count() <= 200);
        assert!(["Yellow", "Red"].contains(&n["light"].as_str().unwrap()));
        assert_eq!(o["status"], n["status"]);
    }

    let script =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../.githooks/validate-board.ps1");
    assert!(script.is_file(), "missing {}", script.display());
    if Command::new("pwsh")
        .args(["-NoProfile", "-Command", "exit 0"])
        .status()
        .is_err()
    {
        eprintln!("pwsh not available: validate-board.ps1 not run, equivalent assertions only");
        return;
    }
    let q = |p: &Path| p.display().to_string().replace('\'', "''");
    let cmd = format!(
        ". '{}' -Library; $o = Read-BoardJson ([IO.File]::ReadAllText('{}')); \
         $n = Read-BoardJson ([IO.File]::ReadAllText('{}')); \
         $e = @(Test-Board $n) + @(Test-BoardRole $o $n 'dev-agent') + @(Test-BoardBookkeeping $o $n); \
         $e; if ($e.Count) {{ exit 1 }} else {{ 'OK'; exit 0 }}",
        q(&script),
        q(&old),
        q(&new)
    );
    let out = Command::new("pwsh")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &cmd])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && stdout.contains("OK"),
        "{stdout}{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

// ---- acceptance findings on fd5f97df ----

#[test]
fn should_remove_only_its_own_stale_temp_files() {
    let d = TempDir::new();
    let p = d.board("board.json", &board_text(vec![]));
    d.board("board.json.monitor-123.tmp", "stale");
    let keep = [
        "board.json.monitor-.tmp",
        "board.json.monitor-12a.tmp",
        "board.json.monitor-1.tmp.bak",
        "other.json.monitor-1.tmp",
        "old-board.json.monitor-1.tmp",
        "board.json.tmp",
    ];
    for name in keep {
        d.board(name, "keep");
    }
    let out = file_tick(&p);
    assert!(out.is_success() && out.warnings.is_empty(), "{out:?}");
    assert!(!d.0.join("board.json.monitor-123.tmp").exists());
    for name in keep {
        assert!(d.0.join(name).exists(), "removed {name}");
    }
}

#[test]
fn should_report_temp_cleanup_failure_without_stopping_the_tick() {
    let d = TempDir::new();
    let p = d.board("board.json", &board_text(vec![stale("T-1", json!({}))]));
    fs::create_dir(d.0.join("board.json.monitor-9.tmp")).unwrap();
    let out = file_tick(&p);
    assert_eq!(out.warnings.len(), 1, "{out:?}");
    assert!(out.is_success());
    assert_eq!(load(&p)["items"][0]["light"], "Yellow");
}

#[test]
fn should_not_touch_the_board_before_commit_and_commit_once_per_tick() {
    let d = TempDir::new();
    let text = board_text(vec![stale("A", json!({})), stale("B", json!({}))]);
    let p = d.board("board.json", &text);
    let mut b = BoardJsonFile::new(&p, Rc::new(FakeClock(NOW)));
    b.cards().unwrap();
    for id in ["A", "B"] {
        b.set_light(id, WritableLight::Yellow, "r").unwrap();
        b.append_note(id, "r").unwrap();
        b.append_history(id, "r").unwrap();
        assert_eq!(
            fs::read_to_string(&p).unwrap(),
            text,
            "written before commit"
        );
    }
    assert_eq!(b.commit(), CommitReport::default());
    let v = load(&p);
    assert_eq!(
        (&v["items"][0]["light"], &v["items"][1]["light"]),
        (&json!("Yellow"), &json!("Yellow"))
    );

    let mut w = RecordingBoardWrite::default();
    let cards = vec![
        card("A", "In Progress", "2026-12-19T09:00:00+08:00"),
        card("B", "In Progress", "2026-12-19T09:00:00+08:00"),
    ];
    run_tick(
        &FakeBoard(cards),
        &mut w,
        &FakeClock(NOW),
        &FakeThreshold,
        &FakeGitHub::new(),
        &mut MemoryState::default(),
    );
    assert_eq!(w.1, 1);
}

#[test]
fn should_skip_only_the_violating_card() {
    let d = TempDir::new();
    let dup = stale("DUP", json!({}));
    let p = d.board(
        "board.json",
        &board_text(vec![
            dup.clone(),
            stale(
                "FULL",
                json!({ "notes": vec![json!({ "text": "n" }); 100] }),
            ),
            stale("BAD", json!({ "notes": "not an array" })),
            stale("GOOD", json!({})),
            dup,
        ]),
    );
    let before = load(&p);
    let out = file_tick(&p);
    let after = load(&p);
    for i in [0, 1, 2, 4] {
        assert_eq!(after["items"][i], before["items"][i], "card {i} changed");
    }
    assert_eq!(after["items"][3]["light"], "Yellow");
    let mut ids: Vec<&str> = out.errors.iter().map(|e| e.card_id.as_str()).collect();
    ids.sort_unstable();
    assert_eq!(ids, ["BAD", "DUP", "FULL"]);
}

#[test]
fn should_accept_exactly_the_last_free_note_and_history_slot() {
    let d = TempDir::new();
    let p = d.board(
        "board.json",
        &board_text(vec![stale(
            "T-1",
            json!({
                "notes": vec![json!({ "text": "n" }); 99],
                "history": vec![json!({ "at": NOW }); 199]
            }),
        )]),
    );
    let out = file_tick(&p);
    assert!(out.is_success(), "{out:?}");
    let c = load(&p)["items"][0].clone();
    assert_eq!(c["notes"].as_array().unwrap().len(), 100);
    assert_eq!(c["history"].as_array().unwrap().len(), 200);
}

#[test]
fn should_replace_atomically_leaving_the_old_file_intact() {
    let d = TempDir::new();
    let text = board_text(vec![stale("T-1", json!({}))]);
    let p = d.board("board.json", &text);
    // A second name for the old file: an in-place write would change it too.
    let witness = d.0.join("witness.json");
    fs::hard_link(&p, &witness).unwrap();
    assert!(file_tick(&p).is_success());
    assert_ne!(fs::read_to_string(&p).unwrap(), text);
    assert_eq!(fs::read_to_string(&witness).unwrap(), text);
}

#[test]
fn should_recompute_once_when_the_board_changes_before_the_replace() {
    let d = TempDir::new();
    let text = board_text(vec![stale("T-1", json!({}))]);
    let p = d.board("board.json", &text);
    let theirs = text.replace("\"t\"", "\"edited by someone else\"");
    let (out, reads) = meddled_tick(&p, |n| {
        if n == 1 {
            fs::write(&p, &theirs).unwrap();
        }
    });
    assert!(out.is_success(), "{out:?}");
    assert_eq!(reads, 2);
    let c = load(&p)["items"][0].clone();
    assert_eq!(c["title"], "edited by someone else");
    assert_eq!(c["light"], "Yellow");
    assert_eq!(c["notes"].as_array().unwrap().len(), 1);
}

#[test]
fn should_give_up_after_a_second_conflict_without_overwriting() {
    let d = TempDir::new();
    let text = board_text(vec![stale("T-1", json!({}))]);
    let p = d.board("board.json", &text);
    let theirs = |n: usize| text.replace("\"t\"", &format!("\"edit {n}\""));
    let (out, reads) = meddled_tick(&p, |n| fs::write(&p, theirs(n)).unwrap());
    assert!(!out.is_success() && out.failure.is_some(), "{out:?}");
    assert_eq!(reads, 2);
    assert_eq!(fs::read_to_string(&p).unwrap(), theirs(2));
    assert_eq!(
        fs::read_dir(&d.0).unwrap().count(),
        1,
        "temp file left behind"
    );
}

#[test]
fn should_write_nothing_when_the_light_is_already_there_or_higher() {
    let d = TempDir::new();
    let theirs = json!({ "lightReason": "written by a human" });
    let text = board_text(vec![
        item(
            "Y",
            "In Progress",
            "Yellow",
            "2026-12-19T09:00:00+08:00",
            theirs.clone(),
        ),
        item(
            "R",
            "In Progress",
            "Red",
            "2026-12-01T00:00:00+08:00",
            theirs.clone(),
        ),
        item(
            "R2",
            "In Progress",
            "Red",
            "2026-12-19T09:00:00+08:00",
            theirs,
        ),
    ]);
    let p = d.board("board.json", &text);
    assert!(file_tick(&p).is_success());
    assert_eq!(fs::read_to_string(&p).unwrap(), text);
}

// ---- the monitor's own write must not reset the stall timer ----

/// Last real progress 10:00; Yellow is due 12:00, Red 14:00.
fn yellowed_at_noon(d: &TempDir) -> PathBuf {
    let p = d.board(
        "board.json",
        &board_text(vec![item(
            "T-1",
            "In Progress",
            "Green",
            "2026-12-19T10:00:00+08:00",
            json!({}),
        )]),
    );
    assert!(file_tick_at(&p, NOW).is_success());
    assert_eq!(load(&p)["items"][0]["light"], "Yellow");
    p
}

#[test]
fn should_turn_red_240_minutes_after_the_original_progress() {
    let d = TempDir::new();
    let p = yellowed_at_noon(&d);
    let c = load(&p)["items"][0].clone();
    assert!(c["history"][0]["note"]
        .as_str()
        .unwrap()
        .ends_with("; progress-at=2026-12-19T10:00:00+08:00"));
    file_tick_at(&p, "2026-12-19T13:59:00+08:00");
    assert_eq!(load(&p)["items"][0]["light"], "Yellow");
    assert!(file_tick_at(&p, "2026-12-19T14:00:00+08:00").is_success());
    let c = load(&p)["items"][0].clone();
    assert_eq!(c["light"], "Red");
    assert!(c["history"][1]["note"]
        .as_str()
        .unwrap()
        .ends_with("; progress-at=2026-12-19T10:00:00+08:00"));
}

#[test]
fn should_restart_the_timer_when_someone_else_updates() {
    let d = TempDir::new();
    let p = yellowed_at_noon(&d);
    let mut v = load(&p);
    v["items"][0]["updatedAt"] = json!("2026-12-19T13:00:00+08:00");
    v["items"][0]["light"] = json!("Green");
    fs::write(&p, serde_json::to_string_pretty(&v).unwrap()).unwrap();
    let before = fs::read_to_string(&p).unwrap();
    file_tick_at(&p, "2026-12-19T14:00:00+08:00");
    assert_eq!(fs::read_to_string(&p).unwrap(), before);
    file_tick_at(&p, "2026-12-19T15:00:00+08:00");
    assert_eq!(load(&p)["items"][0]["light"], "Yellow");
}

#[test]
fn should_trust_only_a_well_formed_monitor_history_entry() {
    let old = "progress-at=2026-12-01T00:00:00+08:00";
    let entry = |by: &str, at: &str, note: &str| json!({ "by": by, "at": at, "note": note });
    let untrusted = [
        entry("monitor", NOW, "stalled; progress-at=yesterday"),
        entry("monitor", NOW, &format!("{old} trailing")),
        entry("monitor", NOW, "stalled"),
        entry("monitor", NOW, &format!("stalled {old}")),
        entry("dev-agent", NOW, &format!("x; {old}")),
        entry("monitor", "2026-12-18T00:00:00+08:00", &format!("x; {old}")),
    ];
    for h in untrusted {
        let d = TempDir::new();
        let text = board_text(vec![item(
            "T-1",
            "In Progress",
            "Green",
            NOW,
            json!({ "history": [h], "title": old, "notes": [{ "by": "monitor", "at": NOW, "text": format!("x; {old}") }] }),
        )]);
        let p = d.board("board.json", &text);
        assert!(file_tick(&p).is_success());
        assert_eq!(fs::read_to_string(&p).unwrap(), text, "{h}");
    }
}
