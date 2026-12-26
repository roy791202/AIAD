//! Observe mode (PD-ALERT-OBSERVE-01): in place of the board writer, a recorder that
//! lists what would be marked in a file of its own. It holds the board only as a
//! reader, so nothing a tick does, now or in a later task, can reach the board.
//!
//! One entry per stall and light: the card, the time of its last real progress and
//! the light. Entries stay while their card is on the board.
use crate::adapters::config::replace_file;
use crate::app::run_tick::parse_rfc3339;
use crate::ports::{
    BoardReadPort, BoardWritePort, CardView, ClockPort, CommitReport, FixCardSpec, PortError,
    WritableLight,
};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::rc::Rc;

/// One stall seen at one light.
struct Entry {
    card_id: String,
    progress_at: String,
    light: String,
    reason: String,
    first_seen_at: String,
    last_seen_at: String,
}

impl Entry {
    /// `None` if anything is missing or impossible.
    fn read(v: &Value) -> Option<Self> {
        let text = |key: &str| v.get(key)?.as_str().map(String::from);
        let entry = Self {
            card_id: text("cardId")?,
            progress_at: text("progressAt")?,
            light: text("light")?,
            reason: text("reason")?,
            first_seen_at: text("firstSeenAt")?,
            last_seen_at: text("lastSeenAt")?,
        };
        let known = ["Yellow", "Red"].contains(&entry.light.as_str())
            && parse_rfc3339(&entry.progress_at).is_some();
        known.then_some(entry)
    }

    fn to_json(&self) -> Value {
        json!({
            "cardId": self.card_id,
            "progressAt": self.progress_at,
            "light": self.light,
            "reason": self.reason,
            "firstSeenAt": self.first_seen_at,
            "lastSeenAt": self.last_seen_at,
        })
    }

    fn is_same_stall(&self, other: &Self) -> bool {
        self.card_id == other.card_id
            && self.light == other.light
            && parse_rfc3339(&self.progress_at) == parse_rfc3339(&other.progress_at)
    }
}

/// What this tick has read and would mark; clones share it.
#[derive(Default)]
struct Pass {
    /// `(card id, time of last progress)` of the whole board as last read.
    cards: Vec<(String, String)>,
    /// `(card id, light, reason)`.
    marks: Vec<(String, &'static str, String)>,
}

/// Reads through to the board `B` and writes only to its own file.
#[derive(Clone)]
pub struct ObservedBoard<B> {
    board: B,
    record: PathBuf,
    clock: Rc<dyn ClockPort>,
    pass: Rc<RefCell<Pass>>,
}

impl<B: BoardReadPort> ObservedBoard<B> {
    pub fn new(board: B, record: impl Into<PathBuf>, clock: Rc<dyn ClockPort>) -> Self {
        Self {
            board,
            record: record.into(),
            clock,
            pass: Rc::default(),
        }
    }

    fn unavailable(&self, what: &str) -> PortError {
        let name = self.record.file_name().unwrap_or_default();
        PortError::Unavailable(format!("{} {what}", name.to_string_lossy()))
    }

    /// No file yet means nothing was seen; a damaged one is never started over,
    /// because the first-seen times in it cannot be recovered.
    fn load(&self) -> Result<Vec<Entry>, PortError> {
        let text = match fs::read_to_string(&self.record) {
            Ok(text) => text,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(self.unavailable(&format!("cannot be read: {:?}", e.kind()))),
        };
        serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| {
                v.get("cards")?
                    .as_array()?
                    .iter()
                    .map(Entry::read)
                    .collect()
            })
            .ok_or_else(|| self.unavailable("is damaged; it was left as it is"))
    }

    /// Record the marks of this pass; returns the ones that could not be placed.
    fn save(&self, pass: &Pass) -> Result<Vec<(String, String)>, PortError> {
        let mut entries = self.load()?;
        let now = self.clock.now_rfc3339();
        let before = entries.len();
        entries.retain(|e| pass.cards.iter().any(|(id, _)| *id == e.card_id));
        let mut changed = entries.len() != before;
        let mut rejected = Vec::new();
        for (card_id, light, reason) in &pass.marks {
            // The board writer refuses such a card, so it would not be marked.
            let mut same_id = pass.cards.iter().filter(|(id, _)| id == card_id);
            let (Some((_, progress_at)), None) = (same_id.next(), same_id.next()) else {
                rejected.push((card_id.clone(), "card id is not unique".into()));
                continue;
            };
            let seen = Entry {
                card_id: card_id.clone(),
                progress_at: progress_at.clone(),
                light: (*light).into(),
                reason: reason.clone(),
                first_seen_at: now.clone(),
                last_seen_at: now.clone(),
            };
            match entries.iter_mut().find(|e| e.is_same_stall(&seen)) {
                Some(known) => {
                    known.reason = seen.reason;
                    known.last_seen_at = seen.last_seen_at;
                }
                None => entries.push(seen),
            }
            changed = true;
        }
        if changed {
            let cards: Vec<Value> = entries.iter().map(Entry::to_json).collect();
            let text = format!("{:#}\n", json!({ "cards": cards }));
            replace_file(&self.record, &text)
                .map_err(|e| self.unavailable(&format!("cannot be written: {:?}", e.kind())))?;
        }
        Ok(rejected)
    }
}

impl<B: BoardReadPort> BoardReadPort for ObservedBoard<B> {
    fn cards(&self) -> Result<Vec<CardView>, PortError> {
        let cards = self.board.cards()?;
        *self.pass.borrow_mut() = Pass {
            cards: cards
                .iter()
                .map(|c| (c.id.clone(), c.updated_at.clone()))
                .collect(),
            marks: Vec::new(),
        };
        Ok(cards)
    }
}

impl<B: BoardReadPort> BoardWritePort for ObservedBoard<B> {
    fn set_light(
        &mut self,
        card_id: &str,
        light: WritableLight,
        reason: &str,
    ) -> Result<(), PortError> {
        let light = match light {
            WritableLight::Yellow => "Yellow",
            WritableLight::Red => "Red",
        };
        let mark = (card_id.to_string(), light, reason.to_string());
        self.pass.borrow_mut().marks.push(mark);
        Ok(())
    }

    fn append_note(&mut self, _card_id: &str, _text: &str) -> Result<(), PortError> {
        Ok(())
    }

    fn append_history(&mut self, _card_id: &str, _note: &str) -> Result<(), PortError> {
        Ok(())
    }

    /// No card is created; the id only satisfies the caller.
    fn create_fix_card(&mut self, _fix: &FixCardSpec) -> Result<String, PortError> {
        Ok("(observe mode: not created)".into())
    }

    fn commit(&mut self) -> CommitReport {
        let pass = self.pass.borrow();
        match self.save(&pass) {
            Ok(rejected) => CommitReport {
                rejected,
                ..CommitReport::default()
            },
            Err(e) => CommitReport {
                failure: Some(e),
                ..CommitReport::default()
            },
        }
    }
}
