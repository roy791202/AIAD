//! Git write gate + credential redaction (PD-GIT-01 / PD-GIT-02).
//!
//! - [`GatedGitWrite`]: default-deny adapter (compose stays safe).
//! - [`redact_credentials`]: strip secrets from error text before surfacing.

use eluslot_ports::{GitWriteApproval, GitWritePort, PortError};

/// Human-readable reason returned by the default write gate.
pub const GIT_WRITE_GATED_MSG: &str =
    "git write gated (default deny; use StdGitWrite/FakeGitWrite with approval)";

/// Returned when approval was not granted for this mutation.
pub const GIT_WRITE_NOT_APPROVED_MSG: &str = "git write requires approval";

/// Reject empty, multi-line, and option-like commit ids before `cherry-pick`.
pub(crate) fn require_cherry_pick_oid(oid: &str) -> Result<(), PortError> {
    if oid.is_empty() {
        return Err(PortError::Other("empty commit oid".into()));
    }
    if oid.contains('\n') || oid.contains('\0') {
        return Err(PortError::Other("commit oid must be a single line".into()));
    }
    if oid.starts_with('-') {
        return Err(PortError::Other(
            "option-like commit oid is out of scope".into(),
        ));
    }
    Ok(())
}

/// Reject empty, option-like, identity, and forbidden git config keys/values.
pub(crate) fn require_config_set(key: &str, value: &str) -> Result<(), PortError> {
    if key.is_empty() {
        return Err(PortError::Other("empty config key".into()));
    }
    if value.is_empty() {
        return Err(PortError::Other("empty config value".into()));
    }
    if config_token_not_single_line(key) || config_token_not_single_line(value) {
        return Err(PortError::Other(
            "config key and value must be a single line".into(),
        ));
    }
    if key.starts_with('-') || value.starts_with('-') {
        return Err(PortError::Other(
            "option-like config key or value is out of scope".into(),
        ));
    }
    if config_key_out_of_scope(key) {
        return Err(PortError::Other(
            "config key is reserved or forbidden; use set_identity for user.name / user.email"
                .into(),
        ));
    }
    Ok(())
}

fn config_token_not_single_line(value: &str) -> bool {
    value.contains('\n') || value.contains('\0')
}

/// Keys that would write identity, credential helpers, rewrite URLs,
/// or include extra config that could inject those later.
pub(crate) fn config_key_out_of_scope(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "user.name" | "user.email" | "credential.helper" | "http.extraheader" | "core.sshcommand"
    ) || lower.starts_with("credential.")
        || lower.starts_with("include.")
        || lower.starts_with("includeif.")
        || (lower.starts_with("http.") && lower.ends_with(".extraheader"))
        || url_rewrite_config_key(&lower)
}

/// `url.*` whose last segment is `insteadOf` or `pushInsteadOf` (any case).
fn url_rewrite_config_key(lower: &str) -> bool {
    if !lower.starts_with("url.") {
        return false;
    }
    matches!(
        lower.rsplit('.').next(),
        Some("insteadof") | Some("pushinsteadof")
    )
}

/// Reject empty, multi-line, and option-like directories before `init`.
pub(crate) fn require_init_dir(dir: &str) -> Result<(), PortError> {
    if dir.is_empty() {
        return Err(PortError::Other("empty init directory".into()));
    }
    if dir.contains('\n') || dir.contains('\0') {
        return Err(PortError::Other(
            "init directory must be a single line".into(),
        ));
    }
    if dir.starts_with('-') {
        return Err(PortError::Other(
            "option-like init directory is out of scope".into(),
        ));
    }
    Ok(())
}

/// Reject empty, multi-line, and option-like branch names before `merge`.
pub(crate) fn require_merge_branch(branch: &str) -> Result<(), PortError> {
    if branch.is_empty() {
        return Err(PortError::Other("empty branch name".into()));
    }
    if branch_name_out_of_scope(branch) {
        return Err(PortError::Other(
            "branch name is out of scope for ff-only merge".into(),
        ));
    }
    Ok(())
}

