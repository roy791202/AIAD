//! Putting the engine together, and every condition of a start. Recorded answers and made-up
//! credentials and accounts only: no `gh` is started, nothing connects anywhere, and nothing
//! is merged.
//!
//! The sources of the crate are taken in here as they are, because nobody else may put
//! something in the place of the platform and the credential.
#![allow(dead_code)]
#[path = "../src/alone.rs"]
mod alone;
#[path = "../src/assembly.rs"]
mod assembly;
#[path = "../src/clock.rs"]
mod clock;
#[path = "../src/comparison.rs"]
mod comparison;
#[path = "../src/enablement.rs"]
mod enablement;
#[path = "../src/fingerprint.rs"]
mod fingerprint;
#[path = "../src/gh_runner.rs"]
mod gh_runner;
#[path = "../src/local_stop.rs"]
mod local_stop;
#[path = "../src/notice.rs"]
mod notice;
#[path = "../src/own_file.rs"]
mod own_file;
#[path = "../src/policy.rs"]
mod policy;
#[path = "../src/policy_file.rs"]
mod policy_file;
#[path = "../src/record_files.rs"]
mod record_files;
#[allow(dead_code)]
#[path = "../src/record_index.rs"]
mod record_index;
#[path = "../src/request_log.rs"]
mod request_log;
#[path = "../src/settlement.rs"]
mod settlement;
#[path = "../src/trusted_file.rs"]
mod trusted_file;

use assembly::*;
use eluslot_authority::adapters::audit_file::FileAuditStore;
use eluslot_authority::adapters::github::cmd::is_allowed;
use eluslot_authority::adapters::idempotency_file::FileIdempotencyStore;
use eluslot_authority::adapters::identity_mock::MockIdentity;
use eluslot_authority::adapters::registry::revocation::Revocations;
use eluslot_authority::adapters::registry::FileRegistry;
use eluslot_authority::adapters::seam::{CommandOutput, CommandRunner, Secret, SecretSource};
use eluslot_authority::adapters::secret_fake::FakeSecretSource;
use eluslot_authority::core::contracts::{
    Action, AuthorityRequest, ExecutorOutcome, Grant, GrantMode, GrantStatus, OperationKey, Refusal,
};
use eluslot_authority::ports::{PortError, RegistryPort};
use local_stop::LocalStop;
use notice::{notify, State};
use policy::digest;
use policy_file::MergePolicy;
use request_log::RequestLog;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};
use std::{env, fs};
use trusted_file::REPOSITORY;

const HEAD: &str = "1111111111111111111111111111111111111111";
const OTHER: &str = "2222222222222222222222222222222222222222";
const BASE: &str = "3333333333333333333333333333333333333333";
const MERGED: &str = "5555555555555555555555555555555555555555";
/// Of `main`, where the policy file is, and of the pull request with the grant.
const TRUSTED: &str = "abcdefabcdefabcdefabcdefabcdefabcdefabcd";
const APPROVED: &str = "6666666666666666666666666666666666666666";
const SECRET: &str = "github_pat_FAKE_TEST";
const OTHER_SECRET: &str = "github_pat_FAKE_OTHER";
const TARGET: &str = "example/repo";
const SECOND: &str = "example/second";
const SETTINGS: &str = "apps/sgenaxis-desktop/crates/authority/settings";
const AUTHOR: u64 = 900_100;
const BOT: u64 = 900_200;
const OWNER: u64 = 900_300;
const ENGINE: u64 = 900_400;

// --- The policy file ------------------------------------------------------------------------

fn listed(name: &str, mode: &str) -> Value {
    let check = |job: &str, file: &str, event: &str| {
        let workflow = format!(".github/workflows/{file}.yml");
        json!([{ "check": job, "workflow": workflow, "event": event }])
    };
    let status = |context: &str| json!([{ "context": context, "bot_account_id": BOT }]);
    json!({
        "name": name, "mode": mode, "max_merges_per_day": 10,
        "evidence_sources": {
            "ci": check("tests", "ci", "pull_request"),
            "ci_confirmation": status("confirmed/ci"),
            "security": check("scan", "scan", "pull_request"),
            "security_confirmation": status("confirmed/security"),
            "post_merge": check("smoke", "after", "push"),
            "acceptance": status("acceptance"),
            "review": [{ "reviewer_account_id": OWNER }],
        },
    })
}

/// Both are on, and everything is filled in.
fn policy() -> Value {
    json!({
        "version": 2,
        "repositories": [listed(TARGET, "on"), listed(SECOND, "on")],
        "protected_paths": ["docs/rules/"],
        "identities": {
            "owner": { "name": "owner", "account_id": OWNER },
            "engine": { "name": "agent-x", "account_id": ENGINE },
        },
    })
}

fn with(change: impl Fn(&mut Value)) -> Value {
    let mut policy = policy();
    change(&mut policy);
    policy
}

// --- The platform ---------------------------------------------------------------------------

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for part in bytes.chunks(3) {
        let at = |i: usize| u32::from(*part.get(i).unwrap_or(&0));
        let bits = at(0) << 16 | at(1) << 8 | at(2);
        for i in 0..4 {
            let letter = LETTERS[(bits >> (18 - 6 * i) & 63) as usize];
            out.push(if i <= part.len() { letter as char } else { '=' });
        }
    }
    out
}

fn contents(name: &str, commit: &str) -> String {
    format!("repos/{REPOSITORY}/contents/{SETTINGS}/{name}?ref={commit}")
}

fn stored(name: &str, commit: &str, text: &str) -> Value {
    json!({
        "type": "file", "path": format!("{SETTINGS}/{name}"), "encoding": "base64",
        "size": text.len(), "content": base64(text.as_bytes()),
        "url": format!("https://api.github.com/{}", contents(name, commit)),
    })
}

fn account(id: u64, kind: &str) -> Value {
    json!({ "id": id, "login": "someone", "type": kind })
}

fn of_target(path: &str) -> String {
    format!("repos/{TARGET}/{path}")
}

fn run(id: u64, file: &str, event: &str, head: &str) -> Value {
    json!({
        "id": id, "path": format!(".github/workflows/{file}.yml"), "event": event,
        "head_sha": head, "head_branch": "develop", "run_number": 5, "run_attempt": 1,
        "run_started_at": "2026-12-15T00:00:05Z", "status": "completed", "conclusion": "success",
    })
}

fn jobs(run: u64, head: &str, name: &str) -> Value {
    json!({ "total_count": 1, "jobs": [{
        "id": 1000 + run, "run_id": run, "head_sha": head, "name": name, "status": "completed",
        "run_attempt": 1, "conclusion": "success", "steps": [],
    }] })
}

fn status_of(at: u64, context: &str, text: &str) -> Value {
    let time = format!("2026-12-15T00:00:{at:02}Z");
    json!({
        "id": 5000 + at, "context": context, "state": "success", "creator": account(BOT, "Bot"),
        "created_at": time, "updated_at": time, "description": text,
        "url": format!("https://api.github.com/{}", of_target(&format!("statuses/{HEAD}"))),
    })
}

fn review(repository: &str, number: u64, commit: &str) -> Value {
    json!([{
        "id": 7001, "user": account(OWNER, "User"), "state": "APPROVED", "commit_id": commit,
        "submitted_at": "2026-12-15T00:00:30Z",
        "pull_request_url": format!("https://api.github.com/repos/{repository}/pulls/{number}"),
    }])
}

fn pull_of(repository: &str, number: u64, head: &str, base: &str, author: u64) -> Value {
    json!({
        "number": number, "state": "open", "draft": false, "merged": false, "mergeable": true,
        "mergeable_state": "clean", "changed_files": 1, "user": account(author, "User"),
        "head": { "sha": head, "ref": "change" },
        "base": { "ref": base, "sha": BASE, "repo": { "full_name": repository } },
    })
}

fn rights(repository: &str) -> Value {
    json!({ "full_name": repository, "permissions": {
        "admin": false, "maintain": false, "push": true, "triage": true, "pull": true,
    } })
}

