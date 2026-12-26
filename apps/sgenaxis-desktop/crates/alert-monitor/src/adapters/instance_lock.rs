//! One run at a time (PD-ALERT-SINGLE-RUN-01): the lock is a file kept open without
//! sharing. The system closes it when the process ends, however it ends, so a file
//! left on disk is not a lock and nothing has to be cleaned up.
use std::fs::File;
use std::io::{self, ErrorKind};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockError {
    /// Somebody has the file open.
    Busy,
    /// The file cannot be opened at all.
    Failed(ErrorKind),
}

/// Held until dropped or the process ends. Processes started meanwhile do not
/// inherit it: the standard library opens files as not inheritable.
#[derive(Debug)]
pub struct InstanceLock(#[allow(dead_code)] File);

impl InstanceLock {
    /// Take the lock now or say why not; this never waits.
    pub fn acquire(path: &Path) -> Result<Self, LockError> {
        open_alone(path).map(Self).map_err(|e| {
            if is_sharing_violation(&e) {
                LockError::Busy
            } else {
                LockError::Failed(e.kind())
            }
        })
    }
}

#[cfg(windows)]
fn open_alone(path: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(path)
}

#[cfg(windows)]
fn is_sharing_violation(e: &io::Error) -> bool {
    const ERROR_SHARING_VIOLATION: i32 = 32;
    e.raw_os_error() == Some(ERROR_SHARING_VIOLATION)
}

/// Other platforms are not supported yet, so there a run ends as failed.
#[cfg(not(windows))]
fn open_alone(_path: &Path) -> io::Result<File> {
    Err(ErrorKind::Unsupported.into())
}

#[cfg(not(windows))]
fn is_sharing_violation(_e: &io::Error) -> bool {
    false
}
