//! Reads one pull request from GitHub through `gh`, and never writes.
//!
//! Whatever GitHub answers is foreign text. It is compared and mapped, but none of it gets
//! into a path, an argument or an error; only a well-formed commit and branch name, and the
//! names of the changed files, are passed on. Core compares those names and repeats none.
//!
//! A gate passes only on a clear answer from its designated source, for the head that was
//! read; `post_merge` for the commit that the merge made. Who that is comes from outside, and
//! names prove nothing: a workflow counts by its file and event, an account by its number and
//! kind.
//!
//! `ci` and `security` need a confirmation as well: a commit status of the verification App
//! that names the pull request, the target branch and every run that the gate goes by. It can
//! hold a gate back that passed, and never improves one.
//!
//! The changed files are told completely or not at all, and not if one of them is a link or
//! a submodule, or can be executed when it could not be before, or the other way round: the
//! platform's list does not show that, so the trees of both commits are compared, and all of
//! the pull request is left to the Owner.
use super::cmd::is_allowed;
use super::pull::{merge_id, path_of, Pull};
use super::text::{is_commit, is_repository, parsed};
use crate::adapters::seam::{CommandRunner, Secret, SecretSource};
use crate::core::contracts::{
    Action, AuthorityRequest, GateEvidence, GateState, PlatformStatus, RemoteState,
};
use crate::ports::{PlatformStatusPort, PortError};
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

/// Who is trusted for which gate. A gate without a source stays unknown, and of the checks
/// and statuses every one that is listed has to pass.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EvidenceSources {
    pub ci: Vec<RequiredCheck>,
    pub security: Vec<RequiredCheck>,
    /// For the commit that the merge made, on the target branch.
    pub post_merge: Vec<RequiredCheck>,
    /// Who has to confirm the runs that `ci` goes by. Without it the gate does not pass.
    pub ci_confirmation: Option<RequiredStatus>,
    /// The same for `security`, under a context of its own.
    pub security_confirmation: Option<RequiredStatus>,
    pub acceptance: Vec<RequiredStatus>,
    /// Numbers of the accounts whose approval counts. One is enough, unless another one of
    /// them asks for changes.
    pub reviewers: Vec<u64>,
}

impl EvidenceSources {
    fn has_status(&self) -> bool {
        let is_confirmed = self.ci_confirmation.is_some() || self.security_confirmation.is_some();
        is_confirmed || !self.acceptance.is_empty()
    }
}

/// A commit status that has to be a success. Anyone who may write to the repository can
/// use the same context, so it counts only from this GitHub App.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequiredStatus {
    pub context: String,
    /// Number of the account that the App writes as, not of the App itself.
    pub bot: u64,
}

/// A check that has to pass. The name alone proves nothing: it counts only as a job of this
/// workflow file, started by the event that belongs to the gate, for its commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequiredCheck {
    /// Path in the repository, as in `.github/workflows/ci.yml`.
    pub workflow: String,
    pub job: String,
}

pub struct GitHubStatus<'a> {
    runner: &'a dyn CommandRunner,
    secrets: &'a dyn SecretSource,
    sources: EvidenceSources,
}

impl<'a> GitHubStatus<'a> {
    pub fn new(
        runner: &'a dyn CommandRunner,
        secrets: &'a dyn SecretSource,
        sources: EvidenceSources,
    ) -> Self {
        Self {
            runner,
            secrets,
            sources,
        }
    }
}

