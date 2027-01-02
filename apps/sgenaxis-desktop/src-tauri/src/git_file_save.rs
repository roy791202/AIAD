//! PD-GIT-CONFLICT-SAVE-01: saves the result of a conflict and the root `.gitignore`.
//!
//! Both go through the shared save of the project documents: only the version that the user
//! has seen is replaced, and only after a copy of it is in the git folder.

use std::path::{Path, PathBuf};

use eluslot_adapters::git_write::conflict_markers_present;
use eluslot_adapters::text_form::{TextForm, MAX_TEXT_BYTES};
use eluslot_host::uidesign_doc::join_project_rel;
use eluslot_host::{save_document_with_backup_in, BackupFolder, DOCUMENT_CHANGED};
use eluslot_ports::{FileSystemPort, GitPort, PortError};
use eluslot_spec::packet::source_sha256;

use crate::project_output::ProjectOutput;

const IGNORE: &str = ".gitignore";

/// The repository of the current project.
pub(crate) struct GitFiles<'a> {
    pub git: &'a dyn GitPort,
    pub fs: &'a dyn FileSystemPort,
    pub current_root: Option<&'a str>,
    pub repo: &'a str,
}

impl GitFiles<'_> {
    /// Writes the edited text of a conflicted file. Without a text the file stays as it is.
    /// Gives the path of the copy of the replaced file.
    pub(crate) fn save_conflict(
        &self,
        rel: &str,
        seen: Option<&str>,
        edited: Option<&str>,
    ) -> Result<Option<String>, String> {
        let output = self.output()?;
        let confirmed = self.git.confirm_conflict(self.repo, rel);
        confirmed.map_err(|e| e.to_string())?;
        let Some(edited) = edited else {
            return Ok(None);
        };
        if conflict_markers_present(edited) {
            return Err(format!("{rel} 還有衝突標記，沒有寫入。"));
        }
        self.write(output, rel, seen, edited)
    }

    /// Writes the edited root `.gitignore`; gives the path of the copy of the replaced file.
    pub(crate) fn save_ignore(
        &self,
        seen: Option<&str>,
        edited: &str,
    ) -> Result<Option<String>, String> {
        self.write(self.output()?, IGNORE, seen, edited)
    }

    fn output(&self) -> Result<ProjectOutput<'_>, String> {
        ProjectOutput::new(self.fs, self.current_root, self.repo)
    }

    /// `seen` is the SHA-256 of the version that the edit began with; `None`: no file.
    fn write(
        &self,
        output: ProjectOutput,
        rel: &str,
        seen: Option<&str>,
        edited: &str,
    ) -> Result<Option<String>, String> {
        let because = |reason: String| format!("{rel} 沒有寫入：{reason}");
        let path = Path::new(self.repo).join(rel);
        // The shared save joins them in its own way; both have to mean the same file.
        if join_project_rel(self.repo, rel).ok().map(PathBuf::from) != Some(path.clone()) {
            return Err(because(
                "檔名或專案資料夾的前後有空白，不能在這裡處理。".into(),
            ));
        }
        if path
            .metadata()
            .is_ok_and(|found| found.len() > MAX_TEXT_BYTES as u64)
        {
            return Err(because("檔案太大（超過 1 MB），不能在這裡編輯。".into()));
        }
        let found = match output.read(&path.to_string_lossy()) {
            Ok(bytes) => Some(bytes),
            Err(PortError::NotFound(_)) => None,
            Err(e) => return Err(e.to_string()),
        };
        let form = TextForm::of(found.as_deref().unwrap_or_default()).map_err(because)?;
        if found.as_deref().map(source_sha256).as_deref() != seen {
            return Err(because(format!("{DOCUMENT_CHANGED}。")));
        }
        let new = form.apply(edited).map_err(because)?;
        if found.as_deref() == Some(new.as_bytes()) {
            return Ok(None);
        }
        let old = found.map(String::from_utf8).transpose();
        let old = old.map_err(|e| because(e.to_string()))?;
        let folder = self.git.backup_folder(self.repo, rel);
        let folder = folder.map_err(|e| because(e.to_string()))?;
        let backups = BackupFolder {
            fs: self.fs,
            path: &folder,
        };
        output
            .run(|fs| {
                save_document_with_backup_in(fs, self.repo, rel, old.as_deref(), backups, &new)
            })
            .map(|saved| saved.backup)
            .map_err(|e| because(e.to_string()))
    }
}

#[cfg(test)]
#[path = "git_file_save_tests.rs"]
mod tests;
