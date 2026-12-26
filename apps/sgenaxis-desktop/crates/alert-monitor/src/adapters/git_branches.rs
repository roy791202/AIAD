//! Task branches and the Tasks of `main`, read through git (PD-ALERT-BRANCH-SCAN-01).
//!
//! All folders of a repository share its branches, so work that was committed in any
//! of them is seen from the project folder. Nothing but `refs/alert-monitor/heads/`
//! changes.
use crate::adapters::git_guard::{
    Done, Git, GitError, BOARD, BRANCH_FORMAT, FETCH_BRANCHES, GITHUB_BRANCHES, IN_MAIN,
    LOCAL_BRANCHES, NOT_IN_MAIN, REMOTE_MAIN,
};
use crate::core::rules::branch_task::{drop_unstarted, task_of_branch, Branch, MainTask};
use crate::ports::{BranchPort, PortError};
pub use crate::ports::{BranchScan, Skipped};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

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
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ScanError::NotFetched => f.write_str("the branches on GitHub could not be fetched"),
            ScanError::NotStored(name) => write!(
                f,
                "git could not keep the branch \"{name}\" of GitHub on this computer, \
                 so it fetched none"
            ),
            ScanError::FetchTimedOut => f.write_str("GitHub did not send its branches in time"),
            ScanError::BoardUnusable => f.write_str("the board of main could not be used"),
            ScanError::NotRead => f.write_str("git could not read the branches"),
        }
    }
}