impl PlatformStatusPort for GitHubStatus<'_> {
    fn status(&self, request: &AuthorityRequest) -> Result<PlatformStatus, PortError> {
        let unavailable = |what: &str| PortError::Unavailable(what.to_owned());
        let (repository, number) =
            pull_request(request).ok_or_else(|| unavailable("not a request for a pull request"))?;
        let secret = self.secrets.secret();
        let api = Api {
            runner: self.runner,
            secret: secret.map_err(|_| unavailable("no credential for the platform"))?,
        };
        let read = || {
            let answer = api.get(&path_of(repository, number));
            answer
                .and_then(|answer| Pull::from(&answer, repository, number))
                .ok_or_else(|| unavailable("the pull request cannot be read"))
        };
        let before = read()?;
        let sources = &self.sources;
        let origin = Origin {
            event: "pull_request",
            commit: &before.head,
            branch: None,
        };
        let is_needed = !(sources.ci.is_empty() && sources.security.is_empty());
        let runs = is_needed.then(|| Run::read_all(&api, repository, &origin));
        let runs = runs.flatten();
        let check = |required| checks(&api, repository, required, runs.as_deref(), &origin);
        let (ci, security) = (check(&sources.ci), check(&sources.security));
        // After the runs, so that what is confirmed is compared with what was read.
        let answer = sources.has_status().then(|| {
            // The combined status does not tell who wrote them.
            let path = format!("repos/{repository}/commits/{}/statuses", before.head);
            api.get_list(&path)
        });
        let answer = answer.flatten().unwrap_or_default();
        let statuses = answer
            .iter()
            .map(|status| Status::from(status, repository, &before.head));
        // One that is not clear could be any of them.
        let statuses: Vec<Status<'_>> = statuses.collect::<Option<_>>().unwrap_or_default();
        let latest = |source: &RequiredStatus| Status::latest(&statuses, source, &before, request);
        let confirmed = |checks: Checks, source: &Option<RequiredStatus>| {
            checks.confirmed(source.as_ref().and_then(latest), &before, request)
        };
        let ci = confirmed(ci, &sources.ci_confirmation);
        let security = confirmed(security, &sources.security_confirmation);
        let acceptance = worst(sources.acceptance.iter().map(|source| {
            let latest = latest(source);
            latest.map_or(GateState::Unknown, |status| status.state)
        }));
        let review = review(&api, repository, &sources.reviewers, &before, request);
        // The path is made of what was requested, and only if that is the real base.
        let is_ruled = before.base.as_ref() == Some(&request.target)
            && has_merge_rules(&api, repository, &request.target);
        let files = diff_paths(&api, repository, number, &before);
        // A check can be run again while all this is read.
        let has_passed = [ci, security].contains(&GateState::Passed);
        let again = has_passed.then(|| Run::read_all(&api, repository, &origin));
        let again = again.flatten();
        let settled = |state, required: &[RequiredCheck]| {
            let is_same = |check: &RequiredCheck| {
                let of = |runs| Run::from_source(runs, &check.workflow, &origin);
                again.as_deref().map(of) == runs.as_deref().map(of)
            };
            match state {
                GateState::Passed if !required.iter().all(is_same) => GateState::Unknown,
                state => state,
            }
        };
        let (ci, security) = (
            settled(ci, &sources.ci),
            settled(security, &sources.security),
        );
        // Read last, as GitHub works out whether it can be merged only when asked.
        let pull = read()?;
        if (&pull.head, &pull.base) != (&before.head, &before.base) {
            return Ok(moved());
        }
        let is_waiting = [ci, security, acceptance].contains(&GateState::Pending);
        let bound = |state| GateEvidence {
            state,
            head_sha: (state != GateState::Unknown).then(|| pull.head.clone()),
        };
        Ok(PlatformStatus {
            ci: bound(ci),
            security: bound(security),
            acceptance: bound(acceptance),
            review: bound(review.unwrap_or(GateState::Unknown)),
            protection: bound(pull.protection(is_waiting, is_ruled)),
            no_conflicts: bound(pull.no_conflicts()),
            post_merge: self.post_merge(&api, repository, &pull, request),
            remote: remote_of(&pull, request),
            head_sha: Some(pull.head.clone()),
            target: pull.base.clone(),
            diff_paths: files.filter(|_| {
                (&pull.base_head, pull.changed_files) == (&before.base_head, before.changed_files)
            }),
            ..moved()
        })
    }
}

impl GitHubStatus<'_> {
    /// Of the commit that the merge made, on the branch that it went into.
    fn post_merge(
        &self,
        api: &Api<'_>,
        repository: &str,
        pull: &Pull,
        request: &AuthorityRequest,
    ) -> GateState {
        let required = &self.sources.post_merge;
        let Some(commit) = merged(pull, request).filter(|_| !required.is_empty()) else {
            return GateState::Unknown;
        };
        let origin = Origin {
            event: "push",
            commit,
            branch: Some(&request.target),
        };
        let runs = Run::read_all(api, repository, &origin);
        checks(api, repository, required, runs.as_deref(), &origin).state
    }
}

/// What a run has to be of, to belong to a gate. Runs of other events can be of another
/// version of the workflow file.
struct Origin<'a> {
    event: &'static str,
    commit: &'a str,
    /// Only for a push, which can be one to any branch.
    branch: Option<&'a str>,
}

/// What the checks of a gate came to.
struct Checks {
    state: GateState,
    /// The runs that they were read from, by number, and the attempt of each. `None` if a
    /// check is of another attempt than its run: it was run again in between.
    runs: Option<BTreeMap<u64, u64>>,
}

impl Checks {
    /// What it comes to with the latest status of the App. That counts only if it names just
    /// what was read, and only for checks that passed.
    fn confirmed(
        &self,
        latest: Option<&Status<'_>>,
        pull: &Pull,
        request: &AuthorityRequest,
    ) -> GateState {
        if self.state != GateState::Passed {
            return self.state;
        }
        let expected = self.confirmation(pull, request);
        let is_meant =
            |status: &&Status<'_>| expected.is_some() && status.text == expected.as_deref();
        let latest = latest.filter(is_meant);
        latest.map_or(GateState::Unknown, |status| status.state)
    }