/// As the Owner approved it, for the program and the policy that are running.
fn grant(policy: &str) -> Grant {
    Grant {
        grant_id: "grant-1".into(),
        issuer: "owner".into(),
        subject: "agent-x".into(),
        action: Action::PrMerge.as_str().into(),
        resource: TARGET.into(),
        target: "develop".into(),
        approval_ref: format!("pull/9/review/7001/commit/{APPROVED}"),
        version: 1,
        mode: GrantMode::A4,
        status: GrantStatus::Active,
        valid_from: "2026-12-01T00:00:00Z".into(),
        expires_at: "2099-12-01T00:00:00Z".into(),
        loop_fingerprint: fingerprint::of_this_build().unwrap(),
        policy_digest: digest(policy.as_bytes()),
    }
}

/// What came of a merge that was sent.
#[derive(Clone, Copy, PartialEq)]
enum Answer {
    Merged,
    TurnedDown,
    Silence,
}

/// The platform with everything in order: both repositories, a pull request that may be
/// merged, and the one in which the grant is approved.
struct World {
    answers: Mutex<BTreeMap<String, Value>>,
    answer: Mutex<Answer>,
    /// Every command, reads by their address.
    asked: Mutex<Vec<String>>,
    /// A file with the same, for another process.
    told: Option<PathBuf>,
}

impl World {
    fn new(policy: &Value) -> Self {
        let text = policy.to_string();
        let ours = format!("repos/{REPOSITORY}");
        let tree = |commit: &str, content: &str| {
            let entry =
                json!({ "path": "docs/x", "mode": "100644", "type": "blob", "sha": content });
            json!({ "sha": commit, "truncated": false, "tree": [entry] })
        };
        let granted = grant(&text);
        let granted = json!({
            "grant_id": granted.grant_id, "issuer": granted.issuer, "subject": granted.subject,
            "action": granted.action, "resource": granted.resource, "target": granted.target,
            "version": 1, "mode": "A4", "status": "active", "valid_from": granted.valid_from,
            "expires_at": granted.expires_at, "loop_fingerprint": granted.loop_fingerprint,
            "policy_digest": granted.policy_digest,
        });
        let runs = json!({ "total_count": 2, "workflow_runs": [
            run(11, "ci", "pull_request", HEAD), run(12, "scan", "pull_request", HEAD),
        ] });
        let statuses = json!([
            status_of(1, "acceptance", ""),
            status_of(20, "confirmed/ci", "v1 pr=7 base=develop runs=11.1"),
            status_of(21, "confirmed/security", "v1 pr=7 base=develop runs=12.1"),
        ]);
        let content = of_target(&format!("contents/docs/x?ref={HEAD}"));
        let jobs_of = |run: u64| {
            of_target(&format!(
                "actions/runs/{run}/jobs?filter=latest&per_page=100&page=1"
            ))
        };
        let answers = [
            (
                format!("{ours}/git/ref/heads/main"),
                json!({ "ref": "refs/heads/main", "object": { "type": "commit", "sha": TRUSTED } }),
            ),
            (
                contents("merge_policy.json", TRUSTED),
                stored("merge_policy.json", TRUSTED, &text),
            ),
            (format!("repos/{TARGET}"), rights(TARGET)),
            (format!("repos/{SECOND}"), rights(SECOND)),
            ("user".to_owned(), account(ENGINE, "User")),
            (
                format!("{ours}/pulls/9"),
                pull_of(REPOSITORY, 9, APPROVED, "main", ENGINE),
            ),
            (
                format!("{ours}/pulls/9/files?per_page=100&page=1"),
                json!([{ "filename": format!("{SETTINGS}/merge_grant.json"), "status": "added" }]),
            ),
            (
                format!("{ours}/pulls/9/reviews?per_page=100&page=1"),
                review(REPOSITORY, 9, APPROVED),
            ),
            (
                contents("merge_grant.json", APPROVED),
                stored("merge_grant.json", APPROVED, &granted.to_string()),
            ),
            (
                of_target("pulls/7"),
                pull_of(TARGET, 7, HEAD, "develop", AUTHOR),
            ),
            (
                of_target(&format!(
                    "actions/runs?event=pull_request&head_sha={HEAD}&per_page=100&page=1"
                )),
                runs,
            ),
            (jobs_of(11), jobs(11, HEAD, "tests")),
            (jobs_of(12), jobs(12, HEAD, "scan")),
            (
                of_target(&format!("commits/{HEAD}/statuses?per_page=100&page=1")),
                statuses,
            ),
            (
                of_target("pulls/7/reviews?per_page=100&page=1"),
                review(TARGET, 7, HEAD),
            ),
            (
                of_target("rules/branches/develop?per_page=100"),
                json!([{ "type": "pull_request" }]),
            ),
            (
                of_target("pulls/7/files?per_page=100&page=1"),
                json!([{
                    "filename": "docs/x", "status": "modified",
                    "contents_url": format!("https://api.github.com/{content}"),
                }]),
            ),
            (
                of_target(&format!("compare/{BASE}...{HEAD}?per_page=1&page=2")),
                json!({
                    "url": format!(
                        "https://api.github.com/{}", of_target(&format!("compare/{BASE}...{HEAD}"))
                    ),
                    "base_commit": { "sha": BASE }, "merge_base_commit": { "sha": BASE },
                }),
            ),
            (
                of_target(&format!("git/trees/{BASE}?recursive=1")),
                tree(BASE, OTHER),
            ),
            (
                of_target(&format!("git/trees/{HEAD}?recursive=1")),
                tree(HEAD, HEAD),
            ),
        ];
        Self {
            answers: Mutex::new(answers.into_iter().collect()),
            answer: Mutex::new(Answer::Merged),
            asked: Mutex::default(),
            told: None,
        }
    }

    fn set(&self, path: &str, answer: Value) {
        let before = self.answers.lock().unwrap().insert(path.to_owned(), answer);
        assert!(before.is_some(), "{path}");
    }

    fn change(&self, path: &str, change: impl Fn(&mut Value)) {
        change(self.answers.lock().unwrap().get_mut(path).unwrap());
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }

    fn merges(&self) -> usize {
        self.asked().iter().filter(|a| a.starts_with("pr ")).count()
    }

    fn merge(&self) -> CommandOutput {
        let ended = |exit_code, stderr: &str| CommandOutput {
            exit_code,
            stdout: String::new(),
            stderr: stderr.to_owned(),
        };
        match *self.answer.lock().unwrap() {
            Answer::Silence => ended(None, ""),
            Answer::TurnedDown => ended(
                Some(1),
                "X Pull request example/repo#7 is not mergeable: \
                 the base branch policy prohibits the merge.",
            ),
            Answer::Merged => {
                self.change(&of_target("pulls/7"), |pull| {
                    pull["state"] = json!("closed");
                    pull["merged"] = json!(true);
                    pull["merge_commit_sha"] = json!(MERGED);
                });
                let mut answers = self.answers.lock().unwrap();
                answers.insert(
                    of_target(&format!(
                        "actions/runs?event=push&head_sha={MERGED}&per_page=100&page=1"
                    )),
                    json!({ "total_count": 1,
                        "workflow_runs": [run(13, "after", "push", MERGED)] }),
                );
                answers.insert(
                    of_target("actions/runs/13/jobs?filter=latest&per_page=100&page=1"),
                    jobs(13, MERGED, "smoke"),
                );
                ended(Some(0), "")
            }
        }
    }
}

impl CommandRunner for World {
    fn run(
        &self,
        program: &str,
        args: &[&str],
        credential: Option<&Secret>,
    ) -> Result<CommandOutput, PortError> {
        assert!(is_allowed(program, args), "{args:?}");
        assert_eq!(credential.map(Secret::reveal), Some(SECRET));
        let is_merge = args[0] == "pr";
        let what = match is_merge {
            true => args.join(" "),
            false => args[args.len() - 1].to_owned(),
        };
        self.asked.lock().unwrap().push(what.clone());
        if let Some(file) = &self.told {
            fs::write(file, self.asked().join("\n")).unwrap();
        }
        if is_merge {
            return Ok(self.merge());
        }
        let answer = self.answers.lock().unwrap().get(&what).cloned();
        let answer = answer.ok_or_else(|| PortError::Unavailable("nothing there".into()))?;
        Ok(CommandOutput {
            exit_code: Some(0),
            stdout: answer.to_string(),
            stderr: String::new(),
        })
    }
}

