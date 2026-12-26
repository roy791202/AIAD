//! What the monitor must not lose (PD-ALERT-MARKS-01, 03 §3.4): since when a card has
//! been Red, and what the monitor itself wrote to the board. The board can be put back
//! at any time; `marks.json` stays.
//!
//! Noted first, then written: [`MarkedBoard`] saves what it is about to write as
//! `pending`, writes the board, then moves it to `written`. After an interruption
//! [`Memory::recover`] looks at the board to tell how far that got.
//!
//! A file that is missing, damaged or of another format is an error and is left as it
//! is. Starting over would report everything again.
use crate::adapters::baseline::Baseline;
use crate::adapters::config::replace_file;
use crate::adapters::process_tree::is_running;
use crate::app::branch_watch::StallMemory;
use crate::app::fix_card::RECOVERED;
use crate::app::run_tick::{parse_rfc3339, TickOutcome};
use crate::core::verdict::{EscalationKey, Light, Verdict};
use crate::ports::{
    BoardReadPort, BoardWritePort, CardFacts, CardView, ClockPort, CommitReport, EscalationPort,
    FixCardPort, FixCardSpec, FixNote, KnownFixCard, MonitorStatePort, PortError, WritableLight,
};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::rc::Rc;

const VERSION: u64 = 1;
const RED: &str = "Red";
/// `kind` of the events about cards of the board, and of those about branches. Other kinds
/// are carried along.
const CARD_EVENT: &str = "card";
const BRANCH_EVENT: &str = "branch";
/// `kind` of the FIX cards for a red `main`. Other kinds are carried along.
const GATE_RED: &str = "gateRed";
const RESLICE: &str = "RESLICE_REQUIRED";

/// What the monitor writes to one card in one go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark {
    pub card_id: String,
    /// Time of the card's last real progress, before this write.
    pub progress_at: String,
    pub status: String,
    /// Light before this write.
    pub from: String,
    /// `(light, reason)`, if the light is set.
    pub light: Option<(String, String)>,
    pub notes: Vec<String>,
    /// Without the `progress-at` the board adapter adds to it.
    pub history: Vec<String>,
    /// Time of the write, the same on the board.
    pub at: String,
}

/// Since when a card has been Red. The same stall is the same card with the same time
/// of progress and the same status.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RedStart {
    card_id: String,
    progress_at: String,
    status: String,
    since: String,
}