    /// The one way to write that these runs are confirmed. It is compared as a whole, which
    /// leaves no room for another form.
    fn confirmation(&self, pull: &Pull, request: &AuthorityRequest) -> Option<String> {
        let base = pull.base.as_ref().filter(|base| **base == request.target)?;
        let runs = self.runs.as_ref()?.iter();
        let runs: Vec<String> = runs
            .map(|(id, attempt)| format!("{id}.{attempt}"))
            .collect();
        let number = request.pr_number?;
        Some(format!(
            "v1 pr={number} base={base} runs={}",
            runs.join(",")
        ))
    }
}

/// What these checks came to, of which every one has to pass.
fn checks(
    api: &Api<'_>,
    repository: &str,
    required: &[RequiredCheck],
    runs: Option<&[Run]>,
    origin: &Origin<'_>,
) -> Checks {
    let Some(runs) = runs else {
        return Checks {
            state: GateState::Unknown,
            runs: None,
        };
    };
    let mut read_from = Some(BTreeMap::new());
    let state = worst(required.iter().map(|check| {
        let runs = Run::from_source(runs, &check.workflow, origin);
        let job = Run::latest(&runs).and_then(|run| {
            let (state, attempt) = run.job_state(api, repository, &check.job)?;
            if attempt != Some(run.attempt) {
                read_from = None;
            } else if let Some(runs) = &mut read_from {
                runs.insert(run.id, run.attempt);
            }
            // That an old attempt passed says nothing about the one that counts. A job that
            // does not say of which one it is can only be of the first.
            let is_old = attempt.unwrap_or(1) != run.attempt;
            Some(match state {
                GateState::Passed if is_old => GateState::Unknown,
                state => state,
            })
        });
        let state = job.unwrap_or(GateState::Unknown);
        // An earlier one that still goes on can yet come to something else.
        let is_settled = runs.iter().all(|run| run.is_completed);
        match state {
            GateState::Passed if !is_settled => GateState::Pending,
            state => state,
        }
    }));
    Checks {
        state,
        runs: read_from,
    }
}

/// The worst one decides, and without any there is no evidence.
fn worst(states: impl Iterator<Item = GateState>) -> GateState {
    let order = [
        GateState::Failed,
        GateState::Unknown,
        GateState::Pending,
        GateState::Passed,
    ];
    let place = |state: &GateState| order.iter().position(|one| one == state);
    states.min_by_key(place).unwrap_or(GateState::Unknown)
}

/// Who wrote something on the platform.
struct Account<'a> {
    id: u64,
    kind: &'a str,
    login: &'a str,
}

impl<'a> Account<'a> {
    fn from(account: &'a Value) -> Option<Self> {
        Some(Self {
            id: account["id"].as_u64()?,
            kind: account["type"].as_str()?,
            login: account["login"].as_str()?,
        })
    }

    /// Whether it is that account and can vouch for the pull request: neither its author,
    /// who has to be known for that, nor whoever asks for the merge. The name is no proof
    /// of anything, so it is only used to turn someone down.
    fn is_source(&self, id: u64, kind: &str, pull: &Pull, request: &AuthorityRequest) -> bool {
        (self.id, self.kind) == (id, kind)
            && pull.author.is_some_and(|author| author != id)
            && !self.login.eq_ignore_ascii_case(&request.subject)
    }
}

/// One commit status.
struct Status<'a> {
    context: &'a str,
    /// The time, and the number, which goes up as well.
    written: (&'a str, u64),
    state: GateState,
    /// Foreign text, only to be compared.
    text: Option<&'a str>,
    creator: Option<Account<'a>>,
}

impl<'a> Status<'a> {
    /// `None` unless it is clear and of the head.
    fn from(status: &'a Value, repository: &str, head: &str) -> Option<Self> {
        if address_part(status["url"].as_str()?, repository, "statuses")? != head {
            return None;
        }
        Some(Self {
            context: status["context"].as_str()?,
            written: (time_of(&status["created_at"])?, status["id"].as_u64()?),
            state: match status["state"].as_str()? {
                "success" => GateState::Passed,
                "failure" | "error" => GateState::Failed,
                "pending" => GateState::Pending,
                _ => GateState::Unknown,
            },
            text: status["description"].as_str(),
            creator: Account::from(&status["creator"]),
        })
    }