// --- The folder -----------------------------------------------------------------------------

/// A new folder with all files as for the very first start, and the grant registered.
fn folder(name: &str, policy: &Value) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("authority_runner_assembly")
        .join(name);
    if folder.exists() {
        fs::remove_dir_all(&folder).unwrap();
    }
    fs::create_dir_all(&folder).unwrap();
    let paths = Places::in_folder(&folder).unwrap().records;
    RequestLog::create(&paths.requests, &CLOCK).unwrap();
    FileIdempotencyStore::create(&paths.operations).unwrap();
    FileAuditStore::open(&paths.audit).unwrap();
    FileRegistry::create(&paths.grants).unwrap();
    Revocations::create(&paths.revocations).unwrap();
    fs::write(&paths.settlements, settlement::HEADER).unwrap();

    let grant = grant(&policy.to_string());
    let identity = MockIdentity::default()
        .with_issuer("owner")
        .with_approval("owner", &grant.approval_ref);
    let revocations = Revocations::open(&paths.revocations, Arc::new(|_, _| Ok(None))).unwrap();
    let names = [TARGET.to_owned()];
    let registry = FileRegistry::open(&paths.grants, Arc::new(identity), names, revocations);
    registry.unwrap().register_verified(grant).unwrap();
    folder
}

fn secrets(text: Option<&str>) -> Arc<dyn SecretSource + Send + Sync> {
    let none = FakeSecretSource::default();
    Arc::new(text.map_or(none, FakeSecretSource::with_secret))
}

fn started(folder: &Path, world: &Arc<World>) -> Result<Assembly, NotStarted> {
    start_by(folder, world, Some(SECRET), Some(OTHER_SECRET))
}

/// As [`start_with`], but also if a repository is on: that is refused until the records are
/// compared, and everything behind it has to be tried out before.
fn start_by(
    folder: &Path,
    world: &Arc<World>,
    used: Option<&str>,
    other: Option<&str>,
) -> Result<Assembly, NotStarted> {
    let outside = Outside {
        runner: world.clone(),
        secrets: secrets(used),
        other_secrets: secrets(other),
    };
    let as_if_compared = |_: &MergePolicy| Ok(());
    put_together(Places::in_folder(folder)?, outside, as_if_compared)
}

/// The way in of the program, up to what reaches out of it.
fn really_started(folder: &Path, world: &Arc<World>) -> Result<Assembly, NotStarted> {
    let outside = Outside {
        runner: world.clone(),
        secrets: secrets(Some(SECRET)),
        other_secrets: secrets(Some(OTHER_SECRET)),
    };
    start_with(Places::in_folder(folder)?, outside)
}

/// A link to a folder, which needs no special right. The one before is taken away.
fn link(link: &Path, to: &Path) {
    let _ = fs::remove_dir(link);
    let plain = |path: &Path| path.to_str().unwrap().replace('/', "\\");
    let made = Command::new("cmd")
        .args(["/d", "/c", "mklink", "/J", &plain(link), &plain(to)])
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
}

/// Everything but the lock and the folder for `gh`, which are no records.
fn content(folder: &Path) -> BTreeMap<String, Vec<u8>> {
    let files = fs::read_dir(folder).unwrap().map(Result::unwrap);
    let files = files.filter(|f| f.file_name() != "running.lock" && f.path().is_file());
    files
        .map(|f| {
            let name = f.file_name().into_string().unwrap();
            (name, fs::read(f.path()).unwrap())
        })
        .collect()
}

/// It is not started because of this, nothing is merged, and the records stay as they are.
fn assert_not_started(
    (folder, world): (&Path, &Arc<World>),
    result: impl Fn() -> Result<Assembly, NotStarted>,
    check: Check,
    case: &str,
) -> NotStarted {
    let before = content(folder);
    let Err(why) = result() else {
        panic!("{case}: it was started");
    };
    assert_eq!(why.check, check, "{case}: {why}");
    assert_eq!(world.merges(), 0, "{case}");
    assert_eq!(content(folder), before, "{case}");
    for text in [why.to_string(), format!("{why:?}")] {
        assert!(
            !text.contains("FAKE") && !text.contains("agent-x"),
            "{text}"
        );
        assert!(!text.contains(HEAD), "{text}");
    }
    why
}

fn assert_refused_for(name: &str, policy: &Value, check: Check, about: &str, case: &str) {
    let (folder, world) = (folder(name, policy), Arc::new(World::new(policy)));
    let start = || started(&folder, &world);
    let why = assert_not_started((&folder, &world), start, check, case);
    assert_eq!(why.about, about, "{case}");
    // Only the policy file was read.
    assert_eq!(world.asked().len(), 2, "{case}: {:?}", world.asked());
}

fn request() -> AuthorityRequest {
    AuthorityRequest {
        subject: "agent-x".into(),
        action: Action::PrMerge,
        resource: TARGET.into(),
        target: "develop".into(),
        pr_number: Some(7),
        head_sha: Some(HEAD.into()),
        asset: None,
    }
}

// --- 06-8: everything is there --------------------------------------------------------------

/// From the policy file to the merge, through every part that is not the platform.
#[test]
fn s_p3_06_8_all_real_parts_work_together() {
    let (folder, world) = (
        folder("together", &policy()),
        Arc::new(World::new(&policy())),
    );
    let mut assembly = started(&folder, &world).unwrap();
    let only_reads = world.asked();
    assert_eq!(world.merges(), 0);
    for asked in ["repos/example/repo", "repos/example/second"] {
        assert!(only_reads.iter().any(|a| a == asked), "{asked}");
    }
    let result = assembly.send(&request());
    assert_eq!(result, Ok(ExecutorOutcome::CompleteAndTrigger));
    let sent = world.asked().into_iter().filter(|a| a.starts_with("pr "));
    let expected =
        format!("pr merge 7 --repo github.com/example/repo --squash --match-head-commit {HEAD}");
    assert_eq!(sent.collect::<Vec<_>>(), [expected]);

    // It is on record, also for the next program.
    drop(assembly);
    let mut assembly = started(&folder, &world).unwrap();
    let again = assembly.send(&request());
    assert_eq!(world.merges(), 1, "{again:?}");
}

