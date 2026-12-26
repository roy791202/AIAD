//! monitor-core: pure judging engine (no I/O, no adapters).
pub mod rules;
pub mod snapshot;
pub mod verdict;

pub use snapshot::SignalSnapshot;
pub use verdict::TickVerdicts;

/// Judge one snapshot by running the rules: stall, gate-red and escalate.
pub fn judge(snapshot: &SignalSnapshot) -> TickVerdicts {
    let (escalations, escalation_gaps) = rules::escalate::judge_escalations(snapshot);
    TickVerdicts {
        verdicts: rules::stall::judge_stall(snapshot),
        fix_cards: rules::gatered::judge_gate_red(snapshot),
        escalations,
        escalation_gaps,
    }
}