/// Names that would become flags or mutate remotes / switch HEAD.
pub(crate) fn branch_name_out_of_scope(value: &str) -> bool {
    let t = value.trim();
    let lower = t.to_ascii_lowercase();
    t.starts_with('-')
        || t.contains('\0')
        || t.contains('\n')
        || t.contains(' ')
        || t.ends_with('/')
        || t.contains('\\')
        || t.contains('~')
        || t.contains('^')
        || t.contains(':')
        || t.contains('?')
        || t.contains('*')
        || t.contains('[')
        || lower.contains("..")
        || lower == ".git"
        || lower.contains("/.git/")
        || lower.starts_with(".git/")
        || lower.ends_with("/.git")
        || lower.contains("@{")
        || lower == "head"
        || t.contains("//")
        || matches!(
            lower.as_str(),
            "-c" | "-C"
                | "--force"
                | "-f"
                | "-d"
                | "-D"
                | "-m"
                | "-M"
                | "--move"
                | "--delete"
                | "--set-upstream"
                | "--set-upstream-to"
                | "--unset-upstream"
                | "-u"
                | "--track"
                | "-t"
                | "checkout"
                | "switch"
        )
}

/// Names / URLs that would become flags or widen remote mutations.
pub(crate) fn remote_name_out_of_scope(value: &str) -> bool {
    let t = value.trim();
    let lower = t.to_ascii_lowercase();
    t.starts_with('-')
        || t.contains('\0')
        || t.contains('\n')
        || t.contains(' ')
        || t.contains('\\')
        || t.contains(':')
        || matches!(
            lower.as_str(),
            "-f" | "--force"
                | "--fetch"
                | "-t"
                | "--tags"
                | "--no-tags"
                | "--mirror"
                | "set-url"
                | "prune"
                | "push"
                | "rm"
                | "remove"
                | "rename"
                | "update"
        )
}

/// Tag names that would become flags, bulk push, force, or branch refspecs.
pub(crate) fn tag_name_out_of_scope(value: &str) -> bool {
    let t = value.trim();
    let lower = t.to_ascii_lowercase();
    t.starts_with('-')
        || t.starts_with('+')
        || t.contains('\0')
        || t.contains('\n')
        || t.contains(' ')
        || t.contains('\\')
        || t.contains(':')
        || lower.contains("..")
        || lower.contains("refs/heads/")
        || matches!(
            lower.as_str(),
            "--delete"
                | "-d"
                | "-f"
                | "--force"
                | "--force-with-lease"
                | "push"
                | "--points-at"
                | "--tags"
                | "--all"
                | "--mirror"
                | "head"
        )
}

/// Remote or branch names that would act as a force refspec or an option on the
/// fetch, fetch-prune and pull command lines. Shared with the desktop host.
pub fn fetch_name_out_of_scope(value: &str) -> bool {
    let t = value.trim();
    let lower = t.to_ascii_lowercase();
    t.starts_with('+')
        || t.starts_with('-')
        || t.contains('\0')
        || t.contains('\n')
        || t.contains(' ')
        || lower.contains("+refs/")
        || matches!(
            lower.as_str(),
            "--force"
                | "-f"
                | "--force-with-lease"
                | "--update-head-ok"
                | "--prune"
                | "-p"
                | "--prune-tags"
                | "--all"
                | "--mirror"
                | "--recurse-submodules"
        )
}

const FETCH_REFSPEC_OUT_OF_SCOPE_MSG: &str =
    "fetch refspec is out of scope: only refs/remotes/<same remote>/ may be written (no force, prune, or options)";
const FETCH_REFSPEC_NAME_MSG: &str =
    "fetch refspec has a part that is not a valid ref name (see git check-ref-format; hidden characters are refused too)";

/// Why a caller-supplied fetch refspec is refused, or `None` when it is fine.
/// Shared with the desktop host.
///
/// Accepted: `<src>`, or `<src>:refs/remotes/<remote>/<name>`, with at most one
/// `*` on each side. The prefix must match exactly, so look-alikes cannot leave
/// the namespace whatever characters the rest of the name uses.
pub fn fetch_refspec_refusal(remote: &str, spec: &str) -> Option<&'static str> {
    if spec.starts_with(['+', '-']) {
        return Some(FETCH_REFSPEC_OUT_OF_SCOPE_MSG);
    }
    fetch_mapping_refusal(remote, spec)
}

