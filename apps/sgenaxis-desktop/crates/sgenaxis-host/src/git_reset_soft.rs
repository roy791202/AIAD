//! Gated `git reset --soft <oid>` (ADV-RESET soft only).
//! Never `--hard` / `--mixed` / `-f` / `--force`. Never push / rebase / checkout.
//! Missing and option-like oids fail honestly. Index and worktree stay unchanged.

use sgenaxis_ports::{GitWriteApproval, GitWritePort};

/// Result of a gated reset-soft (mirrors desktop `GitWriteResultDto`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitResetSoftResult {
    pub ok: bool,
    pub op: String,
    pub message: String,
    pub local_preserved: bool,
}

impl GitResetSoftResult {
    fn refuse(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            op: "reset-soft".into(),
            message: message.into(),
            local_preserved: true,
        }
    }

    fn ok() -> Self {
        Self {
            ok: true,
            op: "reset-soft".into(),
            message: "reset-soft ok".into(),
            local_preserved: true,
        }
    }
}

/// Soft-gated reset-soft: unapproved never mutates.
pub fn perform_git_reset_soft(
    write: &dyn GitWritePort,
    repo: &str,
    oid: &str,
    approved: bool,
) -> GitResetSoftResult {
    if !approved {
        return GitResetSoftResult::refuse("approval denied; no mutation");
    }
    match write.reset_soft(repo, oid, GitWriteApproval::granted()) {
        Ok(()) => GitResetSoftResult::ok(),
        Err(e) => GitResetSoftResult::refuse(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sgenaxis_adapters::FakeGitWrite;

    #[test]
    fn approved_reset_soft_moves_head_only() {
        let w = FakeGitWrite::new();
        w.commit("/r", "A", GitWriteApproval::granted()).unwrap();
        w.commit("/r", "B", GitWriteApproval::granted()).unwrap();
        let oid_a = w.commit_hashes("/r")[0].clone();
        let ok = perform_git_reset_soft(&w, "/r", &oid_a, true);
        assert!(ok.ok);
        assert_eq!(ok.op, "reset-soft");
        assert_eq!(w.last_reset_soft("/r").as_deref(), Some(oid_a.as_str()));
        assert_eq!(w.local_commit_count("/r"), 2);
        assert_eq!(w.push_count("/r"), 0);
    }

    #[test]
    fn unapproved_refuses_without_mutation() {
        let w = FakeGitWrite::new();
        w.commit("/r", "A", GitWriteApproval::granted()).unwrap();
        let oid_a = w.commit_hashes("/r")[0].clone();
        let denied = perform_git_reset_soft(&w, "/r", &oid_a, false);
        assert!(!denied.ok);
        assert!(w.last_reset_soft("/r").is_none());
    }

    #[test]
    fn invalid_oids_refuse_without_mutation() {
        let w = FakeGitWrite::new();
        w.commit("/r", "A", GitWriteApproval::granted()).unwrap();
        for oid in ["", "missing-oid", "--hard", "-f", "--mixed", "-n"] {
            let failed = perform_git_reset_soft(&w, "/r", oid, true);
            assert!(!failed.ok, "{oid}");
            assert!(w.last_reset_soft("/r").is_none(), "{oid}");
        }
    }
}
