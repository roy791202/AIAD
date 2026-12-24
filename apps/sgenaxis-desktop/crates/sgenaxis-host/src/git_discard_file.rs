//! Gated worktree discard (`git restore --worktree -- <path>` from the repo root).
//! Never commit / push / `reset --hard` / `git clean` / `rm` / `--force` / `-f`.
//! Distinct from unstage-file (`git reset -- path`) and conflict-abort.
//! Occupying Run/lease refuses before GitWritePort.

use sgenaxis_ports::{GitWriteApproval, GitWritePort};

use crate::git_switch::ACTIVE_LEASE_BLOCKS_SWITCH;

/// Result of a gated discard-file (mirrors desktop `GitWriteResultDto`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitDiscardFileResult {
    pub ok: bool,
    pub op: String,
    pub message: String,
    pub local_preserved: bool,
}

impl GitDiscardFileResult {
    fn refuse(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            op: "discard-file".into(),
            message: message.into(),
            local_preserved: true,
        }
    }

    fn ok() -> Self {
        Self {
            ok: true,
            op: "discard-file".into(),
            message: "discard-file ok".into(),
            local_preserved: true,
        }
    }
}

/// Soft-gated discard-file: occupying Run / unapproved never calls GitWritePort.
pub fn perform_git_discard_file(
    write: &dyn GitWritePort,
    repo: &str,
    path: &str,
    approved: bool,
    occupying_run: Option<&str>,
) -> GitDiscardFileResult {
    if let Some(run_id) = occupying_run.map(str::trim).filter(|s| !s.is_empty()) {
        return GitDiscardFileResult::refuse(format!(
            "{ACTIVE_LEASE_BLOCKS_SWITCH}: occupying run {run_id}"
        ));
    }
    if !approved {
        return GitDiscardFileResult::refuse("approval denied; no mutation");
    }
    match write.discard_file(repo, path, GitWriteApproval::granted()) {
        Ok(()) => GitDiscardFileResult::ok(),
        Err(e) => GitDiscardFileResult::refuse(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sgenaxis_adapters::FakeGitWrite;
    use sgenaxis_work::LeaseSummary;

    use crate::git_switch::occupying_run_id;
    use sgenaxis_work::WorkspaceProjection;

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
    fn pd_git_discard_file_01_1_unapproved_refuses_without_mutation() {
        let w = FakeGitWrite::new();
        let denied = perform_git_discard_file(&w, "/r", "a.txt", false, None);
        assert!(!denied.ok);
        assert!(w.last_discard_file("/r").is_none());
    }

    #[test]
    fn pd_git_discard_file_01_2_approved_discard_succeeds_without_occupying_run() {
        let w = FakeGitWrite::new();
        let none = occupying_run_id(Some(&WorkspaceProjection::default()), None);
        let ok = perform_git_discard_file(&w, "/r", "a.txt", true, none.as_deref());
        assert!(ok.ok);
        assert_eq!(ok.op, "discard-file");
        assert_eq!(w.last_discard_file("/r").as_deref(), Some("a.txt"));
        assert!(w.last_unstage_file("/r").is_none());
        assert_eq!(w.local_commit_count("/r"), 0);
        assert_eq!(w.push_count("/r"), 0);
    }

    #[test]
    fn occupying_run_refuses_discard_and_does_not_call_git_write() {
        let w = FakeGitWrite::new();
        let occupying = occupying_run_id(Some(&occupying_proj("run-42")), None);
        let refused = perform_git_discard_file(&w, "/r", "a.txt", true, occupying.as_deref());
        assert!(!refused.ok);
        assert!(refused.message.contains("run-42"));
        assert!(w.last_discard_file("/r").is_none());
    }

    #[test]
    fn pd_git_discard_file_01_3_invalid_paths_refuse_without_mutation() {
        let w = FakeGitWrite::new();
        for path in [
            "",
            "-",
            "-A",
            "--force",
            "../x",
            "a/../b",
            ".",
            "missing.txt",
        ] {
            let failed = perform_git_discard_file(&w, "/r", path, true, None);
            assert!(!failed.ok, "{path}");
            assert!(w.last_discard_file("/r").is_none(), "{path}");
        }
    }
}
