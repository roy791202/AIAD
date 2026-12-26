//! `branches.json`: the Tasks whose branches or pull requests stand still, and what was
//! not judged and why (PD-ALERT-BRANCH-STALL-01). Nothing of it goes to the board.
//!
//! It holds the latest result only. If nothing could be concluded, the earlier one
//! stays, with the time and the reason, so that it never looks as if nothing stood
//! still. Titles of pull requests and cards are not kept.
use crate::adapters::clock::utc_rfc3339;
use crate::adapters::config::replace_file;
use crate::app::branch_watch::{OpenPull, Stalled, Survey};
use crate::app::run_tick::parse_rfc3339;
use crate::core::verdict::Light;
use crate::ports::{CiState, PortError};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

/// Most names listed of branches that belong to no Task.
const MOST_UNMAPPED: usize = 100;

const NO_ANSWER: &str = "GitHub gave no answer about this";

/// The content of the file. [`Results::default`] is one in which nothing is known yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Results(Value);

/// Why there is no content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoResults {
    /// Never written.
    Missing,
    Damaged,
    /// It is there and may hold a result.
    Unreadable(ErrorKind),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    /// Stalled Tasks and how many of them are red; `None` if never judged.
    pub stalled: Option<(usize, usize)>,
    pub undecided: usize,
    /// When the branches were last judged.
    pub checked_at: Option<String>,
    /// When and why they could not be judged since.
    pub not_refreshed: Option<(String, String)>,
}

/// One line for the Owner.
impl fmt::Display for Summary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (&self.stalled, &self.checked_at) {
            (Some((all, red)), Some(at)) => write!(f, "{all}, of them red: {red} (at {at})")?,
            _ => f.write_str("not known yet")?,
        }
        if self.undecided > 0 {
            write!(f, "; no answer from GitHub about {} more", self.undecided)?;
        }
        if let Some((at, why)) = &self.not_refreshed {
            write!(f, "; NOT REFRESHED at {at}: {why}")?;
        }
        Ok(())
    }
}

impl Default for Results {
    fn default() -> Self {
        Self(json!({
            "checkedAt": null,
            "notRefreshed": null,
            // Not an empty list: that would say that nothing stands still.
            "stalled": null,
            "undecided": [],
            "notJudged": [],
            "unmapped": { "count": 0, "branches": [] },
            "notKept": [],
            "unusableCards": [],
            "ciLastSeen": {},
        }))
    }
}

fn utc(epoch: i64) -> String {
    utc_rfc3339(u64::try_from(epoch).unwrap_or(0))
}

impl Results {
    pub fn load(path: &Path) -> Result<Self, NoResults> {
        let text = match fs::read(path) {
            Ok(bytes) => String::from_utf8(bytes).map_err(|_| NoResults::Damaged)?,
            Err(e) if e.kind() == ErrorKind::NotFound => return Err(NoResults::Missing),
            Err(e) => return Err(NoResults::Unreadable(e.kind())),
        };
        let content = serde_json::from_str(&text).map_err(|_| NoResults::Damaged)?;
        let results = Self(content);
        results.check().ok_or(NoResults::Damaged)?;
        Ok(results)
    }

    pub fn save(&self, path: &Path) -> Result<(), PortError> {
        replace_file(path, &format!("{:#}\n", self.0)).map_err(|e| {
            PortError::Unavailable(format!("branches.json cannot be written: {:?}", e.kind()))
        })
    }

    /// `None` if anything that is read again later is missing or impossible.
    fn check(&self) -> Option<()> {
        self.summary()?;
        let seen = self.0.get("ciLastSeen")?.as_object()?;
        let is_time = |v: &Value| v.as_str().and_then(parse_rfc3339).is_some();
        seen.values().all(is_time).then_some(())
    }

