//! Publish executor fake: remembers what would have been published, and reaches nothing.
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
    /// The content turns into the one with this digest between the check and the publish,
    /// which only shows when the fake looks at what is published.
    ChangedWhilePublishing(String),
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

    /// The version is taken, in whichever channel, by other content.
    fn is_version_taken(&self, call: &PublishCall) -> bool {
        self.published.iter().any(|p| {
            p.asset_id == call.asset_id && p.version == call.version && p.digest != call.digest
        })
    }

    /// Publishes unless it is there already, and says which number it has.
    fn publish(&mut self, call: &PublishCall) -> usize {
        let position = self.published.iter().position(|p| p == call);
        position.unwrap_or_else(|| {
            self.published.push(call.clone());
            self.published.len() - 1
        }) + 1
    }
}

impl PublishExecutorPort for FakePublishExecutor {
    fn publish_asset(&mut self, operation: AuthorizedPublish) -> Result<PublishReceipt, PortError> {
        let call = PublishCall {
            asset_id: operation.asset_id().to_owned(),
            channel: operation.channel().to_owned(),
            version: operation.version().to_owned(),
            digest: operation.digest().to_owned(),
        };
        self.calls.push(call.clone());
        let rejected = |reason: &str| Err(PortError::Rejected(reason.to_owned()));
        if call.digest != self.digest {
            return rejected("the content has changed");
        }
        if self.is_version_taken(&call) {
            return rejected("the version is published with other content");
        }
        let unknown = || {
            Err(PortError::Unavailable(
                "no answer from the executor".to_owned(),
            ))
        };
        match self.answer.clone() {
            PublishAnswer::Reject => rejected("the publish was refused"),
            PublishAnswer::UnavailableNotPublished => unknown(),
            PublishAnswer::UnavailablePublished => {
                self.publish(&call);
                unknown()
            }
            PublishAnswer::ChangedWhilePublishing(digest) => {
                self.publish(&PublishCall { digest, ..call });
                unknown()
            }
            PublishAnswer::Report(receipt) => {
                self.publish(&call);
                Ok(receipt)
            }
            PublishAnswer::Publish => {
                let number = self.publish(&call);
                Ok(PublishReceipt {
                    asset_id: call.asset_id,
                    channel: call.channel,
                    version: call.version,
                    digest: call.digest,
                    external_operation_id: format!("fake-publish-{number}"),
                })
            }
        }
    }
}
