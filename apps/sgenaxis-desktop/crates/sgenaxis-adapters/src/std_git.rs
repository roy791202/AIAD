//! Read-only `git` CLI adapter (PD-GIT-01).
//!
//! Shells `git -C <repo> status|log|diff` only — never commit / push / reset.
//! Writes: [`crate::std_git_write::StdGitWrite`] (approval required) or
//! [`crate::git_write::GatedGitWrite`] (default deny).

use std::io::ErrorKind;
use std::path::Path;
use std::process::Command;

use eluslot_spec::packet::source_sha256;

use crate::git_write::conflict_path_out_of_scope;
use crate::text_form::{text, too_large, TextForm, MAX_TEXT_BYTES};
use eluslot_ports::{
    GitBranch, GitCommit, GitConflictFile, GitConflictState, GitPort, GitRemote, GitSettings,
    GitStash, GitStatus, GitStatusEntry, GitStatusKind, GitTag, GitUpstream, PortError,
};

/// Real Git read adapter via the `git` executable on `PATH`.
#[derive(Debug, Default, Clone)]
pub struct StdGit {
    /// Program name or absolute path; default `"git"`.
    pub program: String,
}

impl StdGit {
    pub fn new() -> Self {
        Self {
            program: "git".into(),
        }
    }

    pub fn with_program(program: impl Into<String>) -> Self {
        Self {
            program: program.into(),
        }
    }

    fn run(&self, repo: &str, args: &[&str]) -> Result<String, PortError> {
        let stdout = self.run_bytes(repo, args)?;
        String::from_utf8(stdout).map_err(|e| PortError::Git(e.to_string()))
    }

    fn run_bytes(&self, repo: &str, args: &[&str]) -> Result<Vec<u8>, PortError> {
        if repo.trim().is_empty() {
            return Err(PortError::InvalidPath("empty git repo path".into()));
        }
        let output = Command::new(&self.program)
            .arg("-C")
            .arg(repo)
            // Reading must not write the index: the lock for it would stop the user's own git.
            .args(["-c", "diff.autoRefreshIndex=false"])
            .env("GIT_OPTIONAL_LOCKS", "0")
            // Stronger than the arguments of `diff`.
            .env_remove("GIT_DIFF_OPTS")
            .args(args)
            .output()
            .map_err(|e| PortError::Git(format!("{}: {e}", self.program)))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            let code = output.status.code().unwrap_or(-1);
            return Err(PortError::Git(format!(
                "git {:?} exit {code}: {stderr}",
                args
            )));
        }
        Ok(output.stdout)
    }
}

impl GitPort for StdGit {
    fn status(&self, repo: &str) -> Result<GitStatus, PortError> {
        // Porcelain v1 + branch header; read-only.
        // With -z the names come as they are.
        let out = self.run_bytes(repo, &["status", "--porcelain=v1", "-b", "-z"])?;
        Ok(parse_porcelain_status(&String::from_utf8_lossy(&out)))
    }

    fn log(&self, repo: &str, limit: usize) -> Result<Vec<GitCommit>, PortError> {
        let n = if limit == 0 { 0 } else { limit };
        if n == 0 {
            return Ok(Vec::new());
        }
        let n_arg = n.to_string();
        let out = self.run(
            repo,
            &[
                "log",
                &format!("-n{n_arg}"),
                "--pretty=format:%H\t%an\t%aI\t%s",
            ],
        )?;
        Ok(parse_log(&out))
    }

    fn diff(&self, repo: &str, pathspec: Option<&str>) -> Result<String, PortError> {
        // Settings of the user do not change the form: a hunk of this text can be staged.
        let mut args: Vec<&str> = vec![
            "--literal-pathspecs",
            "-c",
            "core.quotePath=false",
            "-c",
            "diff.suppressBlankEmpty=false",
            "-c",
            "diff.relative=false",
            "diff",
            "-U3",
            "--inter-hunk-context=0",
            "--diff-algorithm=myers",
            "--indent-heuristic",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            "--",
        ];
        if let Some(p) = pathspec {
            if !p.is_empty() {
                args.push(p);
            }
        }
        Ok(without_unchanged(&self.run(repo, &args)?))
    }

    fn branches(&self, repo: &str) -> Result<Vec<GitBranch>, PortError> {
        let out = self.run(repo, &["branch", "--no-color"])?;
        Ok(parse_branches(&out))
    }

    fn remotes(&self, repo: &str) -> Result<Vec<GitRemote>, PortError> {
        let out = self.run(repo, &["remote", "-v"])?;
        let mut remotes = parse_remotes(&out);
        // Choice (a): last-known local tracking refs only. Never `ls-remote`
        // on summary — a network probe would hang CI. Failed listing degrades
        // to untested; never invents `tested: true` from name/url alone.
        let tracking = self
            .run(
                repo,
                &["for-each-ref", "--format=%(refname)", "refs/remotes"],
            )
            .unwrap_or_default();
        mark_remotes_tested_from_tracking(&mut remotes, &tracking);
        Ok(remotes)
    }

