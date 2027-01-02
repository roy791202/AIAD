//! A platform made of recorded answers. Nothing here connects anywhere, and there is no
//! real credential.
#![allow(dead_code)]
use eluslot_authority::adapters::clock_fixed::FixedClock;
use eluslot_authority::adapters::seam::{CommandOutput, CommandRunner, Secret};
use eluslot_authority::ports::PortError;
use eluslot_confirm_tool::commands::is_allowed;
use eluslot_confirm_tool::{run, Ended, Outside};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::sync::{Arc, Mutex};

pub const TOKEN: &str = "ghs_FAKE-FOR-THIS-TEST.0123456789_abcdefghij";
pub const HEAD: &str = "1111111111111111111111111111111111111111";
/// Where the head left the target branch.
pub const LEFT: &str = "2222222222222222222222222222222222222222";
/// The target branch now: one commit further.
pub const NOW: &str = "3333333333333333333333333333333333333333";
pub const POLICY_COMMIT: &str = "4444444444444444444444444444444444444444";
pub const TOOL: &str = "5555555555555555555555555555555555555555";
pub const REPO: &str = "repos/example/repo";
pub const CI: &str = ".github/workflows/ci.yml";
pub const SCAN: &str = ".github/workflows/scan.yml";
const PAGE: &str = "per_page=100&page=1";
const POLICY: &str = "apps/sgenaxis-desktop/crates/authority/settings/merge_policy.json";

pub const WORKFLOW: &str = "name: CI
on:
  pull_request:
jobs:
  tests:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - run: python -I scripts/check.py
";

#[derive(Clone)]
pub struct Site {
    pub answers: BTreeMap<String, Value>,
    /// What is answered from the second time on.
    pub later: BTreeMap<String, Value>,
    /// Printed just like this.
    pub raw: BTreeMap<String, String>,
    /// With another exit code than 0, although the answer looks like any other.
    pub exits: BTreeMap<String, i32>,
    pub folders: Value,
    pub built_of: String,
}

pub struct Ran {
    pub ended: Ended,
    pub paths: Vec<String>,
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::new();
    for group in bytes.chunks(3) {
        let mut all = [0; 3];
        all[..group.len()].copy_from_slice(group);
        let bits = u32::from_be_bytes([0, all[0], all[1], all[2]]);
        for i in 0..4 {
            let letter = LETTERS[(bits >> (18 - 6 * i) & 63) as usize];
            let is_filled = i <= group.len();
            text.push(if is_filled { letter as char } else { '=' });
        }
    }
    text
}

fn file(repository: &str, path: &str, commit: &str, text: &str) -> Value {
    json!({
        "type": "file", "path": path, "encoding": "base64", "size": text.len(),
        "content": base64(text.as_bytes()),
        "url": format!("https://api.github.com/repos/{repository}/contents/{path}?ref={commit}"),
    })
}

pub fn run_of(id: u64, workflow: &str) -> Value {
    json!({
        "id": id, "path": workflow, "event": "pull_request", "head_sha": HEAD,
        "head_branch": "work", "head_repository": { "full_name": "example/repo" },
        "run_number": id, "run_attempt": 1, "status": "completed",
        "run_started_at": "2026-12-15T00:00:00Z",
    })
}

pub fn job_of(run: u64, name: &str) -> Value {
    json!({
        "id": run * 10, "run_id": run, "head_sha": HEAD, "run_attempt": 1, "name": name,
        "status": "completed", "conclusion": "success",
    })
}

pub fn tree(commit: &str, files: &[(&str, &str)]) -> Value {
    let mut entries = Vec::new();
    let mut folders = std::collections::BTreeSet::new();
    for (path, content) in files {
        folders.extend(path.match_indices('/').map(|(end, _)| &path[..end]));
        let sha = content.repeat(40);
        entries.push(json!({ "path": path, "mode": "100644", "type": "blob", "sha": sha }));
    }
    for folder in folders {
        let sha = "9".repeat(40);
        entries.push(json!({ "path": folder, "mode": "040000", "type": "tree", "sha": sha }));
    }
    json!({ "sha": commit, "truncated": false, "tree": entries })
}

pub const FILES: [(&str, &str); 7] = [
    (CI, "a"),
    (SCAN, "b"),
    ("scripts/check.py", "c"),
    ("scripts/lib/more.py", "d"),
    ("apps/shop/src/lib.rs", "e"),
    ("docs/board.json", "f"),
    ("setup.py", "0"),
];

