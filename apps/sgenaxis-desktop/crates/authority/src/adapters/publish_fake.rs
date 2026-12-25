//! Publish executor fake: remembers what would have been published, and reaches nothing.
#![allow(unused)] // until it is implemented
use crate::core::contracts::AuthorizedPublish;
use crate::ports::{PortError, PublishExecutorPort, PublishReceipt};

/// What one call asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishCall {
    pub asset_id: String,
    pub channel: String,
    pub version: String,
    pub digest: String,
}

/// How every call is answered that does not have to be refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PublishAnswer {
    /// Publishes and says so.
    Publish,
    /// Certainly did nothing.
    Reject,
    /// Did nothing, but the caller cannot know.
    UnavailableNotPublished,
    /// Published, but the caller cannot know.
    UnavailablePublished,
    /// Publishes, and reports this instead of what it did.
    Report(PublishReceipt),
}

pub struct FakePublishExecutor {
    digest: String,
    answer: PublishAnswer,
    calls: Vec<PublishCall>,
    published: Vec<PublishCall>,
}

impl FakePublishExecutor {
    /// `digest` is what the content to be published has now, for every asset.
    pub fn new(digest: impl Into<String>) -> Self {
        Self {
            digest: digest.into(),
            answer: PublishAnswer::Publish,
            calls: Vec::new(),
            published: Vec::new(),
        }
    }

    pub fn set_digest(&mut self, digest: impl Into<String>) {
        self.digest = digest.into();
    }

    pub fn set_answer(&mut self, answer: PublishAnswer) {
        self.answer = answer;
    }

    /// Every call, refused ones included.
    pub fn calls(&self) -> &[PublishCall] {
        &self.calls
    }

    /// What is published, each version once per channel, whatever the caller was told.
    pub fn published(&self) -> &[PublishCall] {
        &self.published
    }
}

impl PublishExecutorPort for FakePublishExecutor {
    fn publish_asset(&mut self, operation: AuthorizedPublish) -> Result<PublishReceipt, PortError> {
        unimplemented!("PD-DA-PUBLISH-FAKE-01")
    }
}