    fn tags(&self, repo: &str) -> Result<Vec<GitTag>, PortError> {
        // `for-each-ref` exits 0 with empty output when there are no tags
        // (`show-ref --tags` exits 1). `%(*objectname)` peels annotated tags
        // to the commit; lightweight tags leave it empty and use `%(objectname)`.
        let out = self.run(
            repo,
            &[
                "for-each-ref",
                "--format=%(refname:short)%09%(*objectname)%09%(objectname)",
                "--sort=refname",
                "refs/tags",
            ],
        )?;
        Ok(parse_tags(&out))
    }

    fn stashes(&self, repo: &str) -> Result<Vec<GitStash>, PortError> {
        let out = self.run(repo, &["stash", "list", "--no-color"])?;
        Ok(parse_stashes(&out))
    }

    fn conflicts(&self, repo: &str) -> Result<GitConflictState, PortError> {
        read_conflicts(self, repo)
    }

    fn index_entry(&self, repo: &str, path: &str) -> Result<Option<String>, PortError> {
        index_entry(self, repo, path)
    }

    fn confirm_conflict(&self, repo: &str, path: &str) -> Result<(), PortError> {
        confirm_conflict(self, repo, path)
    }

    fn backup_folder(&self, repo: &str, rel: &str) -> Result<String, PortError> {
        backup_folder(self, repo, rel)
    }

    fn settings(&self, repo: &str) -> Result<GitSettings, PortError> {
        read_settings(self, repo)
    }
}

/// Reads `git status --porcelain=v1 -b -z`.
fn parse_porcelain_status(text: &str) -> GitStatus {
    let mut found = GitStatus::default();
    let mut lines = text.split('\0');
    while let Some(line) = lines.next() {
        if let Some(rest) = line.strip_prefix("## ") {
            let (name, upstream) = parse_branch_header(rest);
            found.branch = Some(name);
            found.upstream = upstream;
            continue;
        }
        let (Some(code), Some(path)) = (line.get(..2), line.get(3..)) else {
            continue;
        };
        // The former path of a renamed or copied file is an entry of its own.
        let from = code.contains(['R', 'C']).then(|| lines.next()).flatten();
        found.entries.push(GitStatusEntry {
            path: path.to_string(),
            kind: status_kind(code),
            code: code.to_string(),
            from: from.map(str::to_string),
        });
    }
    found
}

fn parse_branch_header(rest: &str) -> (String, Option<GitUpstream>) {
    // `main...origin/main [ahead 1, behind 2]` → ("main", upstream origin/main 1/2)
    // `main...origin/main`                     → ("main", upstream origin/main 0/0)
    // `main`                                   → ("main", None)
    // `No commits yet on main`                 → ("main", None)
    let head = rest.split_whitespace().next().unwrap_or(rest);
    if let Some((local, remote)) = head.split_once("...") {
        let (ahead, behind) = parse_ahead_behind(rest);
        return (
            local.to_string(),
            Some(GitUpstream {
                name: remote.to_string(),
                ahead,
                behind,
            }),
        );
    }
    if let Some(name) = rest.strip_prefix("No commits yet on ") {
        let local = name.split_whitespace().next().unwrap_or(name).to_string();
        return (local, None);
    }
    (head.to_string(), None)
}

/// Parse a trailing `[ahead N, behind M]` (either term optional) into counts.
fn parse_ahead_behind(rest: &str) -> (usize, usize) {
    let (mut ahead, mut behind) = (0usize, 0usize);
    if let Some(open) = rest.find('[') {
        if let Some(rel) = rest[open..].find(']') {
            let inside = &rest[open + 1..open + rel];
            for part in inside.split(',') {
                let mut it = part.split_whitespace();
                match (it.next(), it.next()) {
                    (Some("ahead"), Some(n)) => ahead = n.parse().unwrap_or(0),
                    (Some("behind"), Some(n)) => behind = n.parse().unwrap_or(0),
                    _ => {}
                }
            }
        }
    }
    (ahead, behind)
}

fn status_kind(xy: &str) -> GitStatusKind {
    let chars: Vec<char> = xy.chars().collect();
    let (x, y) = match chars.as_slice() {
        [a, b] => (*a, *b),
        _ => return GitStatusKind::Other,
    };
    if x == '?' || y == '?' {
        return GitStatusKind::Untracked;
    }
    // Prefer index letter, else worktree.
    let code = if x != ' ' && x != '?' { x } else { y };
    match code {
        'M' => GitStatusKind::Modified,
        'A' => GitStatusKind::Added,
        'D' => GitStatusKind::Deleted,
        'R' | 'C' => GitStatusKind::Renamed,
        _ => GitStatusKind::Other,
    }
}