impl RedStart {
    fn is_stall_of(&self, card_id: &str, progress_at: &str, status: &str) -> bool {
        self.card_id == card_id
            && self.status == status
            && parse_rfc3339(&self.progress_at) == parse_rfc3339(progress_at)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Marks {
    /// About to be written; empty unless a write was interrupted.
    pending: Vec<Mark>,
    /// On the board, or was until somebody put the board back.
    written: Vec<Mark>,
    red_starts: Vec<RedStart>,
    /// Reported events: those of cards by [`EscalationPort`], those of branches by
    /// [`StallMemory`].
    events: Vec<Value>,
    /// FIX cards, see [`Fix`].
    fix_cards: Vec<Value>,
    /// What the board may show about the monitor itself, by [`Memory::note_shown`]; null
    /// is no such field. In the file only if there is any: older files do not have it.
    shown: Vec<Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FixState {
    /// About to be written for the first time.
    Pending,
    /// On the board, or a person deleted it.
    Written,
    /// `board restore` took it off, or was about to.
    TakenOff,
}

const FIX_STATES: [(FixState, &str); 3] = [
    (FixState::Pending, "pending"),
    (FixState::Written, "written"),
    (FixState::TakenOff, "takenOff"),
];

/// A FIX card the monitor opened. It is never forgotten, so the same event never gets
/// another one, and it can be put back as it was.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Fix {
    state: FixState,
    /// With all its times.
    card: FixCardSpec,
}

impl Fix {
    fn is_one(v: &Value) -> bool {
        v["kind"].as_str() == Some(GATE_RED)
    }

    fn read(v: &Value) -> Option<Self> {
        let [_, pr, commit, state, at, title, owner, reason, notes] = values(
            v,
            [
                "kind", "pr", "commit", "state", "at", "title", "owner", "reason", "notes",
            ],
        )?;
        let is_id = |c: &String| c.len() == 40 && c.bytes().all(|b| b.is_ascii_hexdigit());
        let known = |(_, name): &&(FixState, &str)| state.as_str() == Some(*name);
        Some(Self {
            state: FIX_STATES.iter().find(known)?.0,
            card: FixCardSpec {
                pr: pr.as_u64()?,
                commit: text(commit).filter(is_id)?,
                title: text(title)?,
                owner: text(owner)?,
                reason: text(reason)?,
                notes: list(notes, |v| {
                    let [at, note] = values(v, ["at", "text"])?;
                    Some(FixNote {
                        at: Some(time(at)?),
                        text: text(note)?,
                    })
                })?,
                opened_at: Some(time(at)?),
            },
        })
    }

    fn to_json(&self) -> Value {
        let state = FIX_STATES.iter().find(|(state, _)| *state == self.state);
        let notes = self.card.notes.iter();
        let notes = notes.map(|n| json!({ "at": n.at, "text": n.text }));
        json!({
            "kind": GATE_RED,
            "pr": self.card.pr,
            "commit": self.card.commit,
            "state": state.map(|(_, name)| *name),
            "at": self.card.opened_at,
            "title": self.card.title,
            "owner": self.card.owner,
            "reason": self.card.reason,
            "notes": notes.collect::<Vec<_>>(),
        })
    }
}

/// The FIX cards in `list`: one that is not complete, or there twice, could hide another.
fn fixes(list: &[Value]) -> Option<Vec<Fix>> {
    let own = list.iter().filter(|v| Fix::is_one(v));
    let fixes: Vec<Fix> = own.map(Fix::read).collect::<Option<_>>()?;
    let is_twice = |(n, fix): (usize, &Fix)| {
        let mut before = fixes[..n].iter();
        before.any(|other| other.card.commit == fix.card.commit)
    };
    (!fixes.iter().enumerate().any(is_twice)).then_some(fixes)
}

/// The values of an object with exactly these keys.
fn values<'a, const N: usize>(v: &'a Value, keys: [&str; N]) -> Option<[&'a Value; N]> {
    let object = v.as_object().filter(|o| o.len() == N)?;
    if !keys.iter().all(|k| object.contains_key(*k)) {
        return None;
    }
    Some(keys.map(|k| &object[k]))
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(String::from)
}

fn time(v: &Value) -> Option<String> {
    text(v).filter(|t| parse_rfc3339(t).is_some())
}

fn list<T>(v: &Value, read: impl Fn(&Value) -> Option<T>) -> Option<Vec<T>> {
    v.as_array()?.iter().map(read).collect()
}

/// An event of a known kind has to be complete: overlooked, it would be reported again.
fn event(v: &Value) -> Option<Value> {
    let kind = v.as_object()?.get("kind").and_then(Value::as_str);
    if kind == Some(CARD_EVENT) || kind == Some(BRANCH_EVENT) {
        let [_, key, at] = values(v, ["kind", "key", "at"])?;
        time(at)?;
        let key = key.as_str()?;
        if kind == Some(BRANCH_EVENT) {
            stall_of(key)?;
        }
    }
    Some(v.clone())
}

/// The key of a [`BRANCH_EVENT`]: the Task and its last activity in epoch seconds.
fn stall_key(task: &str, last_activity: i64) -> String {
    format!("{task}@{last_activity}")
}

fn stall_of(key: &str) -> Option<(&str, i64)> {
    let (task, last_activity) = key.rsplit_once('@')?;
    Some((task, last_activity.parse().ok()?))
}

impl Mark {
    fn read(v: &Value) -> Option<Self> {
        let [card_id, progress_at, status, from, light, reason, notes, history, at] = values(
            v,
            [
                "cardId",
                "progressAt",
                "status",
                "from",
                "light",
                "reason",
                "notes",
                "history",
                "at",
            ],
        )?;
        Some(Self {
            card_id: text(card_id)?,
            progress_at: time(progress_at)?,
            status: text(status)?,
            from: text(from)?,
            light: match (light.as_str(), reason.as_str()) {
                (Some(light @ ("Yellow" | RED)), Some(reason)) => {
                    Some((light.into(), reason.into()))
                }
                _ if light.is_null() && reason.is_null() => None,
                _ => return None,
            },
            notes: list(notes, text)?,
            history: list(history, text)?,
            at: time(at)?,
        })
    }

    fn to_json(&self) -> Value {
        json!({
            "cardId": self.card_id,
            "progressAt": self.progress_at,
            "status": self.status,
            "from": self.from,
            "light": self.light.as_ref().map(|(light, _)| light),
            "reason": self.light.as_ref().map(|(_, reason)| reason),
            "notes": self.notes,
            "history": self.history,
            "at": self.at,
        })
    }

