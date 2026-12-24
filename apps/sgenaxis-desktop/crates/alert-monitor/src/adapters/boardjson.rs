//! `board.json` adapter behind `BoardReadPort` / `BoardWritePort`.
//!
//! Writes edit only the target card's text in place (field order, encoding, BOM
//! and line endings stay as they were) and replace the file atomically. A write
//! is refused when the file differs from what this adapter last read or wrote.
//! The compare and the rename are not one OS operation: a writer landing between
//! them is not detected.
//!
//! A light change is one atomic write: `set_light` stages it, `append_note` for
//! the same card joins it, and `append_history` commits it. A staged change that
//! is never committed is not written.
use crate::app::run_tick::parse_rfc3339;
use crate::ports::{
    BoardReadPort, BoardWritePort, CardView, ClockPort, FixCardSpec, PortError, WritableLight,
};
use serde_json::Value;
use std::cell::RefCell;
use std::fs;
use std::io::Write as _;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;

const ACTOR: &str = "monitor";
const MAX_NOTES: usize = 100;
const MAX_HISTORY: usize = 200;
const MAX_REASON: usize = 200;
const MAX_NOTE: usize = 2000;
const MAX_HISTORY_NOTE: usize = 1000;

struct Staged {
    card_id: String,
    light: &'static str,
    reason: String,
    notes: Vec<String>,
}

