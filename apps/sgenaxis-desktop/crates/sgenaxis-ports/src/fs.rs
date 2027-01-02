//! File system Port — path strings only (no `PathBuf` / `File` in the API).

use crate::PortError;

/// Read / write / existence over opaque path strings.
///
/// Object-safe so hosts can swap `FakeFileSystem` ↔ `StdFileSystem` behind
/// `Box<dyn FileSystemPort>`.
pub trait FileSystemPort: Send + Sync {
    /// Whether `path` exists (file or directory).
    fn exists(&self, path: &str) -> Result<bool, PortError>;

    /// Read entire file as UTF-8 text.
    fn read_to_string(&self, path: &str) -> Result<String, PortError>;

    /// Read entire file as bytes.
    fn read(&self, path: &str) -> Result<Vec<u8>, PortError>;

    /// Write bytes; prefer atomic replace when the adapter can.
    fn write_atomic(&self, path: &str, contents: &[u8]) -> Result<(), PortError>;

    /// Write a file that does not exist yet. What is there already stays:
    /// [`PortError::AlreadyExists`]. After a failure no part of a new file is left.
    fn create_new(&self, path: &str, _contents: &[u8]) -> Result<(), PortError> {
        Err(PortError::Other(format!("{path}: cannot create new files")))
    }

    /// Create directory and parents if missing.
    fn create_dir_all(&self, path: &str) -> Result<(), PortError>;

    /// Whether `path` exists and is a regular file (not a directory).
    fn is_file(&self, path: &str) -> Result<bool, PortError>;

    /// Remove a regular file. Missing path → [`PortError::NotFound`].
    fn remove_file(&self, path: &str) -> Result<(), PortError>;
}

/// PD-SETTINGS-LIVE-SWITCH-01: tells folders apart. It is no part of [`FileSystemPort`], because
/// the folder can be on a drive that does not answer for minutes.
pub trait FolderIdentityPort: Send + Sync {
    /// Tells the folder at `path`, links followed, from every other one. What is in the folder
    /// and how the path is written make no difference; a new folder in its place does. It is
    /// only for comparing. Missing path → [`PortError::NotFound`].
    fn folder_identity(&self, path: &str) -> Result<String, PortError>;
}
