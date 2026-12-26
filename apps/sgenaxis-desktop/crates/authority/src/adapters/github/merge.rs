//! stub
use crate::adapters::seam::{CommandRunner, SecretSource};
use crate::core::contracts::AuthorizedMerge;
use crate::ports::{MergeExecutorPort, MergeReceipt, PortError};

pub struct GitHubMergeExecutor<'a> {
    _runner: &'a dyn CommandRunner,
    _secrets: &'a dyn SecretSource,
}

impl<'a> GitHubMergeExecutor<'a> {
    pub fn new(runner: &'a dyn CommandRunner, secrets: &'a dyn SecretSource) -> Self {
        Self {
            _runner: runner,
            _secrets: secrets,
        }
    }
}

impl MergeExecutorPort for GitHubMergeExecutor<'_> {
    fn apply_merge(&mut self, _: AuthorizedMerge) -> Result<MergeReceipt, PortError> {
        Err(PortError::Unavailable("not written yet".to_owned()))
    }
}
