//! `ScheduledTick`: driving adapter for an OS scheduled task (PD-ALERT-RUNTICK-01).
//!
//! The scheduler starts one process per period, so one launch fires exactly one
//! tick. Registering the Windows task is deployment work, not done here.
use crate::app::run_tick::{run_tick, TickOutcome};
use crate::ports::{
    BoardReadPort, BoardWritePort, ClockPort, GitHubStatusPort, MonitorStatePort, PortError,
    ThresholdConfigPort, TickTriggerPort,
};

#[derive(Debug, Default)]
pub struct ScheduledTick {
    fired: bool,
}

impl ScheduledTick {
    pub fn new() -> Self {
        Self::default()
    }

    /// Consume this launch's trigger and run one tick.
    pub fn run(
        &mut self,
        read: &dyn BoardReadPort,
        write: &mut dyn BoardWritePort,
        clock: &dyn ClockPort,
        thresholds: &dyn ThresholdConfigPort,
        github: &dyn GitHubStatusPort,
        state: &mut dyn MonitorStatePort,
    ) -> Result<TickOutcome, PortError> {
        self.wait_for_tick()?;
        Ok(run_tick(read, write, clock, thresholds, github, state))
    }
}

impl TickTriggerPort for ScheduledTick {
    fn wait_for_tick(&mut self) -> Result<(), PortError> {
        if self.fired {
            return Err(PortError::Unavailable(
                "tick already fired; the scheduler starts the next one".into(),
            ));
        }
        self.fired = true;
        Ok(())
    }
}