/// What takes each part away from the merge above: every one of them is really asked.
#[test]
fn s_p3_06_8_every_part_has_a_say() {
    let ours = |path: &str| format!("repos/{REPOSITORY}/{path}");
    type Case = (&'static str, String, fn(&mut Value));
    let cases: [Case; 6] = [
        // The approval of the grant.
        (
            "identity",
            ours("pulls/9/reviews?per_page=100&page=1"),
            |v| {
                v[0]["state"] = json!("CHANGES_REQUESTED");
            },
        ),
        // Whose credential it is.
        ("certification", "user".into(), |v| v["id"] = json!(AUTHOR)),
        (
            "platform",
            of_target("pulls/7/reviews?per_page=100&page=1"),
            |v| {
                v[0]["user"]["id"] = json!(AUTHOR);
            },
        ),
        (
            "sources",
            of_target(&format!("commits/{HEAD}/statuses?per_page=100&page=1")),
            |v| {
                v[1]["creator"]["id"] = json!(AUTHOR);
            },
        ),
        ("policy", ours("git/ref/heads/main"), |v| *v = json!({})),
        ("merge", of_target("pulls/7"), |v| {
            v["state"] = json!("closed")
        }),
    ];
    for (name, path, change) in cases {
        let folder = folder(&format!("say_{name}"), &policy());
        let world = Arc::new(World::new(&policy()));
        let mut assembly = started(&folder, &world).unwrap();
        world.change(&path, change);
        let result = assembly.send(&request());
        assert_ne!(result, Ok(ExecutorOutcome::CompleteAndTrigger), "{name}");
        assert_eq!(world.merges(), 0, "{name}");
    }
    // The local stop, and a pull request of somebody else's subject.
    let folder = folder("say_stop", &policy());
    let world = Arc::new(World::new(&policy()));
    let mut assembly = started(&folder, &world).unwrap();
    let mut other = request();
    other.subject = "agent-y".into();
    assert!(assembly.send(&other).is_err());
    fs::write(folder.join("STOP"), "").unwrap();
    assert!(matches!(assembly.send(&request()), Err(Refusal::Denied(_))));
    assert_eq!(world.merges(), 0);
    fs::remove_file(folder.join("STOP")).unwrap();
    assert!(assembly.send(&request()).is_ok());
    assert_eq!(world.merges(), 1);
}

#[test]
fn s_p3_06_8_without_gh_nothing_is_put_together() {
    let folder = folder("no_gh", &policy());
    let here = env::current_exe().unwrap();
    assert!(gh(&here, &folder).is_ok());
    for program in [
        folder.join("gh.exe"),
        folder.clone(),
        "gh.exe".into(),
        folder.join("STOP"),
    ] {
        let why = gh(&program, &folder).err().unwrap();
        assert_eq!(why.check, Check::Parts, "{}", program.display());
    }
    // A file that is no program.
    assert!(gh(&folder.join("audit.jsonl"), &folder).is_err());
    assert!(gh(&here, Path::new("work")).is_err());
}

/// What is missing is never made up for: not one of the files is made.
#[test]
fn s_p3_06_8_every_file_has_to_be_there() {
    let folder = folder("files", &policy());
    let names: Vec<String> = content(&folder).into_keys().collect();
    assert_eq!(
        names,
        [
            "audit.jsonl",
            "grants.jsonl",
            "operations.jsonl",
            "requests.jsonl",
            "revocations.jsonl",
            "settlements.jsonl"
        ]
    );
    let world = Arc::new(World::new(&policy()));
    for name in &names {
        let file = folder.join(name);
        let before = fs::read(&file).unwrap();
        fs::remove_file(&file).unwrap();
        let start = || started(&folder, &world);
        assert_not_started((&folder, &world), start, Check::Files, name);
        // The real way in as well; it does not even get to the credential.
        let why = start_or_gh_is_missing(&folder);
        assert!(
            [Check::Files, Check::Parts].contains(&why.check),
            "{name}: {why}"
        );
        fs::create_dir(&file).unwrap();
        let why = assert_not_started((&folder, &world), start, Check::Files, name);
        assert_eq!(why.why, "is missing, or no file");
        fs::remove_dir(&file).unwrap();
        assert_eq!(world.asked(), [""; 0], "{name}");
        // Not in the form in which it is written.
        fs::write(&file, [&before[..], b"{}\n"].concat()).unwrap();
        assert_not_started((&folder, &world), start, Check::Files, name);
        fs::write(&file, &before).unwrap();
        world.asked.lock().unwrap().clear();
    }
    assert!(started(&folder, &world).is_ok());
}

fn start_or_gh_is_missing(folder: &Path) -> NotStarted {
    start(folder, Credential::Test).unwrap_err()
}

#[test]
fn s_p3_06_8_the_folder_is_on_the_disk_that_is_named() {
    let folder = folder("disk", &policy());
    let world = Arc::new(World::new(&policy()));
    let path = folder.to_str().unwrap();
    let share = format!(r"\\localhost\{}${}", &path[..1], &path[2..]);
    for named in [
        "records",
        "",
        &path[2..],
        &format!("{path}-missing"),
        &format!(r"{path}\audit.jsonl"),
        &share,
    ] {
        let start = || started(Path::new(named), &world);
        assert_not_started((&folder, &world), start, Check::Files, named);
    }
    // With a disk, but from wherever the program is at the moment.
    let here = env::current_dir().unwrap();
    let relative = format!("{}:src", &here.to_str().unwrap()[..1]);
    for (named, why) in [
        (relative, "is not named by its full path"),
        (format!("{path}-missing"), "is not there"),
        (share, "is not on the local disk that its path names"),
    ] {
        let found = started(Path::new(&named), &world).unwrap_err();
        assert!(
            found.why == why || named.starts_with('\\'),
            "{named}: {found}"
        );
    }
    assert_eq!(world.asked(), [""; 0]);
    assert!(is_on_its_disk(&folder));
    assert!(started(&folder, &world).is_ok());
    // All of it is in that folder, and only the stop begins like one.
    let places = Places::in_folder(&folder).unwrap();
    assert_eq!(places.stop, folder.join("STOP"));
    assert!(!places.stop.to_str().unwrap().starts_with(r"\\?"));
    assert!(!LocalStop::new(&places.stop).is_set());
}

// --- 06-8: not before the records are compared ----------------------------------------------

/// The last row of the table is not met yet, so nothing that is on is started.
/// PD-P3-DA-ASSEMBLY-03 compares the records, and has to change this test on purpose.
#[test]
fn s_p3_06_8_nothing_that_is_on_starts_before_records_are_compared() {
    let modes = ["on", "observe", "off"];
    for first in modes {
        for second in modes {
            let case = format!("{first} {second}");
            let policy = with(|p| {
                p["repositories"][0]["mode"] = json!(first);
                p["repositories"][1]["mode"] = json!(second);
            });
            let (folder, world) = (folder("on", &policy), Arc::new(World::new(&policy)));
            let start = || really_started(&folder, &world);
            let about = match (first, second) {
                ("on", _) => TARGET,
                (_, "on") => SECOND,
                _ => {
                    // The row is only about what is on; such a one sends nothing anyway.
                    let mut assembly = start().unwrap();
                    assert!(assembly.send(&request()).is_err(), "{case}");
                    assert_eq!(world.merges(), 0, "{case}");
                    continue;
                }
            };
            let why = assert_not_started((&folder, &world), start, Check::Records, &case);
            assert_eq!(why.about, about, "{case}");
            assert!(why.why.contains("not compared"), "{why}");
            // Only the policy file was read.
            assert_eq!(world.asked().len(), 2, "{case}");
        }
    }
}

// --- 06-8: the folder and the files stay the same -------------------------------------------

/// The link is followed once. What it leads to later is the business of whoever starts then.
#[test]
fn s_p3_06_8_link_is_followed_once() {
    let (a, b) = (folder("link_a", &policy()), folder("link_b", &policy()));
    let linked = a.parent().unwrap().join("link");
    let world = Arc::new(World::new(&policy()));
    link(&linked, &a);
    let mut first = started(&linked, &world).unwrap();
    // The same folder by its own name.
    assert_eq!(started(&a, &world).unwrap_err().check, Check::Alone);
    link(&linked, &b);
    let mut second = started(&linked, &world).unwrap();
    assert_eq!(started(&b, &world).unwrap_err().check, Check::Alone);

    let before = content(&b);
    fs::write(a.join("STOP"), "").unwrap();
    assert!(first.send(&request()).is_err());
    assert_eq!(world.merges(), 0);
    fs::remove_file(a.join("STOP")).unwrap();
    fs::write(b.join("STOP"), "").unwrap();
    let before_a = content(&a);
    assert!(first.send(&request()).is_ok());
    assert_ne!(content(&a), before_a);
    fs::remove_file(b.join("STOP")).unwrap();
    assert_eq!(content(&b), before);
    assert_eq!(world.merges(), 1);
    drop(first);
    // And the second one in its own.
    let before = content(&a);
    let _ = second.send(&request());
    assert_eq!(content(&a), before);
    drop(second);
    fs::remove_dir(&linked).unwrap();
}

/// A name that means another folder as soon as it is written in the usual way.
#[test]
fn s_p3_06_8_name_of_the_folder_is_not_ambiguous() {
    let folder = folder("dotted", &policy());
    let plain = folder.to_str().unwrap().replace('/', "\\");
    let dotted = PathBuf::from(format!(r"\\?\{plain}."));
    if !dotted.is_dir() {
        fs::create_dir(&dotted).unwrap();
    }
    let why = Places::in_folder(&dotted).unwrap_err();
    assert_eq!((why.check, &*why.about), (Check::Files, "the folder"));
    fs::remove_dir(&dotted).unwrap();
    // The long way to write the same folder is fine.
    let long = Places::in_folder(format!(r"\\?\{plain}")).unwrap();
    assert_eq!(long.stop, Places::in_folder(&folder).unwrap().stop);
}

/// Another folder in its place, before the lock is there. After that it cannot be moved.
#[test]
fn s_p3_06_8_folder_is_not_exchanged() {
    let (a, b) = (folder("is_a", &policy()), folder("is_b", &policy()));
    let moved = a.with_file_name("is_moved");
    let _ = fs::remove_dir_all(&moved);
    let world = Arc::new(World::new(&policy()));
    let outside = || Outside {
        runner: world.clone(),
        secrets: secrets(Some(SECRET)),
        other_secrets: secrets(None),
    };
    let places = Places::in_folder(&a).unwrap();
    fs::rename(&a, &moved).unwrap();
    link(&a, &b);
    let before = content(&b);
    let why = put_together(places, outside(), |_| Ok(())).unwrap_err();
    assert_eq!((why.check, &*why.about), (Check::Files, "the folder"));
    assert_eq!((content(&b), world.asked()), (before, vec![]));
    fs::remove_dir(&a).unwrap();
    fs::rename(&moved, &a).unwrap();

    let assembly = started(&a, &world).unwrap();
    assert!(fs::rename(&a, &moved).is_err());
    drop(assembly);
    fs::rename(&a, &moved).unwrap();
}

const RECORDS: [&str; 6] = [
    "audit.jsonl",
    "grants.jsonl",
    "operations.jsonl",
    "requests.jsonl",
    "revocations.jsonl",
    "settlements.jsonl",
];

/// A record that is also somewhere else may be written from there, past the lock.
#[test]
fn s_p3_06_8_records_have_no_other_name() {
    let (folder, other) = (folder("names", &policy()), folder("other_names", &policy()));
    let world = Arc::new(World::new(&policy()));
    for name in RECORDS {
        let (file, elsewhere) = (folder.join(name), other.join(name));
        fs::remove_file(&elsewhere).unwrap();
        fs::hard_link(&file, &elsewhere).unwrap();
        for folder in [&folder, &other] {
            let start = || started(folder, &world);
            let why = assert_not_started((folder, &world), start, Check::Files, name);
            assert!(why.why.contains("another name"), "{why}");
        }
        fs::remove_file(&elsewhere).unwrap();
        fs::copy(&file, &elsewhere).unwrap();

        // A link that is made while it runs.
        let mut assembly = started(&folder, &world).unwrap();
        let asked = world.asked().len();
        let extra = folder.join("extra");
        fs::hard_link(&file, &extra).unwrap();
        let before = content(&folder);
        let Err(Refusal::Blocked(why)) = assembly.send(&request()) else {
            panic!("{name}: it was sent");
        };
        assert_eq!(why.evidence_refs, ["files:changed"], "{name}");
        assert_eq!((content(&folder), world.asked().len()), (before, asked));
        fs::remove_file(&extra).unwrap();
    }
    assert_eq!(world.merges(), 0);
    let mut assembly = started(&folder, &world).unwrap();
    assert!(assembly.send(&request()).is_ok());
}

/// A link in the place of a record. Making one needs a right that not every account has.
#[test]
fn s_p3_06_8_record_is_no_link() {
    let (folder, other) = (folder("linked", &policy()), folder("links_to", &policy()));
    let world = Arc::new(World::new(&policy()));
    let (file, real) = (folder.join("audit.jsonl"), other.join("audit.jsonl"));
    fs::remove_file(&file).unwrap();
    let start = || started(&folder, &world);
    // This one leads to a folder, and can always be made.
    link(&file, &other);
    assert_not_started((&folder, &world), start, Check::Files, "a folder");
    fs::remove_dir(&file).unwrap();
    const NO_RIGHT: i32 = 1314;
    match std::os::windows::fs::symlink_file(&real, &file) {
        Ok(()) => {
            assert_not_started((&folder, &world), start, Check::Files, "a link");
        }
        Err(why) => assert_eq!(why.raw_os_error(), Some(NO_RIGHT), "{why}"),
    }
    assert_eq!(world.asked(), [""; 0]);
}

// --- 06-10: credentials, identities and evidence --------------------------------------------

#[test]
fn s_p3_06_10_credential_is_there_and_not_used_twice() {
    let folder = folder("secrets", &policy());
    let world = Arc::new(World::new(&policy()));
    for (used, other, case) in [
        (None, Some(OTHER_SECRET), "none"),
        (None, None, "neither"),
        (Some(SECRET), Some(SECRET), "the same"),
    ] {
        let start = || start_by(&folder, &world, used, other);
        assert_not_started((&folder, &world), start, Check::Credential, case);
    }
    assert_eq!(world.asked(), [""; 0]);
    for other in [Some(OTHER_SECRET), None] {
        assert!(start_by(&folder, &world, Some(SECRET), other).is_ok());
    }
}

/// Also S-P3-02-5: more rights than it needs, for any repository that is not off.
#[test]
fn s_p3_06_10_credential_is_checked_for_each_repository() {
    let more = |right: &'static str| move |v: &mut Value| v["permissions"][right] = json!(true);
    let admin = more("admin");
    let maintain = more("maintain");
    let other = more("something_new");
    type Change<'a> = (&'a str, &'a dyn Fn(&mut Value));
    let changes: [Change<'_>; 5] = [
        ("admin", &admin),
        ("maintain", &maintain),
        ("other", &other),
        ("unknown", &|v| v["permissions"] = json!(null)),
        ("another repository", &|v| {
            v["full_name"] = json!("example/third")
        }),
    ];
    for repository in [TARGET, SECOND] {
        for mode in ["on", "observe", "off"] {
            let policy = with(|p| {
                let at = usize::from(repository == SECOND);
                p["repositories"][at]["mode"] = json!(mode);
            });
            let folder = folder("rights", &policy);
            for (case, change) in &changes {
                let case = format!("{repository} {mode}: {case}");
                let world = Arc::new(World::new(&policy));
                world.change(&format!("repos/{repository}"), change);
                let start = || started(&folder, &world);
                if mode == "off" {
                    assert!(start().is_ok(), "{case}");
                    continue;
                }
                let why = assert_not_started((&folder, &world), start, Check::Credential, &case);
                assert_eq!(why.about, repository, "{case}");
            }
        }
    }
}

#[test]
fn s_p3_06_10_policy_file_has_to_be_valid() {
    let folder = folder("policy", &policy());
    let file = contents("merge_policy.json", TRUSTED);
    let broken = [
        json!({}),
        stored("merge_policy.json", TRUSTED, "{}"),
        stored("merge_policy.json", OTHER, &policy().to_string()),
    ];
    for answer in broken {
        let world = Arc::new(World::new(&policy()));
        world.set(&file, answer);
        let start = || started(&folder, &world);
        assert_not_started((&folder, &world), start, Check::Policy, "broken");
    }
}

#[test]
fn s_p3_06_10_identities_are_kept_apart() {
    fn set(policy: &mut Value, who: &str, value: u64) {
        policy["identities"][who]["account_id"] = json!(value);
    }
    fn sources(policy: &mut Value, at: usize) -> &mut Value {
        &mut policy["repositories"][at]["evidence_sources"]
    }
    type Case = (&'static str, &'static str, fn(&mut Value));
    let both = "identities";
    let cases: [Case; 13] = [
        ("one account", both, |p| set(p, "engine", OWNER)),
        ("one name", both, |p| {
            p["identities"]["engine"]["name"] = json!("Owner")
        }),
        ("the engine verifies", TARGET, |p| set(p, "engine", BOT)),
        ("the Owner verifies", TARGET, |p| set(p, "owner", BOT)),
        ("the engine reviews", TARGET, |p| {
            sources(p, 0)["review"][0]["reviewer_account_id"] = json!(ENGINE);
        }),
        ("the engine reviews too", SECOND, |p| {
            sources(p, 1)["review"] = json!([
                { "reviewer_account_id": OWNER }, { "reviewer_account_id": ENGINE },
            ]);
        }),
        ("who verifies reviews", SECOND, |p| {
            sources(p, 1)["review"][0]["reviewer_account_id"] = json!(BOT);
        }),
        // Of another repository, with a bot of its own.
        ("who verifies elsewhere reviews", TARGET, |p| {
            for name in ["acceptance", "ci_confirmation", "security_confirmation"] {
                sources(p, 1)[name][0]["bot_account_id"] = json!(900_201);
            }
            sources(p, 0)["review"][0]["reviewer_account_id"] = json!(900_201);
        }),
        ("another acceptance", TARGET, |p| {
            sources(p, 0)["acceptance"][0]["bot_account_id"] = json!(900_201);
        }),
        ("another one for ci", SECOND, |p| {
            sources(p, 1)["ci_confirmation"][0]["bot_account_id"] = json!(900_201);
        }),
        ("another one for security", TARGET, |p| {
            sources(p, 0)["security_confirmation"][0]["bot_account_id"] = json!(900_201);
        }),
        ("two of acceptance", TARGET, |p| {
            let more = json!({ "context": "more", "bot_account_id": 900_201 });
            sources(p, 0)["acceptance"]
                .as_array_mut()
                .unwrap()
                .push(more);
        }),
        // Of one that is off as well: it is one entry away from being on.
        ("off", TARGET, |p| {
            p["repositories"][0]["mode"] = json!("off");
            sources(p, 0)["review"][0]["reviewer_account_id"] = json!(ENGINE);
        }),
    ];
    for (case, about, change) in cases {
        assert_refused_for("identities", &with(change), Check::Identities, about, case);
    }
    // Fine: the Owner reviews, somebody else does too, and each repository has its own bot.
    let fine = with(|p| {
        for name in ["acceptance", "ci_confirmation", "security_confirmation"] {
            sources(p, 1)[name][0]["bot_account_id"] = json!(900_201);
        }
        sources(p, 1)["review"] = json!([
            { "reviewer_account_id": OWNER }, { "reviewer_account_id": AUTHOR },
        ]);
    });
    let folder = folder("identities", &fine);
    assert!(started(&folder, &Arc::new(World::new(&fine))).is_ok());
}

/// The file as it is in this repository names nobody, so nothing starts with it.
#[test]
fn s_p3_06_10_delivered_policy_starts_nothing() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../authority/settings");
    let text = fs::read_to_string(file.join("merge_policy.json")).unwrap();
    let delivered: Value = serde_json::from_str(&text).unwrap();
    assert_refused_for(
        "delivered",
        &delivered,
        Check::Identities,
        "identities",
        "delivered",
    );
    for who in ["owner", "engine"] {
        let open = with(|p| {
            p["identities"][who]["account_id"] = json!(0);
            p["repositories"] = json!([]);
        });
        assert_refused_for("delivered", &open, Check::Identities, "identities", who);
    }
}

