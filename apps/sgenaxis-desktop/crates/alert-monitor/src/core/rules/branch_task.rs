//! Which Task a branch belongs to (PD-ALERT-BRANCH-SCAN-01).

/// A Task as the board of `main` has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MainTask {
    pub id: String,
    pub status: String,
    /// As written on the board.
    pub updated_at: String,
}

/// A branch, on this computer or on GitHub. One of the same name on both is listed
/// once, as the newer of the two.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Branch {
    /// Without `refs/heads/`.
    pub name: String,
    /// Id of the last commit.
    pub tip: String,
    /// Epoch seconds of the last commit or, without commits of its own, of when the
    /// branch last moved. `None` if git does not know.
    pub at: Option<i64>,
    /// Whether it has commits that `main` does not have.
    pub has_commits: bool,
    /// The Task its name alone points to.
    pub task: Option<String>,
}

/// Title of a pull request of the branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PullTitle<'a> {
    pub title: &'a str,
    pub open: bool,
}

/// The Task of a branch, from its name or else from the titles of its open pull
/// requests. `None` unless exactly one Task is meant and name and titles agree.
pub fn task_of_branch<'a>(
    branch: &str,
    pulls: &[PullTitle<'_>],
    task_ids: &[&'a str],
) -> Option<&'a str> {
    let mut named = ids_in(branch, task_ids);
    for pull in pulls.iter().filter(|p| p.open) {
        for id in ids_in(pull.title, task_ids) {
            if !named.contains(&id) {
                named.push(id);
            }
        }
    }
    match named[..] {
        [only] => Some(only),
        _ => None,
    }
}

/// The different ids that `text` names, in any case. An id counts only between
/// characters that are no ASCII letters or digits, and not inside a longer id.
fn ids_in<'a>(text: &str, task_ids: &[&'a str]) -> Vec<&'a str> {
    let text = text.to_ascii_lowercase();
    let is_free = |c: Option<u8>| !c.is_some_and(|c| c.is_ascii_alphanumeric());
    let mut found: Vec<(usize, usize, &str)> = Vec::new();
    for id in task_ids.iter().copied().filter(|id| !id.is_empty()) {
        let wanted = id.to_ascii_lowercase();
        // Every place, overlapping ones too.
        for (from, _) in text.char_indices() {
            let to = from + wanted.len();
            let before = from.checked_sub(1).map(|i| text.as_bytes()[i]);
            if text[from..].starts_with(&wanted)
                && is_free(before)
                && is_free(text.as_bytes().get(to).copied())
            {
                found.push((from, to, id));
            }
        }
    }
    let mut ids = Vec::new();
    for &(from, to, id) in &found {
        let in_longer = found
            .iter()
            .any(|&(f, t, _)| f <= from && to <= t && t - f > to - from);
        if !in_longer && !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids
}

/// A branch without commits says something only while its Task has no pull request
/// and no other branch with commits.
pub fn drop_unstarted(branches: &mut Vec<Branch>, has_pull: impl Fn(&str) -> bool) {
    let started: Vec<String> = branches
        .iter()
        .filter(|b| b.has_commits)
        .filter_map(|b| b.task.clone())
        .collect();
    branches.retain(|b| {
        let superseded = |task: &String| started.contains(task) || has_pull(task);
        b.has_commits || !b.task.as_ref().is_some_and(superseded)
    });
}
