//! What is read from the platform. `None` is always "cannot be told": what was printed is
//! foreign text, which is compared and never repeated.
use crate::commands::{is_allowed, read};
use crate::text::{is_commit, is_plain_path, is_repository, parsed, time_of};
use eluslot_authority::adapters::github::content::content_of;
use eluslot_authority::adapters::seam::{CommandRunner, Secret};
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

const PAGE: usize = 100;
/// The platform lists no more runs, changed files and the like than it says elsewhere; a
/// list that is longer than this counts as not read.
const MOST_PAGES: usize = 30;
/// Each of them is looked at on its own.
const MOST_COMMITS: u64 = 300;
/// The platform lists no more changed files than this, so there may be others.
const MOST_FILES: usize = 3000;
const MOST_BYTES: usize = 1024 * 1024;

pub(crate) struct Platform<'a> {
    pub(crate) runner: &'a dyn CommandRunner,
    pub(crate) secret: Secret,
    pub(crate) repository: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Pull {
    pub(crate) head: String,
    pub(crate) base: String,
    pub(crate) is_open: bool,
    changed_files: u64,
}

/// One run of a workflow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Run {
    pub(crate) id: u64,
    pub(crate) workflow: String,
    /// Where the branch is, and its name.
    from: Option<(String, String)>,
    number: u64,
    pub(crate) attempt: u64,
    started_at: String,
    pub(crate) is_completed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Job {
    Succeeded,
    NotSucceeded,
    Running,
}

/// What is at a path, without the folders. The mode tells a link from a file.
pub(crate) struct Tree {
    pub(crate) files: BTreeMap<String, (String, String)>,
    pub(crate) folders: BTreeSet<String>,
}