/// Same rule for a `remote.<name>.fetch` value from the user's git config, where
/// force (`+`) is normal and `^src` only excludes refs.
pub(crate) fn configured_fetch_refspec_refusal(remote: &str, spec: &str) -> Option<&'static str> {
    if let Some(excluded) = spec.strip_prefix('^') {
        return excluded
            .contains(':')
            .then_some(FETCH_REFSPEC_OUT_OF_SCOPE_MSG);
    }
    fetch_mapping_refusal(remote, spec.strip_prefix('+').unwrap_or(spec))
}

fn fetch_mapping_refusal(remote: &str, spec: &str) -> Option<&'static str> {
    let (src, dst) = match spec.split_once(':') {
        Some((src, dst)) => (src, Some(dst)),
        None => (spec, None),
    };
    if !is_ref_pattern(src) {
        return Some(FETCH_REFSPEC_NAME_MSG);
    }
    let Some(dst) = dst else {
        return src.contains('*').then_some(FETCH_REFSPEC_NAME_MSG);
    };
    let name = dst
        .strip_prefix("refs/remotes/")
        .and_then(|rest| rest.strip_prefix(remote))
        .and_then(|rest| rest.strip_prefix('/'))
        // `<remote>/HEAD` is a symbolic ref: writing it moves another ref.
        .filter(|name| !name.eq_ignore_ascii_case("HEAD"));
    match name {
        None => Some(FETCH_REFSPEC_OUT_OF_SCOPE_MSG),
        Some(name) if is_ref_pattern(name) && src.contains('*') == name.contains('*') => None,
        Some(_) => Some(FETCH_REFSPEC_NAME_MSG),
    }
}

const PUSH_REFSPEC_SCOPE_MSG: &str =
    "not pushed: only one local branch to one remote branch (<branch> or <branch>:<branch>) is accepted; no force, delete, options, wildcards, tags or other refs";
const PUSH_REFSPEC_NAME_MSG: &str =
    "not pushed: the refspec has a part that is not a valid branch name (see git check-ref-format; hidden characters are refused too)";

/// Source and target branch of an accepted push refspec, without `refs/heads/`.
/// `None` as the source means `HEAD`, the current branch.
pub(crate) struct PushBranches<'a> {
    pub src: Option<&'a str>,
    /// `None` when the refspec has no `:`; the target is then the source name.
    pub dst: Option<&'a str>,
}

/// The only accepted push refspecs: `<branch>` and `<branch>:<branch>`, where each
/// side may also be spelled `refs/heads/<branch>` and the source may be `HEAD`.
pub(crate) fn parse_push_refspec(spec: &str) -> Result<PushBranches<'_>, &'static str> {
    let (src, dst) = match spec.split_once(':') {
        Some((src, dst)) => (src, Some(dst)),
        None => (spec, None),
    };
    Ok(PushBranches {
        src: if src == "HEAD" {
            None
        } else {
            Some(push_branch(src)?)
        },
        dst: dst.map(push_branch).transpose()?,
    })
}

/// Branch name of one refspec side. A short name that starts like another ref
/// path (`tags/x`) is refused, because it reads as something else than a branch;
/// `refs/heads/tags/x` is accepted.
fn push_branch(side: &str) -> Result<&str, &'static str> {
    let full = side.strip_prefix("refs/heads/");
    let name = full.unwrap_or(side);
    let first = name.split('/').next().unwrap_or(name);
    let other_ref = full.is_none()
        && (name.starts_with('+')
            || (name.contains('/')
                && ["refs", "heads", "tags", "remotes"]
                    .iter()
                    .any(|p| first.eq_ignore_ascii_case(p))));
    if name.is_empty()
        || name.starts_with(['-', '^'])
        || name.contains('*')
        || matches!(name, "HEAD" | "@")
        || other_ref
    {
        return Err(PUSH_REFSPEC_SCOPE_MSG);
    }
    if !is_ref_pattern(name) {
        return Err(PUSH_REFSPEC_NAME_MSG);
    }
    Ok(name)
}

