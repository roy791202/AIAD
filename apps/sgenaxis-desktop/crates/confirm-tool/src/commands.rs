//! The only commands of this tool: reads of the addresses below. Everything is compared as a
//! whole. The list is its own; that of the engine is another one.
use crate::text::{is_commit, is_number, is_plain_path, is_repository, is_workflow};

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

/// The policy says what the gates go by, and is read from here alone.
const POLICY_HEAD: &str = "repos/roy791202/AIAD/git/ref/heads/main";
const POLICY_FILE: &str = "repos/roy791202/AIAD/contents/apps/sgenaxis-desktop/crates/\
    authority/settings/merge_policy.json?ref=";

pub fn is_allowed(program: &str, args: &[&str]) -> bool {
    let Some((path, options)) = args.split_last() else {
        return false;
    };
    program == "gh" && options == READ && is_known(path).unwrap_or(false)
}

/// The arguments that read this address.
pub(crate) fn read(path: &str) -> Vec<&str> {
    READ.into_iter().chain([path]).collect()
}

/// `None` is as good as `false`: a part is missing.
fn is_known(path: &str) -> Option<bool> {
    if path == POLICY_HEAD || path.strip_prefix(POLICY_FILE).is_some_and(is_commit) {
        return Some(true);
    }
    let path = path.strip_prefix("repos/")?;
    let (path, query) = match path.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (path, None),
    };
    let mut parts = path.splitn(3, '/');
    let repository = format!("{}/{}", parts.next()?, parts.next()?);
    let what = parts.next()?;
    if !is_repository(&repository) {
        return None;
    }
    let Some(query) = query else {
        let is_pull = what.strip_prefix("pulls/").is_some_and(is_number);
        let is_head = what.strip_prefix("git/ref/heads/");
        return Some(is_pull || is_head.is_some_and(is_plain_path));
    };
    if let Some(file) = what.strip_prefix("contents/") {
        return Some(is_workflow(file) && is_commit(query.strip_prefix("ref=")?));
    }
    let steps: Vec<&str> = what.split('/').collect();
    Some(match steps[..] {
        ["pulls"] => {
            let (head, page) = query.strip_prefix("state=all&head=")?.split_once('&')?;
            let (owner, branch) = head.split_once(':')?;
            is_plain_path(owner) && !owner.contains('/') && is_plain_path(branch) && is_page(page)
        }
        ["pulls", number, "files"] | ["issues", number, "events" | "timeline"] => {
            is_number(number) && is_page(query)
        }
        ["activity"] => {
            let (branch, rest) = query.strip_prefix("ref=refs/heads/")?.split_once('&')?;
            let kinds = ["force_push", "branch_deletion"];
            let is_kind = |kind| rest == format!("activity_type={kind}&per_page=100");
            is_plain_path(branch) && kinds.into_iter().any(is_kind)
        }
        ["compare", range] => {
            let (from, to) = range.split_once("...")?;
            is_commit(from) && is_commit(to) && is_page(query)
        }
        ["commits", commit] => is_commit(commit) && is_page(query),
        ["git", "trees", commit] => is_commit(commit) && query == "recursive=1",
        ["actions", "runs"] => {
            let commit = query.strip_prefix("event=pull_request&head_sha=")?;
            let (commit, page) = commit.split_once('&')?;
            is_commit(commit) && is_page(page)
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
