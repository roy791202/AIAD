//! The commit in the record: only if every source is of it, as Git knows it. Repositories of
//! their own, without any remote.
#[allow(dead_code)]
#[path = "../src/build.rs"]
mod build;

use build::commit_of;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const CRATE: &str = "apps/sgenaxis-desktop/crates/confirm-tool";
const FILES: [&str; 10] = [
    "apps/sgenaxis-desktop/crates/confirm-tool/Cargo.toml",
    "apps/sgenaxis-desktop/crates/confirm-tool/src/main.rs",
    "apps/sgenaxis-desktop/crates/confirm-tool/settings/workflow_sources.json",
    "apps/sgenaxis-desktop/crates/authority/src/lib.rs",
    "apps/sgenaxis-desktop/crates/authority-runner/src/lib.rs",
    "apps/sgenaxis-desktop/Cargo.toml",
    "apps/sgenaxis-desktop/Cargo.lock",
    ".gitattributes",
    "apps/sgenaxis-desktop/crates/confirm-tool/src/lib.rs",
    ".gitignore",
];

fn git(root: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(["-c", "user.name=test", "-c", "user.email=test@example.com"])
        .args(["-c", "commit.gpgsign=false", "-c", "core.hooksPath="])
        .args(args)
        .current_dir(root)
        .output()
        .unwrap();
    assert!(output.status.success(), "{args:?} {output:?}");
    String::from_utf8(output.stdout).unwrap().trim_end().into()
}

fn write(root: &Path, file: &str, text: &str) {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn files(root: &Path) {
    for file in FILES {
        write(root, file, "one\n");
    }
    write(root, ".gitignore", "ignored\n*.log\n");
}

/// Ended with everything committed.
struct Repository(PathBuf);

impl Repository {
    fn new(name: &str) -> Self {
        let base = Path::new(env!("CARGO_TARGET_TMPDIR")).join("confirm_tool_commit");
        let root = base.join(format!("{}-{name}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        files(&root);
        git(&root, &["init", "-q"]);
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-q", "-m", "one"]);
        Self(root)
    }

    fn head(&self) -> String {
        git(&self.0, &["rev-parse", "HEAD"])
    }
}

impl Drop for Repository {
    fn drop(&mut self) {
        // What Git keeps is read-only, which Windows does not remove. It stays in the
        // folder for the builds if it cannot be removed.
        let _ = Command::new("git")
            .args(["config", "core.sharedRepository", "0666"])
            .current_dir(&self.0)
            .status();
        make_writable(&self.0);
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[allow(clippy::permissions_set_readonly_false)]
fn make_writable(folder: &Path) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            make_writable(&path);
        } else if let Ok(data) = fs::metadata(&path) {
            let mut permissions = data.permissions();
            permissions.set_readonly(false);
            let _ = fs::set_permissions(&path, permissions);
        }
    }
}

#[test]
fn s_p3_01_30_commit_of_unchanged_sources() {
    let site = Repository::new("good");
    assert_eq!(commit_of(&site.0), Some(site.head()));
    // What the tool is not made of does not matter.
    write(&site.0, "docs/new.md", "x");
    write(&site.0, &format!("{CRATE}/tests/new.rs"), "x");
    assert_eq!(commit_of(&site.0), Some(site.head()));
    // Another name for the same folder.
    let other = site.0.join("docs/..");
    assert_eq!(commit_of(&other), Some(site.head()));
}

#[test]
fn s_p3_01_30_no_commit_of_changed_sources() {
    for (i, file) in FILES[..8].iter().enumerate() {
        let site = Repository::new(&format!("changed-{i}"));
        write(&site.0, file, "two\n");
        assert_eq!(commit_of(&site.0), None, "{file}");
        git(&site.0, &["add", "-A"]);
        assert_eq!(commit_of(&site.0), None, "{file}: only staged");
        git(&site.0, &["commit", "-q", "-m", "two"]);
        assert_eq!(commit_of(&site.0), Some(site.head()), "{file}");
        fs::remove_file(site.0.join(file)).unwrap();
        assert_eq!(commit_of(&site.0), None, "{file}: gone");
        // Without it this is not the repository of the tool.
        git(&site.0, &["commit", "-q", "-a", "-m", "three"]);
        let is_one_of_two = file.contains("/src/main.rs");
        assert_eq!(commit_of(&site.0).is_some(), is_one_of_two, "{file}");
    }
}

#[test]
fn s_p3_01_30_no_commit_of_sources_that_git_does_not_keep() {
    for (name, file) in [
        ("new", "src/new.rs"),
        ("new-folder", "src/more/new.rs"),
        ("ignored", "src/new.log"),
        ("ignored-folder", "src/ignored/new.rs"),
    ] {
        let site = Repository::new(name);
        // The user does not want to be told about new files.
        git(&site.0, &["config", "status.showUntrackedFiles", "no"]);
        write(&site.0, &format!("{CRATE}/{file}"), "x");
        assert_eq!(commit_of(&site.0), None, "{file}");
    }
    // Taken out of the repository, and ignored.
    let site = Repository::new("untracked");
    git(&site.0, &["rm", "-q", "-r", "--cached", CRATE]);
    write(&site.0, ".gitignore", "confirm-tool\n");
    git(&site.0, &["add", "-A"]);
    git(&site.0, &["commit", "-q", "-m", "two"]);
    assert_eq!(commit_of(&site.0), None);
}

/// Git was told not to look at a file.
#[test]
fn s_p3_01_30_no_commit_if_changes_are_left_out() {
    for (i, how) in ["--assume-unchanged", "--skip-worktree"].iter().enumerate() {
        let site = Repository::new(&format!("left-out-{i}"));
        let file = format!("{CRATE}/src/main.rs");
        git(&site.0, &["update-index", how, &file]);
        assert_eq!(
            commit_of(&site.0),
            None,
            "{how}: not even if it is the same"
        );
        write(&site.0, &file, "two\n");
        assert_eq!(commit_of(&site.0), None, "{how}");
    }
}

/// Then a later build would not notice another commit.
#[test]
fn s_p3_01_30_no_commit_without_the_log_of_git() {
    let site = Repository::new("log");
    let log = site.0.join(".git/logs/HEAD");
    fs::remove_file(&log).unwrap();
    assert_eq!(commit_of(&site.0), None);
    fs::create_dir(&log).unwrap();
    assert_eq!(commit_of(&site.0), None);
}

/// A copy within another repository is not that repository.
#[test]
fn s_p3_01_30_no_commit_of_a_copy() {
    let site = Repository::new("outer");
    for folder in ["ignored/copy", "docs/copy"] {
        let copy = site.0.join(folder);
        files(&copy);
        assert_eq!(commit_of(&copy), None, "{folder}");
        write(&copy, &format!("{CRATE}/src/main.rs"), "two\n");
        assert_eq!(commit_of(&copy), None, "{folder}");
    }
    // Not even one that the other repository keeps: its commit is not one of this tool.
    git(&site.0, &["checkout", "-q", "--", "."]);
    git(&site.0, &["add", "-A"]);
    git(&site.0, &["commit", "-q", "-m", "copy"]);
    assert_eq!(commit_of(&site.0), Some(site.head()));
    assert_eq!(commit_of(&site.0.join("docs/copy")), None);
    // The sources are not where they are expected.
    assert_eq!(commit_of(&site.0.join("apps")), None);
    assert_eq!(commit_of(&site.0.join("gone")), None);
}