    /// Whether this write reached the board: one replace writes all of it, so one
    /// part of it with its time is enough.
    fn is_on(&self, board: &Value) -> bool {
        let is = |v: &Value, key: &str, text: &str| v[key].as_str() == Some(text);
        let own = |v: &Value| is(v, "by", "monitor") && is(v, "at", &self.at);
        let entries = |card: &Value, key: &str| card[key].as_array().cloned().unwrap_or_default();
        let on_card = |card: &Value| {
            let is_lit = self.light.as_ref().is_some_and(|(light, reason)| {
                is(card, "light", light)
                    && is(card, "lightReason", reason)
                    && is(card, "updatedAt", &self.at)
            });
            is_lit
                || entries(card, "history").iter().any(|h| {
                    let note = h["note"].as_str().unwrap_or_default();
                    own(h) && self.history.iter().any(|text| note.starts_with(text))
                })
                || entries(card, "notes")
                    .iter()
                    .any(|n| own(n) && self.notes.iter().any(|text| is(n, "text", text)))
        };
        board["items"].as_array().is_some_and(|cards| {
            cards
                .iter()
                .any(|c| is(c, "id", &self.card_id) && on_card(c))
        })
    }
}

impl Marks {
    /// `None` if anything is missing, unknown, impossible or given twice.
    fn read(v: &Value) -> Option<Self> {
        let mut known = v.clone();
        let shown = known.as_object_mut()?.remove("shown");
        let [_, pending, written, red_starts, events, fix_cards] = values(
            &known,
            [
                "version",
                "pending",
                "written",
                "redStarts",
                "events",
                "fixCards",
            ],
        )?;
        let red_starts = list(red_starts, |v| {
            let [card_id, progress_at, status, since] =
                values(v, ["cardId", "progressAt", "status", "since"])?;
            Some(RedStart {
                card_id: text(card_id)?,
                progress_at: time(progress_at)?,
                status: text(status)?,
                since: time(since)?,
            })
        })?;
        let twice = |(n, r): (usize, &RedStart)| {
            red_starts[..n]
                .iter()
                .any(|other| other.card_id == r.card_id)
        };
        if red_starts.iter().enumerate().any(twice) {
            return None;
        }
        Some(Self {
            pending: list(pending, Mark::read)?,
            written: list(written, Mark::read)?,
            red_starts,
            events: list(events, event)?,
            fix_cards: fix_cards
                .as_array()
                .filter(|list| fixes(list).is_some())?
                .clone(),
            shown: match shown {
                Some(shown) => shown.as_array()?.clone(),
                None => Vec::new(),
            },
        })
    }

    fn to_text(&self) -> String {
        let marks = |list: &[Mark]| list.iter().map(Mark::to_json).collect::<Vec<_>>();
        let red_starts: Vec<Value> = self
            .red_starts
            .iter()
            .map(|r| {
                json!({
                    "cardId": r.card_id,
                    "progressAt": r.progress_at,
                    "status": r.status,
                    "since": r.since,
                })
            })
            .collect();
        let mut all = json!({
            "version": VERSION,
            "pending": marks(&self.pending),
            "written": marks(&self.written),
            "redStarts": red_starts,
            "events": self.events,
            "fixCards": self.fix_cards,
        });
        if !self.shown.is_empty() {
            all["shown"] = json!(self.shown);
        }
        format!("{all:#}\n")
    }

    /// Move the pending marks that are on the board to the written ones and drop the
    /// others. A card set to Red has been Red since that write, unless the same stall
    /// was Red before. A card set to Yellow is not Red any more.
    fn settle(&mut self, is_written: impl Fn(&Mark) -> bool) {
        for mark in std::mem::take(&mut self.pending) {
            if !is_written(&mark) {
                continue;
            }
            match &mark.light {
                Some((light, _)) if light == RED => {
                    self.start(&mark.card_id, &mark.progress_at, &mark.status, &mark.at);
                }
                Some(_) => self.red_starts.retain(|r| r.card_id != mark.card_id),
                None => {}
            }
            self.written.push(mark);
        }
    }

    fn fixes(&self) -> Vec<Fix> {
        fixes(&self.fix_cards).unwrap_or_default()
    }

    /// Note `fix`, in place of what was noted about the same event.
    fn set_fix(&mut self, fix: &Fix) {
        let is_same = |v: &Value| Fix::is_one(v) && v["commit"] == json!(fix.card.commit);
        match self.fix_cards.iter_mut().find(|v| is_same(v)) {
            Some(known) => *known = fix.to_json(),
            None => self.fix_cards.push(fix.to_json()),
        }
    }

    /// What is on the board was written, whatever was planned. A new card that is not
    /// there never was; one that was taken off is still to come back.
    fn settle_fixes(&mut self, is_there: impl Fn(&str) -> bool) {
        for mut fix in self.fixes() {
            let is_there = is_there(&fix.card.id());
            match fix.state {
                FixState::Pending | FixState::TakenOff if is_there => {
                    fix.state = FixState::Written;
                    self.set_fix(&fix);
                }
                FixState::Pending => {
                    let is_it = |v: &Value| *v == fix.to_json();
                    self.fix_cards.retain(|v| !is_it(v));
                }
                _ => {}
            }
        }
    }