pub fn compared(from: &str, to: &str, base: &str, commits: &[&str]) -> Value {
    json!({
        "url": format!("https://api.github.com/{REPO}/compare/{from}...{to}"),
        "base_commit": { "sha": from }, "merge_base_commit": { "sha": base },
        "status": if from == base { "ahead" } else { "diverged" },
        "behind_by": u8::from(from != base), "total_commits": commits.len(),
        "commits": commits.iter().map(|sha| json!({ "sha": sha })).collect::<Vec<_>>(),
    })
}

pub fn list_of(of: &str) -> String {
    format!("{REPO}/{of}?{PAGE}")
}

pub fn runs_path() -> String {
    format!("{REPO}/actions/runs?event=pull_request&head_sha={HEAD}&{PAGE}")
}

pub fn jobs_path(run: u64) -> String {
    format!("{REPO}/actions/runs/{run}/jobs?filter=latest&{PAGE}")
}

pub fn branch_path(branch: &str) -> String {
    format!("{REPO}/pulls?state=all&head=example:{branch}&{PAGE}")
}

pub fn activity_path(branch: &str, kind: &str) -> String {
    format!("{REPO}/activity?ref=refs/heads/{branch}&activity_type={kind}&per_page=100")
}

pub fn tree_path(commit: &str) -> String {
    format!("{REPO}/git/trees/{commit}?recursive=1")
}

pub fn compare_path(from: &str, to: &str) -> String {
    list_of(&format!("compare/{from}...{to}"))
}

pub fn policy() -> Value {
    let confirmation = |gate: &str| {
        let context = format!("confirmed/{gate}");
        json!([{ "context": context, "bot_account_id": 200 }])
    };
    let check = |name: &str, file: &str| json!([{ "check": name, "workflow": file, "event": "pull_request" }]);
    json!({
        "version": 2, "protected_paths": ["docs/rules/"],
        "repositories": [{
            "name": "example/repo", "mode": "off", "max_merges_per_day": 0,
            "evidence_sources": {
                "ci": check("tests", CI), "ci_confirmation": confirmation("ci"),
                "security": check("scan", SCAN),
                "security_confirmation": confirmation("security"),
                "post_merge": [], "acceptance": [], "review": [],
            },
        }],
        "identities": {
            "owner": { "name": "owner", "account_id": 300 },
            "engine": { "name": "agent", "account_id": 400 },
        },
    })
}

impl Site {
    /// Every rule holds.
    pub fn good() -> Self {
        let mut site = Self {
            answers: BTreeMap::new(),
            later: BTreeMap::new(),
            raw: BTreeMap::new(),
            exits: BTreeMap::new(),
            folders: json!({
                "version": 1,
                "repositories": [{ "name": "example/repo", "folders": ["scripts"] }],
            }),
            built_of: TOOL.into(),
        };
        site.set_policy(&policy());
        let pull = json!({
            "number": 7, "state": "open", "merged": false, "changed_files": 2,
            "head": { "sha": HEAD, "ref": "work", "repo": { "full_name": "example/repo" } },
            "base": { "ref": "main", "sha": LEFT, "repo": { "full_name": "example/repo" } },
        });
        let files = json!([
            { "filename": "apps/shop/src/lib.rs", "status": "modified" },
            { "filename": "docs/new.md", "status": "renamed", "previous_filename": "docs/old.md" },
        ]);
        for (path, answer) in [
            (format!("{REPO}/pulls/7"), pull.clone()),
            (
                list_of("issues/7/events"),
                json!([{ "id": 1, "event": "labeled" }]),
            ),
            (
                list_of("issues/7/timeline"),
                json!([{ "event": "committed", "sha": HEAD }, { "event": "labeled" }]),
            ),
            (activity_path("main", "force_push"), json!([])),
            (activity_path("main", "branch_deletion"), json!([])),
            (
                runs_path(),
                json!({ "total_count": 3, "workflow_runs": [
                    run_of(11, CI), run_of(12, SCAN), run_of(13, ".github/workflows/other.yml"),
                ] }),
            ),
            (
                jobs_path(11),
                json!({ "total_count": 1, "jobs": [job_of(11, "tests")] }),
            ),
            (
                jobs_path(12),
                json!({ "total_count": 1, "jobs": [job_of(12, "scan")] }),
            ),
            (branch_path("work"), json!([pull])),
            (list_of("pulls/7/files"), files),
            (compare_path(NOW, HEAD), compared(NOW, HEAD, LEFT, &[HEAD])),
            (compare_path(LEFT, NOW), compared(LEFT, NOW, LEFT, &[NOW])),
            (
                list_of(&format!("commits/{NOW}")),
                json!({ "sha": NOW, "files": [{ "filename": "docs/a.md", "status": "added" }] }),
            ),
            (tree_path(HEAD), tree(HEAD, &FILES)),
            (tree_path(NOW), tree(NOW, &FILES)),
        ] {
            site.answers.insert(path, answer);
        }
        site.set_head("main", NOW);
        site.set_workflow(CI, WORKFLOW);
        site.set_workflow(SCAN, WORKFLOW);
        site
    }

