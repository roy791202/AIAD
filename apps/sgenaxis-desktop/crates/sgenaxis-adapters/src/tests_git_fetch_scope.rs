//! PD-GIT-FETCH-HARDEN-01 — fetch writes `refs/remotes/<same remote>/` only.
//!
//! Every test uses a throw-away repository; user repositories are never touched.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

use eluslot_ports::{GitWriteApproval, GitWritePort, PortError};

use crate::{FakeGitWrite, StdGitWrite};

/// Refspecs that must be refused for remote `origin`.
const REFUSED: &[&str] = &[
    // local branches, tags, HEAD, other namespaces
    "main:main",
    "x:refs/heads/x",
    "refs/heads/*:refs/heads/*",
    "x:heads/x",
    "x:refs/tags/x",
    "refs/tags/*:refs/tags/*",
    "x:HEAD",
    "HEAD:HEAD",
    "x:FETCH_HEAD",
    "x:refs/stash",
    "x:refs/notes/x",
    "refs/*:refs/*",
    "x:remotes/origin/x",
    "x:origin/x",
    // other remotes / prefix look-alikes
    "x:refs/remotes/other/x",
    "x:refs/remotes/origin2/x",
    "x:refs/remotes/origin",
    "x:refs/remotes/origin/",
    "x:refs/remotes/x",
    "x:refs/remotes/origin/HEAD",
    "x:refs/remotes/origin/head",
    // wildcards outside the namespace or unbalanced
    "refs/heads/*:refs/remotes/*",
    "refs/heads/*:refs/remotes/*/x",
    "refs/heads/*:refs/remotes/origin*",
    "refs/heads/*:refs/remotes/origin/x",
    "x:refs/remotes/origin/*",
    "refs/heads/*",
    "refs/*/*:refs/remotes/origin/*/*",
    // traversal and malformed components
    "x:refs/remotes/origin/../../heads/x",
    "x:refs/remotes/origin/./x",
    "x:refs/remotes/origin//x",
    "x:refs/remotes/origin/x/",
    "x:refs/remotes/origin/x.lock",
    "x:refs/remotes/origin\\x",
    // colons
    "x:",
    ":",
    ":refs/heads/x",
    ":refs/remotes/origin/x",
    "x:refs/remotes/origin/x:refs/heads/x",
    "x::refs/remotes/origin/x",
    // force, negative, options
    "+main",
    "+x:refs/remotes/origin/x",
    "x:+refs/remotes/origin/x",
    "^refs/heads/x",
    "--force",
    "--prune",
    "-f",
    // control characters and white space
    "x:refs/remotes/origin/x y",
    "x :refs/remotes/origin/x",
    "x:refs/remotes/origin/x\ty",
    "x\r:refs/remotes/origin/x",
    "x\n:refs/remotes/origin/x",
    "x\0:refs/heads/x",
    "x:refs/remotes/origin/x\u{7f}",
    "x:refs/remotes/origin/x\u{a0}y",
    // case and Unicode look-alikes
    "x:REFS/heads/x",
    "x:refs/HEADS/x",
    "x:refs/Remotes/origin/x",
    "x:refs/remotes/Origin/x",
    "x:refs/remotes/orig\u{131}n/x",
    "x:refs/remotes/origin/\u{200b}x",
    "x:refs/remotes/origin/\u{202e}x",
    "x\u{ff1a}refs/heads/x",
    "x:\u{ff52}efs/heads/x",
];

/// Everyday refspecs that must keep working for remote `origin`.
const ACCEPTED: &[&str] = &[
    "feature",
    "refs/heads/feature",
    "HEAD",
    "refs/tags/v1",
    "topic/a-b_c.1",
    "fix#12@x=y,z%",
    "feature:refs/remotes/origin/feature",
    "refs/heads/feature:refs/remotes/origin/feature",
    "refs/heads/*:refs/remotes/origin/*",
    "refs/pull/7/head:refs/remotes/origin/pr/7",
    "refs/tags/v1:refs/remotes/origin/v1",
];

fn granted() -> GitWriteApproval {
    GitWriteApproval::granted()
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=T",
            "-c",
            "user.email=t@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "tag.gpgsign=false",
        ])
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