    /// The one that the source wrote last. `None` if there is none, or if that is not clear.
    fn latest<'s>(
        statuses: &'s [Self],
        source: &RequiredStatus,
        pull: &Pull,
        request: &AuthorityRequest,
    ) -> Option<&'s Self> {
        let mut of_source = Vec::new();
        for status in statuses.iter().filter(|s| s.context == source.context) {
            // One whose writer is not known could be of the source.
            let account = status.creator.as_ref()?;
            if account.is_source(source.bot, "Bot", pull, request) {
                of_source.push(status);
            }
        }
        let latest = *of_source.iter().max_by_key(|status| status.written)?;
        // The numbers go up, so both have to tell the same order.
        let is_clear = of_source.iter().all(|s| s.written.1 <= latest.written.1);
        is_clear.then_some(latest)
    }
}

/// What the reviewers said last. `None` when the answer is not clear.
fn review(
    api: &Api<'_>,
    repository: &str,
    reviewers: &[u64],
    pull: &Pull,
    request: &AuthorityRequest,
) -> Option<GateState> {
    if reviewers.is_empty() {
        return None;
    }
    let number = request.pr_number?;
    let answer = api.get_list(&format!("{}/reviews", path_of(repository, number)))?;
    let mut said = Vec::new();
    for review in &answer {
        let address = review["pull_request_url"].as_str()?;
        if address_part(address, repository, "pulls")? != number.to_string() {
            return None;
        }
        let state = match review["state"].as_str()? {
            "APPROVED" if review["commit_id"].as_str() == Some(&pull.head) => GateState::Passed,
            // Of another commit, or taken back.
            "APPROVED" | "DISMISSED" => GateState::Unknown,
            // Stays so after a push, until it is taken back.
            "CHANGES_REQUESTED" => GateState::Failed,
            // Leaves what was said before as it is.
            "COMMENTED" | "PENDING" => continue,
            _ => return None,
        };
        let time = time_of(&review["submitted_at"])?;
        said.push((Account::from(&review["user"])?, time, state));
    }
    let latest = reviewers.iter().filter_map(|id| {
        let of_reviewer = said
            .iter()
            .filter(|(account, ..)| account.is_source(*id, "User", pull, request));
        let last = of_reviewer.clone().map(|(_, time, _)| time).max()?;
        // The number does not tell the order: it is given when a review is begun.
        let at_last = of_reviewer.filter(|(_, time, _)| time == last);
        Some(worst(at_last.map(|(.., state)| *state)))
    });
    let latest: Vec<GateState> = latest.collect();
    // One approval is enough, unless another one asks for changes.
    let order = [GateState::Failed, GateState::Passed];
    order.into_iter().find(|state| latest.contains(state))
}

/// A time in the one form in which times can be compared.
fn time_of(value: &Value) -> Option<&str> {
    value.as_str().filter(|time| is_utc_second(time))
}

/// Whether it was merged, and as what. Another head or target than the one that was asked
/// about is unclear, and so is a merge that does not say which commit it made.
fn remote_of(pull: &Pull, request: &AuthorityRequest) -> RemoteState {
    if !pull.is_merged {
        return RemoteState::NotApplied;
    }
    match merged(pull, request) {
        Some(commit) => RemoteState::Applied {
            external_operation_id: merge_id(commit),
            result_ref: commit.to_owned(),
            target: request.target.clone(),
        },
        None => RemoteState::Unknown,
    }
}

/// The commit that the merge made of what was asked for.
fn merged<'p>(pull: &'p Pull, request: &AuthorityRequest) -> Option<&'p str> {
    let head = request.head_sha.as_deref()?;
    pull.merged(head, &request.target)
}

/// Nothing is known, as when the pull request changed while it was read.
fn moved() -> PlatformStatus {
    let unknown = GateEvidence {
        state: GateState::Unknown,
        head_sha: None,
    };
    PlatformStatus {
        head_sha: None,
        target: None,
        ci: unknown.clone(),
        acceptance: unknown.clone(),
        review: unknown.clone(),
        security: unknown.clone(),
        protection: unknown.clone(),
        no_conflicts: unknown,
        diff_paths: None,
        post_merge: GateState::Unknown,
        remote: RemoteState::Unknown,
        asset: None,
    }
}

/// The repository and the number, if the request is about a pull request and the
/// repository can be part of a path.
fn pull_request(request: &AuthorityRequest) -> Option<(&str, u64)> {
    let holds = request.action == Action::PrMerge && is_repository(&request.resource);
    holds.then_some((request.resource.as_str(), request.pr_number?))
}

/// Whether the platform has rules for merging into the branch. Without any, "can be merged"
/// would say nothing about protection.
fn has_merge_rules(api: &Api<'_>, repository: &str, branch: &str) -> bool {
    let branch = branch.replace('/', "%2F");
    let path = format!("repos/{repository}/rules/branches/{branch}?per_page={PAGE}");
    let rules = api.get(&path);
    let rules = rules.as_ref().and_then(Value::as_array);
    let kinds = rules.and_then(|rules| rules.iter().map(|r| r["type"].as_str()).collect());
    kinds.is_some_and(|kinds: Vec<&str>| {
        kinds
            .iter()
            .any(|kind| matches!(*kind, "pull_request" | "required_status_checks"))
    })
}

