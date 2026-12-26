//! Monitor configuration file (PD-ALERT-RUNTICK-M2-01): repository and thresholds.
//! There are no defaults: anything missing, unusable or not supported is reported by
//! name and never with its value, which could be a misplaced token. These may be absent
//! and then mean the safe choice: `alert_monitor.enabled` (off), `alert_monitor.mode`
//! (observe), `alert_monitor.telegram_escalate` (off), `alert_monitor.show_on_board` (off) and
//! `alert_monitor.fix_cards` (off).
//! See `alert-monitor.example.json` for the shape.
use crate::core::snapshot::{CardStatus, Thresholds};
use crate::ports::{PortError, ThresholdConfigPort, MIN_GITHUB_BUDGET_SECONDS};
use serde_json::Value;
use std::fs;
use std::io::Write as _;
use std::ops::Range;
use std::path::Path;

fn invalid(what: &str) -> PortError {
    PortError::Rejected(format!("config: {what}"))
}

// ---- the text of the file: `Value` hides repeated keys and loses the layout ----

fn skip_ws(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && b[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

/// End of the value starting at `i`, in text already validated as JSON.
fn skip_value(b: &[u8], mut i: usize) -> usize {
    let mut depth = 0usize;
    while i < b.len() {
        match b[i] {
            b'"' => {
                i += 1;
                while b[i] != b'"' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
            }
            b'{' | b'[' => depth += 1,
            b'}' | b']' if depth == 0 => return i,
            b'}' | b']' => depth -= 1,
            b',' | b':' if depth == 0 => return i,
            c if depth == 0 && c.is_ascii_whitespace() => return i,
            _ => {}
        }
        i += 1;
        if depth == 0 && matches!(b[i - 1], b'"' | b'}' | b']') {
            return i;
        }
    }
    i
}

/// `(key, value span)` of each member of the object at `open`, repeated keys
/// included; nothing if the value there is not an object.
fn members(text: &str, open: usize) -> Vec<(String, Range<usize>)> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    if b.get(open) != Some(&b'{') {
        return out;
    }
    let mut i = skip_ws(b, open + 1);
    while i < b.len() && b[i] != b'}' {
        let key_end = skip_value(b, i);
        let key = serde_json::from_str(&text[i..key_end]).unwrap_or_default();
        let start = skip_ws(b, skip_ws(b, key_end) + 1);
        let end = skip_value(b, start);
        out.push((key, start..end));
        i = skip_ws(b, end);
        if b.get(i) == Some(&b',') {
            i = skip_ws(b, i + 1);
        }
    }
    out
}

/// Supported settings of each object. A task that adds a setting adds it here.
fn supported(object: &str) -> Option<&'static [&'static str]> {
    match object {
        "" => Some(&[
            "repo",
            "github_tick_budget_seconds",
            "thresholds",
            "alert_monitor",
        ]),
        "alert_monitor" => Some(&[
            "enabled",
            "mode",
            "telegram_escalate",
            "show_on_board",
            "fix_cards",
        ]),
        "alert_monitor.telegram_escalate" => Some(&["enabled", "escalate_after_red_minutes"]),
        "alert_monitor.show_on_board" | "alert_monitor.fix_cards" => Some(&["enabled"]),
        "thresholds" => Some(&["in_progress", "review_qa"]),
        "thresholds.in_progress" | "thresholds.review_qa" => {
            Some(&["warn_minutes", "severe_minutes"])
        }
        _ => None,
    }
}

/// Refuse unsupported and repeated settings at every level, by full name.
fn check_names(text: &str, open: usize, object: &str) -> Result<(), PortError> {
    let Some(known) = supported(object) else {
        return Ok(());
    };
    let mut seen: Vec<String> = Vec::new();
    for (key, span) in members(text, open) {
        let name = if object.is_empty() {
            key.clone()
        } else {
            format!("{object}.{key}")
        };
        if !known.contains(&key.as_str()) {
            return Err(invalid(&format!(
                "{} is not a supported setting",
                name.escape_debug()
            )));
        }
        if seen.contains(&key) {
            return Err(invalid(&format!("{name} is given more than once")));
        }
        check_names(text, span.start, &name)?;
        seen.push(key);
    }
    Ok(())
}

/// The file's text, its JSON value and where the outermost object opens.
fn read(path: &Path) -> Result<(String, Value, usize), PortError> {
    let text = fs::read_to_string(path)
        .map_err(|e| invalid(&format!("cannot read file: {:?}", e.kind())))?;
    let json = text.trim_start_matches('\u{feff}');
    let root: Value = serde_json::from_str(json)
        .map_err(|e| invalid(&format!("not valid JSON (line {})", e.line())))?;
    if !root.is_object() {
        return Err(invalid("the file must hold a JSON object"));
    }
    let open = skip_ws(text.as_bytes(), text.len() - json.len());
    Ok((text, root, open))
}

