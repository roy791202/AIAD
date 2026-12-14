//! Approval-gated linked worktree lock (`git worktree lock -- dest`).
//! Never `--force` / `-f` / unlock / remove / prune / `reset --hard` / checkout.
//! Occupying Run/lease still allows lock of a linked dest (distinct from switch).

use sgenaxis_ports::{GitWriteApproval, GitWritePort};

/// Result of a gated worktree lock (mirrors desktop `GitWriteResultDto`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitLockWorktreeResult {
    pub ok: bool,
    pub op: String,
    pub message: String,
    pub local_preserved: bool,
}

impl GitLockWorktreeResult {
    fn refuse(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            op: "worktree-lock".into(),
            message: message.into(),
            local_preserved: true,
        }
    }

    fn ok() -> Self {
        Self {
            ok: true,
            op: "worktree-lock".into(),
            message: "worktree-lock ok".into(),
            local_preserved: true,
        }
    }
}

/// Soft-gated lock: unapproved never mutates. Occupying Run is ignored.
pub fn perform_git_lock_worktree(
    write: &dyn GitWritePort,
    repo: &str,
    dest: &str,
    approved: bool,
    _occupying_run: Option<&str>,
) -> GitLockWorktreeResult {
    if !approved {
        return GitLockWorktreeResult::refuse("approval denied; no mutation");
    }
    match write.lock_worktree(repo, dest, GitWriteApproval::granted()) {
        Ok(()) => GitLockWorktreeResult::ok(),
        Err(e) => GitLockWorktreeResult::refuse(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sgenaxis_adapters::FakeGitWrite;
    use sgenaxis_work::{LeaseSummary, WorkspaceProjection};

    fn occupying_proj(run_id: &str) -> WorkspaceProjection {
        WorkspaceProjection {
            active_leases: vec![LeaseSummary {
                project_id: "p1".into(),
                run_id: run_id.into(),
                bound_root: "/r".into(),
                work_item_id: "wi".into(),
                worktree_fingerprint: "fp".into(),
            }],
            ..WorkspaceProjection::default()
        }
    }

    #[test]
    fn pd_git_worktree_lock_01_1_unapproved_refuses_without_lock() {
        let w = FakeGitWrite::new();
        w.register_worktree("/r", "/wt-linked", false, false);
        let denied = perform_git_lock_worktree(&w, "/r", "/wt-linked", false, None);
        assert!(!denied.ok);
        assert!(!w.worktree_locked("/r", "/wt-linked"));
        assert!(w.last_lock_argv("/r").is_none());
    }

    #[test]
    fn pd_git_worktree_lock_01_2_occupying_run_still_allows_linked_lock() {
        let w = FakeGitWrite::new();
        w.register_worktree("/r", "/wt-linked", false, false);
        let proj = occupying_proj("run-42");
        let occupying = crate::git_switch::occupying_run_id(Some(&proj), None);
        assert_eq!(occupying.as_deref(), Some("run-42"));
        let ok = perform_git_lock_worktree(&w, "/r", "/wt-linked", true, occupying.as_deref());
        assert!(ok.ok, "{}", ok.message);
        assert!(w.worktree_locked("/r", "/wt-linked"));
        let argv = w.last_lock_argv("/r").expect("argv");
        assert_eq!(argv, vec!["worktree", "lock", "--", "/wt-linked"]);
        assert!(!argv.iter().any(|a| a == "--force" || a == "-f"));
    }

    #[test]
    fn pd_git_worktree_lock_01_3_invalid_dest_keeps_other_worktrees() {
        let w = FakeGitWrite::new();
        w.register_worktree("/r", "/wt-linked", false, false);
        let failed = perform_git_lock_worktree(&w, "/r", "-f", true, Some("run-1"));
        assert!(!failed.ok);
        assert_eq!(w.registered_worktrees("/r"), vec!["/wt-linked".to_string()]);
        assert!(!w.worktree_locked("/r", "/wt-linked"));
    }
}