fn parse_log(text: &str) -> Vec<GitCommit> {
    text.lines()
        .filter(|l| !l.is_empty())
        .filter_map(parse_log_line)
        .collect()
}

/// Two tab-separated fields stay hash+subject (legacy). Four fields are
/// hash, author, date, subject from live `git log`. Missing author/date
/// become empty strings — never drop the commit.
fn parse_log_line(line: &str) -> Option<GitCommit> {
    let fields: Vec<&str> = line.splitn(4, '\t').collect();
    let hash = *fields.first()?;
    if hash.is_empty() {
        return None;
    }
    let (author, date, subject) = match fields.as_slice() {
        [_] => ("", "", ""),
        [_, subject] => ("", "", *subject),
        [_, author, date] => (*author, *date, ""),
        [_, author, date, subject, ..] => (*author, *date, *subject),
        [] => return None,
    };
    Some(GitCommit {
        hash: hash.to_string(),
        subject: subject.to_string(),
        author: author.to_string(),
        date: date.to_string(),
    })
}

/// Parse `git branch` output into local branches; `*` marks current.
/// Orders current-first, then by name. Detached-HEAD synthetic lines are skipped.
fn parse_branches(text: &str) -> Vec<GitBranch> {
    let mut items: Vec<GitBranch> = text
        .lines()
        .map(str::trim_end)
        .filter(|l| !l.is_empty())
        .filter_map(|line| {
            let is_current = line.starts_with('*');
            let name = line.trim_start_matches('*').trim();
            if name.is_empty() || name.starts_with('(') {
                return None; // detached HEAD / non-branch line
            }
            Some(GitBranch {
                name: name.to_string(),
                is_current,
            })
        })
        .collect();
    items.sort_by(|a, b| {
        b.is_current
            .cmp(&a.is_current)
            .then_with(|| a.name.cmp(&b.name))
    });
    items
}

/// Parse `git remote -v` output. Each remote appears twice (fetch + push);
/// dedup to one entry per remote (fetch URL preferred), ordered by name.
fn parse_remotes(text: &str) -> Vec<GitRemote> {
    use std::collections::BTreeMap;
    let mut map: BTreeMap<String, String> = BTreeMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        // `<name>\t<url> (fetch|push)`
        let mut it = line.split_whitespace();
        let name = match it.next() {
            Some(n) => n,
            None => continue,
        };
        let url = match it.next() {
            Some(u) => u,
            None => continue,
        };
        let kind = it.next().unwrap_or("");
        let entry = map
            .entry(name.to_string())
            .or_insert_with(|| url.to_string());
        if kind == "(fetch)" {
            *entry = url.to_string(); // prefer the fetch URL
        }
    }
    map.into_iter()
        .map(|(name, url)| GitRemote {
            name,
            url,
            tested: false,
        })
        .collect()
}

/// Set `tested` when local remote-tracking refs exist under
/// `refs/remotes/<name>/`. Empty / failed listing leaves every remote untested.
fn mark_remotes_tested_from_tracking(remotes: &mut [GitRemote], tracking: &str) {
    for remote in remotes.iter_mut() {
        let prefix = format!("refs/remotes/{}/", remote.name);
        let head = format!("refs/remotes/{}", remote.name);
        remote.tested = tracking
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .any(|line| line.starts_with(&prefix) || line == head);
    }
}

/// Parse tag listing from `git for-each-ref` (tab: name, *object, object),
/// `git show-ref --tags --dereference` (`<oid> refs/tags/<name>` / `^{}`),
/// or name-only `git tag --list` (peeled stays empty — never invent).
fn parse_tags(text: &str) -> Vec<GitTag> {
    use std::collections::BTreeMap;
    let mut map: BTreeMap<String, String> = BTreeMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Some((name, peeled, overwrite)) = parse_tag_line(line) else {
            continue;
        };
        let entry = map.entry(name).or_default();
        if overwrite || entry.is_empty() {
            *entry = peeled;
        }
    }
    map.into_iter()
        .map(|(name, peeled)| GitTag { name, peeled })
        .collect()
}

fn parse_tag_line(line: &str) -> Option<(String, String, bool)> {
    if line.contains(" refs/tags/") {
        return parse_show_ref_tag(line);
    }
    if line.contains('\t') {
        return parse_for_each_ref_tag(line);
    }
    Some((line.to_string(), String::new(), false))
}

/// `<oid> refs/tags/<name>` or `<oid> refs/tags/<name>^{}` (peeled).
fn parse_show_ref_tag(line: &str) -> Option<(String, String, bool)> {
    let (oid, rest) = line.split_once(" refs/tags/")?;
    let oid = oid.trim();
    if oid.is_empty() {
        return None;
    }
    let (name, is_peeled) = match rest.strip_suffix("^{}") {
        Some(n) => (n, true),
        None => (rest, false),
    };
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    Some((name.to_string(), oid.to_string(), is_peeled))
}

