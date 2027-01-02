//! PD-GIT-PAGE-BUTTONS-01: every write of the index by the App leaves it as git itself does.
//! Each operation runs on one repository, and the command of git on its twin. An entry of the
//! index is more than a mode and a blob: `skip-worktree`, `assume-unchanged`, `intent-to-add`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use eluslot_adapters::{StdGit, StdGitIndexCommit, StdGitWrite};
use eluslot_ports::{GitIndexCommitPort, GitPort, GitWriteApproval, GitWritePort};
use eluslot_spec::packet::source_sha256;

struct Repo(PathBuf);

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn folder() -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("eluslot-git-twin-{}-{number}", std::process::id()))
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// Lines that no other file of the test has, so that git sees no rename where there is none.
fn text(name: &str) -> String {
    (1..30).map(|n| format!("{name} line {n}\n")).collect()
}

impl Repo {
    fn try_git(&self, args: &[&str]) -> Result<String, String> {
        let mut command = Command::new("git");
        for who in ["AUTHOR", "COMMITTER"] {
            command.env(format!("GIT_{who}_DATE"), "2027-01-02T00:00:00Z");
        }
        let out = command.arg("-C").arg(&self.0).args(args).output().unwrap();
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        if out.status.success() {
            Ok(text(&out.stdout))
        } else {
            Err(format!("{}: {}", out.status, text(&out.stderr)))
        }
    }

    fn git(&self, args: &[&str]) -> String {
        self.try_git(args)
            .unwrap_or_else(|e| panic!("{args:?}: {e}"))
    }

    fn write(&self, rel: &str, contents: &str) {
        let path = self.0.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    fn remove(&self, rel: &str) {
        let path = self.0.join(rel);
        if path.is_dir() {
            fs::remove_dir_all(path).unwrap();
        } else {
            fs::remove_file(path).unwrap();
        }
    }

    fn twin(&self) -> Self {
        let twin = Self(folder());
        copy(&self.0, &twin.0);
        twin
    }

    fn path(&self) -> &str {
        self.0.to_str().unwrap()
    }

    /// Everything that the index says, and what git says about it.
    fn state(&self) -> String {
        let entries = self.git(&["ls-files", "-v", "--stage", "--debug"]);
        let entries = entries
            .lines()
            .filter_map(|line| match line.strip_prefix("  ") {
                Some(detail) => detail.split_once("flags: ").map(|(_, flags)| flags),
                None => Some(line),
            });
        let entries = entries.collect::<Vec<_>>().join("\n");
        let status = self.git(&["status", "--porcelain=v2", "--untracked-files=all"]);
        format!("{entries}\n{status}")
    }
}

/// Every kind of entry in one index, each with a change that is staged.
fn mixed(sparse: Option<&str>) -> Repo {
    let repo = Repo(folder());
    fs::create_dir_all(&repo.0).unwrap();
    repo.git(&["init", "-q", "-b", "main", "--template="]);
    for (key, value) in [
        ("user.name", "Test"),
        ("user.email", "test@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
        ("gc.auto", "0"),
    ] {
        repo.git(&["config", key, value]);
    }
    for rel in [
        "a.txt",
        "skip.ini",
        "assume.ini",
        "old.txt",
        "gone.txt",
        "file",
        "folder/x",
        "folder/y",
        "down",
        "up/a",
        "in/x.txt",
        "out/x.txt",
        "out/y.txt",
        "far/z.txt",
    ] {
        repo.write(rel, &text(rel));
    }
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "-q", "-m", "first"]);
    for rel in ["a.txt", "skip.ini", "assume.ini", "in/x.txt", "out/x.txt"] {
        repo.write(rel, &format!("staged\n{}", text(rel)));
    }
    repo.write("added.txt", &text("added"));
    // Renamed; one into a folder of its former name, and one out of it.
    for (from, to) in [("old.txt", "new.txt"), ("down", "down/a"), ("up/a", "up")] {
        let parent = from.split('/').next().unwrap();
        repo.remove(parent);
        repo.write(to, &text(from));
    }
    // A folder in the place of a file, and a file in that of a folder.
    for rel in ["file", "folder", "gone.txt"] {
        repo.remove(rel);
    }
    repo.write("file/a", &text("file now a folder"));
    repo.write("folder", &text("folder now a file"));
    repo.git(&["add", "-A"]);
    if let Some(kind) = sparse {
        let cone = [
            "sparse-checkout",
            "set",
            "--cone",
            kind,
            "in",
            "file",
            "down",
        ];
        repo.git(&cone);
    }
    repo.write("intent.txt", &text("intent"));
    repo.git(&["add", "-N", "intent.txt"]);
    repo.git(&["update-index", "--skip-worktree", "skip.ini"]);
    repo.git(&["update-index", "--assume-unchanged", "assume.ini"]);
    // What only this machine has; it must never get into the index by itself.
    repo.write("skip.ini", "private\n");
    repo.write("assume.ini", "private\n");
    repo.write("a.txt", &format!("staged\n{}last\n", text("a.txt")));
    repo
}

