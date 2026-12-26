//! Taking back what one failed attempt created, and nothing else.

use crate::PortError;

/// A folder that this attempt created.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreatedDirectory {
    pub path: String,
    /// From [`CreationCleanupPort::directory_identity`] right after it was created.
    /// Without it nobody can tell later whose folder is there, so it stays.
    pub identity: Option<String>,
}

/// A file that this attempt meant to write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreatedFile {
    pub path: String,
    /// Digest of the bytes it was about to write; `None` if it did not come to that.
    pub digest: Option<String>,
}

/// Something that is still there after the cleanup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptItem {
    pub path: String,
    pub reason: KeptReason,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeptReason {
    /// Not created by this attempt, changed since, or impossible to tell.
    NotOurs,
    /// Ours, but the system did not let it go.
    Failed { reason: String },
}

pub trait CreationCleanupPort: Send + Sync {
    /// Tells this folder from any other one that is ever at the same path.
    fn directory_identity(&self, path: &str) -> Result<String, PortError>;

    /// Removes what is still exactly as it was created, never recursively, and returns
    /// what stays. `directories` are in the order of creation, each inside the one before;
    /// every file is directly in one of them.
    fn remove_created(
        &self,
        directories: &[CreatedDirectory],
        files: &[CreatedFile],
    ) -> Vec<KeptItem>;
}