/// `name\\t%(*objectname)\\t%(objectname)` — starred field is the peel.
fn parse_for_each_ref_tag(line: &str) -> Option<(String, String, bool)> {
    let mut parts = line.splitn(3, '\t');
    let name = parts.next()?.trim();
    if name.is_empty() {
        return None;
    }
    let starred = parts.next().unwrap_or("").trim();
    let object = parts.next().unwrap_or("").trim();
    let peeled = if starred.is_empty() { object } else { starred };
    Some((name.to_string(), peeled.to_string(), true))
}

/// Parse `git stash list` output: one `stash@{N}: <desc>` per line.
/// Splits id from message on the first `: `; preserves newest-first order.
fn parse_stashes(text: &str) -> Vec<GitStash> {
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|line| {
            let (id, message) = line.split_once(": ")?;
            Some(GitStash {
                id: id.trim().to_string(),
                message: message.trim().to_string(),
            })
        })
        .collect()
}

const MAX_STAGE_FETCHES: usize = 32;
const MAX_STAGE_BYTES: usize = 256 * 1024;

fn read_conflicts(git: &StdGit, repo: &str) -> Result<GitConflictState, PortError> {
    // With -z the names come as they are, also those with other letters than ASCII.
    let out = git.run_bytes(repo, &["status", "--porcelain=v1", "-b", "-z"])?;
    let out = String::from_utf8_lossy(&out);
    let mut files = parse_unmerged_files(&out.replace('\0', "\n"));
    let marker = conflict_kind_from_markers(git, repo);
    if files.is_empty() && marker.is_none() {
        return Ok(GitConflictState::default());
    }
    let kind = marker.unwrap_or("Merge").to_string();
    let target = parse_porcelain_status(&out).branch.unwrap_or_default();
    let source = conflict_source(git, repo, &kind);
    attach_stage_blobs(git, repo, &mut files);
    Ok(GitConflictState {
        active: true,
        kind,
        source,
        target,
        files,
    })
}

fn conflict_kind_from_markers(git: &StdGit, repo: &str) -> Option<&'static str> {
    const MARKERS: &[(&str, &str)] = &[
        ("MERGE_HEAD", "Merge"),
        ("REBASE_HEAD", "Rebase"),
        ("CHERRY_PICK_HEAD", "CherryPick"),
        ("REVERT_HEAD", "Revert"),
    ];
    MARKERS
        .iter()
        .find(|(rev, _)| {
            git.run(repo, &["rev-parse", "--verify", "--quiet", rev])
                .is_ok()
        })
        .map(|(_, kind)| *kind)
}

fn conflict_source(git: &StdGit, repo: &str, kind: &str) -> String {
    let rev = match kind {
        "Rebase" => "REBASE_HEAD",
        "CherryPick" => "CHERRY_PICK_HEAD",
        "Revert" => "REVERT_HEAD",
        _ => "MERGE_HEAD",
    };
    let named = git
        .run(repo, &["name-rev", "--name-only", rev])
        .or_else(|_| git.run(repo, &["rev-parse", "--short", rev]))
        .unwrap_or_default();
    let named = named.trim();
    if named.is_empty() || named == "undefined" {
        String::new()
    } else {
        named.to_string()
    }
}

fn unmerged_xy(xy: &str) -> bool {
    matches!(xy, "DD" | "AU" | "UD" | "UA" | "DU" | "AA" | "UU")
}

fn unmerged_kind(code: &str) -> &'static str {
    match code {
        "UU" => "雙方皆修改",
        "AA" => "雙方皆新增",
        "DD" => "雙方皆刪除",
        "AU" => "我方新增",
        "UA" => "對方新增",
        "DU" => "我方刪除",
        "UD" => "對方刪除",
        _ => "未合併",
    }
}

fn parse_unmerged_files(text: &str) -> Vec<GitConflictFile> {
    text.split('\n')
        .filter(|l| !l.starts_with("## "))
        .filter(|l| l.len() > 3)
        .filter_map(|line| {
            let code = &line[..2];
            if !unmerged_xy(code) {
                return None;
            }
            Some(GitConflictFile {
                // The exact name: a save looks for it in the index and on the disk.
                path: line[3..].to_string(),
                code: code.to_string(),
                kind: unmerged_kind(code).to_string(),
                ..Default::default()
            })
        })
        .collect()
}

fn decode_stage_blob(bytes: &[u8]) -> String {
    if bytes.contains(&0) {
        return "(二進位內容)".into();
    }
    let text = String::from_utf8_lossy(bytes).into_owned();
    if text.len() <= MAX_STAGE_BYTES {
        return text;
    }
    let mut end = MAX_STAGE_BYTES;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &text[..end])
}

/// What is shown of a stage, and why it is not the whole text.
fn stage_blob(git: &StdGit, repo: &str, stage: u8, path: &str) -> (String, String) {
    let spec = format!(":{stage}:{path}");
    match git.run_bytes(repo, &["show", &spec]) {
        Ok(bytes) => {
            let note = text(&bytes, MAX_STAGE_BYTES, "256 KB").err();
            (decode_stage_blob(&bytes), note.unwrap_or_default())
        }
        Err(_) => Default::default(),
    }
}

