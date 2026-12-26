//! PD-GIT-PUSH-GUARD-01 — an approved push sends one local branch to one branch
//! of one configured remote, and nothing else.
//!
//! Every test uses throw-away repositories; no real remote is ever contacted.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

use eluslot_ports::{GitWriteApproval, GitWritePort, PortError};

use crate::{FakeGitWrite, StdGitWrite};

/// Not "one branch to one branch".
const REFUSED: &[&str] = &[
    // force
    "+main",
    "+main:main",
    "+refs/heads/main:refs/heads/main",
    "main:+main",
    // options
    "--force",
    "--force-with-lease",
    "--force-with-lease=main",
    "-f",
    "--mirror",
    "--all",
    "--branches",
    "--tags",
    "--follow-tags",
    "--delete",
    "-d",
    "--prune",
    "--option=value",
    " --option=value",
    "-u",
    "--",
    "-",
    "main:-x",
    "main:refs/heads/-x",
    "refs/heads/-x",
    // empty side, matching, negative
    ":",
    ":main",
    ":refs/heads/main",
    "main:",
    "+:",
    "^main",
    // wildcards
    "*",
    "*:*",
    "refs/heads/*",
    "refs/heads/*:refs/heads/*",
    "refs/*:refs/*",
    "main:refs/heads/*",
    // targets or sources outside refs/heads/
    "v1",
    "refs/tags/v1",
    "tags/v1",
    "v1:main",
    "main:refs/tags/v2",
    "main:tags/v2",
    "main:refs/notes/x",
    "main:refs/for/main",
    "main:refs/heads",
    "main:refs/heads/",
    "main:refs/x",
    "main:heads/x",
    "main:remotes/x",
    "main:REFS/heads/x",
    "main:HEAD",
    "main:refs/heads/HEAD",
    "main:@",
    "refs/remotes/origin/main",
    "origin/main",
    "refs/stash",
    "FETCH_HEAD",
    // revisions that are not branch names
    "main~1",
    "main^",
    "main~1:main",
    "@",
    "@{u}",
    "HEAD~1:main",
    "no-such-branch",
    // several refspecs, malformed names, hidden characters
    "main feature",
    "main\nfeature",
    "main\tfeature",
    "main:main:main",
    "main:a..b",
    "main:a//b",
    "main:a/",
    "main:/a",
    "main:.a",
    "main:a.lock",
    "main:a.",
    "main:a\\b",
    "main:a?b",
    "main:a[b",
    "main:\u{202e}x",
    "main:\u{200b}x",
    "main\u{ff1a}x",
    "main:x\0",
];

const REMOTES_REFUSED: &[&str] = &[
    "",
    "nope",
    "Origin",
    "origin second",
    "--mirror",
    "--option=value",
    "-f",
    ".",
    "../second.git",
    "https://example.invalid/r.git",
    "file:///tmp/r.git",
    "git@example.invalid:r.git",
    "origin\nsecond",
];

