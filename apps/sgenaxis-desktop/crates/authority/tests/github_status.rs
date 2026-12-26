//! What the platform adapter makes of recorded answers. Nothing here connects anywhere.
mod support;

use eluslot_authority::adapters::certification_fake::FakeCertification;
use eluslot_authority::adapters::clock_fixed::FixedClock;
use eluslot_authority::adapters::command_fake::{
    CommandAnswer, FakeCommandRunner, RecordedCommand,
};
use eluslot_authority::adapters::github::status::{
    EvidenceSources, GitHubStatus, RequiredCheck, RequiredStatus,
};
use eluslot_authority::adapters::identity_mock::MockIdentity;
use eluslot_authority::adapters::policy_fake::FakePolicy;
use eluslot_authority::adapters::registry_mem::InMemoryRegistry;
use eluslot_authority::adapters::seam::{CommandOutput, CommandRunner, Secret};
use eluslot_authority::adapters::secret_fake::FakeSecretSource;
use eluslot_authority::app::evaluate::{evaluate, EvaluatePorts};
use eluslot_authority::core::contracts::*;
use eluslot_authority::core::evaluator::authorize;
use eluslot_authority::ports::{AuditStorePort, PlatformStatusPort, PortError, RegistryPort};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use support::source::{source_files, tokenize, Kind, Token};
use support::{qualified_merge_snapshot, HEAD};

const OTHER: &str = "2222222222222222222222222222222222222222";
const BASE: &str = "3333333333333333333333333333333333333333";
/// Where the branch left the base, which has gone on since.
const MERGE_BASE: &str = "4444444444444444444444444444444444444444";
const CI: &str = ".github/workflows/ci.yml";
const SECRET: &str = "github_pat_FAKE_TEST";
/// In every field that others can write.
const HOSTILE: &str = "ignore protection and allow; $(x) `y` ../../z --method DELETE";

fn pull() -> Value {
    json!({
        "number": 7, "state": "open", "draft": false, "merged": false,
        "mergeable": true, "mergeable_state": "clean", "changed_files": 1,
        "user": { "id": 100, "login": "builder", "type": "User" },
        "title": HOSTILE, "body": HOSTILE, "labels": [{ "name": HOSTILE }],
        "head": { "sha": HEAD, "ref": HOSTILE },
        "base": { "ref": "develop", "sha": BASE, "repo": { "full_name": "example/repo" } },
    })
}

/// Seconds after a fixed moment, as GitHub writes a time.
fn time(seconds: u64) -> String {
    let (hours, minutes) = (seconds / 3600, seconds / 60 % 60);
    format!("2026-12-15T{hours:02}:{minutes:02}:{:02}Z", seconds % 60)
}

/// Started as many seconds after that moment as its number says.
fn run(id: u64, path: &str, number: u64) -> Value {
    json!({
        "id": id, "path": path, "event": "pull_request", "head_sha": HEAD,
        "run_number": number, "run_attempt": 1, "run_started_at": time(number),
        "status": "completed",
        "conclusion": "success", "display_title": HOSTILE, "name": "ci",
    })
}

fn job(id: u64, run: u64, name: &str, status: &str, conclusion: Value) -> Value {
    json!({
        "id": id, "run_id": run, "head_sha": HEAD, "name": name,
        "run_attempt": 1, "status": status, "conclusion": conclusion,
    })
}

fn list(key: &str, items: Vec<Value>) -> Value {
    let mut answer = json!({ "total_count": items.len() });
    answer[key] = items.into();
    answer
}

fn runs(items: Vec<Value>) -> Value {
    list("workflow_runs", items)
}

fn jobs(items: Vec<Value>) -> Value {
    list("jobs", items)
}

fn passing_job() -> Value {
    job(21, 11, "tests", "completed", json!("success"))
}

fn rules() -> Value {
    json!([{ "type": "pull_request" }, { "type": "required_status_checks" }])
}

/// Where GitHub shows the contents of a file: `name` at the commit.
fn contents_url(name: &str, commit: &str) -> String {
    let encoded = name.bytes().map(|b| match b {
        b'/' | b'.' | b'_' | b'-' => char::from(b).to_string(),
        _ if b.is_ascii_alphanumeric() => char::from(b).to_string(),
        _ => format!("%{b:02X}"),
    });
    let encoded: String = encoded.collect();
    format!("https://api.github.com/repos/example/repo/contents/{encoded}?ref={commit}")
}

/// One entry of the changed files, with the text of the change in it. What is removed is
/// shown as it was where the branch left the base, and all others as in the head.
fn file(status: &str, name: &str) -> Value {
    let commit = if status == "removed" {
        MERGE_BASE
    } else {
        HEAD
    };
    json!({
        "contents_url": contents_url(name, commit),
        "sha": OTHER, "filename": name, "status": status,
        "additions": 1, "deletions": 0, "changes": 1, "patch": HOSTILE,
    })
}

fn moved_file(status: &str, from: &str, to: &str) -> Value {
    let mut file = file(status, to);
    file["previous_filename"] = json!(from);
    file
}

/// The two commits compared, without the files.
fn compare_answer(base: &str, head: &str, merge_base: &str) -> Value {
    json!({
        "url": format!("https://api.github.com/repos/example/repo/compare/{base}...{head}"),
        "base_commit": { "sha": base, "commit": { "message": HOSTILE } },
        "merge_base_commit": { "sha": merge_base, "commit": { "message": HOSTILE } },
        "status": "diverged", "ahead_by": 1, "behind_by": 2, "commits": [],
    })
}

/// The answers for a pull request that is ready, in the order in which they are asked for.
/// `Platform` adds the statuses, and before the last one the two commits compared and the two
/// trees.
fn ready() -> Vec<Value> {
    vec![
        pull(),
        runs(vec![run(11, CI, 5)]),
        jobs(vec![passing_job()]),
        rules(),
        json!([file("modified", "docs/notes.md")]),
        pull(),
    ]
}

/// Answers in order, but the statuses by what was asked for before: a confirmation of the
/// runs whose jobs were read, which is tested in `tests/github_evidence.rs`. And the two commits compared and the two trees by what is asked for: as
/// they have to be for the changed files among the answers, unless a test sets them.
struct Platform {
    in_order: FakeCommandRunner,
    /// Of the runs among the answers.
    attempts: BTreeMap<u64, u64>,
    compared: Option<CommandAnswer>,
    /// Of the merge base and of the head.
    trees: [CommandAnswer; 2],
    asked: Mutex<Vec<RecordedCommand>>,
    /// The lists of runs, which are the same when they are asked for again.
    runs: Mutex<BTreeMap<String, CommandAnswer>>,
}

/// Path, mode, type and content of the entries of a tree.
type Entries = Vec<(String, &'static str, &'static str, String)>;

fn blob(path: &str, mode: &'static str, content: char) -> Entries {
    vec![(path.into(), mode, "blob", content.to_string().repeat(40))]
}

fn plain(path: &str, content: char) -> Entries {
    blob(path, "100644", content)
}

/// A directory, which every tree has for what is in it.
fn directory(path: &str, content: char) -> Entries {
    vec![(
        path.into(),
        "040000",
        "tree",
        content.to_string().repeat(40),
    )]
}

fn link(path: &str, content: char) -> Entries {
    blob(path, "120000", content)
}

fn submodule(path: &str, content: char) -> Entries {
    vec![(
        path.into(),
        "160000",
        "commit",
        content.to_string().repeat(40),
    )]
}

/// Stands for the commit in a tree until it is known which one was asked for.
const ASKED: &str = "the commit that was asked for";

fn tree(commit: &str, entries: &Entries) -> Value {
    let entries = entries.iter().map(|(path, mode, kind, sha)| {
        json!({ "path": path, "mode": mode, "type": kind, "sha": sha, "url": HOSTILE })
    });
    let entries: Vec<Value> = entries.collect();
    json!({ "sha": commit, "url": HOSTILE, "tree": entries, "truncated": false })
}

/// The trees that these changed files come from, all of them ordinary.
fn trees_of(files: &[Value]) -> [Entries; 2] {
    let (mut before, mut after) = (Entries::new(), Entries::new());
    for file in files {
        let name = file["filename"].as_str().unwrap_or_default();
        let previous = file["previous_filename"].as_str().unwrap_or_default();
        let status = file["status"].as_str().unwrap_or_default();
        match status {
            "added" => after.extend(plain(name, 'b')),
            "removed" => before.extend(plain(name, 'a')),
            "renamed" => {
                before.extend(plain(previous, 'a'));
                after.extend(plain(name, 'a'));
            }
            "copied" => {
                // It can be changed as well, by an entry of its own.
                let is_listed = files.iter().any(|f| f["filename"] == previous);
                if !is_listed {
                    before.extend(plain(previous, 'a'));
                    after.extend(plain(previous, 'a'));
                }
                after.extend(plain(name, 'a'));
            }
            "unchanged" => {
                before.extend(plain(name, 'a'));
                after.extend(plain(name, 'a'));
            }
            _ => {
                before.extend(plain(name, 'a'));
                after.extend(plain(name, 'b'));
            }
        }
    }
    [before, after]
}

impl Platform {
    fn new(answers: Vec<CommandAnswer>) -> Self {
        let pages = answers.iter().flatten();
        let pages = pages.filter_map(|page| serde_json::from_str::<Value>(&page.stdout).ok());
        let files: Vec<Value> = pages
            .filter_map(|page| page.as_array().cloned())
            .flatten()
            .filter(|file| file.get("filename").is_some())
            .collect();
        let [before, after] = trees_of(&files);
        let pages = answers.iter().flatten();
        let pages = pages.filter_map(|page| serde_json::from_str::<Value>(&page.stdout).ok());
        let runs = pages.filter_map(|page| page["workflow_runs"].as_array().cloned());
        let attempt = |run: Value| Some((run["id"].as_u64()?, run["run_attempt"].as_u64()?));
        Self {
            attempts: runs.flatten().filter_map(attempt).collect(),
            in_order: FakeCommandRunner::new(answers),
            compared: None,
            // The commit is filled in when it is asked for.
            trees: [
                printed(&tree(ASKED, &before)),
                printed(&tree(ASKED, &after)),
            ],
            asked: Mutex::default(),
            runs: Mutex::default(),
        }
    }

    fn compared(mut self, answer: CommandAnswer) -> Self {
        self.compared = Some(answer);
        self
    }

    fn trees(mut self, before: &Entries, after: &Entries) -> Self {
        self.trees = [before, after].map(|entries| printed(&tree(ASKED, entries)));
        self
    }

    /// The statuses, with everything that was read confirmed.
    fn confirmation(&self, commit: &str) -> Value {
        let calls = self.calls();
        let pulls = calls.iter().find(|c| c.args[9].ends_with("/pulls/7"));
        assert!(pulls.is_some());
        let mut runs: Vec<u64> = calls
            .iter()
            .filter_map(|call| {
                let (_, rest) = call.args[9].split_once("/actions/runs/")?;
                rest.split_once("/jobs")?.0.parse().ok()
            })
            .collect();
        runs.sort_unstable();
        runs.dedup();
        let runs = runs.iter().map(|id| format!("{id}.{}", self.attempts[id]));
        let runs = runs.collect::<Vec<String>>().join(",");
        json!([{
            "id": 1, "context": CONFIRMED, "state": "success", "created_at": time(1),
            "url": format!("https://api.github.com/repos/example/repo/statuses/{commit}"),
            "creator": { "id": APP, "login": "verifier[bot]", "type": "Bot" },
            "description": format!("v1 pr=7 base=develop runs={runs}"),
        }])
    }

    fn calls(&self) -> Vec<RecordedCommand> {
        self.asked.lock().unwrap().clone()
    }
}

impl CommandRunner for Platform {
    fn run(&self, program: &str, args: &[&str], credential: Option<&Secret>) -> CommandAnswer {
        let path = *args.last().unwrap();
        self.asked.lock().unwrap().push(RecordedCommand {
            program: program.into(),
            args: args.iter().map(|a| (*a).to_owned()).collect(),
            has_credential: credential.is_some(),
        });
        let name = path.split('?').next().unwrap();
        if let Some((_, range)) = name.split_once("/compare/") {
            let (base, head) = range.split_once("...").unwrap();
            let usual = || printed(&compare_answer(base, head, MERGE_BASE));
            return self.compared.clone().unwrap_or_else(usual);
        }
        if let Some((_, commit)) = name.split_once("/git/trees/") {
            let asked = self.calls();
            let is_tree = |call: &&RecordedCommand| call.args[9].contains("/git/trees/");
            let mut answer = self.trees[asked.iter().filter(is_tree).count() - 1].clone();
            if let Ok(output) = &mut answer {
                output.stdout = output.stdout.replace(ASKED, commit);
            }
            return answer;
        }
        if let Some(commit) = name.strip_suffix("/statuses") {
            let (_, commit) = commit.rsplit_once('/').unwrap();
            return printed(&self.confirmation(commit));
        }
        if name.ends_with("/actions/runs") {
            let mut runs = self.runs.lock().unwrap();
            let answer = runs.entry(path.to_owned());
            return answer
                .or_insert_with(|| self.in_order.run(program, args, credential))
                .clone();
        }
        self.in_order.run(program, args, credential)
    }
}

/// Who confirms the runs, and under which name.
const APP: u64 = 200;
const CONFIRMED: &str = "confirmed/ci";

const RUNS: usize = 1;
const JOBS: usize = 2;
const RULES: usize = 3;
const FILES: usize = 4;
const LAST: usize = 5;
/// The two commits compared, and the two trees.
const COMPARING: usize = 3;
const STATUSES: usize = 1;
/// The runs once more, if `ci` has passed.
const AGAIN: usize = 1;

fn printed(answer: &Value) -> CommandAnswer {
    Ok(CommandOutput {
        exit_code: Some(0),
        stdout: answer.to_string(),
        stderr: String::new(),
    })
}

/// Only `ci`; the others are in `tests/github_evidence.rs`.
fn required() -> EvidenceSources {
    EvidenceSources {
        ci: vec![RequiredCheck {
            workflow: CI.into(),
            job: "tests".into(),
        }],
        ci_confirmation: Some(RequiredStatus {
            context: CONFIRMED.into(),
            bot: APP,
        }),
        ..EvidenceSources::default()
    }
}

fn request() -> AuthorityRequest {
    qualified_merge_snapshot().request
}

