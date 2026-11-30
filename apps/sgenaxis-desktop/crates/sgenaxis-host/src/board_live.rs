//! PD-BOARD-LIVE-01／PD-BOARD-LIVE-JSON-HOST-01 — read-only local board projection.
//!
//! Parses `docs/board.json` (`items[]`) into a [`BoardSnapshot`]. **No** HTTP,
//! **no** `:8788` / `:28789` dependency, **no** write-back.
//!
//! The retired `PROJECT-BOARD.html` `#board-snapshot` format is no longer read;
//! such files are reported as a format mismatch ([`BoardLoadErrorKind::WrongFormat`]).

use serde_json::Value;
use sgenaxis_ports::FileSystemPort;

use crate::error::{BoardLoadError, BoardLoadErrorKind, HostError};

/// One work-item row extracted from the local board.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotTask {
    pub id: String,
    pub title: String,
    /// Lamp zone string: `gray`｜`blue`｜`yellow`｜`red`｜`green`.
    pub zone: String,
}

/// Parsed local board (product data only — not a write store).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BoardSnapshot {
    pub as_of: Option<String>,
    pub version: Option<String>,
    pub tasks: Vec<SnapshotTask>,
}

const UNTITLED: &str = "(untitled)";

/// Parse `docs/board.json` text into [`BoardSnapshot`].
///
/// Errors carry no path; use [`load_board_file`] for path-qualified messages.
pub fn parse_board_snapshot(json: &str) -> Result<BoardSnapshot, HostError> {
    parse_board_json(json, "")
}

fn parse_board_json(text: &str, path: &str) -> Result<BoardSnapshot, HostError> {
    let wrong_format = |detail: &str| board_error(BoardLoadErrorKind::WrongFormat, path, detail.into());
    // Markup (e.g. the retired PROJECT-BOARD.html) is a different format, not
    // broken JSON: report S6 rather than a JSON position (BDD S-BOARD-LIVE-JSON-01-7).
    if text.trim_start().starts_with('<') {
        return Err(wrong_format("markup, not board.json"));
    }
    let doc: Value = serde_json::from_str(text).map_err(|e| {
        let kind = if e.is_syntax() || e.is_eof() {
            BoardLoadErrorKind::InvalidJson {
                line: e.line(),
                column: e.column(),
            }
        } else {
            // Valid JSON that cannot be read as a value (e.g. recursion limit).
            BoardLoadErrorKind::WrongFormat
        };
        board_error(kind, path, e.to_string())
    })?;
    let top = doc
        .as_object()
        .ok_or_else(|| wrong_format("top level is not an object"))?;
    let items = top
        .get("items")
        .ok_or_else(|| wrong_format("items missing"))?
        .as_array()
        .ok_or_else(|| wrong_format("items is not an array"))?;

    let tasks = items.iter().filter_map(task_from_item).collect();
    Ok(BoardSnapshot {
        as_of: top.get("updatedAt").and_then(Value::as_str).map(str::to_string),
        version: top.get("version").and_then(version_string),
        tasks,
    })
}

fn board_error(kind: BoardLoadErrorKind, path: &str, detail: String) -> HostError {
    HostError::BoardLoad(BoardLoadError {
        kind,
        path: path.to_string(),
        detail,
    })
}

/// `version` may be a number or a string; anything else (incl. `null`) → `None`.
fn version_string(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// Items that are not objects, or lack a non-blank string `id`, are skipped.
fn task_from_item(item: &Value) -> Option<SnapshotTask> {
    let obj = item.as_object()?;
    let id = obj.get("id")?.as_str()?;
    if id.trim().is_empty() {
        return None;
    }
    let title = match obj.get("title").and_then(Value::as_str) {
        Some(t) if !t.is_empty() => t.to_string(),
        _ => UNTITLED.into(),
    };
    let zone = normalize_zone(obj.get("light").and_then(Value::as_str).unwrap_or(""));
    Some(SnapshotTask {
        id: id.to_string(),
        title,
        zone,
    })
}

fn normalize_zone(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        z @ ("gray" | "blue" | "yellow" | "red" | "green") => z.to_string(),
        _ => "gray".into(),
    }
}

