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

/// Level of a FIX card. A FIX card is always a Task.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixCardLevel {
    Task,
}

/// Light of a new FIX card. Deliberately only Red: never Blue or Done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixCardLight {
    Red,
}

/// Branch owner of a FIX card. `Unresolved` means leave `owner` unset and flag it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OwnerInference {
    Known(String),
    Unresolved,
}

/// Decision to open one FIX card for a gate-red leakage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixCardVerdict {
    pub pr_number: u64,
    pub level: FixCardLevel,
    pub light: FixCardLight,
    pub owner: OwnerInference,
    pub reason: String,
    /// Links the offending PR and CI run; flags an unresolved owner.
    pub note: String,
}

/// Verdicts of a tick. Further kinds (Escalate…) land in later tasks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TickVerdicts {
    pub verdicts: Vec<Verdict>,
    pub fix_cards: Vec<FixCardVerdict>,
}

impl TickVerdicts {
    pub fn is_empty(&self) -> bool {
        self.verdicts.is_empty() && self.fix_cards.is_empty()
    }
}