fn attach_stage_blobs(git: &StdGit, repo: &str, files: &mut [GitConflictFile]) {
    for (number, file) in files.iter_mut().enumerate() {
        if number >= MAX_STAGE_FETCHES {
            file.note = "衝突檔案太多，請先解決前面的檔案，再重新整理。".into();
            continue;
        }
        let (ours, ours_note) = stage_blob(git, repo, 2, &file.path);
        let (theirs, theirs_note) = stage_blob(git, repo, 3, &file.path);
        let (_, digest, note) = read_text(&Path::new(repo).join(&file.path));
        (file.ours, file.theirs, file.digest) = (ours, theirs, digest);
        let name_note = name_note(&file.path).unwrap_or_default().to_string();
        file.note = [name_note, note, ours_note, theirs_note]
            .into_iter()
            .find(|note| !note.is_empty())
            .unwrap_or_default();
    }
}

/// The text of a file of the worktree with its version, and why it cannot be edited here.
/// Without a file all of them are empty.
fn read_text(path: &Path) -> (String, Option<String>, String) {
    let unreadable = |e| (String::new(), None, format!("無法讀取檔案（{e}）。"));
    match path.metadata() {
        Err(e) if e.kind() == ErrorKind::NotFound => return Default::default(),
        Err(e) => return unreadable(e),
        Ok(found) if found.len() > MAX_TEXT_BYTES as u64 => {
            return (String::new(), None, too_large("1 MB"));
        }
        Ok(_) => {}
    }
    match std::fs::read(path) {
        Err(e) => unreadable(e),
        Ok(bytes) => {
            let digest = Some(source_sha256(&bytes));
            match TextForm::of(&bytes) {
                Err(note) => (String::new(), digest, note),
                Ok(_) => (
                    String::from_utf8_lossy(&bytes).into_owned(),
                    digest,
                    String::new(),
                ),
            }
        }
    }
}

/// Why a file with this name cannot be edited or staged here. The shared save drops spaces
/// around a path, and Windows drops spaces and dots after a name: both mean another file.
fn name_note(rel: &str) -> Option<&'static str> {
    let changed = |part: &str| cfg!(windows) && part.ends_with([' ', '.']);
    (rel != rel.trim() || rel.split('/').any(changed))
        .then_some("檔名前後有空白或句點，不能在這裡處理；請用其他工具解決。")
}

fn refuse<T>(reason: &str) -> Result<T, PortError> {
    Err(PortError::Other(reason.into()))
}

/// Without the files of which only the time has changed: git names them, but shows nothing.
fn without_unchanged(diff: &str) -> String {
    let mut shown = String::new();
    let mut header = "";
    for line in diff.split_inclusive('\n') {
        if line.starts_with("diff --git ") {
            header = line;
        } else {
            shown.push_str(std::mem::take(&mut header));
            shown.push_str(line);
        }
    }
    shown
}

/// See [`GitPort::index_entry`].
fn index_entry(git: &StdGit, repo: &str, rel: &str) -> Result<Option<String>, PortError> {
    let args = ["--literal-pathspecs", "ls-files", "-s", "-z", "--", rel];
    let listed = git.run_bytes(repo, &args)?;
    Ok(stage_entries(&listed)
        .into_iter()
        .find(|entry| entry.path == rel.as_bytes() && entry.stage == "0")
        .map(|entry| entry.version))
}

/// One line of `git ls-files -s -z`.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct StageEntry {
    /// Mode and object.
    pub version: String,
    pub stage: String,
    pub path: Vec<u8>,
}

pub(crate) fn stage_entries(listed: &[u8]) -> Vec<StageEntry> {
    let parse = |entry: &[u8]| {
        let tab = entry.iter().position(|byte| *byte == b'\t')?;
        let (version, stage) = std::str::from_utf8(&entry[..tab]).ok()?.rsplit_once(' ')?;
        Some(StageEntry {
            version: version.to_string(),
            stage: stage.to_string(),
            path: entry[tab + 1..].to_vec(),
        })
    };
    listed.split(|byte| *byte == 0).filter_map(parse).collect()
}

