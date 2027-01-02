//! Whether a file can be reached by its own name only. By another one, somebody could write
//! to it who does not know of the lock.
use std::fs;
use std::path::Path;

/// It is there, and neither a folder nor a link, which could lead to another disk.
pub(crate) fn is_plain_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|found| found.is_file())
}

/// False as well if that cannot be told. The standard library does not tell it yet.
#[cfg(windows)]
#[allow(unsafe_code)]
pub(crate) fn has_one_name(path: &Path) -> bool {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };
    let Ok(file) = fs::File::open(path) else {
        return false;
    };
    let mut found = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle is open as long as `file`, and `found` can be written and is of the
    // type that is asked for.
    let is_told = unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut found) } != 0;
    is_told && found.nNumberOfLinks == 1
}

/// Other platforms are not supported yet: nothing is started there.
#[cfg(not(windows))]
pub(crate) fn has_one_name(_path: &Path) -> bool {
    false
}