type Done = Result<(), String>;

/// The same on both: done or refused, and then the same index.
fn same(repo: &Repo, what: &str, app: impl Fn(&Repo) -> Done, git: impl Fn(&Repo) -> Done) {
    let (ours, twin) = (repo.twin(), repo.twin());
    let (app, git) = (app(&ours), git(&twin));
    assert_eq!(app.is_ok(), git.is_ok(), "{what}: {app:?} {git:?}");
    assert_eq!(ours.state(), twin.state(), "{what}");
    ours.git(&["fsck", "--strict", "--no-dangling"]);
}

fn granted() -> GitWriteApproval {
    GitWriteApproval::granted()
}

fn unstage(repo: &Repo, rel: &str) -> Done {
    let done = StdGitWrite::new().unstage_file(repo.path(), rel, granted());
    done.map_err(|e| e.to_string())
}

fn stage(repo: &Repo, rel: &str) -> Done {
    let done = StdGitWrite::new().stage_file(repo.path(), rel, granted());
    done.map_err(|e| e.to_string())
}

fn run(repo: &Repo, args: &[&str]) -> Done {
    repo.try_git(args).map(|_| ())
}

fn all_operations(sparse: Option<&str>) {
    let repo = &mixed(sparse);
    let before = repo.state();
    assert!(
        before.contains("S 100644") && before.contains("h 100644"),
        "{before}"
    );
    let folded = repo.git(&["ls-files", "--sparse"]).contains("far/\n");
    assert_eq!(folded, sparse == Some("--sparse-index"), "{before}");
    unstaging(repo);
    swaps_and_renames(repo);
    staging(repo);
    all_at_once_and_commit(repo);
}

fn unstaging(repo: &Repo) {
    for rel in [
        "a.txt",
        "skip.ini",
        "assume.ini",
        "intent.txt",
        "added.txt",
        "gone.txt",
        "in/x.txt",
        "out/x.txt",
        "out/y.txt",
        "file/a",
    ] {
        let git = |repo: &Repo| run(repo, &["--literal-pathspecs", "reset", "--", rel]);
        same(
            repo,
            &format!("unstage {rel}"),
            |repo| unstage(repo, rel),
            git,
        );
    }
}

fn swaps_and_renames(repo: &Repo) {
    let git = |args: &'static [&'static str]| move |repo: &Repo| run(repo, args);
    let app = |rel: &'static str| move |repo: &Repo| unstage(repo, rel);
    let renamed = git(&["reset", "--", "old.txt", "new.txt"]);
    same(repo, "renamed", app("new.txt"), renamed);
    same(
        repo,
        "renamed into",
        app("down/a"),
        git(&["reset", "--", "down"]),
    );
    same(
        repo,
        "renamed out of",
        app("up"),
        git(&["reset", "--", "up"]),
    );
    // Only the new file goes; what was in the folder stays removed.
    same(
        repo,
        "file for a folder",
        app("folder"),
        git(&["rm", "-q", "--cached", "folder"]),
    );
    let both = |repo: &Repo| unstage(repo, "folder").and_then(|()| unstage(repo, "folder/x"));
    let twin = |repo: &Repo| {
        run(repo, &["rm", "-q", "--cached", "folder"])?;
        run(repo, &["reset", "--", "folder/x"])
    };
    same(
        repo,
        "file for a folder, then one of the folder",
        both,
        twin,
    );
    let both = |repo: &Repo| unstage(repo, "file/a").and_then(|()| unstage(repo, "file"));
    same(
        repo,
        "folder for a file",
        both,
        git(&["reset", "--", "file"]),
    );
    // Both cannot be there, so these are refused and nothing changes.
    for rel in ["file", "folder/x"] {
        same(repo, rel, app(rel), |_: &Repo| Err("refused".into()));
    }
    // The removed file alone is staged; its folder is in the worktree.
    let only_worktree = repo.twin();
    only_worktree.git(&["reset", "-q", "--", "file", "a.txt"]);
    let twin = git(&["update-index", "--remove", "file"]);
    same(
        &only_worktree,
        "stage file",
        |repo| stage(repo, "file"),
        twin,
    );
}