/// `work` cloned `bare` before `seed` moved every branch, added a branch and a
/// tag, and deleted `gone`. Local `feature` / `keep` / `local-tag` must survive.
struct Repo {
    root: PathBuf,
    work: PathBuf,
    seed: PathBuf,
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
            "eluslot-fetch-scope-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let (bare, work, seed) = (root.join("bare.git"), root.join("work"), root.join("seed"));
        git(&root, &["init", "--bare", "-b", "main", "bare.git"]);
        git(&root, &["init", "-b", "main", "seed"]);
        fs::write(seed.join("a.txt"), "v1\n").unwrap();
        git(&seed, &["add", "."]);
        git(&seed, &["commit", "-m", "one"]);
        git(&seed, &["remote", "add", "origin", bare.to_str().unwrap()]);
        for b in ["feature", "gone"] {
            git(&seed, &["branch", b]);
        }
        git(&seed, &["push", "origin", "main", "feature", "gone"]);
        git(&root, &["clone", "bare.git", "work"]);
        for b in ["feature", "keep"] {
            git(&work, &["branch", "--no-track", b]);
        }
        git(&work, &["tag", "local-tag"]);
        fs::write(seed.join("a.txt"), "v2\n").unwrap();
        git(&seed, &["commit", "-am", "two"]);
        git(&seed, &["branch", "-f", "feature"]);
        git(&seed, &["branch", "x"]);
        git(&seed, &["tag", "v1"]);
        git(&seed, &["push", "origin", "main", "feature", "x", "v1"]);
        git(&seed, &["push", "origin", "--delete", "gone"]);
        Self { root, work, seed }
    }

    fn path(&self) -> &str {
        self.work.to_str().unwrap()
    }

    fn refs(&self, under: &[&str]) -> String {
        let mut args = vec!["for-each-ref", "--format=%(refname) %(objectname)"];
        args.extend(under);
        git(&self.work, &args)
    }

    /// Everything a fetch must leave alone.
    fn local(&self) -> String {
        format!(
            "{} {}\n{}",
            git(&self.work, &["symbolic-ref", "HEAD"]),
            git(&self.work, &["rev-parse", "HEAD"]),
            self.refs(&["refs/heads", "refs/tags", "refs/stash"])
        )
    }

    fn tracking(&self, branch: &str) -> String {
        self.refs(&[&format!("refs/remotes/origin/{branch}")])
    }

    fn config(&self, args: &[&str]) {
        let mut all = vec!["config"];
        all.extend(args);
        git(&self.work, &all);
    }

    fn add_other_remote(&self) {
        let bare = self.root.join("bare.git");
        git(
            &self.work,
            &["remote", "add", "other", bare.to_str().unwrap()],
        );
    }
}

fn fake() -> FakeGitWrite {
    let w = FakeGitWrite::new();
    w.add_remote("/r", "origin", "https://example.invalid/r.git", granted())
        .unwrap();
    w
}

#[test]
fn test_should_keep_every_ref_when_refspec_is_out_of_scope() {
    let r = Repo::new();
    let before = r.refs(&[]);
    let mut leaked = Vec::new();
    for spec in REFUSED {
        let res = StdGitWrite::new().fetch(r.path(), "origin", Some(spec), granted());
        if !matches!(res, Err(PortError::Other(_))) || r.refs(&[]) != before {
            leaked.push(format!("{spec:?} -> {res:?}"));
        }
    }
    assert!(
        leaked.is_empty(),
        "not refused before git ran:\n{}\nrefs before:\n{before}\nrefs after:\n{}",
        leaked.join("\n"),
        r.refs(&[])
    );
}

#[test]
fn test_should_refuse_the_same_refspecs_in_fake() {
    let w = fake();
    let leaked: Vec<_> = REFUSED
        .iter()
        .filter(|s| w.fetch("/r", "origin", Some(s), granted()).is_ok())
        .collect();
    assert!(leaked.is_empty(), "fake accepted {leaked:?}");
    assert!(w.last_fetch("/r").is_none());
    for spec in ACCEPTED {
        w.fetch("/r", "origin", Some(spec), granted())
            .unwrap_or_else(|e| panic!("fake refused {spec:?}: {e}"));
    }
}