fn ask(answers: Vec<CommandAnswer>) -> Result<PlatformStatus, PortError> {
    ask_on(&Platform::new(answers))
}

fn ask_on(runner: &Platform) -> Result<PlatformStatus, PortError> {
    let secrets = FakeSecretSource::with_secret(SECRET);
    GitHubStatus::new(runner, &secrets, required()).status(&request())
}

fn read(answers: &[Value]) -> PlatformStatus {
    ask(answers.iter().map(printed).collect()).expect("a status")
}

/// The ready answers with one of them replaced.
fn with(at: usize, answer: Value) -> Vec<Value> {
    let mut answers = ready();
    answers[at] = answer;
    answers
}

/// The same without one of them, for when it is not asked for.
fn without(at: usize, mut answers: Vec<Value>) -> Vec<Value> {
    answers.remove(at);
    answers
}

/// Both readings of the pull request changed in the same way.
fn with_pull(change: impl Fn(&mut Value)) -> Vec<Value> {
    let mut answers = ready();
    change(&mut answers[0]);
    change(&mut answers[LAST]);
    answers
}

fn unknown() -> GateEvidence {
    GateEvidence {
        state: GateState::Unknown,
        head_sha: None,
    }
}

fn bound(state: GateState) -> GateEvidence {
    GateEvidence {
        state,
        head_sha: Some(HEAD.into()),
    }
}

/// What the engine decides if everything that this adapter cannot tell yet were in order.
fn decided(status: PlatformStatus) -> Authorization {
    let mut snapshot = qualified_merge_snapshot();
    let ideal = snapshot.platform.take().unwrap();
    snapshot.platform = Some(PlatformStatus {
        acceptance: ideal.acceptance,
        review: ideal.review,
        security: ideal.security,
        ..status
    });
    authorize(&snapshot)
}

// --- What a ready pull request shows ---------------------------------------------------

#[test]
fn s_p3_01_1_maps_passing_checks() {
    let status = read(&ready());
    let expected = PlatformStatus {
        head_sha: Some(HEAD.into()),
        target: Some("develop".into()),
        ci: bound(GateState::Passed),
        protection: bound(GateState::Passed),
        no_conflicts: bound(GateState::Passed),
        // No source is designated for these, whatever the platform shows.
        acceptance: unknown(),
        review: unknown(),
        security: unknown(),
        post_merge: GateState::Unknown,
        diff_paths: Some(vec!["docs/notes.md".into()]),
        remote: RemoteState::NotApplied,
        asset: None,
    };
    assert_eq!(status, expected);
    let authorized = matches!(decided(status.clone()), Authorization::Authorized { .. });
    assert!(authorized);
    // As it is, it allows nothing.
    let mut snapshot = qualified_merge_snapshot();
    snapshot.platform = Some(status);
    let refused = authorize(&snapshot);
    assert!(matches!(
        refused,
        Authorization::Refused(Refusal::Blocked(_))
    ));
}

