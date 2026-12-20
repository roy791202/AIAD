//! run-tick orchestration. Shell only; behavior arrives in T03.
use crate::core::TickVerdicts;
use crate::ports::{BoardReadPort, BoardWritePort, ClockPort, ThresholdConfigPort};

/// Result of one tick.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TickOutcome {
    pub verdicts: TickVerdicts,
}

/// Run one tick against injected ports. Not implemented in the shell task.
pub fn run_tick(
    _read: &dyn BoardReadPort,
    _write: &mut dyn BoardWritePort,
    _clock: &dyn ClockPort,
    _thresholds: &dyn ThresholdConfigPort,
) -> TickOutcome {
    unimplemented!("PD-ALERT-RUNTICK-01")
}
