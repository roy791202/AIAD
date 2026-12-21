//! GitHub status adapter (PD-ALERT-GITHUB-01): `gh` CLI behind `GitHubStatusPort`.
//!
//! The token is read from `GH_TOKEN`/`GITHUB_TOKEN` only, handed to the child
//! process through its environment (never argv) and scrubbed from every error.
//! Any failure (no token, no `gh`, network, bad JSON) is `Err(Unavailable)`.
use crate::ports::{CiState, GitHubStatus, GitHubStatusPort, PortError};
use serde_json::Value;
use std::collections::HashMap;
use std::process::{Command, Stdio};

/// Runs `gh <args>` with the token in the child's environment; returns stdout.
pub trait GhRunner {
    fn run(&self, args: &[&str], token: &str) -> Result<String, String>;
}

/// Real runner: spawns the `gh` binary.
pub struct ProcessGhRunner;

impl GhRunner for ProcessGhRunner {
    fn run(&self, args: &[&str], token: &str) -> Result<String, String> {
        let out = Command::new("gh")
            .args(args)
            .env("GH_TOKEN", token)
            .env_remove("GITHUB_TOKEN")
            .stdin(Stdio::null())
            .output()
            .map_err(|e| format!("gh could not be started: {:?}", e.kind()))?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        } else {
            Err(String::from_utf8_lossy(&out.stderr).into_owned())
        }
    }
}

/// `GitHubStatusPort` over the `gh` CLI.
pub struct GhCliGitHub<R: GhRunner = ProcessGhRunner> {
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
        Self { runner, token }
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
        let token = self
            .token
            .as_deref()
            .filter(|t| !t.is_empty())
            .ok_or_else(|| PortError::Unavailable("GitHub token not set".into()))?;
        if branch.is_empty() || branch.starts_with('-') {
            return Err(PortError::Rejected("invalid branch name".into()));
        }
        let prs = self.run_json(
            token,
            &[
                "pr",
                "list",
                "--head",
                branch,
                "--state",
                "all",
                "--limit",
                "1",
                "--json",
                "number,state,mergedAt,mergeCommit,author,statusCheckRollup",
            ],
        )?;
        let Some(pr) = prs.as_array().and_then(|a| a.first()) else {
            return Ok(GitHubStatus {
                pr_number: None,
                pr_merged: false,
                ci: CiState::None,
                main_ci_after_merge: None,
                branch_owner: None,
            });
        };
        let merged = pr.get("mergedAt").is_some_and(|v| !v.is_null())
            || str_of(pr, "state").eq_ignore_ascii_case("merged");
        let ci = fold_checks(
            pr.get("statusCheckRollup")
                .and_then(Value::as_array)
                .map(|a| a.iter().map(rollup_item_state).collect::<Vec<_>>())
                .unwrap_or_default()
                .into_iter(),
        );
        let main_ci_after_merge = if merged {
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
            ci,
            main_ci_after_merge,
            branch_owner: pr
                .get("author")
                .map(|a| str_of(a, "login"))
                .filter(|l| !l.is_empty())
                .map(String::from),
        })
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
        let mk = |ci, merged, main| GitHubStatus {
            pr_number: Some(1),
            pr_merged: merged,
            ci,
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
