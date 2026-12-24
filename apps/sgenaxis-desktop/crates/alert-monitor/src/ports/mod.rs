//! Port contracts. Zero infrastructure imports.
//!
//! `BoardWritePort` is deliberately narrow: it cannot express Blue/Done, `status`
//! or `approvedBy` — the governance guarantee is structural, not by discipline.

use crate::core::snapshot::{CardStatus, Thresholds};
use std::fmt;
use std::time::Duration;

/// Failure of an outbound/inbound port call; adapters map their errors here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PortError {
    Unavailable(String),
    Rejected(String),
    /// A failure that cannot be told apart as one request's or everyone's.
    Unclassified(String),
}

impl fmt::Display for PortError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PortError::Unavailable(m) => write!(f, "port unavailable: {m}"),
            PortError::Rejected(m) => write!(f, "port rejected: {m}"),
            PortError::Unclassified(m) => write!(f, "port failed: {m}"),
        }
    }
}

impl std::error::Error for PortError {}

/// The only lights the monitor may write. No Blue/Green/Gray by construction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WritableLight {
    Yellow,
    Red,
}

/// Minimal FIX card request (always Red, level Task).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixCardSpec {
    pub title: String,
    pub owner: String,
    pub reason: String,
}

/// Read-only card view for judging.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardView {
    pub id: String,
    pub status: String,
    pub light: String,
    pub updated_at: String,
    /// The card's `prUrl` as written on the board; `None` means it has no PR.
    pub pr_url: Option<String>,
}

pub trait BoardReadPort {
    fn cards(&self) -> Result<Vec<CardView>, PortError>;
}

/// What a [`BoardWritePort::commit`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommitReport {
    /// `(card id, reason)` of cards left out of the batch; the others are unaffected.
    pub rejected: Vec<(String, String)>,
    /// Housekeeping problems that did not stop the write.
    pub warnings: Vec<String>,
    /// The board changed since it was read; nothing was written.
    pub conflict: bool,
    /// The batch could not be written at all.
    pub failure: Option<PortError>,
}

/// Writes are staged; nothing reaches the board before [`BoardWritePort::commit`].
pub trait BoardWritePort {
    fn set_light(
        &mut self,
        card_id: &str,
        light: WritableLight,
        reason: &str,
    ) -> Result<(), PortError>;
    fn append_note(&mut self, card_id: &str, text: &str) -> Result<(), PortError>;
    fn append_history(&mut self, card_id: &str, note: &str) -> Result<(), PortError>;
    /// Returns the new FIX card id.
    fn create_fix_card(&mut self, fix: &FixCardSpec) -> Result<String, PortError>;
    /// Write everything staged since the last read, in one atomic replace.
    fn commit(&mut self) -> CommitReport;
}

/// Aggregate CI/checks conclusion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CiState {
    /// No PR / no checks reported.
    None,
    /// Checks queued or in progress.
    Running,
    /// All checks concluded successfully.
    Green,
    /// At least one check failed.
    Red,
}

/// PR/CI facts for one branch. Carries no secrets by construction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHubStatus {
    pub pr_number: Option<u64>,
    pub pr_merged: bool,
    /// CI of the branch's PR head.
    pub ci: CiState,
    /// Some PR check is still queued or running, even if another already failed.
    pub checks_running: bool,
    /// `main` CI after the PR merged; `None` until merged or not yet known.
    pub main_ci_after_merge: Option<CiState>,
    /// PR author login: input for branch-owner inference.
    pub branch_owner: Option<String>,
}

/// PR/CI status; an `Err` is never a crash. `Unavailable` means GitHub as a whole
/// cannot be read right now, `Rejected` concerns this request only, and
/// `Unclassified` could be either.
pub trait GitHubStatusPort {
    fn ci_status(&self, branch: &str) -> Result<GitHubStatus, PortError>;
    /// The repository (`owner/name`) that [`Self::pr_status`] reads.
    fn repo(&self) -> &str;
    /// Status of pull request `number` of [`Self::repo`]. `main` CI is not part of it.
    fn pr_status(&self, number: u64) -> Result<GitHubStatus, PortError>;
    /// [`Self::pr_status`] that gives up after `limit` at the latest.
    fn pr_status_within(&self, number: u64, _limit: Duration) -> Result<GitHubStatus, PortError> {
        self.pr_status(number)
    }
}

/// Current time as RFC 3339 text (kept dependency-free in the shell).
pub trait ClockPort {
    fn now_rfc3339(&self) -> String;
}

pub trait NotifierPort {
    fn escalate(&mut self, message: &str) -> Result<(), PortError>;
}

pub trait MonitorStatePort {
    fn last_success_tick(&self) -> Result<Option<String>, PortError>;
    /// Also clears the degraded record.
    fn record_success_tick(&mut self, at: &str) -> Result<(), PortError>;
    /// A tick that could not read GitHub; the last success time does not move.
    fn record_degraded_tick(&mut self, at: &str, reason: &str) -> Result<(), PortError>;
    /// `(time, reason)` of the latest tick, if it was degraded.
    fn degraded(&self) -> Result<Option<(String, String)>, PortError>;
}

/// Warn/severe thresholds depend on the card status; values come from configuration.
pub trait ThresholdConfigPort {
    fn thresholds(&self, status: CardStatus) -> Thresholds;
    /// Time all GitHub queries of one tick may take together.
    fn github_budget_seconds(&self) -> u64;
}

/// Smallest usable tick budget: one full-length query.
pub const MIN_GITHUB_BUDGET_SECONDS: u64 = 30;

/// What starts a tick (scheduler, manual…). Returns when a tick should run.
pub trait TickTriggerPort {
    fn wait_for_tick(&mut self) -> Result<(), PortError>;
}