/// Every path that the pull request touches: the old and the new one of a rename or a copy.
/// `None` unless the list is complete, both trees show the same changes and nothing about
/// these files is left to the Owner.
fn diff_paths(api: &Api<'_>, repository: &str, number: u64, pull: &Pull) -> Option<Vec<String>> {
    let (changes, removed_at) = changed_files(api, repository, number, pull)?;
    let base = merge_base(api, repository, pull)?;
    if removed_at.iter().any(|commit| *commit != base) {
        return None;
    }
    let before = tree(api, repository, &base)?;
    let after = tree(api, repository, &pull.head)?;
    may_be_merged(&changes, &before, &after)?;
    let paths = changes.into_iter().flat_map(|change| {
        let source = change.source.map(|(paths, _)| paths);
        [change.paths, source.unwrap_or_default()].concat()
    });
    Some(paths.collect())
}

/// One entry of the list. A name in quotes can be read in two ways, so it has two paths.
struct Change {
    paths: Vec<String>,
    /// What it was made from, and whether by renaming it rather than by copying it.
    source: Option<(Vec<String>, bool)>,
}

/// The changed files, and the commits that the removed ones are shown at. `None` unless the
/// list holds as many files as were announced, each one once and of the commits that belong
/// to the pull request, and all of them can be read.
fn changed_files(
    api: &Api<'_>,
    repository: &str,
    number: u64,
    pull: &Pull,
) -> Option<(Vec<Change>, BTreeSet<String>)> {
    let announced = usize::try_from(pull.changed_files).ok()?;
    if !(1..MOST_FILES).contains(&announced) {
        return None;
    }
    let (mut names, mut changes) = (BTreeSet::new(), Vec::new());
    let mut removed_at = BTreeSet::new();
    // The last page is never full, which shows that nothing comes after it.
    for page in 1..=announced / PAGE + 1 {
        let path = format!("repos/{repository}/pulls/{number}/files?per_page={PAGE}&page={page}");
        let answer = api.get(&path)?;
        let files = answer.as_array()?;
        if files.len() != PAGE.min(announced - names.len()) {
            return None;
        }
        for file in files {
            let name = file["filename"].as_str()?;
            if !names.insert(name.to_owned()) {
                return None;
            }
            let previous = &file["previous_filename"];
            let status = file["status"].as_str()?;
            let commit = commit_of(file["contents_url"].as_str()?, repository, name)?;
            if status == "removed" {
                removed_at.insert(commit.to_owned());
            } else if commit != pull.head {
                return None;
            }
            let source = match status {
                "renamed" | "copied" => {
                    let previous = previous.as_str().filter(|previous| *previous != name)?;
                    Some((plain_paths(previous)?, status == "renamed"))
                }
                "added" | "modified" | "removed" | "changed" | "unchanged"
                    if previous.is_null() =>
                {
                    None
                }
                _ => return None,
            };
            let paths = plain_paths(name)?;
            changes.push(Change { paths, source });
        }
    }
    Some((changes, removed_at))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Directory,
    File,
    Executable,
    /// A symbolic link or a submodule.
    Special,
}

/// What is at a path: its mode, and the name of its content.
type Entry = (Mode, String);
type Tree = BTreeMap<String, Entry>;

/// Everything in the repository at the commit. `None` unless it is complete and every entry
/// is clear, whether the pull request touches it or not.
fn tree(api: &Api<'_>, repository: &str, commit: &str) -> Option<Tree> {
    let path = format!("repos/{repository}/git/trees/{commit}?recursive=1");
    let mut answer = api.get(&path)?;
    if answer["sha"].as_str()? != commit || answer["truncated"].as_bool()? {
        return None;
    }
    let Value::Array(entries) = answer["tree"].take() else {
        return None;
    };
    let mut tree = Tree::new();
    for entry in &entries {
        let path = entry["path"].as_str().filter(|path| is_path(path))?;
        let content = entry["sha"].as_str().filter(|sha| is_commit(sha))?;
        let mode = match (entry["mode"].as_str()?, entry["type"].as_str()?) {
            ("040000", "tree") => Mode::Directory,
            ("100644", "blob") => Mode::File,
            ("100755", "blob") => Mode::Executable,
            ("120000", "blob") | ("160000", "commit") => Mode::Special,
            _ => return None,
        };
        let entry = (mode, content.to_owned());
        if tree.insert(path.to_owned(), entry).is_some() {
            return None;
        }
    }
    Some(tree)
}

/// What is at the path, unless it is a directory: that changes with whatever is in it.
fn entry<'t>(tree: &'t Tree, path: &str) -> Option<&'t Entry> {
    tree.get(path).filter(|(mode, _)| *mode != Mode::Directory)
}