/// See [`GitPort::confirm_conflict`]; also right before a file is staged.
pub(crate) fn confirm_conflict(git: &StdGit, repo: &str, rel: &str) -> Result<(), PortError> {
    if conflict_path_out_of_scope(rel) || rel.starts_with('/') || rel.contains(':') {
        return refuse("衝突檔案需要專案內的相對路徑。");
    }
    if rel.split('/').any(|part| part.eq_ignore_ascii_case(".git")) {
        return refuse("不能寫入 .git 裡的檔案。");
    }
    let prefix = git.run(repo, &["rev-parse", "--show-prefix"])?;
    if !prefix.trim_end_matches(['\r', '\n']).is_empty() {
        return refuse("專案資料夾不是 Git 工作目錄的最上層。");
    }
    // Each entry: mode, object and stage, a tab, the name.
    let unmerged = git.run_bytes(repo, &["ls-files", "-u", "-z"])?;
    let listed = unmerged.split(|byte| *byte == 0).any(|entry| {
        let name = entry.splitn(2, |byte| *byte == b'\t').nth(1);
        name == Some(rel.as_bytes())
    });
    if !listed {
        return refuse(&format!("{rel} 目前不在衝突狀態。"));
    }
    if let Some(reason) = name_note(rel) {
        return refuse(&format!("{rel} 沒有處理：{reason}"));
    }
    let mut place = Path::new(repo).to_path_buf();
    let mut parts = rel.split('/').peekable();
    while let Some(part) = parts.next() {
        place.push(part);
        let found = match place.symlink_metadata() {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(e) => return refuse(&format!("無法讀取 {rel}（{e}）。")),
            Ok(found) => found,
        };
        if found.file_type().is_symlink() {
            return refuse(&format!("{rel} 會經過連結。"));
        }
        if parts.peek().is_none() && !found.is_file() {
            return refuse(&format!("{rel} 不是檔案。"));
        }
    }
    Ok(())
}

/// In the git folder that all worktrees share, so the copies stay when one of them goes.
fn backup_folder(git: &StdGit, repo: &str, rel: &str) -> Result<String, PortError> {
    let common = git.run(repo, &["rev-parse", "--git-common-dir"])?;
    let common = Path::new(repo).join(common.trim_end_matches(['\r', '\n']));
    let folder = common.join("eluslot-backups");
    // The copy of `a/b/c` goes into `a/b` there.
    let copy = folder.join(rel);
    let linked = copy
        .ancestors()
        .skip(1)
        .take_while(|place| place.starts_with(&folder))
        .filter_map(|place| place.symlink_metadata().ok())
        .any(|found| found.file_type().is_symlink());
    if linked {
        return refuse("放備份的資料夾是連結。");
    }
    Ok(folder.to_string_lossy().into_owned())
}

fn read_settings(git: &StdGit, repo: &str) -> Result<GitSettings, PortError> {
    let (ignore, ignore_digest, ignore_note) = read_gitignore(repo);
    Ok(GitSettings {
        author: local_config(git, repo, "user.name"),
        email: local_config(git, repo, "user.email"),
        ignore,
        ignore_digest,
        ignore_note,
    })
}

fn local_config(git: &StdGit, repo: &str, key: &str) -> String {
    git.run(repo, &["config", "--local", "--get", key])
        .unwrap_or_default()
        .trim()
        .to_string()
}

fn read_gitignore(repo: &str) -> (String, Option<String>, String) {
    if repo.trim().is_empty() {
        return Default::default();
    }
    read_text(&Path::new(repo).join(".gitignore"))
}

#[cfg(test)]
mod parse_tests {
    use super::*;

    #[test]
    fn porcelain_parses_branch_and_entries() {
        let text = "## feature/x...origin/feature/x\0 M src/a.rs\0A  new.txt\0?? scratch.md\0\
                    R  renamed.rs\0old.rs\0";
        let st = parse_porcelain_status(text);
        assert_eq!(st.branch.as_deref(), Some("feature/x"));
        assert_eq!(st.entries.len(), 4);
        assert_eq!(st.entries[0].kind, GitStatusKind::Modified);
        assert_eq!(st.entries[1].kind, GitStatusKind::Added);
        assert_eq!(st.entries[2].kind, GitStatusKind::Untracked);
        assert_eq!(st.entries[3].path, "renamed.rs");
        assert_eq!(st.entries[3].kind, GitStatusKind::Renamed);
    }

    #[test]
    fn log_parses_hash_and_subject() {
        let commits = parse_log("abc\tinit\ndef\tfeat: x\n");
        assert_eq!(commits.len(), 2);
        assert_eq!(commits[0].hash, "abc");
        assert_eq!(commits[1].subject, "feat: x");
        assert!(commits[0].author.is_empty() && commits[0].date.is_empty());
        assert!(commits[1].author.is_empty() && commits[1].date.is_empty());
    }

    // PD-GIT-HISTORY-01 RED: live `git log` lines carry author + ISO date.
    #[test]
    fn log_parses_author_and_date() {
        let commits = parse_log(
            "abc\tAlex\t2026-10-25T16:42:00+00:00\tinit\n\
             def\tMina\t2026-10-25T15:30:00+08:00\tfeat: x\n",
        );
        assert_eq!(commits.len(), 2);
        assert_eq!(commits[0].hash, "abc");
        assert_eq!(commits[0].author, "Alex");
        assert_eq!(commits[0].date, "2026-10-25T16:42:00+00:00");
        assert_eq!(commits[0].subject, "init");
        assert_eq!(commits[1].author, "Mina");
        assert_eq!(commits[1].date, "2026-10-25T15:30:00+08:00");
        assert_eq!(commits[1].subject, "feat: x");
    }

