//! Main switch and baseline (PD-ALERT-BASELINE-01): turning the monitor on records
//! the time, and only cards with progress since then are judged.
//!
//! A baseline that is missing, damaged or in the future is an error. It is never
//! replaced by a default, which would mark every old card at once.
use crate::adapters::config::{read_switch, replace_file, write_switch, ConfigFile};
use crate::adapters::marks::Memory;
use crate::app::run_tick::parse_rfc3339;
use crate::ports::{BoardReadPort, CardView, ClockPort, PortError};
use serde_json::{json, Value};
use std::fmt;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

// Fixed text: what the file contains is never repeated.
fn unusable(problem: &str) -> PortError {
    PortError::Rejected(format!("baseline is {problem}"))
}

fn compact(json: &str) -> String {
    json.split_whitespace().collect()
}

fn epoch_now(clock: &dyn ClockPort) -> Result<(String, i64), PortError> {
    let now = clock.now_rfc3339();
    let epoch = parse_rfc3339(&now)
        .ok_or_else(|| PortError::Rejected("clock time is not RFC 3339".into()))?;
    Ok((now, epoch))
}

/// A usable baseline. [`Baseline::load`] is the only way to get one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Baseline {
    enabled_at: String,
    epoch: i64,
}

impl Baseline {
    pub fn load(path: &Path, clock: &dyn ClockPort) -> Result<Self, PortError> {
        let (_, now) = epoch_now(clock)?;
        let text = fs::read_to_string(path).map_err(|e| match e.kind() {
            ErrorKind::NotFound => unusable("missing"),
            kind => unusable(&format!("not readable: {kind:?}")),
        })?;
        let enabled_at = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| v.get("enabledAt")?.as_str().map(String::from))
            // Exactly the shape `enable` writes: a repeated key would hide a second time.
            .filter(|at| compact(&text) == compact(&json!({ "enabledAt": at }).to_string()))
            .ok_or_else(|| unusable("not readable: expected one enabledAt text"))?;
        let epoch = parse_rfc3339(&enabled_at).ok_or_else(|| unusable("not a time with offset"))?;
        if epoch > now {
            return Err(unusable("later than now"));
        }
        Ok(Self { enabled_at, epoch })
    }

    /// The recorded time, RFC 3339.
    pub fn enabled_at(&self) -> &str {
        &self.enabled_at
    }

    /// Whether a card with this time of progress is watched. A time that cannot be read
    /// is; the tick reports such a card as skipped.
    pub fn covers(&self, progress_at: &str) -> bool {
        parse_rfc3339(progress_at).map_or(true, |t| t >= self.epoch)
    }
}

/// Hides cards without progress since the baseline, so no judgement sees them.
/// A card whose time cannot be read is passed on; the tick reports it as skipped.
pub struct SinceBaseline<B> {
    inner: B,
    baseline: Baseline,
}

impl<B: BoardReadPort> SinceBaseline<B> {
    pub fn new(inner: B, baseline: Baseline) -> Self {
        Self { inner, baseline }
    }
}

impl<B: BoardReadPort> BoardReadPort for SinceBaseline<B> {
    fn cards(&self) -> Result<Vec<CardView>, PortError> {
        let mut cards = self.inner.cards()?;
        cards.retain(|c| self.baseline.covers(&c.updated_at));
        Ok(cards)
    }
}

/// What [`enable`] did; its text is meant for the Owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Enabled {
    /// Turned on; there was no earlier baseline.
    First,
    /// Turned on after it was off, with a new baseline.
    Again,
    /// Already on with a usable baseline; nothing was written.
    Unchanged,
    /// Already on with a usable baseline; only the missing `marks.json` was made.
    MemoryStarted,
    /// Already on, but the baseline was unusable; a new one was recorded.
    BaselineReplaced,
}

impl fmt::Display for Enabled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Enabled::First => "The monitor is on. Cards updated from now on are watched.",
            Enabled::Again => {
                "The monitor is on with a new baseline. Cards that stalled while it was off \
                 are no longer followed until they are updated again."
            }
            Enabled::Unchanged => "The monitor was already on. Its baseline is unchanged.",
            Enabled::MemoryStarted => {
                "The monitor was already on. Its baseline is unchanged. There was no \
                 marks.json; an empty one was made. For cards that are red now, the time \
                 counts from the next check that writes to the board."
            }
            Enabled::BaselineReplaced => {
                "The monitor was on without a usable baseline; a new one was recorded. Cards \
                 that stalled before now are no longer followed until they are updated again."
            }
        })
    }
}

/// Turn the monitor on. An empty `marks.json` is made next to the baseline if there is
/// none; an existing one is kept, and an unusable one refused. The baseline is written and read back before the switch
/// opens, so a failure at any step leaves it off, or refusing to judge.
pub fn enable(config: &Path, baseline: &Path, clock: &dyn ClockPort) -> Result<Enabled, PortError> {
    ConfigFile::load(config)?;
    let (now, _) = epoch_now(clock)?;
    let was_on = read_switch(config)?;
    let is_new_memory = Memory::create(&baseline.with_file_name("marks.json"))?;
    if was_on && Baseline::load(baseline, clock).is_ok() {
        return Ok(if is_new_memory {
            Enabled::MemoryStarted
        } else {
            Enabled::Unchanged
        });
    }
    // Turning off keeps the baseline, so an existing one means it was on before.
    let had_baseline = fs::symlink_metadata(baseline).is_ok();
    replace_file(baseline, &json!({ "enabledAt": now }).to_string())
        .map_err(|e| PortError::Unavailable(format!("write baseline: {:?}", e.kind())))?;
    Baseline::load(baseline, clock)?;
    if was_on {
        return Ok(Enabled::BaselineReplaced);
    }
    write_switch(config, true)?;
    Ok(if had_baseline {
        Enabled::Again
    } else {
        Enabled::First
    })
}

/// Turn the monitor off and keep the baseline. Other settings are not checked, so
/// it can always be turned off.
pub fn disable(config: &Path) -> Result<(), PortError> {
    write_switch(config, false)
}