#[test]
fn test_should_update_only_tracking_refs_when_refspec_is_valid() {
    for spec in [
        "feature",
        "refs/heads/feature",
        "feature:refs/remotes/origin/feature",
        "refs/heads/*:refs/remotes/origin/*",
    ] {
        let r = Repo::new();
        let (local, old) = (r.local(), r.tracking("feature"));
        StdGitWrite::new()
            .fetch(r.path(), "origin", Some(spec), granted())
            .unwrap_or_else(|e| panic!("{spec:?}: {e}"));
        assert_eq!(r.local(), local, "{spec:?}");
        assert_ne!(r.tracking("feature"), old, "{spec:?}");
    }
}

#[test]
fn test_should_fetch_sources_without_a_branch_when_refspec_is_valid() {
    let r = Repo::new();
    let local = r.local();
    for spec in [
        "HEAD",
        "refs/tags/v1",
        "refs/tags/v1:refs/remotes/origin/v1",
    ] {
        StdGitWrite::new()
            .fetch(r.path(), "origin", Some(spec), granted())
            .unwrap_or_else(|e| panic!("{spec:?}: {e}"));
    }
    assert_eq!(r.local(), local);
    assert!(!r.tracking("v1").is_empty());
}

#[test]
fn test_should_not_touch_local_refs_or_prune_when_user_config_widens_fetch() {
    for cfg in [
        ["remote.origin.tagOpt", "--tags"],
        ["fetch.prune", "true"],
        ["remote.origin.prune", "true"],
        ["fetch.pruneTags", "true"],
        ["remote.origin.pruneTags", "true"],
    ] {
        let r = Repo::new();
        r.config(&["fetch.prune", "true"]);
        r.config(&cfg);
        let (local, gone) = (r.local(), r.tracking("gone"));
        StdGitWrite::new()
            .fetch(r.path(), "origin", None, granted())
            .unwrap();
        assert_eq!(r.local(), local, "{cfg:?}");
        assert_eq!(r.tracking("gone"), gone, "fetch pruned with {cfg:?}");
        assert!(!r.tracking("x").is_empty(), "{cfg:?}");
        StdGitWrite::new()
            .fetch_prune(r.path(), "origin", granted())
            .unwrap();
        assert_eq!(r.local(), local, "fetch_prune {cfg:?}");
        assert!(r.tracking("gone").is_empty(), "{cfg:?}");
    }
}

/// `fetch`, `fetch <src>`, `fetch --prune` and `pull` all read the same config.
#[test]
fn test_should_refuse_when_configured_fetch_refspec_leaves_the_namespace() {
    for spec in [
        "+refs/heads/*:refs/heads/*",
        "+refs/*:refs/*",
        "+refs/tags/*:refs/tags/*",
        "+refs/heads/*:refs/remotes/other/*",
        "x:x",
    ] {
        let r = Repo::new();
        r.config(&["--add", "remote.origin.fetch", spec]);
        let before = r.refs(&[]);
        let w = StdGitWrite::new();
        for (op, res) in [
            ("fetch", w.fetch(r.path(), "origin", None, granted())),
            ("src", w.fetch(r.path(), "origin", Some("x"), granted())),
            ("prune", w.fetch_prune(r.path(), "origin", granted())),
            ("pull", w.pull_ff_only(r.path(), "origin", None, granted())),
        ] {
            assert_eq!(r.refs(&[]), before, "{op} with {spec} moved refs");
            let msg = res.expect_err(op).to_string();
            assert!(msg.contains("remote.origin.fetch"), "{op}: {msg}");
        }
    }
}

#[test]
fn test_should_refuse_mirror_clone_config() {
    let r = Repo::new();
    // Detached, so git's own "checked out branch" guard does not hide the damage.
    git(&r.work, &["checkout", "--detach"]);
    git(&r.work, &["remote", "remove", "origin"]);
    let bare = r.root.join("bare.git");
    git(
        &r.work,
        &[
            "remote",
            "add",
            "--mirror=fetch",
            "origin",
            bare.to_str().unwrap(),
        ],
    );
    let before = r.refs(&[]);
    let w = StdGitWrite::new();
    let fetch = w.fetch(r.path(), "origin", None, granted());
    let prune = w.fetch_prune(r.path(), "origin", granted());
    assert_eq!(r.refs(&[]), before);
    assert!(fetch.is_err() && prune.is_err());
}

