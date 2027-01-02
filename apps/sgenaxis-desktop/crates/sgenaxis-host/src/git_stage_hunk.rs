//! Gated index stage-hunk (`git apply --cached` from stdin).
//! Never commit / push / `git add -A` / `git add -- .` / `reset --hard` /
//! `--force`. Distinct from stage-file and conflict-save.
//! In-progress merge/rebase/cherry-pick/revert fails honestly.
//! Empty / truncated / binary / rename patches fail honestly.
//! A file or an index that changed since the hunk was shown refuses with no mutation,
//! and so does a hunk that is staged already.

use eluslot_ports::{GitWriteApproval, GitWritePort};

/// One hunk of the diff of one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffHunk {
    /// As git shows it.
    pub text: String,
    /// A patch with only this hunk, for an index that has none of the others.
    pub patch: String,
}

/// The hunks of a `git diff` of one file that can be staged one by one.
pub fn single_hunks(diff: &str) -> Vec<DiffHunk> {
    let mut names = String::new();
    let mut hunks: Vec<DiffHunk> = Vec::new();
    for line in diff.split_inclusive('\n') {
        if line.starts_with("@@ ") {
            let Some(header) = alone(line) else {
                return Vec::new();
            };
            hunks.push(DiffHunk {
                text: line.to_string(),
                patch: format!("{names}{header}"),
            });
        } else if let Some(hunk) = hunks.last_mut() {
            hunk.text.push_str(line);
            hunk.patch.push_str(line);
        } else if line.starts_with("new file mode") || line.starts_with("deleted file mode") {
            return Vec::new();
        } else if ["diff --git ", "--- ", "+++ "]
            .iter()
            .any(|start| line.starts_with(start))
        {
            names.push_str(line);
        }
        // A changed mode is not part of any hunk.
    }
    hunks
}

/// The header of a hunk, with the place in the new file it has without the other hunks.
/// Git looks for the lines there first, and the same lines can be in other places too.
fn alone(header: &str) -> Option<String> {
    let (old, rest) = header.strip_prefix("@@ -")?.split_once(" +")?;
    let (new, rest) = rest.split_once(' ')?;
    let (start, old_count) = old.split_once(',').unwrap_or((old, "1"));
    let (_, new_count) = new.split_once(',').unwrap_or((new, "1"));
    let start: usize = start.parse().ok()?;
    // Without lines on one side, its number is that of the line before.
    let place = match (old_count, new_count) {
        ("0", _) => start + 1,
        (_, "0") => start.checked_sub(1)?,
        _ => start,
    };
    Some(format!("@@ -{old} +{place},{new_count} {rest}"))
}

/// Result of a gated stage-hunk (mirrors desktop `GitWriteResultDto`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitStageHunkResult {
    pub ok: bool,
    pub op: String,
    pub message: String,
    pub local_preserved: bool,
}

impl GitStageHunkResult {
    fn refuse(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            op: "stage-hunk".into(),
            message: message.into(),
            local_preserved: true,
        }
    }

    fn ok() -> Self {
        Self {
            ok: true,
            op: "stage-hunk".into(),
            message: "stage-hunk ok".into(),
            local_preserved: true,
        }
    }
}

