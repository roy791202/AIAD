//! Open one file with the application the operating system registered for its type.

use crate::PortError;

/// Hands one existing file to the operating system.
///
/// An adapter passes the path as data. It never builds a command line from it.
pub trait FileOpenPort {
    /// `path` is the absolute path of an existing regular file.
    fn open_file(&self, path: &str) -> Result<(), PortError>;
}
