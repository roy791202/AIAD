//! `board.json` adapter behind `BoardReadPort` / `BoardWritePort`.
//!
//! One read and one write per tick: `cards` reads the file, the write methods
//! stage changes in memory, and `commit` applies them all with one atomic
//! replace. Only the text of changed cards is edited, so field order, encoding,
//! BOM and line endings stay as they were. A card that breaks a rule is left out
//! and reported; the others are still written.
//!
//! `commit` compares the file with what `cards` read right before the rename and
//! writes nothing if it differs. The compare and the rename are two separate OS
//! operations: a change landing between them is overwritten without notice.
//!
//! The monitor's own light write moves `updatedAt`, so the history entry it adds
//! records the last real progress as a trailing `; progress-at=<RFC 3339>`, and
//! `cards` reports that time while the entry is still the card's latest update.
use crate::app::run_tick::parse_rfc3339;
use crate::ports::{
    BoardReadPort, BoardWritePort, CardView, ClockPort, CommitReport, FixCardSpec, PortError,
    WritableLight,
};
use serde_json::Value;
use std::cell::RefCell;
use std::fs;
use std::io::Write as _;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// The field next to the cards that tells whether the monitor is alive.
pub const MONITOR: &str = "monitor";
const ACTOR: &str = "monitor";
const MAX_NOTES: usize = 100;
const MAX_HISTORY: usize = 200;
const MAX_REASON: usize = 200;
const MAX_NOTE: usize = 2000;
const MAX_HISTORY_NOTE: usize = 1000;
const TEMP_MARK: &str = ".monitor-";

const PROGRESS_MARK: &str = "; progress-at=";

/// Changes waiting for `commit` on one card.
#[derive(Default)]
struct Staged {
    card_id: String,
    light: Option<(&'static str, String)>,
    notes: Vec<String>,
    history: Vec<String>,
}

#[derive(Default)]
struct State {
    /// File content as last read or written: what staged changes are based on.
    baseline: Option<String>,
    staged: Vec<Staged>,
    /// The new content of [`MONITOR`]; `Some(None)` removes it.
    monitor: Option<Option<Value>>,
    warnings: Vec<String>,
}

impl State {
    fn staged_for(&mut self, card_id: &str) -> &mut Staged {
        let at = self
            .staged
            .iter()
            .position(|s| s.card_id == card_id)
            .unwrap_or_else(|| {
                self.staged.push(Staged {
                    card_id: card_id.into(),
                    ..Staged::default()
                });
                self.staged.len() - 1
            });
        &mut self.staged[at]
    }
}

/// Clones share the baseline, so one clone can read and another write.
#[derive(Clone)]
pub struct BoardJsonFile {
    path: PathBuf,
    clock: Rc<dyn ClockPort>,
    state: Rc<RefCell<State>>,
}

fn rejected(m: impl Into<String>) -> PortError {
    PortError::Rejected(m.into())
}

fn io_err(what: &str, e: std::io::Error) -> PortError {
    PortError::Unavailable(format!("{what}: {:?}", e.kind()))
}

/// Length as the board validator counts it (UTF-16 units).
fn len16(s: &str) -> usize {
    s.encode_utf16().count()
}

fn check_text(what: &str, text: &str, max: usize) -> Result<(), PortError> {
    if text.trim().is_empty() || len16(text) > max {
        return Err(rejected(format!("{what} must be 1..={max} characters")));
    }
    Ok(())
}

fn parse_board(text: &str) -> Result<Value, PortError> {
    serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|e| PortError::Unavailable(format!("board is not valid JSON (line {})", e.line())))
}

fn str_of<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

fn count_of(v: &Value, key: &str) -> Result<usize, PortError> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(0),
        Some(Value::Array(a)) => Ok(a.len()),
        Some(_) => Err(rejected(format!("{key} is not an array"))),
    }
}

/// The unique card with this id and its index in `items`.
fn find_card<'a>(board: &'a Value, card_id: &str) -> Result<(usize, &'a Value), PortError> {
    let items = board
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(|| rejected("board has no items array"))?;
    let mut hits = items
        .iter()
        .enumerate()
        .filter(|(_, c)| str_of(c, "id") == card_id);
    match (hits.next(), hits.next()) {
        (Some(hit), None) => Ok(hit),
        (None, _) => Err(rejected(format!("unknown card {card_id}"))),
        _ => Err(rejected(format!("duplicate card id {card_id}"))),
    }
}

