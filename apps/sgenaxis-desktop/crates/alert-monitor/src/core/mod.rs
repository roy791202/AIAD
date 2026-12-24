//! monitor-core: pure judging engine (no I/O, no adapters).
pub mod rules;
pub mod snapshot;
pub mod verdict;

pub use snapshot::SignalSnapshot;
pub use verdict::TickVerdicts;

/// Judge one snapshot by running the rules: basic stall and gate-red.
pub fn judge(snapshot: &SignalSnapshot) -> TickVerdicts {
    TickVerdicts {
        verdicts: rules::stall::judge_stall(snapshot),
        fix_cards: rules::gatered::judge_gate_red(snapshot),
    }
}
