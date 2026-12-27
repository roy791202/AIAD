//! PD-GIT-02 TDD — approval gate, push-fail preserves state, credential redaction.
//!
//! Temp dirs only for StdGitWrite; never touches user repos.

use eluslot_ports::{GitWriteApproval, GitWritePort, PortError};

use crate::fake::FakeGitWrite;
use crate::git_write::{
    redact_credentials, GatedGitWrite, GIT_WRITE_GATED_MSG, GIT_WRITE_NOT_APPROVED_MSG,
};

#[cfg(feature = "std-adapters")]
use crate::StdGitWrite;

#[test]
fn redact_credentials_strips_url_userinfo_and_tokens() {
    let raw =
        "fatal: Authentication failed for 'https://alice:s3cretTOKEN@github.com/org/repo.git'\n\
               Authorization: Bearer leaky-jwt-value\n\
               password=hunter2 token=abc123";
    let clean = redact_credentials(raw);
    assert!(
        !clean.contains("s3cretTOKEN"),
        "password must not leak: {clean}"
    );
    assert!(
        !clean.contains("leaky-jwt-value"),
        "bearer must not leak: {clean}"
    );
    assert!(
        !clean.contains("hunter2"),
        "password= must not leak: {clean}"
    );
    assert!(!clean.contains("abc123"), "token= must not leak: {clean}");
    assert!(
        clean.contains("***") || clean.contains("[REDACTED]"),
        "expected redaction markers: {clean}"
    );
}

#[test]
fn gated_git_write_blocks_even_when_approved() {
    let w = GatedGitWrite::new();
    let c = w.commit("/any", "msg", GitWriteApproval::granted());
    assert!(matches!(c, Err(PortError::PermissionDenied(ref m)) if m == GIT_WRITE_GATED_MSG));
    let p = w.push("/any", "origin", Some("main"), GitWriteApproval::granted());
    assert!(matches!(p, Err(PortError::PermissionDenied(_))));
}

#[test]
fn fake_write_denies_without_approval() {
    let w = FakeGitWrite::new();
    let err = w
        .commit("/r", "x", GitWriteApproval::denied())
        .expect_err("must deny");
    assert!(matches!(err, PortError::PermissionDenied(ref m) if m == GIT_WRITE_NOT_APPROVED_MSG));
    assert!(w.local_commit_count("/r") == 0);
    let err = w
        .push("/r", "origin", None, GitWriteApproval::denied())
        .expect_err("must deny");
    assert!(matches!(err, PortError::PermissionDenied(_)));
}

#[test]
fn fake_write_commit_when_approved() {
    let w = FakeGitWrite::new();
    w.commit("/r", "feat: one", GitWriteApproval::granted())
        .expect("approved commit");
    assert_eq!(w.local_commit_count("/r"), 1);
    assert_eq!(w.last_commit_message("/r").as_deref(), Some("feat: one"));
}

#[test]
fn fake_push_failure_preserves_local_commits_and_redacts() {
    let w = FakeGitWrite::new();
    w.commit("/r", "local keep", GitWriteApproval::granted())
        .unwrap();
    assert_eq!(w.local_commit_count("/r"), 1);

    w.fail_next_push(
        "/r",
        "remote rejected: https://ci:p@ssw0rd@example.com/r.git Authentication failed",
    );
    let err = w
        .push("/r", "origin", None, GitWriteApproval::granted())
        .expect_err("injected push fail");

    // Failure preserves local state (INV: 遠端寫入失敗保留本機 commit).
    assert_eq!(w.local_commit_count("/r"), 1);
    assert_eq!(w.last_commit_message("/r").as_deref(), Some("local keep"));

    let rendered = err.to_string();
    assert!(
        !rendered.contains("p@ssw0rd"),
        "credential leaked in error: {rendered}"
    );
    assert!(
        matches!(err, PortError::Git(_)),
        "push failures surface as Git errors"
    );
}

#[test]
fn fake_approved_push_clears_fail_flag() {
    let w = FakeGitWrite::new();
    w.commit("/r", "ok", GitWriteApproval::granted()).unwrap();
    w.push(
        "/r",
        "origin",
        Some("HEAD:main"),
        GitWriteApproval::granted(),
    )
    .expect("push ok");
    assert_eq!(w.push_count("/r"), 1);
}

#[cfg(feature = "std-adapters")]
mod std_write_temp {
    use super::*;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static SEQ: AtomicU64 = AtomicU64::new(0);