/// Where a configured `remote.<name>.fetch` value maps `source`, if it does.
/// Git updates that ref after a push.
pub(crate) fn fetch_target_of(spec: &str, source: &str) -> Option<String> {
    let (src, dst) = spec.strip_prefix('+').unwrap_or(spec).split_once(':')?;
    let Some((before, after)) = src.split_once('*') else {
        return (src == source).then(|| dst.to_string());
    };
    let middle = source.strip_prefix(before)?.strip_suffix(after)?;
    Some(dst.replacen('*', middle, 1))
}

/// The `git check-ref-format` rules, with one `*` allowed. Also refuses a leading
/// `-` and [`hides_text`] characters, which git would accept.
fn is_ref_pattern(value: &str) -> bool {
    !value.starts_with('-')
        && !value.ends_with('.')
        && !value.contains("..")
        && !value.contains("@{")
        && value.matches('*').count() <= 1
        && !value
            .chars()
            .any(|c| c.is_control() || "~^:?[\\".contains(c) || hides_text(c))
        && value
            .split('/')
            .all(|part| !part.is_empty() && !part.starts_with('.') && !part.ends_with(".lock"))
}

/// White space, invisible or direction-changing characters, and the full-width
/// colon: they make a refspec read differently from what git does with it.
/// Zero-width joiners stay legal because emoji and some scripts need them.
fn hides_text(c: char) -> bool {
    c.is_whitespace()
        || matches!(c,
            '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}' | '\u{200e}' | '\u{200f}'
            | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{ff1a}')
}

pub(crate) fn remote_url_out_of_scope(value: &str) -> bool {
    let t = value.trim();
    t.starts_with('-')
        || t.contains('\0')
        || t.contains('\n')
        || t.contains('\r')
        || t.contains('\t')
        || t.contains(' ')
        || t.chars().any(|c| {
            matches!(
                c,
                ';' | '|' | '&' | '$' | '`' | '<' | '>' | '(' | ')' | '\'' | '"' | '\\' | '*' | '?'
            )
        })
}

/// Paths that would become flags or widen `git add` / `git reset` beyond one selected file.
pub(crate) fn stage_file_path_out_of_scope(value: &str) -> bool {
    conflict_path_out_of_scope(value)
}

/// Hunk patches that must be refused before `git apply` (empty / binary / rename / truncated).
pub(crate) fn stage_hunk_patch_refused(patch: &str) -> Option<&'static str> {
    let t = patch.trim();
    if t.is_empty() {
        return Some("empty patch");
    }
    if t.contains('\0') {
        return Some("binary hunks are disabled");
    }
    let lower = t.to_ascii_lowercase();
    if lower.contains("git binary patch")
        || lower.contains("binary files ")
        || t.lines()
            .any(|line| line.starts_with("delta ") && line.contains("GIT"))
    {
        return Some("binary hunks are disabled");
    }
    if t.lines().any(|line| {
        let s = line.trim_start();
        s.starts_with("rename from") || s.starts_with("rename to")
    }) {
        return Some("rename hunks are disabled");
    }
    if !t.contains("@@") {
        return Some("truncated hunk");
    }
    if hunk_line_counts_truncated(t) {
        return Some("truncated hunk");
    }
    None
}