/// Fetch the branches of GitHub and read all of them. Call it after
/// [`Git::check`] has brought `origin/main` up to date; exit 6 of that is no obstacle.
pub fn scan(git: &Git) -> Result<BranchScan, ScanError> {
    let github = fetch(git)?;
    let (tasks, unusable_cards) = tasks_of_main(git)?;
    let ids: Vec<&str> = tasks
        .iter()
        .map(|t| t.id.as_str())
        .chain(unusable_cards.iter().map(String::as_str))
        .collect();
    let task_of = |name: &str| task_of_branch(name, &[], &ids).map(String::from);
    let list = |which: &str, place: &str| -> Result<Vec<Branch>, ScanError> {
        let refs = refs(git, which, place)?;
        let other = refs.into_iter().filter(|r| r.name != "main");
        let branch = |r: Ref| Branch {
            task: task_of(&r.name),
            has_commits: which == NOT_IN_MAIN,
            name: r.name,
            tip: r.tip,
            at: r.at,
        };
        Ok(other.map(branch).collect())
    };
    let mut branches = list(NOT_IN_MAIN, LOCAL_BRANCHES)?;
    for mut there in list(NOT_IN_MAIN, GITHUB_BRANCHES)? {
        let Some(name) = github.names.get(&there.name) else {
            continue;
        };
        if *name != there.name {
            there.name.clone_from(name);
            there.task = task_of(name);
        }
        match branches.iter_mut().find(|b| b.name == there.name) {
            Some(here) if here.at < there.at => *here = there,
            // Of the same second: the one that has the commits of both.
            Some(here) if here.at == there.at && here.tip != there.tip => {
                if is_ancestor(git, &here.tip, &there.tip).ok_or(ScanError::NotRead)? {
                    *here = there;
                }
            }
            Some(_) => {}
            None => branches.push(there),
        }
    }
    for idle in list(IN_MAIN, LOCAL_BRANCHES)? {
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
    let skipped = github.skipped.into_iter().map(|name| Skipped {
        task: task_of(&name),
        name,
    });
    let skipped = skipped.collect();
    Ok(BranchScan {
        tasks,
        branches,
        skipped,
        unusable_cards,
    })
}

impl BranchPort for Git {
    fn scan(&self) -> Result<BranchScan, PortError> {
        scan(self).map_err(|e| PortError::Unavailable(e.to_string()))
    }

    fn contains(&self, tip: &str, commit: &str) -> Result<Option<bool>, PortError> {
        let failed = || PortError::Unavailable(ScanError::NotRead.to_string());
        for id in [tip, commit] {
            match code(self, &["cat-file", "-e", id]) {
                Some(0) => {}
                Some(1) => return Ok(None),
                _ => return Err(failed()),
            }
        }
        is_ancestor(self, commit, tip).map(Some).ok_or_else(failed)
    }

    fn local_tip(&self, branch: &str) -> Result<Option<String>, PortError> {
        let own = refs(self, NOT_IN_MAIN, LOCAL_BRANCHES)
            .map_err(|e| PortError::Unavailable(e.to_string()))?;
        Ok(own.into_iter().find(|r| r.name == branch).map(|r| r.tip))
    }
}

fn code(git: &Git, args: &[&str]) -> Option<i32> {
    git.run(args).ok()?.code
}

/// `None` if git cannot tell.
fn is_ancestor(git: &Git, older: &str, newer: &str) -> Option<bool> {
    match code(git, &["merge-base", "--is-ancestor", older, newer])? {
        0 => Some(true),
        1 => Some(false),
        _ => None,
    }
}

/// The branches of GitHub after a fetch.
#[derive(Debug, PartialEq, Eq)]
struct Fetched {
    /// Name on this computer to name on GitHub, which may differ in case.
    names: BTreeMap<String, String>,
    skipped: BTreeSet<String>,
}

/// Windows keeps names that differ only in case in one file or folder. Git then
/// keeps the one or the other, often without an error, so what it announced is
/// compared with what is there. A ref that git 2.56 could not lock, also because of a name
/// that differs only in the case of letters beyond ASCII, is [`ScanError::NotStored`]:
/// the others are up to date then, but nothing is concluded.
fn fetch(git: &Git) -> Result<Fetched, ScanError> {
    let before = stored(git)?;
    let done = match git.run(&FETCH_BRANCHES) {
        Ok(done) => done,
        Err(GitError::TimedOut) => return Err(ScanError::FetchTimedOut),
        Err(_) => return Err(ScanError::NotFetched),
    };
    let expected = expected(before, &done)?;
    settle(&expected, &stored(git)?, &done)
}

/// Name and id of every branch of GitHub, from what was there `before` a fetch and
/// what it announced. The id is cut short, empty if git did not say it, or `!` if
/// git refused to write it.
fn expected(
    mut expected: BTreeMap<String, String>,
    done: &Done,
) -> Result<BTreeMap<String, String>, ScanError> {
    if done.code != Some(0) && !only_names_clash(done) {
        return Err(match unkept(&done.err) {
            Some(name) => ScanError::NotStored(name.into()),
            None => ScanError::NotFetched,
        });
    }
    // It removes first.
    let mut announced = Vec::new();
    for (what, name) in done.err.lines().filter_map(announcement) {
        if what.starts_with('-') {
            expected.remove(name);
        } else {
            let id = what.split_whitespace().find_map(|w| w.split_once(".."));
            let id = match id {
                Some((_, new)) => new.trim_start_matches('.'),
                // Refused: whatever is there is not what GitHub has.
                None if what.starts_with('!') => "!",
                None => "",
            };
            announced.push((name.to_string(), id.to_string()));
        }
    }
    expected.extend(announced);
    Ok(expected)
}

/// Which of the `expected` branches are `there` as GitHub has them.
fn settle(
    expected: &BTreeMap<String, String>,
    there: &BTreeMap<String, String>,
    done: &Done,
) -> Result<Fetched, ScanError> {
    let lower: Vec<(&String, String)> = expected.keys().map(|n| (n, n.to_lowercase())).collect();
    // Of the same name but for the case, or the folder of another one.
    let clashes = |name: &String, low: &String| {
        lower.iter().any(|(other, l)| {
            *other != name
                && l.strip_prefix(low)
                    .is_some_and(|r| r.is_empty() || r.starts_with('/'))
        })
    };
    let mut fetched = Fetched {
        names: BTreeMap::new(),
        skipped: BTreeSet::new(),
    };
    for (name, low) in &lower {
        let is_right = |n: &String| there[n].starts_with(&expected[*name]);
        // Only its folder may be in another case.
        let mut kept = there.keys().filter(|n| n.to_lowercase() == *low);
        match (kept.next(), kept.next()) {
            (Some(as_kept), None) if !clashes(name, low) && is_right(as_kept) => {
                fetched.names.insert(as_kept.clone(), name.to_string());
            }
            _ => {
                fetched.skipped.insert(name.to_string());
            }
        }
    }
    if done.code != Some(0) && fetched.skipped.is_empty() {
        return Err(ScanError::NotFetched);
    }
    Ok(fetched)
}

/// The flag, summary and name on this computer in a line such as
/// ` * [new branch] x -> refs/alert-monitor/heads/x`.
fn announcement(line: &str) -> Option<(&str, &str)> {
    let (what, name) = line.split_once(" -> ")?;
    let name = name.split_whitespace().next()?;
    let name = name.strip_prefix(GITHUB_BRANCHES)?.strip_prefix('/')?;
    let what = what.strip_prefix(' ')?;
    Some((what, name))
}

/// Whether a failed fetch complains about nothing but names that clash.
fn only_names_clash(done: &Done) -> bool {
    let known = [
        "error: You're on a case-insensitive filesystem",
        "error: some local refs could not be updated",
        "error: fetching ref ",
    ];
    let bad = |l: &&str| l.starts_with("error:") || l.starts_with("fatal:");
    let mut bad = done.err.lines().filter(bad).peekable();
    done.code == Some(1)
        && bad.peek().is_some()
        && bad.all(|line| known.iter().any(|k| line.starts_with(k)))
}

/// The branch git says it could not write.
fn unkept(err: &str) -> Option<&str> {
    let (_, rest) = err.split_once(&format!("cannot lock ref '{GITHUB_BRANCHES}/"))?;
    Some(rest.split_once("':")?.0)
}

/// Every branch of GitHub on this computer, with the id of its last commit.
fn stored(git: &Git) -> Result<BTreeMap<String, String>, ScanError> {
    let mut all = refs(git, NOT_IN_MAIN, GITHUB_BRANCHES)?;
    all.extend(refs(git, IN_MAIN, GITHUB_BRANCHES)?);
    Ok(all.into_iter().map(|r| (r.name, r.tip)).collect())
}

/// What git prints if it succeeds.
fn read(git: &Git, args: &[&str]) -> Result<String, ScanError> {
    match git.run(args) {
        Ok(done) if done.code == Some(0) => Ok(done.out),
        _ => Err(ScanError::NotRead),
    }
}

struct Ref {
    /// Below the place that was asked for.
    name: String,
    tip: String,
    at: Option<i64>,
}

fn refs(git: &Git, which: &str, place: &str) -> Result<Vec<Ref>, ScanError> {
    let text = read(git, &["for-each-ref", which, BRANCH_FORMAT, place])?;
    let one = |line: &str| {
        let mut parts = line.splitn(3, '|');
        let (tip, at, name) = (parts.next()?, parts.next()?, parts.next()?);
        Some(Ref {
            name: name.strip_prefix(place)?.strip_prefix('/')?.into(),
            tip: tip.into(),
            at: at.parse().ok(),
        })
    };
    let refs: Option<Vec<Ref>> = text.lines().map(one).collect();
    refs.ok_or(ScanError::NotRead)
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

/// The Tasks and what is known of the cards that cannot be used as one.
fn tasks_of_main(git: &Git) -> Result<(Vec<MainTask>, Vec<String>), ScanError> {
    let board = format!("{REMOTE_MAIN}:{BOARD}");
    let text = match git.run(&["cat-file", "blob", &board]) {
        Ok(done) if done.code == Some(0) => done.out,
        Ok(_) => return Err(ScanError::BoardUnusable),
        Err(_) => return Err(ScanError::NotRead),
    };
    let board: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|_| ScanError::BoardUnusable)?;
    let items = board.get("items").and_then(Value::as_array);
    let (mut tasks, mut unusable) = (Vec::new(), Vec::new());
    for (i, item) in items.ok_or(ScanError::BoardUnusable)?.iter().enumerate() {
        let field = |key: &str| item.get(key).and_then(Value::as_str).map(String::from);
        let level = field("level");
        if level.as_deref().is_some_and(|l| l != "Task") {
            continue;
        }
        match (level, field("id"), field("status"), field("updatedAt")) {
            (Some(_), Some(id), Some(status), Some(updated_at)) => tasks.push(MainTask {
                id,
                status,
                updated_at,
            }),
            (_, id, ..) => unusable.push(id.unwrap_or_else(|| format!("item {}", i + 1))),
        }
    }
    Ok((tasks, unusable))
}

/// What git 2.53 and 2.56 print differs, so both are kept here word for word, but for
/// shorter paths. Every rule is then tested whichever git is installed.
#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "501d0d5927d24a284ff4edcf82b7bb85b99615e6";
    const B: &str = "ba54836fc587d12d62251ccc37fe6e5f4189ed30";
    const CASE: &str = "error: You're on a case-insensitive filesystem, and the remote you are\n\
                        trying to fetch from has references that only differ in casing. It\n";

    fn refs(list: &[(&str, &str)]) -> BTreeMap<String, String> {
        let own = |(name, id): &(&str, &str)| (name.to_string(), id.to_string());
        list.iter().map(own).collect()
    }

    fn fetched(
        before: &[(&str, &str)],
        err: &str,
        code: i32,
        there: &[(&str, &str)],
    ) -> Result<(Vec<String>, Vec<String>), ScanError> {
        let done = Done {
            code: Some(code),
            out: String::new(),
            err: err.into(),
        };
        let expected = expected(refs(before), &done)?;
        let found = settle(&expected, &refs(there), &done)?;
        let used = found.names.into_values().collect();
        Ok((used, found.skipped.into_iter().collect()))
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|n| n.to_string()).collect()
    }

    /// `x` moved from A to B on GitHub, but its place here is locked. `other` moved too,
    /// and both versions write that.
    #[test]
    fn should_not_use_the_old_commit_of_a_locked_branch() {
        let before = [("other", A), ("x", A)];
        let there = [("other", B), ("x", A)];
        let v2_53 = "From ../o\n   \
            501d0d5..ba54836  other      -> refs/alert-monitor/heads/other\n   \
            501d0d5..ba54836  x          -> refs/alert-monitor/heads/x\n\
            error: fetching ref refs/alert-monitor/heads/x failed: reference already exists\n";
        let only_other = Ok((names(&["other"]), names(&["x"])));
        assert_eq!(fetched(&before, v2_53, 1, &there), only_other);
        // Not even if git did not say that anything failed.
        let lines: Vec<&str> = v2_53.lines().take(3).collect();
        assert_eq!(fetched(&before, &lines.join("\n"), 0, &there), only_other);

        let v2_56 = "error: cannot lock ref 'refs/alert-monitor/heads/x': Unable to create \
            'C:/w/.git/refs/alert-monitor/heads/x.lock': File exists.\n\n\
            Another git process seems to be running in this repository, or the lock file may \
            be stale\nFrom ../o\n   \
            501d0d5..ba54836  other      -> refs/alert-monitor/heads/other\n \
            ! 501d0d5..ba54836  x          -> refs/alert-monitor/heads/x  \
            (unable to update local ref)\n";
        let not_stored = Err(ScanError::NotStored("x".into()));
        assert_eq!(fetched(&before, v2_56, 1, &there), not_stored);
        // Its line alone is enough, also next to an error that is no obstacle.
        let lines: Vec<&str> = v2_56.lines().skip(3).collect();
        for (err, code) in [(lines.join("\n"), 0), (lines.join("\n") + "\n" + CASE, 1)] {
            assert_eq!(fetched(&before, &err, code, &there), only_other);
        }
    }

    /// The line of a new branch names no commit. Whatever lies at its place, here the
    /// branch that differed in case and could not be removed, is not what GitHub has.
    #[test]
    fn should_not_use_what_lies_at_the_place_of_a_refused_branch() {
        let gone = " - [deleted]         (none)     -> refs/alert-monitor/heads/Dup\n";
        let line = "[new branch]      dup        -> refs/alert-monitor/heads/dup";
        let refused = format!("{gone} ! {line}  (unable to update local ref)\n{CASE}");
        let before = [("Dup", A), ("other", A)];
        let found = fetched(&before, &refused, 1, &before);
        assert_eq!(found, Ok((names(&["other"]), names(&["dup"]))));
        // Not refused, it is the new one, which Windows shows under the old name.
        let taken = format!("{gone} * {line}\n");
        let there = [("Dup", B), ("other", A)];
        let found = fetched(&before, &taken, 0, &there);
        assert_eq!(found, Ok((names(&["dup", "other"]), names(&[]))));
    }
}
