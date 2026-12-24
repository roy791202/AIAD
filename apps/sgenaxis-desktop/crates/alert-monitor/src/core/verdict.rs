//! Output of one monitor tick: decisions only, no side effects.

/// Light the monitor may set. Deliberately has no Blue/Green: monitor never closes cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Light {
    Yellow,
    Red,
}

/// One decision about one card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// Set the card light; `reason` is monitor-authored text for the by:monitor note/history.
    SetLight {
        card_id: String,
        light: Light,
        reason: String,
    },
}

/// Verdicts of a tick. Further variants (OpenFixCard, Escalate…) land in later tasks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TickVerdicts {
    pub verdicts: Vec<Verdict>,
}

impl TickVerdicts {
    pub fn is_empty(&self) -> bool {
        self.verdicts.is_empty()
    }
}