#[test]
fn s_p3_06_10_evidence_has_its_sources() {
    let names = ["ci", "security", "post_merge", "acceptance", "review"];
    let without = |name: &str, mode: &str| {
        with(|p| {
            p["repositories"][1]["mode"] = json!(mode);
            p["repositories"][1]["evidence_sources"][name] = json!([]);
        })
    };
    for name in names {
        let policy = without(name, "on");
        assert_refused_for("evidence", &policy, Check::Evidence, SECOND, name);
        for mode in ["observe", "off"] {
            let policy = without(name, mode);
            let folder = folder("evidence", &policy);
            let world = Arc::new(World::new(&policy));
            assert!(started(&folder, &world).is_ok(), "{name} {mode}");
        }
    }
    for name in ["ci_confirmation", "security_confirmation"] {
        for mode in ["on", "observe", "off"] {
            let policy = without(name, mode);
            assert_refused_for("evidence", &policy, Check::Evidence, SECOND, name);
        }
    }
}

// --- One read of the policy file ------------------------------------------------------------

#[test]
fn s_p3_06_8_repositories_are_those_of_the_policy() {
    let folder = folder("listed", &policy());
    let world = Arc::new(World::new(&policy()));
    let mut assembly = started(&folder, &world).unwrap();
    let asked = world.asked();
    let reads = asked.iter().filter(|a| a.contains("merge_policy.json"));
    assert_eq!(reads.count(), 1);
    // The Owner approved this one as well, as far as the registry can tell.
    for (name, is_listed) in [
        (SECOND, true),
        ("example/third", false),
        ("Example/repo", false),
    ] {
        let mut other = grant(&policy().to_string());
        other.grant_id = format!("grant-{}", name.replace('/', "-"));
        other.resource = name.into();
        let refused = assembly
            .stores
            .registry
            .register_verified(other)
            .unwrap_err();
        let PortError::Rejected(why) = refused else {
            panic!("{name}: {refused:?}");
        };
        assert_eq!(why.contains("listed"), !is_listed, "{name}: {why}");
    }
    let mut elsewhere = request();
    elsewhere.resource = "example/third".into();
    assert!(assembly.send(&elsewhere).is_err());
    assert_eq!(world.merges(), 0);
}

