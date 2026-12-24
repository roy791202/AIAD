//! Merge executor fake: remembers what would have been merged, and reaches nothing.
use crate::core::contracts::AuthorizedMerge;
use crate::ports::{MergeExecutorPort, MergeReceipt, PortError};

/// What one call asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeCall {
    pub repository: String,
    pub pr_number: u64,
    pub expected_head_sha: String,
    pub target: String,
}

/// How every call is answered whose expected head is the current one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergeAnswer {
    /// Merges and says so.
    Merge,
    /// Certainly did nothing.
    Reject,
    /// Did nothing, but the caller cannot know.
    UnavailableNotMerged,
    /// Merged, but the caller cannot know.
    UnavailableMerged,
    /// Merges, and reports this instead of what it did.
    Report(MergeReceipt),
}

pub struct FakeMergeExecutor {
    head_sha: String,
    answer: MergeAnswer,
    calls: Vec<MergeCall>,
    merged: Vec<MergeCall>,
}

impl FakeMergeExecutor {
    /// `head_sha` is the current head of every pull request.
    pub fn new(head_sha: impl Into<String>) -> Self {
        Self {
            head_sha: head_sha.into(),
            answer: MergeAnswer::Merge,
            calls: Vec::new(),
            merged: Vec::new(),
        }
    }

    pub fn set_head_sha(&mut self, head_sha: impl Into<String>) {
        self.head_sha = head_sha.into();
    }

    pub fn set_answer(&mut self, answer: MergeAnswer) {
        self.answer = answer;
    }

    /// Every call, refused ones included.
    pub fn calls(&self) -> &[MergeCall] {
        &self.calls
    }

    /// What was merged, whatever the caller was told. The same merge twice is listed
    /// twice: preventing that is not up to the executor.
    pub fn merged(&self) -> &[MergeCall] {
        &self.merged
    }

    /// Of the latest merge. Counted, so the first one is always the same.
    fn receipt(&self, target: &str) -> MergeReceipt {
        let number = self.merged.len();
        MergeReceipt {
            merge_sha: format!("{number:040x}"),
            target: target.to_owned(),
            external_operation_id: format!("fake-merge-{number}"),
        }
    }
}

impl MergeExecutorPort for FakeMergeExecutor {
    fn apply_merge(&mut self, operation: AuthorizedMerge) -> Result<MergeReceipt, PortError> {
        let call = MergeCall {
            repository: operation.repository().to_owned(),
            pr_number: operation.pr_number(),
            expected_head_sha: operation.expected_head_sha().to_owned(),
            target: operation.target().to_owned(),
        };
        self.calls.push(call.clone());
        if call.expected_head_sha != self.head_sha {
            return Err(PortError::Rejected("the head has changed".to_owned()));
        }
        let unknown = || PortError::Unavailable("no answer from the executor".to_owned());
        match &self.answer {
            MergeAnswer::Reject => {
                return Err(PortError::Rejected("the merge was refused".to_owned()))
            }
            MergeAnswer::UnavailableNotMerged => return Err(unknown()),
            _ => self.merged.push(call),
        }
        match &self.answer {
            MergeAnswer::UnavailableMerged => Err(unknown()),
            MergeAnswer::Report(receipt) => Ok(receipt.clone()),
            _ => Ok(self.receipt(operation.target())),
        }
    }
}
