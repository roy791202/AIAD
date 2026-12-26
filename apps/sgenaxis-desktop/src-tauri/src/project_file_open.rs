//! Opens a design file of the current project with the application of the system.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use eluslot_ports::FileOpenPort;

/// The files that the application opens for the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DesignFile {
    /// `docs/ui-design/index.html`
    Package,
    /// `design/build/<name>.preview.html`
    Preview,
}

impl DesignFile {
    /// `inside` is the resolved path of the file below the project folder.
    fn matches(self, inside: &Path) -> bool {
        let parts: Option<Vec<String>> = inside
            .iter()
            .map(|part| part.to_str().map(str::to_ascii_lowercase))
            .collect();
        let parts = parts.unwrap_or_default();
        let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
        match (self, parts.as_slice()) {
            (Self::Package, ["docs", "ui-design", "index.html"]) => true,
            (Self::Preview, ["design", "build", name]) => name.ends_with(".preview.html"),
            _ => false,
        }
    }
}

/// Opens `path` when it is the expected kind of file inside the current project.
///
/// `current_root` is the project of the settings, `requested_root` the one of the call.
/// The error is a sentence for the user.
pub(crate) fn open_design_file(
    opener: &dyn FileOpenPort,
    current_root: Option<&str>,
    requested_root: &str,
    path: &Path,
    kind: DesignFile,
) -> Result<(), String> {
    let root = current_project(current_root, requested_root)
        .map_err(|reason| format!("無法開啟檔案：{reason}"))?;
    let file = path.canonicalize().map_err(|e| match e.kind() {
        ErrorKind::NotFound => "無法開啟檔案：找不到檔案。".to_string(),
        _ => format!("無法開啟檔案：{e}"),
    })?;
    let Ok(inside) = file.strip_prefix(&root) else {
        return Err("無法開啟檔案：檔案不在目前專案內。".into());
    };
    if !file.is_file() {
        return Err("無法開啟檔案：目標不是檔案。".into());
    }
    if !kind.matches(inside) {
        return Err("無法開啟檔案：不是預期的設計檔案。".into());
    }
    // The resolved path is the one that was checked, so it is the one to open.
    let file = file
        .to_str()
        .ok_or("無法開啟檔案：路徑含有無法辨識的字元。")?;
    opener
        .open_file(file)
        .map_err(|e| format!("無法開啟檔案：{e}"))
}

/// The resolved folder of the current project, when it is the one of the call.
///
/// The error is only the reason; the caller says what could not be done.
pub(crate) fn current_project(
    current_root: Option<&str>,
    requested_root: &str,
) -> Result<PathBuf, String> {
    let current_root = current_root.ok_or("尚未開啟專案。")?;
    let root = project_folder(current_root)?;
    if project_folder(requested_root)? != root {
        return Err("指定的資料夾不是目前開啟的專案。".into());
    }
    Ok(root)
}

fn project_folder(root: &str) -> Result<PathBuf, String> {
    let root = Path::new(root.trim());
    if !root.is_absolute() {
        return Err("專案資料夾需要完整路徑。".into());
    }
    root.canonicalize()
        .map_err(|e| format!("無法讀取專案資料夾（{e}）。"))
}

/// What the user reads after a preview was built: whether it opened, and the message.
/// `opened` is `None` when nobody asked to open it.
pub(crate) fn preview_outcome(opened: Option<Result<(), String>>) -> (bool, String) {
    match opened {
        Some(Err(reason)) => (false, format!("預覽已建立，但{reason}")),
        other => (
            other.is_some(),
            "built interactive preview HTML（溝通用 · 非產品／非正式 PASS）".into(),
        ),
    }
}

#[cfg(test)]
#[path = "project_file_open_tests.rs"]
mod tests;