/// Another file, even one that allows the same, needs another start.
#[test]
fn s_p3_06_8_policy_that_changes_meanwhile_stops_it() {
    let folder = folder("meanwhile", &policy());
    let world = Arc::new(World::new(&policy()));
    let mut assembly = started(&folder, &world).unwrap();
    let file = contents("merge_policy.json", TRUSTED);
    for changed in [
        with(|p| p["protected_paths"] = json!(["docs/rules/", "docs/other/"])),
        with(|p| p["repositories"][1]["mode"] = json!("off")),
        with(|p| p["repositories"][0]["mode"] = json!("off")),
    ] {
        world.set(
            &file,
            stored("merge_policy.json", TRUSTED, &changed.to_string()),
        );
        assert!(matches!(assembly.send(&request()), Err(Refusal::Denied(_))));
        assert_eq!(world.merges(), 0);
    }
    world.set(
        &file,
        stored("merge_policy.json", TRUSTED, &policy().to_string()),
    );
    assert!(assembly.send(&request()).is_ok());
    assert_eq!(world.merges(), 1);
}

// --- How often ------------------------------------------------------------------------------

/// Three times in all, and a new start does not begin anew.
#[test]
fn s_p3_06_8_turned_down_is_sent_twice_more() {
    let folder = folder("retries", &policy());
    let world = Arc::new(World::new(&policy()));
    *world.answer.lock().unwrap() = Answer::TurnedDown;
    for times in 1..=3 {
        let mut assembly = started(&folder, &world).unwrap();
        let result = assembly.send(&request());
        assert!(matches!(result, Err(Refusal::Blocked(_))), "{result:?}");
        assert_eq!(world.merges(), times);
    }
    *world.answer.lock().unwrap() = Answer::Merged;
    let mut assembly = started(&folder, &world).unwrap();
    let before = (content(&folder), world.asked());
    for _ in 0..2 {
        let Err(Refusal::Blocked(why)) = assembly.send(&request()) else {
            panic!("it was sent again");
        };
        assert_eq!(why.evidence_refs, ["retries:used_up"]);
    }
    // Nothing is asked or written any more.
    assert_eq!((content(&folder), world.asked()), before);
    // That is about this commit of this pull request, and no other one.
    let mut other = request();
    other.head_sha = Some(OTHER.into());
    let result = assembly.send(&other);
    assert!(matches!(&result, Err(r) if !format!("{r:?}").contains("retries")));
}