/// Read a local `docs/board.json` via [`FileSystemPort`] and parse it.
///
/// Read-only: never writes. Does not open sockets or call `:8788`／`:28789`.
/// Errors are [`HostError::BoardLoad`] (path not set／not found／invalid JSON／
/// wrong format) or [`HostError::Port`] when the read itself fails.
pub fn load_board_file(fs: &dyn FileSystemPort, path: &str) -> Result<BoardSnapshot, HostError> {
    let path = path.trim();
    if path.is_empty() {
        return Err(board_error(
            BoardLoadErrorKind::PathNotSet,
            "",
            "board path not set".into(),
        ));
    }
    if !fs.exists(path)? {
        return Err(board_error(
            BoardLoadErrorKind::NotFound,
            path,
            "file does not exist".into(),
        ));
    }
    let raw = fs.read_to_string(path)?;
    parse_board_json(&raw, path)
}

#[cfg(test)]
mod tests {
    use sgenaxis_adapters::FakeFileSystem;

    use super::*;

    #[test]
    fn empty_path_errors() {
        let fs = FakeFileSystem::new();
        let err = load_board_file(&fs, "  ").expect_err("empty");
        assert!(err.to_string().contains("not set"));
    }
}

/// S-BOARD-LIVE-JSON-01 — docs/board.json format (TDD packet 06-tdd.md §2).
#[cfg(test)]
mod board_json_tests {
    use sgenaxis_adapters::FakeFileSystem;
    use sgenaxis_ports::FileSystemPort;

    use super::*;

    const PATH: &str = "/repo/docs/board.json";

    fn load_str(content: &str) -> Result<BoardSnapshot, HostError> {
        let fs = FakeFileSystem::new();
        fs.seed(PATH, content.as_bytes());
        load_board_file(&fs, PATH)
    }

    fn one_item(item: &str) -> String {
        format!(r#"{{"version": 1, "updatedAt": "2026-11-29T10:00:00+08:00", "items": [{item}]}}"#)
    }

    #[test]
    fn s_board_live_json_01_1_valid_board_loads_every_item() {
        let snap = load_str(
            r#"{
  "version": 1,
  "updatedAt": "2026-11-29T10:00:00+08:00",
  "items": [
    {"id": "E-1", "level": "Epic", "title": "Epic one", "light": "Green", "status": "Todo"},
    {"id": "S-1", "level": "Story", "title": "Story one", "light": "Yellow"},
    {"id": "T-1", "level": "Task", "title": "Task one", "light": "Red", "notes": []}
  ]
}"#,
        )
        .expect("valid board.json must load");
        let got: Vec<(&str, &str, &str)> = snap
            .tasks
            .iter()
            .map(|t| (t.id.as_str(), t.title.as_str(), t.zone.as_str()))
            .collect();
        assert_eq!(
            got,
            vec![
                ("E-1", "Epic one", "green"),
                ("S-1", "Story one", "yellow"),
                ("T-1", "Task one", "red"),
            ]
        );
        assert_eq!(snap.as_of.as_deref(), Some("2026-11-29T10:00:00+08:00"));
    }

