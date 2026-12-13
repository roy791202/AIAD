//! Gated `git fetch --no-prune -- <remote> [refspec]` (PD-GIT-FETCH-01).
//!
//! Remote-tracking refs only. Never merge / pull / rebase / checkout.
//! Never `--force` / `+refspec` / `--update-head-ok` / `--prune`.
//! Occupying Run/lease refuses before GitWritePort.

use sgenaxis_adapters::fetch_refspec_out_of_scope;
use sgenaxis_ports::{GitWriteApproval, GitWritePort};

use crate::git_switch::ACTIVE_LEASE_BLOCKS_SWITCH;

/// Result of a gated fetch (mirrors desktop `GitWriteResultDto`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitFetchResult {
    pub ok: bool,
    pub op: String,
    pub message: String,
    pub local_preserved: bool,
}

impl GitFetchResult {
    fn refuse(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            op: "fetch".into(),
            message: message.into(),
            local_preserved: true,
        }
    }

    fn ok() -> Self {
        Self {
            ok: true,
            op: "fetch".into(),
            message: "fetch ok".into(),
            local_preserved: true,
        }
    }
}

fn remote_out_of_scope(value: &str) -> bool {
    let t = value.trim();
    let lower = t.to_ascii_lowercase();
    t.starts_with('-')
        || t.contains('\0')
        || t.contains('\n')
        || t.contains(' ')
        || t.contains('\\')
        || t.contains(':')
        || matches!(
            lower.as_str(),
            "-f" | "--force"
                | "--fetch"
                | "-t"
                | "--tags"
                | "--no-tags"
                | "--mirror"
                | "set-url"
                | "prune"
                | "push"
                | "rm"
                | "remove"
                | "rename"
                | "update"
        )
}

