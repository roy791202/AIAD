//! Opens a design file of the current project with the application of the system.

use std::path::Path;

use eluslot_ports::FileOpenPort;

/// The files that the application opens for the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DesignFile {
    /// `docs/ui-design/index.html`
    Package,
    /// `design/build/<name>.preview.html`
    Preview,
}

/// Opens `path` when it is the expected kind of file inside the current project.
///
/// `current_root` is the project of the settings, `requested_root` the one of the call.
/// The error is a sentence for the user.
pub(crate) fn open_design_file(
    _opener: &dyn FileOpenPort,
    _current_root: Option<&str>,
    _requested_root: &str,
    _path: &Path,
    _kind: DesignFile,
) -> Result<(), String> {
    Err("not connected yet".into())
}

/// What the user reads after a preview was built: whether it opened, and the message.
/// `opened` is `None` when nobody asked to open it.
pub(crate) fn preview_outcome(opened: Option<Result<(), String>>) -> (bool, String) {
    let _ = opened;
    (false, String::new())
}

#[cfg(test)]
#[path = "project_file_open_tests.rs"]
mod tests;