/// When the card last made real progress: `updatedAt`, unless that stamp is the
/// monitor's own latest history entry carrying a well-formed `progress-at`.
/// Notes and titles are never consulted.
fn progress_at(card: &Value) -> &str {
    let updated = str_of(card, "updatedAt");
    card.get("history")
        .and_then(Value::as_array)
        .and_then(|h| h.last())
        .filter(|h| str_of(h, "by") == ACTOR && str_of(h, "at") == updated)
        .and_then(|h| str_of(h, "note").rsplit_once(PROGRESS_MARK))
        .map(|(_, time)| time)
        .filter(|time| parse_rfc3339(time).is_some())
        .unwrap_or(updated)
}

/// Remove temp files an interrupted write left next to this board: exactly
/// `<board file name>.monitor-<digits>.tmp`. Returns what could not be done.
fn remove_stale_temps(path: &Path) -> Vec<String> {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return Vec::new();
    };
    let prefix = format!("{name}{TEMP_MARK}");
    let dir = match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        _ => Path::new("."),
    };
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) => return vec![format!("temp cleanup skipped: {:?}", e.kind())],
    };
    let mut warnings = Vec::new();
    for entry in entries.flatten() {
        let file = entry.file_name();
        let stale = file
            .to_str()
            .and_then(|f| f.strip_prefix(&prefix))
            .and_then(|f| f.strip_suffix(".tmp"))
            .is_some_and(|pid| !pid.is_empty() && pid.bytes().all(|c| c.is_ascii_digit()));
        if stale {
            if let Err(e) = fs::remove_file(entry.path()) {
                warnings.push(format!(
                    "could not remove {}: {:?}",
                    file.to_string_lossy(),
                    e.kind()
                ));
            }
        }
    }
    warnings
}

// ---- span scanning over text already validated as JSON ----

