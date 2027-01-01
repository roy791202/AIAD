//! Which versions of grants the Owner revoked, in a file of its own, and which attempts to
//! revoke one were refused.
//!
//! Every attempt is one line at the end and nothing is ever rewritten, so what is revoked
//! stays so. Every question reads the file anew. It needs the same kind of disk as the
//! registry, and like there, whole lines that went missing at the end are only noticed by
//! whoever has read them before.
use crate::core::contracts::{FieldValue, Grant};
use crate::ports::PortError;
use std::path::Path;
use std::sync::Arc;

/// Takes one version of a grant back. It counts from when it is recorded, whatever time it
/// names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Revocation {
    pub grant_id: String,
    pub version: u64,
    pub reason: String,
    /// RFC 3339, UTC.
    pub revoked_at: String,
    /// Where the Owner approved all of the above.
    pub approval_ref: String,
}

/// Why an attempt changed nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefusedBecause {
    /// It came without any.
    NoProof,
    /// The Owner did not approve it, or approved something else.
    NotApproved,
    /// It could not be found out whether the Owner approved it.
    NotKnown,
    NoSuchGrant,
    /// A field is not in its form.
    NotValid,
}

/// One line of the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RevocationRecord {
    Revoked(Revocation),
    /// Nobody vouches for what was asked for, so only what the registry knows is kept: the ID
    /// of a registered grant, and a version of it.
    Refused {
        grant_id: Option<String>,
        version: Option<u64>,
        because: RefusedBecause,
    },
}

/// Finds out what the Owner approved with a reference: the fields of the file, or `None` if
/// there is no such approval. The grant is the one that is to be revoked.
pub type ApprovedFields =
    dyn Fn(&str, &Grant) -> Result<Option<Vec<(String, FieldValue)>>, PortError> + Send + Sync;

/// A file that is missing, or not in the form in which it is written, is an error of every
/// call of the registry, which leaves nobody with a grant.
pub struct Revocations;

/// Nothing is recorded yet.
impl Revocations {
    pub fn create(_: impl AsRef<Path>) -> Result<(), PortError> {
        Ok(())
    }

    pub fn open(_: impl AsRef<Path>, _: Arc<ApprovedFields>) -> Result<Self, PortError> {
        Ok(Self)
    }
}