    fn start(&mut self, card_id: &str, progress_at: &str, status: &str, since: &str) {
        let known = |r: &RedStart| r.is_stall_of(card_id, progress_at, status);
        if self.red_starts.iter().any(known) {
            return;
        }
        self.red_starts.retain(|r| r.card_id != card_id);
        self.red_starts.push(RedStart {
            card_id: card_id.into(),
            progress_at: progress_at.into(),
            status: status.into(),
            since: since.into(),
        });
    }
}

/// What to do about an unusable file. What it contains is never repeated.
fn unusable(problem: &str) -> PortError {
    PortError::Rejected(format!(
        "marks.json is {problem}. It holds since when cards have been red, which cannot be \
         worked out again; it was left as it is. Put back a good copy of it. Only if there is \
         none, move it away and run alert-monitor enable, which starts an empty one"
    ))
}

fn unavailable(what: &str) -> PortError {
    PortError::Unavailable(what.into())
}

/// `marks.json` as last read or saved.
#[derive(Debug, Clone)]
pub struct Memory {
    path: PathBuf,
    marks: Marks,
}

impl Memory {
    /// Make an empty file if there is none; a usable one is kept as it is. `true` if it
    /// was made.
    pub fn create(path: &Path) -> Result<bool, PortError> {
        if fs::symlink_metadata(path).is_ok() {
            return Self::load(path).map(|_| false);
        }
        let mut memory = Self {
            path: path.into(),
            marks: Marks::default(),
        };
        memory.save(Marks::default()).map(|()| true)
    }

    pub fn load(path: &Path) -> Result<Self, PortError> {
        let text = fs::read_to_string(path).map_err(|e| match e.kind() {
            ErrorKind::NotFound => PortError::Rejected(
                "marks.json is missing although the monitor is on. It holds since when cards \
                 have been red, which cannot be worked out again. Put it back if there is a \
                 copy; if there is none, run alert-monitor enable, which starts an empty one"
                    .into(),
            ),
            kind => unusable(&format!("not readable: {kind:?}")),
        })?;
        Self::parse(&text).map(|marks| Self {
            path: path.into(),
            marks,
        })
    }

    fn parse(text: &str) -> Result<Marks, PortError> {
        let v: Value =
            serde_json::from_str(text).map_err(|_| unusable("not readable: not valid JSON"))?;
        if v["version"].as_u64() != Some(VERSION) {
            return Err(unusable("written in an unknown format"));
        }
        // Reading keeps only one of two equal keys, which leaves less text.
        let length = |t: &str| t.split_whitespace().map(str::len).sum::<usize>();
        Marks::read(&v)
            .filter(|_| length(text) == length(&v.to_string()))
            .ok_or_else(|| unusable("not readable: not what the monitor writes"))
    }

    /// Replace the file. If that fails, both the file and `self` are as before.
    fn save(&mut self, marks: Marks) -> Result<(), PortError> {
        let text = marks.to_text();
        // Never leave a file behind that the next run refuses.
        if Self::parse(&text).as_ref() != Ok(&marks) {
            return Err(unavailable("marks.json was not changed: unusable content"));
        }
        replace_file(&self.path, &text)
            .map_err(|e| unavailable(&format!("marks.json cannot be written: {:?}", e.kind())))?;
        self.marks = marks;
        Ok(())
    }

    /// Remove the temporary files that ended runs left next to `marks.json`: only files
    /// named `marks.json.<pid>.tmp` for a process that does not exist any more. Returns
    /// what could not be done.
    pub fn remove_leftovers(&self) -> Vec<String> {
        let names = self.path.parent().zip(self.path.file_name());
        let Some((folder, own)) = names.and_then(|(d, n)| Some((d, n.to_str()?))) else {
            return Vec::new();
        };
        let is_leftover = |name: &str| {
            name.strip_prefix(own)
                .and_then(|n| n.strip_prefix('.'))
                .and_then(|n| n.strip_suffix(".tmp"))
                .and_then(|pid| Some((pid, pid.parse::<u32>().ok()?)))
                // Written the way the monitor writes it. 0 is never a program.
                .is_some_and(|(text, pid)| pid != 0 && pid.to_string() == text && !is_running(pid))
        };
        let entries = match fs::read_dir(folder) {
            Ok(entries) => entries,
            Err(e) => return vec![format!("no leftovers were removed: {:?}", e.kind())],
        };
        let mut problems = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str().filter(|n| is_leftover(n)) else {
                continue;
            };
            if !entry.file_type().is_ok_and(|t| t.is_file()) {
                continue;
            }
            if let Err(e) = fs::remove_file(entry.path()) {
                problems.push(format!("could not remove {name}: {:?}", e.kind()));
            }
        }
        problems
    }

