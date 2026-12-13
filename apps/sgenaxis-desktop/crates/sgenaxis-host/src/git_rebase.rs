//! Approval-gated local rebase. Occupying Run/lease refuses before GitWritePort.

use sgenaxis_ports::{GitWriteApproval, GitWritePort};

use crate::git_switch::ACTIVE_LEASE_BLOCKS_SWITCH;

/// Result of a gated rebase (mirrors desktop `GitWriteResultDto`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitRebaseResult {
    pub ok: bool,
    pub op: String,
    pub message: String,
    pub local_preserved: bool,
}

impl GitRebaseResult {
    fn refuse(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            op: "rebase".into(),
            message: message.into(),
            local_preserved: true,
        }
    }

    fn ok() -> Self {
        Self {
            ok: true,
            op: "rebase".into(),
            message: "rebase ok".into(),
            local_preserved: true,
        }
    }
}

/// Soft-gated rebase: empty upstream, occupying Run, or unapproved never mutates.
/// Approved + no occupying Run uses GitWritePort (`git rebase --`).
pub fn perform_git_rebase(
    write: &dyn GitWritePort,
    repo: &str,
    upstream: &str,
    approved: bool,
    occupying_run: Option<&str>,
) -> GitRebaseResult {
    if upstream.trim().is_empty() {
        return GitRebaseResult::refuse("empty rebase upstream");
    }
    if !approved {
        return GitRebaseResult::refuse("approval denied; no mutation");
    }
    if let Some(run_id) = occupying_run.map(str::trim).filter(|s| !s.is_empty()) {
        return GitRebaseResult::refuse(format!(
            "{ACTIVE_LEASE_BLOCKS_SWITCH}: occupying run {run_id}"
        ));
    }
    match write.rebase(repo, upstream, GitWriteApproval::granted()) {
        Ok(()) => GitRebaseResult::ok(),
        Err(e) => GitRebaseResult::refuse(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sgenaxis_adapters::FakeGitWrite;
    use sgenaxis_ports::GitWriteApproval;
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

    fn seed(w: &FakeGitWrite) {
        w.create_branch("/r", "main", GitWriteApproval::granted())
            .unwrap();
    }

    #[test]
    fn pd_git_rebase_01_1_host_denied_and_occupying_run() {
        let w = FakeGitWrite::new();
        seed(&w);
        let denied = perform_git_rebase(&w, "/r", "main", false, None);
        assert!(!denied.ok);
        assert!(w.last_rebase("/r").is_none());

        let occupying = occupying_run_id(Some(&occupying_proj("run-42")), None);
        let refused = perform_git_rebase(&w, "/r", "main", true, occupying.as_deref());
        assert!(!refused.ok);
        assert!(
            refused.message.contains(ACTIVE_LEASE_BLOCKS_SWITCH),
            "{}",
            refused.message
        );
        assert!(refused.message.contains("run-42"));
        assert!(
            w.last_rebase("/r").is_none(),
            "GitWritePort must not be called"
        );
    }

    #[test]
    fn pd_git_rebase_01_2_host_granted_without_occupying_run() {
        let w = FakeGitWrite::new();
        seed(&w);
        let none = occupying_run_id(Some(&WorkspaceProjection::default()), None);
        let ok = perform_git_rebase(&w, "/r", "main", true, none.as_deref());
        assert!(ok.ok);
        assert_eq!(w.last_rebase("/r").as_deref(), Some("main"));
        let argv = w.last_rebase_argv("/r").unwrap();
        assert!(!argv
            .iter()
            .any(|a| a == "-i" || a == "--onto" || a == "push"));
    }
}