fn skip_ws(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && b[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

fn skip_string(b: &[u8], mut i: usize) -> usize {
    i += 1;
    while i < b.len() && b[i] != b'"' {
        i += if b[i] == b'\\' { 2 } else { 1 };
    }
    i + 1
}

fn skip_value(b: &[u8], mut i: usize) -> usize {
    match b[i] {
        b'"' => skip_string(b, i),
        b'{' | b'[' => {
            let mut depth = 0usize;
            while i < b.len() {
                match b[i] {
                    b'"' => {
                        i = skip_string(b, i);
                        continue;
                    }
                    b'{' | b'[' => depth += 1,
                    b'}' | b']' => {
                        depth -= 1;
                        if depth == 0 {
                            return i + 1;
                        }
                    }
                    _ => {}
                }
                i += 1;
            }
            i
        }
        _ => {
            while i < b.len() && !matches!(b[i], b',' | b'}' | b']') && !b[i].is_ascii_whitespace()
            {
                i += 1;
            }
            i
        }
    }
}

/// `(key, value span)` of each member of an object, or `("", span)` of each
/// element of an array, starting at the opening bracket.
fn children(text: &str, open: usize) -> Vec<(String, Range<usize>)> {
    let b = text.as_bytes();
    let object = b[open] == b'{';
    let mut out = Vec::new();
    let mut i = skip_ws(b, open + 1);
    while i < b.len() && !matches!(b[i], b'}' | b']') {
        let mut key = String::new();
        if object {
            let end = skip_string(b, i);
            key = serde_json::from_str(&text[i..end]).unwrap_or_default();
            i = skip_ws(b, skip_ws(b, end) + 1);
        }
        let end = skip_value(b, i);
        out.push((key, i..end));
        i = skip_ws(b, end);
        if b.get(i) == Some(&b',') {
            i = skip_ws(b, i + 1);
        }
    }
    out
}

fn member(text: &str, open: usize, key: &str) -> Option<Range<usize>> {
    children(text, open)
        .into_iter()
        .rev()
        .find(|(k, _)| k == key)
        .map(|(_, span)| span)
}

// ---- formatting and editing ----

/// Whitespace from the start of the line up to `at`, if only whitespace precedes it.
fn indent_at(text: &str, at: usize) -> Option<&str> {
    let start = text[..at].rfind('\n')? + 1;
    let lead = &text[start..at];
    lead.trim().is_empty().then_some(lead)
}

fn quote(s: &str) -> String {
    Value::from(s).to_string()
}

/// An object in the file's style: multi-line under `indent`, or compact.
fn object(fields: &[(&str, &str)], indent: Option<&str>, nl: &str) -> String {
    let body = fields.iter().map(|(k, v)| (quote(k), quote(v)));
    match indent {
        Some(ind) => {
            let lines: Vec<String> = body.map(|(k, v)| format!("{ind}  {k}: {v}")).collect();
            format!("{{{nl}{}{nl}{ind}}}", lines.join(&format!(",{nl}")))
        }
        None => {
            let parts: Vec<String> = body.map(|(k, v)| format!("{k}:{v}")).collect();
            format!("{{{}}}", parts.join(","))
        }
    }
}

/// Insert a member after the last member of the (non-empty) object at `open`.
fn insert_member(text: &mut String, open: usize, key: &str, value: &str, nl: &str) {
    let members = children(text, open);
    let Some((_, last)) = members.last() else {
        return;
    };
    let at = last.end;
    // Indentation of the object's first key.
    let first = skip_ws(text.as_bytes(), open + 1);
    let sep = match indent_at(text, first) {
        Some(ind) => format!(",{nl}{ind}{}: {value}", quote(key)),
        None => format!(",{}:{value}", quote(key)),
    };
    text.insert_str(at, &sep);
}

/// `value` in the style of the file: indented like the first member of the object at
/// `open`, or in one line.
fn styled(value: &Value, text: &str, open: usize, nl: &str) -> String {
    match indent_at(text, skip_ws(text.as_bytes(), open + 1)) {
        Some(indent) => format!("{value:#}").replace('\n', &format!("{nl}{indent}")),
        None => value.to_string(),
    }
}

/// Remove the member with this value span and the comma that goes with it.
fn remove_member(text: &mut String, open: usize, value: Range<usize>) {
    let spans = children(text, open).into_iter().map(|(_, span)| span);
    let before = spans.take_while(|span| span.start < value.start).last();
    let range = match before {
        Some(before) => before.end..value.end,
        None => {
            let b = text.as_bytes();
            let next = skip_ws(b, value.end);
            let end = match b.get(next) {
                Some(b',') => skip_ws(b, next + 1),
                _ => value.end,
            };
            skip_ws(b, open + 1)..end
        }
    };
    text.replace_range(range, "");
}

fn set_string(text: &mut String, open: usize, key: &str, value: &str, nl: &str) {
    match member(text, open, key) {
        Some(span) => text.replace_range(span, &quote(value)),
        None => insert_member(text, open, key, &quote(value), nl),
    }
}

/// Append an object to the array member `key`, creating the array if needed.
fn push_object(text: &mut String, open: usize, key: &str, fields: &[(&str, &str)], nl: &str) {
    let span = member(text, open, key);
    if let Some(span) = span.clone().filter(|s| text.as_bytes()[s.start] == b'[') {
        if let Some((_, last)) = children(text, span.start).pop() {
            let indent = indent_at(text, last.start).map(str::to_string);
            let item = object(fields, indent.as_deref(), nl);
            let sep = match &indent {
                Some(ind) => format!(",{nl}{ind}{item}"),
                None => format!(",{item}"),
            };
            text.insert_str(last.end, &sep);
            return;
        }
    }
    // Empty, null or missing array.
    let key_indent = indent_at(text, skip_ws(text.as_bytes(), open + 1)).map(|ind| ind.to_string());
    let array = match &key_indent {
        Some(ind) => {
            let inner = format!("{ind}  ");
            let item = object(fields, Some(&inner), nl);
            format!("[{nl}{inner}{item}{nl}{ind}]")
        }
        None => format!("[{}]", object(fields, None, nl)),
    };
    match span {
        Some(span) => text.replace_range(span, &array),
        None => insert_member(text, open, key, &array, nl),
    }
}

/// Byte spans of the card objects, in `items` order.
fn card_spans(text: &str) -> Vec<Range<usize>> {
    let bom = if text.starts_with('\u{feff}') { 3 } else { 0 };
    let root = skip_ws(text.as_bytes(), bom);
    member(text, root, "items")
        .map(|items| {
            children(text, items.start)
                .into_iter()
                .map(|(_, span)| span)
                .collect()
        })
        .unwrap_or_default()
}

/// The new text of one card (its opening brace at offset 0), or why it may not
/// be written.
fn edit_card(
    card: &Value,
    mut edited: String,
    staged: &Staged,
    now: &str,
    at: i64,
    nl: &str,
) -> Result<String, PortError> {
    if count_of(card, "notes")? + staged.notes.len() > MAX_NOTES {
        return Err(rejected(format!("notes are full ({MAX_NOTES})")));
    }
    if count_of(card, "history")? + staged.history.len() > MAX_HISTORY {
        return Err(rejected(format!("history is full ({MAX_HISTORY})")));
    }
    let old_light = str_of(card, "light");
    let mut new_light = old_light;
    let mut progress = None;
    if let Some((light, reason)) = &staged.light {
        new_light = light;
        set_string(&mut edited, 0, "light", light, nl);
        set_string(&mut edited, 0, "lightReason", reason, nl);
        if *light != old_light {
            if parse_rfc3339(str_of(card, "createdAt")).is_some_and(|c| at < c) {
                return Err(rejected("clock is earlier than the card's createdAt"));
            }
            progress = Some(progress_at(card)).filter(|p| parse_rfc3339(p).is_some());
            set_string(&mut edited, 0, "updatedAt", now, nl);
        }
    }
    for note in &staged.notes {
        let fields = [("at", now), ("by", ACTOR), ("text", note)];
        push_object(&mut edited, 0, "notes", &fields, nl);
    }
    for note in &staged.history {
        let note = match progress {
            Some(p) => format!("{note}{PROGRESS_MARK}{p}"),
            None => note.clone(),
        };
        check_text("history note", &note, MAX_HISTORY_NOTE)?;
        let fields = [
            ("at", now),
            ("from", old_light),
            ("to", new_light),
            ("by", ACTOR),
            ("note", &note),
        ];
        push_object(&mut edited, 0, "history", &fields, nl);
    }
    serde_json::from_str::<Value>(&edited).map_err(|_| rejected("edit would corrupt the card"))?;
    Ok(edited)
}

/// `Ok(false)`: the board no longer matches `expected`; nothing was replaced.
fn replace_atomically(path: &Path, content: &str, expected: &str) -> Result<bool, PortError> {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!("{TEMP_MARK}{}.tmp", std::process::id()));
    let tmp = path.with_file_name(name);
    let result = (|| {
        let mut f = fs::File::create(&tmp).map_err(|e| io_err("create temp board", e))?;
        f.write_all(content.as_bytes())
            .and_then(|()| f.sync_all())
            .map_err(|e| io_err("write temp board", e))?;
        drop(f);
        // Last look right before the swap.
        if fs::read_to_string(path).map_err(|e| io_err("read board", e))? != expected {
            return Ok(false);
        }
        fs::rename(&tmp, path).map_err(|e| io_err("replace board", e))?;
        Ok(true)
    })();
    if !matches!(result, Ok(true)) {
        let _ = fs::remove_file(&tmp);
    }
    result
}

impl BoardJsonFile {
    pub fn new(path: impl Into<PathBuf>, clock: Rc<dyn ClockPort>) -> Self {
        Self {
            path: path.into(),
            clock,
            state: Rc::default(),
        }
    }

    /// What [`MONITOR`] says on the board as last read.
    pub fn monitor(&self) -> Option<Value> {
        let state = self.state.borrow();
        let board = parse_board(state.baseline.as_deref()?).ok()?;
        board.get(MONITOR).cloned()
    }

    /// Stage new content of [`MONITOR`], or its removal; `commit` writes it.
    pub fn set_monitor(&mut self, content: Option<Value>) {
        self.state.borrow_mut().monitor = Some(content);
    }

    fn read_text(&self) -> Result<String, PortError> {
        fs::read_to_string(&self.path).map_err(|e| io_err("read board", e))
    }

    fn write_staged(
        &self,
        staged: &[Staged],
        monitor: Option<Option<Value>>,
        report: &mut CommitReport,
    ) -> Result<(), PortError> {
        let original = self
            .state
            .borrow()
            .baseline
            .clone()
            .ok_or_else(|| rejected("the board was not read"))?;
        let board = parse_board(&original)?;
        let spans = card_spans(&original);
        let now = self.clock.now_rfc3339();
        let at = parse_rfc3339(&now).ok_or_else(|| rejected("clock time is not RFC 3339"))?;
        let nl = if original.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };

        let mut edits = Vec::new();
        for change in staged {
            let edit = find_card(&board, &change.card_id).and_then(|(index, card)| {
                let span = spans
                    .get(index)
                    .cloned()
                    .ok_or_else(|| rejected("card not found in board text"))?;
                let slice = original[span.clone()].to_string();
                edit_card(card, slice, change, &now, at, nl).map(|new| (span, new))
            });
            match edit {
                Ok(edit) => edits.push(edit),
                Err(e) => report
                    .rejected
                    .push((change.card_id.clone(), e.to_string())),
            }
        }
        if edits.is_empty() && monitor.is_none() {
            return Ok(());
        }
        // Back to front, so earlier spans stay valid.
        edits.sort_by_key(|(span, _)| std::cmp::Reverse(span.start));
        let mut text = original.clone();
        for (span, new) in edits {
            text.replace_range(span, &new);
        }
        if let Some(content) = monitor {
            let bom = if text.starts_with('\u{feff}') { 3 } else { 0 };
            let root = skip_ws(text.as_bytes(), bom);
            let content = content.map(|c| styled(&c, &text, root, nl));
            match (member(&text, root, MONITOR), content) {
                (Some(span), Some(content)) => text.replace_range(span, &content),
                (None, Some(content)) => insert_member(&mut text, root, MONITOR, &content, nl),
                (Some(span), None) => remove_member(&mut text, root, span),
                (None, None) => {}
            }
        }
        parse_board(&text).map_err(|_| rejected("edit would corrupt the board"))?;
        if replace_atomically(&self.path, &text, &original)? {
            self.state.borrow_mut().baseline = Some(text);
        } else {
            report.conflict = true;
        }
        Ok(())
    }
}

