//! GitHub status adapter (PD-ALERT-GITHUB-01): `gh` CLI behind `GitHubStatusPort`.
//!
//! The token is read from `GH_TOKEN`/`GITHUB_TOKEN` only, handed to the child
//! process through its environment (never argv) and scrubbed from every error.
//! Any failure (no token, no `gh`, network, timeout, bad JSON) is an `Err`;
//! `Rejected` is kept for failures that concern one pull request only.
use crate::adapters::process_tree::{self, ProcessTree};
use crate::app::run_tick::parse_rfc3339;
use crate::ports::{
    CiState, GitHubStatus, GitHubStatusPort, MainCiPort, MainRun, MainRuns, MergedPull, PortError,
    RunResult,
};
use serde_json::Value;
use std::collections::HashMap;
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

/// Runs `gh <args>` with the token in the child's environment; returns stdout.
pub trait GhRunner {
    fn run(&self, args: &[&str], token: &str) -> Result<String, String>;
    /// [`Self::run`] that ends the call after `limit` at the latest.
    fn run_within(&self, args: &[&str], token: &str, _limit: Duration) -> Result<String, String> {
        self.run(args, token)
    }
}

const GH_TIMEOUT: Duration = Duration::from_secs(30);
const PR_FIELDS: &str = "number,state,mergedAt,mergeCommit,author,statusCheckRollup";

/// Run `cmd` and return its stdout, or its stderr as the error. The limit covers
/// the process and both pipes; at the limit the whole process tree is ended.
fn run_bounded(mut cmd: Command, limit: Duration) -> Result<String, String> {
    let deadline = Instant::now() + limit;
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    process_tree::prepare(&mut cmd);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("gh could not be started: {:?}", e.kind()))?;
    let tree = match ProcessTree::adopt(&child) {
        Ok(tree) => tree,
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("gh could not be started: {:?}", e.kind()));
        }
    };
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());
    let (mut status, mut out, mut err) = (None, None, None);
    let outcome = loop {
        if status.is_none() {
            match child.try_wait() {
                Ok(s) => status = s,
                Err(e) => break Err(format!("gh could not be awaited: {:?}", e.kind())),
            }
        }
        out = out.or_else(|| stdout.try_recv().ok());
        err = err.or_else(|| stderr.try_recv().ok());
        if let (Some(status), Some(_), Some(_)) = (status, &out, &err) {
            break Ok(status);
        }
        if Instant::now() >= deadline {
            break Err("gh timed out".into());
        }
        thread::sleep(Duration::from_millis(10));
    };
    let status = match outcome {
        Ok(status) => status,
        Err(why) => {
            // The readers are left behind; they end once the pipes close.
            tree.kill();
            let _ = child.kill();
            let _ = child.wait();
            return Err(why);
        }
    };
    let text =
        |bytes: Option<Vec<u8>>| String::from_utf8_lossy(&bytes.unwrap_or_default()).into_owned();
    if status.success() {
        Ok(text(out))
    } else {
        Err(text(err))
    }
}

/// Read a pipe on its own thread so a chatty child never blocks on a full one.
fn drain(pipe: Option<impl Read + Send + 'static>) -> Receiver<Vec<u8>> {
    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut bytes);
        }
        let _ = send.send(bytes);
    });
    receive
}

/// Real runner: spawns the `gh` binary.
pub struct ProcessGhRunner;

impl GhRunner for ProcessGhRunner {
    fn run(&self, args: &[&str], token: &str) -> Result<String, String> {
        self.run_within(args, token, GH_TIMEOUT)
    }

    fn run_within(&self, args: &[&str], token: &str, limit: Duration) -> Result<String, String> {
        let mut cmd = Command::new("gh");
        cmd.args(args)
            .env("GH_TOKEN", token)
            .env_remove("GITHUB_TOKEN");
        run_bounded(cmd, limit.min(GH_TIMEOUT))
    }
}

/// `GitHubStatusPort` over the `gh` CLI.
pub struct GhCliGitHub<R: GhRunner = ProcessGhRunner> {
    repo: String,
    runner: R,
    token: Option<String>,
}

