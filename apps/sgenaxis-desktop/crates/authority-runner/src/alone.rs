//! Only one program works with the same records at a time, whether it sends, looks after what
//! is in flight or settles something. Two of them could send twice what one alone would not.
//!
//! An open file is the lock. It belongs to the file, whatever path leads there, and the
//! system ends it with the program, however that ends, so none stays behind.
use std::fs::{File, OpenOptions};
use std::io;
use std::path::Path;

/// Holds the others back for as long as it exists.
pub struct Alone {
    _file: File,
}

impl Alone {
    /// Does not wait. If there is another one, or if that cannot be told, the answer is which
    /// of the two, as a fixed text. The file is made if it is not there; what is in it does
    /// not matter.
    pub fn with(file: &Path) -> Result<Self, &'static str> {
        let mut options = OpenOptions::new();
        options.write(true).create(true).truncate(false);
        let file = keep_others_out(&mut options).and_then(|options| options.open(file));
        match file {
            Ok(file) => Ok(Self { _file: file }),
            Err(why) if is_taken(&why) => Err("another one is running"),
            Err(_) => Err("the lock cannot be opened"),
        }
    }
}

/// `ERROR_SHARING_VIOLATION`.
const IS_OPEN: i32 = 32;

/// Somebody else has the file open.
pub(crate) fn is_taken(why: &io::Error) -> bool {
    why.raw_os_error() == Some(IS_OPEN)
}

/// Fails to open if somebody has it open, for whatever.
#[cfg(windows)]
fn keep_others_out(options: &mut OpenOptions) -> io::Result<&mut OpenOptions> {
    use std::os::windows::fs::OpenOptionsExt;
    Ok(options.share_mode(0))
}

/// Other platforms are not supported yet: without this, nothing is started there.
#[cfg(not(windows))]
fn keep_others_out(_options: &mut OpenOptions) -> io::Result<&mut OpenOptions> {
    Err(io::ErrorKind::Unsupported.into())
}

/// As above, but others may read it (`FILE_SHARE_READ`).
#[cfg(windows)]
pub(crate) fn keep_others_from_writing(options: &mut OpenOptions) -> io::Result<&mut OpenOptions> {
    use std::os::windows::fs::OpenOptionsExt;
    Ok(options.share_mode(1))
}

#[cfg(not(windows))]
pub(crate) fn keep_others_from_writing(_options: &mut OpenOptions) -> io::Result<&mut OpenOptions> {
    Err(io::ErrorKind::Unsupported.into())
}