    fn summary(&self) -> Option<Summary> {
        let is_red = |entry: &Value| match entry.get("light")?.as_str()? {
            "Yellow" => Some(false),
            "Red" => Some(true),
            _ => None,
        };
        let stalled = match self.0.get("stalled")? {
            Value::Null => None,
            list => {
                let lights: Option<Vec<bool>> = list.as_array()?.iter().map(is_red).collect();
                let lights = lights?;
                Some((lights.len(), lights.iter().filter(|red| **red).count()))
            }
        };
        let checked_at = match self.0.get("checkedAt")? {
            Value::Null => None,
            at => Some(at.as_str()?.to_string()),
        };
        if stalled.is_some() != checked_at.is_some() {
            return None;
        }
        let text = |v: &Value, key: &str| Some(v.get(key)?.as_str()?.to_string());
        let not_refreshed = match self.0.get("notRefreshed")? {
            Value::Null => None,
            why => Some((text(why, "at")?, text(why, "reason")?)),
        };
        Some(Summary {
            stalled,
            undecided: self.0.get("undecided")?.as_array()?.len(),
            checked_at,
            not_refreshed,
        })
    }

    pub fn summarize(&self) -> Summary {
        self.summary().expect("checked when it was made")
    }

    /// By Task, when CI was last seen running, in epoch seconds.
    pub fn ci_last_seen(&self) -> BTreeMap<String, i64> {
        let seen = self.0["ciLastSeen"].as_object();
        seen.into_iter()
            .flatten()
            .filter_map(|(task, at)| Some((task.clone(), parse_rfc3339(at.as_str()?)?)))
            .collect()
    }

    /// The same result; nothing newer is known since `at`.
    pub fn not_refreshed(mut self, at: &str, reason: &str) -> Self {
        self.0["notRefreshed"] = json!({ "at": at, "reason": reason });
        self
    }

    /// A new result in place of this one, of which only the times of CI are used.
    pub fn refreshed(&self, found: &Survey, stalled: &[Stalled<'_>]) -> Self {
        let entry = |s: &Stalled<'_>| {
            let pull =
                |p: &OpenPull| json!({ "number": p.number, "draft": p.draft, "ci": ci_name(p.ci) });
            json!({
                "task": s.work.task,
                "branches": s.work.branches,
                "pullRequests": s.work.open_pulls.iter().map(pull).collect::<Vec<_>>(),
                "lastActivityAt": utc(s.work.last_activity),
                "idleMinutes": s.idle_minutes,
                "light": match s.light {
                    Light::Yellow => "Yellow",
                    Light::Red => "Red",
                },
            })
        };
        let undecided = found.undecided.iter();
        let undecided =
            undecided.map(|u| json!({ "task": u.task, "branches": u.branches, "why": NO_ANSWER }));
        let left_out = found.left_out.iter();
        let left_out = left_out
            .map(|l| json!({ "task": l.task, "branches": l.branches, "why": l.why.to_string() }));
        let not_kept = found.not_kept.iter();
        let not_kept = not_kept.map(|s| json!({ "branch": s.name, "task": s.task }));
        let unmapped = &found.unmapped;
        Self(json!({
            "checkedAt": utc(found.now),
            "notRefreshed": null,
            "stalled": stalled.iter().map(entry).collect::<Vec<_>>(),
            "undecided": undecided.collect::<Vec<_>>(),
            "notJudged": left_out.collect::<Vec<_>>(),
            "unmapped": {
                "count": unmapped.len(),
                "branches": unmapped.iter().take(MOST_UNMAPPED).collect::<Vec<_>>(),
            },
            "notKept": not_kept.collect::<Vec<_>>(),
            "unusableCards": found.unusable_cards,
            "ciLastSeen": self.ci_times(found),
        }))
    }

    /// Of the Tasks that still have a branch or an open pull request.
    fn ci_times(&self, found: &Survey) -> Map<String, Value> {
        let active = found.active.iter().map(|t| &t.task);
        let left_out = found.left_out.iter().map(|t| &t.task);
        let undecided = found.undecided.iter().filter_map(|t| t.task.as_ref());
        let known: BTreeSet<&String> = active.chain(left_out).chain(undecided).collect();
        let mut seen = self.ci_last_seen();
        seen.retain(|task, at| known.contains(task) && *at <= found.now);
        let running = found.active.iter().filter(|t| t.ci_running);
        seen.extend(running.map(|t| (t.task.clone(), found.now)));
        let as_text = |(task, at): (String, i64)| (task, utc(at).into());
        seen.into_iter().map(as_text).collect()
    }
}

fn ci_name(ci: CiState) -> &'static str {
    match ci {
        CiState::Green => "green",
        CiState::Red => "red",
        CiState::Running => "running",
        CiState::None => "none",
    }
}