#[derive(Default)]
struct State {
    /// File content as last read or written: the conflict baseline.
    baseline: Option<String>,
    staged: Option<Staged>,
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

/// Byte span of the `index`-th card object. Edits then work on that slice only.
fn card_span(text: &str, index: usize) -> Result<Range<usize>, PortError> {
    let bom = if text.starts_with('\u{feff}') { 3 } else { 0 };
    let root = skip_ws(text.as_bytes(), bom);
    member(text, root, "items")
        .and_then(|items| children(text, items.start).into_iter().nth(index))
        .map(|(_, span)| span)
        .ok_or_else(|| rejected("card not found in board text"))
}

fn replace_atomically(path: &Path, content: &str, expected: &str) -> Result<(), PortError> {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".monitor-{}.tmp", std::process::id()));
    let tmp = path.with_file_name(name);
    let result = (|| {
        let mut f = fs::File::create(&tmp).map_err(|e| io_err("create temp board", e))?;
        f.write_all(content.as_bytes())
            .and_then(|()| f.sync_all())
            .map_err(|e| io_err("write temp board", e))?;
        drop(f);
        // Last look right before the swap.
        if fs::read_to_string(path).map_err(|e| io_err("read board", e))? != expected {
            return Err(rejected("board changed since it was read; not overwritten"));
        }
        fs::rename(&tmp, path).map_err(|e| io_err("replace board", e))
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// What one commit changes on a card.
struct Change<'a> {
    light: Option<(&'a str, &'a str)>,
    notes: &'a [String],
    history_note: Option<&'a str>,
}

impl BoardJsonFile {
    pub fn new(path: impl Into<PathBuf>, clock: Rc<dyn ClockPort>) -> Self {
        Self {
            path: path.into(),
            clock,
            state: Rc::default(),
        }
    }

    fn read_text(&self) -> Result<String, PortError> {
        fs::read_to_string(&self.path).map_err(|e| io_err("read board", e))
    }

    /// Current content, refused if it moved away from the baseline.
    fn unchanged_text(&self) -> Result<String, PortError> {
        let text = self.read_text()?;
        match &self.state.borrow().baseline {
            Some(b) if *b != text => Err(rejected("board changed since it was read")),
            _ => Ok(text),
        }
    }

    fn commit(&self, card_id: &str, change: Change<'_>) -> Result<(), PortError> {
        let original = self.unchanged_text()?;
        let board = parse_board(&original)?;
        let (index, card) = find_card(&board, card_id)?;

        if count_of(card, "notes")? + change.notes.len() > MAX_NOTES {
            return Err(rejected(format!("notes are full ({MAX_NOTES})")));
        }
        if change.history_note.is_some() && count_of(card, "history")? >= MAX_HISTORY {
            return Err(rejected(format!("history is full ({MAX_HISTORY})")));
        }
        let now = self.clock.now_rfc3339();
        let at = parse_rfc3339(&now).ok_or_else(|| rejected("clock time is not RFC 3339"))?;

        let old_light = str_of(card, "light");
        let new_light = change.light.map_or(old_light, |(l, _)| l);
        let nl = if original.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let span = card_span(&original, index)?;
        // The card object alone; its opening brace is at offset 0.
        let mut edited = original[span.clone()].to_string();
        if let Some((light, reason)) = change.light {
            set_string(&mut edited, 0, "light", light, nl);
            set_string(&mut edited, 0, "lightReason", reason, nl);
            if light != old_light {
                if parse_rfc3339(str_of(card, "createdAt")).is_some_and(|c| at < c) {
                    return Err(rejected("clock is earlier than the card's createdAt"));
                }
                set_string(&mut edited, 0, "updatedAt", &now, nl);
            }
        }
        for note in change.notes {
            let fields = [("at", now.as_str()), ("by", ACTOR), ("text", note)];
            push_object(&mut edited, 0, "notes", &fields, nl);
        }
        if let Some(note) = change.history_note {
            let fields = [
                ("at", now.as_str()),
                ("from", old_light),
                ("to", new_light),
                ("by", ACTOR),
                ("note", note),
            ];
            push_object(&mut edited, 0, "history", &fields, nl);
        }

        serde_json::from_str::<Value>(&edited)
            .map_err(|_| rejected("edit would corrupt the board"))?;
        let mut text = original.clone();
        text.replace_range(span, &edited);
        replace_atomically(&self.path, &text, &original)?;
        self.state.borrow_mut().baseline = Some(text);
        Ok(())
    }

    fn take_staged(&self, card_id: &str) -> Option<Staged> {
        let mut state = self.state.borrow_mut();
        match &state.staged {
            Some(s) if s.card_id == card_id => state.staged.take(),
            _ => None,
        }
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
                updated_at: str_of(c, "updatedAt").into(),
            })
            .collect();
        let mut state = self.state.borrow_mut();
        state.baseline = Some(text);
        state.staged = None;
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
        self.state.borrow_mut().staged = None;
        check_text("lightReason", reason, MAX_REASON)?;
        let board = parse_board(&self.unchanged_text()?)?;
        find_card(&board, card_id)?;
        self.state.borrow_mut().staged = Some(Staged {
            card_id: card_id.into(),
            light: match light {
                WritableLight::Yellow => "Yellow",
                WritableLight::Red => "Red",
            },
            reason: reason.into(),
            notes: Vec::new(),
        });
        Ok(())
    }

    fn append_note(&mut self, card_id: &str, text: &str) -> Result<(), PortError> {
        check_text("note", text, MAX_NOTE)?;
        if let Some(s) = self.state.borrow_mut().staged.as_mut() {
            if s.card_id == card_id {
                s.notes.push(text.into());
                return Ok(());
            }
        }
        let notes = [text.to_string()];
        self.commit(
            card_id,
            Change {
                light: None,
                notes: &notes,
                history_note: None,
            },
        )
    }

    fn append_history(&mut self, card_id: &str, note: &str) -> Result<(), PortError> {
        check_text("history note", note, MAX_HISTORY_NOTE)?;
        let staged = self.take_staged(card_id);
        self.commit(
            card_id,
            Change {
                light: staged.as_ref().map(|s| (s.light, s.reason.as_str())),
                notes: staged.as_ref().map_or(&[], |s| &s.notes),
                history_note: Some(note),
            },
        )
    }

    fn create_fix_card(&mut self, _fix: &FixCardSpec) -> Result<String, PortError> {
        Err(rejected(
            "FIX cards are not implemented (PD-ALERT-FIXCARD-01)",
        ))
    }
}
