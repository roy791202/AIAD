//! Looks at the credential before anything is done with it, once for each repository.
//!
//! The platform has no way to list what a token of this kind was given, so this sees only
//! part of it: the rights on the repository. More than writing is refused. Any other right,
//! and other repositories that the token may reach, it cannot see; whoever makes the token
//! has to leave them out.
use super::cmd::{is_allowed, read};
use super::text::{is_repository, parsed};
use crate::adapters::seam::{CommandRunner, SecretSource};
use crate::ports::PortError;
use serde_json::Value;

/// All that a merge and the reads before it can need.
const ENOUGH: [&str; 3] = ["pull", "triage", "push"];
/// To be denied in so many words.
const TOO_MUCH: [&str; 2] = ["admin", "maintain"];

/// `Rejected` if it may do more than it needs, `Unavailable` if that cannot be told. After
/// either of them it is not to be used.
pub fn check_credential(
    runner: &dyn CommandRunner,
    secrets: &dyn SecretSource,
    repository: &str,
) -> Result<(), PortError> {
    let unclear = || PortError::Unavailable("it is not known what the credential may do".into());
    if !is_repository(repository) {
        return Err(unclear());
    }
    let secret = secrets.secret().map_err(|_| unclear())?;
    let (program, path) = ("gh", format!("repos/{repository}"));
    let args = read(&path);
    if !is_allowed(program, &args) {
        return Err(unclear());
    }
    let output = runner.run(program, &args, Some(&secret));
    let output = output.map_err(|_| unclear())?;
    let answer = Some(output).filter(|output| output.exit_code == Some(0));
    let answer = answer.and_then(|output| parsed(&output.stdout));
    let answer = answer.filter(|answer| answer["full_name"] == repository);
    let is_enough = answer.and_then(|answer| has_no_more_than_enough(&answer["permissions"]));
    match is_enough {
        Some(true) => Ok(()),
        Some(false) => Err(PortError::Rejected(
            "the credential may do more than it needs".into(),
        )),
        None => Err(unclear()),
    }
}

/// `None` unless every right is clearly given or not.
fn has_no_more_than_enough(rights: &Value) -> Option<bool> {
    let rights = rights.as_object()?;
    if !TOO_MUCH.iter().all(|right| rights.contains_key(*right)) {
        return None;
    }
    let mut is_enough = true;
    for (right, is_given) in rights {
        is_enough &= !is_given.as_bool()? || ENOUGH.contains(&right.as_str());
    }
    Some(is_enough)
}
