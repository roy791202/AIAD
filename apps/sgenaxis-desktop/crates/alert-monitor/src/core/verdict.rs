//! Output of one monitor tick: decisions only, no side effects.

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

/// Verdicts of a tick. Further kinds (SetLight, Escalate…) land in other tasks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TickVerdicts {
    pub fix_cards: Vec<FixCardVerdict>,
}

impl TickVerdicts {
    pub fn is_empty(&self) -> bool {
        self.fix_cards.is_empty()
    }
}
