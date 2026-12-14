//! Approval-gated `git worktree prune`. Occupying Run/lease refuses before GitWritePort.

use sgenaxis_ports::{GitWriteApproval, GitWritePort};

use crate::git_switch::ACTIVE_LEASE_BLOCKS_SWITCH;

/// Result of a gated worktree prune (mirrors desktop `GitWriteResultDto`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitWorktreePruneResult {
    pub ok: bool,
    pub op: String,
    pub message: String,
    pub local_preserved: bool,
}

impl GitWorktreePruneResult {
    fn refuse(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            op: "worktree-prune".into(),
            message: message.into(),
            local_preserved: true,
        }
    }

    fn ok() -> Self {
        Self {
            ok: true,
            op: "worktree-prune".into(),
            message: "worktree-prune ok".into(),
            local_preserved: true,
        }
    }
}

/// Soft-gated prune: occupying Run or unapproved never mutates.
pub fn perform_git_prune_worktrees(
    write: &dyn GitWritePort,
    repo: &str,
    approved: bool,
    occupying_run: Option<&str>,
) -> GitWorktreePruneResult {
    if !approved {
        return GitWorktreePruneResult::refuse("approval denied; no mutation");
    }
    if let Some(run_id) = occupying_run.map(str::trim).filter(|s| !s.is_empty()) {
        return GitWorktreePruneResult::refuse(format!(
            "{ACTIVE_LEASE_BLOCKS_SWITCH}: occupying run {run_id}"
        ));
    }
    match write.prune_worktrees(repo, GitWriteApproval::granted()) {
        Ok(()) => GitWorktreePruneResult::ok(),
        Err(e) => GitWorktreePruneResult::refuse(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sgenaxis_adapters::FakeGitWrite;
    use sgenaxis_work::{LeaseSummary, WorkspaceProjection};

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
    fn pd_git_worktree_prune_01_3_occupying_run_refuses_without_calling_write() {
        let w = FakeGitWrite::new();
        w.seed_linked_worktree("/r", "/tmp/stale-wt", true);
        let occupying = occupying_run_id(Some(&occupying_proj("run-42")), None);
        let refused = perform_git_prune_worktrees(&w, "/r", true, occupying.as_deref());
        assert!(!refused.ok);
        assert!(refused.local_preserved);
        assert!(
            refused.message.contains(ACTIVE_LEASE_BLOCKS_SWITCH),
            "{}",
            refused.message
        );
        assert!(w.last_prune_worktrees_argv("/r").is_none());
        assert!(w
            .linked_worktree_dests("/r")
            .iter()
            .any(|(p, stale)| p == "/tmp/stale-wt" && *stale));
    }

    #[test]
    fn pd_git_worktree_prune_01_2_approved_without_lease_prunes() {
        let w = FakeGitWrite::new();
        w.seed_linked_worktree("/r", "/tmp/stale-wt", true);
        w.seed_linked_worktree("/r", "/tmp/keep-wt", false);
        let ok = perform_git_prune_worktrees(&w, "/r", true, None);
        assert!(ok.ok);
        assert_eq!(
            w.last_prune_worktrees_argv("/r").as_deref(),
            Some(["worktree".to_string(), "prune".to_string()].as_slice())
        );
        let dests = w.linked_worktree_dests("/r");
        assert!(!dests.iter().any(|(p, _)| p == "/tmp/stale-wt"));
        assert!(dests
            .iter()
            .any(|(p, stale)| p == "/tmp/keep-wt" && !*stale));
    }
}