/// `None` unless the trees differ in just the listed paths, and all of these are files that
/// keep their execute permission; a new one has none.
fn may_be_merged(changes: &[Change], before: &Tree, after: &Tree) -> Option<()> {
    let paths = before.keys().chain(after.keys()).map(String::as_str);
    let changed: BTreeSet<&str> = paths
        .filter(|path| entry(before, path) != entry(after, path))
        .collect();
    let (mut listed, mut renamed) = (BTreeSet::new(), BTreeMap::new());
    for change in changes {
        let path = the_one(&change.paths, |path| changed.contains(path))?;
        listed.insert(path);
        match &change.source {
            Some((source, true)) => {
                let is_moved = |path: &str| changed.contains(path) && entry(before, path).is_some();
                let source = the_one(source, is_moved)?;
                // Only one file can be what became of it: another one would be new.
                if renamed.values().any(|other| *other == source) {
                    return None;
                }
                listed.insert(source);
                renamed.insert(path, source);
            }
            // It is only read, so it does not have to be changed, but has to be there.
            Some((source, false)) => {
                the_one(source, |path| entry(before, path).is_some())?;
            }
            None => {}
        }
    }
    let is_kept = |path: &&str| {
        let mode = |tree, path| entry(tree, path).map(|(mode, _)| *mode);
        let (old, new) = (mode(before, path), mode(after, path));
        let source = renamed.get(path);
        let moved = source.and_then(|source| mode(before, source));
        // If its old place is taken again, there is one file more than before.
        let is_new = source.map_or(old.is_none(), |source| mode(after, source).is_some());
        // Another file may have been where it was moved to: both count.
        let mut expected = [old, moved, is_new.then_some(Mode::File)]
            .into_iter()
            .flatten();
        // A new link or submodule is none of these, unless it was one before.
        old != Some(Mode::Special) && (new.is_none() || expected.all(|mode| new == Some(mode)))
    };
    (changed == listed && changed.iter().all(is_kept)).then_some(())
}

/// The one path for which it holds. `None` if there is none, or if it is not clear which.
fn the_one(paths: &[String], holds: impl Fn(&str) -> bool) -> Option<&str> {
    let mut found = paths.iter().map(String::as_str).filter(|path| holds(path));
    let one = found.next()?;
    found.next().is_none().then_some(one)
}

/// The commit where the branch left the base: the changes are those since then, and files
/// that were removed are shown as they were there. `None` unless the answer is clear and about just these two commits.
fn merge_base(api: &Api<'_>, repository: &str, pull: &Pull) -> Option<String> {
    let range = format!("{}...{}", pull.base_head, pull.head);
    // Only the first page holds the files, with all their text, and they are not needed.
    let answer = api.get(&format!(
        "repos/{repository}/compare/{range}?per_page=1&page=2"
    ))?;
    let is_asked_for = answer["base_commit"]["sha"].as_str()? == pull.base_head
        && address_part(answer["url"].as_str()?, repository, "compare")? == range;
    let commit = answer["merge_base_commit"]["sha"].as_str()?;
    (is_asked_for && is_commit(commit)).then(|| commit.to_owned())
}

/// All that the address of the contents of this file has as its commit, for the caller to
/// compare as a whole. `None` if it is the address of anything else.
fn commit_of<'a>(address: &'a str, repository: &str, name: &str) -> Option<&'a str> {
    let (path, query) = address_part(address, repository, "contents")?.split_once('?')?;
    let commit = query.strip_prefix("ref=")?;
    (decoded(path)? == name).then_some(commit)
}

/// What comes after the kind, in an address of that kind in the repository.
fn address_part<'a>(address: &'a str, repository: &str, kind: &str) -> Option<&'a str> {
    let (owner, name) = repository.split_once('/')?;
    let parts: Vec<&str> = address.splitn(8, '/').collect();
    let (rest, start) = parts.split_last()?;
    let expected = ["https:", "", "api.github.com", "repos", owner, name, kind];
    (start == expected).then_some(rest)
}

/// Undoes `%20` and the like. `None` for what does not belong in the path of an address.
fn decoded(path: &str) -> Option<String> {
    let (mut plain, mut rest) = (Vec::new(), path.bytes());
    while let Some(byte) = rest.next() {
        plain.push(match byte {
            b'%' => {
                let mut value = 0;
                for _ in 0..2 {
                    value = value * 16 + char::from(rest.next()?).to_digit(16)?;
                }
                u8::try_from(value).ok()?
            }
            b'#' => return None,
            _ if byte.is_ascii_graphic() => byte,
            _ => return None,
        });
    }
    String::from_utf8(plain).ok()
}

