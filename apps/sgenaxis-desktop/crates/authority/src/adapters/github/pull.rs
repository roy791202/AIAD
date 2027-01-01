//! What the platform shows of one pull request. No access to anything.
use super::text::{address_part, is_commit, is_plain_path, time_of};
use crate::core::contracts::GateState;
use serde_json::Value;

/// Address of a pull request.
pub(super) fn path_of(repository: &str, number: u64) -> String {
    format!("repos/{repository}/pulls/{number}")
}

/// The name of a merge in the records, whoever reads it.
pub(super) fn merge_id(commit: &str) -> String {
    format!("github-merge-{commit}")
}

/// A pull request as it was shown at one moment.
pub(super) struct Pull {
    pub(super) head: String,
    /// Number of the account that opened it. `None` when that cannot be told.
    pub(super) author: Option<u64>,
    /// `None` when the name is one that this adapter does not pass on.
    pub(super) base: Option<String>,
    /// The commit of the base, which can have gone on since the branch left it.
    pub(super) base_head: String,
    pub(super) is_open: bool,
    pub(super) is_draft: bool,
    pub(super) is_merged: bool,
    /// The commit that the merge made. Before a merge the platform shows one that is only a
    /// trial, so it is left out then.
    merge_commit: Option<String>,
    /// `None` while the platform is still working it out.
    pub(super) can_merge: Option<bool>,
    pub(super) merge_state: String,
    pub(super) changed_files: u64,
}

impl Pull {
    /// `None` unless it is clearly the one that was asked for.
    pub(super) fn from(pull: &Value, repository: &str, number: u64) -> Option<Self> {
        let is_asked_for = pull["number"].as_u64()? == number
            && pull["base"]["repo"]["full_name"].as_str()? == repository;
        let head = pull["head"]["sha"].as_str()?;
        let base = pull["base"]["ref"].as_str()?;
        let base_head = pull["base"]["sha"].as_str().filter(|sha| is_commit(sha))?;
        let can_merge = pull.get("mergeable")?;
        if !is_asked_for || !is_commit(head) || !(can_merge.is_null() || can_merge.is_boolean()) {
            return None;
        }
        let is_merged = pull["merged"].as_bool()?;
        let merge_commit = pull["merge_commit_sha"].as_str();
        let merge_commit = merge_commit.filter(|sha| is_merged && is_commit(sha));
        Some(Self {
            head: head.to_owned(),
            author: pull["user"]["id"].as_u64(),
            base: is_plain_path(base).then(|| base.to_owned()),
            base_head: base_head.to_owned(),
            is_open: pull["state"].as_str()? == "open",
            is_draft: pull["draft"].as_bool()?,
            is_merged,
            merge_commit: merge_commit.map(str::to_owned),
            can_merge: can_merge.as_bool(),
            merge_state: pull["mergeable_state"].as_str()?.to_owned(),
            changed_files: pull["changed_files"].as_u64()?,
        })
    }

    /// The commit that the merge made, if it is this head that went into this branch.
    pub(super) fn merged(&self, head: &str, target: &str) -> Option<&str> {
        let is_ours = self.head == head && self.base.as_deref() == Some(target);
        self.merge_commit
            .as_deref()
            .filter(|_| is_ours && !self.is_open)
    }

    pub(super) fn no_conflicts(&self) -> GateState {
        match (self.can_merge, self.merge_state.as_str()) {
            _ if !self.is_open => GateState::Unknown,
            (Some(false), _) => GateState::Failed,
            (Some(true), state) if !matches!(state, "dirty" | "unknown") => GateState::Passed,
            _ => GateState::Unknown,
        }
    }

    pub(super) fn protection(&self, is_waiting: bool, is_ruled: bool) -> GateState {
        match self.merge_state.as_str() {
            _ if !self.is_open => GateState::Unknown,
            _ if self.is_draft => GateState::Failed,
            // A check that still runs holds the merge back as well, so this is no refusal.
            "blocked" | "unstable" if is_waiting => GateState::Pending,
            "blocked" | "behind" => GateState::Failed,
            "clean" if is_ruled && self.can_merge == Some(true) => GateState::Passed,
            _ => GateState::Unknown,
        }
    }
}

/// Who wrote something on the platform.
pub(super) struct Account<'a> {
    id: u64,
    kind: &'a str,
    login: &'a str,
}

impl<'a> Account<'a> {
    pub(super) fn from(account: &'a Value) -> Option<Self> {
        Some(Self {
            id: account["id"].as_u64()?,
            kind: account["type"].as_str()?,
            login: account["login"].as_str()?,
        })
    }

    /// Whether it is that account and can vouch for the pull request: neither its author,
    /// who has to be known for that, nor whoever asks for the merge. The name is no proof
    /// of anything, so it is only used to turn someone down.
    pub(super) fn is_source(
        &self,
        id: u64,
        kind: &str,
        author: Option<u64>,
        subject: &str,
    ) -> bool {
        (self.id, self.kind) == (id, kind)
            && author.is_some_and(|author| author != id)
            && !self.login.eq_ignore_ascii_case(subject)
    }
}

/// The worst one decides, and without any there is no evidence.
pub(super) fn worst(states: impl Iterator<Item = GateState>) -> GateState {
    let order = [
        GateState::Failed,
        GateState::Unknown,
        GateState::Pending,
        GateState::Passed,
    ];
    let place = |state: &GateState| order.iter().position(|one| one == state);
    states.min_by_key(place).unwrap_or(GateState::Unknown)
}

/// What one reviewer said, unless it leaves what was said before as it is.
pub(super) struct Review<'a> {
    pub(super) id: u64,
    account: Account<'a>,
    time: &'a str,
    pub(super) state: GateState,
}

impl<'a> Review<'a> {
    /// All of them, of this pull request. `None` when the answer is not clear.
    pub(super) fn all(
        answer: &'a [Value],
        repository: &str,
        number: u64,
        head: &str,
    ) -> Option<Vec<Self>> {
        let mut said = Vec::new();
        for review in answer {
            let address = review["pull_request_url"].as_str()?;
            if address_part(address, repository, "pulls")? != number.to_string() {
                return None;
            }
            let state = match review["state"].as_str()? {
                "APPROVED" if review["commit_id"].as_str() == Some(head) => GateState::Passed,
                // Of another commit, or taken back.
                "APPROVED" | "DISMISSED" => GateState::Unknown,
                // Stays so after a push, until it is taken back.
                "CHANGES_REQUESTED" => GateState::Failed,
                // Leaves what was said before as it is.
                "COMMENTED" | "PENDING" => continue,
                _ => return None,
            };
            said.push(Self {
                id: review["id"].as_u64()?,
                account: Account::from(&review["user"])?,
                time: time_of(&review["submitted_at"])?,
                state,
            });
        }
        Some(said)
    }

    /// The last ones of an account. The number does not tell the order: it is given when a
    /// review is begun. So there are several if they are of the same second.
    pub(super) fn latest<'s>(
        said: &'s [Self],
        is_source: impl Fn(&Account<'a>) -> bool,
    ) -> Vec<&'s Self> {
        let of_source = said.iter().filter(|review| is_source(&review.account));
        let last = of_source.clone().map(|review| review.time).max();
        of_source
            .filter(|review| Some(review.time) == last)
            .collect()
    }
}