#[test]
fn test_should_accept_ordinary_configured_refspecs() {
    for specs in [
        vec!["+refs/heads/main:refs/remotes/origin/main"],
        vec!["+refs/heads/*:refs/remotes/origin/*", "^refs/heads/x"],
        vec![
            "+refs/heads/*:refs/remotes/origin/*",
            "+refs/pull/*/head:refs/remotes/origin/pr/*",
        ],
        vec![
            "refs/heads/\u{529f}\u{80fd}*:refs/remotes/origin/\u{529f}\u{80fd}*",
            "main",
        ],
        vec![],
    ] {
        let r = Repo::new();
        r.config(&["--unset-all", "remote.origin.fetch"]);
        for s in &specs {
            r.config(&["--add", "remote.origin.fetch", s]);
        }
        let local = r.local();
        let w = StdGitWrite::new();
        w.fetch(r.path(), "origin", None, granted())
            .unwrap_or_else(|e| panic!("{specs:?}: {e}"));
        w.fetch_prune(r.path(), "origin", granted())
            .unwrap_or_else(|e| panic!("{specs:?}: {e}"));
        assert_eq!(r.local(), local, "{specs:?}");
    }
}

/// `git fetch origin` means "every remote in the group" when `remotes.origin` exists.
#[test]
fn test_should_refuse_when_remote_name_is_also_a_group() {
    let r = Repo::new();
    git(&r.work, &["checkout", "--detach"]);
    r.add_other_remote();
    r.config(&["remote.other.fetch", "+refs/heads/*:refs/heads/*"]);
    r.config(&["remotes.origin", "origin other"]);
    let before = r.refs(&[]);
    let res = StdGitWrite::new().fetch(r.path(), "origin", None, granted());
    assert_eq!(r.refs(&[]), before);
    res.expect_err("group");
}

/// Git writes through a symbolic tracking ref to whatever it points at.
#[test]
fn test_should_refuse_when_tracking_ref_points_at_a_local_branch() {
    let r = Repo::new();
    git(
        &r.work,
        &["symbolic-ref", "refs/remotes/origin/x", "refs/heads/keep"],
    );
    let local = r.local();
    let res = StdGitWrite::new().fetch(r.path(), "origin", None, granted());
    assert_eq!(r.local(), local);
    res.expect_err("symbolic ref");
}

#[test]
fn test_should_not_fetch_into_submodules() {
    let r = Repo::new();
    git(
        &r.work,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "../bare.git",
            "sub",
        ],
    );
    git(&r.work, &["commit", "-m", "sub"]);
    let inner = r.work.join("sub");
    git(
        &inner,
        &[
            "config",
            "remote.origin.fetch",
            "+refs/heads/*:refs/heads/*",
        ],
    );
    git(&inner, &["checkout", "--detach"]);
    git(&r.seed, &["branch", "later"]);
    git(&r.seed, &["push", "origin", "later"]);
    r.config(&["fetch.recurseSubmodules", "true"]);
    r.config(&["protocol.file.allow", "always"]);
    let before = git(&inner, &["for-each-ref"]);
    StdGitWrite::new()
        .fetch(r.path(), "origin", None, granted())
        .unwrap();
    assert_eq!(git(&inner, &["for-each-ref"]), before);
}

#[test]
fn test_should_refuse_forced_branch_when_pulling() {
    let r = Repo::new();
    let before = r.refs(&[]);
    let res = StdGitWrite::new().pull_ff_only(r.path(), "origin", Some("+main"), granted());
    assert_eq!(r.refs(&[]), before);
    assert!(matches!(res, Err(PortError::Other(_))), "{res:?}");
    fake()
        .pull_ff_only("/r", "origin", Some("+main"), granted())
        .expect_err("fake must match");
}