    fn unique_temp(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!("sgenaxis-pd-git-02-{label}-{nanos}-{n}"))
    }

    fn git(cwd: &Path, args: &[&str]) {
        let out = Command::new("git")
            .args(args)
            .current_dir(cwd)
            .output()
            .expect("spawn git");
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn init_identity(repo: &Path) {
        git(repo, &["config", "user.email", "pd-git-02@test.local"]);
        git(repo, &["config", "user.name", "PD-GIT-02 Test"]);
        // Avoid signing / hooks in temp fixtures.
        git(repo, &["config", "commit.gpgsign", "false"]);
        // Windows Git defaults to autocrlf=true; stash apply/pop then rewrites
        // seeded LF files as CRLF and breaks exact content assertions.
        git(repo, &["config", "core.autocrlf", "false"]);
        git(repo, &["config", "core.eol", "lf"]);
    }

    fn make_worktree_with_bare_remote() -> (PathBuf, PathBuf) {
        let root = unique_temp("pair");
        fs::create_dir_all(&root).unwrap();
        let bare = root.join("remote.git");
        let work = root.join("work");
        fs::create_dir_all(&work).unwrap();

        // Pin bare default to `main` so clone checks out a real branch (bare
        // `git init` often leaves HEAD → master while we only push `main`).
        git(
            &root,
            &["init", "--bare", "-b", "main", bare.to_str().unwrap()],
        );
        git(&work, &["init", "-b", "main"]);
        init_identity(&work);
        fs::write(work.join("a.txt"), "v1\n").unwrap();
        git(&work, &["add", "a.txt"]);
        git(&work, &["commit", "-m", "seed"]);
        git(
            &work,
            &["remote", "add", "origin", bare.to_str().expect("utf8 path")],
        );
        git(&work, &["push", "-u", "origin", "main"]);
        (work, bare)
    }

    #[test]
    fn std_write_denies_without_approval_no_mutation() {
        let (work, _bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        let before = Command::new("git")
            .args(["-C", repo, "rev-parse", "HEAD"])
            .output()
            .unwrap();
        let head_before = String::from_utf8_lossy(&before.stdout).trim().to_string();

        fs::write(work.join("a.txt"), "dirty\n").unwrap();
        let w = StdGitWrite::new();
        let err = w
            .commit(repo, "should not land", GitWriteApproval::denied())
            .expect_err("denied");
        assert!(matches!(err, PortError::PermissionDenied(_)));

        let after = Command::new("git")
            .args(["-C", repo, "rev-parse", "HEAD"])
            .output()
            .unwrap();
        let head_after = String::from_utf8_lossy(&after.stdout).trim().to_string();
        assert_eq!(head_before, head_after, "unapproved commit must not mutate");
        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    #[test]
    fn std_write_approved_commit_and_push() {
        let (work, _bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        fs::write(work.join("a.txt"), "v2\n").unwrap();

        let w = StdGitWrite::new();
        w.commit(repo, "feat: v2", GitWriteApproval::granted())
            .expect("commit");
        w.push(repo, "origin", Some("main"), GitWriteApproval::granted())
            .expect("push");

        let log = Command::new("git")
            .args(["-C", repo, "log", "-1", "--pretty=%s"])
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&log.stdout).trim(), "feat: v2");
        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    #[test]
    fn std_push_non_fast_forward_preserves_local_commit() {
        let (work, bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        let root = work.parent().unwrap();

        // Advance remote independently (fixture may force-push; StdGitWrite never does).
        let other = root.join("other");
        let clone = Command::new("git")
            .args(["clone", bare.to_str().unwrap(), other.to_str().unwrap()])
            .current_dir(root)
            .output()
            .expect("spawn clone");
        assert!(
            clone.status.success(),
            "clone failed: {}",
            String::from_utf8_lossy(&clone.stderr)
        );
        init_identity(&other);
        fs::write(other.join("remote-only.txt"), "x\n").unwrap();
        git(&other, &["add", "remote-only.txt"]);
        git(&other, &["commit", "-m", "remote advance"]);
        // Force only in fixture setup to create divergence; product path forbids force.
        git(&other, &["push", "--force", "origin", "HEAD:main"]);

        fs::write(work.join("a.txt"), "local-ahead\n").unwrap();
        let w = StdGitWrite::new();
        w.commit(repo, "local only", GitWriteApproval::granted())
            .unwrap();
        let head = Command::new("git")
            .args(["-C", repo, "rev-parse", "HEAD"])
            .output()
            .unwrap();
        let local_head = String::from_utf8_lossy(&head.stdout).trim().to_string();

        let err = w
            .push(repo, "origin", Some("main"), GitWriteApproval::granted())
            .expect_err("non-ff push must fail");
        assert!(matches!(err, PortError::Git(_)));

        let head2 = Command::new("git")
            .args(["-C", repo, "rev-parse", "HEAD"])
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&head2.stdout).trim(),
            local_head,
            "push failure must preserve local commit"
        );
        let subj = Command::new("git")
            .args(["-C", repo, "log", "-1", "--pretty=%s"])
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&subj.stdout).trim(), "local only");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn std_write_redacts_credentials_in_errors() {
        // Unit-level via the same helper StdGitWrite uses — injected stderr path.
        let dirty = "fatal: could not read Password for 'https://bot:ghp_LEAKEDSECRET@host/r.git'";
        let clean = crate::git_write::redact_credentials(dirty);
        assert!(!clean.contains("ghp_LEAKEDSECRET"));
        assert!(!clean.contains("bot:ghp_"));
    }

    fn head_ref(repo: &str) -> String {
        let out = Command::new("git")
            .args(["-C", repo, "rev-parse", "--abbrev-ref", "HEAD"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    // PD-GIT-SWITCH-02 RED: approved switch moves HEAD to an existing local branch.
    #[test]
    fn std_write_switch_moves_head_to_existing_branch() {
        let (work, _bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        // Second local branch at the seed commit; stay on main.
        git(&work, &["branch", "feature"]);
        assert_eq!(head_ref(repo), "main", "fixture starts on main");

        let w = StdGitWrite::new();
        w.switch_branch(repo, "feature", GitWriteApproval::granted())
            .expect("approved switch");

        assert_eq!(head_ref(repo), "feature", "approved switch must move HEAD");
        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    fn local_config(repo: &str, key: &str) -> String {
        let out = Command::new("git")
            .args(["-C", repo, "config", "--local", "--get", key])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    #[test]
    fn std_write_identity_sets_local_not_global_when_approved() {
        let (work, _bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        let unique = format!("sgenaxis-settings-{}", SEQ.fetch_add(1, Ordering::Relaxed));
        let email = format!("{unique}@example.invalid");

        let w = StdGitWrite::new();
        w.set_identity(
            repo,
            "should not land",
            "nope@example.invalid",
            GitWriteApproval::denied(),
        )
        .expect_err("denied identity must not mutate");
        assert_ne!(local_config(repo, "user.name"), "should not land");

        w.set_identity(repo, &unique, &email, GitWriteApproval::granted())
            .expect("approved identity");
        assert_eq!(local_config(repo, "user.name"), unique);
        assert_eq!(local_config(repo, "user.email"), email);

        let global = Command::new("git")
            .args(["config", "--global", "--get", "user.name"])
            .output()
            .unwrap();
        let global_name = String::from_utf8_lossy(&global.stdout).trim().to_string();
        assert_ne!(
            global_name, unique,
            "identity write must never land in --global"
        );

        w.set_identity(
            repo,
            "--global",
            "x@example.invalid",
            GitWriteApproval::granted(),
        )
        .expect_err("global flag as name is out of scope");
        assert_eq!(local_config(repo, "user.name"), unique);

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    #[test]
    fn std_write_ignore_writes_root_gitignore_without_untracking() {
        let (work, _bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        fs::write(work.join("keep.txt"), "tracked\n").unwrap();
        git(&work, &["add", "keep.txt"]);
        git(&work, &["commit", "-m", "keep tracked"]);

        let w = StdGitWrite::new();
        w.set_ignore(repo, "keep.txt\n", GitWriteApproval::denied())
            .expect_err("denied ignore must not mutate");
        assert!(
            !work.join(".gitignore").exists() || {
                let body = fs::read_to_string(work.join(".gitignore")).unwrap_or_default();
                !body.contains("keep.txt")
            }
        );

        w.set_ignore(repo, "keep.txt\n*.tmp\n", GitWriteApproval::granted())
            .expect("approved ignore");
        let body = fs::read_to_string(work.join(".gitignore")).expect("gitignore written");
        assert_eq!(body, "keep.txt\n*.tmp\n");

        let tracked = Command::new("git")
            .args(["-C", repo, "ls-files", "--", "keep.txt"])
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&tracked.stdout).trim(),
            "keep.txt",
            "writing .gitignore must not stop tracking existing files"
        );

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    fn stash_list(repo: &str) -> String {
        let out = Command::new("git")
            .args(["-C", repo, "stash", "list"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).to_string()
    }

    fn unmerged(repo: &str) -> String {
        let out = Command::new("git")
            .args(["-C", repo, "ls-files", "-u"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).to_string()
    }

    fn is_honest_stash_failure(err: &PortError, repo: &str) -> bool {
        let msg = err.to_string().to_ascii_lowercase();
        msg.contains("conflict")
            || msg.contains("abort")
            || msg.contains("overwritten")
            || !unmerged(repo).trim().is_empty()
    }

    fn seed_stash(work: &Path) {
        fs::write(work.join("a.txt"), "stashed\n").unwrap();
        git(work, &["stash", "push", "-m", "wip"]);
    }

    #[test]
    fn std_write_stash_apply_keeps_stash_when_approved() {
        let (work, _bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        seed_stash(&work);
        assert!(stash_list(repo).contains("stash@{0}"));
        assert_eq!(fs::read_to_string(work.join("a.txt")).unwrap(), "v1\n");

        let w = StdGitWrite::new();
        w.stash_apply(repo, "stash@{0}", GitWriteApproval::denied())
            .expect_err("denied apply must not mutate");
        assert_eq!(fs::read_to_string(work.join("a.txt")).unwrap(), "v1\n");
        assert!(stash_list(repo).contains("stash@{0}"));

        w.stash_apply(repo, "-q", GitWriteApproval::granted())
            .expect_err("quiet flag is out of scope");
        w.stash_apply(repo, "drop", GitWriteApproval::granted())
            .expect_err("drop is out of scope");

        w.stash_apply(repo, "stash@{0}", GitWriteApproval::granted())
            .expect("approved apply");
        assert_eq!(fs::read_to_string(work.join("a.txt")).unwrap(), "stashed\n");
        assert!(
            stash_list(repo).contains("stash@{0}"),
            "apply must keep the stash: {}",
            stash_list(repo)
        );

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    #[test]
    fn std_write_stash_pop_drops_only_on_success() {
        let (work, _bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        seed_stash(&work);
        assert!(stash_list(repo).contains("stash@{0}"));

        let w = StdGitWrite::new();
        w.stash_pop(repo, "stash@{0}", GitWriteApproval::denied())
            .expect_err("denied pop must not mutate");
        assert!(stash_list(repo).contains("stash@{0}"));

        w.stash_pop(repo, "stash@{0}", GitWriteApproval::granted())
            .expect("approved pop");
        assert_eq!(fs::read_to_string(work.join("a.txt")).unwrap(), "stashed\n");
        assert!(
            stash_list(repo).trim().is_empty(),
            "successful pop must remove the stash: {}",
            stash_list(repo)
        );

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    #[test]
    fn std_write_stash_conflict_preserves_stash_and_does_not_invent_success() {
        let (work, _bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        seed_stash(&work);
        fs::write(work.join("a.txt"), "other\n").unwrap();
        git(&work, &["add", "a.txt"]);
        git(&work, &["commit", "-m", "divergent"]);

        let w = StdGitWrite::new();
        let apply_err = w
            .stash_apply(repo, "stash@{0}", GitWriteApproval::granted())
            .expect_err("conflicting apply must fail");
        assert!(matches!(apply_err, PortError::Git(_)));
        assert!(
            is_honest_stash_failure(&apply_err, repo),
            "conflict must not be hidden by -q: {apply_err}"
        );
        assert!(
            stash_list(repo).contains("stash@{0}"),
            "apply conflict must keep the stash"
        );

        git(&work, &["reset", "--hard", "HEAD"]);
        let pop_err = w
            .stash_pop(repo, "stash@{0}", GitWriteApproval::granted())
            .expect_err("conflicting pop must fail");
        assert!(matches!(pop_err, PortError::Git(_)));
        assert!(
            stash_list(repo).contains("stash@{0}"),
            "pop conflict must keep the stash; must not invent success"
        );
        assert!(
            is_honest_stash_failure(&pop_err, repo),
            "pop conflict must leave honest repo state: {pop_err}"
        );

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    #[test]
    fn std_write_stash_drop_removes_only_the_named_stash() {
        let (work, _bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        seed_stash(&work);
        assert!(stash_list(repo).contains("stash@{0}"));

        let w = StdGitWrite::new();
        w.stash_drop(repo, "stash@{0}", GitWriteApproval::denied())
            .expect_err("denied drop must not mutate");
        assert!(stash_list(repo).contains("stash@{0}"));

        w.stash_drop(repo, "clear", GitWriteApproval::granted())
            .expect_err("clear is out of scope");
        assert!(stash_list(repo).contains("stash@{0}"));

        w.stash_drop(repo, "stash@{0}", GitWriteApproval::granted())
            .expect("approved drop");
        assert!(
            stash_list(repo).trim().is_empty(),
            "successful drop must remove the named stash: {}",
            stash_list(repo)
        );

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    #[test]
    fn std_write_stash_drop_missing_fails_honestly() {
        let (work, _bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        seed_stash(&work);
        assert!(stash_list(repo).contains("stash@{0}"));

        let w = StdGitWrite::new();
        let err = w
            .stash_drop(repo, "stash@{9}", GitWriteApproval::granted())
            .expect_err("missing stash must fail");
        assert!(matches!(err, PortError::Git(_)));
        let msg = err.to_string().to_ascii_lowercase();
        assert!(
            msg.contains("stash@{9}") || msg.contains("not a valid reference"),
            "missing drop must fail honestly: {err}"
        );
        assert!(
            stash_list(repo).contains("stash@{0}"),
            "failed drop must leave existing stashes: {}",
            stash_list(repo)
        );

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    #[test]
    fn std_write_stash_push_tracked_only_when_approved() {
        let (work, _bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        fs::write(work.join("a.txt"), "tracked dirty\n").unwrap();
        fs::write(work.join("untracked.txt"), "leave me\n").unwrap();

        let w = StdGitWrite::new();
        w.stash_push(repo, "wip", GitWriteApproval::denied())
            .expect_err("denied push must not mutate");
        assert_eq!(
            fs::read_to_string(work.join("a.txt")).unwrap(),
            "tracked dirty\n"
        );
        assert!(stash_list(repo).trim().is_empty());

        w.stash_push(repo, "   ", GitWriteApproval::granted())
            .expect_err("empty message must fail");
        assert!(stash_list(repo).trim().is_empty());

        w.stash_push(repo, "WIP: panel", GitWriteApproval::granted())
            .expect("approved tracked-only push");
        assert_eq!(fs::read_to_string(work.join("a.txt")).unwrap(), "v1\n");
        assert_eq!(
            fs::read_to_string(work.join("untracked.txt")).unwrap(),
            "leave me\n",
            "tracked-only push must not consume untracked files"
        );
        let list = stash_list(repo);
        assert!(
            list.contains("WIP: panel"),
            "stash list must include the message: {list}"
        );
        assert!(
            list.contains("stash@{0}"),
            "successful push must create a stash: {list}"
        );

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    fn tag_list(repo: &str) -> String {
        let out = Command::new("git")
            .args(["-C", repo, "tag", "-l"])
            .output()
            .expect("git tag -l");
        String::from_utf8_lossy(&out.stdout).to_string()
    }

    fn tag_object_type(repo: &str, name: &str) -> String {
        let spec = format!("refs/tags/{name}");
        let out = Command::new("git")
            .args(["-C", repo, "cat-file", "-t", &spec])
            .output()
            .expect("git cat-file -t");
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    #[test]
    fn std_write_create_tag_lightweight_and_annotated_when_approved() {
        let (work, _bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        let w = StdGitWrite::new();

        w.create_tag(repo, "v1.0.0", "", GitWriteApproval::denied())
            .expect_err("denied tag must not mutate");
        assert!(tag_list(repo).trim().is_empty());

        w.create_tag(repo, "  ", "", GitWriteApproval::granted())
            .expect_err("empty name must fail");
        assert!(tag_list(repo).trim().is_empty());

        w.create_tag(repo, "-f", "", GitWriteApproval::granted())
            .expect_err("force flag name is out of scope");
        w.create_tag(repo, "--delete", "", GitWriteApproval::granted())
            .expect_err("delete is out of scope");
        assert!(tag_list(repo).trim().is_empty());

        w.create_tag(repo, "v1.0.0", "", GitWriteApproval::granted())
            .expect("approved lightweight");
        let list = tag_list(repo);
        assert!(list.contains("v1.0.0"), "lightweight tag missing: {list}");
        assert_eq!(tag_object_type(repo, "v1.0.0"), "commit");

        w.create_tag(repo, "v1.1.0", "release notes", GitWriteApproval::granted())
            .expect("approved annotated");
        let list = tag_list(repo);
        assert!(list.contains("v1.1.0"), "annotated tag missing: {list}");
        assert_eq!(tag_object_type(repo, "v1.1.0"), "tag");

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    #[test]
    fn std_write_create_tag_duplicate_fails_honestly() {
        let (work, _bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        let w = StdGitWrite::new();
        w.create_tag(repo, "v1.0.0", "first", GitWriteApproval::granted())
            .expect("first tag");
        let err = w
            .create_tag(repo, "v1.0.0", "overwrite", GitWriteApproval::granted())
            .expect_err("duplicate must fail without -f");
        assert!(matches!(err, PortError::Git(_)));
        let msg = err.to_string().to_ascii_lowercase();
        assert!(
            msg.contains("already exists") || msg.contains("v1.0.0"),
            "duplicate must fail honestly: {err}"
        );
        assert_eq!(tag_object_type(repo, "v1.0.0"), "tag");
        let log = Command::new("git")
            .args(["-C", repo, "tag", "-l", "-n1", "v1.0.0"])
            .output()
            .unwrap();
        let annotated = String::from_utf8_lossy(&log.stdout);
        assert!(
            annotated.contains("first"),
            "duplicate must not overwrite annotated message: {annotated}"
        );
        assert!(
            !annotated.contains("overwrite"),
            "duplicate must not force-update: {annotated}"
        );

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    #[test]
    fn std_write_push_tag_annotated_and_lightweight_when_approved() {
        let (work, bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        let w = StdGitWrite::new();
        w.create_tag(repo, "v1.0.0", "", GitWriteApproval::granted())
            .expect("light");
        w.create_tag(repo, "v1.1.0", "release notes", GitWriteApproval::granted())
            .expect("annotated");
        assert!(remote_tag_list(&bare).trim().is_empty());

        w.push_tag(repo, "origin", "v1.0.0", GitWriteApproval::denied())
            .expect_err("denied must not mutate remote");
        assert!(remote_tag_list(&bare).trim().is_empty());

        w.push_tag(repo, "origin", "-f", GitWriteApproval::granted())
            .expect_err("force flag is out of scope");
        w.push_tag(repo, "origin", "+v1.0.0", GitWriteApproval::granted())
            .expect_err("+refspec is out of scope");
        w.push_tag(repo, "origin", "--tags", GitWriteApproval::granted())
            .expect_err("bulk --tags is out of scope");
        w.push_tag(repo, "origin", "--all", GitWriteApproval::granted())
            .expect_err("bulk --all is out of scope");
        w.push_tag(
            repo,
            "origin",
            "refs/heads/main",
            GitWriteApproval::granted(),
        )
        .expect_err("branch refspec is out of scope");
        w.push_tag(
            repo,
            "https://example.invalid/r.git",
            "v1.0.0",
            GitWriteApproval::granted(),
        )
        .expect_err("url-like remote is out of scope");
        assert!(remote_tag_list(&bare).trim().is_empty());
        assert_eq!(
            Command::new("git")
                .args(["-C", repo, "rev-parse", "--abbrev-ref", "HEAD"])
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .unwrap(),
            "main",
            "tag push must not switch branches"
        );

        let ghost = w
            .push_tag(repo, "ghost", "v1.0.0", GitWriteApproval::granted())
            .expect_err("unknown remote");
        assert!(matches!(ghost, PortError::Git(_)));
        let remotes = Command::new("git")
            .args(["-C", repo, "remote"])
            .output()
            .unwrap();
        let listed = String::from_utf8_lossy(&remotes.stdout);
        assert!(!listed.lines().any(|l| l.trim() == "ghost"));

        let missing = w
            .push_tag(repo, "origin", "v9.9.9", GitWriteApproval::granted())
            .expect_err("missing local tag");
        assert!(matches!(missing, PortError::Git(_)));

        w.push_tag(repo, "  ", "v1.0.0", GitWriteApproval::granted())
            .expect("lightweight default origin");
        w.push_tag(repo, "origin", "v1.1.0", GitWriteApproval::granted())
            .expect("annotated");
        let remote_tags = remote_tag_list(&bare);
        assert!(
            remote_tags.contains("v1.0.0"),
            "lightweight tag missing on remote: {remote_tags}"
        );
        assert!(
            remote_tags.contains("v1.1.0"),
            "annotated tag missing on remote: {remote_tags}"
        );
        assert_eq!(tag_object_type(bare.to_str().unwrap(), "v1.0.0"), "commit");
        assert_eq!(tag_object_type(bare.to_str().unwrap(), "v1.1.0"), "tag");

        let exists = w
            .push_tag(repo, "origin", "v1.0.0", GitWriteApproval::granted())
            .expect_err("existing remote tag must fail closed");
        assert!(matches!(exists, PortError::Git(_)));
        let msg = exists.to_string().to_ascii_lowercase();
        assert!(
            msg.contains("already exists") || msg.contains("v1.0.0"),
            "existing remote tag must fail honestly: {exists}"
        );

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    fn remote_tag_list(bare: &Path) -> String {
        let out = Command::new("git")
            .args(["-C", bare.to_str().unwrap(), "tag", "-l"])
            .output()
            .expect("git tag -l remote");
        String::from_utf8_lossy(&out.stdout).to_string()
    }

    #[test]
    fn std_write_delete_tag_local_only_when_approved() {
        let (work, bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        git(&work, &["tag", "v1.0.0"]);
        git(&work, &["tag", "-a", "-m", "keep", "v1.1.0"]);
        git(&work, &["push", "origin", "v1.0.0"]);
        assert!(tag_list(repo).contains("v1.0.0"));
        assert!(remote_tag_list(&bare).contains("v1.0.0"));

        let w = StdGitWrite::new();
        w.delete_tag(repo, "v1.0.0", GitWriteApproval::denied())
            .expect_err("denied delete must not mutate");
        assert!(tag_list(repo).contains("v1.0.0"));
        assert!(remote_tag_list(&bare).contains("v1.0.0"));

        w.delete_tag(repo, "  ", GitWriteApproval::granted())
            .expect_err("empty name must fail");
        w.delete_tag(repo, "-f", GitWriteApproval::granted())
            .expect_err("force flag name is out of scope");
        w.delete_tag(repo, "--delete", GitWriteApproval::granted())
            .expect_err("delete flag as name is out of scope");
        assert!(tag_list(repo).contains("v1.0.0"));

        w.delete_tag(repo, "v1.0.0", GitWriteApproval::granted())
            .expect("approved local delete");
        let list = tag_list(repo);
        assert!(!list.contains("v1.0.0"), "local tag must be gone: {list}");
        assert!(
            list.contains("v1.1.0"),
            "other local tags must remain: {list}"
        );
        assert!(
            remote_tag_list(&bare).contains("v1.0.0"),
            "local delete must never push --delete: {}",
            remote_tag_list(&bare)
        );

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    #[test]
    fn std_write_delete_tag_missing_fails_honestly() {
        let (work, _bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        git(&work, &["tag", "v1.0.0"]);
        assert!(tag_list(repo).contains("v1.0.0"));

        let w = StdGitWrite::new();
        let err = w
            .delete_tag(repo, "v9.9.9", GitWriteApproval::granted())
            .expect_err("missing tag must fail");
        assert!(matches!(err, PortError::Git(_)));
        let msg = err.to_string().to_ascii_lowercase();
        assert!(
            msg.contains("v9.9.9") || msg.contains("not found") || msg.contains("not exist"),
            "missing delete must fail honestly: {err}"
        );
        assert!(
            tag_list(repo).contains("v1.0.0"),
            "failed delete must leave existing tags: {}",
            tag_list(repo)
        );

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    fn local_branch_list(repo: &str) -> String {
        let out = Command::new("git")
            .args(["-C", repo, "branch", "--list"])
            .output()
            .expect("git branch --list");
        String::from_utf8_lossy(&out.stdout).to_string()
    }

    #[test]
    fn std_write_create_branch_from_head_without_switch_when_approved() {
        let (work, _bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        assert_eq!(head_ref(repo), "main");
        let w = StdGitWrite::new();

        w.create_branch(repo, "feature/slot", GitWriteApproval::denied())
            .expect_err("denied create must not mutate");
        assert!(!local_branch_list(repo).contains("feature/slot"));
        assert_eq!(head_ref(repo), "main");

        w.create_branch(repo, "  ", GitWriteApproval::granted())
            .expect_err("empty name must fail");
        w.create_branch(repo, "-D", GitWriteApproval::granted())
            .expect_err("delete flag name is out of scope");
        w.create_branch(repo, "-C", GitWriteApproval::granted())
            .expect_err("force-create flag name is out of scope");
        w.create_branch(repo, "--set-upstream", GitWriteApproval::granted())
            .expect_err("upstream is out of scope");
        w.create_branch(repo, "bad..name", GitWriteApproval::granted())
            .expect_err("invalid name must fail");
        assert_eq!(head_ref(repo), "main");
        assert!(!local_branch_list(repo).contains("feature/slot"));

        w.create_branch(repo, "feature/slot", GitWriteApproval::granted())
            .expect("approved create");
        let list = local_branch_list(repo);
        assert!(
            list.contains("feature/slot"),
            "local branch missing: {list}"
        );
        assert_eq!(
            head_ref(repo),
            "main",
            "create must not switch HEAD as a side effect"
        );

        let dup = w
            .create_branch(repo, "feature/slot", GitWriteApproval::granted())
            .expect_err("duplicate must fail without -f/-C");
        assert!(matches!(dup, PortError::Git(_)));
        let msg = dup.to_string().to_ascii_lowercase();
        assert!(
            msg.contains("already exists") || msg.contains("feature/slot"),
            "duplicate must fail honestly: {dup}"
        );
        assert_eq!(head_ref(repo), "main");

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    #[test]
    fn std_write_delete_branch_safe_only_when_approved() {
        let (work, _bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        git(&work, &["branch", "--", "feature/slot"]);
        git(&work, &["checkout", "-b", "unmerged"]);
        fs::write(work.join("a.txt"), "v2-unmerged\n").unwrap();
        git(&work, &["add", "a.txt"]);
        git(&work, &["commit", "-m", "unmerged"]);
        git(&work, &["checkout", "main"]);
        assert_eq!(head_ref(repo), "main");
        let w = StdGitWrite::new();

        w.delete_branch(repo, "feature/slot", GitWriteApproval::denied())
            .expect_err("denied delete must not mutate");
        assert!(local_branch_list(repo).contains("feature/slot"));
        assert_eq!(head_ref(repo), "main");

        w.delete_branch(repo, "  ", GitWriteApproval::granted())
            .expect_err("empty name must fail");
        w.delete_branch(repo, "-D", GitWriteApproval::granted())
            .expect_err("force-delete flag name is out of scope");
        w.delete_branch(repo, "-r", GitWriteApproval::granted())
            .expect_err("remote-tracking flag name is out of scope");
        w.delete_branch(repo, "../evil", GitWriteApproval::granted())
            .expect_err("path traversal name is out of scope");
        w.delete_branch(repo, "main", GitWriteApproval::granted())
            .expect_err("current HEAD must not be deleted");
        assert_eq!(head_ref(repo), "main");
        assert!(local_branch_list(repo).contains("feature/slot"));
        assert!(local_branch_list(repo).contains("unmerged"));

        let unmerged = w
            .delete_branch(repo, "unmerged", GitWriteApproval::granted())
            .expect_err("unmerged must fail without -D");
        assert!(matches!(unmerged, PortError::Git(_)));
        let umsg = unmerged.to_string().to_ascii_lowercase();
        assert!(
            umsg.contains("not fully merged") || umsg.contains("unmerged"),
            "unmerged must fail honestly: {unmerged}"
        );
        assert!(
            local_branch_list(repo).contains("unmerged"),
            "failed -d must leave the unmerged branch"
        );
        assert_eq!(head_ref(repo), "main");

        let missing = w
            .delete_branch(repo, "ghost", GitWriteApproval::granted())
            .expect_err("missing branch must fail");
        assert!(matches!(missing, PortError::Git(_)));

        w.delete_branch(repo, "feature/slot", GitWriteApproval::granted())
            .expect("approved safe delete");
        let list = local_branch_list(repo);
        assert!(
            !list.contains("feature/slot"),
            "merged local branch should be gone: {list}"
        );
        assert!(list.contains("unmerged"), "unmerged branch must remain");
        assert_eq!(
            head_ref(repo),
            "main",
            "delete must not switch HEAD as a side effect"
        );

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    #[test]
    fn std_write_rename_branch_non_force_only_when_approved() {
        let (work, _bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        git(&work, &["branch", "--", "feature/slot"]);
        git(&work, &["branch", "--", "taken"]);
        git(&work, &["checkout", "--detach"]);
        assert_eq!(head_ref(repo), "HEAD");
        let w = StdGitWrite::new();

        w.rename_branch(
            repo,
            "feature/slot",
            "feature/renamed",
            GitWriteApproval::denied(),
        )
        .expect_err("denied rename must not mutate");
        let list = local_branch_list(repo);
        assert!(list.contains("feature/slot"));
        assert!(!list.contains("feature/renamed"));

        w.rename_branch(repo, "  ", "feature/renamed", GitWriteApproval::granted())
            .expect_err("empty old name must fail");
        w.rename_branch(repo, "feature/slot", "-M", GitWriteApproval::granted())
            .expect_err("force-rename flag name is out of scope");
        w.rename_branch(repo, "-m", "feature/renamed", GitWriteApproval::granted())
            .expect_err("leading dash is out of scope");
        w.rename_branch(repo, "../evil", "ok", GitWriteApproval::granted())
            .expect_err("path traversal name is out of scope");
        w.rename_branch(repo, "feature/slot", ".git", GitWriteApproval::granted())
            .expect_err(".git name is out of scope");
        w.rename_branch(repo, "HEAD", "from-detach", GitWriteApproval::granted())
            .expect_err("detached HEAD rename must fail honestly");
        assert_eq!(head_ref(repo), "HEAD");
        assert!(local_branch_list(repo).contains("feature/slot"));

        git(&work, &["checkout", "main"]);
        assert_eq!(head_ref(repo), "main");

        let taken = w
            .rename_branch(repo, "feature/slot", "taken", GitWriteApproval::granted())
            .expect_err("existing target must fail without -M");
        assert!(matches!(taken, PortError::Git(_) | PortError::Other(_)));
        let tmsg = taken.to_string().to_ascii_lowercase();
        assert!(
            tmsg.contains("already exists") || tmsg.contains("taken"),
            "existing target must fail honestly: {taken}"
        );
        assert!(local_branch_list(repo).contains("feature/slot"));
        assert!(local_branch_list(repo).contains("taken"));

        let missing = w
            .rename_branch(
                repo,
                "ghost",
                "feature/renamed",
                GitWriteApproval::granted(),
            )
            .expect_err("missing branch must fail");
        assert!(matches!(missing, PortError::Git(_) | PortError::Other(_)));

        w.rename_branch(
            repo,
            "feature/slot",
            "feature/renamed",
            GitWriteApproval::granted(),
        )
        .expect("approved non-force rename");
        let list = local_branch_list(repo);
        assert!(
            !list.contains("feature/slot"),
            "old name should be gone: {list}"
        );
        assert!(
            list.contains("feature/renamed"),
            "new name should exist: {list}"
        );
        assert_eq!(
            head_ref(repo),
            "main",
            "rename of a non-current branch must not switch HEAD"
        );

        w.rename_branch(repo, "main", "trunk", GitWriteApproval::granted())
            .expect("rename current when no lease is adapter-ok");
        assert_eq!(head_ref(repo), "trunk");
        let after_current = local_branch_list(repo);
        assert!(after_current.contains("trunk"));
        assert!(
            !after_current
                .lines()
                .any(|l| { l.trim_start().trim_start_matches('*').trim() == "main" }),
            "old current name must be gone: {after_current}"
        );

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    fn remote_list(repo: &str) -> String {
        let out = Command::new("git")
            .args(["-C", repo, "remote", "-v"])
            .output()
            .expect("git remote -v");
        String::from_utf8_lossy(&out.stdout).to_string()
    }

    #[test]
    fn std_write_add_and_remove_remote_without_fetch_when_approved() {
        let (work, bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        // Local-path remote URL: git accepts forward slashes on every platform,
        // and the adapter rejects backslashes as out-of-scope, so a Windows
        // temp path (C:\...) must be given slash-normalized.
        let url_buf = bare.to_str().unwrap().replace('\\', "/");
        let url = url_buf.as_str();
        let w = StdGitWrite::new();

        w.add_remote(repo, "upstream", url, GitWriteApproval::denied())
            .expect_err("denied add must not mutate");
        assert!(!remote_list(repo).contains("upstream"));
        assert!(!work.join(".git").join("FETCH_HEAD").exists());

        w.add_remote(repo, "  ", url, GitWriteApproval::granted())
            .expect_err("empty name must fail");
        w.add_remote(repo, "upstream", "  ", GitWriteApproval::granted())
            .expect_err("empty url must fail");
        w.add_remote(repo, "-f", url, GitWriteApproval::granted())
            .expect_err("fetch flag name is out of scope");
        w.add_remote(repo, "--mirror", url, GitWriteApproval::granted())
            .expect_err("mirror flag name is out of scope");
        w.add_remote(repo, "upstream", "-u", GitWriteApproval::granted())
            .expect_err("flag-like url is out of scope");
        assert!(!remote_list(repo).contains("upstream"));

        w.add_remote(repo, "upstream", url, GitWriteApproval::granted())
            .expect("approved add");
        let listed = remote_list(repo);
        assert!(listed.contains("upstream"), "remote missing: {listed}");
        assert!(listed.contains(url), "url missing: {listed}");
        assert!(
            !work.join(".git").join("FETCH_HEAD").exists(),
            "add must not fetch as a side effect"
        );
        assert!(
            !work
                .join(".git")
                .join("refs")
                .join("remotes")
                .join("upstream")
                .exists(),
            "add must not create remote-tracking refs"
        );

        let dup = w
            .add_remote(repo, "upstream", url, GitWriteApproval::granted())
            .expect_err("duplicate must fail without -f/set-url");
        assert!(matches!(dup, PortError::Git(_)));
        let msg = dup.to_string().to_ascii_lowercase();
        assert!(
            msg.contains("already exists") || msg.contains("upstream"),
            "duplicate must fail honestly: {dup}"
        );

        w.remove_remote(repo, "ghost", GitWriteApproval::granted())
            .expect_err("missing remote must fail honestly");
        assert!(remote_list(repo).contains("upstream"));

        w.remove_remote(repo, "upstream", GitWriteApproval::denied())
            .expect_err("denied remove must not mutate");
        assert!(remote_list(repo).contains("upstream"));

        w.remove_remote(repo, "upstream", GitWriteApproval::granted())
            .expect("approved remove");
        assert!(
            !remote_list(repo).contains("upstream"),
            "removed remote still listed: {}",
            remote_list(repo)
        );
        assert!(remote_list(repo).contains("origin"));

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    fn remote_names(repo: &str) -> String {
        let out = Command::new("git")
            .args(["-C", repo, "remote"])
            .output()
            .expect("git remote");
        String::from_utf8_lossy(&out.stdout).to_string()
    }

    fn slash_url(bare: &Path) -> String {
        bare.to_str().unwrap().replace('\\', "/")
    }

    #[test]
    fn pd_git_add_remote_01_1_denied_approval_adds_no_remote() {
        let (work, bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        let w = StdGitWrite::new();
        let before = remote_names(repo);

        let err = w
            .add_remote(repo, "upstream", &slash_url(&bare), GitWriteApproval::denied())
            .expect_err("denied add must fail");
        assert!(matches!(err, PortError::PermissionDenied(_)), "{err:?}");
        assert_eq!(remote_names(repo), before);
        assert!(!remote_names(repo).contains("upstream"));

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    #[test]
    fn pd_git_add_remote_01_2_approved_add_lists_url_without_fetch_or_push() {
        let (work, bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        let url = slash_url(&bare);
        let w = StdGitWrite::new();
        let bare_refs_before = Command::new("git")
            .args(["-C", bare.to_str().unwrap(), "for-each-ref"])
            .output()
            .unwrap()
            .stdout;

        w.add_remote(repo, "upstream", &url, GitWriteApproval::granted())
            .expect("approved add");

        let listed = remote_list(repo);
        assert!(listed.contains("upstream"), "{listed}");
        assert!(listed.contains(&url), "{listed}");
        let git_dir = work.join(".git");
        assert!(!git_dir.join("FETCH_HEAD").exists(), "no fetch");
        assert!(!git_dir.join("refs/remotes/upstream").exists(), "no tracking refs");
        let bare_refs_after = Command::new("git")
            .args(["-C", bare.to_str().unwrap(), "for-each-ref"])
            .output()
            .unwrap()
            .stdout;
        assert_eq!(bare_refs_before, bare_refs_after, "no push");

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    #[test]
    fn pd_git_add_remote_01_3_duplicate_option_like_and_empty_fail_without_mutation() {
        let (work, bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        let url = slash_url(&bare);
        let w = StdGitWrite::new();
        let before = remote_list(repo);

        let cases = [
            ("origin", url.as_str()),
            ("-f", url.as_str()),
            ("--mirror", url.as_str()),
            ("", url.as_str()),
            ("upstream", ""),
        ];
        for (name, remote_url) in cases {
            w.add_remote(repo, name, remote_url, GitWriteApproval::granted())
                .expect_err(&format!("must fail for name={name:?} url={remote_url:?}"));
            assert_eq!(remote_list(repo), before, "remotes mutated for {name:?}");
        }

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    #[test]
    fn pd_git_remove_remote_01_1_denied_approval_keeps_remote() {
        let (work, bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        let w = StdGitWrite::new();
        w.add_remote(repo, "upstream", &slash_url(&bare), GitWriteApproval::granted())
            .expect("seed upstream");
        let before = remote_names(repo);

        let err = w
            .remove_remote(repo, "upstream", GitWriteApproval::denied())
            .expect_err("denied remove must fail");
        assert!(matches!(err, PortError::PermissionDenied(_)), "{err:?}");
        assert_eq!(remote_names(repo), before);
        assert!(remote_names(repo).contains("upstream"));

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    #[test]
    fn pd_git_remove_remote_01_2_approved_remove_keeps_origin_without_fetch_prune_push() {
        let (work, bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        let w = StdGitWrite::new();
        w.add_remote(repo, "upstream", &slash_url(&bare), GitWriteApproval::granted())
            .expect("seed upstream");
        // A stale origin tracking ref: a prune would delete it.
        git(&work, &["update-ref", "refs/remotes/origin/stale", "HEAD"]);
        let bare_refs_before = Command::new("git")
            .args(["-C", bare.to_str().unwrap(), "for-each-ref"])
            .output()
            .unwrap()
            .stdout;

        w.remove_remote(repo, "upstream", GitWriteApproval::granted())
            .expect("approved remove");

        let names = remote_names(repo);
        assert!(!names.contains("upstream"), "{names}");
        assert!(names.contains("origin"), "{names}");
        let git_dir = work.join(".git");
        assert!(!git_dir.join("FETCH_HEAD").exists(), "no fetch");
        assert!(
            Command::new("git")
                .args(["-C", repo, "rev-parse", "--verify", "refs/remotes/origin/stale"])
                .output()
                .unwrap()
                .status
                .success(),
            "no prune"
        );
        let bare_refs_after = Command::new("git")
            .args(["-C", bare.to_str().unwrap(), "for-each-ref"])
            .output()
            .unwrap()
            .stdout;
        assert_eq!(bare_refs_before, bare_refs_after, "no push");

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    #[test]
    fn pd_git_remove_remote_01_3_missing_and_option_like_names_fail_without_mutation() {
        let (work, _bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        let w = StdGitWrite::new();
        let before = remote_list(repo);

        for name in ["ghost", "--prune", "-v", ""] {
            w.remove_remote(repo, name, GitWriteApproval::granted())
                .expect_err(&format!("must fail for name={name:?}"));
            assert_eq!(remote_list(repo), before, "remotes mutated for {name:?}");
        }

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    fn make_second_bare_url() -> (PathBuf, String) {
        let next = unique_temp("set-url-bare");
        fs::create_dir_all(&next).unwrap();
        git(&next, &["init", "--bare"]);
        let url = slash_url(&next);
        (next, url)
    }

    #[test]
    fn pd_git_set_remote_url_01_1_denied_approval_keeps_old_url() {
        let (work, _bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        let (next, new_url) = make_second_bare_url();
        let w = StdGitWrite::new();
        let before = remote_list(repo);

        let err = w
            .set_remote_url(repo, "origin", &new_url, GitWriteApproval::denied())
            .expect_err("denied set-url must fail");
        assert!(matches!(err, PortError::PermissionDenied(_)), "{err:?}");
        assert_eq!(remote_list(repo), before);
        assert!(!remote_list(repo).contains(&new_url));

        let _ = fs::remove_dir_all(work.parent().unwrap());
        let _ = fs::remove_dir_all(&next);
    }

    #[test]
    fn pd_git_set_remote_url_01_2_approved_updates_url_without_fetch_prune_push() {
        let (work, bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        let (next, new_url) = make_second_bare_url();
        let w = StdGitWrite::new();
        git(&work, &["update-ref", "refs/remotes/origin/stale", "HEAD"]);
        let bare_refs = |dir: &Path| {
            Command::new("git")
                .args(["-C", dir.to_str().unwrap(), "for-each-ref"])
                .output()
                .unwrap()
                .stdout
        };
        let bare_refs_before = bare_refs(&bare);

        w.set_remote_url(repo, "origin", &new_url, GitWriteApproval::granted())
            .expect("approved set-url");

        let listed = remote_list(repo);
        assert!(listed.contains("origin"), "{listed}");
        assert!(listed.contains(&new_url), "{listed}");
        assert!(!listed.contains(&slash_url(&bare)), "old url still listed: {listed}");
        assert!(!work.join(".git").join("FETCH_HEAD").exists(), "no fetch");
        assert!(
            Command::new("git")
                .args(["-C", repo, "rev-parse", "--verify", "refs/remotes/origin/stale"])
                .output()
                .unwrap()
                .status
                .success(),
            "no prune"
        );
        assert_eq!(bare_refs_before, bare_refs(&bare), "no push");

        let _ = fs::remove_dir_all(work.parent().unwrap());
        let _ = fs::remove_dir_all(&next);
    }

    #[test]
    fn pd_git_set_remote_url_01_3_unknown_and_option_like_names_or_empty_url_fail_without_mutation()
    {
        let (work, _bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        let (next, new_url) = make_second_bare_url();
        let w = StdGitWrite::new();
        let before = remote_list(repo);

        for (name, url) in [
            ("ghost", new_url.as_str()),
            ("", new_url.as_str()),
            ("-f", new_url.as_str()),
            ("--push", new_url.as_str()),
            ("--mirror", new_url.as_str()),
            ("origin", ""),
        ] {
            w.set_remote_url(repo, name, url, GitWriteApproval::granted())
                .expect_err(&format!("must fail for name={name:?} url={url:?}"));
            assert_eq!(remote_list(repo), before, "remotes mutated for {name:?}");
        }

        let _ = fs::remove_dir_all(work.parent().unwrap());
        let _ = fs::remove_dir_all(&next);
    }

    #[test]
    fn pd_git_rename_remote_01_1_denied_approval_keeps_name() {
        let (work, _bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        let w = StdGitWrite::new();
        let before = remote_list(repo);

        let err = w
            .rename_remote(repo, "origin", "upstream", GitWriteApproval::denied())
            .expect_err("denied rename must fail");
        assert!(matches!(err, PortError::PermissionDenied(_)), "{err:?}");
        assert_eq!(remote_list(repo), before);
        assert!(remote_names(repo).contains("origin"));
        assert!(!remote_names(repo).contains("upstream"));

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    #[test]
    fn pd_git_rename_remote_01_2_approved_renames_keeping_url_without_fetch_or_push() {
        let (work, bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        let w = StdGitWrite::new();
        let bare_refs = |dir: &Path| {
            Command::new("git")
                .args(["-C", dir.to_str().unwrap(), "for-each-ref"])
                .output()
                .unwrap()
                .stdout
        };
        let bare_refs_before = bare_refs(&bare);
        let get_url = |name: &str| {
            let out = Command::new("git")
                .args(["-C", repo, "remote", "get-url", name])
                .output()
                .unwrap();
            assert!(out.status.success(), "get-url {name}");
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        let original_url = get_url("origin");

        w.rename_remote(repo, "origin", "upstream", GitWriteApproval::granted())
            .expect("approved rename");

        let names = remote_names(repo);
        assert!(names.contains("upstream"), "{names}");
        assert!(!names.contains("origin"), "{names}");
        assert_eq!(get_url("upstream"), original_url, "url must be unchanged");
        assert!(!work.join(".git").join("FETCH_HEAD").exists(), "no fetch");
        assert_eq!(bare_refs_before, bare_refs(&bare), "no push");

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    #[test]
    fn pd_git_rename_remote_01_3_unknown_duplicate_and_option_like_names_fail_without_mutation() {
        let (work, bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        let w = StdGitWrite::new();
        w.add_remote(repo, "upstream", &slash_url(&bare), GitWriteApproval::granted())
            .expect("seed upstream");
        let before = remote_list(repo);

        for (old, new) in [
            ("ghost", "renamed"),
            ("origin", "upstream"),
            ("origin", "-f"),
            ("origin", "--push"),
            ("origin", "--mirror"),
            ("-f", "renamed"),
            ("--push", "renamed"),
            ("origin", ""),
            ("", "renamed"),
        ] {
            w.rename_remote(repo, old, new, GitWriteApproval::granted())
                .expect_err(&format!("must fail for old={old:?} new={new:?}"));
            assert_eq!(remote_list(repo), before, "remotes mutated for {old:?}->{new:?}");
        }

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    #[test]
    fn std_write_set_remote_url_without_fetch_when_approved() {
        let (work, bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        let old = bare.to_str().unwrap();
        let w = StdGitWrite::new();
        let next = unique_temp("set-url-bare");
        fs::create_dir_all(&next).unwrap();
        git(&next, &["init", "--bare"]);
        // Slash-normalized: adapter rejects backslashes; git accepts `/` on Windows.
        let new_url_buf = next.to_str().unwrap().replace('\\', "/");
        let new_url = new_url_buf.as_str();

        w.set_remote_url(repo, "origin", new_url, GitWriteApproval::denied())
            .expect_err("denied set-url must not mutate");
        assert!(remote_list(repo).contains(old));
        assert!(!work.join(".git").join("FETCH_HEAD").exists());

        w.set_remote_url(repo, "  ", new_url, GitWriteApproval::granted())
            .expect_err("empty name must fail");
        w.set_remote_url(repo, "origin", "  ", GitWriteApproval::granted())
            .expect_err("empty url must fail");
        w.set_remote_url(repo, "-f", new_url, GitWriteApproval::granted())
            .expect_err("fetch flag name is out of scope");
        w.set_remote_url(repo, "--mirror", new_url, GitWriteApproval::granted())
            .expect_err("mirror flag name is out of scope");
        w.set_remote_url(repo, "--push", new_url, GitWriteApproval::granted())
            .expect_err("push-url flag name is out of scope");
        w.set_remote_url(repo, "origin", "-u", GitWriteApproval::granted())
            .expect_err("flag-like url is out of scope");
        w.set_remote_url(
            repo,
            "origin",
            &format!("{new_url};echo"),
            GitWriteApproval::granted(),
        )
        .expect_err("shell metacharacters in url are out of scope");
        assert!(remote_list(repo).contains(old));

        let missing = w
            .set_remote_url(repo, "ghost", new_url, GitWriteApproval::granted())
            .expect_err("unknown remote must fail honestly");
        assert!(matches!(missing, PortError::Git(_)));
        let msg = missing.to_string().to_ascii_lowercase();
        assert!(
            msg.contains("no such remote") || msg.contains("ghost"),
            "missing remote must fail honestly: {missing}"
        );

        w.set_remote_url(repo, "origin", new_url, GitWriteApproval::granted())
            .expect("approved set-url");
        let listed = remote_list(repo);
        assert!(listed.contains("origin"), "remote missing: {listed}");
        assert!(listed.contains(new_url), "new url missing: {listed}");
        assert!(!listed.contains(old), "old url still listed: {listed}");
        assert!(
            !work.join(".git").join("FETCH_HEAD").exists(),
            "set-url must not fetch as a side effect"
        );

        let _ = fs::remove_dir_all(work.parent().unwrap());
        let _ = fs::remove_dir_all(&next);
    }

    fn rev_parse(repo: &str, rev: &str) -> String {
        let out = Command::new("git")
            .args(["-C", repo, "rev-parse", rev])
            .output()
            .expect("git rev-parse");
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    #[test]
    fn std_write_fetch_updates_remote_tracking_without_moving_head() {
        let (work, bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        let root = work.parent().unwrap();
        let other = root.join("other");
        git(
            root,
            &["clone", bare.to_str().unwrap(), other.to_str().unwrap()],
        );
        init_identity(&other);
        fs::write(other.join("a.txt"), "v2-remote\n").unwrap();
        git(&other, &["add", "a.txt"]);
        git(&other, &["commit", "-m", "remote tip"]);
        git(&other, &["push", "origin", "main"]);

        let head_before = rev_parse(repo, "HEAD");
        let tracking_before = rev_parse(repo, "refs/remotes/origin/main");
        let worktree_before = fs::read_to_string(work.join("a.txt")).unwrap();
        assert_eq!(head_before, tracking_before);
        assert_eq!(worktree_before, "v1\n");

        let w = StdGitWrite::new();
        w.fetch(repo, "origin", None, GitWriteApproval::denied())
            .expect_err("denied fetch must not mutate");
        assert_eq!(rev_parse(repo, "HEAD"), head_before);
        assert_eq!(rev_parse(repo, "refs/remotes/origin/main"), tracking_before);

        let missing = w
            .fetch(repo, "ghost", None, GitWriteApproval::granted())
            .expect_err("unknown remote must fail honestly");
        assert!(matches!(missing, PortError::Git(_)));
        let msg = missing.to_string().to_ascii_lowercase();
        assert!(
            msg.contains("no such remote") || msg.contains("ghost"),
            "missing remote must fail honestly: {missing}"
        );
        assert!(!remote_list(repo).contains("ghost"));

        w.fetch(
            repo,
            "origin",
            Some("+refs/heads/main:refs/remotes/origin/main"),
            GitWriteApproval::granted(),
        )
        .expect_err("force refspec is out of scope");
        w.fetch(repo, "origin", Some("--prune"), GitWriteApproval::granted())
            .expect_err("ordinary fetch must reject --prune refspec");
        w.fetch(repo, "--prune", None, GitWriteApproval::granted())
            .expect_err("ordinary fetch must reject --prune remote");
        assert_eq!(rev_parse(repo, "refs/remotes/origin/main"), tracking_before);

        w.fetch(repo, "origin", None, GitWriteApproval::granted())
            .expect("approved fetch");
        let tracking_after = rev_parse(repo, "refs/remotes/origin/main");
        assert_ne!(
            tracking_after, tracking_before,
            "fetch must update remote-tracking refs"
        );
        assert_eq!(rev_parse(repo, "HEAD"), head_before);
        assert_eq!(
            fs::read_to_string(work.join("a.txt")).unwrap(),
            worktree_before,
            "fetch must not merge into the worktree"
        );
        assert_eq!(
            Command::new("git")
                .args(["-C", repo, "rev-parse", "--abbrev-ref", "HEAD"])
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .unwrap(),
            "main"
        );

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn std_write_pull_ff_only_updates_head_or_refuses_diverged_and_dirty() {
        let (work, bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        let root = work.parent().unwrap();
        let other = root.join("other");
        git(
            root,
            &["clone", bare.to_str().unwrap(), other.to_str().unwrap()],
        );
        init_identity(&other);
        fs::write(other.join("a.txt"), "v2-remote\n").unwrap();
        git(&other, &["add", "a.txt"]);
        git(&other, &["commit", "-m", "remote tip"]);
        git(&other, &["push", "origin", "main"]);

        let head_before = rev_parse(repo, "HEAD");
        let worktree_before = fs::read_to_string(work.join("a.txt")).unwrap();
        assert_eq!(worktree_before, "v1\n");

        let w = StdGitWrite::new();
        w.pull_ff_only(repo, "origin", None, GitWriteApproval::denied())
            .expect_err("denied pull must not mutate");
        assert_eq!(rev_parse(repo, "HEAD"), head_before);
        assert_eq!(
            fs::read_to_string(work.join("a.txt")).unwrap(),
            worktree_before
        );

        w.pull_ff_only(repo, "--rebase", None, GitWriteApproval::granted())
            .expect_err("rebase pull out of scope");
        w.pull_ff_only(repo, "origin", Some("--no-ff"), GitWriteApproval::granted())
            .expect_err("no-ff branch out of scope");

        w.pull_ff_only(repo, "origin", None, GitWriteApproval::granted())
            .expect("approved ff pull");
        let head_after = rev_parse(repo, "HEAD");
        assert_ne!(head_after, head_before);
        assert_eq!(
            fs::read_to_string(work.join("a.txt")).unwrap(),
            "v2-remote\n"
        );
        assert_eq!(rev_parse(repo, "origin/main"), head_after);

        // Diverged: local commit while remote already moved (other pushes v3).
        fs::write(work.join("b.txt"), "local-only\n").unwrap();
        git(&work, &["add", "b.txt"]);
        git(&work, &["commit", "-m", "local ahead"]);
        let local_head = rev_parse(repo, "HEAD");
        fs::write(other.join("c.txt"), "remote-only\n").unwrap();
        git(&other, &["add", "c.txt"]);
        git(&other, &["commit", "-m", "remote ahead"]);
        git(&other, &["push", "origin", "main"]);
        let diverged = w
            .pull_ff_only(repo, "origin", None, GitWriteApproval::granted())
            .expect_err("diverged must refuse merge");
        assert!(matches!(diverged, PortError::Git(_)));
        assert_eq!(rev_parse(repo, "HEAD"), local_head);
        assert!(work.join("b.txt").exists());
        assert!(!work.join("c.txt").exists());

        // Dirty overwrite: remote has file change, local has unstaged edit to same path.
        let (work2, bare2) = make_worktree_with_bare_remote();
        let repo2 = work2.to_str().unwrap();
        let root2 = work2.parent().unwrap();
        let other2 = root2.join("other");
        git(
            root2,
            &["clone", bare2.to_str().unwrap(), other2.to_str().unwrap()],
        );
        init_identity(&other2);
        fs::write(other2.join("a.txt"), "v2-remote\n").unwrap();
        git(&other2, &["add", "a.txt"]);
        git(&other2, &["commit", "-m", "remote tip"]);
        git(&other2, &["push", "origin", "main"]);
        fs::write(work2.join("a.txt"), "dirty local\n").unwrap();
        let head_dirty = rev_parse(repo2, "HEAD");
        let dirty = StdGitWrite::new()
            .pull_ff_only(repo2, "origin", None, GitWriteApproval::granted())
            .expect_err("dirty must block pull");
        assert!(matches!(dirty, PortError::Git(_)));
        assert_eq!(rev_parse(repo2, "HEAD"), head_dirty);
        assert_eq!(
            fs::read_to_string(work2.join("a.txt")).unwrap(),
            "dirty local\n"
        );

        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(root2);
    }

    fn ref_exists(repo: &str, rev: &str) -> bool {
        Command::new("git")
            .args(["-C", repo, "show-ref", "--verify", "--quiet", rev])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }

    #[test]
    fn std_write_fetch_prune_deletes_stale_remote_tracking_without_moving_head() {
        let (work, bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        let root = work.parent().unwrap();
        let other = root.join("other");
        git(
            root,
            &["clone", bare.to_str().unwrap(), other.to_str().unwrap()],
        );
        init_identity(&other);
        git(&other, &["checkout", "-b", "stale"]);
        fs::write(other.join("s.txt"), "stale\n").unwrap();
        git(&other, &["add", "s.txt"]);
        git(&other, &["commit", "-m", "stale branch"]);
        git(&other, &["push", "origin", "stale"]);
        git(&other, &["checkout", "main"]);

        let w = StdGitWrite::new();
        w.fetch(repo, "origin", None, GitWriteApproval::granted())
            .expect("fetch stale tracking");
        assert!(
            ref_exists(repo, "refs/remotes/origin/stale"),
            "setup must create origin/stale"
        );

        let head_before = rev_parse(repo, "HEAD");
        let worktree_before = fs::read_to_string(work.join("a.txt")).unwrap();
        let branches_before = local_branch_list(repo);
        assert!(!branches_before.contains("stale"));

        w.fetch(repo, "origin", Some("--prune"), GitWriteApproval::granted())
            .expect_err("ordinary fetch must still reject --prune");
        w.fetch(
            repo,
            "origin",
            Some("+refs/heads/main:refs/remotes/origin/main"),
            GitWriteApproval::granted(),
        )
        .expect_err("ordinary fetch must still reject force refspec");
        assert!(ref_exists(repo, "refs/remotes/origin/stale"));

        git(&other, &["push", "origin", "--delete", "stale"]);

        w.fetch_prune(repo, "origin", GitWriteApproval::denied())
            .expect_err("denied fetch-prune must not mutate");
        assert!(ref_exists(repo, "refs/remotes/origin/stale"));
        assert_eq!(rev_parse(repo, "HEAD"), head_before);

        w.fetch_prune(repo, "--force", GitWriteApproval::granted())
            .expect_err("force flag is out of scope");
        w.fetch_prune(repo, "--prune-tags", GitWriteApproval::granted())
            .expect_err("prune-tags is out of scope");
        w.fetch_prune(
            repo,
            "+refs/heads/main:refs/remotes/origin/main",
            GitWriteApproval::granted(),
        )
        .expect_err("force refspec is out of scope");
        let missing = w
            .fetch_prune(repo, "ghost", GitWriteApproval::granted())
            .expect_err("unknown remote must fail honestly");
        assert!(matches!(missing, PortError::Git(_)));

        w.fetch_prune(repo, "origin", GitWriteApproval::granted())
            .expect("approved fetch-prune");
        assert!(
            !ref_exists(repo, "refs/remotes/origin/stale"),
            "fetch-prune must delete stale remote-tracking refs"
        );
        assert!(ref_exists(repo, "refs/remotes/origin/main"));
        assert_eq!(rev_parse(repo, "HEAD"), head_before);
        assert_eq!(
            fs::read_to_string(work.join("a.txt")).unwrap(),
            worktree_before,
            "fetch-prune must not change the worktree"
        );
        assert_eq!(local_branch_list(repo), branches_before);
        assert_eq!(
            Command::new("git")
                .args(["-C", repo, "rev-parse", "--abbrev-ref", "HEAD"])
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .unwrap(),
            "main"
        );

        let _ = fs::remove_dir_all(root);
    }

    fn make_merge_conflict() -> PathBuf {
        let root = unique_temp("merge-conflict");
        fs::create_dir_all(&root).unwrap();
        git(&root, &["init", "-b", "main"]);
        init_identity(&root);
        fs::write(root.join("a.txt"), "base\n").unwrap();
        git(&root, &["add", "a.txt"]);
        git(&root, &["commit", "-m", "base"]);
        git(&root, &["checkout", "-b", "other"]);
        fs::write(root.join("a.txt"), "theirs\n").unwrap();
        git(&root, &["add", "a.txt"]);
        git(&root, &["commit", "-m", "theirs"]);
        git(&root, &["checkout", "main"]);
        fs::write(root.join("a.txt"), "ours\n").unwrap();
        git(&root, &["add", "a.txt"]);
        git(&root, &["commit", "-m", "ours"]);
        let merge = Command::new("git")
            .args(["merge", "other"])
            .current_dir(&root)
            .output()
            .expect("merge");
        assert!(
            !merge.status.success(),
            "expected conflict: {}",
            String::from_utf8_lossy(&merge.stderr)
        );
        root
    }

    fn merge_head_exists(repo: &Path) -> bool {
        repo.join(".git").join("MERGE_HEAD").exists()
    }

    #[test]
    fn std_write_conflict_save_continue_abort_when_approved() {
        let work = make_merge_conflict();
        let repo = work.to_str().unwrap();
        let w = StdGitWrite::new();

        w.conflict_save(repo, "a.txt", GitWriteApproval::denied())
            .expect_err("denied save must not stage");
        assert!(merge_head_exists(&work));
        let unmerged = Command::new("git")
            .args(["-C", repo, "ls-files", "-u"])
            .output()
            .unwrap();
        assert!(
            String::from_utf8_lossy(&unmerged.stdout).contains("a.txt"),
            "denied save must leave the path unmerged"
        );

        w.conflict_save(repo, "a.txt", GitWriteApproval::granted())
            .expect_err("markers must fail honestly");
        w.conflict_save(repo, ".", GitWriteApproval::granted())
            .expect_err("dot add is out of scope");
        w.conflict_save(repo, "-A", GitWriteApproval::granted())
            .expect_err("add -A is out of scope");
        w.conflict_continue(repo, GitWriteApproval::granted())
            .expect_err("unmerged continue must fail");

        fs::write(work.join("a.txt"), "resolved\n").unwrap();
        w.conflict_save(repo, "a.txt", GitWriteApproval::granted())
            .expect("approved save");
        let staged = Command::new("git")
            .args(["-C", repo, "diff", "--cached", "--name-only"])
            .output()
            .unwrap();
        assert!(
            String::from_utf8_lossy(&staged.stdout).contains("a.txt"),
            "resolved path must be staged"
        );
        assert!(merge_head_exists(&work), "save must not finish the merge");

        w.conflict_continue(repo, GitWriteApproval::denied())
            .expect_err("denied continue must not mutate");
        assert!(merge_head_exists(&work));

        w.conflict_continue(repo, GitWriteApproval::granted())
            .expect("approved continue");
        assert!(
            !merge_head_exists(&work),
            "merge --continue must clear MERGE_HEAD"
        );
        let log = Command::new("git")
            .args(["-C", repo, "log", "-1", "--pretty=%s"])
            .output()
            .unwrap();
        let subject = String::from_utf8_lossy(&log.stdout);
        assert!(
            subject.to_ascii_lowercase().contains("merge"),
            "continue should create merge commit: {subject}"
        );

        w.conflict_abort(repo, GitWriteApproval::granted())
            .expect_err("missing conflict state must fail honestly");

        let work2 = make_merge_conflict();
        let repo2 = work2.to_str().unwrap();
        w.conflict_abort(repo2, GitWriteApproval::denied())
            .expect_err("denied abort must not mutate");
        assert!(merge_head_exists(&work2));
        w.conflict_abort(repo2, GitWriteApproval::granted())
            .expect("approved abort");
        assert!(
            !merge_head_exists(&work2),
            "merge --abort must clear MERGE_HEAD"
        );
        let body = fs::read_to_string(work2.join("a.txt")).unwrap();
        assert_eq!(body, "ours\n");

        let _ = fs::remove_dir_all(&work);
        let _ = fs::remove_dir_all(&work2);
    }

    #[test]
    fn std_write_conflict_continue_rebase_without_skip() {
        let root = unique_temp("rebase-conflict");
        fs::create_dir_all(&root).unwrap();
        git(&root, &["init", "-b", "main"]);
        init_identity(&root);
        fs::write(root.join("a.txt"), "base\n").unwrap();
        git(&root, &["add", "a.txt"]);
        git(&root, &["commit", "-m", "base"]);
        git(&root, &["checkout", "-b", "topic"]);
        fs::write(root.join("a.txt"), "topic\n").unwrap();
        git(&root, &["add", "a.txt"]);
        git(&root, &["commit", "-m", "topic"]);
        git(&root, &["checkout", "main"]);
        fs::write(root.join("a.txt"), "mainline\n").unwrap();
        git(&root, &["add", "a.txt"]);
        git(&root, &["commit", "-m", "mainline"]);
        git(&root, &["checkout", "topic"]);
        let rebase = Command::new("git")
            .args(["rebase", "main"])
            .current_dir(&root)
            .output()
            .expect("rebase");
        assert!(!rebase.status.success(), "expected rebase conflict");

        let repo = root.to_str().unwrap();
        let w = StdGitWrite::new();
        fs::write(root.join("a.txt"), "rebased\n").unwrap();
        w.conflict_save(repo, "a.txt", GitWriteApproval::granted())
            .expect("save rebase path");
        w.conflict_continue(repo, GitWriteApproval::granted())
            .expect("rebase --continue");
        assert!(
            !root.join(".git").join("rebase-merge").exists()
                && !root.join(".git").join("rebase-apply").exists(),
            "rebase --continue must finish without --skip"
        );
        let st = Command::new("git")
            .args(["-C", repo, "status", "--porcelain"])
            .output()
            .unwrap();
        assert!(
            String::from_utf8_lossy(&st.stdout).trim().is_empty(),
            "rebase continue should leave a clean worktree"
        );

        let _ = fs::remove_dir_all(&root);
    }

    fn make_rebase_conflict() -> PathBuf {
        let root = unique_temp("rebase-skip-conflict");
        fs::create_dir_all(&root).unwrap();
        git(&root, &["init", "-b", "main"]);
        init_identity(&root);
        fs::write(root.join("a.txt"), "base\n").unwrap();
        git(&root, &["add", "a.txt"]);
        git(&root, &["commit", "-m", "base"]);
        git(&root, &["checkout", "-b", "topic"]);
        fs::write(root.join("a.txt"), "topic\n").unwrap();
        git(&root, &["add", "a.txt"]);
        git(&root, &["commit", "-m", "topic"]);
        git(&root, &["checkout", "main"]);
        fs::write(root.join("a.txt"), "mainline\n").unwrap();
        git(&root, &["add", "a.txt"]);
        git(&root, &["commit", "-m", "mainline"]);
        git(&root, &["checkout", "topic"]);
        let rebase = Command::new("git")
            .args(["rebase", "main"])
            .current_dir(&root)
            .output()
            .expect("rebase");
        assert!(!rebase.status.success(), "expected rebase conflict");
        root
    }

    fn rebase_in_progress(repo: &Path) -> bool {
        repo.join(".git").join("rebase-merge").exists()
            || repo.join(".git").join("rebase-apply").exists()
    }

    #[test]
    fn std_write_conflict_skip_rebase_when_approved() {
        let root = make_rebase_conflict();
        let repo = root.to_str().unwrap();
        let w = StdGitWrite::new();

        w.conflict_skip(repo, GitWriteApproval::denied())
            .expect_err("denied skip must not mutate");
        assert!(rebase_in_progress(&root));

        w.conflict_skip(repo, GitWriteApproval::granted())
            .expect("approved rebase --skip");
        assert!(
            !rebase_in_progress(&root),
            "rebase --skip must finish the in-progress rebase"
        );
        let body = fs::read_to_string(root.join("a.txt")).unwrap();
        assert_eq!(
            body, "mainline\n",
            "skip must drop the topic patch, not add+continue it"
        );
        let log = Command::new("git")
            .args(["-C", repo, "log", "--oneline"])
            .output()
            .unwrap();
        let history = String::from_utf8_lossy(&log.stdout);
        assert!(
            !history.contains("topic"),
            "skipped commit must not remain: {history}"
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn std_write_conflict_skip_refuses_when_not_skippable() {
        let w = StdGitWrite::new();
        let clean = unique_temp("skip-clean");
        fs::create_dir_all(&clean).unwrap();
        git(&clean, &["init", "-b", "main"]);
        init_identity(&clean);
        fs::write(clean.join("a.txt"), "ok\n").unwrap();
        git(&clean, &["add", "a.txt"]);
        git(&clean, &["commit", "-m", "ok"]);
        let clean_repo = clean.to_str().unwrap();
        let missing = w
            .conflict_skip(clean_repo, GitWriteApproval::granted())
            .expect_err("skip without in-progress must fail");
        assert!(
            missing.to_string().contains("no in-progress")
                || missing.to_string().contains("cannot be skipped"),
            "missing skip must fail honestly: {missing}"
        );

        let merge = make_merge_conflict();
        let merge_repo = merge.to_str().unwrap();
        let refused = w
            .conflict_skip(merge_repo, GitWriteApproval::granted())
            .expect_err("merge skip must fail");
        assert!(
            refused.to_string().contains("cannot be skipped"),
            "merge skip must not fall back to continue/abort: {refused}"
        );
        assert!(
            merge_head_exists(&merge),
            "refused skip must leave MERGE_HEAD"
        );

        w.conflict_abort(merge_repo, GitWriteApproval::granted())
            .expect("abort still works after refused skip");
        assert!(!merge_head_exists(&merge));

        let _ = fs::remove_dir_all(&clean);
        let _ = fs::remove_dir_all(&merge);
    }

    fn upstream_of(repo: &str, local: &str) -> String {
        let spec = format!("{local}@{{upstream}}");
        let out = Command::new("git")
            .args(["-C", repo, "rev-parse", "--abbrev-ref", &spec])
            .output()
            .expect("rev-parse upstream");
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    #[test]
    fn std_write_set_upstream_tracks_origin_main_when_approved() {
        let (work, _bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        git(&work, &["branch", "--unset-upstream", "--", "main"]);
        git(&work, &["branch", "--", "topic"]);
        assert_eq!(head_ref(repo), "main");
        let w = StdGitWrite::new();

        w.set_upstream(repo, "origin", "main", "main", GitWriteApproval::denied())
            .expect_err("denied set-upstream must not mutate");
        let denied_up = Command::new("git")
            .args(["-C", repo, "rev-parse", "--abbrev-ref", "main@{upstream}"])
            .output()
            .unwrap();
        assert!(
            !denied_up.status.success(),
            "denied must leave main without upstream"
        );

        w.set_upstream(repo, "  ", "main", "main", GitWriteApproval::granted())
            .expect_err("empty remote must fail");
        w.set_upstream(repo, "-f", "main", "main", GitWriteApproval::granted())
            .expect_err("force flag remote is out of scope");
        w.set_upstream(
            repo,
            "origin",
            "--unset-upstream",
            "main",
            GitWriteApproval::granted(),
        )
        .expect_err("unset-upstream as name is out of scope");
        w.set_upstream(repo, "origin", "main", "-M", GitWriteApproval::granted())
            .expect_err("force-rename flag local is out of scope");

        let ghost = w
            .set_upstream(repo, "ghost", "main", "main", GitWriteApproval::granted())
            .expect_err("unknown remote must fail");
        assert!(
            ghost
                .to_string()
                .to_ascii_lowercase()
                .contains("no such remote")
                || ghost.to_string().to_ascii_lowercase().contains("ghost")
        );
        let remotes = Command::new("git")
            .args(["-C", repo, "remote"])
            .output()
            .unwrap();
        let remote_list = String::from_utf8_lossy(&remotes.stdout);
        assert!(
            !remote_list.lines().any(|l| l.trim() == "ghost"),
            "must not create remotes: {remote_list}"
        );

        let missing_ref = w
            .set_upstream(repo, "origin", "nope", "main", GitWriteApproval::granted())
            .expect_err("missing tracking ref must fail");
        assert!(
            missing_ref
                .to_string()
                .to_ascii_lowercase()
                .contains("not found")
                || missing_ref.to_string().contains("nope")
        );

        let missing_local = w
            .set_upstream(
                repo,
                "origin",
                "main",
                "missing-local",
                GitWriteApproval::granted(),
            )
            .expect_err("missing local branch must fail");
        assert!(
            missing_local
                .to_string()
                .to_ascii_lowercase()
                .contains("not found")
                || missing_local.to_string().contains("missing-local")
        );
        assert!(
            !local_branch_list(repo).contains("missing-local"),
            "must not create local branches"
        );
        assert_eq!(head_ref(repo), "main");

        w.set_upstream(repo, "origin", "main", "", GitWriteApproval::granted())
            .expect("empty local uses current");
        assert_eq!(upstream_of(repo, "main"), "origin/main");
        assert_eq!(head_ref(repo), "main");

        w.set_upstream(repo, "origin", "main", "topic", GitWriteApproval::granted())
            .expect("explicit local");
        assert_eq!(upstream_of(repo, "topic"), "origin/main");
        assert_eq!(head_ref(repo), "main");

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    #[test]
    fn std_write_unset_upstream_clears_tracking_when_approved() {
        let (work, _bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        git(&work, &["branch", "--", "topic"]);
        git(
            &work,
            &["branch", "--set-upstream-to=origin/main", "--", "topic"],
        );
        assert_eq!(upstream_of(repo, "main"), "origin/main");
        assert_eq!(upstream_of(repo, "topic"), "origin/main");
        assert_eq!(head_ref(repo), "main");
        let w = StdGitWrite::new();

        w.unset_upstream(repo, "main", GitWriteApproval::denied())
            .expect_err("denied unset-upstream must not mutate");
        assert_eq!(upstream_of(repo, "main"), "origin/main");

        w.unset_upstream(repo, "-u", GitWriteApproval::granted())
            .expect_err("set-upstream shorthand is out of scope");
        w.unset_upstream(repo, "--set-upstream-to", GitWriteApproval::granted())
            .expect_err("set-upstream-to as name is out of scope");
        w.unset_upstream(repo, "--force", GitWriteApproval::granted())
            .expect_err("force flag local is out of scope");

        let missing = w
            .unset_upstream(repo, "missing-local", GitWriteApproval::granted())
            .expect_err("missing local branch must fail");
        assert!(
            missing
                .to_string()
                .to_ascii_lowercase()
                .contains("not found")
                || missing.to_string().contains("missing-local")
        );
        assert!(
            !local_branch_list(repo).contains("missing-local"),
            "must not create local branches"
        );

        git(&work, &["branch", "--", "lonely"]);
        w.unset_upstream(repo, "lonely", GitWriteApproval::granted())
            .expect_err("no upstream must fail honestly");
        assert_eq!(head_ref(repo), "main");
        assert_eq!(upstream_of(repo, "main"), "origin/main");

        w.unset_upstream(repo, "", GitWriteApproval::granted())
            .expect("empty local uses current");
        let cleared = Command::new("git")
            .args(["-C", repo, "rev-parse", "--abbrev-ref", "main@{upstream}"])
            .output()
            .unwrap();
        assert!(
            !cleared.status.success(),
            "main must have no upstream after unset"
        );
        assert_eq!(upstream_of(repo, "topic"), "origin/main");
        assert_eq!(head_ref(repo), "main");

        w.unset_upstream(repo, "topic", GitWriteApproval::granted())
            .expect("explicit local");
        let topic_cleared = Command::new("git")
            .args(["-C", repo, "rev-parse", "--abbrev-ref", "topic@{upstream}"])
            .output()
            .unwrap();
        assert!(!topic_cleared.status.success());
        assert_eq!(head_ref(repo), "main");

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    fn porcelain(repo: &str) -> String {
        let out = Command::new("git")
            .args(["-C", repo, "status", "--porcelain"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    #[test]
    fn std_write_stage_all_adds_without_commit() {
        let (work, _bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        let head_before = {
            let out = Command::new("git")
                .args(["-C", repo, "rev-parse", "HEAD"])
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        let w = StdGitWrite::new();
        w.stage_all(repo, GitWriteApproval::granted())
            .expect("clean dirty tree is success no-op");
        assert!(
            porcelain(repo).trim().is_empty(),
            "clean no-op must not create staged files"
        );

        fs::write(work.join("a.txt"), "dirty\n").unwrap();
        fs::write(work.join("new.txt"), "untracked\n").unwrap();

        w.stage_all(repo, GitWriteApproval::denied())
            .expect_err("denied stage-all must not mutate");
        let denied_st = porcelain(repo);
        assert!(
            denied_st.contains(" M a.txt")
                || denied_st.contains("M a.txt")
                || denied_st.contains(" a.txt"),
            "denied must leave dirty worktree: {denied_st}"
        );
        assert!(
            denied_st.contains("?? new.txt"),
            "denied must leave untracked: {denied_st}"
        );

        w.stage_all(repo, GitWriteApproval::granted())
            .expect("approved git add -- .");
        let staged = porcelain(repo);
        assert!(
            staged.contains("M  a.txt") || staged.contains("M  a.txt"),
            "tracked change must be staged: {staged}"
        );
        assert!(
            staged.contains("A  new.txt") || staged.contains("A  new.txt"),
            "untracked must be staged via git add -- .: {staged}"
        );
        let head_after = {
            let out = Command::new("git")
                .args(["-C", repo, "rev-parse", "HEAD"])
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        assert_eq!(head_after, head_before, "stage-all must never commit");

        w.stage_all(repo, GitWriteApproval::granted())
            .expect("already-staged tree is success no-op");
        let head_noop = {
            let out = Command::new("git")
                .args(["-C", repo, "rev-parse", "HEAD"])
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        assert_eq!(head_noop, head_before);

        let conflict = make_merge_conflict();
        let crepo = conflict.to_str().unwrap();
        let fail = w
            .stage_all(crepo, GitWriteApproval::granted())
            .expect_err("conflict must fail honestly");
        assert!(
            fail.to_string().contains("OPERATION_IN_PROGRESS"),
            "expected OPERATION_IN_PROGRESS, got {fail}"
        );
        assert!(merge_head_exists(&conflict));
        let unmerged = Command::new("git")
            .args(["-C", crepo, "ls-files", "-u"])
            .output()
            .unwrap();
        assert!(
            !String::from_utf8_lossy(&unmerged.stdout).trim().is_empty(),
            "stage-all must not mark conflicts resolved"
        );

        let _ = fs::remove_dir_all(work.parent().unwrap());
        let _ = fs::remove_dir_all(&conflict);
    }

    #[test]
    fn std_write_unstage_all_unstages_without_commit_or_hard_reset() {
        let (work, _bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        let head_before = {
            let out = Command::new("git")
                .args(["-C", repo, "rev-parse", "HEAD"])
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        let w = StdGitWrite::new();
        w.unstage_all(repo, GitWriteApproval::granted())
            .expect("clean index is success no-op");
        assert!(
            porcelain(repo).trim().is_empty(),
            "clean no-op must not dirty the tree"
        );

        fs::write(work.join("a.txt"), "dirty\n").unwrap();
        fs::write(work.join("new.txt"), "untracked\n").unwrap();
        w.stage_all(repo, GitWriteApproval::granted())
            .expect("stage for unstage fixture");
        let staged = porcelain(repo);
        assert!(
            staged.contains("M  a.txt"),
            "tracked change must be staged first: {staged}"
        );
        assert!(
            staged.contains("A  new.txt"),
            "added file must be staged first: {staged}"
        );

        w.unstage_all(repo, GitWriteApproval::denied())
            .expect_err("denied unstage-all must not mutate");
        let denied_st = porcelain(repo);
        assert!(
            denied_st.contains("M  a.txt"),
            "denied must leave staged tracked change: {denied_st}"
        );
        assert!(
            denied_st.contains("A  new.txt"),
            "denied must leave staged add: {denied_st}"
        );

        w.unstage_all(repo, GitWriteApproval::granted())
            .expect("approved git reset -- .");
        let after = porcelain(repo);
        assert!(
            after.contains(" M a.txt") || after.contains("M a.txt") || after.contains(" a.txt"),
            "unstaged tracked change must remain dirty in worktree: {after}"
        );
        assert!(
            !after.contains("M  a.txt"),
            "index must not keep staged tracked change: {after}"
        );
        assert!(
            after.contains("?? new.txt"),
            "unstage-all must leave previously added file untracked, not delete it: {after}"
        );
        assert!(
            !after.contains("A  new.txt"),
            "index must not keep staged add: {after}"
        );
        let worktree = fs::read_to_string(work.join("a.txt")).unwrap();
        assert_eq!(
            worktree, "dirty\n",
            "unstage-all must never reset --hard worktree contents"
        );
        let untracked = fs::read_to_string(work.join("new.txt")).unwrap();
        assert_eq!(untracked, "untracked\n");
        let head_after = {
            let out = Command::new("git")
                .args(["-C", repo, "rev-parse", "HEAD"])
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        assert_eq!(head_after, head_before, "unstage-all must never commit");

        w.unstage_all(repo, GitWriteApproval::granted())
            .expect("already-clean index is success no-op");
        let head_noop = {
            let out = Command::new("git")
                .args(["-C", repo, "rev-parse", "HEAD"])
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        assert_eq!(head_noop, head_before);

        let conflict = make_merge_conflict();
        let crepo = conflict.to_str().unwrap();
        let fail = w
            .unstage_all(crepo, GitWriteApproval::granted())
            .expect_err("conflict must fail honestly");
        assert!(
            fail.to_string().contains("OPERATION_IN_PROGRESS"),
            "expected OPERATION_IN_PROGRESS, got {fail}"
        );
        assert!(merge_head_exists(&conflict));
        let unmerged = Command::new("git")
            .args(["-C", crepo, "ls-files", "-u"])
            .output()
            .unwrap();
        assert!(
            !String::from_utf8_lossy(&unmerged.stdout).trim().is_empty(),
            "unstage-all must not clear conflict state"
        );

        let _ = fs::remove_dir_all(work.parent().unwrap());
        let _ = fs::remove_dir_all(&conflict);
    }

    fn head_of(repo: &str) -> String {
        let out = Command::new("git")
            .args(["-C", repo, "rev-parse", "HEAD"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    #[test]
    fn std_write_stage_file_adds_only_selected_path_without_commit() {
        let (work, _bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        let head_before = head_of(repo);
        let w = StdGitWrite::new();

        w.stage_file(repo, "a.txt", GitWriteApproval::granted())
            .expect("already-clean selected path is success no-op");
        assert!(porcelain(repo).trim().is_empty());

        fs::write(work.join("a.txt"), "dirty-a\n").unwrap();
        fs::write(work.join("b.txt"), "dirty-b\n").unwrap();
        fs::write(work.join("new.txt"), "untracked\n").unwrap();

        w.stage_file(repo, "a.txt", GitWriteApproval::denied())
            .expect_err("denied stage-file must not mutate");
        let denied_st = porcelain(repo);
        assert!(
            denied_st.contains(" M a.txt")
                || denied_st.contains("M a.txt")
                || denied_st.contains(" a.txt"),
            "denied must leave dirty a.txt: {denied_st}"
        );
        assert!(
            denied_st.contains("?? new.txt"),
            "denied must leave untracked: {denied_st}"
        );

        for path in ["", "-", "-A", "--force", "../x", "a/../b", ".", "-u"] {
            w.stage_file(repo, path, GitWriteApproval::granted())
                .expect_err("invalid path must refuse");
        }
        let after_invalid = porcelain(repo);
        assert!(
            after_invalid.contains("?? new.txt"),
            "invalid path must not stage others: {after_invalid}"
        );

        let missing = w
            .stage_file(repo, "missing.txt", GitWriteApproval::granted())
            .expect_err("missing path must fail honestly");
        assert!(
            missing
                .to_string()
                .to_ascii_lowercase()
                .contains("pathspec")
                || missing.to_string().contains("missing.txt")
                || missing
                    .to_string()
                    .to_ascii_lowercase()
                    .contains("did not match"),
            "expected missing pathspec error, got {missing}"
        );
        let after_missing = porcelain(repo);
        assert!(
            after_missing.contains("?? new.txt"),
            "missing path must not mutate other files: {after_missing}"
        );

        w.stage_file(repo, "a.txt", GitWriteApproval::granted())
            .expect("approved git add -- a.txt");
        let staged = porcelain(repo);
        assert!(
            staged.contains("M  a.txt"),
            "selected dirty path must be staged: {staged}"
        );
        assert!(
            staged.contains(" M b.txt") || staged.contains("M b.txt") || staged.contains(" b.txt"),
            "other dirty file must stay unstaged: {staged}"
        );
        assert!(
            !staged.contains("M  b.txt"),
            "b.txt must not be staged: {staged}"
        );
        assert!(
            staged.contains("?? new.txt"),
            "untracked other file must stay untracked: {staged}"
        );
        assert_eq!(head_of(repo), head_before, "stage-file must never commit");

        w.stage_file(repo, "a.txt", GitWriteApproval::granted())
            .expect("already-staged path is success no-op");
        assert_eq!(head_of(repo), head_before);

        w.stage_file(repo, "new.txt", GitWriteApproval::granted())
            .expect("untracked selected path stages via git add -- path");
        let after_untracked = porcelain(repo);
        assert!(
            after_untracked.contains("A  new.txt"),
            "untracked selected path must be staged: {after_untracked}"
        );
        let worktree_new = fs::read_to_string(work.join("new.txt")).unwrap();
        assert_eq!(worktree_new, "untracked\n");
        assert_eq!(head_of(repo), head_before);

        let conflict = make_merge_conflict();
        let crepo = conflict.to_str().unwrap();
        let fail = w
            .stage_file(crepo, "a.txt", GitWriteApproval::granted())
            .expect_err("conflict must fail honestly");
        assert!(
            fail.to_string().contains("OPERATION_IN_PROGRESS"),
            "expected OPERATION_IN_PROGRESS, got {fail}"
        );
        assert!(merge_head_exists(&conflict));
        let unmerged = Command::new("git")
            .args(["-C", crepo, "ls-files", "-u"])
            .output()
            .unwrap();
        assert!(
            !String::from_utf8_lossy(&unmerged.stdout).trim().is_empty(),
            "stage-file must not mark conflicts resolved"
        );

        let _ = fs::remove_dir_all(work.parent().unwrap());
        let _ = fs::remove_dir_all(&conflict);
    }

    #[test]
    fn std_write_unstage_file_resets_only_selected_path_without_commit_or_hard() {
        let (work, _bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        let head_before = head_of(repo);
        let w = StdGitWrite::new();

        w.unstage_file(repo, "a.txt", GitWriteApproval::granted())
            .expect("already-unstaged selected path is success no-op");
        assert!(porcelain(repo).trim().is_empty());

        fs::write(work.join("a.txt"), "dirty-a\n").unwrap();
        fs::write(work.join("b.txt"), "dirty-b\n").unwrap();
        fs::write(work.join("new.txt"), "untracked\n").unwrap();
        w.stage_file(repo, "a.txt", GitWriteApproval::granted())
            .expect("stage a.txt for unstage fixture");
        w.stage_file(repo, "b.txt", GitWriteApproval::granted())
            .expect("stage b.txt to prove single-path unstage");

        w.unstage_file(repo, "a.txt", GitWriteApproval::denied())
            .expect_err("denied unstage-file must not mutate");
        let denied_st = porcelain(repo);
        assert!(
            denied_st.contains("M  a.txt"),
            "denied must leave staged a.txt: {denied_st}"
        );
        assert!(
            denied_st.contains("A  b.txt") || denied_st.contains("M  b.txt"),
            "denied must leave staged b.txt: {denied_st}"
        );
        assert!(
            denied_st.contains("?? new.txt"),
            "denied must leave untracked: {denied_st}"
        );

        for path in ["", "-", "-A", "--force", "../x", "a/../b", ".", "-u"] {
            w.unstage_file(repo, path, GitWriteApproval::granted())
                .expect_err("invalid path must refuse");
        }
        let after_invalid = porcelain(repo);
        assert!(
            after_invalid.contains("M  a.txt"),
            "invalid path must not unstage a.txt: {after_invalid}"
        );
        assert!(
            after_invalid.contains("?? new.txt"),
            "invalid path must not mutate untracked: {after_invalid}"
        );

        let missing = w
            .unstage_file(repo, "missing.txt", GitWriteApproval::granted())
            .expect_err("missing path must fail honestly");
        assert!(
            missing
                .to_string()
                .to_ascii_lowercase()
                .contains("pathspec")
                || missing.to_string().contains("missing.txt")
                || missing
                    .to_string()
                    .to_ascii_lowercase()
                    .contains("did not match"),
            "expected missing pathspec error, got {missing}"
        );
        let after_missing = porcelain(repo);
        assert!(
            after_missing.contains("M  a.txt"),
            "missing path must not mutate other files: {after_missing}"
        );

        w.unstage_file(repo, "a.txt", GitWriteApproval::granted())
            .expect("approved git reset -- a.txt");
        let unstaged = porcelain(repo);
        assert!(
            unstaged.contains(" M a.txt")
                || unstaged.contains("M a.txt")
                || unstaged.contains(" a.txt"),
            "selected staged path must become unstaged: {unstaged}"
        );
        assert!(
            !unstaged.contains("M  a.txt"),
            "index must not keep staged a.txt: {unstaged}"
        );
        assert!(
            unstaged.contains("A  b.txt") || unstaged.contains("M  b.txt"),
            "other staged file must stay staged: {unstaged}"
        );
        assert!(
            unstaged.contains("?? new.txt"),
            "untracked other file must stay untracked: {unstaged}"
        );
        let worktree_a = fs::read_to_string(work.join("a.txt")).unwrap();
        assert_eq!(
            worktree_a, "dirty-a\n",
            "unstage-file must never reset --hard worktree contents"
        );
        assert_eq!(head_of(repo), head_before, "unstage-file must never commit");

        w.unstage_file(repo, "a.txt", GitWriteApproval::granted())
            .expect("already-unstaged path is success no-op");
        assert_eq!(head_of(repo), head_before);

        w.unstage_file(repo, "new.txt", GitWriteApproval::granted())
            .expect("untracked selected path is success no-op");
        let after_untracked = porcelain(repo);
        assert!(
            after_untracked.contains("?? new.txt"),
            "untracked file must remain untracked: {after_untracked}"
        );
        let worktree_new = fs::read_to_string(work.join("new.txt")).unwrap();
        assert_eq!(
            worktree_new, "untracked\n",
            "reset of a never-added file must not delete worktree"
        );
        assert_eq!(head_of(repo), head_before);

        let conflict = make_merge_conflict();
        let crepo = conflict.to_str().unwrap();
        let fail = w
            .unstage_file(crepo, "a.txt", GitWriteApproval::granted())
            .expect_err("conflict must fail honestly");
        assert!(
            fail.to_string().contains("OPERATION_IN_PROGRESS"),
            "expected OPERATION_IN_PROGRESS, got {fail}"
        );
        assert!(merge_head_exists(&conflict));
        let unmerged = Command::new("git")
            .args(["-C", crepo, "ls-files", "-u"])
            .output()
            .unwrap();
        assert!(
            !String::from_utf8_lossy(&unmerged.stdout).trim().is_empty(),
            "unstage-file must not clear conflict state"
        );

        let _ = fs::remove_dir_all(work.parent().unwrap());
        let _ = fs::remove_dir_all(&conflict);
    }

    fn first_hunk_patch(full: &str) -> String {
        let mut out = String::new();
        let mut hunks = 0;
        for line in full.lines() {
            if line.starts_with("@@") {
                hunks += 1;
                if hunks > 1 {
                    break;
                }
            }
            if hunks <= 1 {
                out.push_str(line);
                out.push('\n');
            }
        }
        out
    }

    #[test]
    fn std_write_stage_hunk_applies_only_selected_hunk_without_commit() {
        let (work, _bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        let head_before = head_of(repo);
        let committed = (1..=40)
            .map(|n| format!("line-{n}"))
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        fs::write(work.join("a.txt"), &committed).unwrap();
        git(&work, &["add", "a.txt"]);
        git(&work, &["commit", "-m", "lines"]);
        let head_seed = head_of(repo);
        let dirty = committed
            .replace("line-2\n", "LINE-2\n")
            .replace("line-35\n", "LINE-35\n");
        fs::write(work.join("a.txt"), &dirty).unwrap();
        let full = {
            let out = Command::new("git")
                .args(["-C", repo, "diff", "--", "a.txt"])
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).to_string()
        };
        let patch = first_hunk_patch(&full);
        assert!(patch.contains("LINE-2"), "expected first hunk: {patch}");
        assert!(
            !patch.contains("LINE-35"),
            "first hunk must not include second change: {patch}"
        );
        let hash = eluslot_spec::packet::source_sha256(&fs::read(work.join("a.txt")).unwrap());
        let w = StdGitWrite::new();

        w.stage_hunk(repo, "a.txt", &patch, &hash, GitWriteApproval::denied())
            .expect_err("denied stage-hunk must not mutate");
        let denied_st = porcelain(repo);
        assert!(
            denied_st.contains(" M a.txt") || denied_st.contains("M a.txt"),
            "denied must leave dirty a.txt: {denied_st}"
        );

        for path in ["", "-", "-A", "--force", "../x", "a/../b", ".", "-u"] {
            w.stage_hunk(repo, path, &patch, &hash, GitWriteApproval::granted())
                .expect_err("invalid path must refuse");
        }

        w.stage_hunk(repo, "a.txt", "", &hash, GitWriteApproval::granted())
            .expect_err("empty patch");
        w.stage_hunk(
            repo,
            "a.txt",
            "GIT binary patch\nliteral 1\nMc$`\n",
            &hash,
            GitWriteApproval::granted(),
        )
        .expect_err("binary patch");
        w.stage_hunk(
            repo,
            "a.txt",
            "diff --git a/a.txt b/b.txt\nrename from a.txt\nrename to b.txt\n@@ -1 +1 @@\n-old\n+new\n",
            &hash,
            GitWriteApproval::granted(),
        )
        .expect_err("rename patch");
        w.stage_hunk(
            repo,
            "a.txt",
            "diff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n@@ -1,8 +1,8 @@\n-one\n",
            &hash,
            GitWriteApproval::granted(),
        )
        .expect_err("truncated hunk");

        let drifted_hash = "0".repeat(64);
        let drift_hash = w
            .stage_hunk(
                repo,
                "a.txt",
                &patch,
                &drifted_hash,
                GitWriteApproval::granted(),
            )
            .expect_err("hash mismatch is drift");
        assert!(
            drift_hash
                .to_string()
                .to_ascii_lowercase()
                .contains("drift")
                || drift_hash.to_string().contains("hash"),
            "expected hash drift, got {drift_hash}"
        );

        let index_drift = dirty.replace("LINE-2\n", "YYY\n");
        fs::write(work.join("a.txt"), &index_drift).unwrap();
        git(&work, &["add", "a.txt"]);
        fs::write(work.join("a.txt"), &dirty).unwrap();
        let hash_now = eluslot_spec::packet::source_sha256(&fs::read(work.join("a.txt")).unwrap());
        let index_before_drift = {
            let out = Command::new("git")
                .args(["-C", repo, "diff", "--cached", "--", "a.txt"])
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).to_string()
        };
        let drift_apply = w
            .stage_hunk(
                repo,
                "a.txt",
                &patch,
                &hash_now,
                GitWriteApproval::granted(),
            )
            .expect_err("apply check fail is drift");
        assert!(
            drift_apply
                .to_string()
                .to_ascii_lowercase()
                .contains("drift"),
            "expected patch drift refused, got {drift_apply}"
        );
        let index_after_drift = {
            let out = Command::new("git")
                .args(["-C", repo, "diff", "--cached", "--", "a.txt"])
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).to_string()
        };
        assert_eq!(
            index_after_drift, index_before_drift,
            "drift must not mutate index"
        );
        git(&work, &["reset", "--", "a.txt"]);

        fs::write(work.join("a.txt"), &dirty).unwrap();
        let hash = eluslot_spec::packet::source_sha256(&fs::read(work.join("a.txt")).unwrap());
        w.stage_hunk(repo, "a.txt", &patch, &hash, GitWriteApproval::granted())
            .expect("approved git apply --cached");
        let staged = porcelain(repo);
        assert!(
            staged.contains("MM a.txt")
                || (staged.contains("M  a.txt") && staged.contains(" M a.txt"))
                || staged.contains("MM"),
            "partial stage leaves both index and worktree dirty: {staged}"
        );
        let cached = {
            let out = Command::new("git")
                .args(["-C", repo, "diff", "--cached", "--", "a.txt"])
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).to_string()
        };
        assert!(
            cached.contains("LINE-2"),
            "first hunk must be in index: {cached}"
        );
        assert!(
            !cached.contains("LINE-35"),
            "second hunk must stay unstaged: {cached}"
        );
        let wt = fs::read_to_string(work.join("a.txt")).unwrap();
        assert!(wt.contains("LINE-35"), "worktree must remain dirty");
        assert_eq!(head_of(repo), head_seed, "stage-hunk must never commit");
        assert_ne!(head_seed, head_before);

        w.stage_hunk(repo, "a.txt", &patch, &hash, GitWriteApproval::granted())
            .expect("already-applied matching hunk is success no-op");
        assert_eq!(head_of(repo), head_seed);

        let conflict = make_merge_conflict();
        let crepo = conflict.to_str().unwrap();
        let fail = w
            .stage_hunk(
                crepo,
                "a.txt",
                TEXT_HUNK_FALLBACK,
                "deadbeef",
                GitWriteApproval::granted(),
            )
            .expect_err("conflict must fail honestly");
        assert!(
            fail.to_string().contains("OPERATION_IN_PROGRESS"),
            "expected OPERATION_IN_PROGRESS, got {fail}"
        );
        assert!(merge_head_exists(&conflict));

        let _ = fs::remove_dir_all(work.parent().unwrap());
        let _ = fs::remove_dir_all(&conflict);
    }

    fn git_stdout(cwd: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .args(args)
            .current_dir(cwd)
            .output()
            .expect("spawn git");
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn tracked_upstream(work: &Path, branch: &str) -> String {
        git_stdout(
            work,
            &[
                "for-each-ref",
                "--format=%(upstream:short)",
                &format!("refs/heads/{branch}"),
            ],
        )
    }

    fn make_topic_without_upstream(work: &Path) {
        git(work, &["branch", "topic"]);
        assert_eq!(
            tracked_upstream(work, "topic"),
            "",
            "fixture: topic untracked"
        );
    }

    #[test]
    fn pd_git_set_upstream_01_1_denied_approval_sets_no_upstream() {
        let (work, _bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        make_topic_without_upstream(&work);
        let w = StdGitWrite::new();

        let err = w
            .set_upstream(repo, "origin", "main", "topic", GitWriteApproval::denied())
            .expect_err("denied set-upstream must fail");
        assert!(matches!(err, PortError::PermissionDenied(_)), "got {err}");
        assert_eq!(
            tracked_upstream(&work, "topic"),
            "",
            "denied must not track"
        );

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    #[test]
    fn pd_git_set_upstream_01_2_approved_tracks_origin_main_without_fetch_or_checkout() {
        let (work, bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        make_topic_without_upstream(&work);
        let w = StdGitWrite::new();
        let bare_refs_before = git_stdout(&bare, &["for-each-ref"]);
        let head_before = git_stdout(&work, &["symbolic-ref", "HEAD"]);
        let _ = fs::remove_file(work.join(".git").join("FETCH_HEAD"));

        w.set_upstream(repo, "origin", "main", "topic", GitWriteApproval::granted())
            .expect("approved set-upstream");

        assert_eq!(tracked_upstream(&work, "topic"), "origin/main");
        assert!(!work.join(".git").join("FETCH_HEAD").exists(), "no fetch");
        assert_eq!(git_stdout(&bare, &["for-each-ref"]), bare_refs_before);
        assert_eq!(git_stdout(&work, &["symbolic-ref", "HEAD"]), head_before);
        assert_eq!(head_before, "refs/heads/main", "no checkout");

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    #[test]
    fn pd_git_set_upstream_01_3_unknown_remote_missing_ref_or_option_like_names_fail() {
        let (work, _bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        make_topic_without_upstream(&work);
        let w = StdGitWrite::new();
        let remotes_before = remote_list(repo);
        let branches_before = git_stdout(&work, &["for-each-ref", "refs/heads"]);

        for (remote, branch, local) in [
            ("ghost", "main", "topic"),
            ("origin", "nope", "topic"),
            ("origin", "main", "missing"),
            ("-f", "main", "topic"),
            ("--unset-upstream", "main", "topic"),
            ("origin", "--force", "topic"),
            ("origin", "main", "-M"),
            ("", "main", "topic"),
        ] {
            w.set_upstream(repo, remote, branch, local, GitWriteApproval::granted())
                .expect_err(&format!("must fail for {remote:?}/{branch:?}/{local:?}"));
            assert_eq!(remote_list(repo), remotes_before, "remotes mutated");
            assert_eq!(
                git_stdout(&work, &["for-each-ref", "refs/heads"]),
                branches_before,
                "branches mutated"
            );
            assert_eq!(tracked_upstream(&work, "topic"), "");
        }

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    fn make_topic_tracking_origin_main(work: &Path) {
        git(work, &["branch", "topic"]);
        git(work, &["branch", "--set-upstream-to=origin/main", "topic"]);
        assert_eq!(
            tracked_upstream(work, "topic"),
            "origin/main",
            "fixture: topic tracks origin/main"
        );
    }

    #[test]
    fn pd_git_unset_upstream_01_1_denied_approval_keeps_tracking() {
        let (work, _bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        make_topic_tracking_origin_main(&work);
        let w = StdGitWrite::new();

        let err = w
            .unset_upstream(repo, "topic", GitWriteApproval::denied())
            .expect_err("denied unset-upstream must fail");
        assert!(matches!(err, PortError::PermissionDenied(_)), "got {err}");
        assert_eq!(tracked_upstream(&work, "topic"), "origin/main");

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    #[test]
    fn pd_git_unset_upstream_01_2_approved_clears_tracking_without_checkout() {
        let (work, bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        make_topic_tracking_origin_main(&work);
        let w = StdGitWrite::new();
        let head_before = git_stdout(&work, &["symbolic-ref", "HEAD"]);
        let remotes_before = remote_list(repo);
        let status_before = git_stdout(&work, &["status", "--porcelain"]);
        let bare_refs_before = git_stdout(&bare, &["for-each-ref"]);

        w.unset_upstream(repo, "topic", GitWriteApproval::granted())
            .expect("approved unset-upstream");

        assert_eq!(tracked_upstream(&work, "topic"), "", "upstream cleared");
        assert_eq!(
            tracked_upstream(&work, "main"),
            "origin/main",
            "others untouched"
        );
        assert_eq!(git_stdout(&work, &["symbolic-ref", "HEAD"]), head_before);
        assert_eq!(head_before, "refs/heads/main", "no checkout");
        assert_eq!(remote_list(repo), remotes_before);
        assert_eq!(git_stdout(&work, &["status", "--porcelain"]), status_before);
        assert_eq!(git_stdout(&bare, &["for-each-ref"]), bare_refs_before);

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    #[test]
    fn pd_git_unset_upstream_01_3_missing_branch_no_upstream_or_detached_head_fail() {
        let (work, _bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        make_topic_tracking_origin_main(&work);
        git(&work, &["branch", "lonely"]);
        let w = StdGitWrite::new();
        let remotes_before = remote_list(repo);
        let branches_before = git_stdout(&work, &["for-each-ref", "refs/heads"]);
        let config_before = git_stdout(&work, &["config", "--local", "--list"]);

        for local in ["missing", "lonely", "-u", "--force"] {
            w.unset_upstream(repo, local, GitWriteApproval::granted())
                .expect_err(&format!("must fail for {local:?}"));
            assert_eq!(remote_list(repo), remotes_before);
            assert_eq!(
                git_stdout(&work, &["for-each-ref", "refs/heads"]),
                branches_before
            );
            assert_eq!(
                git_stdout(&work, &["config", "--local", "--list"]),
                config_before,
                "config mutated for {local:?}"
            );
        }

        git(&work, &["checkout", "--detach"]);
        w.unset_upstream(repo, "", GitWriteApproval::granted())
            .expect_err("detached HEAD with empty local must fail");
        assert_eq!(tracked_upstream(&work, "main"), "origin/main");
        assert_eq!(tracked_upstream(&work, "topic"), "origin/main");
        assert_eq!(
            git_stdout(&work, &["config", "--local", "--list"]),
            config_before
        );

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    /// main: seed → c.txt (diverged); `feature`: seed → b.txt. Returns the
    /// `feature` tip oid. HEAD stays on `main`, so a fast-forward is impossible.
    fn make_diverged_feature_commit(work: &Path) -> String {
        git(work, &["checkout", "-b", "feature"]);
        fs::write(work.join("b.txt"), "from-feature\n").unwrap();
        git(work, &["add", "b.txt"]);
        git(work, &["commit", "-m", "feature change"]);
        let oid = git_stdout(work, &["rev-parse", "HEAD"]);
        git(work, &["checkout", "main"]);
        fs::write(work.join("c.txt"), "from-main\n").unwrap();
        git(work, &["add", "c.txt"]);
        git(work, &["commit", "-m", "main change"]);
        oid
    }

    #[test]
    fn pd_git_cherry_pick_01_1_denied_approval_keeps_head_and_worktree() {
        let (work, _bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        let oid = make_diverged_feature_commit(&work);
        let w = StdGitWrite::new();
        let head_before = git_stdout(&work, &["rev-parse", "HEAD"]);
        let status_before = git_stdout(&work, &["status", "--porcelain"]);

        let err = w
            .cherry_pick(repo, &oid, GitWriteApproval::denied())
            .expect_err("denied cherry-pick must fail");
        assert!(matches!(err, PortError::PermissionDenied(_)), "got {err}");
        assert_eq!(git_stdout(&work, &["rev-parse", "HEAD"]), head_before);
        assert_eq!(git_stdout(&work, &["status", "--porcelain"]), status_before);
        assert!(
            !work.join("b.txt").exists(),
            "changeset must not be applied"
        );

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    #[test]
    fn pd_git_cherry_pick_01_2_approved_applies_new_commit_without_ff_or_push() {
        let (work, bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        let oid = make_diverged_feature_commit(&work);
        let w = StdGitWrite::new();
        let head_before = git_stdout(&work, &["rev-parse", "HEAD"]);
        let bare_refs_before = git_stdout(&bare, &["for-each-ref"]);
        let tracking_before = git_stdout(&work, &["for-each-ref", "refs/remotes"]);

        w.cherry_pick(repo, &oid, GitWriteApproval::granted())
            .expect("approved cherry-pick");

        let head_after = git_stdout(&work, &["rev-parse", "HEAD"]);
        assert_ne!(head_after, head_before, "HEAD moved");
        assert_ne!(head_after, oid, "new commit, not a fast-forward to source");
        assert_eq!(
            git_stdout(&work, &["rev-parse", "HEAD^"]),
            head_before,
            "parent is the previous HEAD"
        );
        assert_eq!(
            git_stdout(&work, &["rev-list", "--count", "HEAD^..HEAD"]),
            "1",
            "exactly one new commit"
        );
        assert_eq!(
            git_stdout(&work, &["show", "-s", "--format=%s", "HEAD"]),
            "feature change"
        );
        assert_eq!(
            git_stdout(
                &work,
                &["diff-tree", "--no-commit-id", "--name-only", "-r", "HEAD"]
            ),
            "b.txt",
            "only the source changeset is carried"
        );
        assert_eq!(
            fs::read_to_string(work.join("b.txt")).unwrap(),
            "from-feature\n"
        );
        assert_eq!(
            fs::read_to_string(work.join("c.txt")).unwrap(),
            "from-main\n"
        );
        assert_eq!(
            git_stdout(&work, &["symbolic-ref", "HEAD"]),
            "refs/heads/main"
        );
        assert_eq!(git_stdout(&work, &["status", "--porcelain"]), "");
        assert_eq!(
            git_stdout(&bare, &["for-each-ref"]),
            bare_refs_before,
            "no push"
        );
        assert_eq!(
            git_stdout(&work, &["for-each-ref", "refs/remotes"]),
            tracking_before,
            "no fetch"
        );
        assert_eq!(
            git_stdout(&work, &["show", "-s", "--format=%B", "HEAD"]),
            "feature change",
            "no -x provenance line"
        );

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    #[test]
    fn pd_git_cherry_pick_01_2b_linear_history_still_makes_new_commit_not_ff() {
        let (work, _bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        // base (HEAD, main) -> A on `feature`; HEAD is exactly A's parent, so
        // `--ff` would fast-forward HEAD to A while a plain pick makes a new commit.
        git(&work, &["checkout", "-b", "feature"]);
        fs::write(work.join("b.txt"), "from-feature\n").unwrap();
        git(&work, &["add", "b.txt"]);
        // Pin A's dates well in the past: a pick keeps A's author date but stamps
        // committer date "now", so oids always differ even within one clock second.
        let out = Command::new("git")
            .args(["commit", "-m", "feature change"])
            .env("GIT_AUTHOR_DATE", "2020-01-01T00:00:00 +0000")
            .env("GIT_COMMITTER_DATE", "2020-01-01T00:00:00 +0000")
            .current_dir(&work)
            .output()
            .expect("spawn git");
        assert!(out.status.success(), "commit A: {}", String::from_utf8_lossy(&out.stderr));
        let oid = git_stdout(&work, &["rev-parse", "HEAD"]);
        git(&work, &["checkout", "main"]);
        let base = git_stdout(&work, &["rev-parse", "HEAD"]);
        assert_eq!(git_stdout(&work, &["rev-parse", &format!("{oid}^")]), base);
        let w = StdGitWrite::new();

        w.cherry_pick(repo, &oid, GitWriteApproval::granted())
            .expect("approved cherry-pick");

        let head_after = git_stdout(&work, &["rev-parse", "HEAD"]);
        assert_ne!(head_after, oid, "must be a new commit, not a fast-forward to source");
        assert_ne!(head_after, base);
        assert_eq!(git_stdout(&work, &["rev-parse", "HEAD^"]), base);
        assert_eq!(fs::read_to_string(work.join("b.txt")).unwrap(), "from-feature\n");

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    #[test]
    fn pd_git_cherry_pick_01_3_missing_oid_option_like_and_dirty_overwrite_fail() {
        let (work, _bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        let oid = make_diverged_feature_commit(&work);
        let w = StdGitWrite::new();
        let head_before = git_stdout(&work, &["rev-parse", "HEAD"]);

        let missing_oid = "0123456789abcdef0123456789abcdef01234567";
        for bad in [
            "",
            "   ",
            missing_oid,
            "-n",
            "--ff",
            "-x",
            "--continue",
            "--abort",
            "nope",
        ] {
            w.cherry_pick(repo, bad, GitWriteApproval::granted())
                .expect_err(&format!("must fail for {bad:?}"));
            assert_eq!(
                git_stdout(&work, &["rev-parse", "HEAD"]),
                head_before,
                "HEAD moved for {bad:?}"
            );
            assert_eq!(git_stdout(&work, &["status", "--porcelain"]), "");
        }

        // Dirty overwrite: untracked b.txt would be clobbered by the pick.
        fs::write(work.join("b.txt"), "local-precious\n").unwrap();
        let status_before = git_stdout(&work, &["status", "--porcelain"]);
        w.cherry_pick(repo, &oid, GitWriteApproval::granted())
            .expect_err("dirty overwrite must fail");
        assert_eq!(git_stdout(&work, &["rev-parse", "HEAD"]), head_before);
        assert_eq!(git_stdout(&work, &["status", "--porcelain"]), status_before);
        assert_eq!(
            fs::read_to_string(work.join("b.txt")).unwrap(),
            "local-precious\n"
        );

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    /// main: seed; `ff`: seed → f.txt (HEAD is its direct ancestor).
    fn make_ff_branch(work: &Path) -> String {
        git(work, &["checkout", "-b", "ff"]);
        fs::write(work.join("f.txt"), "ff\n").unwrap();
        git(work, &["add", "f.txt"]);
        git(work, &["commit", "-m", "ff change"]);
        let tip = git_stdout(work, &["rev-parse", "HEAD"]);
        git(work, &["checkout", "main"]);
        tip
    }

    #[test]
    fn pd_git_merge_ff_01_1_denied_approval_keeps_head() {
        let (work, _bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        make_ff_branch(&work);
        let w = StdGitWrite::new();
        let head_before = git_stdout(&work, &["rev-parse", "HEAD"]);

        let err = w
            .merge_ff_only(repo, "ff", GitWriteApproval::denied())
            .expect_err("denied merge must fail");
        assert!(matches!(err, PortError::PermissionDenied(_)), "got {err}");
        assert_eq!(git_stdout(&work, &["rev-parse", "HEAD"]), head_before);
        assert!(!work.join("f.txt").exists());

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    #[test]
    fn pd_git_merge_ff_01_2_approved_fast_forwards_without_merge_commit_or_push() {
        let (work, bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        let tip = make_ff_branch(&work);
        let w = StdGitWrite::new();
        let head_before = git_stdout(&work, &["rev-parse", "HEAD"]);
        let bare_refs_before = git_stdout(&bare, &["for-each-ref"]);
        let tracking_before = git_stdout(&work, &["for-each-ref", "refs/remotes"]);

        w.merge_ff_only(repo, "ff", GitWriteApproval::granted())
            .expect("approved ff-only merge");

        let head_after = git_stdout(&work, &["rev-parse", "HEAD"]);
        assert_eq!(head_after, tip, "HEAD equals branch tip");
        assert_eq!(git_stdout(&work, &["rev-parse", "ff"]), tip);
        let ancestor = std::process::Command::new("git")
            .arg("-C")
            .arg(&work)
            .args(["merge-base", "--is-ancestor", &head_before, &head_after])
            .status()
            .unwrap();
        assert!(ancestor.success(), "old HEAD is an ancestor of new HEAD");
        assert_eq!(
            git_stdout(&work, &["rev-list", "--parents", "-n", "1", "HEAD"])
                .split_whitespace()
                .count(),
            2,
            "HEAD has exactly one parent: no merge commit"
        );
        assert_eq!(git_stdout(&work, &["rev-parse", "HEAD^"]), head_before);
        assert_eq!(
            git_stdout(&work, &["symbolic-ref", "HEAD"]),
            "refs/heads/main"
        );
        assert_eq!(fs::read_to_string(work.join("f.txt")).unwrap(), "ff\n");
        assert_eq!(git_stdout(&work, &["status", "--porcelain"]), "");
        assert_eq!(git_stdout(&bare, &["for-each-ref"]), bare_refs_before, "no push");
        assert_eq!(
            git_stdout(&work, &["for-each-ref", "refs/remotes"]),
            tracking_before,
            "no fetch"
        );

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    #[test]
    fn pd_git_merge_ff_01_3_diverged_option_like_and_missing_names_fail() {
        let (work, _bare) = make_worktree_with_bare_remote();
        let repo = work.to_str().unwrap();
        make_diverged_feature_commit(&work);
        let w = StdGitWrite::new();
        let head_before = git_stdout(&work, &["rev-parse", "HEAD"]);

        for bad in [
            "feature",
            "",
            "   ",
            "--no-ff",
            "-X",
            "-Xtheirs",
            "--squash",
            "--ff",
            "nope",
            "feature\nmain",
        ] {
            w.merge_ff_only(repo, bad, GitWriteApproval::granted())
                .expect_err(&format!("must fail for {bad:?}"));
            assert_eq!(
                git_stdout(&work, &["rev-parse", "HEAD"]),
                head_before,
                "HEAD moved for {bad:?}"
            );
            assert_eq!(git_stdout(&work, &["status", "--porcelain"]), "");
            assert!(!work.join("b.txt").exists(), "no merge for {bad:?}");
        }

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    #[test]
    fn pd_git_repo_init_01_1_denied_approval_creates_no_git_dir() {
        let dir = unique_temp("init1").join("d");
        fs::create_dir_all(&dir).unwrap();
        let w = StdGitWrite::new();
        let err = w
            .init_repo(dir.to_str().unwrap(), GitWriteApproval::denied())
            .expect_err("denied init must fail");
        assert!(matches!(err, PortError::PermissionDenied(_)), "got {err}");
        assert!(!dir.join(".git").exists());
        let _ = fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn pd_git_repo_init_01_2_approved_creates_non_bare_repo_without_remote() {
        let dir = unique_temp("init2").join("d");
        fs::create_dir_all(&dir).unwrap();
        let w = StdGitWrite::new();
        w.init_repo(dir.to_str().unwrap(), GitWriteApproval::granted())
            .expect("approved init");
        assert!(dir.join(".git").exists());
        assert_eq!(
            git_stdout(&dir, &["rev-parse", "--is-bare-repository"]),
            "false"
        );
        assert_eq!(git_stdout(&dir, &["remote"]), "");
        let _ = fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn pd_git_repo_init_01_2b_bare_dir_fails_without_reinit() {
        let dir = unique_temp("init2b").join("bare");
        fs::create_dir_all(&dir).unwrap();
        git(&dir, &["init", "--bare"]);
        let head_before = fs::read_to_string(dir.join("HEAD")).unwrap();
        let w = StdGitWrite::new();
        let err = w
            .init_repo(dir.to_str().unwrap(), GitWriteApproval::granted())
            .expect_err("bare dir must fail, not be re-initialised");
        assert!(matches!(err, PortError::Git(_)), "got {err}");
        assert!(!dir.join(".git").exists(), "no work-tree .git created");
        assert_eq!(fs::read_to_string(dir.join("HEAD")).unwrap(), head_before);
        assert_eq!(git_stdout(&dir, &["remote"]), "");
        let _ = fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn pd_git_repo_init_01_3_existing_repo_and_option_like_paths_fail() {
        let root = unique_temp("init3");
        let existing = root.join("existing");
        fs::create_dir_all(&existing).unwrap();
        git(&existing, &["init"]);
        let w = StdGitWrite::new();
        w.init_repo(existing.to_str().unwrap(), GitWriteApproval::granted())
            .expect_err("already a repo must fail");
        assert_eq!(git_stdout(&existing, &["remote"]), "");

        for bad in ["", "   ", "--bare", "--template=/x", "-b", "a\nb"] {
            w.init_repo(bad, GitWriteApproval::granted())
                .expect_err(&format!("must fail for {bad:?}"));
        }
        assert!(!root.join("--bare").exists());
        let _ = fs::remove_dir_all(&root);
    }

    /// Worktree with stale `origin/gone`, an unfetched remote branch `fresh`,
    /// and a local tag that `--prune-tags` would drop.
    fn make_stale_gone_worktree() -> PathBuf {
        let (work, bare) = make_worktree_with_bare_remote();
        let root = work.parent().unwrap().to_path_buf();
        let other = root.join("other");
        git(
            &root,
            &[
                "clone",
                bare.to_str().unwrap(),
                other.to_str().unwrap(),
            ],
        );
        init_identity(&other);
        git(&other, &["checkout", "-b", "gone"]);
        fs::write(other.join("g.txt"), "gone\n").unwrap();
        git(&other, &["add", "g.txt"]);
        git(&other, &["commit", "-m", "gone"]);
        git(&other, &["push", "origin", "gone"]);
        git(&work, &["fetch", "origin"]);
        git(&other, &["checkout", "main"]);
        git(&other, &["checkout", "-b", "fresh"]);
        fs::write(other.join("f.txt"), "fresh\n").unwrap();
        git(&other, &["add", "f.txt"]);
        git(&other, &["commit", "-m", "fresh"]);
        git(&other, &["push", "origin", "fresh"]);
        git(&other, &["push", "origin", "--delete", "gone"]);
        git(&work, &["tag", "keep-tag"]);
        work
    }

    fn tag_exists(repo: &str, name: &str) -> bool {
        Command::new("git")
            .args(["-C", repo, "show-ref", "--verify", "--quiet", &format!("refs/tags/{name}")])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }

    #[test]
    fn pd_git_remote_prune_01_1() {
        let work = make_stale_gone_worktree();
        let repo = work.to_str().unwrap();
        let w = StdGitWrite::new();
        assert!(ref_exists(repo, "refs/remotes/origin/gone"));

        let err = w
            .remote_prune(repo, "origin", GitWriteApproval::denied())
            .expect_err("denied remote_prune must fail");
        assert!(matches!(err, PortError::PermissionDenied(_)), "{err:?}");
        assert!(
            ref_exists(repo, "refs/remotes/origin/gone"),
            "denied prune must leave origin/gone"
        );

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    #[test]
    fn pd_git_remote_prune_01_2() {
        let work = make_stale_gone_worktree();
        let repo = work.to_str().unwrap();
        let w = StdGitWrite::new();
        let head_before = rev_parse(repo, "HEAD");
        let worktree_before = fs::read_to_string(work.join("a.txt")).unwrap();
        let branches_before = local_branch_list(repo);
        let remotes_before = remote_names(repo);
        assert!(ref_exists(repo, "refs/remotes/origin/gone"));
        assert!(!ref_exists(repo, "refs/remotes/origin/fresh"));

        w.remote_prune(repo, "", GitWriteApproval::granted())
            .expect("empty remote defaults to origin");

        assert!(
            !ref_exists(repo, "refs/remotes/origin/gone"),
            "remote prune must delete stale origin/gone"
        );
        assert!(
            !ref_exists(repo, "refs/remotes/origin/fresh"),
            "remote prune must not fetch new refs"
        );
        assert!(ref_exists(repo, "refs/remotes/origin/main"));
        assert_eq!(rev_parse(repo, "HEAD"), head_before);
        assert_eq!(
            fs::read_to_string(work.join("a.txt")).unwrap(),
            worktree_before,
            "worktree must stay unchanged"
        );
        assert_eq!(local_branch_list(repo), branches_before);
        assert_eq!(remote_names(repo), remotes_before);
        assert!(tag_exists(repo, "keep-tag"), "must not prune-tags");
        assert_eq!(
            Command::new("git")
                .args(["-C", repo, "rev-parse", "--abbrev-ref", "HEAD"])
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .unwrap(),
            "main"
        );
        assert!(!work.join(".git").join("MERGE_HEAD").exists(), "no merge");
        assert!(!work.join(".git").join("rebase-merge").exists(), "no rebase");
        assert!(!work.join(".git").join("REBASE_HEAD").exists(), "no rebase");

        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    #[test]
    fn pd_git_remote_prune_01_3() {
        let work = make_stale_gone_worktree();
        let repo = work.to_str().unwrap();
        let w = StdGitWrite::new();
        let remotes_before = remote_names(repo);

        let missing = w
            .remote_prune(repo, "ghost", GitWriteApproval::granted())
            .expect_err("unknown remote must fail honestly");
        assert!(matches!(missing, PortError::Git(_)), "{missing:?}");
        for name in ["--dry-run", "-n", "--force"] {
            w.remote_prune(repo, name, GitWriteApproval::granted())
                .expect_err(&format!("must fail for {name:?}"));
            assert!(
                ref_exists(repo, "refs/remotes/origin/gone"),
                "tracking refs deleted for {name:?}"
            );
            assert_eq!(
                remote_names(repo),
                remotes_before,
                "remotes mutated for {name:?}"
            );
        }
        assert!(
            ref_exists(repo, "refs/remotes/origin/gone"),
            "ghost must not delete tracking refs"
        );
        assert_eq!(remote_names(repo), remotes_before);

        let empty_root = unique_temp("prune-empty");
        fs::create_dir_all(&empty_root).unwrap();
        git(&empty_root, &["init", "-b", "main"]);
        init_identity(&empty_root);
        fs::write(empty_root.join("a.txt"), "v1\n").unwrap();
        git(&empty_root, &["add", "a.txt"]);
        git(&empty_root, &["commit", "-m", "seed"]);
        let empty_err = w
            .remote_prune(empty_root.to_str().unwrap(), "", GitWriteApproval::granted())
            .expect_err("empty defaults to missing origin");
        assert!(matches!(empty_err, PortError::Git(_)), "{empty_err:?}");
        assert_eq!(remote_names(empty_root.to_str().unwrap()).trim(), "");

        let _ = fs::remove_dir_all(work.parent().unwrap());
        let _ = fs::remove_dir_all(&empty_root);
    }

    fn local_heads(repo: &str) -> String {
        let out = Command::new("git")
            .args(["-C", repo, "for-each-ref", "--format=%(refname)", "refs/heads"])
            .output()
            .expect("git for-each-ref refs/heads");
        String::from_utf8_lossy(&out.stdout).to_string()
    }

    fn seed_keep_local(work: &Path) {
        git(work, &["branch", "--no-track", "keep-local"]);
    }

    /// Hostile fetch mapping / remote group / missing URL must fail before prune
    /// can delete local branches (B-1: git 2.43 `git remote prune` honors
    /// `remote.origin.fetch=+refs/heads/*:refs/heads/*`).
    #[test]
    fn pd_git_remote_prune_01_hostile_config_fails_without_deleting_local_branches() {
        let w = StdGitWrite::new();

        let work = make_stale_gone_worktree();
        let repo = work.to_str().unwrap();
        seed_keep_local(&work);
        git(
            &work,
            &[
                "config",
                "--add",
                "remote.origin.fetch",
                "+refs/heads/*:refs/heads/*",
            ],
        );
        let heads_before = local_heads(repo);
        let head_before = rev_parse(repo, "HEAD");
        let err = w
            .remote_prune(repo, "", GitWriteApproval::granted())
            .expect_err("hostile fetch refspec must fail after empty→origin");
        assert!(matches!(err, PortError::Git(_)), "{err:?}");
        assert!(
            err.to_string().contains("remote.origin.fetch"),
            "must name the fetch mapping: {err}"
        );
        assert_eq!(local_heads(repo), heads_before, "hostile fetch deleted branches");
        assert_eq!(rev_parse(repo, "HEAD"), head_before);
        assert!(
            local_branch_list(repo).contains("keep-local"),
            "keep-local must survive hostile fetch mapping"
        );
        let _ = fs::remove_dir_all(work.parent().unwrap());

        let work = make_stale_gone_worktree();
        let repo = work.to_str().unwrap();
        seed_keep_local(&work);
        let bare = work.parent().unwrap().join("remote.git");
        git(
            &work,
            &["remote", "add", "other", bare.to_str().unwrap()],
        );
        git(
            &work,
            &[
                "config",
                "remote.other.fetch",
                "+refs/heads/*:refs/heads/*",
            ],
        );
        git(&work, &["config", "remotes.origin", "origin other"]);
        let heads_before = local_heads(repo);
        w.remote_prune(repo, "origin", GitWriteApproval::granted())
            .expect_err("remote group must fail honestly");
        assert_eq!(local_heads(repo), heads_before, "group prune deleted branches");
        assert!(local_branch_list(repo).contains("keep-local"));
        let _ = fs::remove_dir_all(work.parent().unwrap());

        let work = make_stale_gone_worktree();
        let repo = work.to_str().unwrap();
        seed_keep_local(&work);
        git(&work, &["config", "--unset-all", "remote.origin.url"]);
        let heads_before = local_heads(repo);
        let err = w
            .remote_prune(repo, "origin", GitWriteApproval::granted())
            .expect_err("missing url must fail honestly");
        assert!(
            err.to_string().contains("has no url"),
            "must name missing url: {err}"
        );
        assert_eq!(local_heads(repo), heads_before, "no-url prune deleted branches");
        assert!(local_branch_list(repo).contains("keep-local"));
        let _ = fs::remove_dir_all(work.parent().unwrap());
    }

    const TEXT_HUNK_FALLBACK: &str =
        "diff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n@@ -1 +1 @@\n-old\n+new\n";
}