/// The same while it goes on running, and then it works the third time.
#[test]
fn s_p3_06_8_may_work_the_third_time() {
    let folder = folder("third", &policy());
    let world = Arc::new(World::new(&policy()));
    let mut assembly = started(&folder, &world).unwrap();
    *world.answer.lock().unwrap() = Answer::TurnedDown;
    assert!(assembly.send(&request()).is_err());
    assert!(assembly.send(&request()).is_err());
    *world.answer.lock().unwrap() = Answer::Merged;
    let result = assembly.send(&request());
    assert_eq!(result, Ok(ExecutorOutcome::CompleteAndTrigger));
    assert_eq!(world.merges(), 3);
}

#[test]
fn s_p3_06_8_without_an_answer_it_is_not_sent_again() {
    let folder = folder("silence", &policy());
    let world = Arc::new(World::new(&policy()));
    *world.answer.lock().unwrap() = Answer::Silence;
    for _ in 0..3 {
        let mut assembly = started(&folder, &world).unwrap();
        assert_eq!(assembly.send(&request()), Ok(ExecutorOutcome::Reconcile));
        assert_eq!(world.merges(), 1);
    }
}

/// It was turned down, and the audit does not say so: then nobody knows how often.
#[test]
fn s_p3_06_8_not_sent_if_it_cannot_be_counted() {
    let folder = folder("uncounted", &policy());
    let world = Arc::new(World::new(&policy()));
    *world.answer.lock().unwrap() = Answer::TurnedDown;
    let mut assembly = started(&folder, &world).unwrap();
    assert!(assembly.send(&request()).is_err());
    drop(assembly);
    let audit = folder.join("audit.jsonl");
    let whole = fs::read_to_string(&audit).unwrap();
    let kept: Vec<&str> = whole.lines().collect();
    let (last, before) = kept.split_last().unwrap();
    assert!(last.contains("the executor refused the merge"));
    let assert_unknown = |assembly: &mut Assembly| {
        let asked = world.asked().len();
        let Err(Refusal::Blocked(why)) = assembly.send(&request()) else {
            panic!("it was sent again");
        };
        assert_eq!(why.evidence_refs, ["retries:unknown"]);
        assert_eq!((world.merges(), world.asked().len()), (1, asked));
    };
    fs::write(&audit, before.join("\n") + "\n").unwrap();
    let mut assembly = started(&folder, &world).unwrap();
    assert_unknown(&mut assembly);
    drop(assembly);
    // The audit cannot be read any more while it runs.
    fs::write(&audit, &whole).unwrap();
    let mut assembly = started(&folder, &world).unwrap();
    fs::write(&audit, format!("{whole}{{}}\n")).unwrap();
    assert_unknown(&mut assembly);
}

/// It was sent more often than the other record knows of.
#[test]
fn s_p3_06_8_not_sent_if_the_audit_has_more() {
    let folder = folder("more", &policy());
    let world = Arc::new(World::new(&policy()));
    *world.answer.lock().unwrap() = Answer::TurnedDown;
    let operations = folder.join("operations.jsonl");
    let before = fs::read(&operations).unwrap();
    let mut assembly = started(&folder, &world).unwrap();
    assert!(assembly.send(&request()).is_err());
    drop(assembly);
    fs::write(&operations, before).unwrap();
    let mut assembly = started(&folder, &world).unwrap();
    let Err(Refusal::Blocked(why)) = assembly.send(&request()) else {
        panic!("it was sent again");
    };
    assert_eq!(why.evidence_refs, ["retries:unknown"]);
    assert_eq!(world.merges(), 1);
}

// --- The notice to the Owner ----------------------------------------------------------------

