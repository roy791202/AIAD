//! Whether the Owner approved a grant, just as it is.
//!
//! The Owner approves with a review of a pull request that changes one file, and this file
//! holds the grant. `approval_ref` tells which review of which commit. All of it is read anew
//! each time, so an approval that was taken back does not count any more, and nor does one of
//! an earlier commit or of another version of the grant.
//!
//! A grant is revoked in the same way, with another file.
//!
//! What cannot be read or is not clear is an error, and nobody has a grant by it. No error
//! repeats what the platform or the grant says.
use super::cmd::{GRANT_FILE, REVOCATION_FILE};
use super::content::content_of;
use super::pull::{path_of, Pull, Review};
use super::read::Reader;
use super::text::{is_commit, parsed};
use crate::adapters::seam::{CommandRunner, SecretSource};
use crate::core::contracts::{FieldValue, GateState, Grant, IdentityStatus};
use crate::ports::{IdentityPort, PortError};
use serde_json::Value;
use std::sync::Arc;

/// Much more than a grant or a revocation needs.
const MAX_BYTES: usize = 16 * 1024;

/// Who may issue and approve grants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Owner {
    /// As grants name their issuer.
    pub name: String,
    /// Number of the account. Its name proves nothing.
    pub account: u64,
}

pub struct GitHubIdentity {
    runner: Arc<dyn CommandRunner + Send + Sync>,
    secrets: Arc<dyn SecretSource + Send + Sync>,
    repository: String,
    owner: Owner,
}

impl GitHubIdentity {
    /// `repository` is the one with the pull requests in which grants are approved.
    pub fn new(
        runner: Arc<dyn CommandRunner + Send + Sync>,
        secrets: Arc<dyn SecretSource + Send + Sync>,
        repository: impl Into<String>,
        owner: Owner,
    ) -> Self {
        Self {
            runner,
            secrets,
            repository: repository.into(),
            owner,
        }
    }
}

impl IdentityPort for GitHubIdentity {
    /// One act proves both: it is the issuer who approves.
    fn verify(&self, grant: &Grant) -> Result<IdentityStatus, PortError> {
        let is_approved = self.is_approved(grant);
        let is_approved = is_approved.ok_or_else(|| {
            PortError::Unavailable("it is not known whether the grant is approved".into())
        })?;
        Ok(IdentityStatus {
            verified_issuer: is_approved,
            verified_approval: is_approved,
        })
    }
}

impl GitHubIdentity {
    /// `None` if that cannot be told.
    fn is_approved(&self, grant: &Grant) -> Option<bool> {
        if grant.issuer != self.owner.name {
            return Some(false);
        }
        let content = self.approved(&grant.approval_ref, GRANT_FILE, &grant.subject)?;
        let approved = content.and_then(|file| approved_grant(&file, &grant.approval_ref));
        Some(approved.as_ref() == Some(grant))
    }

    /// The fields of the revocation that the Owner approved with this review, in the same way
    /// as a grant. `None` if there is no such approval. It is for the registry to compare
    /// them; `grant` is the one that is to be revoked.
    ///
    /// Without one, nobody is known as whoever asks for its merges, and only that the name of
    /// the Owner is not theirs is left out. A revocation can only take permission away. It
    /// still has to be the account of the Owner, and not the author of the pull request.
    pub fn approved_revocation(
        &self,
        approval_ref: &str,
        grant: Option<&Grant>,
    ) -> Result<Option<Vec<(String, FieldValue)>>, PortError> {
        // No account has an empty name.
        let subject = grant.map_or("", |grant| &grant.subject);
        let content = self.approved(approval_ref, REVOCATION_FILE, subject);
        let content = content.ok_or_else(|| {
            PortError::Unavailable("it is not known whether the revocation is approved".into())
        })?;
        Ok(content.and_then(|file| fields_of(&file)))
    }

