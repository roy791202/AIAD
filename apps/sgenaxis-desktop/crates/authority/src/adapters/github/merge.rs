//! Merges one pull request on GitHub through `gh`: the one designated executor besides the
//! fake (D-P3-6). It starts nothing itself; whoever runs the program is handed in.
//!
//! One narrow command, sent at most once and always with the expected head. The command has
//! no place for the target branch, so the target can only be compared afterwards; reading it
//! again right before is up to PD-P3-DA-MERGE-03, as is telling which failures certainly had
//! no effect. Until then every end but a zero is uncertain once the program was started.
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
        self.runner.run("gh", args, Some(secret))
    }

    /// What was merged, as the platform shows it. The command itself does not tell, and also
    /// ends well when the merge is only queued. `None` unless it is clearly this merge.
    fn receipt(
        &self,
        (repository, number): (&str, u64),
        (head, target): (&str, &str),
        secret: &Secret,
    ) -> Option<MergeReceipt> {
        let path = format!("repos/{repository}/pulls/{number}");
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
        let pull = parsed(&output.stdout)?;
        let is_ours = pull["number"].as_u64()? == number
            && pull["base"]["repo"]["full_name"].as_str()? == repository
            && pull["head"]["sha"].as_str()? == head
            && pull["base"]["ref"].as_str()? == target
            && pull["merged"].as_bool()?;
        let commit = pull["merge_commit_sha"].as_str()?;
        (is_ours && is_commit(commit)).then(|| MergeReceipt {
            merge_sha: commit.to_owned(),
            target: target.to_owned(),
            external_operation_id: format!("github-merge-{commit}"),
        })
    }
}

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
        match self.send(&args, &secret) {
            Ok(output) if output.exit_code == Some(0) => {}
            Err(PortError::Rejected(_)) => return Err(not_sent("the merge was not started")),
            _ => return Err(unknown("it is not known whether the merge was done")),
        }
        self.receipt(pull, (head, target), &secret)
            .ok_or_else(|| unknown("the merge could not be confirmed"))
    }
}
