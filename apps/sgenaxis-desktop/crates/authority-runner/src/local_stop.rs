//! A file on this machine that stops all merging at once. It can only stop: what is in it is
//! never read, so there is nothing that it could turn on or change.
use std::fs;
use std::path::PathBuf;

pub struct LocalStop {
    file: PathBuf,
}

impl LocalStop {
    /// `file` is where the stop would be, as an absolute path in a folder that exists.
    pub fn new(file: impl Into<PathBuf>) -> Self {
        Self { file: file.into() }
    }

    /// True unless it is certain that there is none. A folder or a link of that name counts,
    /// and so does a name that only begins like it: `STOP.txt` is what some editors make of
    /// `STOP`.
    pub fn is_set(&self) -> bool {
        let (Some(folder), Some(name)) = (self.file.parent(), self.file.file_name()) else {
            return true;
        };
        // Where a relative path leads depends on where the program was started.
        if !self.file.is_absolute() {
            return true;
        }
        let Ok(mut entries) = fs::read_dir(folder) else {
            return true;
        };
        let name = name.to_string_lossy().to_lowercase();
        entries.any(|entry| {
            entry.map_or(true, |entry| {
                let found = entry.file_name().to_string_lossy().to_lowercase();
                found.starts_with(&name)
            })
        })
    }
}
