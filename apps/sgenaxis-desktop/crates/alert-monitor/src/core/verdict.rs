//! Output of one monitor tick: decisions only, no side effects.

/// Verdicts of a tick. Variants (SetLight, OpenFixCard, Escalate…) land in T02+.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TickVerdicts {}

impl TickVerdicts {
    pub fn is_empty(&self) -> bool {
        true
    }
}
