//! The only commands that may be run on the platform: one narrow merge, and reads of the
//! addresses below. Everything is compared as a whole, so there is no spelling of another
//! option, no second value and no other order that would do.
//!
//! What asks for a command checks it here, and so has to whatever starts the program: what
//! is not on this list is not to be started. That one also has to keep settings of `gh` that
//! come from its environment or its configuration away from the program; an argument cannot.
use super::text::{is_commit, is_plain_path, is_repository};

/// Named in full, so that no setting on the machine can turn it into something else.
const READ: [&str; 9] = [
    "api",
    "--method",
    "GET",
    "--hostname",
    "github.com",
    "--header",
    "Accept: application/vnd.github+json",
    "--header",
    "X-GitHub-Api-Version: 2022-11-28",
];

/// The policy of the engine itself. Of this file and the next two the content is read, and
/// of no other.
const POLICY_FILE: &str = "apps/sgenaxis-desktop/crates/authority/settings/merge_policy.json";

/// What the Owner approves, in a pull request of its own.
pub(super) const GRANT_FILE: &str =
    "apps/sgenaxis-desktop/crates/authority/settings/merge_grant.json";

/// What the Owner takes back, in a pull request of its own as well.
pub(super) const REVOCATION_FILE: &str =
    "apps/sgenaxis-desktop/crates/authority/settings/merge_revocation.json";

/// Whose credential it is.
pub(super) const ACCOUNT: &str = "user";

pub fn is_allowed(program: &str, args: &[&str]) -> bool {
    program == "gh" && (is_merge(args) || is_read(args))
}

/// The arguments that read this address.
pub(super) fn read(path: &str) -> Vec<&str> {
    READ.into_iter().chain([path]).collect()
}

fn is_merge(args: &[&str]) -> bool {
    let ["pr", "merge", number, "--repo", repository, "--squash", "--match-head-commit", head] =
        args
    else {
        return false;
    };
    let repository = repository.strip_prefix("github.com/");
    is_number(number) && repository.is_some_and(is_repository) && is_commit(head)
}

fn is_read(args: &[&str]) -> bool {
    let Some((path, options)) = args.split_last() else {
        return false;
    };
    options == READ && is_known(path).unwrap_or(false)
}

/// `None` is as good as `false`: a part is missing.
fn is_known(path: &str) -> Option<bool> {
    if path == ACCOUNT {
        return Some(true);
    }
    let path = path.strip_prefix("repos/")?;
    let (path, query) = match path.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (path, None),
    };
    let mut parts = path.splitn(3, '/');
    let repository = format!("{}/{}", parts.next()?, parts.next()?);
    if !is_repository(&repository) {
        return None;
    }
    let Some(what) = parts.next() else {
        return Some(query.is_none());
    };
    let Some(query) = query else {
        let number = what.strip_prefix("pulls/");
        return Some(what == "git/ref/heads/main" || number.is_some_and(is_number));
    };
    if let Some(file) = what.strip_prefix("contents/") {
        let is_listed = [POLICY_FILE, GRANT_FILE, REVOCATION_FILE].contains(&file);
        return Some(is_listed && is_commit(query.strip_prefix("ref=")?));
    }
    let steps: Vec<&str> = what.split('/').collect();
    Some(match steps[..] {
        ["pulls", number, "files" | "reviews"] => is_number(number) && is_page(query),
        ["commits", commit, "statuses"] => is_commit(commit) && is_page(query),
        ["rules", "branches", branch] => is_branch(branch) && query == "per_page=100",
        ["compare", range] => {
            let (base, head) = range.split_once("...")?;
            is_commit(base) && is_commit(head) && query == "per_page=1&page=2"
        }
        ["git", "trees", commit] => is_commit(commit) && query == "recursive=1",
        ["actions", "runs"] => {
            let (event, rest) = query.strip_prefix("event=")?.split_once("&head_sha=")?;
            let (commit, page) = rest.split_once('&')?;
            matches!(event, "pull_request" | "push") && is_commit(commit) && is_page(page)
        }
        ["actions", "runs", run, "jobs"] => {
            is_number(run) && is_page(query.strip_prefix("filter=latest&")?)
        }
        _ => false,
    })
}

fn is_page(query: &str) -> bool {
    let page = query.strip_prefix("per_page=100&page=");
    page.is_some_and(is_number)
}

/// Written the way a number is printed, and not zero.
fn is_number(text: &str) -> bool {
    text.parse::<u64>()
        .is_ok_and(|number| number > 0 && number.to_string() == text)
}

/// The name of a branch, taken from between two `/` of an address: only its own `/` is written in another way.
fn is_branch(text: &str) -> bool {
    is_plain_path(&text.replace("%2F", "/"))
}