#[test]
fn test_should_refuse_dirty_overwrite_when_autostash_is_configured() {
    let r = Repo::new();
    r.config(&["merge.autostash", "true"]);
    fs::write(r.work.join("a.txt"), "dirty\n").unwrap();
    let before = r.refs(&["refs/heads"]);
    let res = StdGitWrite::new().pull_ff_only(r.path(), "origin", None, granted());
    assert_eq!(r.refs(&["refs/heads"]), before);
    assert_eq!(fs::read_to_string(r.work.join("a.txt")).unwrap(), "dirty\n");
    res.expect_err("dirty overwrite");
}

#[test]
fn test_should_not_prune_when_pulling() {
    let r = Repo::new();
    r.config(&["fetch.prune", "true"]);
    r.config(&["fetch.pruneTags", "true"]);
    StdGitWrite::new()
        .pull_ff_only(r.path(), "origin", None, granted())
        .unwrap();
    assert!(!r.tracking("gone").is_empty());
    assert!(r.local().contains("refs/tags/local-tag"));
}

// PD-GIT-FETCH-NAMES-01 — every name git allows, no legacy remotes, no bundles.

/// Branch names git accepts and every platform can store.
const LEGAL_NAMES: &[&str] = &[
    "\u{529f}\u{80fd}/\u{767b}\u{5165}",
    "feat(x)",
    "a&b",
    "it's",
    "\u{1f680}",
    "\u{1f469}\u{200d}\u{1f4bb}",
    "caf\u{e9}",
    "+plus",
    "a$b;c{d}",
];

/// Names git itself refuses.
const ILLEGAL_NAMES: &[&str] = &[
    "a b", "a..b", "a@{b", "a\\b", "a~b", "a^b", "a:b", "a?b", "a[b", "a\tb", "a\u{7f}b", "a//b",
    "/a", "a/", ".a", "a/.b", "a.lock", "a.lock/b", "a.",
];

impl Repo {
    /// A repo that also has a stash, a dirty file and a second, fetched remote.
    fn with_everything() -> Self {
        let r = Self::new();
        r.add_other_remote();
        git(&r.work, &["fetch", "--no-tags", "other"]);
        fs::write(r.work.join("a.txt"), "stashed\n").unwrap();
        git(&r.work, &["stash", "push"]);
        fs::write(r.work.join("dirty.txt"), "dirty\n").unwrap();
        r
    }

    /// Every ref outside `refs/remotes/origin/`, HEAD, and the worktree.
    fn untouched(&self) -> String {
        let refs = self.refs(&[]);
        let others: Vec<_> = refs
            .lines()
            .filter(|l| !l.starts_with("refs/remotes/origin/"))
            .collect();
        assert!(others.iter().any(|l| l.starts_with("refs/stash")));
        assert!(others.iter().any(|l| l.starts_with("refs/remotes/other/")));
        format!(
            "{}\n{}\n{}\n{:?}\n{}",
            others.join("\n"),
            git(&self.work, &["symbolic-ref", "HEAD"]),
            git(&self.work, &["status", "--porcelain"]),
            fs::read_to_string(self.work.join("a.txt")),
            fs::read_to_string(self.work.join(".git/config")).unwrap(),
        )
    }

    fn forget(&self, name: &str) {
        let full = format!("refs/remotes/origin/{name}");
        git(&self.work, &["update-ref", "-d", &full]);
        assert!(self.tracking(name).is_empty());
    }
}

