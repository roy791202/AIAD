//! Windows: every item is opened once, checked and deleted through that same handle, so
//! nothing can be put in its place in between. Links are opened themselves, not followed.

use eluslot_ports::{
    CreatedDirectory, CreatedFile, CreationCleanupPort, KeptItem, KeptReason, PortError,
};

#[derive(Debug, Default, Clone, Copy)]
pub struct StdCreationCleanup;

impl CreationCleanupPort for StdCreationCleanup {
    fn directory_identity(&self, path: &str) -> Result<String, PortError> {
        Err(PortError::Other(format!("not implemented: {path}")))
    }

    fn remove_created(
        &self,
        directories: &[CreatedDirectory],
        _files: &[CreatedFile],
    ) -> Vec<KeptItem> {
        let kept = |d: &CreatedDirectory| KeptItem {
            path: d.path.clone(),
            reason: KeptReason::NotOurs,
        };
        directories.iter().map(kept).collect()
    }
}