fn hunk_line_counts_truncated(patch: &str) -> bool {
    let mut pending_old: Option<usize> = None;
    let mut pending_new: Option<usize> = None;
    let mut old_seen = 0usize;
    let mut new_seen = 0usize;
    let mut in_hunk = false;
    for line in patch.lines() {
        if line.starts_with("@@") {
            if in_hunk && hunk_counts_short(pending_old, pending_new, old_seen, new_seen) {
                return true;
            }
            let (old_n, new_n) = match parse_hunk_header_counts(line) {
                Some(v) => v,
                None => return true,
            };
            pending_old = Some(old_n);
            pending_new = Some(new_n);
            old_seen = 0;
            new_seen = 0;
            in_hunk = true;
            continue;
        }
        if !in_hunk {
            continue;
        }
        if line.starts_with("diff --git") || line.starts_with("--- ") || line.starts_with("+++ ") {
            if hunk_counts_short(pending_old, pending_new, old_seen, new_seen) {
                return true;
            }
            in_hunk = false;
            continue;
        }
        match line.as_bytes().first() {
            Some(b'\\') => {}
            Some(b' ') => {
                old_seen += 1;
                new_seen += 1;
            }
            Some(b'-') => old_seen += 1,
            Some(b'+') => new_seen += 1,
            _ => {}
        }
    }
    in_hunk && hunk_counts_short(pending_old, pending_new, old_seen, new_seen)
}

fn hunk_counts_short(
    pending_old: Option<usize>,
    pending_new: Option<usize>,
    old_seen: usize,
    new_seen: usize,
) -> bool {
    match (pending_old, pending_new) {
        (Some(o), Some(n)) => old_seen < o || new_seen < n,
        _ => true,
    }
}

fn parse_hunk_header_counts(header: &str) -> Option<(usize, usize)> {
    // @@ -oldStart,oldCount +newStart,newCount @@
    let rest = header.trim_start_matches('@').trim_start();
    let mut parts = rest.split_whitespace();
    let old = parts.next()?;
    let new = parts.next()?;
    Some((hunk_side_count(old)?, hunk_side_count(new)?))
}

fn hunk_side_count(token: &str) -> Option<usize> {
    let body = token.trim_start_matches(['-', '+']);
    if let Some((_, count)) = body.split_once(',') {
        count.parse().ok()
    } else {
        Some(1)
    }
}

/// Paths that would become flags or widen `git add` beyond one conflicted file.
pub(crate) fn conflict_path_out_of_scope(value: &str) -> bool {
    let t = value.trim();
    let lower = t.to_ascii_lowercase();
    t.is_empty()
        || t == "."
        || t == ".."
        || t == "*"
        || t.starts_with('-')
        || t.contains('\0')
        || t.contains('\n')
        || t.contains('\\')
        || t.split('/').any(|part| part == ".." || part == ".")
        || matches!(
            lower.as_str(),
            "-a" | "-u" | "--all" | "--force" | "-f" | "--"
        )
}

pub(crate) fn conflict_markers_present(text: &str) -> bool {
    text.lines().any(|line| {
        line.starts_with("<<<<<<<") || line.starts_with(">>>>>>>") || line.starts_with("=======")
    })
}

/// Always-deny write adapter. Host boot wires this by default so write entry
/// points exist but cannot mutate a repo until an approving adapter is chosen.
#[derive(Debug, Default, Clone, Copy)]
pub struct GatedGitWrite;

impl GatedGitWrite {
    pub fn new() -> Self {
        Self
    }
}

impl GitWritePort for GatedGitWrite {
    fn commit(
        &self,
        _repo: &str,
        _message: &str,
        _approval: GitWriteApproval,
    ) -> Result<(), PortError> {
        Err(PortError::PermissionDenied(GIT_WRITE_GATED_MSG.into()))
    }

    fn push(
        &self,
        _repo: &str,
        _remote: &str,
        _refspec: Option<&str>,
        _approval: GitWriteApproval,
    ) -> Result<(), PortError> {
        Err(PortError::PermissionDenied(GIT_WRITE_GATED_MSG.into()))
    }

    fn switch_branch(
        &self,
        _repo: &str,
        _branch: &str,
        _approval: GitWriteApproval,
    ) -> Result<(), PortError> {
        Err(PortError::PermissionDenied(GIT_WRITE_GATED_MSG.into()))
    }

    fn set_identity(
        &self,
        _repo: &str,
        _name: &str,
        _email: &str,
        _approval: GitWriteApproval,
    ) -> Result<(), PortError> {
        Err(PortError::PermissionDenied(GIT_WRITE_GATED_MSG.into()))
    }