impl Platform<'_> {
    fn get(&self, path: &str) -> Option<Value> {
        let path = format!("repos/{}/{path}", self.repository);
        let (program, args) = ("gh", read(&path));
        let args = args.as_slice();
        if !is_allowed(program, args) {
            return None;
        }
        let output = self.runner.run(program, args, Some(&self.secret)).ok()?;
        (output.exit_code == Some(0))
            .then(|| parsed(&output.stdout))
            .flatten()
    }

    /// Every page of a list, which ends with one that is not full. `path` ends with `?` or `&`.
    fn list(&self, path: &str) -> Option<Vec<Value>> {
        let mut all = Vec::new();
        for page in 1..=MOST_PAGES {
            let Value::Array(entries) = self.get(&page_of(path, page))? else {
                return None;
            };
            let count = entries.len();
            all.extend(entries);
            if count != PAGE {
                return (count < PAGE).then_some(all);
            }
        }
        None
    }

    /// Every page of a list that says how long it is, each entry once.
    fn counted(&self, path: &str, key: &str) -> Option<Vec<Value>> {
        let (mut all, mut announced) = (Vec::new(), None);
        for page in 1..=MOST_PAGES {
            let mut answer = self.get(&page_of(path, page))?;
            let total = answer["total_count"].as_u64()?;
            let Value::Array(entries) = answer[key].take() else {
                return None;
            };
            if *announced.get_or_insert(total) != total {
                return None;
            }
            let is_last = entries.is_empty();
            all.extend(entries);
            if is_last || all.len() as u64 >= total {
                let is_whole = all.len() as u64 == total && is_each_once(&all);
                return is_whole.then_some(all);
            }
        }
        None
    }

    /// `None` as well if its branch has a name that is not passed on.
    pub(crate) fn pull(&self, number: u64) -> Option<Pull> {
        let pull = self.get(&format!("pulls/{number}"))?;
        let is_asked = pull["number"].as_u64()? == number
            && pull["base"]["repo"]["full_name"].as_str()? == self.repository;
        let base = pull["base"]["ref"].as_str().filter(|b| is_plain_path(b))?;
        let head = pull["head"]["sha"].as_str().filter(|sha| is_commit(sha))?;
        is_asked.then_some(Pull {
            head: head.to_owned(),
            base: base.to_owned(),
            is_open: pull["state"].as_str()? == "open" && !pull["merged"].as_bool()?,
            changed_files: pull["changed_files"].as_u64()?,
        })
    }

    /// The names of all that happened to the pull request. The platform keeps two lists, and
    /// what happens to the target branch has been seen in only one of them.
    pub(crate) fn events(&self, number: u64) -> Option<Vec<String>> {
        let mut names = Vec::new();
        for list in ["events", "timeline"] {
            for event in self.list(&format!("issues/{number}/{list}?"))? {
                names.push(event["event"].as_str()?.to_owned());
            }
        }
        Some(names)
    }

    /// Whether commits were ever taken away from the branch, or the branch itself.
    pub(crate) fn is_rewritten(&self, branch: &str) -> Option<bool> {
        let mut is_rewritten = false;
        for kind in ["force_push", "branch_deletion"] {
            let asked = format!("refs/heads/{branch}");
            let path = format!("activity?ref={asked}&activity_type={kind}&per_page={PAGE}");
            // One is enough, so the first page is.
            for entry in self.get(&path)?.as_array()? {
                if entry["ref"].as_str()? != asked || entry["activity_type"].as_str()? != kind {
                    return None;
                }
                is_rewritten = true;
            }
        }
        Some(is_rewritten)
    }

    pub(crate) fn head_of(&self, branch: &str) -> Option<String> {
        let answer = self.get(&format!("git/ref/heads/{branch}"))?;
        let is_asked = answer["ref"].as_str()? == format!("refs/heads/{branch}")
            && answer["object"]["type"] == "commit";
        let commit = answer["object"]["sha"].as_str().filter(|c| is_commit(c))?;
        is_asked.then(|| commit.to_owned())
    }

    /// All runs for pull requests of this commit.
    pub(crate) fn runs(&self, head: &str) -> Option<Vec<Run>> {
        let path = format!("actions/runs?event=pull_request&head_sha={head}&");
        let runs = self.counted(&path, "workflow_runs")?;
        let runs = runs.iter().map(|run| {
            let is_asked =
                run["event"].as_str()? == "pull_request" && run["head_sha"].as_str()? == head;
            let repository = run["head_repository"]["full_name"].as_str();
            let branch = run["head_branch"].as_str();
            is_asked.then_some(Run {
                id: run["id"].as_u64()?,
                workflow: run["path"].as_str()?.to_owned(),
                from: repository.map(str::to_owned).zip(branch.map(str::to_owned)),
                number: run["run_number"].as_u64()?,
                attempt: run["run_attempt"].as_u64()?,
                started_at: time_of(&run["run_started_at"])?.to_owned(),
                is_completed: run["status"].as_str()? == "completed",
            })
        });
        runs.collect()
    }

    /// How the job of this name ended, in the attempt that counts.
    pub(crate) fn job(&self, run: &Run, head: &str, name: &str) -> Option<Job> {
        let path = format!("actions/runs/{}/jobs?filter=latest&", run.id);
        let jobs = self.counted(&path, "jobs")?;
        let mut of_name = jobs.iter().filter(|job| job["name"] == name);
        let job = of_name.next()?;
        let belongs = job["run_id"].as_u64()? == run.id
            && job["head_sha"].as_str()? == head
            && job["run_attempt"].as_u64()? == run.attempt;
        if !belongs || of_name.next().is_some() {
            return None;
        }
        match (job["status"].as_str()?, job.get("conclusion")?) {
            ("completed", Value::String(how)) => match how.as_str() {
                "success" => Some(Job::Succeeded),
                "failure" | "cancelled" | "timed_out" | "startup_failure" | "action_required" => {
                    Some(Job::NotSucceeded)
                }
                // It was skipped, or the like: nothing was checked.
                _ => None,
            },
            (status, Value::Null) if status != "completed" => Some(Job::Running),
            _ => None,
        }
    }

    /// The numbers of all pull requests, in whatever state, from the branch that the run is
    /// of.
    pub(crate) fn pulls_from(&self, run: &Run) -> Option<Vec<u64>> {
        let (repository, branch) = run.from.as_ref()?;
        if !is_repository(repository) || !is_plain_path(branch) {
            return None;
        }
        let (owner, _) = repository.split_once('/')?;
        let pulls = self.list(&format!("pulls?state=all&head={owner}:{branch}&"))?;
        let numbers = pulls.iter().map(|pull| {
            let is_asked = pull["base"]["repo"]["full_name"].as_str()? == self.repository
                && pull["head"]["ref"].as_str()? == branch;
            let number = pull["number"].as_u64()?;
            is_asked.then_some(number)
        });
        numbers.collect()
    }

    /// Every path that the pull request touches, the old one of a rename as well.
    pub(crate) fn changed_files(&self, number: u64, pull: &Pull) -> Option<Vec<String>> {
        let files = self.list(&format!("pulls/{number}/files?"))?;
        let is_whole = !files.is_empty()
            && files.len() as u64 == pull.changed_files
            && files.len() < MOST_FILES;
        is_whole.then(|| touched(&files)).flatten()
    }

    /// The same for one commit, compared with the first one before it.
    pub(crate) fn files_of(&self, commit: &str) -> Option<Vec<String>> {
        let mut files = Vec::new();
        for page in 1..=MOST_PAGES {
            let mut answer = self.get(&page_of(&format!("commits/{commit}?"), page))?;
            if answer["sha"].as_str()? != commit {
                return None;
            }
            let Value::Array(entries) = answer["files"].take() else {
                return None;
            };
            let count = entries.len();
            files.extend(entries);
            if count < PAGE {
                return (files.len() < MOST_FILES)
                    .then(|| touched(&files))
                    .flatten();
            }
        }
        None
    }

    /// Where the head left the other one.
    pub(crate) fn merge_base(&self, base: &str, head: &str) -> Option<String> {
        let answer = self.compared(base, head, 1)?;
        let commit = answer["merge_base_commit"]["sha"].as_str()?;
        is_commit(commit).then(|| commit.to_owned())
    }

    /// The commits after `from` up to `to`, which has to follow it.
    pub(crate) fn commits_between(&self, from: &str, to: &str) -> Option<Vec<String>> {
        if from == to {
            return Some(Vec::new());
        }
        let mut commits = BTreeSet::new();
        for page in 1..=MOST_PAGES {
            let answer = self.compared(from, to, page)?;
            let total = answer["total_commits"].as_u64()?;
            let follows = answer["status"] == "ahead"
                && answer["behind_by"] == 0
                && answer["merge_base_commit"]["sha"] == from;
            if !follows || total > MOST_COMMITS {
                return None;
            }
            let entries = answer["commits"].as_array()?;
            for entry in entries {
                let commit = entry["sha"].as_str().filter(|sha| is_commit(sha))?;
                if !commits.insert(commit.to_owned()) {
                    return None;
                }
            }
            if commits.len() as u64 >= total || entries.is_empty() {
                let is_whole = commits.len() as u64 == total && commits.contains(to);
                return is_whole.then(|| commits.into_iter().collect());
            }
        }
        None
    }

    fn compared(&self, from: &str, to: &str, page: usize) -> Option<Value> {
        let range = format!("compare/{from}...{to}");
        let answer = self.get(&page_of(&format!("{range}?"), page))?;
        let address = format!("https://api.github.com/repos/{}/{range}", self.repository);
        let is_asked = answer["url"] == *address && answer["base_commit"]["sha"] == from;
        is_asked.then_some(answer)
    }

    pub(crate) fn tree(&self, commit: &str) -> Option<Tree> {
        let answer = self.get(&format!("git/trees/{commit}?recursive=1"))?;
        if answer["sha"].as_str()? != commit || answer["truncated"].as_bool()? {
            return None;
        }
        let mut tree = Tree {
            files: BTreeMap::new(),
            folders: BTreeSet::new(),
        };
        for entry in answer["tree"].as_array()? {
            let (path, mode) = (entry["path"].as_str()?, entry["mode"].as_str()?);
            let content = entry["sha"].as_str().filter(|sha| is_commit(sha))?;
            let is_new = if mode == "040000" {
                tree.folders.insert(path.to_owned())
            } else {
                let content = (mode.to_owned(), content.to_owned());
                tree.files.insert(path.to_owned(), content).is_none()
            };
            if !is_new {
                return None;
            }
        }
        Some(tree)
    }

    /// The text of a workflow.
    pub(crate) fn workflow(&self, file: &str, commit: &str) -> Option<String> {
        let answer = self.get(&format!("contents/{file}?ref={commit}"))?;
        let bytes = content_of(&answer, self.repository, file, commit, MOST_BYTES)?;
        String::from_utf8(bytes).ok()
    }
}

