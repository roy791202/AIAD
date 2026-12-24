//! Input of one monitor tick, assembled by the app layer from Ports.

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

/// Point-in-time signals (board cards, thresholds). PR/CI signals land in later tasks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SignalSnapshot {
    pub cards: Vec<WatchedCard>,
}