    fn config_set(
        &self,
        _repo: &str,
        _key: &str,
        _value: &str,
        _approval: GitWriteApproval,
    ) -> Result<(), PortError> {
        Err(PortError::PermissionDenied(GIT_WRITE_GATED_MSG.into()))
    }

    fn set_ignore(
        &self,
        _repo: &str,
        _contents: &str,
        _approval: GitWriteApproval,
    ) -> Result<(), PortError> {
        Err(PortError::PermissionDenied(GIT_WRITE_GATED_MSG.into()))
    }

    fn stash_apply(
        &self,
        _repo: &str,
        _stash_ref: &str,
        _approval: GitWriteApproval,
    ) -> Result<(), PortError> {
        Err(PortError::PermissionDenied(GIT_WRITE_GATED_MSG.into()))
    }

    fn stash_pop(
        &self,
        _repo: &str,
        _stash_ref: &str,
        _approval: GitWriteApproval,
    ) -> Result<(), PortError> {
        Err(PortError::PermissionDenied(GIT_WRITE_GATED_MSG.into()))
    }

    fn stash_drop(
        &self,
        _repo: &str,
        _stash_ref: &str,
        _approval: GitWriteApproval,
    ) -> Result<(), PortError> {
        Err(PortError::PermissionDenied(GIT_WRITE_GATED_MSG.into()))
    }

    fn stash_push(
        &self,
        _repo: &str,
        _message: &str,
        _approval: GitWriteApproval,
    ) -> Result<(), PortError> {
        Err(PortError::PermissionDenied(GIT_WRITE_GATED_MSG.into()))
    }

    fn create_tag(
        &self,
        _repo: &str,
        _name: &str,
        _message: &str,
        _approval: GitWriteApproval,
    ) -> Result<(), PortError> {
        Err(PortError::PermissionDenied(GIT_WRITE_GATED_MSG.into()))
    }

    fn delete_tag(
        &self,
        _repo: &str,
        _name: &str,
        _approval: GitWriteApproval,
    ) -> Result<(), PortError> {
        Err(PortError::PermissionDenied(GIT_WRITE_GATED_MSG.into()))
    }

    fn push_tag(
        &self,
        _repo: &str,
        _remote: &str,
        _name: &str,
        _approval: GitWriteApproval,
    ) -> Result<(), PortError> {
        Err(PortError::PermissionDenied(GIT_WRITE_GATED_MSG.into()))
    }

    fn create_branch(
        &self,
        _repo: &str,
        _name: &str,
        _approval: GitWriteApproval,
    ) -> Result<(), PortError> {
        Err(PortError::PermissionDenied(GIT_WRITE_GATED_MSG.into()))
    }

    fn delete_branch(
        &self,
        _repo: &str,
        _name: &str,
        _approval: GitWriteApproval,
    ) -> Result<(), PortError> {
        Err(PortError::PermissionDenied(GIT_WRITE_GATED_MSG.into()))
    }

    fn rename_branch(
        &self,
        _repo: &str,
        _old: &str,
        _new: &str,
        _approval: GitWriteApproval,
    ) -> Result<(), PortError> {
        Err(PortError::PermissionDenied(GIT_WRITE_GATED_MSG.into()))
    }

    fn add_remote(
        &self,
        _repo: &str,
        _name: &str,
        _url: &str,
        _approval: GitWriteApproval,
    ) -> Result<(), PortError> {
        Err(PortError::PermissionDenied(GIT_WRITE_GATED_MSG.into()))
    }

    fn remove_remote(
        &self,
        _repo: &str,
        _name: &str,
        _approval: GitWriteApproval,
    ) -> Result<(), PortError> {
        Err(PortError::PermissionDenied(GIT_WRITE_GATED_MSG.into()))
    }

    fn set_remote_url(
        &self,
        _repo: &str,
        _name: &str,
        _url: &str,
        _approval: GitWriteApproval,
    ) -> Result<(), PortError> {
        Err(PortError::PermissionDenied(GIT_WRITE_GATED_MSG.into()))
    }