fn page_of(path: &str, page: usize) -> String {
    format!("{path}per_page={PAGE}&page={page}")
}

fn is_each_once(entries: &[Value]) -> bool {
    let ids: Option<BTreeSet<u64>> = entries.iter().map(|entry| entry["id"].as_u64()).collect();
    ids.is_some_and(|ids| ids.len() == entries.len())
}

/// `None` unless each file is there once and has a name that every system takes for the
/// same one.
fn touched(files: &[Value]) -> Option<Vec<String>> {
    let (mut names, mut paths) = (BTreeSet::new(), Vec::new());
    for file in files {
        let name = file["filename"].as_str()?;
        if !names.insert(name) {
            return None;
        }
        paths.push(name.to_owned());
        match &file["previous_filename"] {
            Value::Null if file["status"] != "renamed" => {}
            Value::String(previous) => paths.push(previous.clone()),
            _ => return None,
        }
    }
    paths.iter().all(|path| is_clear(path)).then_some(paths)
}

fn is_clear(path: &str) -> bool {
    !path.contains(['"', '\\', ':', '~'])
        && !path.contains(char::is_control)
        && path
            .split('/')
            .all(|part| !part.is_empty() && !part.ends_with(['.', ' ']))
}

impl Run {
    /// The one that started last, which can be an old one that was run again. `None` if the
    /// order is not clear. The engine goes by the same one.
    pub(crate) fn latest<'r>(runs: &[&'r Self]) -> Option<&'r Self> {
        let latest = *runs
            .iter()
            .max_by_key(|run| (&run.started_at, run.number))?;
        let is_first = |run: &Self| run.attempt == 1;
        let is_clear = runs.iter().all(|run| {
            // On their first attempts they started in the order of their numbers.
            let is_in_order = run.number < latest.number;
            run.id == latest.id
                || match run.started_at.cmp(&latest.started_at) {
                    Ordering::Less => is_in_order || !is_first(latest),
                    Ordering::Equal => is_in_order && is_first(run) && is_first(latest),
                    Ordering::Greater => false,
                }
        });
        is_clear.then_some(latest)
    }
}
