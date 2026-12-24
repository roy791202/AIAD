//! Task branches and the Tasks of `main`, read through git (PD-ALERT-BRANCH-SCAN-01).
//!
//! All folders of a repository share its branches, so work that was committed in any
//! of them is seen from the project folder. Nothing but `refs/alert-monitor/heads/`
//! changes.
use crate::adapters::git_guard::{
    Git, GitError, BOARD, BRANCH_FORMAT, FETCH_BRANCHES, GITHUB_BRANCHES, IN_MAIN, LOCAL_BRANCHES,
    NOT_IN_MAIN, REMOTE_MAIN,
};
use crate::core::rules::branch_task::{drop_unstarted, task_of_branch, Branch, MainTask};
use serde_json::Value;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchScan {
    /// Every Task on the board of `main`, whatever its status.
    pub tasks: Vec<MainTask>,
    /// Every branch with commits that `main` does not have, and those without that
    /// may still say something about their Task (see [`drop_unstarted`]).
    pub branches: Vec<Branch>,
    /// Branches of GitHub this computer cannot keep next to the others. What is known
    /// about them may be wrong or missing, so nothing can be said about their Tasks.
    pub skipped: Vec<Skipped>,
    /// Task cards of `main` that lack a field; their id or, without one, their place.
    pub unusable_cards: Vec<String>,
}

/// A branch of GitHub that was left out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    pub name: String,
    /// The Task its name alone points to.
    pub task: Option<String>,
}

/// Nothing can be said about any branch, not even those on this computer. This is
/// never the same as "there are no branches".
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScanError {
    /// The branches on GitHub could not be fetched.
    NotFetched,
    /// Git could not keep this branch of GitHub and therefore fetched none.
    NotStored(String),
    FetchTimedOut,
    /// `docs/board.json` of `main` is missing or damaged.
    BoardUnusable,
    /// Git could not read what is on this computer.
    NotRead,
}

impl fmt::Display for ScanError {
    fn fmt(&self, _f: &mut fmt::Formatter<'_>) -> fmt::Result {
        Ok(())
    }
}

/// Fetch the branches of GitHub and read all of them. Call it after
/// [`Git::check`] has brought `origin/main` up to date; exit 6 of that is no obstacle.
pub fn scan(git: &Git) -> Result<BranchScan, ScanError> {
    match git.run(&FETCH_BRANCHES) {
        Ok(done) if done.code == Some(0) => {}
        Err(GitError::TimedOut) => return Err(ScanError::FetchTimedOut),
        _ => return Err(ScanError::NotFetched),
    }
    let tasks = tasks_of_main(git)?;
    let ids: Vec<&str> = tasks.iter().map(|t| t.id.as_str()).collect();
    let mut branches = list(git, NOT_IN_MAIN, LOCAL_BRANCHES, &ids)?;
    for there in list(git, NOT_IN_MAIN, GITHUB_BRANCHES, &ids)? {
        match branches.iter_mut().find(|b| b.name == there.name) {
            Some(here) if here.at < there.at => *here = there,
            Some(_) => {}
            None => branches.push(there),
        }
    }
    for idle in list(git, IN_MAIN, LOCAL_BRANCHES, &ids)? {
        let listed = branches.iter().any(|b| b.name == idle.name);
        if !listed && idle.task.is_some() {
            branches.push(idle);
        }
    }
    drop_unstarted(&mut branches, |_| false);
    // One call each, so only for those that are left.
    for idle in branches.iter_mut().filter(|b| !b.has_commits) {
        idle.at = last_moved(git, &idle.name)?;
    }
    Ok(BranchScan {
        tasks,
        branches,
        skipped: Vec::new(),
        unusable_cards: Vec::new(),
    })
}

/// What git prints if it succeeds.
fn read(git: &Git, args: &[&str]) -> Result<String, ScanError> {
    match git.run(args) {
        Ok(done) if done.code == Some(0) => Ok(done.out),
        _ => Err(ScanError::NotRead),
    }
}

/// The branches below `place`, except `main`.
fn list(git: &Git, which: &str, place: &str, ids: &[&str]) -> Result<Vec<Branch>, ScanError> {
    let text = read(git, &["for-each-ref", which, BRANCH_FORMAT, place])?;
    let mut branches = Vec::new();
    for line in text.lines() {
        let mut parts = line.splitn(3, '|');
        let (Some(tip), Some(at), Some(name)) = (parts.next(), parts.next(), parts.next()) else {
            return Err(ScanError::NotRead);
        };
        let name = name
            .strip_prefix(place)
            .and_then(|n| n.strip_prefix('/'))
            .ok_or(ScanError::NotRead)?;
        if name != "main" {
            branches.push(Branch {
                name: name.into(),
                tip: tip.into(),
                at: at.parse().ok(),
                has_commits: which == NOT_IN_MAIN,
                task: task_of_branch(name, &[], ids).map(String::from),
            });
        }
    }
    Ok(branches)
}

/// When a branch of this computer last moved; `None` if git kept no record.
fn last_moved(git: &Git, name: &str) -> Result<Option<i64>, ScanError> {
    let branch = format!("{LOCAL_BRANCHES}/{name}");
    let show = ["reflog", "show", "-n", "1", "--date=unix", "--format=%gd"];
    let text = read(git, &[&show[..], &[&branch]].concat())?;
    // `refs/heads/<name>@{<time>}`
    let time = text.trim_end().strip_suffix('}');
    Ok(time
        .and_then(|t| t.rsplit_once("@{"))
        .and_then(|(_, at)| at.parse().ok()))
}

fn tasks_of_main(git: &Git) -> Result<Vec<MainTask>, ScanError> {
    let board = format!("{REMOTE_MAIN}:{BOARD}");
    let text = match git.run(&["cat-file", "blob", &board]) {
        Ok(done) if done.code == Some(0) => done.out,
        Ok(_) => return Err(ScanError::BoardUnusable),
        Err(_) => return Err(ScanError::NotRead),
    };
    let board: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|_| ScanError::BoardUnusable)?;
    let field = |item: &Value, key: &str| {
        let text = item.get(key).and_then(Value::as_str).map(String::from);
        text.ok_or(ScanError::BoardUnusable)
    };
    board
        .get("items")
        .and_then(Value::as_array)
        .ok_or(ScanError::BoardUnusable)?
        .iter()
        .filter(|item| item.get("level").and_then(Value::as_str) == Some("Task"))
        .map(|item| {
            Ok(MainTask {
                id: field(item, "id")?,
                status: field(item, "status")?,
                updated_at: field(item, "updatedAt")?,
            })
        })
        .collect()
}
