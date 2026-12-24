//! Input of one monitor tick, assembled by the app layer from Ports.
use std::collections::BTreeMap;

/// Board status of a card, as far as the monitor needs to tell them apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardStatus {
    Backlog,
    Todo,
    InProgress,
    InReview,
    InQA,
    Done,
}

/// Warn/severe thresholds in minutes, supplied by the upper layer per card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Thresholds {
    pub warn_minutes: u64,
    pub severe_minutes: u64,
}

/// One card to judge. `age_minutes` is the time since `updatedAt` (now - updatedAt).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatchedCard {
    pub id: String,
    pub status: CardStatus,
    pub age_minutes: u64,
    pub thresholds: Thresholds,
}

/// CI conclusion of `main` for the merge commit of a PR.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MainCi {
    /// Not reported (yet).
    Unknown,
    Running,
    Green,
    Red,
}

/// PR facts needed to judge gate-red, mapped from the GitHub port by the app layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestSignal {
    pub number: u64,
    /// Branch name or path, matched against [`OwnerClaim::branch`].
    pub branch: String,
    pub url: String,
    pub merged_to_main: bool,
    pub main_ci: MainCi,
    pub main_ci_run_url: Option<String>,
}

/// Evidence that `owner` holds the branch (or worktree path) `branch`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnerClaim {
    pub branch: String,
    pub owner: String,
}

/// PR/CI signal of one card, the second stall signal next to its age.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrCi {
    /// Read successfully, nothing is moving: no PR, no checks, or checks concluded.
    NoProgress,
    /// CI is queued or in progress.
    Running,
    /// Could not be read. This is not evidence of a lack of progress.
    Unavailable,
}

/// The current continuous stretch of a card being Red.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RedSpell {
    /// When the card entered Red this time (Unix seconds). The same stretch must always
    /// give the same value: it identifies the escalation event.
    pub entered_at_epoch_secs: i64,
    /// Whole minutes spent Red so far.
    pub minutes: u64,
}

/// Time without real progress, next to the card's severe threshold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IdleAge {
    pub minutes: u64,
    pub severe_minutes: u64,
}

/// Facts for deciding whether one card has reached a no-retry position.
/// `None` means "not known", which is never read as evidence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EscalationCandidate {
    pub card_id: String,
    pub is_red: bool,
    pub red: Option<RedSpell>,
    pub pr_ci: PrCi,
    /// Whether a PR can still be rebased and retried; `Some(false)` when there is no PR.
    pub pr_rebasable: Option<bool>,
    /// Times this card was returned to development.
    pub returned_count: u32,
    pub reslice_required: bool,
    pub idle: Option<IdleAge>,
}

/// Point-in-time signals (board cards, PR/CI, thresholds). More fields land per task.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SignalSnapshot {
    pub cards: Vec<WatchedCard>,
    pub pull_requests: Vec<PullRequestSignal>,
    pub owner_claims: Vec<OwnerClaim>,
    /// PR/CI signal by card id. A card without an entry was not looked up and is
    /// judged on age alone, so a failed read must be entered as [`PrCi::Unavailable`].
    pub pr_ci: BTreeMap<String, PrCi>,
    pub escalation_candidates: Vec<EscalationCandidate>,
    /// Minutes a card must have been Red before it may be escalated. `None`: never
    /// escalate, report the candidates as lacking data.
    pub escalate_after_red_minutes: Option<u64>,
}
