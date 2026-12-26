//! Web fake: gives recorded answers and connects to nothing.
use crate::adapters::seam::{HttpClient, HttpResponse, Secret};
use crate::ports::PortError;
use std::sync::{Mutex, MutexGuard, PoisonError};

pub type HttpAnswer = Result<HttpResponse, PortError>;

/// What one call asked for. Of the credential only whether there was one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedGet {
    pub url: String,
    pub has_credential: bool,
}

pub struct FakeHttpClient {
    answers: Vec<HttpAnswer>,
    calls: Mutex<Vec<RecordedGet>>,
}

impl FakeHttpClient {
    /// One answer per call, in this order. A call too many is `Unavailable`.
    pub fn new(answers: Vec<HttpAnswer>) -> Self {
        Self {
            answers,
            calls: Mutex::default(),
        }
    }

    /// Every call so far, in order, whatever the answer was.
    pub fn calls(&self) -> Vec<RecordedGet> {
        self.recorded().clone()
    }

    fn recorded(&self) -> MutexGuard<'_, Vec<RecordedGet>> {
        self.calls.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl HttpClient for FakeHttpClient {
    fn get(&self, url: &str, credential: Option<&Secret>) -> HttpAnswer {
        let mut calls = self.recorded();
        let answer = self.answers.get(calls.len()).cloned();
        calls.push(RecordedGet {
            url: url.to_owned(),
            has_credential: credential.is_some(),
        });
        answer.unwrap_or_else(|| Err(PortError::Unavailable("web".to_owned())))
    }
}
