//! Approval-gated `git revert --no-commit` at the HOST use-case layer.
//!
//! Occupying Run/lease refuses before GitWritePort. Never rebase / push /
//! cherry-pick / `--continue` / `--skip` / `--abort` / `-m`.

use sgenaxis_ports::{GitWriteApproval, GitWritePort};

use crate::git_switch::ACTIVE_LEASE_BLOCKS_SWITCH;

/// Result of a gated revert (mirrors desktop `GitWriteResultDto`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitRevertResult {
    pub ok: bool,
    pub op: String,
    pub message: String,
    pub local_preserved: bool,
}

impl GitRevertResult {
    fn refuse(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            op: "revert".into(),
            message: message.into(),
            local_preserved: true,
        }
    }

    fn ok() -> Self {
        Self {
            ok: true,
            op: "revert".into(),
            message: "revert ok".into(),
            local_preserved: true,
        }
    }
}

/// Soft-gated revert: occupying Run, unapproved, or empty oid never mutates.
pub fn perform_git_revert(
    write: &dyn GitWritePort,
    repo: &str,
    oid: &str,
    approved: bool,
    occupying_run: Option<&str>,
) -> GitRevertResult {
    if oid.trim().is_empty() {
        return GitRevertResult::refuse("empty revert oid");
    }
    if !approved {
        return GitRevertResult::refuse("approval denied; no mutation");
    }
    if let Some(run_id) = occupying_run.map(str::trim).filter(|s| !s.is_empty()) {
        return GitRevertResult::refuse(format!(
            "{ACTIVE_LEASE_BLOCKS_SWITCH}: occupying run {run_id}"
        ));
    }
    match write.revert(repo, oid, GitWriteApproval::granted()) {
        Ok(()) => GitRevertResult::ok(),
        Err(e) => GitRevertResult::refuse(e.to_string()),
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
    fn occupying_run_refuses_revert_before_git_write() {
        let w = FakeGitWrite::new();
        w.seed_revert_commit("/r", "abc1234");
        let occupying = occupying_run_id(Some(&occupying_proj("run-42")), None);
        let refused = perform_git_revert(&w, "/r", "abc1234", true, occupying.as_deref());
        assert!(!refused.ok);
        assert!(refused.local_preserved);
        assert!(refused.message.contains(ACTIVE_LEASE_BLOCKS_SWITCH));
        assert!(w.last_revert("/r").is_none());
        assert_eq!(w.local_head("/r"), "local-head");
    }

    #[test]
    fn approved_revert_succeeds_without_occupying_run() {
        let w = FakeGitWrite::new();
        w.seed_revert_commit("/r", "abc1234");
        let head = w.local_head("/r");
        let ok = perform_git_revert(&w, "/r", "abc1234", true, None);
        assert!(ok.ok);
        assert_eq!(ok.op, "revert");
        assert_eq!(w.last_revert("/r").as_deref(), Some("abc1234"));
        assert!(w.revert_inverse_staged("/r"));
        assert_eq!(w.local_head("/r"), head);
        assert_eq!(w.local_commit_count("/r"), 0);
    }
}