/// Soft-gated stage-hunk: unapproved never mutates.
pub fn perform_git_stage_hunk(
    write: &dyn GitWritePort,
    repo: &str,
    path: &str,
    patch: &str,
    content_hash: &str,
    index_entry: &str,
    approved: bool,
) -> GitStageHunkResult {
    if !approved {
        return GitStageHunkResult::refuse("approval denied; no mutation");
    }
    match write.stage_hunk(
        repo,
        path,
        patch,
        content_hash,
        index_entry,
        GitWriteApproval::granted(),
    ) {
        Ok(()) => GitStageHunkResult::ok(),
        Err(e) => GitStageHunkResult::refuse(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eluslot_adapters::FakeGitWrite;

    const ENTRY: &str = "100644 1";
    const TEXT_HUNK: &str =
        "diff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n@@ -1 +1 @@\n-old\n+new\n";

    #[test]
    fn an_approved_hunk_is_staged_once() {
        let w = FakeGitWrite::new();
        let ok = perform_git_stage_hunk(&w, "/r", "a.txt", TEXT_HUNK, "abc", ENTRY, true);
        assert!(ok.ok);
        assert_eq!(ok.op, "stage-hunk");
        let rec = w.last_stage_hunk("/r").expect("recorded");
        assert_eq!(rec.0, "a.txt");
        assert_eq!(w.local_commit_count("/r"), 0);
        assert_eq!(w.push_count("/r"), 0);
        let again = perform_git_stage_hunk(&w, "/r", "a.txt", TEXT_HUNK, "abc", ENTRY, true);
        assert!(!again.ok, "nothing was staged this time");
        assert!(again.message.contains("已經在暫存區"), "{}", again.message);
        assert_eq!(w.local_commit_count("/r"), 0);
    }

    #[test]
    fn a_hunk_alone_has_the_place_it_has_without_the_others() {
        let names = "diff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n";
        for (shown, alone) in [
            ("-3,2 +13,3", "-3,2 +3,3"),
            ("-3 +13", "-3 +3,1"),
            ("-5,0 +19,2", "-5,0 +6,2"),
            ("-7,2 +3,0", "-7,2 +6,0"),
        ] {
            let found = single_hunks(&format!("{names}@@ {shown} @@ name\n-a\n"));
            assert_eq!(found[0].text, format!("@@ {shown} @@ name\n-a\n"));
            let expected = format!("{names}@@ {alone} @@ name\n-a\n");
            assert_eq!(found[0].patch, expected);
        }
        for mode in ["new", "deleted"] {
            let diff = format!("{names}{mode} file mode 100644\n@@ -0,0 +1 @@\n+a\n");
            assert!(single_hunks(&diff).is_empty(), "{mode}");
        }
    }

    #[test]
    fn unapproved_refuses_without_mutation() {
        let w = FakeGitWrite::new();
        let denied = perform_git_stage_hunk(&w, "/r", "a.txt", TEXT_HUNK, "abc", ENTRY, false);
        assert!(!denied.ok);
        assert!(w.last_stage_hunk("/r").is_none());
    }

    #[test]
    fn invalid_paths_and_patches_refuse_without_mutation() {
        let w = FakeGitWrite::new();
        for path in ["", "../x", "a/../b", "-d/../x", "."] {
            let failed = perform_git_stage_hunk(&w, "/r", path, TEXT_HUNK, "abc", ENTRY, true);
            assert!(!failed.ok, "{path}");
            assert!(w.last_stage_hunk("/r").is_none(), "{path}");
        }
        let empty_patch = perform_git_stage_hunk(&w, "/r", "a.txt", "", "abc", ENTRY, true);
        assert!(!empty_patch.ok);
        let binary = perform_git_stage_hunk(
            &w,
            "/r",
            "a.txt",
            "GIT binary patch\nliteral 1\n",
            "abc",
            ENTRY,
            true,
        );
        assert!(!binary.ok);
        assert!(binary.message.contains("binary"), "{}", binary.message);
        assert!(w.last_stage_hunk("/r").is_none());
    }

    #[test]
    fn in_progress_conflict_fails_honestly() {
        let w = FakeGitWrite::new();
        w.set_conflict_in_progress("/r", "Merge", &["src/a.rs"]);
        let failed = perform_git_stage_hunk(&w, "/r", "src/a.rs", TEXT_HUNK, "abc", ENTRY, true);
        assert!(!failed.ok);
        assert!(failed.message.contains("OPERATION_IN_PROGRESS"));
        assert!(w.last_stage_hunk("/r").is_none());
        assert_eq!(w.remaining_conflict_files("/r").len(), 1);
    }
}