impl GhCliGitHub<ProcessGhRunner> {
    /// Token from `GH_TOKEN`, else `GITHUB_TOKEN`; absent → every call is Unavailable.
    pub fn from_env() -> Self {
        let token = ["GH_TOKEN", "GITHUB_TOKEN"]
            .iter()
            .filter_map(|k| std::env::var(k).ok())
            .find(|v| !v.is_empty());
        Self::new(ProcessGhRunner, token)
    }
}

impl<R: GhRunner> GhCliGitHub<R> {
    pub fn new(runner: R, token: Option<String>) -> Self {
        Self {
            repo: String::new(),
            runner,
            token,
        }
    }

    /// The `owner/name` that `pr_status` reads.
    pub fn with_repo(mut self, repo: &str) -> Self {
        self.repo = repo.to_string();
        self
    }

    pub fn runner(&self) -> &R {
        &self.runner
    }

    fn unavailable(&self, msg: &str) -> PortError {
        let mut m = msg.to_string();
        if let Some(t) = self.token.as_deref().filter(|t| !t.is_empty()) {
            m = m.replace(t, "***");
        }
        let m: String = m.trim().chars().take(200).collect();
        PortError::Unavailable(m)
    }

    fn token(&self) -> Result<&str, PortError> {
        self.token
            .as_deref()
            .filter(|t| !t.is_empty())
            .ok_or_else(|| PortError::Unavailable("GitHub token not set".into()))
    }