    pub fn set_policy(&mut self, policy: &Value) {
        let head = json!({
            "ref": "refs/heads/main", "object": { "type": "commit", "sha": POLICY_COMMIT },
        });
        let of = "roy791202/AIAD";
        self.answers
            .insert(format!("repos/{of}/git/ref/heads/main"), head);
        self.answers.insert(
            format!("repos/{of}/contents/{POLICY}?ref={POLICY_COMMIT}"),
            file(of, POLICY, POLICY_COMMIT, &policy.to_string()),
        );
    }

    pub fn set_head(&mut self, branch: &str, commit: &str) {
        let head = json!({
            "ref": format!("refs/heads/{branch}"), "object": { "type": "commit", "sha": commit },
        });
        self.answers
            .insert(format!("{REPO}/git/ref/heads/{branch}"), head);
    }

    pub fn set_workflow(&mut self, path: &str, text: &str) {
        self.answers.insert(
            format!("{REPO}/contents/{path}?ref={NOW}"),
            file("example/repo", path, NOW, text),
        );
    }

    pub fn at(&mut self, path: &str) -> &mut Value {
        self.answers
            .get_mut(path)
            .unwrap_or_else(|| panic!("{path}"))
    }

    pub fn pull(&mut self) -> &mut Value {
        self.at(&format!("{REPO}/pulls/7"))
    }

    pub fn check(&self) -> Ran {
        self.check_with(&self.args(), TOKEN.as_bytes())
    }

    pub fn args(&self) -> Vec<OsString> {
        let work = std::env::current_dir().unwrap();
        let mut args: Vec<OsString> = ["--repository", "example/repo", "--pull-request", "7"]
            .map(OsString::from)
            .into();
        args.extend(["--work".into(), work.into()]);
        args
    }

    pub fn check_with(&self, args: &[OsString], input: &[u8]) -> Ran {
        let paths = Arc::new(Mutex::new(Vec::new()));
        let folders = self.folders.to_string();
        let outside = Outside {
            runner: &|_| {
                let (answers, later) = (self.answers.clone(), self.later.clone());
                let paths = Arc::clone(&paths);
                let raw = self.raw.clone();
                Ok(Box::new(Recorded {
                    raw,
                    exits: self.exits.clone(),
                    answers,
                    later,
                    paths,
                }))
            },
            clock: &FixedClock::new("2026-12-15T00:00:00Z"),
            folders: folders.as_bytes(),
            built_of: &self.built_of,
        };
        let ended = run(args.iter().cloned(), input, &outside);
        // Whatever happens, it is not told.
        for text in [&ended.out, &ended.err] {
            assert!(!text.contains("FAKE-FOR"), "{text}");
        }
        let paths = paths.lock().unwrap().clone();
        Ran { ended, paths }
    }
}

struct Recorded {
    exits: BTreeMap<String, i32>,
    raw: BTreeMap<String, String>,
    answers: BTreeMap<String, Value>,
    later: BTreeMap<String, Value>,
    paths: Arc<Mutex<Vec<String>>>,
}

impl CommandRunner for Recorded {
    fn run(
        &self,
        program: &str,
        args: &[&str],
        credential: Option<&Secret>,
    ) -> Result<CommandOutput, PortError> {
        assert!(is_allowed(program, args), "{args:?}");
        assert_eq!(credential.map(Secret::reveal), Some(TOKEN));
        let path = args[args.len() - 1].to_owned();
        let mut paths = self.paths.lock().unwrap();
        let later = self.later.get(&path).filter(|_| paths.contains(&path));
        let answer = later.or(self.answers.get(&path)).filter(|a| !a.is_null());
        paths.push(path.clone());
        // An error of the platform repeats what it was given, at worst.
        Ok(match answer {
            Some(answer) => CommandOutput {
                exit_code: Some(self.exits.get(&path).copied().unwrap_or(0)),
                stdout: self.raw.get(&path).cloned().unwrap_or(answer.to_string()),
                stderr: String::new(),
            },
            None => CommandOutput {
                exit_code: Some(1),
                stdout: TOKEN.into(),
                stderr: format!("not recorded: {path} {TOKEN}"),
            },
        })
    }
}
