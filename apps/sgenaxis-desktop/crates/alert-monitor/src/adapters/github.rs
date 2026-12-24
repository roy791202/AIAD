//! GitHub status adapter (PD-ALERT-GITHUB-01): `gh` CLI behind `GitHubStatusPort`.
//!
//! The token is read from `GH_TOKEN`/`GITHUB_TOKEN` only, handed to the child
//! process through its environment (never argv) and scrubbed from every error.
//! Any failure (no token, no `gh`, network, timeout, bad JSON) is an `Err`;
//! `Rejected` is kept for failures that concern one pull request only.
use crate::ports::{CiState, GitHubStatus, GitHubStatusPort, PortError};
use serde_json::Value;
use std::collections::HashMap;
use std::io::Read;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// Runs `gh <args>` with the token in the child's environment; returns stdout.
pub trait GhRunner {
    fn run(&self, args: &[&str], token: &str) -> Result<String, String>;
}

const GH_TIMEOUT: Duration = Duration::from_secs(30);
const PR_FIELDS: &str = "number,state,mergedAt,mergeCommit,author,statusCheckRollup";

/// Run `cmd` to completion and return its stdout, or its stderr as the error.
fn run_bounded(mut cmd: Command, limit: Duration) -> Result<String, String> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("gh could not be started: {:?}", e.kind()))?;
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());
    let deadline = Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(20)),
            outcome => {
                // The readers are left behind: something may still hold the pipes.
                let _ = child.kill();
                let _ = child.wait();
                return Err(match outcome {
                    Err(e) => format!("gh could not be awaited: {:?}", e.kind()),
                    _ => "gh timed out".into(),
                });
            }
        }
    };
    let text = |reader: thread::JoinHandle<Vec<u8>>| {
        String::from_utf8_lossy(&reader.join().unwrap_or_default()).into_owned()
    };
    if status.success() {
        Ok(text(stdout))
    } else {
        Err(text(stderr))
    }
}

/// Read a pipe on its own thread so a chatty child never blocks on a full one.
fn drain(pipe: Option<impl Read + Send + 'static>) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut bytes);
        }
        bytes
    })
}

/// Real runner: spawns the `gh` binary.
pub struct ProcessGhRunner;

impl GhRunner for ProcessGhRunner {
    fn run(&self, args: &[&str], token: &str) -> Result<String, String> {
        let mut cmd = Command::new("gh");
        cmd.args(args)
            .env("GH_TOKEN", token)
            .env_remove("GITHUB_TOKEN");
        run_bounded(cmd, GH_TIMEOUT)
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

    /// Facts of one PR object; `repo` pins the `main` run lookup when given.
    fn status_of(
        &self,
        token: &str,
        pr: &Value,
        repo: Option<&str>,
    ) -> Result<GitHubStatus, PortError> {
        let merged = pr.get("mergedAt").is_some_and(|v| !v.is_null())
            || str_of(pr, "state").eq_ignore_ascii_case("merged");
        let checks: Vec<CiState> = pr
            .get("statusCheckRollup")
            .and_then(Value::as_array)
            .map(|a| a.iter().map(rollup_item_state).collect())
            .unwrap_or_default();
        let main_ci_after_merge = if merged {
            let oid = pr
                .get("mergeCommit")
                .map(|c| str_of(c, "oid"))
                .unwrap_or("");
            if oid.is_empty() {
                Some(CiState::None)
            } else {
                let mut args = vec!["run", "list"];
                if let Some(repo) = repo {
                    args.extend(["--repo", repo]);
                }
                args.extend(["--branch", "main", "--commit", oid]);
                args.extend(["--limit", "1", "--json", "status,conclusion"]);
                let runs = self.run_json(token, &args)?;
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
        self.status_of(token, pr, None)
    }

    fn repo(&self) -> &str {
        &self.repo
    }

    fn pr_status(&self, number: u64) -> Result<GitHubStatus, PortError> {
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
        let out = self.runner.run(&args, token).map_err(|e| {
            if e.contains("Could not resolve to a PullRequest") {
                PortError::Rejected("pull request not found".into())
            } else {
                self.unavailable(&format!("gh failed: {e}"))
            }
        })?;
        // A missing check list must not read as "no checks".
        let pr = serde_json::from_str::<Value>(&out)
            .ok()
            .filter(|pr| pr.get("number").and_then(Value::as_u64) == Some(number))
            .filter(|pr| {
                pr.get("statusCheckRollup")
                    .is_some_and(|c| c.is_array() || c.is_null())
            })
            .ok_or_else(|| PortError::Rejected("gh returned an unexpected answer".into()))?;
        self.status_of(token, &pr, Some(&self.repo))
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
}