    #[test]
    fn s_board_live_json_01_2_light_maps_to_zone_unknown_is_gray() {
        let cases = [
            (r#""light": "Gray""#, "gray"),
            (r#""light": "Blue""#, "blue"),
            (r#""light": "Yellow""#, "yellow"),
            (r#""light": "Red""#, "red"),
            (r#""light": "Green""#, "green"),
            (r#""light": "green""#, "green"),
            (r#""light": "Purple""#, "gray"),
            (r#""light": """#, "gray"),
            ("", "gray"),
        ];
        for (light, zone) in cases {
            let sep = if light.is_empty() { "" } else { ", " };
            let item = format!(r#"{{"id": "T-1", "title": "t"{sep}{light}}}"#);
            let snap = load_str(&one_item(&item)).unwrap_or_else(|e| panic!("{light}: {e}"));
            assert_eq!(snap.tasks.len(), 1, "{light}");
            assert_eq!(snap.tasks[0].zone, zone, "{light}");
        }
    }

    #[test]
    fn s_board_live_json_01_3_unusable_ids_skipped_missing_title_untitled() {
        let snap = load_str(
            r#"{"version": 1, "items": [
  {"id": "T-1", "title": "Kept"},
  {"id": "T-2"},
  {"id": "   ", "title": "Blank id"},
  {"title": "No id"},
  "not an object"
]}"#,
        )
        .expect("unusable items are skipped, not errors");
        let got: Vec<(&str, &str)> = snap
            .tasks
            .iter()
            .map(|t| (t.id.as_str(), t.title.as_str()))
            .collect();
        assert_eq!(got, vec![("T-1", "Kept"), ("T-2", "(untitled)")]);
    }

    #[test]
    fn s_board_live_json_01_4_empty_items_loads_with_no_cards() {
        let snap = load_str(r#"{"version": 1, "items": []}"#).expect("empty board loads");
        assert!(snap.tasks.is_empty());
    }

    #[test]
    fn s_board_live_json_01_5_missing_file_reports_not_found() {
        let fs = FakeFileSystem::new();
        let err = load_board_file(&fs, PATH).expect_err("missing file");
        assert_eq!(err.to_string(), format!("找不到看板檔案：{PATH}"));
    }

    #[test]
    fn s_board_live_json_01_6_malformed_json_reports_line_and_column() {
        let err = load_str("{\n  \"items\": [\n    {\"id\": \"T-1\",\n  ]\n}")
            .expect_err("malformed JSON");
        let msg = err.to_string();
        assert!(
            msg.starts_with("看板檔案不是有效的 JSON（第 4 行第 3 欄）"),
            "{msg}"
        );
        assert!(msg.ends_with(PATH), "{msg}");
    }

    #[test]
    fn s_board_live_json_01_7_valid_json_wrong_format_is_format_mismatch() {
        let expected = format!(
            "看板檔案格式不符（需要 docs/board.json 格式，缺少 items）：{PATH}"
        );
        let cases = [
            ("no items key", r#"{"version": 1}"#),
            ("items is not an array", r#"{"items": {"id": "T-1"}}"#),
            ("top level is an array", r#"[{"id": "T-1"}]"#),
            (
                "old snapshot format",
                r#"{"asOf": "2026-11-01", "tasks": [{"id": "T-1"}]}"#,
            ),
            (
                "old HTML board",
                r#"<html><script id="board-snapshot">{}</script>"#,
            ),
        ];
        for (case, content) in cases {
            let err = load_str(content).expect_err(case);
            assert_eq!(err.to_string(), expected, "{case}");
        }
    }

    #[test]
    fn s_board_live_json_01_8_version_number_string_or_null() {
        for (version, expected) in [("1", Some("1")), (r#""1""#, Some("1")), ("null", None)] {
            let snap = load_str(&format!(
                r#"{{"version": {version}, "items": [{{"id": "T-1", "title": "t"}}]}}"#
            ))
            .unwrap_or_else(|e| panic!("version {version}: {e}"));
            assert_eq!(snap.version.as_deref(), expected, "version {version}");
            assert_eq!(snap.tasks.len(), 1, "version {version}");
        }
    }

    #[test]
    fn s_board_live_json_01_9_load_never_writes_board_file() {
        let fs = FakeFileSystem::new();
        let bytes = one_item(r#"{"id": "T-1", "title": "t", "light": "Green"}"#);
        fs.seed(PATH, bytes.as_bytes());
        let writes_before = fs.write_count();
        let mkdirs_before = fs.mkdir_count();
        let snap = load_board_file(&fs, PATH).expect("load");
        assert_eq!(snap.tasks.len(), 1);
        assert_eq!(fs.write_count(), writes_before);
        assert_eq!(fs.mkdir_count(), mkdirs_before);
        assert_eq!(fs.read(PATH).unwrap(), bytes.as_bytes());
    }

    #[test]
    fn s_board_live_json_01_10_title_kept_as_data() {
        let title = r#"<img src=x onerror=alert(1)> & "quotes""#;
        let item = serde_json::json!({"id": "T-1", "title": title, "light": "Green"});
        let snap = load_str(&one_item(&item.to_string())).expect("load");
        assert_eq!(snap.tasks[0].title, title);
    }
}
