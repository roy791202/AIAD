//! Only repositories in a temporary folder, with the real adapters.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use eluslot_adapters::{StdGit, StdGitWrite};
use eluslot_ports::{GitWriteApproval, GitWritePort};

use super::*;

struct Repo(PathBuf);

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Repo {
    /// With this committed `a.txt`.
    fn new(contents: &str) -> Self {
        let name = format!("eluslot-git-diff-{}", uuid::Uuid::new_v4());
        let repo = Self(std::env::temp_dir().join(name));
        fs::create_dir_all(&repo.0).unwrap();
        repo.git(&["init", "-q", "-b", "main"]);
        for (key, value) in [
            ("user.name", "Test"),
            ("user.email", "test@example.invalid"),
            ("commit.gpgsign", "false"),
            ("core.autocrlf", "false"),
        ] {
            repo.git(&["config", key, value]);
        }
        repo.write(contents);
        repo.git(&["add", "-A"]);
        repo.git(&["commit", "-q", "-m", "x"]);
        repo
    }

    fn git(&self, args: &[&str]) -> String {
        let mut command = Command::new("git");
        let out = command.arg("-C").arg(&self.0).args(args).output().unwrap();
        assert!(out.status.success(), "{args:?} {out:?}");
        String::from_utf8(out.stdout).unwrap()
    }

    fn write(&self, contents: impl AsRef<[u8]>) {
        fs::write(self.0.join("a.txt"), contents).unwrap();
    }

    fn diff(&self, path: Option<&str>) -> GitDiffDto {
        let repo = self.0.to_str().unwrap().to_string();
        worktree_diff(&StdGit::new(), repo, path.map(str::to_string)).unwrap()
    }

    /// Stages this hunk of what was shown.
    fn stage(&self, shown: &GitDiffDto, hunk: usize) -> Result<(), String> {
        let repo = self.0.to_str().unwrap();
        let done = StdGitWrite::new().stage_hunk(
            repo,
            "a.txt",
            &shown.hunks[hunk].patch,
            shown.content_hash.as_deref().unwrap(),
            shown.index_entry.as_deref().unwrap(),
            GitWriteApproval::granted(),
        );
        done.map_err(|e| e.to_string())
    }

    fn index(&self) -> String {
        self.git(&["show", ":a.txt"])
    }
}

/// The same lines many times, so that a wrong place would fit too.
const LINES: usize = 60;
fn text(changes: &[(usize, &str)]) -> String {
    (0..LINES)
        .map(|n| match changes.iter().find(|(at, _)| *at == n) {
            Some((_, new)) => new.to_string(),
            None => format!("same {}\n", n % 10),
        })
        .collect()
}

#[test]
fn every_hunk_alone_goes_to_its_own_place() {
    for changes in [
        [(3, "a\nb\nc\n"), (25, "same\nnew\n"), (50, "")],
        [(0, ""), (20, ""), (59, "last")],
        // Ten lines more, so that the next hunks fit at their shown place too.
        [
            (3, "a\nb\nc\nd\ne\nf\ng\nh\ni\nj\nk\n"),
            (25, "x\n"),
            (40, "y\n"),
        ],
        [
            (0, "first\nsame\n"),
            (30, "x\n"),
            (59, "same\nsame\nsame\n"),
        ],
    ] {
        let repo = Repo::new(&text(&[]));
        repo.write(text(&changes));
        let shown = repo.diff(Some("a.txt"));
        assert_eq!(shown.hunks.len(), 3);
        let parts: String = shown.hunks.iter().map(|hunk| hunk.text.as_str()).collect();
        assert!(shown.diff_text.ends_with(&parts));
        for (hunk, change) in changes.into_iter().enumerate() {
            repo.stage(&shown, hunk).unwrap();
            assert_eq!(repo.index(), text(&[change]), "{change:?}");
            repo.git(&["reset", "-q"]);
        }
        // One after another, each from the diff of that moment, the last one first.
        for left in (0..3).rev() {
            let shown = repo.diff(Some("a.txt"));
            assert_eq!(shown.hunks.len(), left + 1);
            repo.stage(&shown, left).unwrap();
        }
        assert!(repo.diff(Some("a.txt")).hunks.is_empty());
        assert_eq!(repo.index(), text(&changes));
        assert_eq!(repo.git(&["log", "--oneline"]).lines().count(), 1);
    }
}

