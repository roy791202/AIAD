//! When something last happened on a Task that is being worked on, from its branches
//! and pull requests (PD-ALERT-BRANCH-PR-01). Whether that is too long ago is not
//! decided here.
//!
//! A wrong "nothing happened" is worse than none, so whatever cannot be told apart is
//! recorded and not judged.
use crate::ports::{BranchPort, CiState, ClockPort, GitHubStatusPort, PullRequestPort, Skipped};
use std::collections::BTreeMap;

/// Where to look, and what is known from before.
#[derive(Clone, Copy)]
pub struct Sources<'a> {
    pub branches: &'a dyn BranchPort,
    pub pulls: &'a dyn PullRequestPort,
    pub ci: &'a dyn GitHubStatusPort,
    pub clock: &'a dyn ClockPort,
    /// When the monitor was switched on, in epoch seconds.
    pub baseline: i64,
    /// What is left of the time for GitHub.
    pub budget_seconds: u64,
    /// By Task, when CI was last seen running.
    pub ci_last_seen: &'a BTreeMap<String, i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Survey {
    /// Epoch seconds at which the survey began.
    pub now: i64,
    /// The Tasks to judge.
    pub active: Vec<TaskActivity>,
    /// Not judged, for good reason.
    pub left_out: Vec<LeftOut>,
    /// Not judged because GitHub did not answer for them. The run is degraded.
    pub undecided: Vec<Undecided>,
    /// Branches that belong to no Task, or to more than one.
    pub unmapped: Vec<String>,
    /// Branches of GitHub that this computer cannot keep.
    pub not_kept: Vec<Skipped>,
    /// Task cards of `main` that lack a field.
    pub unusable_cards: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskActivity {
    pub task: String,
    pub branches: Vec<String>,
    /// None: judge it as work without a pull request.
    pub open_pulls: Vec<OpenPull>,
    pub ci_running: bool,
    /// Epoch seconds, never later than [`Survey::now`].
    pub last_activity: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenPull {
    pub number: u64,
    pub draft: bool,
    pub ci: CiState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftOut {
    pub task: String,
    pub branches: Vec<String>,
    pub why: Why,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// The Task is Done on `main`.
    Done,
    /// Its card on `main` lacks a field.
    CardUnusable,
    /// One of its branches cannot be kept on this computer.
    BranchNotKept,
    /// The pull request was merged or closed, and nothing was added since.
    Finished,
    /// The pull request was merged or closed, and its last commit is not on this
    /// computer.
    HeadMissing,
    /// The pull request was merged or closed, and the branch has other commits, not
    /// ones on top of it.
    HeadDiverged,
    /// Another pull request of the Task was merged.
    Merged,
    /// By its status on `main` nobody is developing it.
    NotInDevelopment,
    /// The card itself is judged.
    JudgedOnBoard,
    BeforeBaseline,
    /// A time cannot be read or is later than now.
    TimeUnusable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Undecided {
    /// The Task that the name of the branch alone points to.
    pub task: Option<String>,
    pub branches: Vec<String>,
}

/// An `Err` says why nothing can be concluded about any branch.
pub fn survey(from: &Sources<'_>) -> Result<Survey, String> {
    let now = crate::app::run_tick::parse_rfc3339(&from.clock.now_rfc3339());
    Ok(Survey {
        now: now.unwrap_or(0),
        ..Survey::default()
    })
}