/// Soft-gated fetch: unapproved, occupying Run, or out-of-scope tokens never mutate.
/// Empty remote defaults to `origin` (same as the desktop command).
/// Approved + no occupying Run fetches via GitWritePort (`git fetch --no-prune -- remote`).
pub fn perform_git_write_fetch(
    write: &dyn GitWritePort,
    repo: &str,
    remote: &str,
    refspec: Option<&str>,
    approved: bool,
    occupying_run: Option<&str>,
) -> Result<GitFetchResult, String> {
    let name = if remote.trim().is_empty() {
        "origin"
    } else {
        remote.trim()
    };
    if remote_out_of_scope(name) {
        return Err("fetch/force/set-url/push remote writes are out of scope".into());
    }
    let spec = refspec.map(str::trim).filter(|s| !s.is_empty());
    if let Some(s) = spec {
        if fetch_refspec_out_of_scope(s, Some(name)) {
            return Err("force/prune/update-head-ok fetch refspecs are out of scope".into());
        }
    }
    if !approved {
        return Ok(GitFetchResult::refuse("approval denied; no mutation"));
    }
    if let Some(run_id) = occupying_run.map(str::trim).filter(|s| !s.is_empty()) {
        return Ok(GitFetchResult::refuse(format!(
            "{ACTIVE_LEASE_BLOCKS_SWITCH}: occupying run {run_id}"
        )));
    }
    match write.fetch(repo, name, spec, GitWriteApproval::granted()) {
        Ok(()) => Ok(GitFetchResult::ok()),
        Err(e) => Ok(GitFetchResult::refuse(e.to_string())),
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
        w.add_remote(
            "/r",
            "origin",
            "https://example.invalid/r.git",
            GitWriteApproval::granted(),
        )
        .expect("seed remote");
    }

    #[test]
    fn pd_git_fetch_01_1_denied_does_not_call_git_write() {
        let w = FakeGitWrite::new();
        seed(&w);
        let head_before = w.local_head("/r");
        let denied = perform_git_write_fetch(&w, "/r", "origin", None, false, None).unwrap();
        assert!(!denied.ok);
        assert!(denied.local_preserved);
        assert!(w.last_fetch("/r").is_none());
        assert!(w.remote_tracking_refs("/r").is_empty());
        assert_eq!(w.local_head("/r"), head_before);
        assert!(w.switched_branch("/r").is_none());
        assert!(w.last_pull_ff_only("/r").is_none());
        assert!(w.last_fetch_prune("/r").is_none());
        assert_eq!(w.push_count("/r"), 0);
    }

    #[test]
    fn pd_git_fetch_01_2_granted_updates_remote_tracking_without_merge() {
        let w = FakeGitWrite::new();
        seed(&w);
        let head_before = w.local_head("/r");
        let none = occupying_run_id(Some(&WorkspaceProjection::default()), None);
        assert!(none.is_none());
        let ok = perform_git_write_fetch(&w, "/r", "origin", None, true, none.as_deref()).unwrap();
        assert!(ok.ok);
        assert_eq!(ok.op, "fetch");
        assert_eq!(w.last_fetch("/r"), Some(("origin".to_string(), None)));
        let refs = w.remote_tracking_refs("/r");
        assert_eq!(refs.len(), 1);
        assert_eq!(refs[0].0, "refs/remotes/origin/main");
        assert_eq!(w.local_head("/r"), head_before);
        assert!(w.switched_branch("/r").is_none());
        assert!(w.last_pull_ff_only("/r").is_none());
        assert!(w.last_fetch_prune("/r").is_none());
        assert_eq!(w.push_count("/r"), 0);
    }

    #[test]
    fn pd_git_fetch_01_2_occupying_run_refuses_and_does_not_call_git_write() {
        let w = FakeGitWrite::new();
        seed(&w);
        let occupying = occupying_run_id(Some(&occupying_proj("run-42")), None);
        assert_eq!(occupying.as_deref(), Some("run-42"));
        let refused =
            perform_git_write_fetch(&w, "/r", "origin", None, true, occupying.as_deref()).unwrap();
        assert!(!refused.ok);
        assert!(refused.local_preserved);
        assert!(
            refused.message.contains(ACTIVE_LEASE_BLOCKS_SWITCH),
            "must name occupying lease: {}",
            refused.message
        );
        assert!(
            refused.message.contains("run-42"),
            "must name occupying run: {}",
            refused.message
        );
        assert!(w.last_fetch("/r").is_none());
        assert!(w.remote_tracking_refs("/r").is_empty());
        assert!(w.switched_branch("/r").is_none());
        assert_eq!(w.push_count("/r"), 0);
    }

    #[test]
    fn pd_git_fetch_01_3_ghost_force_plus_refspec_prune_empty_fail_honestly() {
        let w = FakeGitWrite::new();
        seed(&w);

        let force = perform_git_write_fetch(
            &w,
            "/r",
            "origin",
            Some("+refs/heads/main:refs/remotes/origin/main"),
            true,
            None,
        )
        .unwrap_err();
        assert!(force.contains("out of scope"));

        let flag =
            perform_git_write_fetch(&w, "/r", "origin", Some("--force"), true, None).unwrap_err();
        assert!(flag.contains("out of scope"));

        let prune_spec =
            perform_git_write_fetch(&w, "/r", "origin", Some("--prune"), true, None).unwrap_err();
        assert!(prune_spec.contains("out of scope"));

        let prune_name =
            perform_git_write_fetch(&w, "/r", "--prune", None, true, None).unwrap_err();
        assert!(prune_name.contains("out of scope"));

        let force_name =
            perform_git_write_fetch(&w, "/r", "--force", None, true, None).unwrap_err();
        assert!(force_name.contains("out of scope"));

        perform_git_write_fetch(&w, "/r", "origin", Some("main:side"), true, None)
            .unwrap_err();
        perform_git_write_fetch(&w, "/r", "origin", Some("main:refs/heads/newbr"), true, None)
            .unwrap_err();
        perform_git_write_fetch(&w, "/r", "origin", Some("main:refs/tags/t1"), true, None)
            .unwrap_err();

        assert!(w.last_fetch("/r").is_none());

        let missing = perform_git_write_fetch(&w, "/r", "ghost", None, true, None).unwrap();
        assert!(!missing.ok);
        assert!(missing
            .message
            .to_ascii_lowercase()
            .contains("no such remote"));
        assert_eq!(w.configured_remotes("/r").len(), 1);
        assert!(w.remote_tracking_refs("/r").is_empty());
        assert!(w.last_fetch("/r").is_none());
        // SPEC_CONFLICT (PD-GIT-FETCH-01-3 empty): GitWritePort.fetch rejects
        // empty names (adapter named tests). This host path maps "" → origin,
        // matching git_write_fetch_gated_and_allowlisted. Empty is not asserted
        // here; do not change that command test or the .feature.
    }

    #[test]
    fn pd_git_fetch_01_3_main_colon_wrong_case_dest_does_not_mutate() {
        let w = FakeGitWrite::new();
        seed(&w);
        let tracking_before = w.remote_tracking_refs("/r");
        let branches_before = w.created_branches("/r");

        perform_git_write_fetch(
            &w,
            "/r",
            "origin",
            Some("main:REFS/REMOTES/ORIGIN/x"),
            true,
            None,
        )
        .unwrap_err();
        perform_git_write_fetch(
            &w,
            "/r",
            "origin",
            Some("main:refs/remotes/ORIGIN/x"),
            true,
            None,
        )
        .unwrap_err();

        assert!(w.last_fetch("/r").is_none());
        assert_eq!(w.remote_tracking_refs("/r"), tracking_before);
        assert_eq!(w.created_branches("/r"), branches_before);
        assert!(w.switched_branch("/r").is_none());
        assert_eq!(w.push_count("/r"), 0);
    }
}