impl BoardReadPort for BoardJsonFile {
    fn cards(&self) -> Result<Vec<CardView>, PortError> {
        let text = self.read_text()?;
        let board = parse_board(&text)?;
        let items = board
            .get("items")
            .and_then(Value::as_array)
            .ok_or_else(|| PortError::Unavailable("board has no items array".into()))?;
        let cards = items
            .iter()
            .map(|c| CardView {
                id: str_of(c, "id").into(),
                status: str_of(c, "status").into(),
                light: str_of(c, "light").into(),
                updated_at: progress_at(c).into(),
                // Present but not a string is still "has a prUrl", never "no PR".
                pr_url: c
                    .get("prUrl")
                    .filter(|v| !v.is_null())
                    .map(|v| v.as_str().map_or_else(|| v.to_string(), String::from)),
            })
            .collect();
        let warnings = remove_stale_temps(&self.path);
        let mut state = self.state.borrow_mut();
        state.baseline = Some(text);
        state.staged.clear();
        state.monitor = None;
        state.warnings = warnings;
        Ok(cards)
    }
}

impl BoardWritePort for BoardJsonFile {
    fn set_light(
        &mut self,
        card_id: &str,
        light: WritableLight,
        reason: &str,
    ) -> Result<(), PortError> {
        check_text("lightReason", reason, MAX_REASON)?;
        let light = match light {
            WritableLight::Yellow => "Yellow",
            WritableLight::Red => "Red",
        };
        self.state.borrow_mut().staged_for(card_id).light = Some((light, reason.into()));
        Ok(())
    }