    fn rename_remote(
        &self,
        _repo: &str,
        _old: &str,
        _new: &str,
        _approval: GitWriteApproval,
    ) -> Result<(), PortError> {
        Err(PortError::PermissionDenied(GIT_WRITE_GATED_MSG.into()))
    }

    fn set_upstream(
        &self,
        _repo: &str,
        _remote: &str,
        _branch: &str,
        _local: &str,
        _approval: GitWriteApproval,
    ) -> Result<(), PortError> {
        Err(PortError::PermissionDenied(GIT_WRITE_GATED_MSG.into()))
    }

    fn unset_upstream(
        &self,
        _repo: &str,
        _local: &str,
        _approval: GitWriteApproval,
    ) -> Result<(), PortError> {
        Err(PortError::PermissionDenied(GIT_WRITE_GATED_MSG.into()))
    }

    fn cherry_pick(
        &self,
        _repo: &str,
        _oid: &str,
        _approval: GitWriteApproval,
    ) -> Result<(), PortError> {
        Err(PortError::PermissionDenied(GIT_WRITE_GATED_MSG.into()))
    }

    fn merge_ff_only(
        &self,
        _repo: &str,
        _branch: &str,
        _approval: GitWriteApproval,
    ) -> Result<(), PortError> {
        Err(PortError::PermissionDenied(GIT_WRITE_GATED_MSG.into()))
    }

    fn init_repo(&self, _dir: &str, _approval: GitWriteApproval) -> Result<(), PortError> {
        Err(PortError::PermissionDenied(GIT_WRITE_GATED_MSG.into()))
    }

    fn stage_all(&self, _repo: &str, _approval: GitWriteApproval) -> Result<(), PortError> {
        Err(PortError::PermissionDenied(GIT_WRITE_GATED_MSG.into()))
    }

    fn unstage_all(&self, _repo: &str, _approval: GitWriteApproval) -> Result<(), PortError> {
        Err(PortError::PermissionDenied(GIT_WRITE_GATED_MSG.into()))
    }

    fn stage_file(
        &self,
        _repo: &str,
        _path: &str,
        _approval: GitWriteApproval,
    ) -> Result<(), PortError> {
        Err(PortError::PermissionDenied(GIT_WRITE_GATED_MSG.into()))
    }

    fn unstage_file(
        &self,
        _repo: &str,
        _path: &str,
        _approval: GitWriteApproval,
    ) -> Result<(), PortError> {
        Err(PortError::PermissionDenied(GIT_WRITE_GATED_MSG.into()))
    }

    fn stage_hunk(
        &self,
        _repo: &str,
        _path: &str,
        _patch: &str,
        _content_hash: &str,
        _approval: GitWriteApproval,
    ) -> Result<(), PortError> {
        Err(PortError::PermissionDenied(GIT_WRITE_GATED_MSG.into()))
    }

    fn conflict_save(
        &self,
        _repo: &str,
        _path: &str,
        _approval: GitWriteApproval,
    ) -> Result<(), PortError> {
        Err(PortError::PermissionDenied(GIT_WRITE_GATED_MSG.into()))
    }

    fn conflict_continue(&self, _repo: &str, _approval: GitWriteApproval) -> Result<(), PortError> {
        Err(PortError::PermissionDenied(GIT_WRITE_GATED_MSG.into()))
    }

    fn conflict_abort(&self, _repo: &str, _approval: GitWriteApproval) -> Result<(), PortError> {
        Err(PortError::PermissionDenied(GIT_WRITE_GATED_MSG.into()))
    }

    fn conflict_skip(&self, _repo: &str, _approval: GitWriteApproval) -> Result<(), PortError> {
        Err(PortError::PermissionDenied(GIT_WRITE_GATED_MSG.into()))
    }

    fn fetch(
        &self,
        _repo: &str,
        _remote: &str,
        _refspec: Option<&str>,
        _approval: GitWriteApproval,
    ) -> Result<(), PortError> {
        Err(PortError::PermissionDenied(GIT_WRITE_GATED_MSG.into()))
    }