    /// Finish what an interrupted write left open, by comparing with the board. It
    /// only reads the board. Without a readable board everything stays as it is.
    pub fn recover(&mut self, board: &Path) -> Result<(), PortError> {
        let settled = self.recovered(board)?;
        if settled.marks == self.marks {
            return Ok(());
        }
        self.save(settled.marks)
    }

    /// [`Self::recover`] without saving, for a dry run.
    pub fn recovered(&self, board: &Path) -> Result<Self, PortError> {
        let mut settled = self.clone();
        let states: Vec<FixState> = self.marks.fixes().iter().map(|f| f.state).collect();
        let is_open = !self.marks.pending.is_empty() || states.contains(&FixState::Pending);
        if !is_open && !states.contains(&FixState::TakenOff) {
            return Ok(settled);
        }
        let read = fs::read_to_string(board)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(t.trim_start_matches('\u{feff}')).ok())
            .filter(|b| b["items"].is_array());
        let board = match read {
            Some(board) => board,
            None if !is_open => return Ok(settled),
            None => {
                return Err(unavailable(
                    "an interrupted write cannot be finished: the board cannot be read. \
                     marks.json was left as it is",
                ))
            }
        };
        settled.marks.settle(|mark| mark.is_on(&board));
        let mut cards = board["items"].as_array().into_iter().flatten();
        let ids: Vec<&str> = cards.by_ref().filter_map(|c| c["id"].as_str()).collect();
        settled.marks.settle_fixes(|id| ids.contains(&id));
        Ok(settled)
    }

    /// The FIX cards the monitor opened, with all their times.
    pub fn fix_cards(&self) -> Vec<FixCardSpec> {
        self.marks.fixes().into_iter().map(|f| f.card).collect()
    }

    /// Note that these FIX cards are about to be taken off the board, with the notes they
    /// have by now.
    pub fn take_off(&mut self, cards: Vec<FixCardSpec>) -> Result<(), PortError> {
        if cards.is_empty() {
            return Ok(());
        }
        let mut marks = self.marks.clone();
        for card in cards {
            let state = FixState::TakenOff;
            marks.set_fix(&Fix { state, card });
        }
        self.save(marks)
    }

    /// Since when the card has been Red, if it is.
    pub fn red_since(&self, card_id: &str) -> Option<&str> {
        let of_card = |r: &&RedStart| r.card_id == card_id;
        self.marks
            .red_starts
            .iter()
            .find(of_card)
            .map(|r| r.since.as_str())
    }

    /// Note that `next` is about to replace `here` as what the board shows about the
    /// monitor; `None` is no such field. Until the next time both count as the monitor's:
    /// whether the board was written is not known for sure.
    pub fn note_shown(
        &mut self,
        here: Option<&Value>,
        next: Option<&Value>,
    ) -> Result<(), PortError> {
        let entry = |v: Option<&Value>| v.cloned().unwrap_or(Value::Null);
        let next = entry(next);
        let mut marks = self.marks.clone();
        marks.shown.retain(|v| *v == entry(here) && *v != next);
        marks.shown.push(next);
        self.save(marks)
    }

    /// Whether the monitor made the board show this about itself, or was about to.
    pub fn has_shown(&self, here: Option<&Value>) -> bool {
        match here {
            // The monitor writes no null: that is a person's.
            Some(Value::Null) => false,
            here => self.marks.shown.contains(here.unwrap_or(&Value::Null)),
        }
    }

    /// Everything the monitor wrote, oldest first.
    pub fn written(&self) -> &[Mark] {
        &self.marks.written
    }
}

impl StallMemory for Memory {
    fn is_reported(&self, task: &str, last_activity: i64, now: i64) -> bool {
        self.marks.events.iter().any(|e| {
            let key = e["key"].as_str().and_then(stall_of);
            e["kind"].as_str() == Some(BRANCH_EVENT)
                && key.is_some_and(|(of, at)| of == task && (last_activity..=now).contains(&at))
        })
    }

    fn check_recording(&mut self) -> Result<(), PortError> {
        self.save(self.marks.clone())
    }

    fn record_reported(
        &mut self,
        task: &str,
        last_activity: i64,
        at: &str,
    ) -> Result<(), PortError> {
        let mut marks = self.marks.clone();
        let key = stall_key(task, last_activity);
        marks
            .events
            .push(json!({ "kind": BRANCH_EVENT, "key": key, "at": at }));
        self.save(marks)
    }
}

/// Keeps what a tick records about itself until [`Self::save`]: the check is a success
/// only once `marks.json` is saved as well.
pub struct HeldState<S> {
    state: S,
    held: Option<Held>,
}

enum Held {
    Success(String),
    Degraded(String, String),
}

impl<S: MonitorStatePort> HeldState<S> {
    pub fn new(state: S) -> Self {
        Self { state, held: None }
    }

