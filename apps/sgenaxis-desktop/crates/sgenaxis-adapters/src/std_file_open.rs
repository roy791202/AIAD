//! [`FileOpenPort`] through the open function of the operating system.

use eluslot_ports::{FileOpenPort, PortError};

/// Opens a file with the application registered for its type.
#[derive(Debug, Default, Clone, Copy)]
pub struct StdFileOpen;

impl FileOpenPort for StdFileOpen {
    fn open_file(&self, _path: &str) -> Result<(), PortError> {
        Err(PortError::Other("not connected yet".into()))
    }
}