// ---- main switch ----

/// Where the switch is, and what it says.
struct Switch {
    /// Span of the `alert_monitor` object.
    group: Option<Range<usize>>,
    /// Span of `enabled` in it.
    value: Option<Range<usize>>,
    on: bool,
}

fn find_switch(text: &str, open: usize) -> Result<Switch, PortError> {
    let only = |open: usize, key: &str, name: &str| {
        let mut hits = members(text, open).into_iter().filter(|(k, _)| k == key);
        match (hits.next(), hits.next()) {
            (_, Some(_)) => Err(invalid(&format!("{name} is given more than once"))),
            (hit, None) => Ok(hit.map(|(_, span)| span)),
        }
    };
    let group = only(open, "alert_monitor", "alert_monitor")?;
    let value = match &group {
        Some(g) if !text[g.clone()].starts_with('{') => {
            return Err(invalid("alert_monitor must be an object"))
        }
        Some(g) => only(g.start, "enabled", "alert_monitor.enabled")?,
        None => None,
    };
    let on = match value.clone().map(|v| &text[v]) {
        Some("true") => true,
        Some("false") | None => false,
        Some(_) => return Err(invalid("alert_monitor.enabled must be true or false")),
    };
    Ok(Switch { group, value, on })
}

/// Whether the monitor is on. No other setting is checked, so an unfinished
/// configuration that is off stays quietly off.
pub fn read_switch(path: &Path) -> Result<bool, PortError> {
    let (text, _, open) = read(path)?;
    Ok(find_switch(&text, open)?.on)
}

/// Set the switch and leave the rest of the text alone. Not public: only
/// `baseline::enable` may open it, after recording the baseline.
pub(super) fn write_switch(path: &Path, on: bool) -> Result<(), PortError> {
    let (mut text, _, open) = read(path)?;
    let switch = find_switch(&text, open)?;
    if switch.on == on {
        return Ok(());
    }
    match (switch.value, switch.group) {
        (Some(value), _) => text.replace_range(value, if on { "true" } else { "false" }),
        // Absent means off, so from here on the switch is being turned on.
        (None, group) => {
            let (at, new) = match group {
                Some(g) => (g.start, "\"enabled\": true"),
                None => (open, "\"alert_monitor\": { \"enabled\": true }"),
            };
            let sep = if members(&text, at).is_empty() {
                ""
            } else {
                ", "
            };
            text.insert_str(at + 1, &format!("{new}{sep}"));
        }
    }
    replace_file(path, &text).map_err(|e| {
        PortError::Unavailable(format!(
            "config: write alert_monitor.enabled: {:?}",
            e.kind()
        ))
    })
}

/// Replace a file in one step: it holds the old or the new text, never a part.
pub(super) fn replace_file(path: &Path, text: &str) -> std::io::Result<()> {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.tmp", std::process::id()));
    let tmp = path.with_file_name(name);
    let write = || {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(text.as_bytes())?;
        // On disk before the rename: the next step relies on this one.
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)
    };
    write().inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

// ---- settings ----

fn is_repo(text: &str) -> bool {
    let part = |p: &str| {
        !p.is_empty()
            && p.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
    };
    text.split_once('/')
        .is_some_and(|(owner, name)| part(owner) && part(name))
}

/// `thresholds.<group>`: two whole numbers of minutes with `0 < warn < severe`.
fn pair(root: &Value, group: &str) -> Result<Thresholds, PortError> {
    let minutes = |key: &str| {
        root.get("thresholds")
            .and_then(|t| t.get(group))
            .and_then(|g| g.get(key))
            .and_then(Value::as_u64)
            .filter(|n| *n > 0)
            .ok_or_else(|| {
                invalid(&format!(
                    "thresholds.{group}.{key} must be a whole number above 0"
                ))
            })
    };
    let (warn_minutes, severe_minutes) = (minutes("warn_minutes")?, minutes("severe_minutes")?);
    if warn_minutes >= severe_minutes {
        return Err(invalid(&format!(
            "thresholds.{group}: warn_minutes must be below severe_minutes"
        )));
    }
    Ok(Thresholds {
        warn_minutes,
        severe_minutes,
    })
}

/// What a tick does with its verdicts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Record them; the board is not written.
    Observe,
    /// Mark the cards on the board.
    Write,
}

