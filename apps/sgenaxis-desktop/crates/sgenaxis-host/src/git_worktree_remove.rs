//! Approval-gated `git worktree remove -- dest` (PD-GIT-WORKTREE-REMOVE-01).
//! Never `--force` / `-f` / `reset --hard` / checkout. Occupying Run refuses
//! before GitWritePort. Distinct from prune and add.

use sgenaxis_ports::{GitWriteApproval, GitWritePort};

use crate::git_switch::ACTIVE_LEASE_BLOCKS_SWITCH;

/// Result of a gated worktree remove (mirrors desktop `GitWriteResultDto`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitWorktreeRemoveResult {
    pub ok: bool,
    pub op: String,
    pub message: String,
    pub local_preserved: bool,
}

impl GitWorktreeRemoveResult {
    fn refuse(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            op: "worktree-remove".into(),
            message: message.into(),
            local_preserved: true,
        }
    }

    fn ok() -> Self {
        Self {
            ok: true,
            op: "worktree-remove".into(),
            message: "worktree-remove ok".into(),
            local_preserved: true,
        }
    }
}

/// Soft-gated remove: unapproved or occupying Run never mutates.
pub fn perform_git_remove_worktree(
    write: &dyn GitWritePort,
    repo: &str,
    dest: &str,
    approved: bool,
    occupying_run: Option<&str>,
) -> GitWorktreeRemoveResult {
    if !approved {
        return GitWorktreeRemoveResult::refuse("approval denied; no mutation");
    }
    if let Some(run_id) = occupying_run.map(str::trim).filter(|s| !s.is_empty()) {
        return GitWorktreeRemoveResult::refuse(format!(
            "{ACTIVE_LEASE_BLOCKS_SWITCH}: occupying run {run_id}"
        ));
    }
    match write.remove_worktree(repo, dest, GitWriteApproval::granted()) {
        Ok(()) => GitWorktreeRemoveResult::ok(),
        Err(e) => GitWorktreeRemoveResult::refuse(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sgenaxis_adapters::FakeGitWrite;
    use sgenaxis_work::LeaseSummary;
    use sgenaxis_work::WorkspaceProjection;

    use crate::git_switch::occupying_run_id;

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
    fn pd_git_worktree_remove_01_2_approved_without_occupying_run() {
        let w = FakeGitWrite::new();
        w.seed_worktree("/r", "/tmp/linked", false);
        let ok = perform_git_remove_worktree(&w, "/r", "/tmp/linked", true, None);
        assert!(ok.ok);
        assert_eq!(ok.op, "worktree-remove");
        assert_eq!(w.last_remove_worktree("/r").as_deref(), Some("/tmp/linked"));
        assert!(!w
            .last_remove_worktree_argv("/r")
            .iter()
            .any(|a| a == "--force" || a == "-f"));
    }

    #[test]
    fn pd_git_worktree_remove_01_occupying_run_refuses_without_git_write() {
        let w = FakeGitWrite::new();
        w.seed_worktree("/r", "/tmp/linked", false);
        let proj = occupying_proj("run-42");
        let occupying = occupying_run_id(Some(&proj), None);
        let refused =
            perform_git_remove_worktree(&w, "/r", "/tmp/linked", true, occupying.as_deref());
        assert!(!refused.ok);
        assert!(refused.message.contains(ACTIVE_LEASE_BLOCKS_SWITCH));
        assert!(refused.message.contains("run-42"));
        assert!(w.last_remove_worktree("/r").is_none());
        assert_eq!(
            w.registered_worktrees("/r"),
            vec!["/tmp/linked".to_string()]
        );
    }
}