    #[test]
    fn log_parses_empty_author_date_without_dropping_commit() {
        let commits = parse_log("abc\t\t\tsubject only\n");
        assert_eq!(commits.len(), 1);
        assert_eq!(commits[0].hash, "abc");
        assert!(commits[0].author.is_empty());
        assert!(commits[0].date.is_empty());
        assert_eq!(commits[0].subject, "subject only");
    }

    // G2 RED (PD-GIT-01): upstream ahead/behind must be captured, not discarded.
    #[test]
    fn porcelain_captures_upstream_ahead_behind() {
        let text = "## main...origin/main [ahead 2, behind 3]\n M src/a.rs\n";
        let st = parse_porcelain_status(text);
        assert_eq!(st.branch.as_deref(), Some("main"));
        let up = st.upstream.expect("upstream divergence parsed");
        assert_eq!(up.name, "origin/main");
        assert_eq!(up.ahead, 2);
        assert_eq!(up.behind, 3);
    }

    // PD-GIT-BRANCHES-01 RED: local branch list marks current, orders current-first then name-sorted.
    #[test]
    fn parse_branches_marks_current_and_orders() {
        // `git branch` style: '*' marks the current branch.
        let text = "  zeta\n* main\n  alpha\n";
        let branches = parse_branches(text);
        assert_eq!(branches.len(), 3);
        assert_eq!(branches[0].name, "main");
        assert!(branches[0].is_current, "current branch first and marked");
        assert_eq!(branches[1].name, "alpha");
        assert_eq!(branches[2].name, "zeta");
        assert!(!branches[1].is_current && !branches[2].is_current);
    }

    // PD-GIT-REMOTES-01 RED: `git remote -v` has two lines per remote
    // (fetch + push); parser dedups to one entry per remote, fetch URL,
    // ordered by name.
    #[test]
    fn parse_remotes_dedups_fetch_and_push() {
        let text = "\
upstream\thttps://github.com/other/AIAD.git (fetch)\n\
upstream\thttps://github.com/other/AIAD.git (push)\n\
origin\thttps://github.com/roy/AIAD.git (fetch)\n\
origin\thttps://github.com/roy/AIAD.git (push)\n";
        let remotes = parse_remotes(text);
        assert_eq!(remotes.len(), 2, "one entry per remote, not per line");
        assert_eq!(remotes[0].name, "origin");
        assert_eq!(remotes[0].url, "https://github.com/roy/AIAD.git");
        assert_eq!(remotes[1].name, "upstream");
        assert!(
            remotes.iter().all(|r| !r.tested),
            "remote -v must not invent tested: true"
        );
    }

    // PD-GIT-REMOTES-01: last-known tracking refs mark tested; other remotes stay false.
    #[test]
    fn mark_remotes_tested_from_local_tracking_refs() {
        let mut remotes = parse_remotes(
            "\
origin\thttps://github.com/roy/AIAD.git (fetch)\n\
origin\thttps://github.com/roy/AIAD.git (push)\n\
upstream\thttps://github.com/other/AIAD.git (fetch)\n\
upstream\thttps://github.com/other/AIAD.git (push)\n",
        );
        mark_remotes_tested_from_tracking(
            &mut remotes,
            "\
refs/remotes/origin/HEAD
refs/remotes/origin/main
",
        );
        assert_eq!(remotes.len(), 2);
        assert_eq!(remotes[0].name, "origin");
        assert!(remotes[0].tested, "origin has local tracking refs");
        assert_eq!(remotes[1].name, "upstream");
        assert!(!remotes[1].tested, "upstream has no tracking refs");
    }

    #[test]
    fn mark_remotes_tested_degrades_when_tracking_missing() {
        let mut remotes = vec![GitRemote {
            name: "origin".into(),
            url: "https://github.com/roy/AIAD.git".into(),
            tested: true,
        }];
        mark_remotes_tested_from_tracking(&mut remotes, "");
        assert!(
            !remotes[0].tested,
            "empty tracking listing degrades to untested"
        );
    }

    // PD-GIT-TAGS-01 RED: `git tag --list` → one tag per line; parser trims
    // blanks and sorts by name. Name-only lines must not invent a peeled OID.
    #[test]
    fn parse_tags_sorts_names() {
        let tags = parse_tags("v2\nv1\n\nv10\n");
        assert_eq!(tags.len(), 3, "blank lines dropped");
        assert_eq!(tags[0].name, "v1");
        assert_eq!(tags[1].name, "v10");
        assert_eq!(tags[2].name, "v2");
        assert!(
            tags.iter().all(|t| t.peeled.is_empty()),
            "name-only listing must not invent peeled OIDs"
        );
    }

