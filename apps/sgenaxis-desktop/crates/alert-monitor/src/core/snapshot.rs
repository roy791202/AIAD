//! Input of one monitor tick, assembled by the app layer from Ports.

/// Point-in-time signals (board cards, PR/CI, thresholds). Fields land in T02+.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SignalSnapshot {}
