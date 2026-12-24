//! Gated worktree restore from a revision
//! (`git restore --source=<rev> --worktree -- <path>`).
//! Never `--staged` / `--overlay` / `-f` / `--force` / `--source=-`.
//! Never checkout branch / `reset --hard` / push / rebase / merge.
//! Distinct from HEAD worktree discard and from unstage-file.

use sgenaxis_ports::{GitWriteApproval, GitWritePort};

/// Result of a gated restore-from-rev (mirrors desktop `GitWriteResultDto`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitRestoreFromRevResult {
    pub ok: bool,
    pub op: String,
    pub message: String,
    pub local_preserved: bool,
}

impl GitRestoreFromRevResult {
    fn refuse(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            op: "restore-from-rev".into(),
            message: message.into(),
            local_preserved: true,
        }
    }

    fn ok() -> Self {
        Self {
            ok: true,
            op: "restore-from-rev".into(),
            message: "restore-from-rev ok".into(),
            local_preserved: true,
        }
    }
}

/// Soft-gated restore-from-rev: unapproved never mutates.
pub fn perform_git_restore_from_rev(
    write: &dyn GitWritePort,
    repo: &str,
    rev: &str,
    path: &str,
    approved: bool,
) -> GitRestoreFromRevResult {
    if !approved {
        return GitRestoreFromRevResult::refuse("approval denied; no mutation");
    }
    match write.restore_from_rev(repo, rev, path, GitWriteApproval::granted()) {
        Ok(()) => GitRestoreFromRevResult::ok(),
        Err(e) => GitRestoreFromRevResult::refuse(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sgenaxis_adapters::FakeGitWrite;

    #[test]
    fn approved_restore_from_rev_records() {
        let w = FakeGitWrite::new();
        let ok = perform_git_restore_from_rev(&w, "/r", "abc123", "a.txt", true);
        assert!(ok.ok);
        assert_eq!(ok.op, "restore-from-rev");
        assert_eq!(
            w.last_restore_from_rev("/r"),
            Some(("abc123".into(), "a.txt".into()))
        );
        assert_eq!(w.local_commit_count("/r"), 0);
        assert_eq!(w.push_count("/r"), 0);
    }

    #[test]
    fn unapproved_refuses_without_mutation() {
        let w = FakeGitWrite::new();
        let denied = perform_git_restore_from_rev(&w, "/r", "abc123", "a.txt", false);
        assert!(!denied.ok);
        assert!(w.last_restore_from_rev("/r").is_none());
    }

    #[test]
    fn invalid_rev_and_path_refuse_without_mutation() {
        let w = FakeGitWrite::new();
        for (rev, path) in [
            ("", "a.txt"),
            ("-", "a.txt"),
            ("--staged", "a.txt"),
            ("..", "a.txt"),
            (".", "a.txt"),
            ("abc123", ""),
            ("abc123", "../x"),
            ("abc123", "."),
            ("deadbeefdeadbeefdeadbeefdeadbeefdeadbeef", "a.txt"),
            ("abc123", "missing.txt"),
        ] {
            let failed = perform_git_restore_from_rev(&w, "/r", rev, path, true);
            assert!(!failed.ok, "{rev} {path}");
            assert!(w.last_restore_from_rev("/r").is_none(), "{rev} {path}");
        }
    }
}