    // PD-GIT-TAGS-01: `git show-ref --tags --dereference` peels annotated
    // tags to the commit OID; lightweight tags already are the commit.
    #[test]
    fn parse_tags_peels_show_ref_dereference() {
        let text = "\
aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa refs/tags/v1\n\
bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb refs/tags/v1^{}\n\
cccccccccccccccccccccccccccccccccccccccc refs/tags/v2\n";
        let tags = parse_tags(text);
        assert_eq!(tags.len(), 2);
        assert_eq!(tags[0].name, "v1");
        assert_eq!(tags[0].peeled, "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
        assert_eq!(tags[1].name, "v2");
        assert_eq!(tags[1].peeled, "cccccccccccccccccccccccccccccccccccccccc");
    }

    // PD-GIT-TAGS-01: `git for-each-ref` tab format — `%(*objectname)` for
    // annotated, `%(objectname)` for lightweight.
    #[test]
    fn parse_tags_peels_for_each_ref_format() {
        let text = "\
v1\tbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\taaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n\
v2\t\tcccccccccccccccccccccccccccccccccccccccc\n";
        let tags = parse_tags(text);
        assert_eq!(tags.len(), 2);
        assert_eq!(tags[0].name, "v1");
        assert_eq!(tags[0].peeled, "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
        assert_eq!(tags[1].name, "v2");
        assert_eq!(tags[1].peeled, "cccccccccccccccccccccccccccccccccccccccc");
    }

    // PD-GIT-STASH-01 RED: `git stash list` → "stash@{N}: <desc>" per line;
    // parser splits id from message and keeps newest-first order.
    #[test]
    fn parse_stashes_splits_id_and_message() {
        let text = "\
stash@{0}: WIP on main: a3f9c2d add slot editor\n\
stash@{1}: On feature/x: tweak theme\n";
        let stashes = parse_stashes(text);
        assert_eq!(stashes.len(), 2);
        assert_eq!(stashes[0].id, "stash@{0}");
        assert_eq!(stashes[0].message, "WIP on main: a3f9c2d add slot editor");
        assert_eq!(stashes[1].id, "stash@{1}");
        assert_eq!(stashes[1].message, "On feature/x: tweak theme");
    }

    // PD-GIT-CONFLICTS-01 RED: porcelain unmerged XY codes become conflict files;
    // ordinary status lines are ignored.
    #[test]
    fn parse_unmerged_files_keeps_conflict_codes() {
        let text = "\
## feature/x...origin/feature/x
UU src/git.ts
AA src/components/GitPanel.tsx
 M src/ok.rs
DU deleted-by-us.rs
";
        let files = parse_unmerged_files(text);
        assert_eq!(files.len(), 3, "ordinary status lines dropped");
        assert_eq!(files[0].path, "src/git.ts");
        assert_eq!(files[0].code, "UU");
        assert_eq!(files[0].kind, "雙方皆修改");
        assert_eq!(files[1].code, "AA");
        assert_eq!(files[1].kind, "雙方皆新增");
        assert_eq!(files[2].code, "DU");
        assert_eq!(files[2].kind, "我方刪除");
    }

    #[test]
    fn parse_unmerged_files_keeps_the_exact_name() {
        for name in [" a", "a ", "a\r", "\"a\"", "a -> b"] {
            let files = parse_unmerged_files(&format!("## main\nUU {name}\n"));
            assert_eq!(files.len(), 1);
            assert_eq!(files[0].path, name);
        }
    }

    #[test]
    fn parse_unmerged_files_empty_when_clean() {
        let files = parse_unmerged_files("## main\n");
        assert!(files.is_empty());
    }

    #[test]
    fn decode_stage_blob_rejects_binary_and_caps_size() {
        assert_eq!(decode_stage_blob(b"abc\0def"), "(二進位內容)");
        let huge = vec![b'a'; MAX_STAGE_BYTES + 8];
        let cut = decode_stage_blob(&huge);
        assert!(cut.ends_with('…'));
        assert!(cut.len() <= MAX_STAGE_BYTES + 3);
    }

    // PD-GIT-SETTINGS-01 RED: missing / empty repo → empty ignore, never panic.
    #[test]
    fn read_gitignore_empty_when_missing() {
        assert_eq!(read_gitignore("").0, "");
        assert_eq!(read_gitignore("/no/such/sgenaxis-settings-repo").0, "");
    }

    // PD-GIT-SETTINGS-01 RED: working-tree `.gitignore` is the settings source.
    #[test]
    fn read_gitignore_reads_working_tree_file() {
        let dir = std::env::temp_dir().join(format!(
            "sgenaxis-gitignore-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).expect("temp gitignore dir");
        std::fs::write(dir.join(".gitignore"), "node_modules/\ndist/\n").expect("write gitignore");
        let (text, ..) = read_gitignore(dir.to_str().expect("utf8 temp path"));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(text, "node_modules/\ndist/\n");
    }
}
