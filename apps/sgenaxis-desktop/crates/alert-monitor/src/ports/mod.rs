//! Port contracts. Zero infrastructure imports.
//!
//! `BoardWritePort` is deliberately narrow: it cannot express Blue/Done, `status`
//! or `approvedBy` — the governance guarantee is structural, not by discipline.

use crate::core::rules::branch_task::{Branch, MainTask};
use crate::core::snapshot::{CardStatus, Thresholds};
use crate::core::verdict::EscalationKey;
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchScan {
    /// Every Task on the board of `main`, whatever its status.
    pub tasks: Vec<MainTask>,
    /// Every branch with commits that `main` does not have, and those without that
    /// may still say something about their Task (see `drop_unstarted`).
    pub branches: Vec<Branch>,
    /// Branches of GitHub this computer cannot keep next to the others. What is known
    /// about them may be wrong or missing, so nothing can be said about their Tasks.
    pub skipped: Vec<Skipped>,
    /// Task cards of `main` that lack a field; their id or, without one, their place.
    pub unusable_cards: Vec<String>,
}

/// A branch of GitHub that was left out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    pub name: String,
    /// The Task its name alone points to.
    pub task: Option<String>,
}

/// The branches of the project, here and on GitHub.
pub trait BranchPort {
    /// An `Err` means nothing is known, never that there are no branches.
    fn scan(&self) -> Result<BranchScan, PortError>;
    /// Whether `commit` is `tip` or one of its ancestors; `None` if this computer
    /// does not have both.
    fn contains(&self, tip: &str, commit: &str) -> Result<Option<bool>, PortError>;
    /// The last commit of the branch on this computer, which may not be the one that
    /// [`Self::scan`] gives. `None` if it is not here or has no commits of its own.
    fn local_tip(&self, _branch: &str) -> Result<Option<String>, PortError> {
        Err(PortError::Unavailable("not known".into()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullState {
    Open,
    Merged,
    /// Closed without merging.
    Closed,
}

/// A pull request as the list of GitHub has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequest {
    pub number: u64,
    pub title: String,
    pub state: PullState,
    pub draft: bool,
    /// Branch name in `head_repo`.
    pub branch: String,
    pub head_sha: String,
    /// `None` if that repository was deleted.
    pub head_repo: Option<String>,
    /// The repository it is a pull request of.
    pub base_repo: String,
    /// RFC 3339.
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullPage {
    pub pulls: Vec<PullRequest>,
    pub is_last: bool,
}

pub trait PullRequestPort {
    /// Page `page`, from 1, of the pull requests in any state, the last updated
    /// first; with `branch` only those from a branch of that name. Gives up after
    /// `limit` at the latest. A page is complete or an error.
    fn pulls(
        &self,
        branch: Option<&str>,
        page: u32,
        limit: Duration,
    ) -> Result<PullPage, PortError>;
}

/// Current time as RFC 3339 text (kept dependency-free in the shell).
pub trait ClockPort {
    fn now_rfc3339(&self) -> String;
}

/// `Rejected` may concern this message only; after any other error the next one would
/// most likely fail as well.
pub trait NotifierPort {
    fn escalate(&mut self, message: &str) -> Result<(), PortError>;
    /// `text` as it may be printed: without the secrets of this notifier.
    fn redacted(&self, text: &str) -> String;
}

/// What the board says about a card besides its light, as written there.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CardFacts {
    pub title: String,
    pub owner: String,
    pub light_reason: String,
    /// Times it went back from review or QA to development.
    pub returned_count: u32,
    pub reslice_required: bool,
}

/// What has to be known, and must not be lost, to notify a person once per event.
pub trait EscalationPort {
    /// An `Err` also if the card is no longer Red or has another status than `card`.
    fn facts(&self, card: &CardView) -> Result<CardFacts, PortError>;
    /// Since when this very stall of the card has been Red (RFC 3339).
    fn red_since(&self, card: &CardView) -> Option<String>;
    fn is_reported(&self, key: &EscalationKey) -> bool;
    /// Whether [`Self::record_reported`] can work now.
    fn check_recording(&mut self) -> Result<(), PortError>;
    /// Remember for good that somebody was notified. An `Err` means it is not remembered.
    fn record_reported(&mut self, key: &EscalationKey, at: &str) -> Result<(), PortError>;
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
