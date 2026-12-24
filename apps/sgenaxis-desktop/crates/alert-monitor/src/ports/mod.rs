//! Port contracts. Zero infrastructure imports.
//!
//! `BoardWritePort` is deliberately narrow: it cannot express Blue/Done, `status`
//! or `approvedBy` — the governance guarantee is structural, not by discipline.

use crate::core::snapshot::{CardStatus, Thresholds};
use std::fmt;

/// Failure of an outbound/inbound port call; adapters map their errors here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PortError {
    Unavailable(String),
    Rejected(String),
}

impl fmt::Display for PortError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PortError::Unavailable(m) => write!(f, "port unavailable: {m}"),
            PortError::Rejected(m) => write!(f, "port rejected: {m}"),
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
    /// `main` CI after the PR merged; `None` until merged or not yet known.
    pub main_ci_after_merge: Option<CiState>,
    /// PR author login: input for branch-owner inference.
    pub branch_owner: Option<String>,
}

/// PR/CI status of a branch; `Err(Unavailable)` means degrade, never crash.
pub trait GitHubStatusPort {
    fn ci_status(&self, branch: &str) -> Result<GitHubStatus, PortError>;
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
    fn record_success_tick(&mut self, at: &str) -> Result<(), PortError>;
}

/// Warn/severe thresholds depend on the card status; values come from configuration.
pub trait ThresholdConfigPort {
    fn thresholds(&self, status: CardStatus) -> Thresholds;
}

/// What starts a tick (scheduler, manual…). Returns when a tick should run.
pub trait TickTriggerPort {
    fn wait_for_tick(&mut self) -> Result<(), PortError>;
}