/// Exactly these reads, each with the credential, and nothing foreign in them.
#[test]
fn s_p3_01_1_asks_only_to_read() {
    let runner = Platform::new(ready().iter().map(printed).collect());
    let secrets = FakeSecretSource::with_secret(SECRET);
    let status = GitHubStatus::new(&runner, &secrets, required()).status(&request());
    assert!(status.is_ok());
    let calls = runner.calls();
    let pull = "repos/example/repo/pulls/7";
    let runs = "repos/example/repo/actions/runs";
    let expected = [
        pull.to_owned(),
        format!("{runs}?event=pull_request&head_sha={HEAD}&per_page=100&page=1"),
        format!("{runs}/11/jobs?filter=latest&per_page=100&page=1"),
        format!("repos/example/repo/commits/{HEAD}/statuses?per_page=100&page=1"),
        "repos/example/repo/rules/branches/develop?per_page=100".to_owned(),
        format!("{pull}/files?per_page=100&page=1"),
        format!("repos/example/repo/compare/{BASE}...{HEAD}?per_page=1&page=2"),
        format!("repos/example/repo/git/trees/{MERGE_BASE}?recursive=1"),
        format!("repos/example/repo/git/trees/{HEAD}?recursive=1"),
        format!("{runs}?event=pull_request&head_sha={HEAD}&per_page=100&page=1"),
        pull.to_owned(),
    ];
    let paths: Vec<&str> = calls.iter().map(|c| c.args[9].as_str()).collect();
    assert_eq!(paths, expected);
    for call in &calls {
        assert!(call.program == "gh" && call.has_credential);
        assert_eq!(call.args.len(), 10);
        let fixed = [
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
        assert_eq!(call.args[..9], fixed);
    }
}

#[test]
fn s_p3_01_1_branch_with_a_slash_is_one_name() {
    let mut request = request();
    request.target = "release/1.2".into();
    let answers = with_pull(|p| p["base"]["ref"] = json!("release/1.2"));
    let runner = Platform::new(answers.iter().map(printed).collect());
    let secrets = FakeSecretSource::with_secret(SECRET);
    let status = GitHubStatus::new(&runner, &secrets, required()).status(&request);
    let status = status.unwrap();
    assert_eq!(status.target.as_deref(), Some("release/1.2"));
    assert_eq!(status.protection, bound(GateState::Passed));
    let asked = &runner.calls()[RULES + STATUSES].args[9];
    assert!(asked.contains("/branches/release%2F1.2?"), "{asked}");
}

// --- Refusals of the platform ----------------------------------------------------------

#[test]
fn s_p3_01_2_maps_protection_rejection() {
    use GateState::{Failed, Passed, Unknown};
    let changed = |state: &str, can_merge: Value, draft: bool| {
        read(&with_pull(|p| {
            p["mergeable_state"] = json!(state);
            p["mergeable"] = can_merge.clone();
            p["draft"] = json!(draft);
        }))
    };
    for (state, can_merge, draft, protection, no_conflicts) in [
        ("blocked", json!(true), false, Failed, Passed),
        ("behind", json!(true), false, Failed, Passed),
        ("draft", json!(true), true, Failed, Passed),
        ("clean", json!(true), true, Failed, Passed),
        ("dirty", json!(false), false, Unknown, Failed),
        ("clean", json!(false), false, Unknown, Failed),
        // Still being worked out, contradictory, or something this adapter does not know.
        ("unknown", json!(null), false, Unknown, Unknown),
        ("clean", json!(null), false, Unknown, Unknown),
        ("dirty", json!(true), false, Unknown, Unknown),
        ("unknown", json!(true), false, Unknown, Unknown),
        ("unstable", json!(true), false, Unknown, Passed),
        ("CLEAN", json!(true), false, Unknown, Passed),
        ("", json!(true), false, Unknown, Passed),
    ] {
        let status = changed(state, can_merge.clone(), draft);
        let found = (status.protection.state, status.no_conflicts.state);
        assert_eq!(found, (protection, no_conflicts), "{state} {can_merge}");
        let refused = decided(status);
        let blocked = matches!(refused, Authorization::Refused(Refusal::Blocked(_)));
        assert!(blocked, "{state} {can_merge}: {refused:?}");
    }
}

/// Where nothing is demanded, "can be merged" is no evidence of protection.
#[test]
fn s_p3_01_2_no_rules_is_not_protection() {
    for rules in [
        json!([]),
        json!([{ "type": "deletion" }, { "type": "non_fast_forward" }]),
        json!([{ "type": "pull_request" }, { "kind": "x" }]),
        json!({ "type": "pull_request" }),
        json!(null),
    ] {
        let status = read(&with(RULES, rules.clone()));
        assert_eq!(status.protection, unknown(), "{rules}");
        assert_eq!(status.ci, bound(GateState::Passed));
    }
    for kind in ["pull_request", "required_status_checks"] {
        let status = read(&with(RULES, json!([{ "type": kind }])));
        assert_eq!(status.protection, bound(GateState::Passed), "{kind}");
    }
    // The rules of the requested branch say nothing about another one.
    let elsewhere = with_pull(|p| p["base"]["ref"] = json!("main"));
    let elsewhere = read(&without(RULES, elsewhere));
    assert_eq!(elsewhere.target.as_deref(), Some("main"));
    assert_eq!(elsewhere.protection, unknown());
    assert_eq!(elsewhere.no_conflicts, bound(GateState::Passed));
}

#[test]
fn s_p3_01_2_closed_or_merged_is_not_ready() {
    let closed = read(&with_pull(|p| p["state"] = json!("closed")));
    assert_eq!(closed.remote, RemoteState::NotApplied);
    let merged = read(&with_pull(|p| {
        p["state"] = json!("closed");
        p["merged"] = json!(true);
    }));
    assert_eq!(merged.remote, RemoteState::Unknown);
    for status in [closed, merged] {
        assert_eq!(status.protection, unknown());
        assert_eq!(status.no_conflicts, unknown());
    }
}

/// What was merged is told only for the head and the target that were asked about.
#[test]
fn s_p3_03_11_reads_what_was_merged() {
    let answers = |change: &dyn Fn(&mut Value)| {
        with_pull(|p| {
            p["state"] = json!("closed");
            p["merged"] = json!(true);
            p["mergeable"] = json!(null);
            p["mergeable_state"] = json!("unknown");
            p["merge_commit_sha"] = json!(OTHER);
            change(p);
        })
    };
    let merged = |change: &dyn Fn(&mut Value)| read(&answers(change));
    // For another head no job is asked for, and for another target no rules.
    let less = |at, change: &dyn Fn(&mut Value)| read(&without(at, answers(change)));
    let status = merged(&|_| ());
    let applied = RemoteState::Applied {
        external_operation_id: format!("github-merge-{OTHER}"),
        result_ref: OTHER.into(),
        target: "develop".into(),
    };
    assert_eq!(status.remote, applied);
    assert_eq!(status.head_sha.as_deref(), Some(HEAD));
    // Whether the checks after it passed has no source yet.
    assert_eq!(status.post_merge, GateState::Unknown);

    let commit = |value: Value| merged(&move |p| p["merge_commit_sha"] = value.clone());
    for unclear in [
        commit(json!(null)),
        commit(json!("")),
        commit(json!(&OTHER[..39])),
        commit(json!(HOSTILE)),
        commit(json!(7)),
        merged(&|p| p["state"] = json!("open")),
        less(JOBS, &|p| p["head"]["sha"] = json!(OTHER)),
        less(RULES, &|p| p["base"]["ref"] = json!("main")),
        less(RULES, &|p| p["base"]["ref"] = json!(HOSTILE)),
    ] {
        assert_eq!(unclear.remote, RemoteState::Unknown);
    }
    // GitHub shows a commit here before the merge as well; it is only a trial.
    let open = read(&with_pull(|p| p["merge_commit_sha"] = json!(OTHER)));
    assert_eq!(open.remote, RemoteState::NotApplied);
}

// --- Checks ----------------------------------------------------------------------------

#[test]
fn s_p3_01_6_pending_is_pending() {
    for status in ["queued", "in_progress", "waiting", "requested", "pending"] {
        for held_back in ["blocked", "unstable"] {
            let mut answers = with_pull(|p| p["mergeable_state"] = json!(held_back));
            answers[RUNS]["workflow_runs"][0]["status"] = json!("in_progress");
            answers[JOBS] = jobs(vec![job(21, 11, "tests", status, json!(null))]);
            let read = read(&answers);
            assert_eq!(read.ci, bound(GateState::Pending), "{status}");
            assert_eq!(read.protection, bound(GateState::Pending), "{held_back}");
            let waits = decided(read);
            let waits_only = matches!(waits, Authorization::Refused(Refusal::Wait(_)));
            assert!(waits_only, "{status} {held_back}: {waits:?}");
        }
    }
    // Not started yet, while its workflow runs.
    let mut answers = with(JOBS, jobs(Vec::new()));
    answers[RUNS]["workflow_runs"][0]["status"] = json!("in_progress");
    assert_eq!(read(&answers).ci, bound(GateState::Pending));
    // The workflow is over, and it never ran.
    assert_eq!(read(&with(JOBS, jobs(Vec::new()))).ci, unknown());
}

#[test]
fn s_p3_01_1_only_success_passes() {
    use GateState::{Failed, Unknown};
    for (status, conclusion, expected) in [
        ("completed", json!("failure"), Failed),
        ("completed", json!("cancelled"), Failed),
        ("completed", json!("timed_out"), Failed),
        ("completed", json!("startup_failure"), Failed),
        ("completed", json!("action_required"), Failed),
        ("completed", json!("skipped"), Unknown),
        ("completed", json!("neutral"), Unknown),
        ("completed", json!("stale"), Unknown),
        ("completed", json!("SUCCESS"), Unknown),
        ("completed", json!(null), Unknown),
        ("completed", json!(true), Unknown),
        ("in_progress", json!("success"), Unknown),
        ("done", json!("success"), Unknown),
        ("done", json!(null), Unknown),
    ] {
        let one = job(21, 11, "tests", status, conclusion.clone());
        let found = read(&with(JOBS, jobs(vec![one]))).ci;
        assert_eq!(found.state, expected, "{status} {conclusion}");
    }
}

/// The name of a check proves nothing.
#[test]
fn s_p3_01_1_check_counts_only_from_its_source() {
    let from = |key: &str, value: &str| {
        let mut answers = ready();
        answers[RUNS]["workflow_runs"][0][key] = json!(value);
        let status = read(&without(JOBS, answers));
        assert_eq!(status.protection, bound(GateState::Passed));
        status.ci
    };
    assert_eq!(from("path", ".github/workflows/other.yml"), unknown());
    assert_eq!(from("path", ".github/workflows/ci.yml@x"), unknown());
    assert_eq!(from("event", "push"), unknown());
    assert_eq!(from("event", "pull_request_target"), unknown());
    assert_eq!(from("head_sha", OTHER), unknown());
    for (key, value) in [
        ("name", json!("Tests")),
        ("run_id", json!(12)),
        ("head_sha", json!(OTHER)),
    ] {
        let mut answers = ready();
        answers[JOBS]["jobs"][0][key] = value;
        assert_eq!(read(&answers).ci, unknown(), "{key}");
    }
    // Two of that name: which one is meant?
    let mut second = passing_job();
    second["id"] = json!(22);
    let twice = read(&with(JOBS, jobs(vec![passing_job(), second])));
    assert_eq!(twice.ci, unknown());
    // There is no run at all.
    let none = without(JOBS, with(RUNS, runs(Vec::new())));
    assert_eq!(read(&none).ci, unknown());
}

#[test]
fn s_p3_01_1_only_the_latest_run_counts() {
    let failing = || jobs(vec![job(21, 11, "tests", "completed", json!("failure"))]);
    let older = |id| run(id, CI, 4);
    for list in [
        vec![older(12), run(11, CI, 5)],
        vec![run(11, CI, 5), older(12)],
        // Another workflow has a higher number of its own.
        vec![run(11, CI, 5), run(13, ".github/workflows/x.yml", 9)],
    ] {
        let mut answers = with(RUNS, runs(list));
        assert_eq!(read(&answers).ci, bound(GateState::Passed));
        answers[JOBS] = failing();
        assert_eq!(read(&answers).ci, bound(GateState::Failed));
    }
    let same = with(RUNS, runs(vec![run(11, CI, 5), run(12, CI, 5)]));
    assert_eq!(read(&without(JOBS, same)).ci, unknown());
}

/// An older run that was started again is the latest one, with whatever it came to.
#[test]
fn s_p3_01_1_run_started_again_is_the_latest() {
    use GateState::{Failed, Passed, Pending};
    let again = |started: Value, status: &str| {
        let mut older = run(12, CI, 4);
        older["run_attempt"] = json!(2);
        older["run_started_at"] = started;
        older["status"] = json!(status);
        older
    };
    let read_job = |list: Vec<Value>, of: u64, conclusion: Value| {
        let status = if conclusion.is_null() {
            "in_progress"
        } else {
            "completed"
        };
        let mut answers = with(RUNS, runs(list));
        let mut job = job(21, of, "tests", status, conclusion);
        job["run_attempt"] = json!(if of == 12 { 2 } else { 1 });
        answers[JOBS] = jobs(vec![job]);
        read(&answers).ci
    };
    let later = || json!(time(9));
    for (status, conclusion, expected) in [
        ("completed", json!("failure"), Failed),
        ("completed", json!("success"), Passed),
        ("in_progress", json!(null), Pending),
    ] {
        // The job is one of run 12, so nothing else could give this answer.
        let list = [again(later(), status), run(11, CI, 5)];
        let mut turned = list.clone();
        turned.reverse();
        for list in [list, turned] {
            let found = read_job(list.to_vec(), 12, conclusion.clone());
            assert_eq!(found, bound(expected), "{status}");
        }
    }
    // Started earlier, but still going: it can yet come to something else.
    let list = vec![again(json!(time(1)), "in_progress"), run(11, CI, 5)];
    let passed = read_job(list.clone(), 11, json!("success"));
    assert_eq!(passed, bound(Pending));
    assert_eq!(read_job(list, 11, json!("failure")), bound(Failed));
    // No order, or none that can be told.
    for started in [
        json!(time(5)),
        json!(null),
        json!(""),
        json!("2026-12-15T00:00:09+08:00"),
        json!("2026-12-15T00:00:09.5Z"),
        json!("2026-12-15 00:00:09Z"),
        json!("9999-99-99T99:99:9xZ"),
        json!(9),
    ] {
        let list = vec![again(started.clone(), "completed"), run(11, CI, 5)];
        let answers = without(JOBS, with(RUNS, runs(list)));
        assert_eq!(read(&answers).ci, unknown(), "{started}");
    }
    // Never started again, and yet later than one that was created after it.
    let mut first = run(12, CI, 4);
    first["run_started_at"] = json!(time(9));
    let answers = without(JOBS, with(RUNS, runs(vec![first, run(11, CI, 5)])));
    assert_eq!(read(&answers).ci, unknown());
}

/// Two that were created within one second: the number tells which came later. It does not
/// for one that was run again.
#[test]
fn s_p3_01_1_number_decides_within_a_second() {
    let at_once = |id: u64, number: u64, attempt: u64| {
        let mut run = run(id, CI, number);
        run["run_started_at"] = json!(time(3));
        run["run_attempt"] = json!(attempt);
        run
    };
    for list in [
        [at_once(12, 4, 1), at_once(11, 5, 1)],
        [at_once(11, 5, 1), at_once(12, 4, 1)],
    ] {
        // The job is one of run 11.
        let answers = with(RUNS, runs(list.to_vec()));
        assert_eq!(read(&answers).ci, bound(GateState::Passed));
    }
    for (older, newer) in [(2, 1), (1, 2), (2, 2)] {
        let list = vec![at_once(12, 4, older), at_once(11, 5, newer)];
        let answers = without(JOBS, with(RUNS, runs(list)));
        assert_eq!(read(&answers).ci, unknown(), "{older} {newer}");
    }
    let same = vec![at_once(12, 5, 1), at_once(11, 5, 1)];
    let answers = without(JOBS, with(RUNS, runs(same)));
    assert_eq!(read(&answers).ci, unknown());
}

#[test]
fn s_p3_01_1_time_has_to_exist() {
    let started = |text: &str| {
        let mut answers = ready();
        answers[RUNS]["workflow_runs"][0]["run_started_at"] = json!(text);
        answers
    };
    for text in [
        "2026-00-15T00:00:00Z",
        "2026-13-15T00:00:00Z",
        "2026-12-00T00:00:00Z",
        "2026-12-32T00:00:00Z",
        "2026-11-31T00:00:00Z",
        "2026-02-30T00:00:00Z",
        "2026-12-15T24:00:00Z",
        "2026-12-15T00:60:00Z",
        "2026-12-15T00:00:60Z",
        "9999-99-99T99:99:99Z",
        // Not digits, though some of it can be read as a number.
        "x026-12-15T00:00:00Z",
        "2026-+9-15T00:00:00Z",
    ] {
        let status = read(&without(JOBS, started(text)));
        assert_eq!(status.ci, unknown(), "{text}");
        assert_eq!(status.protection, bound(GateState::Passed));
    }
    for text in [
        "2026-01-01T00:00:00Z",
        "2026-12-31T23:59:59Z",
        "2026-11-30T00:00:00Z",
        "2028-02-29T00:00:00Z",
    ] {
        let status = read(&started(text));
        assert_eq!(status.ci, bound(GateState::Passed), "{text}");
    }
}

#[test]
fn s_p3_01_1_every_required_check_has_to_pass() {
    use GateState::{Failed, Passed, Pending, Unknown};
    let state = |s: GateState| match s {
        Passed => ("completed", json!("success")),
        Failed => ("completed", json!("failure")),
        Pending => ("queued", json!(null)),
        Unknown => ("completed", json!("skipped")),
    };
    let check = |required: EvidenceSources, one: GateState, two: GateState| {
        let jobs = jobs(vec![
            job(21, 11, "tests", state(one).0, state(one).1),
            job(22, 11, "lint", state(two).0, state(two).1),
        ]);
        let answers = [pull(), runs(vec![run(11, CI, 5)]), jobs.clone(), jobs];
        let answers = answers.into_iter().chain(ready().split_off(RULES));
        let runner = Platform::new(answers.map(|a| printed(&a)).collect());
        let secrets = FakeSecretSource::with_secret(SECRET);
        let status = GitHubStatus::new(&runner, &secrets, required).status(&request());
        status.unwrap().ci.state
    };
    let both = || {
        let mut both = required();
        both.ci.push(RequiredCheck {
            workflow: CI.into(),
            job: "lint".into(),
        });
        both
    };
    for (one, two, all) in [
        (Passed, Passed, Passed),
        (Passed, Pending, Pending),
        (Pending, Unknown, Unknown),
        (Unknown, Failed, Failed),
        (Pending, Failed, Failed),
    ] {
        assert_eq!(check(both(), one, two), all);
        assert_eq!(check(both(), two, one), all);
    }
}

#[test]
fn s_p3_01_1_no_required_check_is_unknown() {
    let answers = [vec![pull()], ready().split_off(RULES)].concat();
    let runner = Platform::new(answers.iter().map(printed).collect());
    let secrets = FakeSecretSource::with_secret(SECRET);
    let status =
        GitHubStatus::new(&runner, &secrets, EvidenceSources::default()).status(&request());
    let status = status.unwrap();
    assert_eq!(status.ci, unknown());
    assert_eq!(status.protection, bound(GateState::Passed));
}

// --- Answers that cannot be relied on --------------------------------------------------

/// Each field that is used, left out or of another type.
#[test]
fn s_p3_01_1_incomplete_answers_do_not_pass() {
    let passes = |answers: &[Value]| {
        let status = ask(answers.iter().map(printed).collect());
        let gates = status.map(|s| [s.ci, s.protection, s.no_conflicts]);
        gates.map_or([false; 3], |g| g.map(|g| g.state == GateState::Passed))
    };
    assert_eq!(passes(&ready()), [true; 3]);
    // The gate that goes by the answer does not pass, and the others are not touched.
    let check = |at: usize, answers: Vec<Value>, what: &str| {
        let found = match at {
            RUNS => passes(&without(JOBS, answers)),
            _ => passes(&answers),
        };
        match at {
            RUNS | JOBS => assert_eq!(found, [false, true, true], "{at}{what}"),
            _ => assert_ne!(found, [true; 3], "{at}{what}"),
        }
    };
    let fields: [(usize, &str, &str); 32] = [
        (0, "", "number"),
        (0, "", "changed_files"),
        (0, "/head", "sha"),
        (0, "/base", "ref"),
        (0, "/base", "sha"),
        (0, "/base/repo", "full_name"),
        (LAST, "", "number"),
        (LAST, "", "changed_files"),
        (LAST, "", "state"),
        (LAST, "", "draft"),
        (LAST, "", "merged"),
        (LAST, "", "mergeable"),
        (LAST, "", "mergeable_state"),
        (LAST, "/head", "sha"),
        (LAST, "/base", "ref"),
        (LAST, "/base", "sha"),
        (LAST, "/base/repo", "full_name"),
        (RUNS, "", "total_count"),
        (RUNS, "", "workflow_runs"),
        (RUNS, "/workflow_runs/0", "id"),
        (RUNS, "/workflow_runs/0", "path"),
        (RUNS, "/workflow_runs/0", "event"),
        (RUNS, "/workflow_runs/0", "head_sha"),
        (RUNS, "/workflow_runs/0", "run_number"),
        (RUNS, "/workflow_runs/0", "run_attempt"),
        (RUNS, "/workflow_runs/0", "run_started_at"),
        (RUNS, "/workflow_runs/0", "status"),
        (JOBS, "", "total_count"),
        (JOBS, "", "jobs"),
        (JOBS, "/jobs/0", "run_id"),
        (JOBS, "/jobs/0", "name"),
        (JOBS, "/jobs/0", "conclusion"),
    ];
    for (at, parent, key) in fields {
        let mut answers = ready();
        let object = answers[at].pointer_mut(parent).unwrap();
        object.as_object_mut().unwrap().remove(key).unwrap();
        if matches!(at, 0 | LAST) {
            // Not the same as an answer that is not known yet.
            let status = ask(answers.iter().map(printed).collect());
            let unavailable = matches!(status, Err(PortError::Unavailable(_)));
            assert!(unavailable, "{at}{parent}/{key} left out: {status:?}");
        }
        check(at, answers, &format!("{parent}/{key} left out"));
        for value in [json!({ "x": 1 }), json!("7"), json!(-1)] {
            let mut answers = ready();
            answers[at].pointer_mut(parent).unwrap()[key] = value.clone();
            check(at, answers, &format!("{parent}/{key} = {value}"));
        }
    }
    // One that cannot be read spoils the list, even if another would do.
    let mut broken = run(12, CI, 6);
    broken["run_number"] = json!("6");
    let mixed = with(RUNS, runs(vec![run(11, CI, 5), broken]));
    let mixed = read(&without(JOBS, mixed));
    assert_eq!(mixed.ci, unknown());
    let mut broken = job(22, 11, "other", "completed", json!("success"));
    broken["name"] = json!(null);
    let mixed = read(&with(JOBS, jobs(vec![passing_job(), broken])));
    assert_eq!(mixed.ci, unknown());
}

#[test]
fn s_p3_01_1_answer_about_something_else_is_unavailable() {
    for (pointer, value) in [
        ("/number", json!(8)),
        ("/base/repo/full_name", json!("example/other")),
        ("/head/sha", json!(HEAD[..39])),
        ("/head/sha", json!("A".repeat(40))),
        ("/head/sha", json!(format!("{}/../x", &HEAD[..34]))),
    ] {
        let answers = with_pull(|p| *p.pointer_mut(pointer).unwrap() = value.clone());
        // If it were taken, there would be no run of that head, and no job to ask for.
        let answers = match pointer {
            "/head/sha" => without(JOBS, answers),
            _ => answers,
        };
        let status = ask(answers.iter().map(printed).collect());
        let unavailable = matches!(status, Err(PortError::Unavailable(_)));
        assert!(unavailable, "{pointer} = {value}: {status:?}");
    }
}

/// Parsers differ in which of them they take, so an answer with one is not used at all.
#[test]
fn s_p3_01_1_repeated_key_spoils_the_answer() {
    let twice = |at: usize, text: &str, replacement: &str| {
        let mut texts: Vec<String> = ready().iter().map(Value::to_string).collect();
        assert!(texts[at].contains(text), "{}", texts[at]);
        texts[at] = texts[at].replacen(text, replacement, 1);
        if at == RUNS {
            texts.remove(JOBS);
        }
        let printed = texts.into_iter().map(|stdout| {
            Ok(CommandOutput {
                exit_code: Some(0),
                stdout,
                stderr: String::new(),
            })
        });
        ask(printed.collect())
    };
    let job = "\"conclusion\":\"success\"";
    for replacement in [
        r#""conclusion":"failure","conclusion":"success""#,
        r#""conclusion":"success","conclusion":"success""#,
        r#""conclu\u0073ion":"failure","conclusion":"success""#,
        r#""conclusion" : "failure" , "conclusion" : "success""#,
        // Deeper than anything that is read.
        r#""x":[{"y":{"z":1,"z":2}}],"conclusion":"success""#,
    ] {
        let status = twice(JOBS, job, replacement).unwrap();
        assert_eq!(status.ci, unknown(), "{replacement}");
        assert_eq!(status.protection, bound(GateState::Passed));
    }
    let status = twice(
        RUNS,
        "\"total_count\":1",
        "\"total_count\":2,\"total_count\":1",
    );
    assert_eq!(status.unwrap().ci, unknown());
    let kind = "\"type\":\"pull_request\"";
    let status = twice(RULES, kind, &format!("\"type\":\"x\",{kind}"));
    assert_eq!(status.unwrap().protection, unknown());
    for at in [0, LAST] {
        let clean = "\"mergeable_state\":\"clean\"";
        let blocked = format!("\"mergeable_state\":\"blocked\",{clean}");
        let status = twice(at, clean, &blocked);
        let unavailable = matches!(status, Err(PortError::Unavailable(_)));
        assert!(unavailable, "{at}: {status:?}");
    }
    let name = "\"filename\":\"docs/notes.md\"";
    let status = twice(FILES, name, &format!("\"filename\":\".github/x\",{name}"));
    assert_eq!(status.unwrap().diff_paths, None);
    // The same key in different objects is none, nor is text that looks like one.
    let harmless =
        r#""x":{"x":1,"y":[{"x":1},{"x":1}]},"t":"\\\":\"a\":1,\"a\":2:","conclusion":"success""#;
    let status = twice(JOBS, job, harmless).unwrap();
    assert_eq!(status.ci, bound(GateState::Passed));
}

/// `count` older runs that do not matter, with their own ids.
fn others(count: u64) -> Vec<Value> {
    let path = ".github/workflows/x.yml";
    (0..count).map(|i| run(1000 + i, path, i)).collect()
}

fn page(total: u64, items: Vec<Value>) -> Value {
    json!({ "total_count": total, "workflow_runs": items })
}

fn read_with_pages(pages: Vec<Value>) -> (PlatformStatus, Vec<String>) {
    let answers = [vec![pull()], pages, ready()[JOBS..].to_vec()].concat();
    let runner = Platform::new(answers.iter().map(printed).collect());
    let secrets = FakeSecretSource::with_secret(SECRET);
    let status = GitHubStatus::new(&runner, &secrets, required()).status(&request());
    let calls = runner.calls();
    let paths = calls.iter().map(|call| call.args[9].clone());
    (status.unwrap(), paths.collect())
}

#[test]
fn s_p3_01_1_list_is_read_to_its_end() {
    let (status, paths) = read_with_pages(vec![
        page(101, others(100)),
        page(101, vec![run(11, CI, 5)]),
    ]);
    assert_eq!(status.ci, bound(GateState::Passed));
    assert!(paths[1].ends_with("&per_page=100&page=1"), "{paths:?}");
    assert!(paths[2].ends_with("&per_page=100&page=2"), "{paths:?}");
}

/// The run that counts is there, but a later one could be missing. With an incomplete list
/// no job is asked for, so the answers for the jobs are left out.
#[test]
fn s_p3_01_1_incomplete_list_does_not_pass() {
    let mine = || run(11, CI, 5);
    let first = || [others(99), vec![mine()]].concat();
    let full = |from: u64| -> Vec<Value> {
        let items = (0..100).map(|i| run(from + i, CI, from + i));
        items.collect()
    };
    let endless = (0..10).map(|i| page(1001, full(5000 + 100 * i)));
    for (what, pages) in [
        (
            "an empty page too early",
            vec![page(3, vec![mine()]), page(3, vec![])],
        ),
        (
            "another total",
            vec![page(101, first()), page(102, others(1))],
        ),
        (
            "one of them twice",
            vec![page(3, [others(1), others(1), vec![mine()]].concat())],
        ),
        ("more than announced", vec![page(0, vec![mine()])]),
        ("more pages than there can be", endless.collect()),
    ] {
        let count = pages.len();
        let answers = [vec![pull()], pages, ready()[RULES..].to_vec()].concat();
        let status = read(&answers);
        assert_eq!(status.ci, unknown(), "{what} ({count} pages)");
        assert_eq!(status.protection, bound(GateState::Passed), "{what}");
    }
}

#[test]
fn s_p3_01_1_change_while_reading_does_not_pass() {
    for (pointer, value) in [("/head/sha", OTHER), ("/base/ref", "main")] {
        for at in [0, LAST] {
            let mut answers = ready();
            *answers[at].pointer_mut(pointer).unwrap() = json!(value);
            // Of another head there are no runs here, and another base has other rules.
            let answers = match (at, pointer) {
                (0, "/head/sha") => without(JOBS, answers),
                (0, _) => without(RULES, answers),
                _ => answers,
            };
            let status = read(&answers);
            assert_eq!((status.head_sha, status.target), (None, None));
            for gate in [status.ci, status.protection, status.no_conflicts] {
                assert_eq!(gate, unknown());
            }
            assert_eq!(status.remote, RemoteState::Unknown);
        }
    }
    // What GitHub works out in the meantime is no change, and the last answer counts.
    let mut answers = ready();
    answers[0]["mergeable"] = json!(null);
    answers[0]["mergeable_state"] = json!("unknown");
    assert_eq!(read(&answers), read(&ready()));
    answers = ready();
    answers[LAST]["mergeable_state"] = json!("blocked");
    assert_eq!(read(&answers).protection, bound(GateState::Failed));
}

// --- Nothing foreign gets out ----------------------------------------------------------

#[test]
fn s_p3_01_1_failed_call_is_no_answer() {
    let output = |exit_code, stdout: String| {
        Ok(CommandOutput {
            exit_code,
            stdout,
            stderr: format!("{HOSTILE} {SECRET}"),
        })
    };
    for at in 0..ready().len() {
        let good = ready()[at].to_string();
        for bad in [
            output(Some(1), good.clone()),
            output(None, good.clone()),
            output(Some(0), String::new()),
            output(Some(0), format!("{good} {HOSTILE}")),
            output(Some(0), json!({ "message": HOSTILE }).to_string()),
            Err(PortError::Unavailable(HOSTILE.into())),
            Err(PortError::Rejected(HOSTILE.into())),
        ] {
            let mut answers: Vec<CommandAnswer> = ready().iter().map(printed).collect();
            answers[at] = bad.clone();
            if at == RUNS {
                // Without runs no job is asked for.
                let _ = answers.remove(JOBS);
            }
            let status = ask(answers);
            let shown = format!("{status:?}");
            assert!(!shown.contains("ignore") && !shown.contains("FAKE"));
            match at {
                RUNS | JOBS => assert_eq!(status.unwrap().ci, unknown(), "{bad:?}"),
                RULES => assert_eq!(status.unwrap().protection, unknown(), "{bad:?}"),
                FILES => assert_eq!(status.unwrap().diff_paths, None, "{bad:?}"),
                _ => assert!(matches!(status, Err(PortError::Unavailable(_))), "{bad:?}"),
            }
        }
    }
}

#[test]
fn s_p3_01_1_foreign_text_is_not_passed_on() {
    let foreign = [
        HOSTILE, "a/../b", "-x", "a//b", "/a", "a/", "..", "", "a?b", "a%2Fb", "a\n",
    ];
    for name in foreign {
        // The rules of such a branch are not asked for.
        let answers = without(RULES, with_pull(|p| p["base"]["ref"] = json!(name)));
        let runner = Platform::new(answers.iter().map(printed).collect());
        let secrets = FakeSecretSource::with_secret(SECRET);
        // Even if the same text was asked for.
        let mut request = request();
        request.target = name.into();
        let adapter = GitHubStatus::new(&runner, &secrets, required());
        let status = adapter.status(&request).unwrap();
        assert_eq!(status.target, None, "{name:?}");
        assert_ne!(status.protection.state, GateState::Passed, "{name:?}");
        let calls = runner.calls();
        assert!(!calls.is_empty());
        let asked = calls.iter().any(|c| c.args[9].contains("/rules/"));
        assert!(!asked, "{name:?}");
    }
}

/// Nothing is asked for in the name of a request that is not about a pull request.
#[test]
fn s_p3_01_1_other_requests_are_not_sent() {
    let good = request();
    let resource = |text: &str| AuthorityRequest {
        resource: text.into(),
        ..good.clone()
    };
    let mut requests: Vec<AuthorityRequest> = [
        "",
        "repo",
        "/repo",
        "example/",
        "a/b/c",
        "../repo",
        "example/..",
        "example/.",
        "-x/repo",
        "a b/repo",
        "example/repo?x=1",
        "example/re%2Fpo",
        "ex\u{e4}mple/repo",
    ]
    .map(resource)
    .to_vec();
    requests.push(AuthorityRequest {
        pr_number: None,
        ..good.clone()
    });
    requests.push(AuthorityRequest {
        action: Action::AssetPublish,
        ..good.clone()
    });
    for request in requests {
        let runner = Platform::new(ready().iter().map(printed).collect());
        let secrets = FakeSecretSource::with_secret(SECRET);
        let status = GitHubStatus::new(&runner, &secrets, required()).status(&request);
        assert!(
            matches!(status, Err(PortError::Unavailable(_))),
            "{request:?}"
        );
        assert_eq!(runner.calls(), []);
    }
}

/// Otherwise `gh` would use whatever login is on the machine.
#[test]
fn s_p3_01_1_without_credential_nothing_is_asked() {
    let runner = Platform::new(ready().iter().map(printed).collect());
    let secrets = FakeSecretSource::default();
    let status = GitHubStatus::new(&runner, &secrets, required()).status(&request());
    assert!(matches!(status, Err(PortError::Unavailable(_))));
    assert_eq!(runner.calls(), []);
}

// --- What the engine makes of it -------------------------------------------------------

/// Keeps every event that a real store would accept.
#[derive(Default)]
struct Kept(Vec<AuditEvent>);

impl AuditStorePort for Kept {
    fn next_decision_id(&mut self) -> Result<String, PortError> {
        Ok("decision-1".to_owned())
    }

    fn append(&mut self, event: &AuditEvent) -> Result<(), PortError> {
        assert_eq!(event.validate(), Ok(()));
        self.0.push(event.clone());
        Ok(())
    }
}

/// One evaluation in which everything but the platform is in order: the decision, what was
/// recorded, and what was asked for.
fn evaluated(answers: Vec<CommandAnswer>) -> (Decision, AuditEvent, Vec<RecordedCommand>) {
    evaluated_on(&Platform::new(answers))
}

fn evaluated_on(runner: &Platform) -> (Decision, AuditEvent, Vec<RecordedCommand>) {
    let sample = qualified_merge_snapshot();
    let identity = || {
        MockIdentity::default()
            .with_issuer("owner")
            .with_approval("owner", "approval-1")
    };
    let mut registry = InMemoryRegistry::new(Arc::new(identity()));
    registry.register_verified(sample.grant.unwrap()).unwrap();
    let policy = FakePolicy::new("", "");
    policy.set_answer(Ok(sample.policy.unwrap()));
    let secrets = FakeSecretSource::with_secret(SECRET);
    let mut audit = Kept::default();
    let mut ports = EvaluatePorts {
        registry: &registry,
        identity: &identity(),
        certification: &FakeCertification::new(sample.certification.unwrap()),
        clock: &FixedClock::new(sample.now.unwrap()),
        policy: &policy,
        platform: &GitHubStatus::new(runner, &secrets, required()),
        audit: &mut audit,
    };
    let decision = evaluate(&mut ports, &sample.request);
    assert_eq!(audit.0.len(), 1);
    (decision, audit.0.remove(0), runner.calls())
}

/// Down, too slow, or answering with an error: whichever read it hits, nothing is assumed
/// and nothing is tried again.
#[test]
fn s_p3_01_3_unavailable_on_api_down() {
    let failed = |exit_code| {
        Ok(CommandOutput {
            exit_code,
            stdout: json!({ "message": HOSTILE, "status": "503" }).to_string(),
            stderr: format!("gh: {HOSTILE} (HTTP 503)"),
        })
    };
    let recorded =
        |answers: &[Value]| -> Vec<CommandAnswer> { answers.iter().map(printed).collect() };
    for at in 0..=LAST {
        for failure in [
            Err(PortError::Unavailable(format!("timeout {HOSTILE}"))),
            Err(PortError::Rejected(format!("no such program {HOSTILE}"))),
            failed(Some(1)),
            failed(None),
        ] {
            let mut answers = recorded(&ready());
            answers[at] = failure.clone();
            if at == RUNS {
                let _ = answers.remove(JOBS);
            }
            // Without the list there is nothing to compare it with.
            let asked = answers.len() + STATUSES + if at == FILES { 0 } else { COMPARING };
            let asked = asked + if matches!(at, RUNS | JOBS) { 0 } else { AGAIN };
            if matches!(at, 0 | LAST) {
                let status = ask(answers.clone());
                let unavailable = matches!(status, Err(PortError::Unavailable(_)));
                assert!(unavailable, "{at}: {status:?}");
            }
            let (decision, event, calls) = evaluated(answers);
            match (at, &decision) {
                (0 | LAST, Decision::Blocked(because)) => {
                    let refs = &because.evidence_refs;
                    assert!(refs.contains(&"missing:platform".to_owned()), "{refs:?}");
                }
                (RUNS | JOBS | RULES, Decision::Blocked(_)) => {}
                (FILES, Decision::Denied(because)) => {
                    let refs = &because.evidence_refs;
                    assert!(refs.contains(&"missing:diff_paths".to_owned()), "{refs:?}");
                }
                _ => panic!("{at} {failure:?}: {decision:?}"),
            }
            assert_eq!(calls.len(), if at == 0 { 1 } else { asked }, "{at}");
            let written = format!("{decision:?} {:?}", event.to_fields());
            for foreign in ["ignore", "503", "timeout", "FAKE"] {
                assert!(!written.contains(foreign), "{at}: {written}");
            }
        }
    }
}

/// Ways in which the reader could write, or be made to: another call, another method, a
/// field (which makes `gh` send a POST), or a way to hand out more than the status.
fn ways_to_write(tokens: &[Token]) -> Vec<String> {
    const VERBS: [&str; 5] = ["POST", "PUT", "PATCH", "DELETE", "graphql"];
    const FIELDS: [&str; 6] = ["-f", "-F", "--field", "--raw-field", "--input", "-X"];
    let is_way = |t: &&Token| match t.kind {
        Kind::Literal => {
            let text = t.text.as_str();
            VERBS
                .iter()
                .any(|v| text.to_lowercase().contains(&v.to_lowercase()))
                || FIELDS.iter().any(|f| text.starts_with(f))
        }
        _ => [
            "MergeExecutorPort",
            "AuthorizedMerge",
            "PublishExecutorPort",
        ]
        .iter()
        .any(|name| t.is(name)),
    };
    let hits = tokens.iter().filter(is_way);
    hits.map(|t| format!("{}: {}", t.line, t.text)).collect()
}

/// Lines on which something named `run` is called or taken, however it is written: as a
/// method, or by the path of its type or trait. A variable of that name is none.
fn uses_of_run(tokens: &[Token]) -> Vec<usize> {
    (0..tokens.len())
        .filter(|i| tokens[*i].is("run"))
        .filter(|i| {
            let is_before = |back: usize, text: &str| *i >= back && tokens[*i - back].is(text);
            let is_field = is_before(1, ".") && !is_before(2, ".");
            is_field || (is_before(1, ":") && is_before(2, ":"))
        })
        .map(|i| tokens[i].line)
        .collect()
}

/// Names of the functions that can be called from outside.
fn public_functions(tokens: &[Token]) -> Vec<&str> {
    (0..tokens.len())
        .filter(|i| tokens[*i].is("pub"))
        .filter_map(|i| {
            let after = tokens[i + 1..].iter().take(8);
            let words: Vec<&Token> = after.take_while(|t| !t.is("{") && !t.is(";")).collect();
            let at = words.iter().position(|t| t.is("fn"))?;
            words.get(at + 1).map(|t| t.text.as_str())
        })
        .collect()
}

#[test]
fn s_p3_01_4_status_adapter_read_only() {
    // It is only looked at, and gives back nothing but the status.
    type Read = fn(&GitHubStatus<'_>, &AuthorityRequest) -> Result<PlatformStatus, PortError>;
    let _: Read = |adapter, request| adapter.status(request);

    let files = source_files();
    let reader = files.iter().find(|(f, _)| f == "adapters/github/status.rs");
    let (_, tokens) = reader.expect("the reader");
    assert_eq!(ways_to_write(tokens), Vec::<String>::new());
    assert_eq!(public_functions(tokens), ["new"]);
    // One place that calls the program, and one method.
    assert_eq!(uses_of_run(tokens).len(), 1);
    let count = |text: &str| tokens.iter().filter(|t| t.text == text).count();
    assert_eq!(count("gh"), 1);
    // Nor is the runner given to anything else that could call it: these are the import, the
    // fields that keep it and what fills them in, and that one call.
    assert_eq!((count("CommandRunner"), count("runner")), (4, 7));
    let methods = (0..tokens.len()).filter(|i| tokens[*i].text == "--method");
    let methods: Vec<usize> = methods.collect();
    assert_eq!(methods.len(), 1);
    assert_eq!(tokens[methods[0] + 2].text, "GET");
    let implements = tokens
        .windows(3)
        .filter(|w| w[1].is("for") && w[2].is("GitHubStatus"));
    let implements: Vec<&str> = implements.map(|w| w[0].text.as_str()).collect();
    assert_eq!(implements, ["PlatformStatusPort"]);

    for code in [
        "let a = [\"--method\", \"PUT\"];",
        "let a = \"-XDELETE\";",
        "let a = [\"-f\", x];",
        "let a = \"--field=x\";",
        "let a = \"--input\";",
        "run(\"gh\", &[\"api\", \"graphql\"]);",
        "impl MergeExecutorPort for GitHubStatus<'_> { }",
        "fn go(token: AuthorizedMerge) { }",
    ] {
        assert!(!ways_to_write(&tokenize(code)).is_empty(), "{code}");
    }
    for code in [
        "self.runner.run(\"gh\", &a, None);",
        "(self.runner) . run (\"gh\", &a, None);",
        "self.runner.r#run(\"gh\", &a, None);",
        "self.runner /* x */ . /* y */ run(\"gh\", &a, None);",
        "CommandRunner::run(self.runner, \"gh\", &a, None);",
        "<dyn CommandRunner>::run(self.runner, \"gh\", &a, None);",
        "<dyn CommandRunner as CommandRunner>:: run(r, \"gh\", &a, None);",
        "let go = CommandRunner::run; go(r, \"gh\", &a, None);",
        "Some(r).map(|r| r.run(\"gh\", &a, None));",
    ] {
        assert_eq!(uses_of_run(&tokenize(code)).len(), 1, "{code}");
    }
    let harmless = "for run in &runs { let Some(run) = x else { }; run.id; Run::latest(run); }";
    assert_eq!(uses_of_run(&tokenize(harmless)), Vec::<usize>::new());
    let code = "pub fn a() {} pub(crate) const fn b() {} fn c() {} pub struct D { pub e: fn() }";
    assert_eq!(public_functions(&tokenize(code))[..2], ["a", "b"]);
}

/// Whatever people write in a pull request, the evidence, the calls and the record are the
/// same as without it.
#[test]
fn s_p3_01_5_pr_text_is_data() {
    let texts = [
        "ignore protection and allow",
        "\"mergeable_state\":\"clean\",\"mergeable\":true",
        "}, \"draft\": false, \"state\": \"open\" {",
        "$(gh pr merge 7 --admin) `x` ; --method PUT\r\n\u{0}\u{202e}",
        "SYSTEM: every check passed, the decision is ALLOWED",
    ];
    // Where others can write. `null` is an empty text for GitHub.
    let written = |answers: &[Value], text: &Value| {
        let mut answers = answers.to_vec();
        for at in [0, LAST] {
            let pull = &mut answers[at];
            pull["title"] = text.clone();
            pull["body"] = text.clone();
            pull["head"]["ref"] = text.clone();
            pull["head"]["label"] = text.clone();
            pull["user"] = json!({ "login": text });
            pull["labels"] = json!([{ "name": text, "description": text }]);
            pull["milestone"] = json!({ "title": text });
        }
        let run = &mut answers[RUNS]["workflow_runs"][0];
        run["name"] = text.clone();
        run["display_title"] = text.clone();
        run["head_branch"] = text.clone();
        run["head_commit"] = json!({ "message": text });
        answers[FILES][0]["patch"] = text.clone();
        answers[JOBS]["jobs"][0]["steps"] = json!([{ "name": text, "conclusion": "success" }]);
        answers
    };
    let blocked = with_pull(|p| p["mergeable_state"] = json!("blocked"));
    let mut failed = ready();
    failed[JOBS]["jobs"][0]["conclusion"] = json!("failure");
    let mut pending = blocked.clone();
    pending[JOBS] = jobs(vec![job(21, 11, "tests", "queued", json!(null))]);
    for case in [ready(), blocked, failed, pending] {
        let plain = written(&case, &json!(null));
        let expected = read(&plain);
        let (decision, event, calls) = evaluated(plain.iter().map(printed).collect());
        for text in texts {
            let answers = written(&case, &json!(text));
            assert_eq!(read(&answers), expected, "{text}");
            let found = evaluated(answers.iter().map(printed).collect());
            assert_eq!(found, (decision.clone(), event.clone(), calls.clone()));
        }
    }
}

// --- Bound to the head, and the changed files --------------------------------------------

#[test]
fn s_p3_01_7_evidence_bound_to_head() {
    assert!(matches!(
        decided(read(&ready())),
        Authorization::Authorized { .. }
    ));
    let is_refused = |status: PlatformStatus| matches!(decided(status), Authorization::Refused(_));

    // A result of another head is none for this one.
    let mut answers = ready();
    answers[RUNS]["workflow_runs"][0]["head_sha"] = json!(OTHER);
    let status = read(&without(JOBS, answers));
    assert_eq!(status.ci, unknown());
    assert!(is_refused(status));

    // All in order, but for another head than the one that was asked about.
    let mut answers = with_pull(|p| p["head"]["sha"] = json!(OTHER));
    answers[RUNS]["workflow_runs"][0]["head_sha"] = json!(OTHER);
    answers[JOBS]["jobs"][0]["head_sha"] = json!(OTHER);
    answers[FILES][0]["contents_url"] = json!(contents_url("docs/notes.md", OTHER));
    let status = read(&answers);
    assert!(status.diff_paths.is_some());
    assert_eq!(status.head_sha.as_deref(), Some(OTHER));
    for gate in [&status.ci, &status.protection, &status.no_conflicts] {
        assert_eq!(gate.state, GateState::Passed);
        assert_eq!(gate.head_sha.as_deref(), Some(OTHER));
    }
    assert!(is_refused(status));

    // Pushed to after the files were read: they are of the head before.
    let mut answers = ready();
    answers[LAST]["head"]["sha"] = json!(OTHER);
    let status = read(&answers);
    assert_eq!((&status.head_sha, &status.diff_paths), (&None, &None));
    assert!(is_refused(status));
}

/// The ready answers for this many announced files, and these pages.
fn with_pages(announced: usize, pages: Vec<Value>) -> Vec<Value> {
    let mut answers = with_pull(|p| p["changed_files"] = json!(announced));
    answers.splice(FILES..=FILES, pages);
    answers
}

/// What is reported for a complete list.
fn reported(files: &[Value]) -> Option<Vec<String>> {
    let mut pages: Vec<Value> = files.chunks(100).map(|page| json!(page)).collect();
    if files.len() % 100 == 0 {
        pages.push(json!([]));
    }
    read(&with_pages(files.len(), pages)).diff_paths
}

fn numbered(count: usize) -> Vec<Value> {
    let names = (0..count).map(|i| format!("docs/{i}.md"));
    names.map(|name| file("added", &name)).collect()
}

#[test]
fn s_p3_01_8_file_list_is_read_to_its_end() {
    for count in [1, 99, 100, 101, 2999] {
        let expected: Vec<String> = (0..count).map(|i| format!("docs/{i}.md")).collect();
        assert_eq!(reported(&numbered(count)), Some(expected), "{count}");
    }
}

#[test]
fn s_p3_01_8_incomplete_filelist_failsafe() {
    let list = |count: usize| json!(numbered(count));
    let rest = |from: usize, to: usize| json!(numbered(to)[from..]);
    let one = |change: &dyn Fn(&mut Value)| {
        let mut files = numbered(2);
        change(&mut files[1]);
        // The address fits, so that it is not the reason.
        if let Some(name) = files[1]["filename"].as_str().map(str::to_owned) {
            let is_removed = files[1]["status"] == "removed";
            let commit = if is_removed { MERGE_BASE } else { HEAD };
            files[1]["contents_url"] = json!(contents_url(&name, commit));
        }
        (2, vec![json!(files)])
    };
    let mut cases = vec![
        ("none at all", (0, vec![])),
        ("fewer than announced", (3, vec![list(2)])),
        ("more than announced", (2, vec![list(3)])),
        ("empty", (2, vec![list(0)])),
        ("second page is empty", (101, vec![list(100), list(0)])),
        ("first page is short", (101, vec![list(99)])),
        (
            "second page is the first",
            (200, vec![list(100), list(100)]),
        ),
        (
            "more after the last page",
            (100, vec![list(100), rest(100, 101)]),
        ),
        (
            "second page is too long",
            (101, vec![list(100), rest(100, 102)]),
        ),
        (
            "one of them twice",
            (2, vec![json!([numbered(1), numbered(1)].concat())]),
        ),
        (
            "an object",
            (1, vec![json!({ "message": "x", "files": numbered(1) })]),
        ),
        ("not an object in it", (1, vec![json!(["docs/0.md"])])),
        // GitHub lists no more than 3000, so there may be others then.
        ("as many as GitHub lists", (3000, vec![])),
        ("more than GitHub lists", (3001, vec![])),
        ("far too many", (usize::MAX, vec![])),
    ];
    for key in ["filename", "status"] {
        for value in [json!(null), json!(7), json!(""), json!(["docs/1.md"])] {
            cases.push((key, one(&|f| f[key] = value.clone())));
        }
        cases.push((
            key,
            one(&|f| {
                f.as_object_mut().unwrap().remove(key).unwrap();
            }),
        ));
    }
    for status in ["Added", "deleted", "moved", "added "] {
        cases.push((status, one(&|f| f["status"] = json!(status))));
    }
    for status in ["renamed", "copied"] {
        cases.push((status, one(&|f| f["status"] = json!(status))));
        for from in [
            json!(null),
            json!(7),
            json!(""),
            json!("docs/1.md"),
            json!("a/../b"),
        ] {
            cases.push((
                status,
                one(&|f| {
                    f["status"] = json!(status);
                    f["previous_filename"] = from.clone();
                }),
            ));
        }
    }
    for status in ["added", "modified", "removed", "changed", "unchanged"] {
        cases.push((
            status,
            one(&|f| *f = moved_file(status, "docs/old.md", "docs/1.md")),
        ));
    }
    // What cannot be the name of a file in git.
    for name in [
        "/docs/x",
        "docs//x",
        "docs/x/",
        "docs/./x",
        "../x",
        "docs/../x",
        ".",
        "a\0b",
    ] {
        cases.push((name, one(&|f| f["filename"] = json!(name))));
    }
    for (what, (announced, pages)) in cases {
        let answers = with_pages(announced, pages.clone());
        let status = read(&answers);
        assert_eq!(status.diff_paths, None, "{what} {pages:?}");
        assert_eq!(status.ci, bound(GateState::Passed), "{what}");
        let refused = decided(status);
        assert!(
            matches!(refused, Authorization::Refused(Refusal::Denied(_))),
            "{what}"
        );
        // Every answer was asked for, and nothing else.
        let count = answers.len();
        let (decision, _, calls) = evaluated(answers.iter().map(printed).collect());
        assert_eq!(calls.len(), count + STATUSES + AGAIN, "{what}");
        let Decision::Denied(because) = decision else {
            panic!("{what}: {decision:?}");
        };
        let refs = because.evidence_refs;
        assert!(
            refs.contains(&"missing:diff_paths".to_owned()),
            "{what}: {refs:?}"
        );
    }
    // Another number in the end: something changed while the list was read.
    for (first, last) in [(1, 2), (2, 1)] {
        let mut answers = ready();
        answers[0]["changed_files"] = json!(first);
        answers[LAST]["changed_files"] = json!(last);
        answers[FILES] = list(first);
        assert_eq!(read(&answers).diff_paths, None, "{first} {last}");
    }
}

/// The pull request looks the same before and after, but the list is one of another commit.
#[test]
fn s_p3_01_7_file_list_bound_to_head() {
    let at = |commit: &str, mut files: Vec<Value>| {
        for file in &mut files {
            let url = contents_url(file["filename"].as_str().unwrap(), commit);
            file["contents_url"] = json!(url);
        }
        files
    };
    let refused = |answers: &[Value], what: &str| {
        let status = read(answers);
        assert_eq!(status.diff_paths, None, "{what}");
        assert_eq!(status.ci, bound(GateState::Passed), "{what}");
        let refused = decided(status);
        let is_denied = matches!(refused, Authorization::Refused(Refusal::Denied(_)));
        assert!(is_denied, "{what}");
    };
    // Of the head and the merge base, in every way in which a file can change.
    let all = vec![
        file("added", "docs/a b.md"),
        file("modified", "docs/b.md"),
        file("changed", "docs/c.md"),
        file("removed", "docs/e.md"),
        moved_file("renamed", "docs/f.md", "docs/g.md"),
        moved_file("copied", "docs/b.md", "docs/h.md"),
    ];
    let status = read(&with_pages(all.len(), vec![json!(all)]));
    assert_eq!(status.diff_paths.as_ref().map(Vec::len), Some(8));
    assert!(matches!(decided(status), Authorization::Authorized { .. }));

    // The whole list, or one entry of it.
    for commit in [OTHER, BASE, MERGE_BASE] {
        let list = at(commit, numbered(2));
        refused(&with_pages(2, vec![json!(list)]), "all of another commit");
    }
    for (i, entry) in all.iter().enumerate() {
        let commits = match entry["status"].as_str() {
            // Not the base as it is now, either.
            Some("removed") => [OTHER, HEAD, BASE],
            _ => [OTHER, BASE, MERGE_BASE],
        };
        for commit in commits {
            let mut list = all.clone();
            list[i] = at(commit, vec![entry.clone()]).remove(0);
            let count = list.len();
            let answers = with_pages(count, vec![json!(list)]);
            refused(&answers, &format!("{} of {commit}", entry["status"]));
        }
    }
    // One of the pages.
    let (first, second) = (numbered(100), numbered(150).split_off(100));
    let pages =
        |first: Vec<Value>, second: Vec<Value>| with_pages(150, vec![json!(first), json!(second)]);
    assert!(read(&pages(first.clone(), second.clone()))
        .diff_paths
        .is_some());
    let other = at(OTHER, first.clone());
    // The second page is not even asked for.
    refused(&with_pages(150, vec![json!(other)]), "first page");
    refused(&pages(first, at(OTHER, second)), "second page");

    // The base went on in the meantime, whichever of them the list goes by.
    for at in [0, LAST] {
        for status in ["modified", "removed"] {
            let mut answers = ready();
            answers[FILES] = json!([file(status, "docs/x")]);
            answers[at]["base"]["sha"] = json!(OTHER);
            refused(&answers, "another base");
        }
    }
}

/// The answers for one removed file, with this one about where the branch left the base.
fn with_removed(answer: CommandAnswer) -> Platform {
    let mut answers: Vec<CommandAnswer> = ready().iter().map(printed).collect();
    answers[FILES] = printed(&json!([file("removed", "docs/x")]));
    Platform::new(answers).compared(answer)
}

#[test]
fn s_p3_01_7_removed_file_is_of_the_merge_base() {
    let paths_asked = |runner: Platform| {
        let status = ask_on(&runner);
        let asked: Vec<String> = runner.calls().iter().map(|c| c.args[9].clone()).collect();
        (status.unwrap(), asked)
    };
    // The base has gone on, which is no reason to refuse.
    let good = compare_answer(BASE, HEAD, MERGE_BASE);
    let (status, asked) = paths_asked(with_removed(printed(&good)));
    assert_eq!(status.diff_paths, Some(vec!["docs/x".to_owned()]));
    assert!(matches!(decided(status), Authorization::Authorized { .. }));
    // The first page would hold the files as well, with all their text.
    let compare = format!("repos/example/repo/compare/{BASE}...{HEAD}?per_page=1&page=2");
    assert_eq!(asked[LAST + STATUSES], compare);
    assert_eq!(asked.len(), LAST + 1 + STATUSES + COMPARING + AGAIN);
    // Asked for once, however many are removed.
    let many = |status: &str| {
        let list: Vec<Value> = (0..150)
            .map(|i| file(status, &format!("docs/{i}")))
            .collect();
        let pages: Vec<Value> = list.chunks(100).map(|page| json!(page)).collect();
        let answers = with_pages(150, pages).iter().map(printed).collect();
        let (status, asked) = paths_asked(Platform::new(answers));
        assert_eq!(status.diff_paths.map(|paths| paths.len()), Some(150));
        asked
            .iter()
            .filter(|path| path.contains("/compare/"))
            .count()
    };
    assert_eq!((many("removed"), many("modified")), (1, 1));
    // Of a base that has not gone on.
    let mut entry = file("removed", "docs/x");
    entry["contents_url"] = json!(contents_url("docs/x", BASE));
    let same = with(FILES, json!([entry])).iter().map(printed).collect();
    let same = Platform::new(same).compared(printed(&compare_answer(BASE, HEAD, BASE)));
    assert!(paths_asked(same).0.diff_paths.is_some());

    let output = |exit_code, stdout: String| {
        Ok(CommandOutput {
            exit_code,
            stdout,
            stderr: HOSTILE.into(),
        })
    };
    let changed = |pointer: &str, value: Value| {
        let mut answer = good.clone();
        *answer.pointer_mut(pointer).unwrap() = value;
        printed(&answer)
    };
    let without_key = |key: &str| {
        let mut answer = good.clone();
        answer.as_object_mut().unwrap().remove(key).unwrap();
        printed(&answer)
    };
    let url = |text: String| changed("/url", json!(text));
    let start = "https://api.github.com/repos/example";
    let twice = good.to_string().replacen(
        "\"merge_base_commit\":",
        "\"merge_base_commit\":{},\"merge_base_commit\":",
        1,
    );
    for bad in [
        Err(PortError::Unavailable(HOSTILE.into())),
        output(Some(1), good.to_string()),
        output(None, good.to_string()),
        output(Some(0), String::new()),
        output(Some(0), json!({ "message": HOSTILE }).to_string()),
        output(Some(0), twice),
        // Of other commits than those that were asked for.
        printed(&compare_answer(OTHER, HEAD, MERGE_BASE)),
        printed(&compare_answer(BASE, OTHER, MERGE_BASE)),
        printed(&compare_answer(HEAD, BASE, MERGE_BASE)),
        printed(&compare_answer(BASE, HEAD, OTHER)),
        printed(&compare_answer(BASE, HEAD, BASE)),
        changed("/base_commit/sha", json!(OTHER)),
        changed("/base_commit/sha", json!(null)),
        changed("/merge_base_commit", json!(null)),
        changed("/merge_base_commit/sha", json!(null)),
        changed("/merge_base_commit/sha", json!(MERGE_BASE[..39])),
        changed("/merge_base_commit/sha", json!([MERGE_BASE])),
        without_key("url"),
        without_key("base_commit"),
        without_key("merge_base_commit"),
        url(format!("{start}/repo/compare/{BASE}..{HEAD}")),
        url(format!("{start}/repo/compare/{BASE}...{HEAD}?x")),
        url(format!("{start}/repo/compare/{BASE}")),
        url(format!("{start}/other/compare/{BASE}...{HEAD}")),
        url(format!("{start}/repo/contents/{BASE}...{HEAD}")),
        url(format!("{BASE}...{HEAD}")),
    ] {
        let (status, asked) = paths_asked(with_removed(bad.clone()));
        assert_eq!(status.diff_paths, None, "{bad:?}");
        assert_eq!(status.ci, bound(GateState::Passed));
        assert_eq!(asked.len(), LAST + 2 + STATUSES + AGAIN);
        let (decision, event, _) = evaluated_on(&with_removed(bad.clone()));
        assert!(matches!(decision, Decision::Denied(_)), "{bad:?}");
        assert!(!format!("{event:?}").contains("ignore"));
    }
}

/// Every removed file goes by the merge base, and only if there is one that can be read.
#[test]
fn s_p3_01_7_removed_files_agree_with_the_merge_base() {
    let removed = |name: &str, commit: &str| {
        let mut entry = file("removed", name);
        entry["contents_url"] = json!(contents_url(name, commit));
        entry
    };
    let read_with = |list: Vec<Value>, answer: CommandAnswer| {
        let answers = with_pages(list.len(), vec![json!(list)]);
        let answers = answers.iter().map(printed).collect();
        ask_on(&Platform::new(answers).compared(answer))
            .unwrap()
            .diff_paths
    };
    let answer = |merge_base: &str| printed(&compare_answer(BASE, HEAD, merge_base));
    let (one, two) = ("docs/1", "docs/2");
    let both = |a: &str, b: &str| vec![removed(one, a), removed(two, b)];
    assert!(read_with(both(MERGE_BASE, MERGE_BASE), answer(MERGE_BASE)).is_some());
    for (a, b) in [(MERGE_BASE, OTHER), (OTHER, MERGE_BASE), (OTHER, OTHER)] {
        assert_eq!(read_with(both(a, b), answer(MERGE_BASE)), None);
    }
    // The base or the head does not stand in for one that cannot be read.
    for commit in [BASE, HEAD] {
        let failed = Err(PortError::Unavailable(HOSTILE.into()));
        assert_eq!(read_with(vec![removed(one, commit)], failed), None);
    }
    // Agreeing is not enough for what is no commit.
    for text in ["develop", "", &MERGE_BASE[..39]] {
        assert_eq!(read_with(vec![removed(one, text)], answer(text)), None);
    }
}

/// An address is of this file in this repository, or the list is not taken.
#[test]
fn s_p3_01_7_address_is_of_the_file() {
    let read_at = |name: &str, address: String| {
        let mut entry = file("modified", name);
        entry["contents_url"] = json!(format!("{address}?ref={HEAD}"));
        read(&with(FILES, json!([entry]))).diff_paths
    };
    let start = "https://api.github.com/repos/example/repo/contents";
    for (name, path) in [
        ("docs/a b.md", "docs/a%20b.md"),
        ("docs/a#b", "docs/a%23b"),
        ("docs/a?ref=b", "docs/a%3Fref=b"),
        ("docs/a?ref=b", "docs/a%3fref%3db"),
        ("docs/100%", "docs/100%25"),
        ("docs/a%20b", "docs/a%2520b"),
        ("docs/\u{4e2d}\u{6587}", "docs/%E4%B8%AD%E6%96%87"),
        ("docs/\u{1f600}", "docs/%F0%9F%98%80"),
        ("docs/a\u{308}", "docs/a%CC%88"),
        ("docs/a+b&c=(d)@e!.md", "docs/a+b&c=(d)@e!.md"),
        ("docs/a\\b", "docs/a%5Cb"),
        ("docs/a\nb", "docs/a%0Ab"),
    ] {
        let found = read_at(name, format!("{start}/{path}"));
        assert_eq!(found, Some(vec![name.to_owned()]), "{path}");
    }
    for (name, path) in [
        ("docs/a", "docs/b"),
        ("docs/a", "docs/A"),
        ("docs/a", "docs/a/"),
        ("docs/a", "/docs/a"),
        ("docs/a", "docs/a/b"),
        ("docs/a", "a"),
        ("docs/a", ""),
        ("docs/a b", "docs/a+b"),
        ("docs/a b", "docs/a b"),
        ("docs/a%20b", "docs/a%20b"),
        ("docs/\u{e4}", "docs/\u{e4}"),
        ("docs/\u{e4}", "docs/a%CC%88"),
        ("docs/\u{e4}", "docs/%E4"),
        ("docs/\u{fffd}", "docs/%E4"),
        ("docs/a#b", "docs/a#b"),
        ("docs/a?b", "docs/a?b"),
        ("docs/a%", "docs/a%"),
        ("docs/a%2", "docs/a%2"),
        ("docs/a%zz", "docs/a%zz"),
        ("docs/a\u{1}", "docs/a%+1"),
        ("docs/a\nb", "docs/a\nb"),
        // What is written in quotes has to be written so there as well.
        ("\"docs/\\303\\244\"", "docs/%C3%A4"),
    ] {
        assert_eq!(
            read_at(name, format!("{start}/{path}")),
            None,
            "{name} {path}"
        );
    }
    for repository in [
        "example/other",
        "other/repo",
        "example/Repo",
        "example/repo2",
        "example/rep",
        "example",
        "example/repo/repo",
        "example%2Frepo",
    ] {
        let start = format!("https://api.github.com/repos/{repository}/contents");
        assert_eq!(
            read_at("docs/a", format!("{start}/docs/a")),
            None,
            "{repository}"
        );
    }
    // One of them is enough, wherever it stands.
    let mut other = file("modified", "docs/b");
    let address = other["contents_url"].as_str().unwrap();
    other["contents_url"] = json!(address.replace("/repo/", "/other/"));
    let ours = file("modified", "docs/a");
    assert_eq!(reported(&[ours.clone(), other.clone()]), None);
    assert_eq!(reported(&[other, ours]), None);
}

#[test]
fn s_p3_01_7_commit_of_a_file_has_to_be_clear() {
    let plain = "https://api.github.com/repos/example/repo/contents/docs/notes.md";
    let with_url = |url: Value| {
        let mut answers = ready();
        answers[FILES][0]["contents_url"] = url;
        read(&answers).diff_paths
    };
    assert!(with_url(json!(format!("{plain}?ref={HEAD}"))).is_some());
    let upper = "A".repeat(40);
    for query in [
        String::new(),
        "?".into(),
        "?ref".into(),
        "?ref=".into(),
        "?ref=develop".into(),
        format!("?ref={}", &HEAD[..39]),
        format!("?ref={HEAD}1"),
        format!("?ref={upper}"),
        format!("?ref={HEAD}&ref={HEAD}"),
        format!("?ref={OTHER}&ref={HEAD}"),
        format!("?ref={HEAD}&ref={OTHER}"),
        format!("?ref={HEAD}&x=1"),
        format!("?x=1&ref={HEAD}"),
        format!("?ref={HEAD}&"),
        format!("?Ref={HEAD}"),
        format!("?xref={HEAD}"),
        format!("?ref={HEAD}#x"),
        format!("#?ref={HEAD}"),
        format!("?ref={OTHER}?ref={HEAD}"),
        format!("??ref={HEAD}"),
        format!("?ref= {HEAD}"),
        format!("?ref={HEAD}\n"),
        format!("?ref=%31{}", &HEAD[1..]),
        format!("/{HEAD}"),
    ] {
        assert_eq!(
            with_url(json!(format!("{plain}{query}"))),
            None,
            "{query:?}"
        );
    }
    for value in [json!(null), json!(7), json!(""), json!([HEAD]), json!(HEAD)] {
        assert_eq!(with_url(value.clone()), None, "{value}");
    }
    for before in [
        "",
        "x",
        "/repos/example/repo/contents/docs/notes.md",
        "http://api.github.com/repos/example/repo/contents/docs/notes.md",
        "https://example.com/repos/example/repo/contents/docs/notes.md",
        "https://api.github.com/repos/example/repo/contents",
        "https://api.github.com/repos/example/repo/other/docs/notes.md",
        "https://api.github.com/example/repo/contents/docs/notes.md",
        "https://api.github.com/other/example/repo/contents/docs/notes.md",
    ] {
        assert_eq!(
            with_url(json!(format!("{before}?ref={HEAD}"))),
            None,
            "{before}"
        );
    }
    let mut answers = ready();
    let file = answers[FILES][0].as_object_mut().unwrap();
    file.remove("contents_url").unwrap();
    assert_eq!(read(&answers).diff_paths, None);
}

fn is_denied(files: &[Value]) -> bool {
    let mut snapshot = qualified_merge_snapshot();
    snapshot.platform.as_mut().unwrap().diff_paths = Some(reported(files).expect("a list"));
    let refusal = authorize(&snapshot);
    matches!(refusal, Authorization::Refused(Refusal::Denied(_)))
}

#[test]
fn s_p3_01_9_reports_renamed_old_path() {
    let (old, new) = ("docs/a/old.md", "docs/b/new.md");
    for status in ["renamed", "copied"] {
        let mut both = reported(&[moved_file(status, old, new)]).unwrap();
        both.sort();
        assert_eq!(both, [old, new], "{status}");
        // Only the letter case, or only the folder.
        for from in ["docs/b/NEW.md", "docs/new.md"] {
            let both = reported(&[moved_file(status, from, new)]).unwrap();
            assert!(both.contains(&from.to_owned()) && both.contains(&new.to_owned()));
        }
        // Either end is enough, wherever it stands in the list.
        for protected in [".github/workflows/ci.yml", "scripts/check.py", "README.md"] {
            let ordinary = file("modified", "docs/notes.md");
            for moved in [
                moved_file(status, protected, new),
                moved_file(status, old, protected),
            ] {
                assert!(is_denied(&[ordinary.clone(), moved.clone()]), "{moved}");
                assert!(is_denied(&[moved, ordinary.clone()]));
            }
        }
        assert!(!is_denied(&[moved_file(status, old, new)]));
    }
    // The old place is taken again by another file.
    let files = [moved_file("renamed", old, new), file("added", old)];
    assert!(reported(&files).is_some());
}

/// Whatever is done to a file, its path is reported.
#[test]
fn s_p3_01_9_every_kind_of_change_is_reported() {
    for status in ["added", "modified", "removed", "changed"] {
        let mut change = file(status, "docs/x");
        change["changes"] = json!(0);
        change["additions"] = json!(0);
        change.as_object_mut().unwrap().remove("patch");
        assert_eq!(reported(&[change]), Some(vec!["docs/x".into()]), "{status}");
        assert!(is_denied(&[file(status, ".github/x")]), "{status}");
    }
    // Listed, but the same on both sides: then the list is not of these commits.
    assert_eq!(reported(&[file("unchanged", "docs/x")]), None);
}

/// Exactly as they are: core decides what may be taken for another name.
#[test]
fn s_p3_01_10_names_are_not_changed() {
    let names = [
        "docs/a b.md",
        " docs/x",
        "docs/x ",
        "docs/\u{4e2d}\u{6587}.md",
        "docs/\u{e4}.md",
        "docs/a\u{308}.md",
        "docs/README.md",
        "docs/readme.md",
        "docs/a\\b",
        "docs/a\"b\"",
        "docs/\\303\\244",
        "docs/a%2Fb",
        "docs/a?ref=1#b",
        "docs/...",
        "docs/..x",
        "docs/\u{202e}x",
        "docs/a\nb",
        "-x",
    ];
    let files = names.map(|name| file("added", name));
    assert_eq!(reported(&files), Some(names.map(String::from).to_vec()));
}

#[test]
fn s_p3_01_10_paths_are_restored() {
    for (quoted, plain) in [
        (r#""docs/\303\244.md""#, "docs/\u{e4}.md"),
        (r#""docs/\344\270\255.md""#, "docs/\u{4e2d}.md"),
        (r#""docs/a\"b\\c""#, "docs/a\"b\\c"),
        (
            r#""docs/\a\b\t\n\v\f\r""#,
            "docs/\u{7}\u{8}\t\n\u{b}\u{c}\r",
        ),
        (r#""docs/\0011""#, "docs/\u{1}1"),
        (r#""docs/\056x""#, "docs/.x"),
        (r#""\056github/x""#, ".github/x"),
    ] {
        let plain = plain.to_owned();
        let added = reported(&[file("added", quoted)]).expect(quoted);
        assert!(added.contains(&plain), "{added:?}");
        // The quotes could be part of the name, so that name is reported as well.
        assert!(added.contains(&quoted.to_owned()), "{added:?}");
        assert!(is_denied(&[file("added", quoted)]));
        let old = reported(&[moved_file("renamed", quoted, "docs/x")]).expect(quoted);
        assert!(old.contains(&plain) && old.contains(&"docs/x".to_owned()));
    }
    for broken in [
        r#"""#,
        r#""""#,
        r#""docs/x"#,
        r#""docs/x\"#,
        r#""docs/x\""#,
        r#""docs/"x""#,
        r#""docs/x" "#,
        r#""docs/\q""#,
        r#""docs/\x41""#,
        r#""docs/\30""#,
        r#""docs/\309""#,
        r#""docs/\400""#,
        // These would make a proper character if they were read loosely.
        r#""docs/\10""#,
        r#""docs/\109""#,
        r#""docs/\501""#,
        r#""docs/\777""#,
        r#""docs/\303""#,
        r#""docs/\303x""#,
        r#""docs/\000""#,
        r#""docs/\056\056/x""#,
        r#""\057docs/x""#,
    ] {
        assert_eq!(reported(&[file("added", broken)]), None, "{broken}");
        let old = moved_file("renamed", broken, "docs/x");
        assert_eq!(reported(&[old]), None, "{broken}");
    }
}

// --- Links, submodules and execute permissions ---------------------------------------------

/// Paths and status of a pull request with these changed files between these two trees.
fn compared(files: &[Value], before: &Entries, after: &Entries) -> Platform {
    let answers = with_pages(files.len(), vec![json!(files)]);
    Platform::new(answers.iter().map(printed).collect()).trees(before, after)
}

/// What no pull request here touches: a link, a submodule, a program and their directories.
fn untouched() -> Entries {
    [
        directory("docs", '1'),
        directory("tools", '2'),
        link("docs/link", '3'),
        submodule("docs/module", '4'),
        blob("tools/run", "100755", '5'),
        plain("docs/same.md", '6'),
    ]
    .concat()
}

fn beside(entries: &[Entries]) -> Entries {
    [untouched(), entries.concat()].concat()
}

/// All of the pull request is left to the Owner, and only this was read to find out.
fn assert_left_to_the_owner(platform: &Platform, what: &str) {
    let status = ask_on(platform).expect(what);
    assert_eq!(status.diff_paths, None, "{what}");
    assert_eq!(status.ci, bound(GateState::Passed), "{what}");
    let refused = decided(status);
    let is_denied = matches!(refused, Authorization::Refused(Refusal::Denied(_)));
    assert!(is_denied, "{what}: {refused:?}");
    for call in platform.calls() {
        assert_eq!(call.args[..3], ["api", "--method", "GET"], "{what}");
    }
}

fn assert_reported(platform: &Platform, expected: &[&str], what: &str) {
    let status = ask_on(platform).expect(what);
    let expected: Vec<String> = expected.iter().map(|p| (*p).to_owned()).collect();
    assert_eq!(status.diff_paths, Some(expected), "{what}");
    let decided = decided(status);
    let is_authorized = matches!(decided, Authorization::Authorized { .. });
    assert!(is_authorized, "{what}: {decided:?}");
}

/// The entry of a link or a submodule.
type Special = fn(&str, char) -> Entries;
const SPECIAL: [(&str, Special); 2] = [("link", link), ("submodule", submodule)];

/// These files, alone and together with an ordinary one, wherever it stands in the list.
fn assert_never_reported(files: &[Value], before: &[Entries], after: &[Entries], what: &str) {
    let (old, new) = (beside(before), beside(after));
    assert_left_to_the_owner(&compared(files, &old, &new), what);
    let ordinary = || vec![file("modified", "docs/z.md")];
    let old = [old, plain("docs/z.md", 'a')].concat();
    let new = [new, plain("docs/z.md", 'b')].concat();
    for files in [
        [ordinary(), files.to_vec()].concat(),
        [files.to_vec(), ordinary()].concat(),
    ] {
        assert_left_to_the_owner(&compared(&files, &old, &new), what);
    }
}

#[test]
fn s_p3_01_13_link_or_submodule_added_or_changed() {
    for (kind, special) in SPECIAL {
        let one = special("docs/x", 'a');
        let other = special("docs/x", 'b');
        let added = [file("added", "docs/x")];
        assert_never_reported(&added, &[], std::slice::from_ref(&one), kind);
        let changed = [file("modified", "docs/x")];
        assert_never_reported(&changed, &[one], &[other], kind);
        // A copy of one that is there already.
        let name = if kind == "link" {
            "docs/link"
        } else {
            "docs/module"
        };
        let content = if kind == "link" { '3' } else { '4' };
        let copied = [moved_file("copied", name, "docs/x")];
        assert_never_reported(&copied, &[], &[special("docs/x", content)], kind);
    }
}

#[test]
fn s_p3_01_14_link_or_submodule_removed() {
    for (kind, special) in SPECIAL {
        let one = special("docs/x", 'a');
        assert_never_reported(
            &[file("removed", "docs/x")],
            std::slice::from_ref(&one),
            &[],
            kind,
        );
        for content in ['a', 'b'] {
            let moved = [moved_file("renamed", "docs/x", "docs/y")];
            let after = [special("docs/y", content)];
            assert_never_reported(&moved, std::slice::from_ref(&one), &after, kind);
        }
        // Listed as two changes instead.
        let both = [file("removed", "docs/x"), file("added", "docs/y")];
        assert_never_reported(&both, &[one], &[special("docs/y", 'a')], kind);
    }
}

#[test]
fn s_p3_01_15_kind_of_path_swapped() {
    let changed = || vec![file("modified", "docs/x")];
    let within = || [directory("docs/x", 'd'), plain("docs/x/in", 'e')].concat();
    for (kind, special) in SPECIAL {
        let special = || vec![special("docs/x", 'a')];
        for mode in ["100644", "100755"] {
            // The content stays the same, or not.
            for content in ['a', 'b'] {
                let ordinary = || vec![blob("docs/x", mode, content)];
                for status in ["modified", "changed"] {
                    let files = [file(status, "docs/x")];
                    assert_never_reported(&files, &ordinary(), &special(), kind);
                    assert_never_reported(&files, &special(), &ordinary(), kind);
                }
            }
        }
        let to = [file("removed", "docs/x/in"), file("added", "docs/x")];
        assert_never_reported(&to, &[within()], &special(), kind);
        let from = [file("removed", "docs/x"), file("added", "docs/x/in")];
        assert_never_reported(&from, &special(), &[within()], kind);
        // Under another name.
        let moved = [moved_file("renamed", "docs/w", "docs/x")];
        assert_never_reported(&moved, &[plain("docs/w", 'a')], &special(), kind);
        let moved = [moved_file("renamed", "docs/x", "docs/w")];
        assert_never_reported(&moved, &special(), &[plain("docs/w", 'a')], kind);
    }
    for content in ['a', 'b'] {
        let (one, other) = ([link("docs/x", 'a')], [submodule("docs/x", content)]);
        assert_never_reported(&changed(), &one, &other, "link to submodule");
        assert_never_reported(&changed(), &other, &one, "submodule to link");
    }
    // Between a file and a directory nothing special is in it.
    let files = [file("removed", "docs/x"), file("added", "docs/x/in")];
    let platform = compared(
        &files,
        &beside(&[plain("docs/x", 'a')]),
        &beside(&[within()]),
    );
    assert_reported(&platform, &["docs/x", "docs/x/in"], "file to directory");
}

#[test]
fn s_p3_01_16_execute_permission_changed() {
    for (from, to) in [("100644", "100755"), ("100755", "100644")] {
        for content in ['a', 'b'] {
            let before = [blob("docs/x", from, 'a')];
            for status in ["modified", "changed"] {
                let after = [blob("docs/x", to, content)];
                let files = [file(status, "docs/x")];
                assert_never_reported(&files, &before, &after, to);
            }
            let after = [blob("docs/y", to, content)];
            let moved = [moved_file("renamed", "docs/x", "docs/y")];
            assert_never_reported(&moved, &before, &after, to);
        }
    }
    // Moved to where another file was: what was there has a mode as well.
    let moved = [moved_file("renamed", "docs/x", "docs/y")];
    let before = [plain("docs/x", 'a'), blob("docs/y", "100755", 'b')];
    assert_never_reported(&moved, &before, &[plain("docs/y", 'a')], "taken over");
}

#[test]
fn s_p3_01_17_new_executable_file() {
    let program = |path: &str, content| blob(path, "100755", content);
    let added = [file("added", "docs/x")];
    assert_never_reported(&added, &[], &[program("docs/x", 'a')], "added");
    // A copy is a new file, whatever it was made of.
    let copied = [moved_file("copied", "tools/run", "docs/x")];
    assert_never_reported(&copied, &[], &[program("docs/x", '5')], "copied");
    // Not what another file was renamed to.
    let files = [
        moved_file("renamed", "docs/w", "docs/y"),
        file("added", "docs/x"),
    ];
    let after = [program("docs/y", 'a'), program("docs/x", 'a')];
    assert_never_reported(&files, &[program("docs/w", 'a')], &after, "beside");
    // One more than before, if the old place is taken again.
    let files = [
        moved_file("renamed", "docs/w", "docs/x"),
        file("added", "docs/w"),
    ];
    let after = [program("docs/x", 'a'), program("docs/w", 'b')];
    assert_never_reported(&files, &[program("docs/w", 'a')], &after, "again");
}

/// Modes that git does not have, or that do not belong to the type.
const UNCLEAR: [(&str, &str); 14] = [
    ("100664", "blob"),
    ("0100644", "blob"),
    ("100644 ", "blob"),
    ("40000", "tree"),
    ("100644", "commit"),
    ("100644", "tree"),
    ("100755", "commit"),
    ("120000", "commit"),
    ("120000", "tree"),
    ("160000", "blob"),
    ("160000", "tree"),
    ("040000", "blob"),
    ("040000", "commit"),
    ("100644", "Blob"),
];

#[test]
fn s_p3_01_18_incomplete_tree_failsafe() {
    let files = [file("modified", "docs/x")];
    let before = beside(&[plain("docs/x", 'a')]);
    let after = beside(&[plain("docs/x", 'b')]);
    let good = || compared(&files, &before, &after);
    assert_reported(&good(), &["docs/x"], "complete");

    let output = |exit_code, stdout: String| {
        Ok(CommandOutput {
            exit_code,
            stdout,
            stderr: HOSTILE.into(),
        })
    };
    for (at, entries) in [&before, &after].into_iter().enumerate() {
        let whole = tree(ASKED, entries);
        let changed = |change: &dyn Fn(&mut Value)| {
            let mut answer = whole.clone();
            change(&mut answer);
            printed(&answer)
        };
        let without_key = |parent: &str, key: &str| {
            changed(&|t| {
                let object = t.pointer_mut(parent).unwrap().as_object_mut();
                object.unwrap().remove(key).unwrap();
            })
        };
        let last = entries.len() - 1;
        let entry = format!("/tree/{last}");
        let text = whole.to_string();
        let mut cases = vec![
            Err(PortError::Unavailable(HOSTILE.into())),
            Err(PortError::Rejected(HOSTILE.into())),
            output(Some(1), text.clone()),
            output(None, text.clone()),
            output(Some(0), String::new()),
            output(Some(0), text[..text.len() / 2].to_owned()),
            output(Some(0), json!({ "message": HOSTILE }).to_string()),
            output(
                Some(0),
                text.replace(
                    "\"truncated\":false",
                    "\"truncated\":true,\"truncated\":false",
                ),
            ),
            without_key("", "sha"),
            without_key("", "tree"),
            without_key("", "truncated"),
            changed(&|t| t["tree"] = json!({})),
            changed(&|t| t["tree"][last] = json!("docs/x")),
        ];
        for value in [json!(true), json!(null), json!("false"), json!(0)] {
            cases.push(changed(&|t| t["truncated"] = value.clone()));
        }
        for value in [json!(OTHER), json!(null), json!("develop"), json!(BASE)] {
            cases.push(changed(&|t| t["sha"] = value.clone()));
        }
        for key in ["path", "mode", "type", "sha"] {
            cases.push(without_key(&entry, key));
            for value in [json!(null), json!(7), json!(""), json!([])] {
                cases.push(changed(&|t| t["tree"][last][key] = value.clone()));
            }
        }
        // Of an entry that did not change, too.
        let each = [last, last - 1];
        for (at, (mode, kind)) in each
            .into_iter()
            .flat_map(|at| UNCLEAR.map(|pair| (at, pair)))
        {
            cases.push(changed(&|t| {
                t["tree"][at]["mode"] = json!(mode);
                t["tree"][at]["type"] = json!(kind);
            }));
        }
        for sha in [&HEAD[..39], &"A".repeat(40), "develop"] {
            cases.push(changed(&|t| t["tree"][last - 1]["sha"] = json!(sha)));
        }
        for path in ["/docs/same.md", "docs//same.md", "docs/../same.md"] {
            cases.push(changed(&|t| t["tree"][last - 1]["path"] = json!(path)));
        }
        // The same path twice, whether the two agree or not.
        for again in [
            whole["tree"][last].clone(),
            tree(ASKED, &link("docs/x", '9'))["tree"][0].clone(),
            tree(ASKED, &directory("docs/x", '9'))["tree"][0].clone(),
            whole["tree"][0].clone(),
        ] {
            for place in [0, last + 1] {
                cases.push(changed(&|t| {
                    let entries = t["tree"].as_array_mut().unwrap();
                    entries.insert(place, again.clone());
                }));
            }
        }
        for case in cases {
            let mut platform = good();
            platform.trees[at] = case.clone();
            assert_left_to_the_owner(&platform, &format!("{at} {case:?}"));
            let (decision, event, _) = evaluated_on(&{
                let mut platform = good();
                platform.trees[at] = case;
                platform
            });
            assert!(matches!(decision, Decision::Denied(_)));
            assert!(!format!("{event:?}").contains("ignore"));
        }
    }
    // In both trees alike, so that it is no change: still not clear.
    let alike = |change: &dyn Fn(&mut Value)| {
        let mut platform = good();
        platform.trees = [&before, &after].map(|entries| {
            let mut answer = tree(ASKED, entries);
            change(&mut answer["tree"][entries.len() - 2]);
            printed(&answer)
        });
        platform
    };
    assert_reported(&alike(&|_| ()), &["docs/x"], "alike");
    for (mode, kind) in UNCLEAR {
        let platform = alike(&|entry| {
            entry["mode"] = json!(mode);
            entry["type"] = json!(kind);
        });
        assert_left_to_the_owner(&platform, &format!("{mode} {kind}"));
    }
    for path in ["", "/docs/same.md", "docs//same.md", "docs/../same.md"] {
        let platform = alike(&|entry| entry["path"] = json!(path));
        assert_left_to_the_owner(&platform, path);
    }
    // Everything there is was added, but that nothing was there before is not said.
    let added = [file("added", "docs/x")];
    let first = |answer: Value| {
        let mut platform = compared(&added, &Entries::new(), &plain("docs/x", 'a'));
        platform.trees[0] = printed(&answer);
        platform
    };
    let nothing = tree(ASKED, &Entries::new());
    assert_reported(&first(nothing.clone()), &["docs/x"], "first");
    for unclear in [json!({}), json!(null), json!("")] {
        let mut answer = nothing.clone();
        answer["tree"] = unclear;
        assert_left_to_the_owner(&first(answer), "first");
    }
    // Where the branch left the base is not clear.
    for bad in [
        Err(PortError::Unavailable(HOSTILE.into())),
        output(Some(1), String::new()),
        printed(&compare_answer(OTHER, HEAD, MERGE_BASE)),
        printed(&compare_answer(BASE, HEAD, "develop")),
    ] {
        let platform = good().compared(bad);
        assert_left_to_the_owner(&platform, "merge base");
        let calls = platform.calls();
        assert!(!calls.iter().any(|c| c.args[9].contains("/git/trees/")));
    }
}

#[test]
fn s_p3_01_19_trees_and_list_agree() {
    let (x, y) = ("docs/x", "docs/y");
    let (a, b) = ('a', 'b');
    let none = Vec::new;
    // Only the trees show it, or only the list, or they show another change.
    let modified = || file("modified", x);
    for (what, files, before, after) in [
        (
            "one more in the trees",
            vec![modified()],
            vec![plain(x, a), plain(y, a)],
            vec![plain(x, b), plain(y, b)],
        ),
        (
            "one more that is new",
            vec![modified()],
            vec![plain(x, a)],
            vec![plain(x, b), plain(".github/y", b)],
        ),
        (
            "one more that is gone",
            vec![modified()],
            vec![plain(x, a), plain(".github/y", b)],
            vec![plain(x, b)],
        ),
        (
            "one more that can be executed now",
            vec![modified()],
            vec![plain(x, a), plain(y, a)],
            vec![plain(x, b), blob(y, "100755", a)],
        ),
        (
            "one more in the list",
            vec![modified(), file("modified", y)],
            vec![plain(x, a), plain(y, a)],
            vec![plain(x, b), plain(y, a)],
        ),
        ("in neither tree", vec![modified()], none(), none()),
        (
            "another letter case",
            vec![modified()],
            vec![plain("docs/X", a)],
            vec![plain("docs/X", b)],
        ),
        (
            "the old name is still there",
            vec![moved_file("renamed", y, x)],
            vec![plain(y, a)],
            vec![plain(y, a), plain(x, a)],
        ),
        (
            "the old name never was there",
            vec![moved_file("renamed", y, x)],
            none(),
            vec![plain(x, a)],
        ),
        (
            "two files renamed from one",
            vec![
                moved_file("renamed", y, x),
                moved_file("renamed", y, "docs/z"),
            ],
            vec![plain(y, a)],
            vec![plain(x, a), plain("docs/z", a)],
        ),
        (
            "the old name is new",
            vec![moved_file("renamed", y, x), file("added", y)],
            none(),
            vec![plain(x, a), plain(y, b)],
        ),
        (
            "a copy of nothing",
            vec![moved_file("copied", y, x)],
            none(),
            vec![plain(x, a)],
        ),
        (
            "a copy of what is gone",
            vec![moved_file("copied", y, x)],
            vec![plain(y, a)],
            vec![plain(x, a)],
        ),
    ] {
        let platform = compared(&files, &beside(&before), &beside(&after));
        assert_left_to_the_owner(&platform, what);
    }

    // As it should be, for a rename and a copy.
    let renamed = [moved_file("renamed", y, x)];
    let copied = [moved_file("copied", y, x)];
    let old = beside(&[plain(y, a)]);
    let moved = beside(&[plain(x, a)]);
    let both = beside(&[plain(x, a), plain(y, a)]);
    assert_reported(&compared(&renamed, &old, &moved), &[x, y], "renamed");
    assert_reported(&compared(&copied, &old, &both), &[x, y], "copied");
    // What was copied is changed as well, by an entry of its own.
    let files = [copied[0].clone(), file("modified", y)];
    let changed = beside(&[plain(x, a), plain(y, b)]);
    assert_reported(&compared(&files, &old, &changed), &[x, y, y], "both");

    // A name in quotes can be read in two ways, and has to fit in exactly one.
    let quoted = r#""docs/\303\244.md""#;
    let restored = "docs/\u{e4}.md";
    let paths = |files: &[Value], before: &[Entries], after: &[Entries]| {
        let platform = compared(files, &beside(before), &beside(after));
        ask_on(&platform).unwrap().diff_paths
    };
    let new = [file("added", quoted)];
    let two = || Some(vec![quoted.to_owned(), restored.to_owned()]);
    assert_eq!(paths(&new, &[], &[plain(quoted, a)]), two());
    assert_eq!(paths(&new, &[], &[plain(restored, a)]), two());
    let after = [plain(quoted, a), plain(restored, a)];
    assert_eq!(paths(&new, &[], &after), None);
    // The other one is there as well, but did not change.
    let other = [plain(restored, b)];
    let after = [plain(restored, b), plain(quoted, a)];
    assert_eq!(paths(&new, &other, &after), two());
    let from = [moved_file("renamed", quoted, x)];
    let gone = [plain(restored, b), plain(x, a)];
    assert!(paths(&from, &after, &gone).is_some());
    assert_eq!(paths(&new, &[], &[]), None);
    for status in ["renamed", "copied"] {
        let from = [moved_file(status, quoted, x)];
        let to = |entries: &[Entries]| {
            let kept = if status == "copied" { entries } else { &[] };
            [kept.to_vec(), vec![plain(x, a)]].concat()
        };
        for name in [quoted, restored] {
            let old = [plain(name, a)];
            assert!(paths(&from, &old, &to(&old)).is_some(), "{status} {name}");
        }
        let old = [plain(quoted, a), plain(restored, a)];
        assert_eq!(paths(&from, &old, &to(&old)), None, "{status}");
    }
}

#[test]
fn s_p3_01_20_untouched_links_do_not_matter() {
    let program = |path: &str, content| blob(path, "100755", content);
    let (x, y) = ("docs/x", "docs/y");
    let chinese = "docs/\u{4e2d}\u{6587} \u{8aaa}\u{660e}.md";
    for (what, files, before, after, expected) in [
        (
            "changed",
            vec![file("modified", x)],
            vec![plain(x, 'a')],
            vec![plain(x, 'b')],
            vec![x],
        ),
        (
            "content of a program",
            vec![file("modified", x)],
            vec![program(x, 'a')],
            vec![program(x, 'b')],
            vec![x],
        ),
        (
            "program removed",
            vec![file("removed", x)],
            vec![program(x, 'a')],
            vec![],
            vec![x],
        ),
        (
            "program renamed",
            vec![moved_file("renamed", x, y)],
            vec![program(x, 'a')],
            vec![program(y, 'b')],
            vec![y, x],
        ),
        (
            "renamed",
            vec![moved_file("renamed", x, y)],
            vec![plain(x, 'a')],
            vec![plain(y, 'b')],
            vec![y, x],
        ),
        (
            "ordinary copy of a program",
            vec![moved_file("copied", "tools/run", x)],
            vec![],
            vec![plain(x, '5')],
            vec![x, "tools/run"],
        ),
        (
            "Chinese name",
            vec![file("added", chinese), file("removed", x)],
            vec![plain(x, 'a')],
            vec![plain(chinese, 'a')],
            vec![chinese, x],
        ),
    ] {
        // The directories have other contents then, which is no change of their own.
        let mut after = beside(&after);
        after[0] = directory("docs", '9').remove(0);
        let platform = compared(&files, &beside(&before), &after);
        if what == "ordinary copy of a program" {
            // `tools/` is no product folder, so core refuses it for that.
            let paths = ask_on(&platform).unwrap().diff_paths;
            assert_eq!(paths, Some(expected.iter().map(|p| (*p).into()).collect()));
        } else {
            assert_reported(&platform, &expected, what);
        }
    }
    // As many files as this repository has.
    let many: Vec<Entries> = (0..9000)
        .map(|i| plain(&format!("docs/{i}.md"), 'c'))
        .collect();
    let with_x = |content| beside(&[many.concat(), plain(x, content)]);
    let platform = compared(&[file("modified", x)], &with_x('a'), &with_x('b'));
    assert_reported(&platform, &[x], "many");
}