/// The path as it is, and what it stands for if it is written in quotes, as git does with
/// some names. Quotes can be part of a name as well, so both count then. `None` for what
/// cannot be restored, or cannot be the path of a file in git.
fn plain_paths(text: &str) -> Option<Vec<String>> {
    let mut paths = vec![text.to_owned()];
    if text.starts_with('"') {
        paths.push(without_quotes(text)?);
    }
    paths.iter().all(|path| is_path(path)).then_some(paths)
}

/// Whether git can have a file there.
fn is_path(text: &str) -> bool {
    let mut parts = text.split('/');
    !text.contains('\0') && parts.all(|part| !matches!(part, "" | "." | ".."))
}

/// Undoes how git writes a path in quotes: `\"`, `\\`, one letter for some control
/// characters, and three octal digits for any other byte.
fn without_quotes(text: &str) -> Option<String> {
    let inner = text.strip_prefix('"')?.strip_suffix('"')?;
    let (mut plain, mut rest) = (Vec::new(), inner.bytes());
    while let Some(byte) = rest.next() {
        plain.push(match byte {
            b'"' => return None,
            b'\\' => match rest.next()? {
                b'a' => 0x07,
                b'b' => 0x08,
                b't' => b'\t',
                b'n' => b'\n',
                b'v' => 0x0b,
                b'f' => 0x0c,
                b'r' => b'\r',
                same @ (b'"' | b'\\') => same,
                first @ b'0'..=b'3' => {
                    let mut value = first - b'0';
                    for _ in 0..2 {
                        let digit = rest.next().filter(|b| matches!(b, b'0'..=b'7'))?;
                        value = value * 8 + (digit - b'0');
                    }
                    value
                }
                _ => return None,
            },
            _ => byte,
        });
    }
    String::from_utf8(plain).ok()
}

/// One run of a workflow.
#[derive(PartialEq)]
struct Run {
    id: u64,
    workflow: String,
    event: String,
    head: String,
    branch: Option<String>,
    /// Counts up for each workflow; running one again keeps it.
    number: u64,
    /// Counts up each time it is run again.
    attempt: u64,
    /// When the last attempt started, as in `2026-12-15T00:00:00Z`: sorts by time.
    started_at: String,
    is_completed: bool,
}

impl Run {
    fn read_all(api: &Api<'_>, repository: &str, origin: &Origin<'_>) -> Option<Vec<Self>> {
        let (event, commit) = (origin.event, origin.commit);
        let path = format!("repos/{repository}/actions/runs?event={event}&head_sha={commit}");
        let runs = api.get_all(&path, "workflow_runs")?;
        runs.iter()
            .map(|run| {
                Some(Self {
                    id: run["id"].as_u64()?,
                    workflow: run["path"].as_str()?.to_owned(),
                    event: run["event"].as_str()?.to_owned(),
                    head: run["head_sha"].as_str()?.to_owned(),
                    branch: run["head_branch"].as_str().map(str::to_owned),
                    number: run["run_number"].as_u64()?,
                    attempt: run["run_attempt"].as_u64()?,
                    started_at: time_of(&run["run_started_at"])?.to_owned(),
                    is_completed: match run["status"].as_str()? {
                        "completed" => true,
                        status if is_still_going(status) => false,
                        _ => return None,
                    },
                })
            })
            .collect()
    }

    fn from_source<'r>(runs: &'r [Self], workflow: &str, origin: &Origin<'_>) -> Vec<&'r Self> {
        let is_from_source = |run: &&Self| {
            (run.workflow.as_str(), run.event.as_str()) == (workflow, origin.event)
                && run.head == origin.commit
                && (origin.branch.is_none() || run.branch.as_deref() == origin.branch)
        };
        runs.iter().filter(is_from_source).collect()
    }

    /// The one that started last, which can be an old one that was run again. `None` if
    /// there is none, or if the order is unclear.
    fn latest<'r>(runs: &[&'r Self]) -> Option<&'r Self> {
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

    /// And the attempt that the job is of, if it says so. `None` when the state cannot be
    /// read or is not clear.
    fn job_state(
        &self,
        api: &Api<'_>,
        repository: &str,
        name: &str,
    ) -> Option<(GateState, Option<u64>)> {
        let id = self.id;
        let path = format!("repos/{repository}/actions/runs/{id}/jobs?filter=latest");
        let jobs = api.get_all(&path, "jobs")?;
        let mut states = Vec::new();
        for job in &jobs {
            let belongs = job["run_id"].as_u64()? == id && job["head_sha"].as_str()? == self.head;
            let state = state_of(job["status"].as_str()?, job.get("conclusion")?)?;
            if job["name"].as_str()? == name {
                let state = if belongs { state } else { GateState::Unknown };
                states.push((state, job["run_attempt"].as_u64()));
            }
        }
        match states[..] {
            [state] => Some(state),
            // It may still be waiting for other jobs.
            [] if !self.is_completed => Some((GateState::Pending, None)),
            _ => None,
        }
    }
}

