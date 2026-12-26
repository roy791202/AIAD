//! Merges one pull request on GitHub through `gh`: the one designated executor besides the
//! fake (D-P3-6). It starts nothing itself; whoever runs the program is handed in.
//!
//! One narrow command, sent at most once and always with the expected head. The command has
//! no place for the target branch, so the pull request is read again right before; what
//! changes after that can only be noticed afterwards.
//!
//! A refusal is told apart from an unknown end only if the program says so in words that are
//! known here, and the pull request, read once more, agrees. New words are an unknown end.
use super::cmd::is_allowed;
use super::pull::{merge_id, path_of, Pull};
use super::text::{is_commit, is_repository, parsed};
use crate::adapters::seam::{CommandOutput, CommandRunner, Secret, SecretSource};
use crate::core::contracts::AuthorizedMerge;
use crate::ports::{MergeExecutorPort, MergeReceipt, PortError};

pub struct GitHubMergeExecutor<'a> {
    runner: &'a dyn CommandRunner,
    secrets: &'a dyn SecretSource,
}

impl<'a> GitHubMergeExecutor<'a> {
    pub fn new(runner: &'a dyn CommandRunner, secrets: &'a dyn SecretSource) -> Self {
        Self { runner, secrets }
    }

    fn send(&self, args: &[&str], secret: &Secret) -> Result<CommandOutput, PortError> {
        let program = "gh";
        if !is_allowed(program, args) {
            return Err(PortError::Rejected("not a command on the list".to_owned()));
        }
        self.runner.run(program, args, Some(secret))
    }

    /// The pull request as it is now. `None` whatever went wrong.
    fn pull(&self, (repository, number): (&str, u64), secret: &Secret) -> Option<Pull> {
        let path = path_of(repository, number);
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
            &path,
        ];
        let output = self.send(&args, secret).ok()?;
        if output.exit_code != Some(0) {
            return None;
        }
        Pull::from(&parsed(&output.stdout)?, repository, number)
    }
}

/// Whether it is still as it has to be for the merge to be allowed.
fn is_ready(pull: &Pull, head: &str, target: &str) -> bool {
    pull.head == head
        && pull.base.as_deref() == Some(target)
        && pull.is_open
        && !pull.is_merged
        && !pull.is_draft
        && pull.can_merge == Some(true)
        && pull.merge_state == "clean"
}

/// A refusal that certainly had no effect.
#[derive(Clone, Copy, PartialEq, Eq)]
enum RefusedFor {
    /// The platform did not find the expected head.
    Head,
    /// The pull request may not be merged as it is: either `gh` saw that and did not send it,
    /// or the protection of the platform turned it down.
    State,
}

/// `None` for every end that is not known to be a refusal. The first line counts, and only
/// as a whole: the texts of `gh` 2 for this very pull request, and of the platform. The rules
/// that were violated are on further lines and can be any; only the end of them is known.
fn refusal(output: &CommandOutput, (repository, number): (&str, u64)) -> Option<RefusedFor> {
    if output.exit_code != Some(1) {
        return None;
    }
    let said = output.stderr.lines().next()?;
    if said == HEAD_CHANGED {
        return Some(RefusedFor::Head);
    }
    let is_of_merge = output.stderr.trim_end().ends_with(OF_THE_MERGE);
    if said == NOT_REVIEWED || (said == AGAINST_RULES && is_of_merge) {
        return Some(RefusedFor::State);
    }
    let start = format!("X Pull request {repository}#{number} is not mergeable: ");
    let why = said.strip_prefix(&start)?.strip_suffix('.')?;
    NOT_MERGEABLE.contains(&why).then_some(RefusedFor::State)
}

const NOT_KNOWN: &str = "it is not known whether the merge was done";
const HEAD_CHANGED: &str =
    "GraphQL: Head branch was modified. Review and try the merge again. (mergePullRequest)";
const NOT_REVIEWED: &str = "GraphQL: At least 1 approving review is required by reviewers with write access. (mergePullRequest)";
const AGAINST_RULES: &str = "GraphQL: Repository rule violations found";
const OF_THE_MERGE: &str = "(mergePullRequest)";
const NOT_MERGEABLE: [&str; 3] = [
    "the base branch policy prohibits the merge",
    "the head branch is not up to date with the base branch",
    "the merge commit cannot be cleanly created",
];

impl MergeExecutorPort for GitHubMergeExecutor<'_> {
    fn apply_merge(&mut self, operation: AuthorizedMerge) -> Result<MergeReceipt, PortError> {
        // Fixed texts only: what the program prints is not repeated anywhere.
        let not_sent = |why: &str| PortError::Rejected(why.to_owned());
        let unknown = |why: &str| PortError::Unavailable(why.to_owned());
        let pull = (operation.repository(), operation.pr_number());
        let (head, target) = (operation.expected_head_sha(), operation.target());
        if !is_commit(head) || !is_repository(pull.0) {
            return Err(not_sent("not a merge that can be asked for exactly"));
        }
        let secret = self.secrets.secret();
        let secret = secret.map_err(|_| not_sent("no credential for the merge"))?;
        let now = self.pull(pull, &secret);
        if !now.is_some_and(|now| is_ready(&now, head, target)) {
            return Err(not_sent("the pull request is not as it was allowed"));
        }
        let number = pull.1.to_string();
        let repository = format!("github.com/{}", pull.0);
        let args = [
            "pr",
            "merge",
            &number,
            "--repo",
            &repository,
            "--squash",
            "--match-head-commit",
            head,
        ];
        let output = match self.send(&args, &secret) {
            Ok(output) => output,
            Err(PortError::Rejected(_)) => return Err(not_sent("the merge was not started")),
            Err(PortError::Unavailable(_)) => return Err(unknown(NOT_KNOWN)),
        };
        if output.exit_code != Some(0) {
            let refused = refusal(&output, pull).ok_or_else(|| unknown(NOT_KNOWN))?;
            // Still open, and the head is as the refusal says.
            let is_certain = self.pull(pull, &secret).is_some_and(|now| {
                let is_moved = now.head != head;
                now.is_open && !now.is_merged && is_moved == (refused == RefusedFor::Head)
            });
            return Err(if is_certain {
                not_sent("the platform refused the merge")
            } else {
                unknown(NOT_KNOWN)
            });
        }
        // The command does not tell what it did, and also ends well when it only queued it.
        let now = self.pull(pull, &secret);
        let commit = now.as_ref().and_then(|now| now.merged(head, target));
        let commit = commit.ok_or_else(|| unknown("the merge could not be confirmed"))?;
        Ok(MergeReceipt {
            merge_sha: commit.to_owned(),
            target: target.to_owned(),
            external_operation_id: merge_id(commit),
        })
    }
}
