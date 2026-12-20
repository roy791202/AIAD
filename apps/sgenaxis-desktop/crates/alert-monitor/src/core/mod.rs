//! monitor-core: pure judging engine (no I/O, no adapters).
pub mod rules;
pub mod snapshot;
pub mod verdict;

pub use snapshot::SignalSnapshot;
pub use verdict::TickVerdicts;

/// Judge one snapshot. Shell: returns no verdicts; rules arrive in later tasks.
pub fn judge(_snapshot: &SignalSnapshot) -> TickVerdicts {
    TickVerdicts::default()
}