    fn fetch_prune(
        &self,
        _repo: &str,
        _remote: &str,
        _approval: GitWriteApproval,
    ) -> Result<(), PortError> {
        Err(PortError::PermissionDenied(GIT_WRITE_GATED_MSG.into()))
    }

    fn pull_ff_only(
        &self,
        _repo: &str,
        _remote: &str,
        _branch: Option<&str>,
        _approval: GitWriteApproval,
    ) -> Result<(), PortError> {
        Err(PortError::PermissionDenied(GIT_WRITE_GATED_MSG.into()))
    }
}

/// Redact credentials / tokens from git or auth error text (BDD-PD-GIT-02).
///
/// Patterns covered (best-effort, not a full secret scanner):
/// - URL userinfo `scheme://user:pass@host`
/// - URL token `scheme://token@host`
/// - `password=` / `token=` / `Authorization: Bearer …`
pub fn redact_credentials(text: &str) -> String {
    let mut out = redact_url_userinfo(text);
    out = redact_keyed_secrets(&out);
    out = redact_bearer(&out);
    out
}

fn redact_url_userinfo(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(idx) = rest.find("://") {
        out.push_str(&rest[..idx + 3]);
        rest = &rest[idx + 3..];
        let end = rest
            .find(|c: char| c == '/' || c.is_whitespace() || c == '\'' || c == '"')
            .unwrap_or(rest.len());
        let authority = &rest[..end];
        if let Some(at) = authority.find('@') {
            let userinfo = &authority[..at];
            if userinfo.contains(':') {
                out.push_str("***:***");
            } else {
                out.push_str("***");
            }
            out.push('@');
            out.push_str(&authority[at + 1..]);
            rest = &rest[end..];
        } else {
            // No userinfo — copy authority as-is and continue.
            out.push_str(authority);
            rest = &rest[end..];
        }
    }
    out.push_str(rest);
    out
}

fn redact_keyed_secrets(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let lower = text.to_ascii_lowercase();
    let mut i = 0;
    while i < text.len() {
        if lower[i..].starts_with("password=") {
            out.push_str(&text[i..i + 9]);
            i += 9;
            let n = value_len(&text[i..]);
            out.push_str("[REDACTED]");
            i += n;
            continue;
        }
        if lower[i..].starts_with("token=") {
            out.push_str(&text[i..i + 6]);
            i += 6;
            let n = value_len(&text[i..]);
            out.push_str("[REDACTED]");
            i += n;
            continue;
        }
        let ch = text[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn value_len(s: &str) -> usize {
    s.chars()
        .take_while(|c| !c.is_whitespace() && *c != '\'' && *c != '"' && *c != '&')
        .map(|c| c.len_utf8())
        .sum()
}

fn redact_bearer(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        if lower[i..].starts_with("authorization:") {
            out.push_str(&text[i..i + "authorization:".len()]);
            i += "authorization:".len();
            while i < text.len() && text[i..].chars().next().unwrap().is_whitespace() {
                let ch = text[i..].chars().next().unwrap();
                out.push(ch);
                i += ch.len_utf8();
            }
            if lower[i..].starts_with("bearer ") {
                out.push_str(&text[i..i + "bearer ".len()]);
                i += "bearer ".len();
                out.push_str("[REDACTED]");
                while i < text.len() {
                    let ch = text[i..].chars().next().unwrap();
                    if ch.is_whitespace() {
                        break;
                    }
                    i += ch.len_utf8();
                }
                continue;
            }
            continue;
        }
        let ch = text[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Map a raw git stderr into a redacted [`PortError::Git`].
pub fn git_error_redacted(context: &str, stderr: &str) -> PortError {
    let combined = if stderr.trim().is_empty() {
        context.to_string()
    } else {
        format!("{context}: {stderr}")
    };
    PortError::Git(redact_credentials(&combined))
}

#[cfg(test)]
mod redact_unit {
    use super::*;

    #[test]
    fn url_userinfo_redacted() {
        let s = redact_credentials("err https://u:p@host/r.git done");
        assert!(!s.contains("u:p@"));
        assert!(s.contains("***:***@host"));
    }
}