fn notices(folder: &Path) -> Vec<Value> {
    let text = fs::read_to_string(folder.join("notices.jsonl")).unwrap();
    assert!(text.ends_with('\n'), "{text}");
    text.lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

fn refs(result: Result<ExecutorOutcome, Refusal>) -> Vec<String> {
    match result {
        Err(Refusal::Blocked(why)) => why.evidence_refs,
        other => panic!("{other:?}"),
    }
}

/// As soon as it was turned down for the last time, and not only when it is asked for again.
#[test]
fn s_p3_06_8_owner_is_told_once_at_the_limit() {
    let folder = folder("notice", &policy());
    let world = Arc::new(World::new(&policy()));
    *world.answer.lock().unwrap() = Answer::TurnedDown;
    let file = folder.join("notices.jsonl");
    let mut assembly = started(&folder, &world).unwrap();
    for _ in 0..2 {
        assert!(assembly.send(&request()).is_err());
        assert!(!file.exists());
    }
    let third = refs(assembly.send(&request()));
    assert!(!third.iter().any(|r| r.starts_with("notice")), "{third:?}");
    let told = fs::read(&file).unwrap();
    let [notice] = &notices(&folder)[..] else {
        panic!("{told:?}");
    };
    let key = OperationKey::for_request(&request());
    let time = notice["time"].as_str().unwrap().to_owned();
    assert_eq!(
        *notice,
        json!({
            "operation_sha256": digest(key.as_str().as_bytes()), "state": "retries_used_up",
            "time": time, "waited_seconds": null,
        })
    );
    assert!(time.starts_with("20") && time.ends_with('Z'), "{time}");
    // Nothing of the request.
    let text = String::from_utf8(told.clone()).unwrap();
    for part in ["example", "agent", "develop", HEAD, key.as_str()] {
        assert!(!text.contains(part), "{part}");
    }
    // Neither again nor by the next program.
    assert_eq!(refs(assembly.send(&request())), ["retries:used_up"]);
    drop(assembly);
    let mut assembly = started(&folder, &world).unwrap();
    assert_eq!(refs(assembly.send(&request())), ["retries:used_up"]);
    assert_eq!(fs::read(&file).unwrap(), told);
}

/// Then nobody was told, so it is an error of its own, until it works.
#[test]
fn s_p3_06_8_notice_that_cannot_be_written_is_an_error() {
    let folder = folder("no_notice", &policy());
    let world = Arc::new(World::new(&policy()));
    *world.answer.lock().unwrap() = Answer::TurnedDown;
    let file = folder.join("notices.jsonl");
    fs::create_dir(&file).unwrap();
    let mut assembly = started(&folder, &world).unwrap();
    for _ in 0..2 {
        assert_ne!(refs(assembly.send(&request())), ["retries:used_up"]);
    }
    for _ in 0..2 {
        let why = refs(assembly.send(&request()));
        assert_eq!(why, ["retries:used_up", "notice:not_written"]);
    }
    assert_eq!(world.merges(), 3);
    fs::remove_dir(&file).unwrap();
    assert_eq!(refs(assembly.send(&request())), ["retries:used_up"]);
    assert_eq!(notices(&folder).len(), 1);
}

/// The file by itself, as the periodic check will use it too.
#[test]
fn s_p3_06_8_notices_are_one_for_each_operation() {
    let folder = folder("notices", &policy());
    let file = folder.join("notices.jsonl");
    let tell = |key: &str, waited| notify(&file, &CLOCK, key, State::RetriesUsedUp, waited).is_ok();
    assert!(tell("one", None) && tell("two", Some(3600)) && tell("one", Some(5)));
    let found = notices(&folder);
    assert_eq!(found.len(), 2);
    assert_eq!(found[1]["operation_sha256"], json!(digest(b"two")));
    assert_eq!(found[1]["waited_seconds"], json!(3600));

    // One that was cut off is no notice, and does not spoil the next one.
    let whole = fs::read(&file).unwrap();
    let hash = digest(b"three");
    let part = format!("{{\"operation_sha256\":\"{hash}\",\"state\":\"retries_used_up\"");
    fs::write(&file, [&whole, part.as_bytes()].concat()).unwrap();
    assert!(tell("three", None));
    let text = fs::read_to_string(&file).unwrap();
    let last: Value = serde_json::from_str(text.lines().last().unwrap()).unwrap();
    assert_eq!(last["operation_sha256"], json!(hash));
    assert!(tell("three", None) && tell("one", None));
    assert_eq!(fs::read_to_string(&file).unwrap(), text);
    assert!(text.as_bytes().starts_with(&whole));
    let of_three = text.lines().filter(|l| l.contains(&hash));
    assert_eq!(of_three.count(), 2);
    assert_eq!(text.lines().count(), 4);

    // Another state is another notice.
    let other = text.replace("retries_used_up", "something_else");
    fs::write(&file, &other).unwrap();
    assert!(tell("one", None));
    assert_eq!(fs::read_to_string(&file).unwrap().lines().count(), 5);

    // Not through another name, nor where there is no folder.
    fs::hard_link(&file, folder.join("extra")).unwrap();
    let before = fs::read(&file).unwrap();
    assert!(!tell("four", None));
    assert_eq!(fs::read(&file).unwrap(), before);
    let nowhere = folder.join("missing/notices.jsonl");
    assert!(notify(&nowhere, &CLOCK, "one", State::RetriesUsedUp, None).is_err());
}

// --- 06-11: only one at a time --------------------------------------------------------------

const CASE: &str = "ELUSLOT_TEST_ASSEMBLY_CASE";
const TO_THE_END: &str = "ELUSLOT_TEST_ASSEMBLY_STAYS";

/// This test program once more, as another program with the same records. It writes down what
/// it asks for, and that it is started.
fn another(folder: &Path, stays: bool) -> Child {
    for file in ["asked.txt", "started.txt"] {
        let _ = fs::remove_file(folder.join(file));
    }
    let mut command = Command::new(env::current_exe().unwrap());
    command
        .args(["--exact", "s_p3_06_11_plays_the_other_program"])
        .env(CASE, folder)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if stays {
        command.env(TO_THE_END, "1");
    }
    command.spawn().unwrap()
}

/// Not a test by itself: does nothing unless it is started by one. Ends as `main` would.
#[test]
fn s_p3_06_11_plays_the_other_program() -> Result<(), NotStarted> {
    let Some(folder) = env::var_os(CASE).map(PathBuf::from) else {
        return Ok(());
    };
    let world = World {
        told: Some(folder.join("asked.txt")),
        ..World::new(&policy())
    };
    let assembly = started(&folder, &Arc::new(world))?;
    fs::write(folder.join("started.txt"), "").unwrap();
    // Until it is ended from outside; at most this long if nobody does.
    let end = Instant::now() + Duration::from_secs(120);
    while env::var_os(TO_THE_END).is_some() && Instant::now() < end {
        sleep(Duration::from_millis(20));
    }
    drop(assembly);
    Ok(())
}

#[test]
fn s_p3_06_11_second_program_sends_nothing_and_fails() {
    let folder = folder("second", &policy());
    let world = Arc::new(World::new(&policy()));
    let first = started(&folder, &world).unwrap();
    let before = content(&folder);
    let status = another(&folder, false).wait().unwrap();
    assert!(status.code().is_some_and(|code| code != 0), "{status}");
    assert!(!folder.join("asked.txt").exists());
    assert_eq!(content(&folder), before);
    // Nor in the same process.
    let asked = world.asked();
    let why = started(&folder, &world).unwrap_err();
    assert_eq!((why.check, world.asked()), (Check::Alone, asked));
    // Another spelling of the folder is the same folder.
    let spelled = folder
        .join("..")
        .join(folder.file_name().unwrap().to_ascii_uppercase());
    assert_eq!(started(&spelled, &world).unwrap_err().check, Check::Alone);

    drop(first);
    let status = another(&folder, false).wait().unwrap();
    assert!(status.success(), "{status}");
    assert!(folder.join("asked.txt").exists() && folder.join("started.txt").exists());
    assert!(started(&folder, &world).is_ok());
}

/// However it ends: nothing has to be cleaned up by hand.
#[test]
fn s_p3_06_11_cut_off_does_not_block_the_next() {
    let folder = folder("cut_off", &policy());
    let world = Arc::new(World::new(&policy()));
    let mut other = another(&folder, true);
    let end = Instant::now() + Duration::from_secs(100);
    while !folder.join("started.txt").exists() {
        assert!(other.try_wait().unwrap().is_none() && Instant::now() < end);
        sleep(Duration::from_millis(20));
    }
    assert_eq!(started(&folder, &world).unwrap_err().check, Check::Alone);
    other.kill().unwrap();
    other.wait().unwrap();
    assert!(folder.join("running.lock").exists());
    assert!(started(&folder, &world).is_ok());
}

/// That the lock cannot be had says nothing about another program.
#[test]
fn s_p3_06_11_says_why_there_is_no_lock() {
    let folder = folder("no_lock", &policy());
    let world = Arc::new(World::new(&policy()));
    let lock = folder.join("running.lock");
    let start = || started(&folder, &world);
    fs::create_dir(&lock).unwrap();
    let other = assert_not_started((&folder, &world), start, Check::Alone, "a folder");
    fs::remove_dir(&lock).unwrap();
    fs::write(&lock, "").unwrap();
    let set = |is_readonly: bool| {
        let mut rights = fs::metadata(&lock).unwrap().permissions();
        rights.set_readonly(is_readonly);
        fs::set_permissions(&lock, rights).unwrap();
    };
    set(true);
    let why = assert_not_started((&folder, &world), start, Check::Alone, "read only");
    assert_eq!(why, other);
    assert!(!why.why.contains("another"), "{why}");
    set(false);
    let first = start().unwrap();
    let why = start().unwrap_err();
    assert_eq!(why.why, "another one is running");
    drop(first);
    assert!(start().is_ok());
    assert_eq!(world.merges(), 0);
}

/// One that is not started for another reason holds nobody back.
#[test]
fn s_p3_06_11_failed_start_gives_the_place_back() {
    let folder = folder("gives_back", &policy());
    let world = Arc::new(World::new(&policy()));
    assert!(start_by(&folder, &world, None, None).is_err());
    assert!(started(&folder, &world).is_ok());
}

// --- What earlier programs left -------------------------------------------------------------

#[test]
fn s_p3_06_11_tidies_only_its_own_and_only_alone() {
    let folder = folder("tidy", &policy());
    let world = Arc::new(World::new(&policy()));
    let work = folder.join("work");
    // Made if it is not there.
    drop(started(&folder, &world).unwrap());
    assert!(work.is_dir());
    let ours = ["gh-1-0", "gh-4294967295-12"];
    let others = [
        "gh-1",
        "gh--1",
        "gh-1-",
        "gh-1-0-2",
        "gh-1-x",
        "gh-x-1",
        "gh-+1-1",
        "xgh-1-0",
        "gh-1-0.txt",
        "notes",
    ];
    let fill = || {
        for name in ours.iter().chain(&others) {
            fs::create_dir_all(work.join(name).join("deep")).unwrap();
            fs::write(work.join(name).join("deep/file"), "x").unwrap();
        }
        // A file is no folder of ours, whatever it is called.
        fs::write(work.join("gh-7-7"), "x").unwrap();
        fs::create_dir_all(folder.join("gh-1-0")).unwrap();
    };
    let found = || {
        let names = fs::read_dir(&work).unwrap().map(|e| e.unwrap().file_name());
        names.count()
    };
    let first = started(&folder, &world).unwrap();
    fill();
    let all = found();
    assert_eq!(all, ours.len() + others.len() + 1);
    assert!(started(&folder, &world).is_err());
    assert_eq!(found(), all);
    drop(first);
    drop(started(&folder, &world).unwrap());
    for name in ours {
        assert!(!work.join(name).exists(), "{name}");
    }
    assert_eq!(found(), all - ours.len());
    assert!(work.join("notes/deep/file").exists() && work.join("gh-7-7").is_file());
    assert!(folder.join("gh-1-0").is_dir());

    // Nothing else of that name is taken for it.
    fs::remove_dir_all(&work).unwrap();
    fs::write(&work, "x").unwrap();
    let start = || started(&folder, &world);
    assert_not_started((&folder, &world), start, Check::Files, "a file");
}