    /// Facts of one PR object; `main_ci` also looks up `main` after a merge.
    fn status_of(&self, token: &str, pr: &Value, main_ci: bool) -> Result<GitHubStatus, PortError> {
        let merged = pr.get("mergedAt").is_some_and(|v| !v.is_null())
            || str_of(pr, "state").eq_ignore_ascii_case("merged");
        let checks: Vec<CiState> = pr
            .get("statusCheckRollup")
            .and_then(Value::as_array)
            .map(|a| a.iter().map(rollup_item_state).collect())
            .unwrap_or_default();
        let main_ci_after_merge = if merged && main_ci {
            let oid = pr
                .get("mergeCommit")
                .map(|c| str_of(c, "oid"))
                .unwrap_or("");
            if oid.is_empty() {
                Some(CiState::None)
            } else {
                let runs = self.run_json(
                    token,
                    &[
                        "run",
                        "list",
                        "--branch",
                        "main",
                        "--commit",
                        oid,
                        "--limit",
                        "1",
                        "--json",
                        "status,conclusion",
                    ],
                )?;
                let state = fold_checks(
                    runs.as_array()
                        .map(|a| {
                            a.iter()
                                .map(|r| {
                                    conclusion_state(str_of(r, "status"), str_of(r, "conclusion"))
                                })
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default()
                        .into_iter(),
                );
                Some(state)
            }
        } else {
            None
        };
        Ok(GitHubStatus {
            pr_number: pr.get("number").and_then(Value::as_u64),
            pr_merged: merged,
            checks_running: checks.contains(&CiState::Running),
            ci: fold_checks(checks.into_iter()),
            main_ci_after_merge,
            branch_owner: pr
                .get("author")
                .map(|a| str_of(a, "login"))
                .filter(|l| !l.is_empty())
                .map(String::from),
        })
    }

    fn run_json(&self, token: &str, args: &[&str]) -> Result<Value, PortError> {
        let out = self
            .runner
            .run(args, token)
            .map_err(|e| self.unavailable(&format!("gh failed: {e}")))?;
        serde_json::from_str(&out).map_err(|_| self.unavailable("gh returned unparseable output"))
    }
}

/// Failures that affect every pull request, matched in lower case. Server errors
/// (HTTP 5xx) are recognised by [`is_server_error`].
const OUTAGE_SIGNS: [&str; 24] = [
    "gh could not be",
    "gh timed out",
    "gh auth login",
    "authentication",
    "bad credentials",
    "http 401",
    "http 403",
    "http 429",
    "rate limit",
    "resource not accessible",
    "could not resolve to a repository",
    "could not resolve host",
    "no such host",
    "error connecting",
    "dial tcp",
    "connection refused",
    "connection reset",
    "network is unreachable",
    "i/o timeout",
    "tls handshake",
    "forcibly closed",
    "unexpected eof",
    "x509",
    "context deadline exceeded",
];

/// Whether `lower` reports an HTTP status from 500 to 599, in either wording of `gh`.
fn is_server_error(lower: &str) -> bool {
    ["http ", "status code: "].iter().any(|before| {
        lower.split(before).skip(1).any(|rest| {
            let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
            digits == 3 && rest.starts_with('5')
        })
    })
}

/// Whether a failed `gh` call says that GitHub as a whole cannot be read.
fn is_outage(stderr: &str) -> bool {
    // An address may carry any repository name or number, so it is no evidence.
    let words = stderr.split_whitespace().filter(|w| !w.contains("://"));
    let lower = words.collect::<Vec<_>>().join(" ").to_lowercase();
    OUTAGE_SIGNS.iter().any(|sign| lower.contains(sign)) || is_server_error(&lower)
}

/// What the item says about its check; `None` when that is not clear.
fn known_item_state(item: &Value) -> Option<CiState> {
    let field = |key: &str| item.get(key).and_then(Value::as_str);
    if let Some(state) = field("state") {
        return match state {
            "SUCCESS" => Some(CiState::Green),
            "PENDING" | "EXPECTED" => Some(CiState::Running),
            "FAILURE" | "ERROR" => Some(CiState::Red),
            _ => None,
        };
    }
    match (field("status")?, field("conclusion")) {
        ("QUEUED" | "IN_PROGRESS" | "WAITING" | "PENDING" | "REQUESTED", _) => {
            Some(CiState::Running)
        }
        ("COMPLETED", Some("SUCCESS" | "NEUTRAL" | "SKIPPED")) => Some(CiState::Green),
        (
            "COMPLETED",
            Some(
                "FAILURE" | "CANCELLED" | "TIMED_OUT" | "ACTION_REQUIRED" | "STARTUP_FAILURE"
                | "STALE",
            ),
        ) => Some(CiState::Red),
        _ => None,
    }
}

fn str_of<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

/// Fold per-check results; precedence Red > Running > Green; no checks → None.
fn fold_checks<'a>(states: impl Iterator<Item = CiState> + 'a) -> CiState {
    let mut acc = CiState::None;
    for s in states {
        acc = match (acc, s) {
            (CiState::Red, _) | (_, CiState::Red) => CiState::Red,
            (CiState::Running, _) | (_, CiState::Running) => CiState::Running,
            (_, CiState::Green) => CiState::Green,
            (a, CiState::None) => a,
        };
    }
    acc
}

fn conclusion_state(status: &str, conclusion: &str) -> CiState {
    if !status.eq_ignore_ascii_case("completed") {
        return CiState::Running;
    }
    match conclusion.to_ascii_uppercase().as_str() {
        "SUCCESS" | "NEUTRAL" | "SKIPPED" => CiState::Green,
        _ => CiState::Red,
    }
}

fn rollup_item_state(item: &Value) -> CiState {
    if item.get("state").is_some() {
        // StatusContext
        return match str_of(item, "state").to_ascii_uppercase().as_str() {
            "SUCCESS" => CiState::Green,
            "PENDING" | "EXPECTED" => CiState::Running,
            _ => CiState::Red,
        };
    }
    conclusion_state(str_of(item, "status"), str_of(item, "conclusion"))
}

impl<R: GhRunner> GhCliGitHub<R> {
    /// Ask GitHub for `repos/<repo>/<path>`. Only GET, and nothing it says is repeated.
    fn get(&self, path: &str, limit: Duration) -> Result<Value, PortError> {
        let unavailable = |why: &str| PortError::Unavailable(why.into());
        let token = self.token()?;
        let is_name = |part: &str| !part.is_empty() && !part.starts_with('.');
        let is_repo = self.repo.split_once('/');
        if !is_repo.is_some_and(|(owner, name)| is_name(owner) && is_name(name)) {
            return Err(unavailable("GitHub repository not configured"));
        }
        let path = format!("repos/{}/{path}", self.repo);
        let text = self
            .runner
            .run_within(&["api", "--method", "GET", &path], token, limit)
            .map_err(|_| unavailable("GitHub did not answer"))?;
        serde_json::from_str(&text).map_err(|_| unavailable(UNEXPECTED))
    }
}

const UNEXPECTED: &str = "GitHub returned an unexpected list";

/// Only what was pushed to `main` counts: a pull request can come from a branch of the
/// same name.
impl<R: GhRunner> MainCiPort for GhCliGitHub<R> {
    fn merged_pulls(&self, limit: Duration) -> Result<Vec<MergedPull>, PortError> {
        let query = "state=closed&base=main&sort=updated&direction=desc&per_page=100";
        let list = self.get(&format!("pulls?{query}"), limit)?;
        // `null` if it was closed without a merge.
        let is_merged = |p: &&Value| p.get("merged_at") != Some(&Value::Null);
        list.as_array()
            .and_then(|l| l.iter().filter(is_merged).map(merged_pull).collect())
            .ok_or_else(|| PortError::Unavailable(UNEXPECTED.into()))
    }