    /// Record what was kept, if anything.
    pub fn save(mut self) -> Result<(), PortError> {
        match self.held {
            Some(Held::Success(at)) => self.state.record_success_tick(&at),
            Some(Held::Degraded(at, reason)) => self.state.record_degraded_tick(&at, &reason),
            None => Ok(()),
        }
    }
}

/// Reading gives what is saved.
impl<S: MonitorStatePort> MonitorStatePort for HeldState<S> {
    fn last_success_tick(&self) -> Result<Option<String>, PortError> {
        self.state.last_success_tick()
    }
    fn record_success_tick(&mut self, at: &str) -> Result<(), PortError> {
        self.held = Some(Held::Success(at.into()));
        Ok(())
    }
    fn record_degraded_tick(&mut self, at: &str, reason: &str) -> Result<(), PortError> {
        self.held = Some(Held::Degraded(at.into(), reason.into()));
        Ok(())
    }
    fn degraded(&self) -> Result<Option<(String, String)>, PortError> {
        self.state.degraded()
    }
}

/// The clock of the board adapter: once [`Self::fix`]ed it stands still, so the board
/// and `marks.json` get the same time.
pub struct WriteClock {
    clock: Rc<dyn ClockPort>,
    fixed: RefCell<Option<String>>,
}

impl WriteClock {
    pub fn new(clock: Rc<dyn ClockPort>) -> Self {
        Self {
            clock,
            fixed: RefCell::default(),
        }
    }

    /// The time of the next write.
    fn fix(&self) -> String {
        let now = self.clock.now_rfc3339();
        *self.fixed.borrow_mut() = Some(now.clone());
        now
    }
}

impl ClockPort for WriteClock {
    fn now_rfc3339(&self) -> String {
        let fixed = self.fixed.borrow().clone();
        fixed.unwrap_or_else(|| self.clock.now_rfc3339())
    }
}

struct Pass {
    memory: Memory,
    /// The whole board as last read.
    cards: Vec<CardView>,
    /// Changes since then; `at` is not known yet.
    staged: Vec<Mark>,
    /// FIX cards to write, new or again.
    new_cards: Vec<FixCardSpec>,
    /// Saving `marks.json` failed.
    not_saved: bool,
}

/// The board `B`, with every write noted in `marks.json` before and after. Clones share
/// what was read, like those of `B`.
#[derive(Clone)]
pub struct MarkedBoard<B> {
    board: B,
    path: PathBuf,
    clock: Rc<WriteClock>,
    pass: Rc<RefCell<Pass>>,
}

impl<B> MarkedBoard<B> {
    /// `board` writes to `path` and takes its time from `clock`.
    pub fn new(board: B, path: &Path, clock: Rc<WriteClock>, memory: Memory) -> Self {
        Self {
            board,
            path: path.into(),
            clock,
            pass: Rc::new(RefCell::new(Pass {
                memory,
                cards: Vec::new(),
                staged: Vec::new(),
                new_cards: Vec::new(),
                not_saved: false,
            })),
        }
    }

    /// Whether `marks.json` could not be saved, before or after a write.
    pub fn is_not_saved(&self) -> bool {
        self.pass.borrow().not_saved
    }

    /// After a completed tick: forget the Red start of cards that left that stall, and
    /// note the cards that were Red already as seen since `now`. What this tick could
    /// not tell is kept.
    pub fn review(
        &self,
        outcome: &TickOutcome,
        baseline: &Baseline,
        now: &str,
    ) -> Result<(), PortError> {
        let pass = &mut *self.pass.borrow_mut();
        let cards = &pass.cards;
        let mut marks = pass.memory.marks.clone();
        let is_judged = |card: &CardView| {
            baseline.covers(&card.updated_at)
                && outcome.degraded.is_none()
                && !outcome.skipped.iter().any(|s| s.card_id == card.id)
        };
        let is_still_red = |card: &CardView| {
            let verdict = outcome.verdicts.verdicts.iter().find_map(|v| match v {
                Verdict::SetLight { card_id, light, .. } => (*card_id == card.id).then_some(*light),
            });
            match verdict {
                _ if card.light == RED => true,
                Some(light) => light == Light::Red,
                None => !is_judged(card),
            }
        };
        marks.red_starts.retain(|r| {
            cards.iter().any(|c| {
                // Whether an unreadable time is progress cannot be told.
                let is_unclear = parse_rfc3339(&c.updated_at).is_none()
                    && (&c.id, &c.status) == (&r.card_id, &r.status);
                is_unclear || (r.is_stall_of(&c.id, &c.updated_at, &c.status) && is_still_red(c))
            })
        });
        for card in cards {
            let is_unique = cards.iter().filter(|c| c.id == card.id).count() == 1;
            let is_followed =
                parse_rfc3339(&card.updated_at).is_some() && baseline.covers(&card.updated_at);
            if card.light == RED && is_unique && is_followed {
                marks.start(&card.id, &card.updated_at, &card.status, now);
            }
        }
        if marks == pass.memory.marks {
            return Ok(());
        }
        pass.save(marks)
    }
}

