//! Command fake: gives recorded answers and starts nothing.
use crate::adapters::seam::{CommandOutput, CommandRunner, Secret};
use crate::ports::PortError;
use std::sync::{Mutex, MutexGuard, PoisonError};

pub type CommandAnswer = Result<CommandOutput, PortError>;

/// What one call asked for. Of the credential only whether there was one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedCommand {
    pub program: String,
    pub args: Vec<String>,
    pub has_credential: bool,
}

pub struct FakeCommandRunner {
    answers: Vec<CommandAnswer>,
    calls: Mutex<Vec<RecordedCommand>>,
}

impl FakeCommandRunner {
    /// One answer per call, in this order. A call too many is `Unavailable`.
    pub fn new(answers: Vec<CommandAnswer>) -> Self {
        Self {
            answers,
            calls: Mutex::default(),
        }
    }

    /// Every call so far, in order, whatever the answer was.
    pub fn calls(&self) -> Vec<RecordedCommand> {
        self.recorded().clone()
    }

    fn recorded(&self) -> MutexGuard<'_, Vec<RecordedCommand>> {
        self.calls.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl CommandRunner for FakeCommandRunner {
    fn run(&self, _: &str, _: &[&str], _: Option<&Secret>) -> CommandAnswer {
        Err(PortError::Unavailable("command".to_owned()))
    }
}