    fn main_runs(&self, limit: Duration) -> Result<MainRuns, PortError> {
        let query = "branch=main&event=push&per_page=100";
        let list = self.get(&format!("actions/runs?{query}"), limit)?;
        main_runs(&list).ok_or_else(|| PortError::Unavailable(UNEXPECTED.into()))
    }
}

/// A full commit id in lower case.
fn commit_id(v: &Value) -> Option<String> {
    let is_hex = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
    let id = v
        .as_str()
        .filter(|t| t.len() == 40 && t.bytes().all(is_hex));
    id.map(String::from)
}

fn time(v: &Value) -> Option<String> {
    let time = v.as_str().filter(|t| parse_rfc3339(t).is_some());
    time.map(String::from)
}

/// A login of the kind GitHub gives, also of an app. Anything else could be a link or a
/// hidden character.
fn login(v: &Value) -> Option<String> {
    let text = v.as_str()?;
    let name = text.strip_suffix("[bot]").unwrap_or(text);
    let is_known = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
    let is_login = (1..=39).contains(&name.len())
        && name.bytes().all(is_known)
        && name.as_bytes()[0].is_ascii_alphanumeric();
    is_login.then(|| text.into())
}

fn merged_pull(item: &Value) -> Option<MergedPull> {
    if item["base"]["ref"].as_str() != Some("main") {
        return None;
    }
    Some(MergedPull {
        number: item["number"].as_u64()?,
        author: login(&item["user"]["login"]),
        branch: item["head"]["ref"].as_str()?.into(),
        commit: commit_id(&item["merge_commit_sha"])?,
        merged_at: time(&item["merged_at"])?,
    })
}

fn main_runs(list: &Value) -> Option<MainRuns> {
    let items = list["workflow_runs"].as_array()?;
    let mut latest: Vec<(u64, MainRun)> = Vec::new();
    for item in items {
        if item["event"].as_str() != Some("push") || item["head_branch"].as_str() != Some("main") {
            return None;
        }
        let workflow = item["workflow_id"].as_u64()?;
        let run = MainRun {
            id: item["id"].as_u64()?,
            commit: commit_id(&item["head_sha"])?,
            created_at: time(&item["created_at"])?,
            result: match (item["status"].as_str()?, item["conclusion"].as_str()) {
                ("completed", Some("success" | "neutral")) => RunResult::Passed,
                ("completed", Some("failure" | "timed_out" | "startup_failure")) => {
                    RunResult::Failed
                }
                ("completed", Some("skipped")) => RunResult::Skipped,
                ("completed", _) => RunResult::Unclear,
                _ => RunResult::Running,
            },
        };
        let same = latest
            .iter_mut()
            .find(|(of, r)| *of == workflow && r.commit == run.commit);
        match same {
            Some((_, known)) if known.id >= run.id => {}
            Some((_, known)) => *known = run,
            None => latest.push((workflow, run)),
        }
    }
    let total = usize::try_from(list["total_count"].as_u64()?).ok()?;
    Some(MainRuns {
        runs: latest.into_iter().map(|(_, run)| run).collect(),
        is_complete: total <= items.len(),
    })
}

impl<R: GhRunner> GitHubStatusPort for GhCliGitHub<R> {
    fn ci_status(&self, branch: &str) -> Result<GitHubStatus, PortError> {
        let token = self.token()?;
        if branch.is_empty() || branch.starts_with('-') {
            return Err(PortError::Rejected("invalid branch name".into()));
        }
        let prs = self.run_json(
            token,
            &[
                "pr", "list", "--head", branch, "--state", "all", "--limit", "1", "--json",
                PR_FIELDS,
            ],
        )?;
        let Some(pr) = prs.as_array().and_then(|a| a.first()) else {
            return Ok(GitHubStatus {
                pr_number: None,
                pr_merged: false,
                ci: CiState::None,
                checks_running: false,
                main_ci_after_merge: None,
                branch_owner: None,
            });
        };
        self.status_of(token, pr, true)
    }