/// What the raw card says.
fn facts(card: &Value) -> CardFacts {
    let text = |v: &Value, key: &str| v[key].as_str().unwrap_or_default().to_string();
    let entries = |key: &str| card[key].as_array().map(Vec::as_slice).unwrap_or_default();
    let is_return = |h: &&Value| {
        ["In Review", "In QA"].contains(&text(h, "from").as_str())
            && ["Backlog", "Todo", "In Progress"].contains(&text(h, "to").as_str())
    };
    // A report counts until the card gets another status; it may come with the change.
    // Where it is only mentioned, it is not a report.
    let at = |v: &Value| parse_rfc3339(&text(v, "at"));
    let changed = entries("history")
        .iter()
        .filter(|h| text(h, "by") != "monitor" && h["from"] != h["to"])
        .filter_map(at)
        .max();
    let is_report = |v: &Value, key: &str| {
        text(v, key).trim_start().starts_with(RESLICE) && at(v).is_some() && at(v) >= changed
    };
    CardFacts {
        title: text(card, "title"),
        owner: text(card, "owner"),
        light_reason: text(card, "lightReason"),
        returned_count: u32::try_from(entries("history").iter().filter(is_return).count())
            .unwrap_or(u32::MAX),
        reslice_required: text(card, "lightReason").contains(RESLICE)
            || entries("notes").iter().any(|n| is_report(n, "text"))
            || entries("history").iter().any(|h| is_report(h, "note")),
    }
}

impl<B> EscalationPort for MarkedBoard<B> {
    fn facts(&self, card: &CardView) -> Result<CardFacts, PortError> {
        let board = fs::read_to_string(&self.path)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(t.trim_start_matches('\u{feff}')).ok())
            .ok_or_else(|| unavailable("the board cannot be read"))?;
        let mut same = board["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|c| c["id"].as_str() == Some(&card.id));
        match (same.next(), same.next()) {
            (Some(c), None)
                if c["light"].as_str() == Some(RED)
                    && c["status"].as_str() == Some(&card.status) =>
            {
                Ok(facts(c))
            }
            (Some(_), None) => Err(unavailable("the card was changed just now")),
            _ => Err(unavailable("the card is not on the board exactly once")),
        }
    }

    fn red_since(&self, card: &CardView) -> Option<String> {
        let marks = &self.pass.borrow().memory.marks;
        let this = |r: &&RedStart| r.is_stall_of(&card.id, &card.updated_at, &card.status);
        marks.red_starts.iter().find(this).map(|r| r.since.clone())
    }

    fn is_reported(&self, key: &EscalationKey) -> bool {
        let key = key.to_string();
        let marks = &self.pass.borrow().memory.marks;
        marks.events.iter().any(|e| {
            e["kind"].as_str() == Some(CARD_EVENT) && e["key"].as_str() == Some(key.as_str())
        })
    }

    fn check_recording(&mut self) -> Result<(), PortError> {
        let pass = &mut *self.pass.borrow_mut();
        let same = pass.memory.marks.clone();
        pass.save(same)
    }

    fn record_reported(&mut self, key: &EscalationKey, at: &str) -> Result<(), PortError> {
        let pass = &mut *self.pass.borrow_mut();
        let mut marks = pass.memory.marks.clone();
        marks
            .events
            .push(json!({ "kind": CARD_EVENT, "key": key.to_string(), "at": at }));
        pass.save(marks)
    }
}

impl<B> FixCardPort for MarkedBoard<B> {
    fn fix_cards(&self) -> Vec<KnownFixCard> {
        let marks = &self.pass.borrow().memory.marks;
        let is_recovery = |text: &String| text.starts_with(RECOVERED);
        let known = |fix: Fix| {
            let id = fix.card.id();
            let mut later = marks.written.iter().filter(|m| m.card_id == id);
            KnownFixCard {
                is_taken_off: fix.state == FixState::TakenOff,
                is_recovery_noted: fix.card.notes.iter().any(|n| is_recovery(&n.text))
                    || later.any(|m| m.notes.iter().any(is_recovery)),
                card: fix.card,
            }
        };
        marks.fixes().into_iter().map(known).collect()
    }
}

impl Pass {
    fn save(&mut self, marks: Marks) -> Result<(), PortError> {
        let saved = self.memory.save(marks);
        self.not_saved |= saved.is_err();
        saved
    }