    fn append_note(&mut self, card_id: &str, text: &str) -> Result<(), PortError> {
        check_text("note", text, MAX_NOTE)?;
        let mut state = self.state.borrow_mut();
        state.staged_for(card_id).notes.push(text.into());
        Ok(())
    }

    fn append_history(&mut self, card_id: &str, note: &str) -> Result<(), PortError> {
        check_text("history note", note, MAX_HISTORY_NOTE)?;
        let mut state = self.state.borrow_mut();
        state.staged_for(card_id).history.push(note.into());
        Ok(())
    }

    fn create_fix_card(&mut self, _fix: &FixCardSpec) -> Result<String, PortError> {
        Err(rejected(
            "FIX cards are not implemented (PD-ALERT-FIXCARD-01)",
        ))
    }

    fn commit(&mut self) -> CommitReport {
        let (staged, monitor, warnings) = {
            let mut state = self.state.borrow_mut();
            (
                std::mem::take(&mut state.staged),
                state.monitor.take(),
                std::mem::take(&mut state.warnings),
            )
        };
        let mut report = CommitReport {
            warnings,
            ..CommitReport::default()
        };
        if !staged.is_empty() || monitor.is_some() {
            if let Err(e) = self.write_staged(&staged, monitor, &mut report) {
                report.failure = Some(e);
            }
        }
        report
    }
}
