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
    fn run(&self, program: &str, args: &[&str], credential: Option<&Secret>) -> CommandAnswer {
        let mut calls = self.recorded();
        let answer = self.answers.get(calls.len()).cloned();
        calls.push(RecordedCommand {
            program: program.to_owned(),
            args: args.iter().map(|a| (*a).to_owned()).collect(),
            has_credential: credential.is_some(),
        });
        answer.unwrap_or_else(|| Err(PortError::Unavailable("command".to_owned())))
    }
}