fn staging(repo: &Repo) {
    for rel in [
        "a.txt",
        "skip.ini",
        "assume.ini",
        "intent.txt",
        "in/x.txt",
        "out/x.txt",
        "file/a",
    ] {
        let git = |repo: &Repo| run(repo, &["--literal-pathspecs", "add", "--", rel]);
        same(repo, &format!("stage {rel}"), |repo| stage(repo, rel), git);
    }
    let patch = StdGit::new().diff(repo.path(), Some("a.txt")).unwrap();
    assert!(patch.contains("+last"), "{patch}");
    let hunk = |repo: &Repo| {
        let entry = StdGit::new()
            .index_entry(repo.path(), "a.txt")
            .unwrap()
            .unwrap();
        let digest = source_sha256(&fs::read(repo.0.join("a.txt")).unwrap());
        let write = StdGitWrite::new();
        let done = write.stage_hunk(repo.path(), "a.txt", &patch, &digest, &entry, granted());
        done.map_err(|e| e.to_string())
    };
    let git = |repo: &Repo| {
        // Outside the worktree, where it would be a new file.
        let file = repo.0.join(".git/patch");
        fs::write(&file, &patch).unwrap();
        run(repo, &["apply", "--cached", file.to_str().unwrap()])
    };
    same(repo, "stage a hunk", hunk, git);
}

fn all_at_once_and_commit(repo: &Repo) {
    let write = StdGitWrite::new();
    let app = |repo: &Repo| write.stage_all(repo.path(), granted());
    let app_all = |repo: &Repo| app(repo).map_err(|e| e.to_string());
    same(repo, "stage all", app_all, |repo| {
        run(repo, &["add", "--", "."])
    });
    let app = |repo: &Repo| write.unstage_all(repo.path(), granted());
    let app_all = |repo: &Repo| app(repo).map_err(|e| e.to_string());
    same(repo, "unstage all", app_all, |repo| {
        run(repo, &["reset", "--", "."])
    });
    let commit = |repo: &Repo| {
        let port = StdGitIndexCommit::new();
        let facts = port
            .inspect_index(repo.path())
            .map_err(|e| format!("{e:?}"))?;
        let done = port.commit_index(repo.path(), "second", &facts.fingerprint, granted());
        done.map(|_| ()).map_err(|e| format!("{e:?}"))
    };
    same(repo, "commit", commit, |repo| {
        run(repo, &["commit", "-q", "-m", "second"])
    });
}

#[test]
fn every_write_of_the_index_leaves_it_as_git_does() {
    all_operations(None);
}

#[test]
fn every_write_of_the_index_leaves_it_as_git_does_with_a_sparse_checkout() {
    all_operations(Some("--no-sparse-index"));
}

#[test]
fn every_write_of_the_index_leaves_it_as_git_does_with_a_sparse_index() {
    all_operations(Some("--sparse-index"));
}

/// The private text of a file that git was told to leave alone stays out of the index.
#[test]
fn a_file_to_leave_alone_stays_so_after_it_is_unstaged() {
    let repo = mixed(None);
    unstage(&repo, "skip.ini").unwrap();
    let write = StdGitWrite::new();
    write.stage_all(repo.path(), granted()).unwrap();
    assert_eq!(repo.git(&["show", ":skip.ini"]), text("skip.ini"));
    assert!(repo.git(&["ls-files", "-v", "skip.ini"]).starts_with("S "));
}

#[test]
fn a_resolved_conflict_leaves_the_other_entries() {
    let repo = mixed(None);
    repo.git(&["commit", "-q", "-m", "second"]);
    repo.git(&["reset", "-q", "intent.txt"]);
    repo.write("a.txt", &format!("staged\n{}", text("a.txt")));
    repo.git(&["switch", "-q", "-c", "other"]);
    repo.write("a.txt", "theirs\n");
    repo.git(&["commit", "-q", "-m", "theirs", "a.txt"]);
    repo.git(&["switch", "-q", "main"]);
    repo.write("a.txt", "ours\n");
    repo.git(&["commit", "-q", "-m", "ours", "a.txt"]);
    assert!(repo.try_git(&["merge", "-q", "other"]).is_err());
    repo.write("a.txt", "both\n");
    let app = |repo: &Repo| {
        let done = StdGitWrite::new().conflict_save(repo.path(), "a.txt", granted());
        done.map_err(|e| e.to_string())
    };
    same(&repo, "conflict", app, |repo| {
        run(repo, &["add", "--", "a.txt"])
    });
}
