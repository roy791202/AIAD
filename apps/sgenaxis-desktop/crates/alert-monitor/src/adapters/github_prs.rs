//! The list of pull requests (PD-ALERT-BRANCH-PR-01), read with `gh api`.
//!
//! Only GET. The token goes to the runner and nowhere else, and nothing that `gh` or
//! GitHub said is repeated: every error is a fixed text.
use crate::adapters::github::GhRunner;
use crate::ports::{PortError, PullPage, PullRequest, PullRequestPort, PullState};
use serde_json::Value;
use std::fmt;
use std::time::Duration;

/// The most that GitHub gives at once.
const PER_PAGE: usize = 100;

/// Pull requests of one repository.
pub struct GhPulls<R: GhRunner> {
    runner: R,
    token: Option<String>,
    repo: String,
}

impl<R: GhRunner> GhPulls<R> {
    /// `repo` is `owner/name`.
    pub fn new(runner: R, token: Option<String>, repo: &str) -> Self {
        Self {
            runner,
            token: token.filter(|t| !t.is_empty()),
            repo: repo.into(),
        }
    }
}

impl<R: GhRunner> fmt::Debug for GhPulls<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("GhPulls")
    }
}

impl<R: GhRunner> PullRequestPort for GhPulls<R> {
    fn pulls(
        &self,
        branch: Option<&str>,
        page: u32,
        limit: Duration,
    ) -> Result<PullPage, PortError> {
        let unavailable = |why: &str| PortError::Unavailable(why.into());
        let token = self.token.as_deref();
        let token = token.ok_or_else(|| unavailable("GitHub token not set"))?;
        let owner = owner_of(&self.repo);
        let owner = owner.ok_or_else(|| unavailable("GitHub repository not configured"))?;
        let head = branch.map_or(String::new(), |b| format!("&head={owner}:{}", encoded(b)));
        let path = format!(
            "repos/{}/pulls?state=all&sort=updated&direction=desc{head}&per_page={PER_PAGE}&page={page}",
            self.repo
        );
        let args = ["api", "--method", "GET", &path];
        let text = self
            .runner
            .run_within(&args, token, limit)
            .map_err(|_| unavailable("GitHub did not list the pull requests"))?;
        let list: Option<Vec<Value>> = serde_json::from_str(&text).ok();
        let is_last = list.as_ref().is_some_and(|l| l.len() < PER_PAGE);
        // One that cannot be understood could be the one that matters.
        let pulls = list.and_then(|l| l.iter().map(pull_request).collect());
        let pulls = pulls.ok_or_else(|| unavailable("GitHub returned an unexpected list"))?;
        Ok(PullPage { pulls, is_last })
    }
}

/// The owner in `owner/name`, if it is such a name and nothing else.
fn owner_of(repo: &str) -> Option<&str> {
    let is_name = |part: &str| {
        let known = |c: char| c.is_ascii_alphanumeric() || "-_.".contains(c);
        !part.is_empty() && !part.starts_with('.') && part.chars().all(known)
    };
    let (owner, name) = repo.split_once('/')?;
    (is_name(owner) && is_name(name)).then_some(owner)
}

/// `text` as a value in the query of an address.
fn encoded(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn pull_request(item: &Value) -> Option<PullRequest> {
    let text = |value: &Value| value.as_str().map(String::from);
    let head = item.get("head")?;
    let head_sha = text(head.get("sha")?)?;
    let is_id = head_sha.len() >= 40 && head_sha.bytes().all(|b| b.is_ascii_hexdigit());
    // `null` if it is not merged; without the key nothing is known.
    let merged_at = item.get("merged_at")?;
    let state = match (item.get("state")?.as_str()?, merged_at.is_null()) {
        ("open", true) => PullState::Open,
        ("closed", true) => PullState::Closed,
        ("closed", false) => PullState::Merged,
        _ => return None,
    };
    let head_repo = match head.get("repo")? {
        Value::Null => None,
        repo => Some(text(repo.get("full_name")?)?),
    };
    is_id.then_some(PullRequest {
        number: item.get("number")?.as_u64()?,
        title: text(item.get("title")?)?,
        state,
        draft: item.get("draft")?.as_bool()?,
        branch: text(head.get("ref")?)?,
        head_sha,
        head_repo,
        base_repo: text(item.get("base")?.get("repo")?.get("full_name")?)?,
        updated_at: text(item.get("updated_at")?)?,
    })
}