    fn repo(&self) -> &str {
        &self.repo
    }

    fn pr_status(&self, number: u64) -> Result<GitHubStatus, PortError> {
        self.pr_status_within(number, GH_TIMEOUT)
    }

    /// The PR head's checks only; `main` CI is not looked up.
    fn pr_status_within(&self, number: u64, limit: Duration) -> Result<GitHubStatus, PortError> {
        let token = self.token()?;
        if self.repo.is_empty() {
            return Err(PortError::Unavailable(
                "GitHub repository not configured".into(),
            ));
        }
        let number_arg = number.to_string();
        let args = [
            "pr",
            "view",
            &number_arg,
            "--repo",
            &self.repo,
            "--json",
            PR_FIELDS,
        ];
        let out = self
            .runner
            .run_within(&args, token, limit)
            .map_err(|e| self.classify(&e))?;
        let unexpected = || PortError::Rejected("gh returned an unexpected answer".into());
        let pr = serde_json::from_str::<Value>(&out)
            .ok()
            .filter(|pr| pr.get("number").and_then(Value::as_u64) == Some(number))
            .ok_or_else(unexpected)?;
        // A missing check list must not read as "no checks", nor an odd item as done.
        let checks: Vec<Option<CiState>> = pr
            .get("statusCheckRollup")
            .and_then(Value::as_array)
            .ok_or_else(unexpected)?
            .iter()
            .map(known_item_state)
            .collect();
        let running = checks.contains(&Some(CiState::Running));
        if !running && checks.contains(&None) {
            return Err(PortError::Rejected(
                "a check could not be recognised".into(),
            ));
        }
        let status = self.status_of(token, &pr, false)?;
        Ok(GitHubStatus {
            checks_running: running,
            ..status
        })
    }
}

impl<R: GhRunner> GhCliGitHub<R> {
    /// Sort a failed `gh pr view`: this PR, every PR, or impossible to tell.
    fn classify(&self, stderr: &str) -> PortError {
        if stderr.contains("Could not resolve to a PullRequest") {
            return PortError::Rejected("pull request not found".into());
        }
        let scrubbed = self.unavailable(&format!("gh failed: {stderr}"));
        match scrubbed {
            PortError::Unavailable(m) if !is_outage(stderr) => PortError::Unclassified(m),
            other => other,
        }
    }
}

impl<R: GhRunner> std::fmt::Debug for GhCliGitHub<R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "GhCliGitHub")
    }
}

/// Test scenarios per PR, mirroring 06-tdd §1 `FakeGitHub`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FakeScenario {
    Running,
    None,
    MainRedAfterMerge,
    Unavailable,
}

/// In-memory `GitHubStatusPort` for T07/T10 tests (not gated by `cfg(test)` so
/// integration tests of other tasks can reuse it). Unknown branches have no PR.
#[derive(Default)]
pub struct FakeGitHub {
    repo: String,
    prs: HashMap<u64, FakeScenario>,
    queries: std::cell::RefCell<Vec<u64>>,
    scenarios: HashMap<String, FakeScenario>,
    token: Option<String>,
}

impl FakeGitHub {
    pub fn new() -> Self {
        Self::default()
    }

    /// Simulates an environment token; it must never surface in any output.
    pub fn with_token(mut self, token: &str) -> Self {
        self.token = Some(token.to_string());
        self
    }

    pub fn with_repo(mut self, repo: &str) -> Self {
        self.repo = repo.to_string();
        self
    }