fn granted() -> GitWriteApproval {
    GitWriteApproval::granted()
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=T", "-c", "user.email=t@example.invalid"])
        .args(["-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false"])
        .args(args)
        .output()
        .expect("git");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn refs(dir: &Path) -> String {
    git(dir, &["for-each-ref", "--format=%(refname) %(objectname)"])
}

/// `work` is one commit ahead of `bare` on `main` and also has `feature`, an
/// annotated tag `v1` and a second remote; `second` starts empty.
struct Repo {
    root: PathBuf,
    work: PathBuf,
    bare: PathBuf,
    second: PathBuf,
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

impl Repo {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let root = std::env::temp_dir().join(format!(
            "eluslot-push-scope-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let (work, bare) = (root.join("work"), root.join("bare.git"));
        let second = root.join("second.git");
        for b in ["bare.git", "second.git"] {
            git(&root, &["init", "--bare", "-b", "main", b]);
        }
        git(&root, &["init", "-b", "main", "work"]);
        fs::write(work.join("a.txt"), "v1\n").unwrap();
        git(&work, &["add", "a.txt"]);
        git(&work, &["commit", "-m", "one"]);
        git(&work, &["remote", "add", "origin", "../bare.git"]);
        git(&work, &["remote", "add", "second", "../second.git"]);
        git(&work, &["push", "origin", "main", "main:only-remote"]);
        fs::write(work.join("a.txt"), "v2\n").unwrap();
        git(&work, &["commit", "-am", "two"]);
        git(&work, &["branch", "feature"]);
        git(&work, &["tag", "-a", "-m", "v1", "v1"]);
        Self {
            root,
            work,
            bare,
            second,
        }
    }

    fn push(&self, remote: &str, spec: Option<&str>) -> Result<(), PortError> {
        StdGitWrite::new().push(self.work.to_str().unwrap(), remote, spec, granted())
    }

    fn config(&self, key: &str, value: &str) {
        git(&self.work, &["config", "--add", key, value]);
    }

    fn head(&self) -> String {
        git(&self.work, &["rev-parse", "HEAD"])
    }

    fn all(&self) -> [String; 3] {
        [refs(&self.work), refs(&self.bare), refs(&self.second)]
    }

    /// `(name, oid)` of the branch refs `bare` has now but not in `before`.
    fn changed(&self, before: &str) -> Vec<String> {
        refs(&self.bare)
            .lines()
            .filter(|l| !before.lines().any(|b| b == *l))
            .map(str::to_string)
            .collect()
    }

    fn assert_refused(&self, what: &str, res: Result<(), PortError>, before: &[String; 3]) {
        assert_eq!(&self.all(), before, "{what}: something was written");
        let err = res.expect_err(what).to_string();
        assert!(err.contains("push"), "{what}: unclear message: {err}");
    }
}

#[test]
fn test_should_refuse_everything_but_branch_to_branch() {
    let r = Repo::new();
    let mut wrong = Vec::new();
    for spec in REFUSED {
        let before = r.all();
        let res = r.push("origin", Some(spec));
        match res {
            Ok(()) => wrong.push(format!("{spec:?} accepted")),
            Err(e) if !e.to_string().contains("not pushed") => {
                wrong.push(format!("{spec:?} left to git: {e}"))
            }
            Err(_) => {}
        }
        if r.all() != before {
            wrong.push(format!("{spec:?} changed refs"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The fake cannot know which refs exist, so it checks the form only.
#[test]
fn test_should_refuse_the_same_forms_in_fake() {
    const NEEDS_A_REPOSITORY: &[&str] = &[
        "v1",
        "v1:main",
        "origin/main",
        "FETCH_HEAD",
        "no-such-branch",
    ];
    for spec in REFUSED.iter().filter(|s| !NEEDS_A_REPOSITORY.contains(s)) {
        let w = FakeGitWrite::new();
        w.push("/r", "origin", Some(spec), granted())
            .expect_err(spec);
        assert_eq!(w.push_count("/r"), 0, "{spec:?}");
    }
}

#[test]
fn test_should_refuse_when_remote_is_not_one_configured_name() {
    let r = Repo::new();
    let before = r.all();
    for remote in REMOTES_REFUSED {
        r.assert_refused(remote, r.push(remote, Some("main")), &before);
        r.assert_refused(remote, r.push(remote, None), &before);
    }
}

#[test]
fn test_should_deny_without_approval() {
    let r = Repo::new();
    let before = r.all();
    let res = StdGitWrite::new().push(
        r.work.to_str().unwrap(),
        "origin",
        Some("main"),
        GitWriteApproval::denied(),
    );
    assert!(matches!(res, Err(PortError::PermissionDenied(_))));
    assert_eq!(r.all(), before);
}

#[test]
fn test_should_push_exactly_one_branch() {
    for (spec, target) in [
        ("main", "main"),
        (" main ", "main"),
        ("main:main", "main"),
        ("refs/heads/main", "main"),
        ("refs/heads/main:refs/heads/main", "main"),
        ("HEAD", "main"),
        ("HEAD:main", "main"),
        ("main:brand-new", "brand-new"),
        ("feature:brand/new", "brand/new"),
        ("main:refs/heads/tags/ordinary", "tags/ordinary"),
    ] {
        let r = Repo::new();
        let before = refs(&r.bare);
        r.push("origin", Some(spec)).expect(spec);
        assert_eq!(
            r.changed(&before),
            [format!("refs/heads/{target} {}", r.head())],
            "{spec}"
        );
        assert_eq!(refs(&r.second), "", "{spec}");
    }
}

#[test]
fn test_should_push_branches_with_special_but_legal_names() {
    let r = Repo::new();
    for name in [
        "topic/a-b_c.1",
        "fix#12@x=y,z%",
        "feat(x)",
        "a&b",
        "it's",
        "$HOME",
        "a;b",
        "功能/推送",
        "push",
        "delete",
        "head2",
    ] {
        git(&r.work, &["branch", "--", name]);
        let before = refs(&r.bare);
        r.push("origin", Some(name)).expect(name);
        assert_eq!(
            r.changed(&before),
            [format!("refs/heads/{name} {}", r.head())]
        );
    }
}

/// A tag with the same name must not be sent instead of, or with, the branch.
#[test]
fn test_should_push_the_branch_when_a_tag_has_the_same_name() {
    let r = Repo::new();
    git(&r.work, &["tag", "feature", "HEAD~1"]);
    let before = refs(&r.bare);
    r.push("origin", Some("feature")).unwrap();
    assert_eq!(
        r.changed(&before),
        [format!("refs/heads/feature {}", r.head())]
    );
}

/// Git must never be left to choose what to push.
#[test]
fn test_should_refuse_when_the_refspec_is_omitted() {
    for mode in ["nothing", "current", "upstream", "simple", "matching"] {
        let r = Repo::new();
        r.config("push.default", mode);
        r.config("remote.origin.push", "refs/heads/main");
        let before = r.all();
        for spec in [None, Some(""), Some("  ")] {
            r.assert_refused(mode, r.push("origin", spec), &before);
        }
    }
}

#[test]
fn test_should_refuse_when_no_branch_is_checked_out() {
    let r = Repo::new();
    git(&r.work, &["checkout", "--detach"]);
    let before = r.all();
    for spec in ["HEAD", "HEAD:main"] {
        r.assert_refused("detached", r.push("origin", Some(spec)), &before);
    }
    r.push("origin", Some("main"))
        .expect("a named branch still works");
}

/// User or repository settings must not add refs, repositories or options.
#[test]
fn test_should_push_only_that_branch_whatever_the_config_says() {
    for (key, value) in [
        ("push.followTags", "true"),
        ("remote.origin.push", "+refs/heads/*:refs/heads/*"),
        ("remote.origin.push", "refs/tags/*:refs/tags/*"),
        ("remote.origin.push", "main:refs/heads/elsewhere"),
        ("remote.origin.mirror", "false"),
        ("remote.pushDefault", "second"),
        ("branch.main.pushRemote", "second"),
        ("push.pushOption", "ci.skip"),
        ("push.autoSetupRemote", "true"),
    ] {
        let r = Repo::new();
        r.config(key, value);
        // Would be reported by the server when a push option still arrives.
        fs::write(
            r.bare.join("hooks").join("pre-receive"),
            "#!/bin/sh\ntest \"${GIT_PUSH_OPTION_COUNT:-0}\" = 0\n",
        )
        .unwrap();
        git(&r.bare, &["config", "receive.advertisePushOptions", "true"]);
        let before = refs(&r.bare);
        r.push("origin", Some("main"))
            .unwrap_or_else(|e| panic!("{key}: {e}"));
        assert_eq!(
            r.changed(&before),
            [format!("refs/heads/main {}", r.head())],
            "{key}={value}"
        );
        assert_eq!(refs(&r.second), "", "{key}={value}");
    }
}

#[test]
fn test_should_refuse_when_the_remote_is_a_mirror() {
    for value in ["true", "yes", "1", "on"] {
        let r = Repo::new();
        r.config("remote.origin.mirror", value);
        let before = r.all();
        let res = r.push("origin", Some("main"));
        assert!(res
            .as_ref()
            .is_err_and(|e| e.to_string().contains("remote.origin.mirror")));
        r.assert_refused(value, res, &before);
        r.assert_refused(value, r.push("origin", None), &before);
    }
}

#[test]
fn test_should_refuse_when_the_remote_name_is_also_a_group() {
    let r = Repo::new();
    r.config("remotes.origin", "origin second");
    let before = r.all();
    r.assert_refused("group", r.push("origin", Some("main")), &before);
}

/// Without a url git would read its legacy `.git/remotes` files instead.
#[test]
fn test_should_refuse_when_the_remote_has_no_url() {
    let r = Repo::new();
    fs::create_dir_all(r.work.join(".git").join("remotes")).unwrap();
    fs::write(
        r.work.join(".git").join("remotes").join("origin"),
        "URL: ../second.git\n",
    )
    .unwrap();
    r.config("remote.origin.url", "");
    let before = r.all();
    r.assert_refused("no url", r.push("origin", Some("main")), &before);
}

/// After a push git updates the matching tracking ref; that must stay a tracking ref.
#[test]
fn test_should_refuse_when_the_push_would_move_a_local_branch() {
    let mapped = Repo::new();
    git(&mapped.work, &["branch", "keep", "HEAD~1"]);
    git(
        &mapped.work,
        &[
            "config",
            "remote.origin.fetch",
            "+refs/heads/*:refs/heads/*",
        ],
    );
    let before = mapped.all();
    let res = mapped.push("origin", Some("main:keep"));
    mapped.assert_refused("fetch mapping", res, &before);

    let linked = Repo::new();
    git(&linked.work, &["branch", "keep", "HEAD~1"]);
    git(
        &linked.work,
        &["symbolic-ref", "refs/remotes/origin/x", "refs/heads/keep"],
    );
    let before = linked.all();
    let res = linked.push("origin", Some("main:x"));
    linked.assert_refused("symbolic tracking ref", res, &before);
    git(
        &linked.work,
        &[
            "symbolic-ref",
            "refs/remotes/origin/y",
            "refs/heads/not-there",
        ],
    );
    let res = linked.push("origin", Some("main:y"));
    linked.assert_refused("dangling symbolic tracking ref", res, &before);
    linked
        .push("origin", Some("main"))
        .expect("an unrelated symbolic ref does not matter");
}

/// The mapping of a bare-style clone is harmless when both names are the same.
#[test]
fn test_should_push_when_the_mapping_points_back_at_the_source() {
    let r = Repo::new();
    git(
        &r.work,
        &[
            "config",
            "remote.origin.fetch",
            "+refs/heads/*:refs/heads/*",
        ],
    );
    let local = refs(&r.work);
    r.push("origin", Some("main")).unwrap();
    assert_eq!(refs(&r.work), local);
}

#[test]
fn test_should_update_the_ordinary_tracking_ref() {
    let r = Repo::new();
    r.push("origin", Some("main")).unwrap();
    assert_eq!(
        git(&r.work, &["rev-parse", "refs/remotes/origin/main"]),
        r.head()
    );
}

#[test]
fn test_should_not_push_submodules() {
    for (key, value) in [
        ("push.recurseSubmodules", "on-demand"),
        ("push.recurseSubmodules", "only"),
        ("push.recurseSubmodules", "check"),
        ("submodule.recurse", "true"),
    ] {
        let r = Repo::new();
        git(&r.work, &["push", "second", "main"]);
        git(
            &r.work,
            &[
                "-c",
                "protocol.file.allow=always",
                "submodule",
                "add",
                "-b",
                "main",
                "../second.git",
                "sub",
            ],
        );
        let sub = r.work.join("sub");
        fs::write(sub.join("b.txt"), "b\n").unwrap();
        git(&sub, &["add", "b.txt"]);
        git(&sub, &["commit", "-m", "inner"]);
        git(&r.work, &["add", "sub"]);
        git(&r.work, &["commit", "-m", "sub"]);
        r.config(key, value);
        let (before, inner) = (refs(&r.bare), refs(&r.second));
        r.push("origin", Some("main"))
            .unwrap_or_else(|e| panic!("{key}={value}: {e}"));
        assert_eq!(
            r.changed(&before),
            [format!("refs/heads/main {}", r.head())],
            "{key}={value}"
        );
        assert_eq!(refs(&r.second), inner, "{key}={value}");
    }
}

#[test]
fn test_should_keep_both_sides_when_the_push_is_not_a_fast_forward() {
    let r = Repo::new();
    r.push("origin", Some("main")).unwrap();
    git(&r.work, &["reset", "--hard", "HEAD~1"]);
    let before = r.all();
    let err = r
        .push("origin", Some("main"))
        .expect_err("not fast-forward");
    assert!(err.to_string().contains("rejected"), "{err}");
    assert_eq!(r.all(), before);
}

/// Pushing one tag follows the same rule: that tag, that remote, nothing else.
#[test]
fn test_should_push_exactly_one_tag_whatever_the_config_says() {
    let tag =
        |r: &Repo| StdGitWrite::new().push_tag(r.work.to_str().unwrap(), "origin", "v1", granted());
    for (key, value) in [
        ("push.followTags", "true"),
        ("remote.origin.push", "+refs/heads/*:refs/heads/*"),
        ("remote.origin.fetch", "+refs/tags/*:refs/tags/*"),
    ] {
        let r = Repo::new();
        git(&r.work, &["tag", "-a", "-m", "v0", "v0"]);
        r.config(key, value);
        let before = refs(&r.bare);
        tag(&r).unwrap_or_else(|e| panic!("{key}: {e}"));
        let oid = git(&r.work, &["rev-parse", "refs/tags/v1"]);
        assert_eq!(
            r.changed(&before),
            [format!("refs/tags/v1 {oid}")],
            "{key}={value}"
        );
    }
    for (key, value) in [
        ("remote.origin.mirror", "true"),
        ("remotes.origin", "origin second"),
    ] {
        let r = Repo::new();
        r.config(key, value);
        let before = r.all();
        r.assert_refused(key, tag(&r), &before);
    }
}