    /// What `file` holds in the commit that the Owner approved with this review, if the pull
    /// request does nothing else. `None` if that cannot be told, and `Some(None)` if there is
    /// no such approval.
    fn approved(&self, approval_ref: &str, file: &str, subject: &str) -> Option<Option<Vec<u8>>> {
        let Some(approval) = Approval::named_by(approval_ref) else {
            return Some(None);
        };
        let api = Reader::new(&*self.runner, &*self.secrets)?;
        let (repository, commit) = (&self.repository, &approval.commit);
        let address = path_of(repository, approval.pull);
        let read = || Pull::from(&api.get(&address)?, repository, approval.pull);
        // Closed without a merge, it was turned down.
        let is_right = |pull: &Pull| {
            pull.head == *commit && (pull.is_open || pull.is_merged) && pull.changed_files == 1
        };
        let pull = read()?;
        if !is_right(&pull) {
            return Some(None);
        }
        let files = api.get(&format!("{address}/files?per_page=100&page=1"))?;
        let answer = api.get(&format!("repos/{repository}/contents/{file}?ref={commit}"))?;
        let content = content_of(&answer, repository, file, commit, MAX_BYTES)?;
        let reviews = api.get_list(&format!("{address}/reviews"))?;
        let reviews = Review::all(&reviews, repository, approval.pull, commit)?;
        // Neither a robot nor whoever opened the pull request.
        let latest = Review::latest(&reviews, |account| {
            account.is_source(self.owner.account, "User", pull.author, subject)
        });
        let is_approved = latest.iter().any(|review| review.id == approval.review)
            && latest.iter().all(|r| r.state == GateState::Passed);
        // Looked at once more, as a commit can have been added while all this was read.
        let is_same = is_right(&read()?);
        let is_approved = is_same && is_approved && is_only(file, files.as_array()?);
        Some(is_approved.then_some(content))
    }
}

/// Which review of which commit.
struct Approval {
    pull: u64,
    review: u64,
    commit: String,
}

impl Approval {
    /// There is one way to write it, `pull/7/review/12/commit/<commit>`.
    fn named_by(reference: &str) -> Option<Self> {
        let parts: Vec<&str> = reference.split('/').collect();
        let ["pull", pull, "review", review, "commit", commit] = parts[..] else {
            return None;
        };
        let number = |text: &str| text.parse().ok().filter(|number| *number > 0);
        let approval = Self {
            pull: number(pull)?,
            review: number(review)?,
            commit: Some(commit).filter(|text| is_commit(text))?.to_owned(),
        };
        (approval.reference() == reference).then_some(approval)
    }

    fn reference(&self) -> String {
        let (pull, review, commit) = (self.pull, self.review, &self.commit);
        format!("pull/{pull}/review/{review}/commit/{commit}")
    }
}

/// Whether the pull request writes this file and does nothing else, so that the Owner sees
/// what is approved.
fn is_only(name: &str, files: &[Value]) -> bool {
    let [file] = files else {
        return false;
    };
    let is_written = ["added", "modified"].iter().any(|s| file["status"] == *s);
    is_written && file["filename"] == name
}

/// The grant in the file, with the reference that it was asked about by: the number of a
/// review is only known afterwards, so the file must not name one. `None` unless each of the
/// other fields is there once, and nothing else.
fn approved_grant(content: &[u8], approval_ref: &str) -> Option<Grant> {
    let mut fields = fields_of(content)?;
    let approval_ref = FieldValue::Text(approval_ref.to_owned());
    fields.push(("approval_ref".to_owned(), approval_ref));
    Grant::from_fields(&fields).ok()
}

/// The fields of the one object in the file, each of them written once.
fn fields_of(content: &[u8]) -> Option<Vec<(String, FieldValue)>> {
    let file = parsed(std::str::from_utf8(content).ok()?)?;
    let fields = file.as_object()?.iter().map(|(name, value)| {
        let value = match (value, value.as_i64()) {
            (Value::String(text), _) => FieldValue::Text(text.clone()),
            (_, Some(number)) => FieldValue::Integer(number),
            _ => FieldValue::Other,
        };
        (name.clone(), value)
    });
    Some(fields.collect())
}