    pub fn set_pr(&mut self, number: u64, s: FakeScenario) -> &mut Self {
        self.prs.insert(number, s);
        self
    }

    /// PR numbers asked for, in order.
    pub fn queries(&self) -> Vec<u64> {
        self.queries.borrow().clone()
    }

    pub fn set(&mut self, branch: &str, s: FakeScenario) -> &mut Self {
        self.scenarios.insert(branch.to_string(), s);
        self
    }
}

impl GitHubStatusPort for FakeGitHub {
    fn ci_status(&self, branch: &str) -> Result<GitHubStatus, PortError> {
        let scenario = self
            .scenarios
            .get(branch)
            .copied()
            .unwrap_or(FakeScenario::None);
        self.answer(scenario)
    }

    fn repo(&self) -> &str {
        &self.repo
    }

    fn pr_status(&self, number: u64) -> Result<GitHubStatus, PortError> {
        self.queries.borrow_mut().push(number);
        self.answer(self.prs.get(&number).copied().unwrap_or(FakeScenario::None))
    }
}

impl FakeGitHub {
    fn answer(&self, scenario: FakeScenario) -> Result<GitHubStatus, PortError> {
        let mk = |ci, merged, main| GitHubStatus {
            pr_number: Some(1),
            pr_merged: merged,
            ci,
            checks_running: ci == CiState::Running,
            main_ci_after_merge: main,
            branch_owner: Some("fake-owner".into()),
        };
        match scenario {
            FakeScenario::Running => Ok(mk(CiState::Running, false, None)),
            FakeScenario::MainRedAfterMerge => Ok(mk(CiState::Green, true, Some(CiState::Red))),
            FakeScenario::None => Ok(GitHubStatus {
                pr_number: None,
                pr_merged: false,
                ci: CiState::None,
                checks_running: false,
                main_ci_after_merge: None,
                branch_owner: None,
            }),
            FakeScenario::Unavailable => {
                let _ = &self.token;
                Err(PortError::Unavailable("fake GitHub unavailable".into()))
            }
        }
    }
}

impl std::fmt::Debug for FakeGitHub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "FakeGitHub")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn should_give_up_on_a_gh_call_that_hangs() {
        // A program that takes about 9 s and needs no shell in between.
        let mut cmd = Command::new(if cfg!(windows) { "ping" } else { "sleep" });
        if cfg!(windows) {
            cmd.args(["-n", "10", "127.0.0.1"]);
        } else {
            cmd.arg("9");
        }
        let start = Instant::now();
        let err = run_bounded(cmd, Duration::from_millis(300)).expect_err("timed out");
        assert!(err.contains("timed out"), "{err}");
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "{:?}",
            start.elapsed()
        );
    }

    /// `gh` is gone at once, but something it started keeps the pipes open.
    #[test]
    fn should_end_the_whole_process_tree_at_the_time_limit() {
        let dir = std::env::temp_dir().join(format!("alert-tree-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let marker = dir.join("survived");
        let mut cmd;
        if cfg!(windows) {
            std::fs::write(
                dir.join("child.bat"),
                "@ping -n 4 127.0.0.1 >nul\r\n@echo x> \"%~dp0survived\"\r\n",
            )
            .unwrap();
            std::fs::write(
                dir.join("parent.bat"),
                "@start \"\" /b cmd /c \"%~dp0child.bat\"\r\n",
            )
            .unwrap();
            cmd = Command::new("cmd");
            cmd.arg("/c").arg(dir.join("parent.bat"));
        } else {
            cmd = Command::new("sh");
            cmd.arg("-c")
                .arg("(sleep 3; echo x > \"$0\") & exit 0")
                .arg(&marker);
        }
        let start = Instant::now();
        let result = run_bounded(cmd, Duration::from_millis(600));
        let took = start.elapsed();
        thread::sleep(Duration::from_secs(5));
        let survived = marker.exists();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            result.as_ref().is_err_and(|e| e.contains("timed out")),
            "{result:?}"
        );
        assert!(took < Duration::from_secs(2), "{took:?}");
        assert!(!survived, "a child of gh kept running");
    }
}