/// `2026-12-15T00:00:00Z`, the one way in which GitHub writes a time. Only texts of one
/// form can be compared, and only a time that exists is one.
fn is_utc_second(text: &str) -> bool {
    let form = b"0000-00-00T00:00:00Z";
    let has_form = text.len() == form.len()
        && text.bytes().zip(form).all(|(byte, form)| match form {
            b'0' => byte.is_ascii_digit(),
            _ => byte == *form,
        });
    // Two digits at a time; the form is checked first, so that they are there.
    let number = |at: usize| text[at..at + 2].parse::<u32>().unwrap_or(u32::MAX);
    has_form && {
        let days = match number(5) {
            // That a year has no 29th does not matter for the order.
            2 => 29,
            4 | 6 | 9 | 11 => 30,
            1..=12 => 31,
            _ => 0,
        };
        (1..=days).contains(&number(8)) && number(11) < 24 && number(14) < 60 && number(17) < 60
    }
}

fn is_still_going(status: &str) -> bool {
    matches!(
        status,
        "queued" | "in_progress" | "waiting" | "requested" | "pending"
    )
}

/// `None` when the answer has another form. A job that was skipped did not check anything.
fn state_of(status: &str, conclusion: &Value) -> Option<GateState> {
    Some(match (status, conclusion) {
        ("completed", Value::String(conclusion)) => match conclusion.as_str() {
            "success" => GateState::Passed,
            "failure" | "cancelled" | "timed_out" | "startup_failure" | "action_required" => {
                GateState::Failed
            }
            _ => GateState::Unknown,
        },
        (status, Value::Null) if is_still_going(status) => GateState::Pending,
        (_, Value::Null | Value::String(_)) => GateState::Unknown,
        _ => return None,
    })
}

const PAGE: usize = 100;
/// GitHub lists no more changed files than this, so there may be others at this number.
const MOST_FILES: usize = 3000;
/// GitHub lists no more than 1000 runs, so a longer list could not be complete.
const MOST_PAGES: usize = 10;

struct Api<'a> {
    runner: &'a dyn CommandRunner,
    secret: Secret,
}

impl Api<'_> {
    /// Asks for one page. `None` whatever went wrong: what the program printed is not to be
    /// repeated anywhere.
    fn get(&self, path: &str) -> Option<Value> {
        // Named in full, so that no setting on the machine can turn it into something else.
        let args = [
            "api",
            "--method",
            "GET",
            "--hostname",
            "github.com",
            "--header",
            "Accept: application/vnd.github+json",
            "--header",
            "X-GitHub-Api-Version: 2022-11-28",
            path,
        ];
        let program = "gh";
        if !is_allowed(program, &args) {
            return None;
        }
        let output = self.runner.run(program, &args, Some(&self.secret)).ok()?;
        if output.exit_code != Some(0) {
            return None;
        }
        parsed(&output.stdout)
    }

    /// Asks for every page of a list that does not say how long it is: it ends with one that
    /// is not full. `None` unless each entry has a number of its own.
    fn get_list(&self, path: &str) -> Option<Vec<Value>> {
        let mut all: Vec<Value> = Vec::new();
        for page in 1..=MOST_PAGES {
            let answer = self.get(&format!("{path}?per_page={PAGE}&page={page}"))?;
            let Value::Array(entries) = answer else {
                return None;
            };
            let count = entries.len();
            all.extend(entries);
            if count < PAGE {
                return is_each_once(&all).then_some(all);
            }
            if count > PAGE {
                return None;
            }
        }
        None
    }

    /// Asks for every page of a list. `None` unless it is complete: as many as were
    /// announced, each time the same number, and each one once.
    fn get_all(&self, path: &str, key: &str) -> Option<Vec<Value>> {
        let mut all: Vec<Value> = Vec::new();
        let mut announced = None;
        for page in 1..=MOST_PAGES {
            let mut answer = self.get(&format!("{path}&per_page={PAGE}&page={page}"))?;
            let total = answer["total_count"].as_u64()?;
            if *announced.get_or_insert(total) != total {
                return None;
            }
            let Value::Array(items) = answer[key].take() else {
                return None;
            };
            let is_last = items.is_empty();
            all.extend(items);
            if all.len() as u64 >= total || is_last {
                let is_complete = all.len() as u64 == total && is_each_once(&all);
                return is_complete.then_some(all);
            }
        }
        None
    }
}

/// Whether each entry has a number, and no two of them the same.
fn is_each_once(entries: &[Value]) -> bool {
    let ids: Option<BTreeSet<u64>> = entries.iter().map(|entry| entry["id"].as_u64()).collect();
    ids.is_some_and(|ids| ids.len() == entries.len())
}
