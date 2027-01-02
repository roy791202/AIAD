//! PD-GIT-PAGE-BUTTONS-01: the diff that the Git page shows, with what staging one hunk needs.

use std::path::Path;

use eluslot_host::{single_hunks, DiffHunk};
use eluslot_ports::GitPort;
use eluslot_spec::packet::source_sha256;

use crate::dto::{GitDiffDto, GitDiffHunkDto};

/// The unstaged changes, of one file or of all. Hunks come only with one file.
pub(crate) fn worktree_diff(
    git: &dyn GitPort,
    repo: String,
    path: Option<String>,
) -> Result<GitDiffDto, String> {
    // Taken before the diff: with a change in between, staging is refused, not wrong.
    let digest = path.as_deref().and_then(|path| file_digest(&repo, path));
    let index_entry = match path.as_deref() {
        Some(path) => git.index_entry(&repo, path).map_err(|e| e.to_string())?,
        None => None,
    };
    let diff_text = git
        .diff(&repo, path.as_deref())
        .map_err(|e| e.to_string())?;
    let single = digest.is_some() && index_entry.is_some();
    Ok(GitDiffDto {
        repo,
        pathspec: path,
        hunks: if single {
            hunks(&diff_text)
        } else {
            Vec::new()
        },
        content_hash: digest,
        index_entry,
        diff_text,
    })
}

fn hunks(diff: &str) -> Vec<GitDiffHunkDto> {
    let found = single_hunks(diff).into_iter();
    let dto = |DiffHunk { text, patch }| GitDiffHunkDto { text, patch };
    found.map(dto).collect()
}

/// Only for an ordinary file.
fn file_digest(repo: &str, path: &str) -> Option<String> {
    let path = Path::new(repo).join(path);
    let ordinary = path.symlink_metadata().is_ok_and(|found| found.is_file());
    let bytes = ordinary.then(|| std::fs::read(path).ok()).flatten()?;
    Some(source_sha256(&bytes))
}

#[cfg(test)]
#[path = "git_diff_tests.rs"]
mod tests;
