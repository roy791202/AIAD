//! Git folders and files for the tests (PD-ALERT-BOARD-GUARD-01). Everything stays on this
//! disk, with a made-up author and without the git settings of whoever runs them.
#![allow(dead_code)] // Not every test file needs all of it.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Once, OnceLock};

/// Hide the user's own git settings from the program under test as well. Its git
/// still reads those of the git installation; the program ignores `GIT_*`.
pub fn isolate() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let nowhere = std::env::temp_dir().join("alert-monitor-no-such-home");
        for key in ["HOME", "XDG_CONFIG_HOME"] {
            std::env::set_var(key, &nowhere);
        }
    });
}

/// Git as the Owner or somebody else would use it. Returns whether it succeeded.
pub fn try_git(dir: &Path, args: &[&str]) -> (bool, String) {
    isolate();
    let mut cmd = Command::new("git");
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            cmd.env_remove(key);
        }
    }
    let done = cmd
        .envs([
            ("GIT_CONFIG_NOSYSTEM", "1"),
            ("GIT_AUTHOR_NAME", "Test"),
            ("GIT_AUTHOR_EMAIL", "test@example.invalid"),
            ("GIT_COMMITTER_NAME", "Test"),
            ("GIT_COMMITTER_EMAIL", "test@example.invalid"),
            ("GIT_EDITOR", "true"),
        ])
        .args(["-c", "init.defaultBranch=main", "-C"])
        .arg(dir)
        .args(args)
        .output()
        .expect("git");
    let text = [done.stdout, done.stderr].concat();
    (
        done.status.success(),
        String::from_utf8_lossy(&text).trim().to_string(),
    )
}

pub fn git(dir: &Path, args: &[&str]) -> String {
    let (ok, text) = try_git(dir, args);
    assert!(ok, "git {args:?}: {text}");
    text
}

/// The memory of a monitor that is on and has marked nothing yet, as `enable` makes it
/// (PD-ALERT-MARKS-01).
pub fn empty_marks(path: &Path) {
    let empty =
        r#"{"version":1,"pending":[],"written":[],"redStarts":[],"events":[],"fixCards":[]}"#;
    fs::write(path, empty).unwrap();
}

/// Every folder (`None`) and file below a folder, by relative path.
type Tree = Vec<(PathBuf, Option<Vec<u8>>)>;

fn read_tree(dir: &Path, below: &Path, out: &mut Tree) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = below.join(path.file_name().unwrap());
        if path.is_dir() {
            out.push((name.clone(), None));
            read_tree(&path, &name, out);
        } else {
            out.push((name, Some(fs::read(&path).unwrap())));
        }
    }
}

/// Make `root` a git folder that `tick` accepts: `main` is checked out and its one
/// commit, which has a board, is on `origin`. `origin` lies inside `.git`, so it
/// goes away with the folder. No board is left in the folder; the test writes it.
///
/// Git makes it once per test program; every further folder gets a copy.
pub fn plain_main(root: &Path) {
    static GIT_FOLDER: OnceLock<Tree> = OnceLock::new();
    let tree = GIT_FOLDER.get_or_init(|| {
        let made = root.join("tools/made-here");
        fs::create_dir_all(made.join("docs")).unwrap();
        git(&made, &["init", "-q"]);
        git(&made, &["init", "-q", "--bare", ".git/origin.git"]);
        fs::write(made.join("docs/board.json"), r#"{"items":[]}"#).unwrap();
        git(&made, &["add", "docs/board.json"]);
        git(&made, &["commit", "-q", "-m", "board"]);
        git(&made, &["remote", "add", "origin", "./.git/origin.git"]);
        git(&made, &["push", "-q", "origin", "main"]);
        let mut tree = Tree::new();
        read_tree(&made.join(".git"), Path::new(".git"), &mut tree);
        fs::remove_dir_all(made).unwrap();
        tree
    });
    fs::create_dir(root.join(".git")).unwrap();
    for (name, bytes) in tree {
        match bytes {
            None => fs::create_dir(root.join(name)).unwrap(),
            Some(bytes) => fs::write(root.join(name), bytes).unwrap(),
        }
    }
}