#[test]
fn test_should_fetch_every_storable_name_git_allows() {
    let r = Repo::with_everything();
    for name in LEGAL_NAMES {
        let full = format!("refs/heads/{name}");
        git(&r.seed, &["update-ref", &full, "main"]);
        git(&r.seed, &["push", "origin", &format!("{full}:{full}")]);
    }
    let before = r.untouched();
    let w = StdGitWrite::new();
    let mut failed = Vec::new();
    for name in LEGAL_NAMES {
        let explicit = format!("refs/heads/{name}:refs/remotes/origin/{name}");
        for spec in [explicit, format!("refs/heads/{name}")] {
            let res = w.fetch(r.path(), "origin", Some(&spec), granted());
            if res.is_err() || r.tracking(name).is_empty() {
                failed.push(format!("{spec}: {res:?}"));
                continue;
            }
            r.forget(name);
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
    assert_eq!(r.untouched(), before);
}

#[test]
fn test_should_accept_configured_refspecs_with_any_legal_name() {
    let r = Repo::with_everything();
    r.config(&["--unset-all", "remote.origin.fetch"]);
    for name in LEGAL_NAMES {
        let full = format!("refs/heads/{name}");
        git(&r.seed, &["update-ref", &full, "main"]);
        git(&r.seed, &["push", "origin", &format!("{full}:{full}")]);
        let spec = format!("+{full}:refs/remotes/origin/{name}");
        r.config(&["--add", "remote.origin.fetch", &spec]);
    }
    let before = r.untouched();
    StdGitWrite::new()
        .fetch(r.path(), "origin", None, granted())
        .unwrap();
    for name in LEGAL_NAMES {
        assert!(!r.tracking(name).is_empty(), "{name}");
    }
    assert_eq!(r.untouched(), before);
}

/// Our rule and `git check-ref-format` agree on both sides of a refspec.
#[test]
fn test_should_agree_with_git_when_names_are_checked() {
    let w = fake();
    let windows_only = ["a|b", "con", "a<b"];
    for name in LEGAL_NAMES.iter().chain(ILLEGAL_NAMES).chain(&windows_only) {
        let dst = format!("refs/remotes/origin/{name}");
        let legal = Command::new("git")
            .args(["check-ref-format", &dst])
            .status()
            .unwrap()
            .success();
        assert_eq!(legal, !ILLEGAL_NAMES.contains(name), "git on {name:?}");
        for spec in [format!("x:{dst}"), format!("refs/heads/{name}")] {
            let res = w.fetch("/r", "origin", Some(&spec), granted());
            // `refs/heads/a:b` is a valid source followed by a bad destination.
            assert_eq!(res.is_ok(), legal, "{spec:?}: {res:?}");
        }
    }
}

#[test]
fn test_should_say_which_rule_refused_a_refspec() {
    let r = Repo::new();
    let (std, fake) = (StdGitWrite::new(), fake());
    for (spec, expected) in [
        ("feat x", "not a valid ref name"),
        ("x:refs/remotes/origin/a..b", "not a valid ref name"),
        ("x:refs/remotes/origin/\u{200b}x", "not a valid ref name"),
        ("x:refs/heads/x", "only refs/remotes/<same remote>/"),
        ("x:refs/remotes/other/x", "only refs/remotes/<same remote>/"),
        (
            "+x:refs/remotes/origin/x",
            "only refs/remotes/<same remote>/",
        ),
        ("--prune", "only refs/remotes/<same remote>/"),
    ] {
        let a = std.fetch(r.path(), "origin", Some(spec), granted());
        let b = fake.fetch("/r", "origin", Some(spec), granted());
        let (a, b) = (a.unwrap_err().to_string(), b.unwrap_err().to_string());
        assert!(a.contains(expected), "{spec:?}: {a}");
        assert_eq!(a, b, "{spec:?}");
    }
    for (spec, expected) in [
        (
            "+refs/heads/a\u{200b}b:refs/remotes/origin/x",
            "not a valid ref name",
        ),
        (
            "+refs/heads/*:refs/heads/*",
            "only refs/remotes/<same remote>/",
        ),
    ] {
        r.config(&["remote.origin.fetch", spec]);
        let msg = std
            .fetch(r.path(), "origin", None, granted())
            .unwrap_err()
            .to_string();
        assert!(
            msg.contains(expected) && msg.contains("remote.origin.fetch"),
            "{msg}"
        );
    }
}

/// An empty url clears the list, and git then reads these files instead.
#[test]
fn test_should_refuse_when_an_empty_url_falls_back_to_legacy_remote_files() {
    for (dir, body) in [
        ("remotes", "URL: {}\nPull: +refs/heads/*:refs/heads/*\n"),
        ("branches", "{}#main\n"),
    ] {
        for urls in [vec![""], vec!["{}", ""]] {
            let r = Repo::with_everything();
            let bare = r.root.join("bare.git").to_str().unwrap().replace('\\', "/");
            r.config(&["--unset-all", "remote.origin.url"]);
            r.config(&["--unset-all", "remote.origin.fetch"]);
            for url in &urls {
                r.config(&["--add", "remote.origin.url", &url.replace("{}", &bare)]);
            }
            let legacy = r.work.join(".git").join(dir);
            fs::create_dir_all(&legacy).unwrap();
            fs::write(legacy.join("origin"), body.replace("{}", &bare)).unwrap();
            git(&r.work, &["branch", "-f", "x", "keep"]);
            let before = r.refs(&[]);
            let w = StdGitWrite::new();
            for (op, res) in [
                ("fetch", w.fetch(r.path(), "origin", None, granted())),
                ("src", w.fetch(r.path(), "origin", Some("x"), granted())),
                ("prune", w.fetch_prune(r.path(), "origin", granted())),
                ("pull", w.pull_ff_only(r.path(), "origin", None, granted())),
            ] {
                assert_eq!(r.refs(&[]), before, "{op} {dir} {urls:?} moved refs");
                let msg = res.expect_err(op).to_string();
                assert!(msg.contains("has no url"), "{op}: {msg}");
            }
        }
    }
}

#[test]
fn test_should_not_write_bundle_refs_when_bundle_uri_is_configured() {
    let ops: [(&str, fn(&Repo) -> Result<(), PortError>); 4] = [
        ("fetch", |r| {
            StdGitWrite::new().fetch(r.path(), "origin", None, granted())
        }),
        ("src", |r| {
            StdGitWrite::new().fetch(r.path(), "origin", Some("feature"), granted())
        }),
        ("prune", |r| {
            StdGitWrite::new().fetch_prune(r.path(), "origin", granted())
        }),
        ("pull", |r| {
            StdGitWrite::new().pull_ff_only(r.path(), "origin", None, granted())
        }),
    ];
    for (op, run) in ops {
        let r = Repo::with_everything();
        let bundle = r.root.join("b.bundle").to_str().unwrap().replace('\\', "/");
        git(&r.seed, &["bundle", "create", &bundle, "main"]);
        r.config(&["fetch.bundleURI", &bundle]);
        let old = r.tracking("feature");
        run(&r).unwrap_or_else(|e| panic!("{op}: {e}"));
        assert_eq!(r.refs(&["refs/bundles"]), "", "{op}");
        assert_ne!(r.tracking("feature"), old, "{op} did not fetch");
        assert_eq!(git(&r.work, &["config", "fetch.bundleURI"]), bundle);
    }
}

/// Legal for git, but a Windows file cannot have these names: git reports the
/// failure, and nothing outside the namespace moves.
#[cfg(windows)]
#[test]
fn test_should_fail_honestly_when_windows_cannot_store_the_name() {
    let r = Repo::with_everything();
    let tip = git(&r.seed, &["rev-parse", "main"]);
    let bare = r.root.join("bare.git");
    git(&bare, &["pack-refs", "--all"]);
    let packed = fs::read_to_string(bare.join("packed-refs")).unwrap();
    let mut lines: Vec<_> = packed
        .lines()
        .filter(|l| !l.starts_with(['#', '^']))
        .map(str::to_string)
        .collect();
    for name in ["a|b", "con"] {
        lines.push(format!("{tip} refs/heads/{name}"));
    }
    fs::write(bare.join("packed-refs"), lines.join("\n") + "\n").unwrap();
    let before = r.untouched();
    let w = StdGitWrite::new();
    for name in ["a|b", "con"] {
        let spec = format!("refs/heads/{name}:refs/remotes/origin/{name}");
        let res = w.fetch(r.path(), "origin", Some(&spec), granted());
        assert!(matches!(res, Err(PortError::Git(_))), "{name}: {res:?}");
        assert!(r.tracking(name).is_empty());
    }
    // One such name fails the whole plain fetch.
    w.fetch(r.path(), "origin", None, granted())
        .expect_err("plain fetch");
    assert_eq!(r.untouched(), before);
}