/// Only the exact word `write` writes; anything unknown is refused, not guessed.
fn mode(root: &Value) -> Result<Mode, PortError> {
    let given = root.get("alert_monitor").and_then(|g| g.get("mode"));
    match given.map(Value::as_str) {
        None | Some(Some("observe")) => Ok(Mode::Observe),
        Some(Some("write")) => Ok(Mode::Write),
        Some(_) => Err(invalid(
            "alert_monitor.mode must be \"observe\" or \"write\"",
        )),
    }
}

/// Decided by the Owner on 2026-12-20.
const ESCALATE_AFTER_RED_MINUTES: u64 = 60;

/// Minutes a card has to be Red before a person is notified; `None` if that is off.
fn escalate_after(root: &Value) -> Result<Option<u64>, PortError> {
    const NAME: &str = "alert_monitor.telegram_escalate";
    let Some(group) = root
        .get("alert_monitor")
        .and_then(|g| g.get("telegram_escalate"))
    else {
        return Ok(None);
    };
    if !group.is_object() {
        return Err(invalid(&format!("{NAME} must be an object")));
    }
    let is_on = match group.get("enabled") {
        None => false,
        Some(v) => v
            .as_bool()
            .ok_or_else(|| invalid(&format!("{NAME}.enabled must be true or false")))?,
    };
    let minutes = match group.get("escalate_after_red_minutes") {
        None => ESCALATE_AFTER_RED_MINUTES,
        Some(v) => v.as_u64().filter(|n| *n > 0).ok_or_else(|| {
            invalid(&format!(
                "{NAME}.escalate_after_red_minutes must be a whole number above 0"
            ))
        })?,
    };
    Ok(is_on.then_some(minutes))
}

/// `alert_monitor.<name>.enabled`; absent means off.
fn is_enabled(root: &Value, name: &str) -> Result<bool, PortError> {
    let Some(group) = root.get("alert_monitor").and_then(|g| g.get(name)) else {
        return Ok(false);
    };
    let name = format!("alert_monitor.{name}");
    if !group.is_object() {
        return Err(invalid(&format!("{name} must be an object")));
    }
    group.get("enabled").map_or(Ok(false), |v| {
        v.as_bool()
            .ok_or_else(|| invalid(&format!("{name}.enabled must be true or false")))
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigFile {
    mode: Mode,
    show_on_board: bool,
    fix_cards: bool,
    escalate_after: Option<u64>,
    repo: String,
    in_progress: Thresholds,
    review_qa: Thresholds,
    github_budget_seconds: u64,
}

impl ConfigFile {
    pub fn load(path: &Path) -> Result<Self, PortError> {
        let (text, root, open) = read(path)?;
        check_names(&text, open, "")?;
        find_switch(&text, open)?;
        let mode = mode(&root)?;
        let repo = root
            .get("repo")
            .and_then(Value::as_str)
            .filter(|r| is_repo(r))
            .ok_or_else(|| invalid("repo must be \"owner/name\""))?;
        let budget = root
            .get("github_tick_budget_seconds")
            .and_then(Value::as_u64)
            .filter(|s| *s >= MIN_GITHUB_BUDGET_SECONDS)
            .ok_or_else(|| {
                invalid(&format!(
                    "github_tick_budget_seconds must be a whole number of at least \
                     {MIN_GITHUB_BUDGET_SECONDS}"
                ))
            })?;
        Ok(Self {
            mode,
            show_on_board: is_enabled(&root, "show_on_board")?,
            fix_cards: is_enabled(&root, "fix_cards")?,
            escalate_after: escalate_after(&root)?,
            github_budget_seconds: budget,
            repo: repo.to_string(),
            in_progress: pair(&root, "in_progress")?,
            review_qa: pair(&root, "review_qa")?,
        })
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Whether a check in write mode writes to the board how it went. That changes the
    /// board with every check, so the Owner has to decide on it (see `--help`).
    pub fn shows_on_board(&self) -> bool {
        self.show_on_board
    }

    /// Whether a check in write mode opens a FIX card when the CI of `main` turns red.
    pub fn opens_fix_cards(&self) -> bool {
        self.fix_cards
    }

    /// Minutes a card has to be Red before a person is notified through Telegram; `None`
    /// if that is off.
    pub fn escalate_after_red_minutes(&self) -> Option<u64> {
        self.escalate_after
    }

    pub fn repo(&self) -> &str {
        &self.repo
    }
}

impl ThresholdConfigPort for ConfigFile {
    fn thresholds(&self, status: CardStatus) -> Thresholds {
        match status {
            CardStatus::InReview | CardStatus::InQA => self.review_qa,
            _ => self.in_progress,
        }
    }
    fn github_budget_seconds(&self) -> u64 {
        self.github_budget_seconds
    }
}