    fn staged_for(&mut self, card_id: &str) -> Result<&mut Mark, PortError> {
        if let Some(at) = self.staged.iter().position(|m| m.card_id == card_id) {
            return Ok(&mut self.staged[at]);
        }
        // Not noted, not written.
        let card = self
            .cards
            .iter()
            .find(|c| c.id == card_id && parse_rfc3339(&c.updated_at).is_some())
            .ok_or_else(|| PortError::Rejected("the card was not read with a time".into()))?;
        self.staged.push(Mark {
            card_id: card.id.clone(),
            progress_at: card.updated_at.clone(),
            status: card.status.clone(),
            from: card.light.clone(),
            light: None,
            notes: Vec::new(),
            history: Vec::new(),
            at: String::new(),
        });
        let last = self.staged.len() - 1;
        Ok(&mut self.staged[last])
    }
}

impl<B: BoardReadPort> BoardReadPort for MarkedBoard<B> {
    fn cards(&self) -> Result<Vec<CardView>, PortError> {
        let cards = self.board.cards()?;
        let mut pass = self.pass.borrow_mut();
        pass.cards = cards.clone();
        pass.staged.clear();
        pass.new_cards.clear();
        Ok(cards)
    }
}

impl<B: BoardWritePort> BoardWritePort for MarkedBoard<B> {
    fn set_light(
        &mut self,
        card_id: &str,
        light: WritableLight,
        reason: &str,
    ) -> Result<(), PortError> {
        let name = match light {
            WritableLight::Yellow => "Yellow",
            WritableLight::Red => RED,
        };
        let mut pass = self.pass.borrow_mut();
        let mark = pass.staged_for(card_id)?;
        self.board.set_light(card_id, light, reason)?;
        mark.light = Some((name.into(), reason.into()));
        Ok(())
    }

    fn append_note(&mut self, card_id: &str, text: &str) -> Result<(), PortError> {
        let mut pass = self.pass.borrow_mut();
        let mark = pass.staged_for(card_id)?;
        self.board.append_note(card_id, text)?;
        mark.notes.push(text.into());
        Ok(())
    }

    fn append_history(&mut self, card_id: &str, note: &str) -> Result<(), PortError> {
        let mut pass = self.pass.borrow_mut();
        let mark = pass.staged_for(card_id)?;
        self.board.append_history(card_id, note)?;
        mark.history.push(note.into());
        Ok(())
    }

    fn create_fix_card(&mut self, fix: &FixCardSpec) -> Result<String, PortError> {
        let id = self.board.create_fix_card(fix)?;
        self.pass.borrow_mut().new_cards.push(fix.clone());
        Ok(id)
    }

    fn commit(&mut self) -> CommitReport {
        let pass = &mut *self.pass.borrow_mut();
        let mut staged = std::mem::take(&mut pass.staged);
        // Cards for which the board took nothing.
        staged.retain(|m| m.light.is_some() || !m.notes.is_empty() || !m.history.is_empty());
        let mut new_cards = std::mem::take(&mut pass.new_cards);
        if staged.is_empty() && new_cards.is_empty() {
            return self.board.commit();
        }
        let now = self.clock.fix();
        for mark in &mut staged {
            mark.at.clone_from(&now);
        }
        for card in &mut new_cards {
            let notes = card.notes.iter_mut().map(|n| &mut n.at);
            for at in notes.chain([&mut card.opened_at]) {
                at.get_or_insert_with(|| now.clone());
            }
        }
        // An earlier write may still be open if the board could not be read then.
        let noted = pass.memory.recovered(&self.path).and_then(|settled| {
            let mut marks = settled.marks;
            marks.pending = staged;
            for card in &new_cards {
                let is_known = |f: &Fix| f.card.commit == card.commit;
                // One that comes back stays noted as taken off until it is there.
                if !marks.fixes().iter().any(is_known) {
                    let (state, card) = (FixState::Pending, card.clone());
                    marks.set_fix(&Fix { state, card });
                }
            }
            pass.save(marks)
        });
        if let Err(e) = noted {
            return CommitReport {
                failure: Some(e),
                ..CommitReport::default()
            };
        }
        let mut report = self.board.commit();
        if report.conflict || report.failure.is_some() {
            // Nothing should be written; the board itself tells. If it cannot be read
            // now, the next run finishes this.
            let _ = pass.memory.recover(&self.path);
            return report;
        }
        let mut marks = pass.memory.marks.clone();
        let is_rejected = |card: &str| report.rejected.iter().any(|(id, _)| id == card);
        marks.settle(|m| !is_rejected(&m.card_id));
        marks.settle_fixes(|id| new_cards.iter().any(|c| c.id() == id) && !is_rejected(id));
        report.failure = pass.save(marks).err();
        report
    }
}
