//! Gated tracked-file remove (`git rm -- <path>` from the repo root).
//! Never `-f` / `--force` / `-r` / `--cached` / `--ignore-unmatch`.
//! Never `git mv` / `reset --hard` / push / rebase.
//! Distinct from set_ignore (never `git rm --cached`).
//! Missing, untracked, empty, `..`, `.`, and option-like names fail honestly.

use sgenaxis_ports::{GitWriteApproval, GitWritePort};

/// Result of a gated remove-file (mirrors desktop `GitWriteResultDto`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitRemoveFileResult {
    pub ok: bool,
    pub op: String,
    pub message: String,
    pub local_preserved: bool,
}

impl GitRemoveFileResult {
    fn refuse(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            op: "remove-file".into(),
            message: message.into(),
            local_preserved: true,
        }
    }

    fn ok() -> Self {
        Self {
            ok: true,
            op: "remove-file".into(),
            message: "remove-file ok".into(),
            local_preserved: true,
        }
    }
}

/// Soft-gated remove-file: unapproved never mutates.
pub fn perform_git_remove_file(
    write: &dyn GitWritePort,
    repo: &str,
    path: &str,
    approved: bool,
) -> GitRemoveFileResult {
    if !approved {
        return GitRemoveFileResult::refuse("approval denied; no mutation");
    }
    match write.remove_file(repo, path, GitWriteApproval::granted()) {
        Ok(()) => GitRemoveFileResult::ok(),
        Err(e) => GitRemoveFileResult::refuse(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sgenaxis_adapters::FakeGitWrite;

    #[test]
    fn approved_remove_file_deletes_tracked_path() {
        let w = FakeGitWrite::new();
        w.seed_tracked_file("/r", "a.txt");
        let ok = perform_git_remove_file(&w, "/r", "a.txt", true);
        assert!(ok.ok);
        assert_eq!(ok.op, "remove-file");
        assert_eq!(w.last_remove_file("/r").as_deref(), Some("a.txt"));
        assert!(!w.is_tracked("/r", "a.txt"));
        assert_eq!(w.local_commit_count("/r"), 0);
        assert_eq!(w.push_count("/r"), 0);
    }

    #[test]
    fn unapproved_refuses_without_mutation() {
        let w = FakeGitWrite::new();
        w.seed_tracked_file("/r", "a.txt");
        let denied = perform_git_remove_file(&w, "/r", "a.txt", false);
        assert!(!denied.ok);
        assert!(w.last_remove_file("/r").is_none());
        assert!(w.is_tracked("/r", "a.txt"));
    }

    #[test]
    fn invalid_untracked_and_missing_paths_refuse_without_mutation() {
        let w = FakeGitWrite::new();
        w.seed_tracked_file("/r", "a.txt");
        w.seed_untracked_file("/r", "new.txt");
        for path in [
            "",
            "-",
            "-f",
            "--force",
            "--cached",
            "-r",
            "--ignore-unmatch",
            "../x",
            "a/../b",
            ".",
            "..",
            "missing.txt",
            "new.txt",
        ] {
            let failed = perform_git_remove_file(&w, "/r", path, true);
            assert!(!failed.ok, "{path}");
            assert!(w.is_tracked("/r", "a.txt"), "{path}");
            assert!(w.last_remove_file("/r").is_none(), "{path}");
        }
    }
}
