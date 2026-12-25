//! `NotifierPort` adapter over the existing Telegram channel (plain text, no buttons).
//!
//! The wire transport is abstracted as [`TelegramChannel`] and injected, so this
//! adapter holds no token. Secrets registered at construction are never sent and
//! are scrubbed from any error text. Delivery failures return `Err`, never panic.

use crate::ports::{NotifierPort, PortError};

/// Failure reported by the underlying channel transport.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChannelError {
    Unavailable(String),
    Rejected(String),
}

/// Sends one plain-text message. Implementations must not add markup or buttons.
pub trait TelegramChannel {
    fn send_text(&mut self, text: &str) -> Result<(), ChannelError>;
}

const REDACTED: &str = "[redacted]";

pub struct TelegramNotifier<C: TelegramChannel> {
    channel: C,
    secrets: Vec<String>,
}

impl<C: TelegramChannel> TelegramNotifier<C> {
    /// `secrets`: values (token etc.) that must never leave in a message or error.
    pub fn new(channel: C, secrets: Vec<String>) -> Self {
        let secrets = secrets.into_iter().filter(|s| !s.is_empty()).collect();
        Self { channel, secrets }
    }

    pub fn channel(&self) -> &C {
        &self.channel
    }

    fn scrub(&self, text: &str) -> String {
        self.secrets
            .iter()
            .fold(text.to_string(), |acc, s| acc.replace(s.as_str(), REDACTED))
    }
}

impl<C: TelegramChannel> NotifierPort for TelegramNotifier<C> {
    fn escalate(&mut self, message: &str) -> Result<(), PortError> {
        if message.trim().is_empty() {
            return Err(PortError::Rejected("empty message".to_string()));
        }
        if self.secrets.iter().any(|s| message.contains(s.as_str())) {
            return Err(PortError::Rejected(
                "message contains a secret; not sent".to_string(),
            ));
        }
        self.channel.send_text(message).map_err(|e| match e {
            ChannelError::Unavailable(m) => PortError::Unavailable(self.scrub(&m)),
            ChannelError::Rejected(m) => PortError::Rejected(self.scrub(&m)),
        })
    }

    fn redacted(&self, text: &str) -> String {
        self.scrub(text)
    }
}

/// Test fake (also for T13): records pushes; `fail_next` fails exactly one call.
#[derive(Debug, Default)]
pub struct RecordingNotifier {
    pushed: Vec<String>,
    fail_next: bool,
}

impl RecordingNotifier {
    pub fn fail_next(&mut self) {
        self.fail_next = true;
    }

    pub fn pushed(&self) -> &[String] {
        &self.pushed
    }
}

impl NotifierPort for RecordingNotifier {
    fn escalate(&mut self, message: &str) -> Result<(), PortError> {
        if self.fail_next {
            self.fail_next = false;
            return Err(PortError::Unavailable("telegram down (fake)".to_string()));
        }
        self.pushed.push(message.to_string());
        Ok(())
    }

    fn redacted(&self, text: &str) -> String {
        text.to_string()
    }
}