#[test]
fn lines_without_context_and_a_missing_last_newline_are_staged() {
    for (before, after) in [
        ("a\n", ""),
        ("", "a\n"),
        ("a", "b"),
        ("a\n", "a"),
        ("a", "a\n"),
    ] {
        let repo = Repo::new(before);
        repo.git(&["config", "diff.context", "0"]);
        repo.write(after);
        let shown = repo.diff(Some("a.txt"));
        assert_eq!(shown.hunks.len(), 1, "{before:?}");
        repo.stage(&shown, 0).unwrap();
        assert_eq!(repo.index(), after, "{before:?}");
    }
}

#[test]
fn a_change_since_the_diff_was_shown_is_refused() {
    let repo = Repo::new("1\n");
    repo.write("2\n");
    let shown = repo.diff(Some("a.txt"));
    repo.write("2\n3\n");
    let error = repo.stage(&shown, 0).unwrap_err();
    assert!(error.contains("檔案在顯示之後已變更"), "{error}");
    assert_eq!(repo.index(), "1\n");
}

#[test]
fn what_cannot_be_staged_by_hunks_has_none() {
    let repo = Repo::new("1\n");
    repo.write(b"a\0b");
    assert!(repo.diff(Some("a.txt")).hunks.is_empty());
    fs::remove_file(repo.0.join("a.txt")).unwrap();
    let gone = repo.diff(Some("a.txt"));
    assert!(gone.diff_text.contains("-1") && gone.hunks.is_empty() && gone.content_hash.is_none());
    repo.write("2\n");
    let all = repo.diff(None);
    assert!(all.diff_text.contains("+2") && all.hunks.is_empty() && all.content_hash.is_none());
}

#[test]
fn a_change_of_the_index_since_the_diff_was_shown_is_refused() {
    // Ten lines more before it, so that the hunk fits where it was shown and is wrong there.
    let repo = Repo::new(&text(&[]));
    repo.write(text(&[(40, "new\n")]));
    let shown = repo.diff(Some("a.txt"));
    let other = text(&[(3, "a\nb\nc\nd\ne\nf\ng\nh\ni\nj\nk\n")]);
    repo.write(&other);
    repo.git(&["add", "a.txt"]);
    repo.write(text(&[(40, "new\n")]));
    let error = repo.stage(&shown, 0).unwrap_err();
    assert!(error.contains("暫存區在顯示之後已變更"), "{error}");
    assert_eq!(repo.index(), other);
}

#[test]
fn hunks_are_the_same_with_every_setting_of_the_user() {
    let plain = Repo::new(&text(&[]));
    let changed = text(&[(3, "a\n\n"), (8, "b\n"), (30, ""), (59, "last")]);
    plain.write(&changed);
    let expected = plain.diff(Some("a.txt"));
    assert_eq!(expected.hunks.len(), 3);
    for (key, value) in [
        ("diff.context", "0"),
        ("diff.context", "20"),
        ("diff.interHunkContext", "40"),
        ("diff.suppressBlankEmpty", "true"),
    ] {
        let repo = Repo::new(&text(&[]));
        repo.git(&["config", key, value]);
        repo.write(&changed);
        for left in (0..3).rev() {
            let shown = repo.diff(Some("a.txt"));
            if left == 2 {
                assert_eq!(shown.diff_text, expected.diff_text, "{key}={value}");
            }
            repo.stage(&shown, left).unwrap();
        }
        assert_eq!(repo.index(), changed, "{key}={value}");
    }
}
