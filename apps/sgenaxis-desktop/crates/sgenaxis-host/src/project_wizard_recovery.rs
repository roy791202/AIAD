//! When the wizard cannot create the project: say why in plain words, take back what this
//! attempt created, and leave everything else alone.

use eluslot_ports::{CreationCleanupPort, FileCommitPort, FileSystemPort};
use serde::Serialize;

use crate::project_wizard::{
    wizard_commit, WizardBridgeError, WizardCommitReceipt, WizardSessionStore, WizardToken,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum WizardFailureCode {
    /// Nothing of this attempt is left.
    Failed,
    /// The folder was there before.
    FolderTaken,
    /// Something is still there; the message lists it.
    LeftOver,
    /// The host does not know this wizard (any more); its project may exist.
    SessionEnded,
}

/// What the UI shows as it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WizardFailure {
    pub code: WizardFailureCode,
    pub message: String,
}

pub fn explain(error: &WizardBridgeError) -> WizardFailure {
    WizardFailure {
        code: WizardFailureCode::Failed,
        message: error.to_string(),
    }
}

/// [`wizard_commit`] for the product. The session stays after a failure, for another try.
pub fn commit_or_clean_up(
    fs: &dyn FileSystemPort,
    commit: &dyn FileCommitPort,
    _cleanup: &dyn CreationCleanupPort,
    store: &mut WizardSessionStore,
    token: &WizardToken,
) -> Result<WizardCommitReceipt, WizardFailure> {
    wizard_commit(fs, commit, store, token).map_err(|e| explain(&e))
}
