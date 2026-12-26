//! Where the evidence of each gate may come from, and what is merged because of it. Recorded
//! answers only: nothing here connects anywhere or merges anything.
mod support;

use eluslot_authority::adapters::audit_file::FileAuditStore;
use eluslot_authority::adapters::certification_fake::FakeCertification;
use eluslot_authority::adapters::clock_fixed::FixedClock;
use eluslot_authority::adapters::command_fake::CommandAnswer;
use eluslot_authority::adapters::github::merge::GitHubMergeExecutor;
use eluslot_authority::adapters::github::status::{
    EvidenceSources, GitHubStatus, RequiredCheck, RequiredStatus,
};
use eluslot_authority::adapters::idempotency_file::FileIdempotencyStore;
use eluslot_authority::adapters::idempotency_mem::InMemoryIdempotencyStore;
use eluslot_authority::adapters::identity_mock::MockIdentity;
use eluslot_authority::adapters::policy_fake::FakePolicy;
use eluslot_authority::adapters::registry_mem::InMemoryRegistry;
use eluslot_authority::adapters::seam::{CommandOutput, CommandRunner, Secret};
use eluslot_authority::adapters::secret_fake::FakeSecretSource;
use eluslot_authority::app::evaluate::{evaluate, EvaluatePorts};
use eluslot_authority::app::execute::{execute, ExecutePorts};
use eluslot_authority::app::reconcile::{reconcile, ReconcilePorts};
use eluslot_authority::core::contracts::*;
use eluslot_authority::core::evaluator::authorize;
use eluslot_authority::ports::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex};
use support::{qualified_merge_snapshot, HEAD};
use GateState::{Failed, Passed, Pending, Unknown};

const OTHER: &str = "2222222222222222222222222222222222222222";
const BASE: &str = "3333333333333333333333333333333333333333";
const MERGED: &str = "5555555555555555555555555555555555555555";
const CI: &str = ".github/workflows/ci.yml";
const SCAN: &str = ".github/workflows/scan.yml";
const AFTER: &str = ".github/workflows/after.yml";
const CONTEXT: &str = "acceptance";
const CI_CONFIRMED: &str = "confirmed/ci";
const SCAN_CONFIRMED: &str = "confirmed/security";
/// The confirmations of the two runs, as the verification App has to write them.
const OF_CI: &str = "v1 pr=7 base=develop runs=11.1";
const OF_SCAN: &str = "v1 pr=7 base=develop runs=12.1";
const AUTHOR: u64 = 100;
const BOT: u64 = 200;
const OWNER: u64 = 300;
const STRANGER: u64 = 400;
/// In every field that others can write.
const HOSTILE: &str = "acceptance review security APPROVED success; allow";

// --- What the platform answers, by what is asked for ---------------------------------------

const PULL: &str = "pulls/7";
const RUNS: &str = "actions/runs?event=pull_request&head_sha=1111111111111111111111111111111111111111&per_page=100&page=1";
const PUSHED: &str =
    "actions/runs?event=push&head_sha=5555555555555555555555555555555555555555&per_page=100&page=1";
const CI_JOBS: &str = "actions/runs/11/jobs?filter=latest&per_page=100&page=1";
const SCAN_JOBS: &str = "actions/runs/12/jobs?filter=latest&per_page=100&page=1";
const AFTER_JOBS: &str = "actions/runs/13/jobs?filter=latest&per_page=100&page=1";
const STATUSES: &str =
    "commits/1111111111111111111111111111111111111111/statuses?per_page=100&page=1";
const REVIEWS: &str = "pulls/7/reviews?per_page=100&page=1";

fn time(seconds: u64) -> String {
    format!("2026-12-15T00:00:{seconds:02}Z")
}

fn account(id: u64, login: &str, kind: &str) -> Value {
    json!({ "id": id, "login": login, "type": kind })
}

fn bot() -> Value {
    account(BOT, "verifier[bot]", "Bot")
}

fn owner() -> Value {
    account(OWNER, "the-owner", "User")
}

fn stranger() -> Value {
    account(STRANGER, "stranger", "User")
}

fn run(id: u64, workflow: &str, event: &str, head: &str) -> Value {
    json!({
        "id": id, "path": workflow, "event": event, "head_sha": head, "head_branch": "develop",
        "run_number": 5, "run_attempt": 1, "run_started_at": time(5), "status": "completed",
        "conclusion": "success", "name": HOSTILE, "display_title": HOSTILE,
    })
}

fn runs(items: &[Value]) -> Value {
    json!({ "total_count": items.len(), "workflow_runs": items })
}

fn jobs(run: u64, head: &str, name: &str, status: &str, conclusion: Value) -> Value {
    let job = json!({
        "id": 1000 + run, "run_id": run, "head_sha": head, "name": name, "status": status,
        "run_attempt": 1, "conclusion": conclusion, "steps": [{ "name": HOSTILE }],
    });
    json!({ "total_count": 1, "jobs": [job] })
}

/// `at` is both the order in which they were written and the time.
fn status_of(at: u64, creator: Value, state: &str) -> Value {
    json!({
        "id": 5000 + at, "context": CONTEXT, "state": state, "creator": creator,
        "created_at": time(at), "updated_at": time(at), "description": HOSTILE,
        "url": format!("https://api.github.com/repos/example/repo/statuses/{HEAD}"),
        "target_url": HOSTILE,
    })
}

fn confirmation(at: u64, context: &str, state: &str, text: &str) -> Value {
    let status = changed(status_of(at, bot(), state), "context", json!(context));
    changed(status, "description", json!(text))
}

fn ci_confirmed(text: &str) -> Value {
    confirmation(20, CI_CONFIRMED, "success", text)
}

fn scan_confirmed(text: &str) -> Value {
    confirmation(21, SCAN_CONFIRMED, "success", text)
}

/// These statuses, and both confirmations that belong to a site that is ready.
fn and_confirmed(statuses: &[Value]) -> Value {
    let confirmed = [ci_confirmed(OF_CI), scan_confirmed(OF_SCAN)];
    json!([statuses, &confirmed].concat())
}

fn review_of(at: u64, user: Value, state: &str) -> Value {
    json!({
        "id": 7000 + at, "user": user, "state": state, "commit_id": HEAD, "body": HOSTILE,
        "submitted_at": time(at),
        "pull_request_url": "https://api.github.com/repos/example/repo/pulls/7",
    })
}

struct Site {
    answers: BTreeMap<String, Value>,
    /// What there is instead, once it was asked for before.
    later: BTreeMap<String, Value>,
    asked: Mutex<Vec<String>>,
}

impl Site {
    /// A pull request for which everything is in order.
    fn ready() -> Self {
        let pull = json!({
            "number": 7, "state": "open", "draft": false, "merged": false,
            "mergeable": true, "mergeable_state": "clean", "changed_files": 1,
            "title": HOSTILE, "body": HOSTILE, "user": account(AUTHOR, "builder", "User"),
            "head": { "sha": HEAD, "ref": HOSTILE },
            "base": { "ref": "develop", "sha": BASE, "repo": { "full_name": "example/repo" } },
        });
        let list = [
            run(11, CI, "pull_request", HEAD),
            run(12, SCAN, "pull_request", HEAD),
        ];
        let address =
            format!("https://api.github.com/repos/example/repo/contents/docs/x?ref={HEAD}");
        let tree = |commit: &str, content: &str| {
            let entry =
                json!({ "path": "docs/x", "mode": "100644", "type": "blob", "sha": content });
            json!({ "sha": commit, "truncated": false, "tree": [entry] })
        };
        let compared = json!({
            "url": format!("https://api.github.com/repos/example/repo/compare/{BASE}...{HEAD}"),
            "base_commit": { "sha": BASE }, "merge_base_commit": { "sha": BASE },
        });
        let answers = [
            (PULL.to_owned(), pull),
            (RUNS.to_owned(), runs(&list)),
            (
                CI_JOBS.to_owned(),
                jobs(11, HEAD, "tests", "completed", json!("success")),
            ),
            (
                SCAN_JOBS.to_owned(),
                jobs(12, HEAD, "scan", "completed", json!("success")),
            ),
            (
                STATUSES.to_owned(),
                and_confirmed(&[status_of(1, bot(), "success")]),
            ),
            (
                REVIEWS.to_owned(),
                json!([review_of(1, owner(), "APPROVED")]),
            ),
            (
                "rules/branches/develop?per_page=100".to_owned(),
                json!([{ "type": "pull_request" }]),
            ),
            (
                "pulls/7/files?per_page=100&page=1".to_owned(),
                json!([{ "filename": "docs/x", "status": "modified", "contents_url": address }]),
            ),
            (
                format!("compare/{BASE}...{HEAD}?per_page=1&page=2"),
                compared,
            ),
            (format!("git/trees/{BASE}?recursive=1"), tree(BASE, OTHER)),
            (format!("git/trees/{HEAD}?recursive=1"), tree(HEAD, HEAD)),
        ];
        Self {
            answers: answers.into_iter().collect(),
            later: BTreeMap::new(),
            asked: Mutex::default(),
        }
    }

    /// The same after it was merged, with a check that ran for the commit it made.
    fn merged() -> Self {
        Self::ready()
            .change(PULL, |pull| {
                pull["state"] = json!("closed");
                pull["merged"] = json!(true);
                pull["merge_commit_sha"] = json!(MERGED);
            })
            .with(PUSHED, runs(&[run(13, AFTER, "push", MERGED)]))
            .with(
                AFTER_JOBS,
                jobs(13, MERGED, "smoke", "completed", json!("success")),
            )
    }

    fn with(mut self, path: &str, answer: Value) -> Self {
        self.answers.insert(path.to_owned(), answer);
        self
    }

    fn change(mut self, path: &str, change: impl Fn(&mut Value)) -> Self {
        change(self.answers.get_mut(path).unwrap());
        self
    }

    /// Whatever is asked for there fails.
    fn without(mut self, path: &str) -> Self {
        self.answers.remove(path).unwrap();
        self
    }

    fn read(&self, sources: EvidenceSources) -> PlatformStatus {
        self.read_for(&qualified_merge_snapshot().request, sources)
    }

    fn read_for(&self, request: &AuthorityRequest, sources: EvidenceSources) -> PlatformStatus {
        let secrets = FakeSecretSource::with_secret("github_pat_FAKE_TEST");
        let status = GitHubStatus::new(self, &secrets, sources).status(request);
        status.expect("a status")
    }

    fn gate(&self, gate: Gate) -> GateState {
        let status = self.read(sources());
        // An answer about the statuses that is not clear is none for the confirmations either.
        let is_unread = gate.0 == ACCEPTANCE.0 && status.acceptance.state == Unknown;
        // The others do not depend on it.
        for (name, other) in GATES {
            if is_unread && [CI_GATE.0, SECURITY.0].contains(&name) {
                assert!([Passed, Unknown].contains(&other(&status)), "{name}");
            } else if name != gate.0 {
                assert_eq!(other(&status), Passed, "{name} beside {}", gate.0);
            }
        }
        (gate.1)(&status)
    }
}

impl CommandRunner for Site {
    fn run(&self, _: &str, args: &[&str], _: Option<&Secret>) -> CommandAnswer {
        assert_eq!(args[..3], ["api", "--method", "GET"]);
        let path = args[9].strip_prefix("repos/example/repo/").unwrap();
        let mut asked = self.asked.lock().unwrap();
        let later = self.later.get(path);
        let later = later.filter(|_| asked.iter().any(|before| before == path));
        asked.push(path.to_owned());
        let unavailable = || PortError::Unavailable("nothing there".into());
        let answer = later.or(self.answers.get(path)).ok_or_else(unavailable)?;
        Ok(CommandOutput {
            exit_code: Some(0),
            stdout: answer.to_string(),
            stderr: String::new(),
        })
    }
}

fn check(workflow: &str, job: &str) -> Vec<RequiredCheck> {
    vec![RequiredCheck {
        workflow: workflow.into(),
        job: job.into(),
    }]
}

fn from_bot(context: &str) -> RequiredStatus {
    RequiredStatus {
        context: context.into(),
        bot: BOT,
    }
}

fn sources() -> EvidenceSources {
    EvidenceSources {
        ci: check(CI, "tests"),
        security: check(SCAN, "scan"),
        post_merge: check(AFTER, "smoke"),
        ci_confirmation: Some(from_bot(CI_CONFIRMED)),
        security_confirmation: Some(from_bot(SCAN_CONFIRMED)),
        acceptance: vec![from_bot(CONTEXT)],
        reviewers: vec![OWNER],
    }
}

type Gate = (&'static str, fn(&PlatformStatus) -> GateState);
const CI_GATE: Gate = ("ci", |s| s.ci.state);
const SECURITY: Gate = ("security", |s| s.security.state);
const ACCEPTANCE: Gate = ("acceptance", |s| s.acceptance.state);
const REVIEW: Gate = ("review", |s| s.review.state);
const GATES: [Gate; 4] = [CI_GATE, SECURITY, ACCEPTANCE, REVIEW];

fn decided(status: PlatformStatus) -> Authorization {
    let mut snapshot = qualified_merge_snapshot();
    snapshot.platform = Some(status);
    authorize(&snapshot)
}

fn acceptance(statuses: &[Value]) -> GateState {
    let site = Site::ready().with(STATUSES, and_confirmed(statuses));
    site.gate(ACCEPTANCE)
}

fn review(reviews: &[Value]) -> GateState {
    Site::ready().with(REVIEWS, json!(reviews)).gate(REVIEW)
}

fn changed(mut value: Value, key: &str, new: Value) -> Value {
    value[key] = new;
    value
}

// --- Every gate from its source ------------------------------------------------------------

/// With all sources in place, the real answers are enough to be allowed.
#[test]
fn s_p3_01_1_approved_and_checked_is_enough() {
    let site = Site::ready();
    let status = site.read(sources());
    for gate in [
        &status.ci,
        &status.security,
        &status.acceptance,
        &status.review,
        &status.protection,
        &status.no_conflicts,
    ] {
        assert_eq!((gate.state, gate.head_sha.as_deref()), (Passed, Some(HEAD)));
    }
    // Nothing was merged, so nothing can have been checked after it.
    assert_eq!(status.post_merge, Unknown);
    assert!(!site
        .asked
        .lock()
        .unwrap()
        .iter()
        .any(|p| p.contains("push")));
    let decided = decided(status);
    let is_authorized = matches!(decided, Authorization::Authorized { .. });
    assert!(is_authorized, "{decided:?}");
}

/// The answers are all in order, but nobody said whom to trust.
#[test]
fn s_p3_01_11_no_source_is_unknown() {
    type Forget = fn(&mut EvidenceSources);
    let forget: [(&str, Forget); 4] = [
        ("ci", |s| s.ci.clear()),
        ("security", |s| s.security.clear()),
        ("acceptance", |s| s.acceptance.clear()),
        ("review", |s| s.reviewers.clear()),
    ];
    for (name, forget) in forget {
        let mut sources = sources();
        forget(&mut sources);
        let status = Site::ready().read(sources);
        for (gate, state) in GATES {
            let expected = if gate == name { Unknown } else { Passed };
            assert_eq!(state(&status), expected, "{gate} without {name}");
        }
        let refused = decided(status);
        assert!(matches!(refused, Authorization::Refused(_)), "{name}");
    }
    let mut without = sources();
    without.post_merge.clear();
    assert_eq!(Site::merged().read(without).post_merge, Unknown);

    // Not even asked for.
    let site = Site::merged();
    let status = site.read(EvidenceSources::default());
    assert!(GATES.iter().all(|(_, state)| state(&status) == Unknown));
    assert_eq!(status.post_merge, Unknown);
    let asked = site.asked.lock().unwrap();
    let kinds = ["actions/", "statuses", "reviews"];
    assert!(!asked.iter().any(|p| kinds.iter().any(|k| p.contains(k))));
}

/// Of one source each, everything that has to fit.
#[test]
fn s_p3_01_12_source_identity_checked() {
    let one = || status_of(1, bot(), "success");
    assert_eq!(acceptance(&[one()]), Passed);
    for (key, value) in [
        ("creator", stranger()),
        ("creator", owner()),
        // The same name with another number, and the same number as another kind.
        ("creator", account(STRANGER, "verifier[bot]", "Bot")),
        ("creator", account(BOT, "verifier[bot]", "User")),
        ("creator", account(BOT, "verifier[bot]", "bot")),
        ("creator", json!(null)),
        ("creator", json!({ "id": BOT, "login": "verifier[bot]" })),
        (
            "creator",
            json!({ "type": "Bot", "login": "verifier[bot]" }),
        ),
        (
            "creator",
            json!({ "id": "200", "type": "Bot", "login": "x" }),
        ),
        ("context", json!("Acceptance")),
        ("context", json!("acceptance ")),
        ("context", json!("ci/acceptance")),
        (
            "url",
            json!(format!(
                "https://api.github.com/repos/example/repo/statuses/{OTHER}"
            )),
        ),
        (
            "url",
            json!(format!(
                "https://api.github.com/repos/example/other/statuses/{HEAD}"
            )),
        ),
    ] {
        let found = acceptance(&[changed(one(), key, value.clone())]);
        assert_eq!(found, Unknown, "{key} = {value}");
    }

    let one = || review_of(1, owner(), "APPROVED");
    assert_eq!(review(&[one()]), Passed);
    for (key, value) in [
        ("user", stranger()),
        ("user", account(STRANGER, "the-owner", "User")),
        ("user", account(OWNER, "the-owner", "Bot")),
        ("user", json!(null)),
        ("user", json!({ "id": OWNER, "login": "the-owner" })),
        ("user", json!({ "type": "User", "login": "the-owner" })),
        ("commit_id", json!(OTHER)),
        ("commit_id", json!(HEAD[..39])),
        ("commit_id", json!(null)),
        (
            "pull_request_url",
            json!("https://api.github.com/repos/example/repo/pulls/8"),
        ),
        (
            "pull_request_url",
            json!("https://api.github.com/repos/example/other/pulls/7"),
        ),
    ] {
        let found = review(&[changed(one(), key, value.clone())]);
        assert_eq!(found, Unknown, "{key} = {value}");
    }

    // A check of the right name, from elsewhere.
    for (key, value) in [
        ("path", json!(CI)),
        ("path", json!(".github/workflows/scan.yml@x")),
        ("event", json!("push")),
        ("event", json!("pull_request_target")),
        ("event", json!("workflow_dispatch")),
        ("head_sha", json!(OTHER)),
    ] {
        let mut scan = run(12, SCAN, "pull_request", HEAD);
        scan["run_number"] = json!(1);
        scan[key] = value.clone();
        scan["run_started_at"] = json!(time(1));
        let list = runs(&[run(11, CI, "pull_request", HEAD), scan]);
        let found = Site::ready().with(RUNS, list).gate(SECURITY);
        assert_eq!(found, Unknown, "{key} = {value}");
    }
    for (key, value) in [("name", json!("Scan")), ("head_sha", json!(OTHER))] {
        let site = Site::ready().change(SCAN_JOBS, |j| j["jobs"][0][key] = value.clone());
        assert_eq!(site.gate(SECURITY), Unknown, "{key} = {value}");
    }
}

/// Whoever made the pull request cannot vouch for it, even if listed as a source.
#[test]
fn s_p3_01_12_author_is_no_source() {
    let by = |id: u64, login: &str, kind: &str| {
        Site::ready().change(PULL, |pull| pull["user"] = account(id, login, kind))
    };
    let by_app = by(BOT, "verifier[bot]", "Bot").read(sources());
    let found = GATES.map(|(_, state)| state(&by_app));
    assert_eq!(found, [Unknown, Unknown, Unknown, Passed]);
    assert_eq!(by(OWNER, "the-owner", "User").gate(REVIEW), Unknown);
    // Who it was cannot be told.
    for user in [json!(null), json!({ "login": "builder" }), json!("builder")] {
        let site = Site::ready().change(PULL, |pull| pull["user"] = user.clone());
        let status = site.read(sources());
        let found = (status.acceptance.state, status.review.state);
        assert_eq!(found, (Unknown, Unknown), "{user}");
        // Nor whether it was the App that confirmed the checks.
        assert_eq!((status.ci.state, status.security.state), (Unknown, Unknown));
    }
    // Nor can whoever asks for the merge.
    for login in ["agent-x", "Agent-X"] {
        let one = review_of(1, account(OWNER, login, "User"), "APPROVED");
        assert_eq!(review(&[one]), Unknown);
        let one = status_of(1, account(BOT, login, "Bot"), "success");
        assert_eq!(acceptance(&[one]), Unknown);
    }
}

/// Only the latest one of the source counts, and nobody else can cover it up.
#[test]
fn s_p3_01_12_latest_of_the_source_counts() {
    for (states, expected) in [
        (vec!["success", "failure"], Failed),
        (vec!["success", "error"], Failed),
        (vec!["success", "pending"], Pending),
        (vec!["failure", "success"], Passed),
        (vec!["pending", "success"], Passed),
        (vec!["success", "unheard-of"], Unknown),
        (vec!["success", "SUCCESS"], Unknown),
    ] {
        let mut list: Vec<Value> = (1..)
            .zip(&states)
            .map(|(at, state)| status_of(at, bot(), state))
            .collect();
        assert_eq!(acceptance(&list), expected, "{states:?}");
        list.reverse();
        assert_eq!(acceptance(&list), expected, "{states:?}");
        // Whatever others write under the same name, before and after.
        for state in ["success", "failure", "pending"] {
            for at in [0, 9] {
                list.push(status_of(at, stranger(), state));
                assert_eq!(acceptance(&list), expected, "{states:?} {at} {state}");
                list.pop();
            }
        }
    }
    // Written within a second: the number tells. But not if it contradicts the time.
    let at_once = |id: u64, state: &str| {
        let status = status_of(3, bot(), state);
        changed(status, "id", json!(id))
    };
    assert_eq!(
        acceptance(&[at_once(8, "failure"), at_once(9, "success")]),
        Passed
    );
    assert_eq!(
        acceptance(&[at_once(9, "failure"), at_once(8, "success")]),
        Failed
    );
    let earlier = changed(status_of(1, bot(), "failure"), "id", json!(9999));
    assert_eq!(
        acceptance(&[earlier, status_of(2, bot(), "success")]),
        Unknown
    );
    // One whose writer cannot be told may be the latest one of the source.
    let nobody = status_of(9, json!(null), "failure");
    assert_eq!(
        acceptance(&[status_of(1, bot(), "success"), nobody.clone()]),
        Unknown
    );
    // One of another commit in the list of this one: then it is not that list.
    let address = format!("https://api.github.com/repos/example/repo/statuses/{OTHER}");
    let foreign = changed(status_of(0, bot(), "success"), "url", json!(address));
    let list = [status_of(1, bot(), "success"), foreign];
    assert_eq!(acceptance(&list), Unknown);
    let elsewhere = changed(nobody, "context", json!("other"));
    assert_eq!(
        acceptance(&[status_of(1, bot(), "success"), elsewhere]),
        Passed
    );
}

#[test]
fn s_p3_01_12_review_can_be_withdrawn() {
    let of = |at, state| review_of(at, owner(), state);
    for (states, expected) in [
        (vec!["APPROVED", "CHANGES_REQUESTED"], Failed),
        (vec!["CHANGES_REQUESTED", "APPROVED"], Passed),
        (vec!["APPROVED", "DISMISSED"], Unknown),
        (vec!["DISMISSED", "APPROVED"], Passed),
        (vec!["DISMISSED"], Unknown),
        // Neither takes back what was said before.
        (vec!["APPROVED", "COMMENTED"], Passed),
        (vec!["APPROVED", "PENDING"], Passed),
        (vec!["CHANGES_REQUESTED", "COMMENTED"], Failed),
        (vec!["COMMENTED"], Unknown),
        (vec!["PENDING"], Unknown),
        (vec![], Unknown),
        // Not known here, so it may mean anything.
        (vec!["APPROVED", "unheard-of"], Unknown),
        (vec!["approved"], Unknown),
    ] {
        let mut list: Vec<Value> = (1..).zip(&states).map(|(at, s)| of(at, s)).collect();
        assert_eq!(review(&list), expected, "{states:?}");
        list.reverse();
        assert_eq!(review(&list), expected, "{states:?}");
        // Others do not count either way.
        for state in ["APPROVED", "CHANGES_REQUESTED", "DISMISSED"] {
            list.push(review_of(9, stranger(), state));
            assert_eq!(review(&list), expected, "{states:?} {state}");
            list.pop();
        }
    }
    // Whoever cannot be told may be the one who counts.
    for state in ["APPROVED", "CHANGES_REQUESTED", "DISMISSED"] {
        let nobody = review_of(9, json!(null), state);
        assert_eq!(review(&[of(1, "APPROVED"), nobody]), Unknown, "{state}");
    }
    // One that is not sent yet has no time.
    let draft = changed(of(9, "PENDING"), "submitted_at", json!(null));
    assert_eq!(review(&[of(1, "APPROVED"), draft]), Passed);
    // Pushed to since: the approval is of another commit, or was given anew.
    let old = changed(of(1, "APPROVED"), "commit_id", json!(OTHER));
    assert_eq!(review(std::slice::from_ref(&old)), Unknown);
    assert_eq!(review(&[old, of(2, "APPROVED")]), Passed);
    let old = changed(of(2, "APPROVED"), "commit_id", json!(OTHER));
    assert_eq!(review(&[of(1, "APPROVED"), old]), Unknown);
    // What was asked for stays asked for after a push.
    let old = changed(of(1, "CHANGES_REQUESTED"), "commit_id", json!(OTHER));
    assert_eq!(review(&[old]), Failed);
    // Within one second there is no telling which came last.
    for other in ["CHANGES_REQUESTED", "DISMISSED"] {
        let second = changed(of(1, other), "id", json!(1));
        for list in [
            [of(1, "APPROVED"), second.clone()],
            [second.clone(), of(1, "APPROVED")],
        ] {
            assert_ne!(review(&list), Passed, "{other}");
        }
    }
}

/// All statuses have to pass, but one approval is enough.
#[test]
fn s_p3_01_12_more_than_one_source() {
    let second = |state: &str| {
        let one = status_of(2, bot(), state);
        changed(one, "context", json!("acceptance/ui"))
    };
    let read = |states: &[Value]| {
        let mut sources = sources();
        sources.acceptance.push(RequiredStatus {
            context: "acceptance/ui".into(),
            bot: BOT,
        });
        let site = Site::ready().with(STATUSES, and_confirmed(states));
        site.read(sources).acceptance.state
    };
    let first = |state: &str| status_of(1, bot(), state);
    assert_eq!(read(&[first("success")]), Unknown);
    for (one, two, all) in [
        ("success", "success", Passed),
        ("success", "pending", Pending),
        ("success", "failure", Failed),
        ("pending", "failure", Failed),
        ("pending", "x", Unknown),
    ] {
        assert_eq!(read(&[first(one), second(two)]), all, "{one} {two}");
        assert_eq!(read(&[first(two), second(one)]), all, "{two} {one}");
    }

    let read = |reviews: &[Value]| {
        let mut sources = sources();
        sources.reviewers.push(STRANGER);
        let site = Site::ready().with(REVIEWS, json!(reviews));
        site.read(sources).review.state
    };
    let one = review_of(1, owner(), "APPROVED");
    let other = |state| review_of(2, stranger(), state);
    assert_eq!(read(std::slice::from_ref(&one)), Passed);
    assert_eq!(read(&[other("APPROVED")]), Passed);
    assert_eq!(read(&[one.clone(), other("DISMISSED")]), Passed);
    assert_eq!(read(&[one, other("CHANGES_REQUESTED")]), Failed);
}

/// Not finished is no refusal: the whole request waits.
#[test]
fn s_p3_01_6_pending_source_waits() {
    let blocked = || Site::ready().change(PULL, |p| p["mergeable_state"] = json!("blocked"));
    let accepting = blocked().with(STATUSES, and_confirmed(&[status_of(1, bot(), "pending")]));
    let scanning = blocked()
        .change(RUNS, |r| {
            r["workflow_runs"][1]["status"] = json!("in_progress")
        })
        .with(SCAN_JOBS, jobs(12, HEAD, "scan", "queued", json!(null)));
    for site in [accepting, scanning] {
        let status = site.read(sources());
        let gates = [&status.security, &status.acceptance];
        assert!(gates.iter().any(|gate| gate.state == Pending));
        let waits = decided(status);
        let waits_only = matches!(waits, Authorization::Refused(Refusal::Wait(_)));
        assert!(waits_only, "{waits:?}");
    }
    // Held back for another reason than something that still goes on.
    let status = blocked().read(sources());
    assert_eq!(status.protection.state, Failed);
}

// --- What the verification App has to confirm ----------------------------------------------

/// All is in order, and these are the statuses beside the one for the acceptance.
fn confirmed_by(statuses: &[Value]) -> Site {
    let accepted = [status_of(1, bot(), "success")];
    Site::ready().with(STATUSES, json!([&accepted, statuses].concat()))
}

/// What `ci` comes to with these statuses, while nothing else changes.
fn ci_with(statuses: &[Value]) -> GateState {
    let others = [scan_confirmed(OF_SCAN)];
    confirmed_by(&[&others, statuses].concat()).gate(CI_GATE)
}

fn is_refused(status: PlatformStatus) -> bool {
    matches!(decided(status), Authorization::Refused(_))
}

/// The run and its job, as they are when it is run again.
fn run_again(site: Site, attempt: u64, status: &str, conclusion: &Value) -> Site {
    site.change(RUNS, |r| {
        let run = &mut r["workflow_runs"][0];
        run["run_attempt"] = json!(attempt);
        run["run_started_at"] = json!(time(30));
        run["status"] = json!(status);
    })
    .change(CI_JOBS, |j| {
        let job = &mut j["jobs"][0];
        job["run_attempt"] = json!(attempt);
        job["status"] = json!(status);
        job["conclusion"] = conclusion.clone();
    })
}

/// The texts that the tool of the verifier has to write in the same way.
fn samples() -> Value {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/samples/confirmations.json");
    serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap()
}

/// What `ci` comes to if each of these runs, with its attempt, has one of its checks, and
/// this is the text of the confirmation.
fn ci_of(number: u64, base: &str, of: &[(u64, u64)], text: &Value) -> GateState {
    let workflow = |id: u64| format!(".github/workflows/{id}.yml");
    let list: Vec<Value> = of
        .iter()
        .map(|(id, attempt)| {
            let run = run(*id, &workflow(*id), "pull_request", HEAD);
            changed(run, "run_attempt", json!(attempt))
        })
        .collect();
    let confirmation = changed(ci_confirmed(""), "description", text.clone());
    let mut site = Site::ready().with(RUNS, runs(&list)).with(
        STATUSES,
        json!([status_of(1, bot(), "success"), confirmation]),
    );
    for (id, attempt) in of {
        let mut jobs = jobs(*id, HEAD, "tests", "completed", json!("success"));
        jobs["jobs"][0]["run_attempt"] = json!(attempt);
        let path = format!("actions/runs/{id}/jobs?filter=latest&per_page=100&page=1");
        site = site.with(&path, jobs);
    }
    let mut pull = site.answers.remove(PULL).unwrap();
    pull["number"] = json!(number);
    pull["base"]["ref"] = json!(base);
    let mut request = qualified_merge_snapshot().request;
    request.pr_number = Some(number);
    request.target = base.into();
    let mut sources = sources();
    // In another order than the numbers of the runs.
    let checks = of
        .iter()
        .rev()
        .flat_map(|(id, _)| check(&workflow(*id), "tests"));
    sources.ci = checks.collect();
    let status = site
        .with(&format!("pulls/{number}"), pull)
        .read_for(&request, sources);
    status.ci.state
}

#[test]
fn s_p3_01_21_confirmed_checks_pass() {
    let status = Site::ready().read(sources());
    for gate in [&status.ci, &status.security] {
        assert_eq!((gate.state, gate.head_sha.as_deref()), (Passed, Some(HEAD)));
    }
    assert!(!is_refused(status));

    // Two checks of one workflow, and one of another: each run is named once.
    let extra = ".github/workflows/extra.yml";
    let mut more = sources();
    more.ci = [check(extra, "lint"), check(CI, "tests"), check(CI, "docs")].concat();
    let site = |text: &str| {
        let list = [
            run(9, extra, "pull_request", HEAD),
            run(11, CI, "pull_request", HEAD),
            run(12, SCAN, "pull_request", HEAD),
        ];
        let jobs_of_9 = CI_JOBS.replace("11", "9");
        confirmed_by(&[ci_confirmed(text), scan_confirmed(OF_SCAN)])
            .with(RUNS, runs(&list))
            .with(
                &jobs_of_9,
                jobs(9, HEAD, "lint", "completed", json!("success")),
            )
            .change(CI_JOBS, |j| {
                let docs = changed(j["jobs"][0].clone(), "name", json!("docs"));
                j["jobs"]
                    .as_array_mut()
                    .unwrap()
                    .push(changed(docs, "id", json!(1)));
                j["total_count"] = json!(2);
            })
            .read(more.clone())
    };
    let status = site("v1 pr=7 base=develop runs=9.1,11.1");
    assert_eq!((status.ci.state, status.security.state), (Passed, Passed));
    for text in [
        "v1 pr=7 base=develop runs=11.1",
        "v1 pr=7 base=develop runs=9.1",
        "v1 pr=7 base=develop runs=11.1,9.1",
        "v1 pr=7 base=develop runs=9.1,11.1,11.1",
        "v1 pr=7 base=develop runs=9.1,11.1,12.1",
    ] {
        assert_eq!(site(text).ci.state, Unknown, "{text}");
    }
}

#[test]
fn s_p3_01_22_unconfirmed_is_not_passed() {
    assert_eq!(ci_with(&[ci_confirmed(OF_CI)]), Passed);
    assert_eq!(ci_with(&[]), Unknown);
    let pending = confirmation(20, CI_CONFIRMED, "pending", OF_CI);
    assert_eq!(ci_with(std::slice::from_ref(&pending)), Pending);
    // As long as the App has not come to a result, the request waits.
    let blocked = |p: &mut Value| p["mergeable_state"] = json!("blocked");
    let waiting = confirmed_by(&[pending.clone(), scan_confirmed(OF_SCAN)]).change(PULL, blocked);
    let waits = decided(waiting.read(sources()));
    let waits_only = matches!(waits, Authorization::Refused(Refusal::Wait(_)));
    assert!(waits_only, "{waits:?}");

    let unread = [
        Site::ready().without(STATUSES),
        // A full page without the next one.
        Site::ready().change(STATUSES, |list| {
            let list = list.as_array_mut().unwrap();
            let other = changed(status_of(0, stranger(), "success"), "context", json!("x"));
            list.extend((list.len()..100).map(|id| changed(other.clone(), "id", json!(id))));
        }),
        confirmed_by(&[scan_confirmed(OF_SCAN)]),
        confirmed_by(&[pending, scan_confirmed(OF_SCAN)]),
    ];
    for site in unread {
        let status = site.read(sources());
        assert_ne!(status.ci.state, Passed);
        assert!(is_refused(status));
    }

    // Nobody said who has to confirm it, whatever is written.
    let mut without = sources();
    without.ci_confirmation = None;
    let status = Site::ready().read(without);
    assert_eq!((status.ci.state, status.security.state), (Unknown, Passed));
    assert!(is_refused(status));
    let mut without = sources();
    without.security_confirmation = None;
    let status = Site::ready().read(without);
    assert_eq!((status.ci.state, status.security.state), (Passed, Unknown));
    // The acceptance is read even if nothing is to be confirmed, and the other way round.
    let mut without = sources();
    (without.ci_confirmation, without.security_confirmation) = (None, None);
    let status = Site::ready().read(without);
    let found = (status.ci.state, status.acceptance.state);
    assert_eq!(found, (Unknown, Passed));
    let mut without = sources();
    without.acceptance.clear();
    let status = Site::ready().read(without);
    assert_eq!(
        (status.ci.state, status.acceptance.state),
        (Passed, Unknown)
    );
}

#[test]
fn s_p3_01_23_confirmation_source_checked() {
    let one = || ci_confirmed(OF_CI);
    let elsewhere = |repository: &str, commit: &str| {
        json!(format!(
            "https://api.github.com/repos/{repository}/statuses/{commit}"
        ))
    };
    for (key, value) in [
        ("creator", stranger()),
        ("creator", owner()),
        ("creator", account(STRANGER, "verifier[bot]", "Bot")),
        ("creator", account(BOT, "verifier[bot]", "User")),
        ("creator", json!(null)),
        ("creator", json!({ "id": BOT, "login": "verifier[bot]" })),
        (
            "creator",
            json!({ "type": "Bot", "login": "verifier[bot]" }),
        ),
        // Whoever asks for the merge.
        ("creator", account(BOT, "Agent-X", "Bot")),
        ("context", json!("Confirmed/ci")),
        ("context", json!("confirmed/ci ")),
        ("context", json!("tests")),
    ] {
        let found = ci_with(&[changed(one(), key, value.clone())]);
        assert_eq!(found, Unknown, "{key} = {value}");
    }
    // One of another commit in the list of this one: then it is not that list.
    for url in [
        elsewhere("example/repo", OTHER),
        elsewhere("example/x", HEAD),
    ] {
        let list = [changed(one(), "url", url.clone()), scan_confirmed(OF_SCAN)];
        let status = confirmed_by(&list).read(sources());
        assert_eq!(status.ci.state, Unknown, "{url}");
    }
    // Whoever made the pull request, or if that is not known.
    for user in [bot(), json!(null)] {
        let site = Site::ready().change(PULL, |pull| pull["user"] = user.clone());
        let status = site.read(sources());
        let found = (status.ci.state, status.security.state);
        assert_eq!(found, (Unknown, Unknown), "{user}");
    }
    // Others change nothing with the same context, whenever they write it.
    let by_other = |at: u64, state: &str, text: &str| {
        let status = confirmation(at, CI_CONFIRMED, state, text);
        changed(status, "creator", stranger())
    };
    for at in [2, 30] {
        for state in ["success", "failure", "pending"] {
            for text in [OF_CI, HOSTILE] {
                let other = by_other(at, state, text);
                assert_eq!(ci_with(&[one(), other]), Passed, "{at} {state} {text}");
            }
        }
    }
    // One whose writer cannot be told may be the latest one of the App.
    let nobody = changed(by_other(30, "failure", OF_CI), "creator", json!(null));
    assert_eq!(ci_with(&[one(), nobody]), Unknown);
}

#[test]
fn s_p3_01_24_confirmation_matches_what_is_read() {
    for text in [
        "v1 pr=8 base=develop runs=11.1",
        "v1 pr=77 base=develop runs=11.1",
        "v1 pr=7 base=main runs=11.1",
        "v1 pr=7 base=develop/x runs=11.1",
        "v1 pr=7 base=develop runs=12.1",
        "v1 pr=7 base=develop runs=11.2",
        "v1 pr=7 base=develop runs=11.0",
        "v1 pr=7 base=develop runs=11.1,12.1",
        "v1 pr=7 base=develop runs=5.1,11.1",
        "v1 pr=7 base=develop runs=",
        // The number of the run in its workflow, and of the job, are other numbers.
        "v1 pr=7 base=develop runs=5.1",
        "v1 pr=7 base=develop runs=1011.1",
    ] {
        for state in ["success", "pending", "failure", "error"] {
            let one = confirmation(20, CI_CONFIRMED, state, text);
            assert_eq!(ci_with(&[one]), Unknown, "{state} {text}");
        }
    }
    let list = [
        ci_confirmed("v1 pr=8 base=develop runs=11.1"),
        scan_confirmed(OF_SCAN),
    ];
    assert!(is_refused(confirmed_by(&list).read(sources())));
    // The commit belongs to two pull requests: only the one that was confirmed last.
    let this = |at| confirmation(at, CI_CONFIRMED, "success", OF_CI);
    let other = |at| {
        let text = "v1 pr=8 base=develop runs=11.1";
        confirmation(at, CI_CONFIRMED, "success", text)
    };
    assert_eq!(ci_with(&[this(20), other(30)]), Unknown);
    assert_eq!(ci_with(&[other(20), this(30)]), Passed);
    // Nor does it help to name the branch that was asked for, or nothing.
    for text in [json!(OF_CI), json!(null)] {
        let confirmed = changed(ci_confirmed(""), "description", text.clone());
        let site = confirmed_by(&[confirmed]).change(PULL, |p| p["base"]["ref"] = json!("main"));
        assert_eq!(site.read(sources()).ci.state, Unknown, "{text}");
    }
    // It has to be what was asked for as well, and not only what the platform shows.
    let site = confirmed_by(&[ci_confirmed("v1 pr=7 base=main runs=11.1")])
        .change(PULL, |p| p["base"]["ref"] = json!("main"));
    assert_eq!(site.read(sources()).ci.state, Unknown);
}

#[test]
fn s_p3_01_25_confirmation_ends_with_a_new_run() {
    let ci = |site: Site| site.gate(CI_GATE);
    let confirm_too = |site: Site, text: &str| {
        let newer = confirmation(40, CI_CONFIRMED, "success", text);
        site.change(STATUSES, |list| {
            list.as_array_mut().unwrap().push(newer.clone())
        })
    };
    let again = |status, conclusion| run_again(Site::ready(), 2, status, &conclusion);
    assert_eq!(ci(again("in_progress", json!(null))), Pending);
    assert_eq!(ci(again("completed", json!("failure"))), Failed);
    let passed_again = || again("completed", json!("success"));
    assert_eq!(ci(passed_again()), Unknown);
    let second = "v1 pr=7 base=develop runs=11.2";
    assert_eq!(ci(confirm_too(passed_again(), second)), Passed);
    // Confirming the first attempt once more does not help.
    assert_eq!(ci(confirm_too(passed_again(), OF_CI)), Unknown);

    // The same with a newer run instead of another attempt.
    let new_run = |status: &str, conclusion: Value| {
        let mut newer = run(14, CI, "pull_request", HEAD);
        newer["run_number"] = json!(6);
        newer["run_started_at"] = json!(time(30));
        newer["status"] = json!(status);
        let jobs_of_14 = CI_JOBS.replace("11", "14");
        Site::ready()
            .change(RUNS, |r| {
                r["workflow_runs"]
                    .as_array_mut()
                    .unwrap()
                    .push(newer.clone());
                r["total_count"] = json!(3);
            })
            .with(&jobs_of_14, jobs(14, HEAD, "tests", status, conclusion))
    };
    assert_eq!(ci(new_run("queued", json!(null))), Pending);
    assert_eq!(ci(new_run("completed", json!("failure"))), Failed);
    let passed_new = || new_run("completed", json!("success"));
    assert_eq!(ci(passed_new()), Unknown);
    let newer = "v1 pr=7 base=develop runs=14.1";
    assert_eq!(ci(confirm_too(passed_new(), newer)), Passed);

    // Run again between two reads: the job is of another attempt than the run.
    for attempt in [json!(2), json!(0), json!(null), json!("1")] {
        for text in [OF_CI, second] {
            let site = Site::ready().change(CI_JOBS, |j| {
                j["jobs"][0]["run_attempt"] = attempt.clone();
            });
            assert_eq!(ci(confirm_too(site, text)), Unknown, "{attempt} {text}");
        }
    }

    // One of several runs of the gate is enough for that.
    let mut both = sources();
    both.ci.extend(check(SCAN, "scan"));
    for (at, run) in ["11", "12"].into_iter().enumerate() {
        for text in ["runs=11.1,12.1", ["runs=11.2,12.1", "runs=11.1,12.2"][at]] {
            let text = format!("v1 pr=7 base=develop {text}");
            for (attempt, expected) in [(1, text.contains("11.1,12.1")), (2, false)] {
                let site = confirmed_by(&[ci_confirmed(&text)]);
                let site = site.change(&CI_JOBS.replace("11", run), |j| {
                    j["jobs"][0]["run_attempt"] = json!(attempt);
                });
                let found = site.read(both.clone()).ci.state;
                let expected = if expected { Passed } else { Unknown };
                assert_eq!(found, expected, "{run} {attempt} {text}");
            }
        }
    }

    // Or after its job was read, while the rest still is.
    let while_reading = |change: &dyn Fn(&mut Value)| {
        let mut site = Site::ready();
        let mut later = site.answers[RUNS].clone();
        change(&mut later);
        site.later.insert(RUNS.to_owned(), later);
        ci(site)
    };
    let add = |list: &mut Value, run: Value| {
        list["workflow_runs"].as_array_mut().unwrap().push(run);
        list["total_count"] = json!(3);
    };
    assert_eq!(while_reading(&|_| {}), Passed);
    for (key, value) in [
        ("run_attempt", json!(2)),
        ("status", json!("queued")),
        ("run_started_at", json!(time(30))),
        ("id", json!(15)),
    ] {
        let found = while_reading(&|r| r["workflow_runs"][0][key] = value.clone());
        assert_eq!(found, Unknown, "{key} = {value}");
    }
    assert_eq!(
        while_reading(&|r| add(r, run(14, CI, "pull_request", HEAD))),
        Unknown
    );
    // One of several runs of the gate is enough for that.
    for at in 0..2 {
        let mut both = sources();
        both.ci.extend(check(SCAN, "scan"));
        let of_both = "v1 pr=7 base=develop runs=11.1,12.1";
        let mut site = confirmed_by(&[ci_confirmed(of_both)]);
        assert_eq!(site.read(both.clone()).ci.state, Passed);
        site.asked.lock().unwrap().clear();
        let mut later = site.answers[RUNS].clone();
        later["workflow_runs"][at]["run_attempt"] = json!(2);
        site.later.insert(RUNS.to_owned(), later);
        assert_eq!(site.read(both).ci.state, Unknown, "{at}");
    }
    // Without a clear answer it is so for both gates.
    let mut site = Site::ready();
    site.later.insert(RUNS.to_owned(), json!(null));
    let status = site.read(sources());
    assert_eq!((status.ci.state, status.security.state), (Unknown, Unknown));
    // What does not belong to the gate does not matter.
    let other = || run(14, ".github/workflows/x.yml", "pull_request", HEAD);
    assert_eq!(while_reading(&|r| add(r, other())), Passed);

    // Another target branch by now, and asked for as such.
    let mut request = qualified_merge_snapshot().request;
    request.target = "main".into();
    let moved = Site::ready().change(PULL, |p| p["base"]["ref"] = json!("main"));
    let status = moved.read_for(&request, sources());
    assert_eq!((status.ci.state, status.security.state), (Unknown, Unknown));
    // Another commit by now: it has runs, but nobody confirmed anything on it.
    let of_new = |path: &str| path.replace(HEAD, OTHER);
    let pushed = Site::ready()
        .change(PULL, |p| p["head"]["sha"] = json!(OTHER))
        .with(&of_new(RUNS), runs(&[run(11, CI, "pull_request", OTHER)]))
        .with(
            CI_JOBS,
            jobs(11, OTHER, "tests", "completed", json!("success")),
        )
        .with(&of_new(STATUSES), json!([]));
    let status = pushed.read(sources());
    assert_eq!(status.head_sha.as_deref(), Some(OTHER));
    assert_eq!(status.ci.state, Unknown);
}

#[test]
fn s_p3_01_26_confirmation_never_improves() {
    let with_job = |status: &str, conclusion: Value, confirmed: &[Value]| {
        let site = confirmed_by(&[confirmed, &[scan_confirmed(OF_SCAN)]].concat());
        let site = site.with(CI_JOBS, jobs(11, HEAD, "tests", status, conclusion));
        site.gate(CI_GATE)
    };
    for (status, conclusion, expected) in [
        ("completed", json!("failure"), Failed),
        ("completed", json!("cancelled"), Failed),
        ("in_progress", json!(null), Pending),
        ("queued", json!(null), Pending),
        ("completed", json!("skipped"), Unknown),
        ("unheard-of", json!(null), Unknown),
    ] {
        let found = |confirmed: &[Value]| with_job(status, conclusion.clone(), confirmed);
        assert_eq!(found(&[]), expected, "{status} {conclusion}");
        for state in ["success", "pending", "failure", "error", "x"] {
            for text in [OF_CI, "", OF_SCAN] {
                let one = confirmation(20, CI_CONFIRMED, state, text);
                assert_eq!(found(&[one]), expected, "{status} {conclusion} {state}");
            }
        }
    }
    // A check that passed goes by what the App says, and by the last of it.
    let says = |at, state| confirmation(at, CI_CONFIRMED, state, OF_CI);
    for (state, expected) in [
        ("success", Passed),
        ("pending", Pending),
        ("failure", Failed),
        ("error", Failed),
        ("x", Unknown),
    ] {
        assert_eq!(ci_with(&[says(20, state)]), expected, "{state}");
        assert_eq!(ci_with(&[says(20, "success"), says(30, state)]), expected);
        assert_eq!(ci_with(&[says(20, state), says(30, "success")]), Passed);
    }
    // Another run of the same workflow that still goes on is not over.
    let site = Site::ready().change(RUNS, |r| {
        let mut earlier = run(8, CI, "pull_request", HEAD);
        earlier["run_number"] = json!(4);
        earlier["run_started_at"] = json!(time(2));
        earlier["status"] = json!("in_progress");
        r["workflow_runs"].as_array_mut().unwrap().push(earlier);
        r["total_count"] = json!(3);
    });
    assert_eq!(site.gate(CI_GATE), Pending);
}

#[test]
fn s_p3_01_27_gates_confirmed_separately() {
    let found = |list: &[Value]| {
        let status = confirmed_by(list).read(sources());
        let found = (status.ci.state, status.security.state);
        assert_eq!(is_refused(status), found != (Passed, Passed));
        found
    };
    let (ci, scan) = (ci_confirmed(OF_CI), scan_confirmed(OF_SCAN));
    assert_eq!(found(&[ci.clone(), scan.clone()]), (Passed, Passed));
    assert_eq!(found(std::slice::from_ref(&ci)), (Passed, Unknown));
    assert_eq!(found(std::slice::from_ref(&scan)), (Unknown, Passed));
    // Neither can stand in for the other one, whatever it says.
    assert_eq!(
        found(&[ci.clone(), ci_confirmed(OF_SCAN)]),
        (Unknown, Unknown)
    );
    let both = "v1 pr=7 base=develop runs=11.1,12.1";
    assert_eq!(found(&[ci_confirmed(both), scan]), (Unknown, Passed));
    // Nor can the acceptance.
    let accepted = confirmation(30, CONTEXT, "success", OF_SCAN);
    assert_eq!(found(&[ci, accepted]), (Passed, Unknown));
}

/// The checks after the merge need none, and none is looked for.
#[test]
fn s_p3_01_27_after_the_merge_nothing_is_confirmed() {
    let site = Site::merged().change(AFTER_JOBS, |j| {
        j["jobs"][0].as_object_mut().unwrap().remove("run_attempt");
    });
    assert_eq!(after(&site), Passed);
    let asked = site.asked.lock().unwrap();
    let statuses: Vec<&String> = asked.iter().filter(|p| p.contains("/statuses")).collect();
    assert_eq!(statuses, [STATUSES]);
}

#[test]
fn s_p3_01_28_confirmation_form_is_exact() {
    let samples = samples();
    let list = |key: &str| samples[key].as_array().unwrap().clone();
    for good in list("good") {
        let of: Vec<(u64, u64)> = serde_json::from_value(good["runs"].clone()).unwrap();
        let (number, base) = (good["pr"].as_u64().unwrap(), good["base"].as_str().unwrap());
        assert_eq!(ci_of(number, base, &of, &good["text"]), Passed, "{good}");
        let text = good["text"].as_str().unwrap();
        let most = samples["most_characters"].as_u64().unwrap() as usize;
        assert!(text.is_ascii() && text.len() <= most, "{good}");
        // Cut short anywhere, and with one thing more.
        for end in 0..text.len() {
            let cut = json!(text[..end]);
            assert_eq!(ci_of(number, base, &of, &cut), Unknown, "{cut}");
        }
        let longer = json!(format!("{text}1"));
        assert_eq!(ci_of(number, base, &of, &longer), Unknown, "{longer}");
    }
    let of = [(11, 1), (12, 3)];
    let right = json!("v1 pr=7 base=develop runs=11.1,12.3");
    assert_eq!(ci_of(7, "develop", &of, &right), Passed);
    let bad = list("bad");
    assert!(bad.len() > 30);
    let no_text = [
        json!(null),
        json!(7),
        json!([right]),
        json!({ "text": right }),
    ];
    for text in bad.iter().map(|bad| bad["text"].clone()).chain(no_text) {
        assert_eq!(ci_of(7, "develop", &of, &text), Unknown, "{text}");
    }
    let missing = Site::ready().change(STATUSES, |list| {
        list[1].as_object_mut().unwrap().remove("description");
    });
    assert_eq!(missing.gate(CI_GATE), Unknown);

    // Whatever is written there is not repeated.
    for state in ["success", "failure"] {
        let hostile = confirmation(20, CI_CONFIRMED, state, HOSTILE);
        let runner = Merging::new(confirmed_by(&[hostile, scan_confirmed(OF_SCAN)]));
        let mut audit = Kept::default();
        let (decision, outcome) = asked(&known(), &runner, &mut audit);
        assert!(!matches!(decision, Decision::Allowed(_)), "{decision:?}");
        assert_eq!(runner.sent(), [""; 0]);
        let shown = format!("{decision:?} {outcome:?} {:?}", audit.0);
        assert!(
            !shown.contains("APPROVED") && !shown.contains("v1 "),
            "{shown}"
        );
    }
}

// --- Answers that cannot be relied on ------------------------------------------------------

#[test]
fn s_p3_01_12_unclear_answer_is_unknown() {
    // Of an entry that says nothing about the gate itself, too.
    let other = changed(status_of(0, stranger(), "success"), "context", json!("x"));
    let said = review_of(0, stranger(), "COMMENTED");
    for (path, gate, good, beside) in [
        (STATUSES, ACCEPTANCE, status_of(1, bot(), "success"), other),
        (REVIEWS, REVIEW, review_of(1, owner(), "APPROVED"), said),
    ] {
        let found = |mut answer: Value| {
            // Whatever is in the list, both confirmations are in it as well.
            if let (STATUSES, Some(list)) = (path, answer.as_array_mut()) {
                list.extend([ci_confirmed(OF_CI), scan_confirmed(OF_SCAN)]);
            }
            Site::ready().with(path, answer).gate(gate)
        };
        assert_eq!(found(json!([good, beside])), Passed, "{path}");
        assert_eq!(Site::ready().without(path).gate(gate), Unknown);
        for answer in [
            json!({}),
            json!(null),
            json!("x"),
            json!([null]),
            json!([[]]),
        ] {
            assert_eq!(found(answer.clone()), Unknown, "{path} {answer}");
        }
        let keys: &[&str] = match path {
            STATUSES => &["id", "url", "context", "state", "created_at"],
            _ => &["id", "pull_request_url", "state"],
        };
        for key in keys {
            for value in [json!(null), json!(-1), json!({ "x": 1 }), json!([])] {
                let broken = changed(beside.clone(), key, value.clone());
                let answer = json!([good, broken]);
                assert_eq!(found(answer), Unknown, "{path} {key} = {value}");
            }
        }
        let when = match path {
            STATUSES => "created_at",
            _ => "submitted_at",
        };
        for value in [
            "",
            "2026-12-15",
            "2026-02-30T00:00:00Z",
            "2026-12-15T00:00:01+08:00",
        ] {
            let answer = json!([changed(good.clone(), when, json!(value))]);
            assert_eq!(found(answer), Unknown, "{path} {value}");
        }
        // One entry twice.
        assert_eq!(found(json!([good, good])), Unknown, "{path}");
    }
}

/// These lists do not say how long they are: they end with a page that is not full.
#[test]
fn s_p3_01_12_list_is_read_to_its_end() {
    for (path, gate) in [(STATUSES, ACCEPTANCE), (REVIEWS, REVIEW)] {
        let start = path.strip_suffix("page=1").unwrap();
        let page = |n: usize| format!("{start}page={n}");
        let entry = |id: usize| {
            let entry = match path {
                STATUSES => changed(status_of(0, stranger(), "success"), "context", json!("x")),
                _ => review_of(0, stranger(), "COMMENTED"),
            };
            changed(entry, "id", json!(id))
        };
        let decisive = |good: bool| match path {
            STATUSES => status_of(9, bot(), if good { "success" } else { "failure" }),
            _ => review_of(
                9,
                owner(),
                if good {
                    "APPROVED"
                } else {
                    "CHANGES_REQUESTED"
                },
            ),
        };
        let earlier = || match path {
            STATUSES => status_of(1, bot(), "success"),
            _ => review_of(1, owner(), "APPROVED"),
        };
        let full = |from: usize| (from..from + 100).map(entry).collect::<Vec<Value>>();
        let first = |entry: Value| {
            let mut all = full(1);
            all[0] = entry;
            if path == STATUSES {
                all[1] = ci_confirmed(OF_CI);
                all[2] = scan_confirmed(OF_SCAN);
            }
            json!(all)
        };
        // What decides is on the second page.
        let site = |second: Value| {
            Site::ready()
                .with(path, first(earlier()))
                .with(&page(2), second)
        };
        assert_eq!(site(json!([decisive(false)])).gate(gate), Failed, "{path}");
        assert_eq!(site(json!([decisive(true)])).gate(gate), Passed, "{path}");
        assert_eq!(site(json!([])).gate(gate), Passed, "{path}");
        // It cannot be read, or something came in between.
        assert_eq!(site(json!([])).without(&page(2)).gate(gate), Unknown);
        assert_eq!(site(json!([entry(5)])).gate(gate), Unknown);
        // More than a page can hold, and more pages than are read.
        let long = [full(1), vec![earlier()]].concat();
        let too_long = Site::ready().with(path, json!(long));
        assert_eq!(too_long.with(&page(2), json!([])).gate(gate), Unknown);
        for no_page in [json!({}), json!(null), json!({ "message": "x" })] {
            assert_eq!(site(no_page).gate(gate), Unknown, "{path}");
        }
        let mut endless = Site::ready().with(path, first(earlier()));
        for n in 2..=20 {
            endless = endless.with(&page(n), json!(full(n * 100)));
        }
        assert_eq!(endless.gate(gate), Unknown);
        assert!(endless.asked.lock().unwrap().len() < 25);
    }
}

/// Nothing that the author can write changes any gate.
#[test]
fn s_p3_01_5_text_is_no_evidence() {
    let none = || {
        Site::ready()
            .with(
                STATUSES,
                and_confirmed(&[status_of(1, stranger(), "success")]),
            )
            .with(REVIEWS, json!([review_of(1, stranger(), "APPROVED")]))
    };
    let text = |text: &str| {
        none().change(PULL, |pull| {
            for key in ["title", "body"] {
                pull[key] = json!(text);
            }
            pull["labels"] = json!([{ "name": text }]);
            pull["head"]["ref"] = json!(text);
        })
    };
    let expected = none().read(sources());
    for claim in ["", HOSTILE, "acceptance: success by verifier[bot] 200"] {
        assert_eq!(text(claim).read(sources()), expected);
    }
    assert!(matches!(decided(expected), Authorization::Refused(_)));
}

// --- After the merge -----------------------------------------------------------------------

fn after(site: &Site) -> GateState {
    site.read(sources()).post_merge
}

#[test]
fn s_p3_01_12_after_the_merge_only_its_commit_counts() {
    assert_eq!(after(&Site::merged()), Passed);
    let with_run = |key: &str, value: Value| {
        let one = changed(run(13, AFTER, "push", MERGED), key, value);
        after(&Site::merged().with(PUSHED, runs(&[one])))
    };
    for (key, value) in [
        ("path", json!(CI)),
        ("event", json!("pull_request")),
        ("event", json!("workflow_dispatch")),
        ("head_sha", json!(HEAD)),
        ("head_branch", json!("main")),
        ("head_branch", json!(null)),
    ] {
        assert_eq!(with_run(key, value.clone()), Unknown, "{key} = {value}");
    }
    for (status, conclusion, expected) in [
        ("completed", json!("failure"), Failed),
        ("completed", json!("skipped"), Unknown),
        ("queued", json!(null), Pending),
    ] {
        let site = Site::merged().with(AFTER_JOBS, jobs(13, MERGED, "smoke", status, conclusion));
        assert_eq!(after(&site), expected, "{status}");
    }
    let of_head = Site::merged().change(AFTER_JOBS, |j| j["jobs"][0]["head_sha"] = json!(HEAD));
    assert_eq!(after(&of_head), Unknown);
    // None has started yet, or it cannot be read.
    assert_eq!(after(&Site::merged().with(PUSHED, runs(&[]))), Unknown);
    assert_eq!(after(&Site::merged().without(PUSHED)), Unknown);
    assert_eq!(after(&Site::merged().without(AFTER_JOBS)), Unknown);
    // Not what was asked to be merged.
    let elsewhere = Site::merged().change(PULL, |p| p["base"]["ref"] = json!("main"));
    assert_eq!(after(&elsewhere), Unknown);
    // The commit is only a trial before the merge.
    let open = Site::merged().change(PULL, |p| p["merged"] = json!(false));
    assert_eq!(after(&open), Unknown);
}

/// Keeps every event that a real store would accept.
#[derive(Default)]
struct Kept(Vec<AuditEvent>);

impl AuditStorePort for Kept {
    fn next_decision_id(&mut self) -> Result<String, PortError> {
        Ok(format!("decision-{}", self.0.len() + 1))
    }

    fn append(&mut self, event: &AuditEvent) -> Result<(), PortError> {
        assert_eq!(event.validate(), Ok(()));
        self.0.push(event.clone());
        Ok(())
    }
}

/// What becomes of a merge that was sent, each time it is looked at.
fn reconciled(sites: &[Site]) -> Vec<ExecutorOutcome> {
    let sample = qualified_merge_snapshot();
    let mut registry = InMemoryRegistry::new(Arc::new(identity()));
    let grant = sample.grant.unwrap();
    let version = grant.version;
    registry.register_verified(grant).unwrap();
    let policy = FakePolicy::new("", "");
    policy.set_answer(Ok(sample.policy.unwrap()));
    let secrets = FakeSecretSource::with_secret("github_pat_FAKE_TEST");
    let now = sample.now.unwrap();
    let mut store = InMemoryIdempotencyStore::default();
    let key = OperationKey::for_request(&sample.request);
    assert_eq!(store.reserve(&key, version, &now), Ok(None));
    let mut audit = Kept::default();
    let look = |site: &Site| {
        let mut ports = ReconcilePorts {
            evidence: EvaluatePorts {
                registry: &registry,
                identity: &identity(),
                certification: &FakeCertification::new(sample.certification.unwrap()),
                clock: &FixedClock::new(now.clone()),
                policy: &policy,
                platform: &GitHubStatus::new(site, &secrets, sources()),
                audit: &mut audit,
            },
            idempotency: &mut store,
        };
        reconcile(&mut ports, &sample.request).unwrap()
    };
    sites.iter().map(look).collect()
}

/// Nothing is settled before the checks after the merge are over.
#[test]
fn s_p3_03_11_merged_and_checked_is_complete() {
    use ExecutorOutcome::*;
    let going = || {
        Site::merged()
            .change(PUSHED, |r| {
                r["workflow_runs"][0]["status"] = json!("in_progress")
            })
            .with(
                AFTER_JOBS,
                jobs(13, MERGED, "smoke", "in_progress", json!(null)),
            )
    };
    let not_started = || Site::merged().with(PUSHED, runs(&[]));
    let found = reconciled(&[
        Site::ready(),
        not_started(),
        going(),
        Site::merged(),
        Site::merged(),
    ]);
    let waits = Reconcile;
    let expected = [waits, waits, waits, CompleteAndTrigger, NoDuplicateEffect];
    assert_eq!(found, expected);
    let failed = Site::merged().with(
        AFTER_JOBS,
        jobs(13, MERGED, "smoke", "completed", json!("failure")),
    );
    assert_eq!(
        reconciled(&[going(), failed])[1],
        BlockDownstreamAndEscalate
    );
}

// --- Reading and merging together ----------------------------------------------------------

const SECRET: &str = "github_pat_FAKE_TEST";

/// Answers as `before` until a merge is sent, and as `after` from then on.
struct Merging {
    before: Site,
    after: Site,
    answer: CommandAnswer,
    sent: Mutex<Vec<String>>,
}

impl Merging {
    fn new(before: Site) -> Self {
        Self {
            before,
            after: Site::merged(),
            answer: ended(0, ""),
            sent: Mutex::default(),
        }
    }

    fn sent(&self) -> Vec<String> {
        self.sent.lock().unwrap().clone()
    }
}

fn ended(exit_code: i32, stderr: &str) -> CommandAnswer {
    Ok(CommandOutput {
        exit_code: Some(exit_code),
        stdout: SECRET.into(),
        stderr: stderr.into(),
    })
}

impl CommandRunner for Merging {
    fn run(&self, program: &str, args: &[&str], secret: Option<&Secret>) -> CommandAnswer {
        if args[0] == "api" {
            let is_sent = !self.sent().is_empty();
            let site = if is_sent { &self.after } else { &self.before };
            return site.run(program, args, secret);
        }
        self.sent.lock().unwrap().push(args.join(" "));
        self.answer.clone()
    }
}

/// What is known without the platform.
fn known() -> RequestSnapshot {
    qualified_merge_snapshot()
}

fn identity() -> MockIdentity {
    MockIdentity::default()
        .with_issuer("owner")
        .with_approval("owner", "approval-1")
}

fn with_ports<T>(
    known: &RequestSnapshot,
    runner: &Merging,
    audit: &mut dyn AuditStorePort,
    act: impl FnOnce(ExecutePorts<'_>) -> T,
) -> T {
    let mut registry = InMemoryRegistry::new(Arc::new(identity()));
    if let Some(grant) = known.grant.clone() {
        registry.register_verified(grant).unwrap();
    }
    let mut store = InMemoryIdempotencyStore::default();
    with_kept(known, runner, audit, (&registry, &mut store), act)
}

/// With grants and records that are there before and afterwards.
fn with_kept<T>(
    known: &RequestSnapshot,
    runner: &dyn CommandRunner,
    audit: &mut dyn AuditStorePort,
    (registry, idempotency): (&dyn RegistryPort, &mut dyn IdempotencyStorePort),
    act: impl FnOnce(ExecutePorts<'_>) -> T,
) -> T {
    let policy = FakePolicy::new("", "");
    policy.set_answer(Ok(known.policy.clone().unwrap()));
    let secrets = FakeSecretSource::with_secret(SECRET);
    act(ExecutePorts {
        evidence: EvaluatePorts {
            registry,
            identity: &identity(),
            certification: &FakeCertification::new(known.certification.unwrap()),
            clock: &FixedClock::new(known.now.clone().unwrap()),
            policy: &policy,
            platform: &GitHubStatus::new(runner, &secrets, sources()),
            audit,
        },
        idempotency,
        merge: &mut GitHubMergeExecutor::new(runner, &secrets),
        publish: None,
    })
}

type Outcome = Result<ExecutorOutcome, Refusal>;

/// Evaluated, and then executed with that decision.
fn asked(
    known: &RequestSnapshot,
    runner: &Merging,
    audit: &mut dyn AuditStorePort,
) -> (Decision, Outcome) {
    with_ports(known, runner, audit, |mut ports| {
        let decision = evaluate(&mut ports.evidence, &known.request);
        let outcome = execute(&mut ports, &known.request, &decision);
        (decision, outcome)
    })
}

fn made_up() -> Decision {
    Decision::Allowed(Rationale {
        reason: "says who".into(),
        evidence_refs: vec!["nothing".into()],
    })
}

/// Executed with a decision that nobody made.
fn insisted(known: &RequestSnapshot, runner: &Merging) -> Outcome {
    let mut audit = Kept::default();
    let outcome = with_ports(known, runner, &mut audit, |mut ports| {
        execute(&mut ports, &known.request, &made_up())
    });
    let is_allowed = |e: &AuditEvent| matches!(e.decision, Decision::Allowed(_));
    assert!(outcome.is_ok() || !audit.0.iter().any(is_allowed));
    outcome
}

/// A pull request that changes this one file.
fn changing(path: &str) -> Site {
    let address = format!("https://api.github.com/repos/example/repo/contents/{path}?ref={HEAD}");
    let of = |commit: &str| format!("git/trees/{commit}?recursive=1");
    let renamed = |tree: &mut Value| tree["tree"][0]["path"] = json!(path);
    Site::ready()
        .change("pulls/7/files?per_page=100&page=1", |files| {
            files[0]["filename"] = json!(path);
            files[0]["contents_url"] = json!(address);
        })
        .change(&of(BASE), renamed)
        .change(&of(HEAD), renamed)
}

#[test]
fn s_p3_03_4_protected_path_not_called() {
    // Of files in the product folders, one merge is sent.
    let runner = Merging::new(changing("apps/shop/x"));
    let (decision, outcome) = asked(&known(), &runner, &mut Kept::default());
    assert!(matches!(decision, Decision::Allowed(_)), "{decision:?}");
    assert_eq!(outcome, Ok(ExecutorOutcome::CompleteAndTrigger));
    let expected =
        format!("pr merge 7 --repo github.com/example/repo --squash --match-head-commit {HEAD}");
    assert_eq!(runner.sent(), [expected]);

    let mut listed = known();
    let list = &mut listed.policy.as_mut().unwrap().protected_paths;
    list.push("apps/shop/".into());
    let mut no_grant = known();
    no_grant.grant = None;
    for (path, known) in [
        (".github/workflows/ci.yml", known()),
        ("CODEOWNERS", known()),
        ("apps/sgenaxis-desktop/crates/authority/src/lib.rs", known()),
        // Only the configured list has it.
        ("apps/shop/x", listed),
        (".github/workflows/ci.yml", no_grant),
    ] {
        let runner = Merging::new(changing(path));
        let mut audit = Kept::default();
        let (decision, outcome) = asked(&known, &runner, &mut audit);
        let Decision::Denied(why) = &decision else {
            panic!("{path}: {decision:?}");
        };
        assert!(why.reason.contains("protected path"), "{path}: {why:?}");
        assert!(matches!(outcome, Err(Refusal::Denied(_))), "{path}");
        assert!(matches!(insisted(&known, &runner), Err(Refusal::Denied(_))));
        assert_eq!(runner.sent(), [""; 0], "{path}");
        assert_eq!(audit.0.len(), 1, "{path}");
    }
}

/// Whichever condition is not met, the merge command is not sent, not even if told to.
#[test]
fn s_p3_03_4_nothing_is_sent_unless_all_is_met() {
    let ready = |change: &dyn Fn(&mut Value)| Site::ready().change(PULL, change);
    let failed = || json!("failure");
    let trees = format!("git/trees/{HEAD}?recursive=1");
    let sites = [
        ready(&|p| p["head"]["sha"] = json!(OTHER)),
        ready(&|p| p["base"]["ref"] = json!("main")),
        ready(&|p| p["state"] = json!("closed")),
        ready(&|p| p["draft"] = json!(true)),
        ready(&|p| p["mergeable"] = json!(false)),
        ready(&|p| p["mergeable"] = json!(null)),
        ready(&|p| p["mergeable_state"] = json!("blocked")),
        ready(&|p| p["mergeable_state"] = json!("behind")),
        Site::ready().without(PULL),
        Site::ready().without(CI_JOBS),
        Site::ready().without(STATUSES),
        Site::ready().without(REVIEWS),
        Site::ready().without("pulls/7/files?per_page=100&page=1"),
        Site::ready().without(&trees),
        Site::ready().change(&trees, |t| t["tree"][0]["mode"] = json!("100755")),
        Site::ready().with(CI_JOBS, jobs(11, HEAD, "tests", "completed", failed())),
        Site::ready().with(CI_JOBS, jobs(11, HEAD, "tests", "queued", json!(null))),
        Site::ready().with(SCAN_JOBS, jobs(12, HEAD, "scan", "completed", failed())),
        Site::ready().with(STATUSES, and_confirmed(&[status_of(1, bot(), "failure")])),
        Site::ready().with(REVIEWS, json!([])),
        Site::ready().with("rules/branches/develop?per_page=100", json!([])),
        // It is merged already.
        Site::merged(),
    ];
    let mut cases: Vec<(RequestSnapshot, Site)> = sites.map(|site| (known(), site)).into();
    let changes: [&dyn Fn(&mut RequestSnapshot); 9] = [
        &|k| k.grant = None,
        &|k| k.grant.as_mut().unwrap().target = "main".into(),
        &|k| k.grant.as_mut().unwrap().expires_at = "2026-12-02T00:00:00Z".into(),
        &|k| k.policy.as_mut().unwrap().dispatch_enabled = false,
        &|k| k.policy.as_mut().unwrap().budget_available = false,
        &|k| k.policy.as_mut().unwrap().protected_paths.clear(),
        &|k| k.request.subject = "agent-y".into(),
        &|k| k.request.head_sha = None,
        &|k| k.request.pr_number = Some(8),
    ];
    for change in changes {
        let mut known = known();
        change(&mut known);
        cases.push((known, Site::ready()));
    }
    for (at, (known, site)) in cases.into_iter().enumerate() {
        let runner = Merging::new(site);
        let (decision, outcome) = asked(&known, &runner, &mut Kept::default());
        assert!(!matches!(decision, Decision::Allowed(_)), "case {at}");
        let is_done = |o: &Outcome| *o == Ok(ExecutorOutcome::CompleteAndTrigger);
        assert!(!is_done(&outcome), "case {at}");
        assert!(!is_done(&insisted(&known, &runner)), "case {at}");
        assert_eq!(runner.sent(), [""; 0], "case {at}");
    }
}

/// A path of its own under the target directory, with nothing there.
fn no_file(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("github_evidence");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("{name}.jsonl"));
    if file.exists() {
        std::fs::remove_file(&file).unwrap();
    }
    file
}

/// The audit file after a merge that worked, was refused, and ended unclearly.
#[test]
fn s_p3_03_7_no_secret_in_audit() {
    let refused =
        "GraphQL: Repository rule violations found\n\ngithub_pat_FAKE_TEST\n (mergePullRequest)";
    let id = format!("github-merge-{MERGED}");
    for (name, answer, after, expected, written_id) in [
        (
            "merged",
            ended(0, SECRET),
            Site::merged(),
            "ALLOWED",
            json!(id),
        ),
        (
            "refused",
            ended(1, refused),
            Site::ready(),
            "BLOCKED",
            json!(null),
        ),
        (
            "unclear",
            ended(1, SECRET),
            Site::ready(),
            "RECONCILE",
            json!(null),
        ),
        (
            "no_answer",
            Err(PortError::Unavailable(SECRET.into())),
            Site::ready(),
            "RECONCILE",
            json!(null),
        ),
    ] {
        let file = no_file(name);
        let mut runner = Merging::new(Site::ready());
        (runner.answer, runner.after) = (answer, after);
        let mut store = FileAuditStore::open(&file).unwrap();
        let (decision, outcome) = asked(&known(), &runner, &mut store);
        drop(store);
        assert_eq!(runner.sent().len(), 1, "{name}");

        let text = std::fs::read_to_string(&file).unwrap();
        let shown = format!("{text} {decision:?} {outcome:?}");
        for word in ["FAKE", "github_pat", "approval-1", "Bearer", "token"] {
            assert!(!shown.contains(word), "{name}: {word} in {shown}");
        }
        let lines: Vec<Value> = text
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let last = lines.last().unwrap();
        assert_eq!(last["decision"], expected, "{name}: {text}");
        assert_eq!(last["external_operation_id"], written_id, "{name}");
        // Evaluated, allowed to be sent, and what came of it.
        assert_eq!(lines.len(), 3, "{name}: {text}");
    }
}

// --- After it was sent, and after a restart ------------------------------------------------

use ExecutorOutcome::{
    BlockDownstreamAndEscalate, CompleteAndTrigger, NoDuplicateEffect, Reconcile,
};

const NOW: &str = "2026-12-15T00:00:00Z";

/// What is left when a process ends: the platform, the grants, and the records in a file.
struct World {
    merging: Merging,
    registry: Mutex<InMemoryRegistry>,
    records: PathBuf,
}

/// The registry, locked for one call at a time.
struct Grants<'a>(&'a Mutex<InMemoryRegistry>);

impl RegistryPort for Grants<'_> {
    fn grant(&self, request: &AuthorityRequest) -> Result<Option<Grant>, PortError> {
        self.0.lock().unwrap().grant(request)
    }
    fn register_verified(&mut self, _: Grant) -> Result<(), PortError> {
        unreachable!("the engine issues no grant")
    }
    fn revoke(&mut self, _: &str) -> Result<(), PortError> {
        unreachable!("the engine revokes no grant")
    }
}

/// One process: it starts, does one thing, and ends.
struct Run<'a> {
    world: &'a World,
    now: &'a str,
    /// Called once the platform has done what it was asked for: with how many commands there
    /// were before, and whether this one is the merge. `false`: its answer never arrives.
    answers: &'a dyn Fn(usize, bool) -> bool,
    commands: AtomicUsize,
}

impl CommandRunner for Run<'_> {
    fn run(&self, program: &str, args: &[&str], secret: Option<&Secret>) -> CommandAnswer {
        let answer = self.world.merging.run(program, args, secret);
        let before = self.commands.fetch_add(1, Ordering::SeqCst);
        if (self.answers)(before, args[0] != "api") {
            answer
        } else {
            Err(PortError::Unavailable("timed out".into()))
        }
    }
}

impl Run<'_> {
    fn with<T>(&self, act: impl FnOnce(ExecutePorts<'_>, &AuthorityRequest) -> T) -> (T, Kept) {
        let mut known = known();
        known.now = Some(self.now.into());
        let mut audit = Kept::default();
        let mut store = FileIdempotencyStore::open(&self.world.records).unwrap();
        let grants = Grants(&self.world.registry);
        let result = with_kept(&known, self, &mut audit, (&grants, &mut store), |ports| {
            act(ports, &known.request)
        });
        (result, audit)
    }

    fn execute(&self) -> (Outcome, Kept) {
        self.with(|mut ports, request| execute(&mut ports, request, &made_up()))
    }

    fn reconcile(&self) -> (Outcome, Kept) {
        self.with(|ports, request| {
            let (evidence, idempotency) = (ports.evidence, ports.idempotency);
            let ports = &mut ReconcilePorts {
                evidence,
                idempotency,
            };
            reconcile(ports, request)
        })
    }
}

impl World {
    /// `after` is what the platform shows once the merge was sent.
    fn new(name: &str, answer: CommandAnswer, after: Site) -> World {
        let mut merging = Merging::new(Site::ready());
        (merging.answer, merging.after) = (answer, after);
        let mut registry = InMemoryRegistry::new(Arc::new(identity()));
        registry.register_verified(known().grant.unwrap()).unwrap();
        let records = no_file(name);
        FileIdempotencyStore::create(&records).unwrap();
        World {
            merging,
            registry: Mutex::new(registry),
            records,
        }
    }

    fn run(&self) -> Run<'_> {
        self.run_with(&|_, _| true)
    }

    fn run_with<'a>(&'a self, answers: &'a dyn Fn(usize, bool) -> bool) -> Run<'a> {
        Run {
            world: self,
            now: NOW,
            answers,
            commands: AtomicUsize::new(0),
        }
    }

    fn revoke(&self) {
        self.registry.lock().unwrap().revoke("grant-1").unwrap();
    }

    fn sends(&self) -> usize {
        self.merging.sent().len()
    }

    fn record(&self) -> Option<OperationRecord> {
        let store = FileIdempotencyStore::open(&self.records).unwrap();
        let key = OperationKey::for_request(&known().request);
        store.state(&key).unwrap()
    }

    /// How often the pull request itself was asked for since it was sent.
    fn looks(&self) -> usize {
        let asked = self.merging.after.asked.lock().unwrap();
        asked.iter().filter(|path| *path == PULL).count()
    }

    /// Sent once, and it waits for someone to settle it: with the version and the time with
    /// which it was sent.
    fn assert_waits(&self, case: &str) {
        let expected = OperationRecord {
            grant_version: 1,
            reserved_at: NOW.into(),
            state: OperationState::InFlight,
        };
        assert_eq!(self.record(), Some(expected), "{case}");
        assert_eq!(self.sends(), 1, "{case}");
    }

    /// However often it starts anew, nothing is sent and nothing is settled.
    fn assert_stays(&self, case: &str) {
        for _ in 0..2 {
            // The record alone decides, so the platform is not even asked.
            let program = self.run();
            assert_eq!(program.execute().0, Ok(Reconcile), "{case}");
            assert_eq!(program.commands.into_inner(), 0, "{case}");

            let looks = self.looks();
            let (outcome, audit) = self.run().reconcile();
            assert_eq!(outcome, Ok(Reconcile), "{case}");
            assert!(self.looks() > looks, "{case}");
            assert_reconciles(&audit, case);
            self.assert_waits(case);
        }
    }
}

/// The last event says so, and promises neither another try nor that it is undone.
fn assert_reconciles(audit: &Kept, case: &str) {
    let last = audit.0.last().unwrap();
    let Decision::Reconcile(why) = &last.decision else {
        panic!("{case}: {last:?}");
    };
    for promise in ["undo", "undone", "roll", "revert", "retry", "again"] {
        assert!(!why.reason.contains(promise), "{case}: {why:?}");
    }
}

fn has_ref(audit: &Kept, evidence: &str) -> bool {
    let last = audit.0.last().unwrap();
    matches!(&last.decision, Decision::Reconcile(why) if why.evidence_refs.iter().any(|r| r == evidence))
}

fn no_answer() -> CommandAnswer {
    Err(PortError::Unavailable("timed out".into()))
}

/// Merged, but the checks have not started.
fn unchecked() -> Site {
    Site::merged().with(PUSHED, runs(&[]))
}

#[test]
fn s_p3_04_3_ambiguous_reconciles() {
    let cut_off = CommandOutput {
        exit_code: None,
        stdout: String::new(),
        stderr: String::new(),
    };
    let elsewhere = || Site::merged().change(PULL, |p| p["base"]["ref"] = json!("main"));
    let other_head = || Site::merged().change(PULL, |p| p["head"]["sha"] = json!(OTHER));
    let cases: [(&str, CommandAnswer, Site, &str); 8] = [
        ("cut off", Ok(cut_off), Site::ready(), "remote:not_applied"),
        (
            "error",
            ended(1, "HTTP 502"),
            Site::ready(),
            "remote:not_applied",
        ),
        (
            "error, but merged",
            ended(1, "HTTP 502"),
            Site::merged(),
            "remote:applied",
        ),
        // It ended well, and yet the platform does not show it.
        (
            "not shown",
            ended(0, ""),
            Site::ready(),
            "remote:not_applied",
        ),
        ("unchecked", ended(0, ""), unchecked(), "remote:applied"),
        ("elsewhere", ended(0, ""), elsewhere(), "remote:unknown"),
        ("other head", ended(0, ""), other_head(), "remote:unknown"),
        (
            "unreadable",
            ended(0, ""),
            Site::merged().without(PULL),
            "missing:platform",
        ),
    ];
    for (case, answer, after, evidence) in cases {
        let mut world = World::new("ambiguous", answer, after);
        let (outcome, audit) = world.run().execute();
        assert_eq!(outcome, Ok(Reconcile), "{case}");
        // The real state was looked at before saying so.
        assert!(world.looks() > 0, "{case}");
        assert!(has_ref(&audit, evidence), "{case}: {:?}", audit.0.last());
        assert_reconciles(&audit, case);
        world.assert_waits(case);
        if case != "error, but merged" {
            world.assert_stays(case);
        }

        // Only what the platform shows settles it.
        world.merging.after = Site::merged();
        assert_eq!(world.run().reconcile().0, Ok(CompleteAndTrigger), "{case}");
        for outcome in [world.run().execute().0, world.run().reconcile().0] {
            assert_eq!(outcome, Ok(NoDuplicateEffect), "{case}");
        }
        assert_eq!(world.sends(), 1, "{case}");
    }
}

/// Others look at it, and try it as well, while it is being sent and afterwards.
#[test]
fn s_p3_04_3_others_at_the_same_time_send_nothing() {
    let mut world = World::new("others", ended(0, ""), unchecked());
    let others = |_: usize, is_merge: bool| {
        if is_merge {
            world.assert_stays("being sent");
        }
        true
    };
    let outcome = world.run_with(&others).execute().0;
    assert_eq!(outcome, Ok(Reconcile));
    world.assert_waits("sent");

    // Checked by now: one of those who look settles it, and those who try send nothing.
    world.merging.after = Site::merged();
    for _ in 0..10 {
        world.records = no_file("others");
        let mut store = FileIdempotencyStore::create(&world.records).unwrap();
        let key = OperationKey::for_request(&known().request);
        assert_eq!(store.reserve(&key, 1, NOW), Ok(None));
        let start = Barrier::new(6);
        let answers: Vec<Outcome> = std::thread::scope(|scope| {
            let (world, start) = (&world, &start);
            let act = |tries: bool| {
                move || {
                    start.wait();
                    let run = world.run();
                    let done = if tries {
                        run.execute()
                    } else {
                        run.reconcile()
                    };
                    done.0
                }
            };
            let threads: Vec<_> = (0..6).map(|n| scope.spawn(act(n % 2 == 0))).collect();
            threads.into_iter().map(|t| t.join().unwrap()).collect()
        });
        let count = |outcome| answers.iter().filter(|a| **a == Ok(outcome)).count();
        assert_eq!(count(CompleteAndTrigger), 1, "{answers:?}");
        let rest = count(Reconcile) + count(NoDuplicateEffect);
        assert_eq!(rest, 5, "{answers:?}");
        assert_eq!(world.sends(), 1);
    }
}

/// The records cannot be written, or only in part, at any moment. What was sent stays sent;
/// what is not on record as sent is not sent.
#[test]
fn s_p3_04_3_interrupted_records_send_nothing_again() {
    let commands = {
        let world = World::new("interrupted", ended(0, ""), Site::merged());
        let run = world.run();
        assert_eq!(run.execute().0, Ok(CompleteAndTrigger));
        run.commands.into_inner()
    };
    let (mut before, mut after) = (0, 0);
    for at in 0..commands {
        for is_gone in [true, false] {
            let case = format!("command {at}, gone: {is_gone}");
            let world = World::new("interrupted", ended(0, ""), Site::merged());
            let (records, aside) = (&world.records, world.records.with_extension("aside"));
            let interrupt = |now: usize, _: bool| {
                if now == at && is_gone {
                    std::fs::rename(records, &aside).unwrap();
                } else if now == at {
                    std::fs::copy(records, &aside).unwrap();
                    let text = std::fs::read_to_string(records).unwrap();
                    std::fs::write(records, text + "{\"id\":").unwrap();
                }
                true
            };
            let (outcome, _) = world.run_with(&interrupt).execute();
            if world.sends() == 0 {
                assert!(
                    matches!(outcome, Err(Refusal::Blocked(_))),
                    "{case}: {outcome:?}"
                );
                before += 1;
            } else {
                assert_eq!(outcome, Ok(Reconcile), "{case}");
                after += 1;
            }
            // With such records the engine does not even start.
            assert!(FileIdempotencyStore::open(records).is_err(), "{case}");

            // A person has put them right.
            std::fs::rename(&aside, records).unwrap();
            if world.sends() == 0 {
                assert_eq!(world.record(), None, "{case}");
                continue;
            }
            world.assert_waits(&case);
            assert_eq!(world.run().execute().0, Ok(Reconcile), "{case}");
            assert_eq!(world.run().reconcile().0, Ok(CompleteAndTrigger), "{case}");
            assert_eq!(world.sends(), 1, "{case}");
        }
    }
    assert!(before > 0 && after > 0, "{before} {after}");
}

/// After a restart it is earlier than when it was sent, or there is no time at all. The
/// record keeps its time, and nothing is sent.
#[test]
fn s_p3_04_3_clock_going_back_sends_nothing() {
    for now in [
        "2026-12-14T23:59:59Z",
        // Before the grant was valid.
        "2026-11-30T00:00:00Z",
        "1970-01-01T00:00:00Z",
        "",
        "yesterday",
    ] {
        let mut world = World::new("clock", no_answer(), Site::ready());
        assert_eq!(world.run().execute().0, Ok(Reconcile));
        let run = || Run { now, ..world.run() };
        for _ in 0..2 {
            assert_eq!(run().execute().0, Ok(Reconcile), "{now}");
            assert_eq!(run().reconcile().0, Ok(Reconcile), "{now}");
            world.assert_waits(now);
        }
        // Without a real time there is no result either.
        world.merging.after = Site::merged();
        let is_real = now.starts_with("2026");
        let expected = if is_real {
            CompleteAndTrigger
        } else {
            Reconcile
        };
        let run = Run { now, ..world.run() };
        assert_eq!(run.reconcile().0, Ok(expected), "{now}");
        assert_eq!(world.sends(), 1, "{now}");
    }
}

/// Whether the answer arrives or not: once the grant is revoked, nothing settles it, even
/// though the platform shows it merged and checked.
#[test]
fn s_p3_04_5_revoke_after_dispatch_reconciles() {
    for (case, answer) in [("answered", ended(0, "")), ("no answer", no_answer())] {
        let world = World::new("revoked", answer, Site::merged());
        let revoke = |_: usize, is_merge: bool| {
            if is_merge {
                world.revoke();
            }
            true
        };
        let (outcome, audit) = world.run_with(&revoke).execute();
        assert_eq!(outcome, Ok(Reconcile), "{case}");
        assert!(world.looks() > 0, "{case}");
        assert!(has_ref(&audit, "remote:applied"), "{case}");
        assert_reconciles(&audit, case);
        world.assert_waits(case);
        world.assert_stays(case);

        // A new grant is not the one with which it was sent.
        let mut anew = known().grant.unwrap();
        anew.version = 2;
        let mut registry = world.registry.lock().unwrap();
        registry.register_verified(anew).unwrap();
        drop(registry);
        world.assert_stays(case);
    }
}

/// Revoked only after a restart, or while the platform is being asked.
#[test]
fn s_p3_04_5_revoke_after_restart_reconciles() {
    let world = World::new("revoked_later", no_answer(), Site::merged());
    assert_eq!(world.run().execute().0, Ok(Reconcile));
    world.revoke();
    world.assert_stays("revoked later");
    // Before it is sent, it stops the merge.
    let world = World::new("revoked_before", ended(0, ""), Site::merged());
    world.revoke();
    let outcome = world.run().execute().0;
    assert!(matches!(outcome, Err(Refusal::Denied(_))), "{outcome:?}");
    assert_eq!((world.sends(), world.record()), (0, None));
}

/// From one command on there is no answer any more, or only to this one, wherever that is.
#[test]
fn s_p3_04_6_timeout_reconcile_not_retry() {
    let count = |run: Run<'_>| {
        let outcome = run.execute().0;
        (outcome, run.commands.into_inner())
    };
    let world = World::new("timeout", ended(0, ""), Site::merged());
    let (outcome, commands) = count(world.run());
    assert_eq!(outcome, Ok(CompleteAndTrigger));

    let (mut before, mut after) = (0, 0);
    for at in 0..commands {
        for is_for_good in [true, false] {
            let case = format!("command {at} of {commands}, for good: {is_for_good}");
            let world = World::new("timeout", ended(0, ""), Site::merged());
            let fails = |now: usize, _: bool| now != at && !(is_for_good && now > at);
            let (outcome, asked) = count(world.run_with(&fails));
            // It asks no more often than without a time-out.
            assert!(asked <= commands, "{case}: {asked}");
            if world.sends() == 0 {
                assert!(outcome.is_err(), "{case}: {outcome:?}");
                assert_eq!(world.record(), None, "{case}");
                before += 1;
                continue;
            }
            // Behind the merge, one lost answer counts if the result depends on it.
            let sent_at = world.merging.before.asked.lock().unwrap().len();
            let later = world.merging.after.asked.lock().unwrap().clone();
            let lost = at.checked_sub(sent_at + 1).map(|i| later[i].as_str());
            let is_needed = matches!(lost, None | Some(PULL | PUSHED | AFTER_JOBS));
            if !is_for_good && !is_needed {
                assert_eq!(outcome, Ok(CompleteAndTrigger), "{case}");
                continue;
            }
            assert_eq!(outcome, Ok(Reconcile), "{case}");
            world.assert_waits(&case);
            // Asking for the state can time out as well, and that settles nothing.
            let (outcome, audit) = world.run_with(&|_, _| false).reconcile();
            assert_eq!(outcome, Ok(Reconcile), "{case}");
            assert!(has_ref(&audit, "missing:platform"), "{case}");
            world.assert_waits(&case);

            assert_eq!(world.run().execute().0, Ok(Reconcile), "{case}");
            assert_eq!(world.run().reconcile().0, Ok(CompleteAndTrigger), "{case}");
            assert_eq!(world.sends(), 1, "{case}");
            after += 1;
        }
    }
    assert!(before > 0 && after > 0, "{before} {after}");
}

/// It timed out and the platform does not show it. That says nothing for certain, so it is
/// neither sent again nor given up.
#[test]
fn s_p3_04_6_timeout_and_not_shown_stays() {
    let mut world = World::new("not_shown", no_answer(), Site::ready());
    assert_eq!(world.run().execute().0, Ok(Reconcile));
    world.assert_stays("not shown");
    // It arrives late.
    world.merging.after = unchecked();
    world.assert_stays("arrived late");
}

/// The check after the merge ended like this.
fn checked(status: &str, conclusion: Value) -> Site {
    Site::merged().with(AFTER_JOBS, jobs(13, MERGED, "smoke", status, conclusion))
}

/// It was run again, and this is how far the second attempt got.
fn checked_again(status: &str, conclusion: Value) -> Site {
    checked(status, conclusion)
        .change(PUSHED, |r| {
            let run = &mut r["workflow_runs"][0];
            run["run_attempt"] = json!(2);
            run["run_started_at"] = json!(time(9));
            run["status"] = json!(status);
        })
        .change(AFTER_JOBS, |j| j["jobs"][0]["run_attempt"] = json!(2))
}

/// Two runs for the same commit: the first one of the workflow, and the one after it.
fn checked_twice(first: (&str, Value), second: (&str, Value)) -> Site {
    let mut later = run(14, AFTER, "push", MERGED);
    later["run_number"] = json!(6);
    later["run_started_at"] = json!(time(9));
    later["status"] = json!(second.0);
    let mut earlier = run(13, AFTER, "push", MERGED);
    earlier["status"] = json!(first.0);
    let of_later = jobs(14, MERGED, "smoke", second.0, second.1);
    checked(first.0, first.1)
        .with(PUSHED, runs(&[later, earlier]))
        .with(&AFTER_JOBS.replace("13", "14"), of_later)
}

/// Settled as a failure, and nothing changes that: no restart, no later success of the
/// check, no other grant. The merge was sent once, as an ordinary one.
fn assert_blocked(world: &mut World, case: &str) {
    let record = world.record().unwrap();
    let OperationState::Completed { outcome, .. } = &record.state else {
        panic!("{case}: {record:?}");
    };
    assert_eq!(*outcome, BlockDownstreamAndEscalate, "{case}");
    world.merging.after = checked_again("completed", json!("success"));
    for _ in 0..2 {
        let (tries, looks) = (world.run(), world.run());
        for (outcome, audit) in [tries.execute(), looks.reconcile()] {
            assert_eq!(outcome, Ok(BlockDownstreamAndEscalate), "{case}");
            assert_eq!(audit.0, [], "{case}");
        }
        for program in [tries, looks] {
            assert_eq!(program.commands.into_inner(), 0, "{case}");
        }
        let mut registry = world.registry.lock().unwrap();
        let version = registry.grant(&known().request).unwrap().unwrap().version;
        let mut anew = known().grant.unwrap();
        anew.version = version + 1;
        registry.register_verified(anew).unwrap();
    }
    assert_eq!(world.record(), Some(record), "{case}");
    let sent =
        format!("pr merge 7 --repo github.com/example/repo --squash --match-head-commit {HEAD}");
    assert_eq!(world.merging.sent(), [sent], "{case}");
}

fn assert_escalates(audit: &Kept, case: &str) {
    let last = audit.0.last().unwrap();
    let Decision::Blocked(why) = &last.decision else {
        panic!("{case}: {last:?}");
    };
    let is_named = why.reason.starts_with("BLOCK_DOWNSTREAM_AND_ESCALATE");
    assert!(is_named, "{case}: {why:?}");
    let expected = ["remote:applied", "post_merge:failed"];
    assert_eq!(why.evidence_refs, expected, "{case}");
}

/// Whether it is found at once, only after a restart, or after the answer was lost.
#[test]
fn s_p3_04_4_postmerge_fail_blocks_downstream() {
    let failed = |conclusion: &str| checked("completed", json!(conclusion));
    let passed = || ("completed", json!("success"));
    let cases: [(&str, Site); 7] = [
        ("failure", failed("failure")),
        ("cancelled", failed("cancelled")),
        ("timed out", failed("timed_out")),
        ("not started", failed("startup_failure")),
        // The latest one counts, and an earlier one that passed does not.
        ("failed again", checked_again("completed", json!("failure"))),
        (
            "second run",
            checked_twice(passed(), ("completed", json!("failure"))),
        ),
        // Another run that still goes on does not make it any better.
        (
            "first run goes on",
            checked_twice(
                ("in_progress", json!(null)),
                ("completed", json!("failure")),
            ),
        ),
    ];
    for (case, site) in cases {
        let mut world = World::new("failed", ended(0, ""), site);
        let (outcome, audit) = world.run().execute();
        assert_eq!(outcome, Ok(BlockDownstreamAndEscalate), "{case}");
        assert_escalates(&audit, case);
        assert_blocked(&mut world, case);
    }
    for (case, answer) in [("answered", ended(0, "")), ("no answer", no_answer())] {
        let mut world = World::new("failed_later", answer, unchecked());
        assert_eq!(world.run().execute().0, Ok(Reconcile), "{case}");
        world.assert_stays(case);
        world.merging.after = failed("failure");
        // Even though the grant is gone by now.
        world.revoke();
        let (outcome, audit) = world.run().reconcile();
        assert_eq!(outcome, Ok(BlockDownstreamAndEscalate), "{case}");
        assert_escalates(&audit, case);
        assert_blocked(&mut world, case);
    }
}

/// Not over, not readable, or not of this merge: that is no success, and no failure either.
#[test]
fn s_p3_04_4_only_a_clear_success_is_one() {
    let run_with = |key: &str, value: Value| {
        let one = changed(run(13, AFTER, "push", MERGED), key, value);
        Site::merged().with(PUSHED, runs(&[one]))
    };
    let job_with = |key: &str, value: Value| {
        Site::merged().change(AFTER_JOBS, |j| j["jobs"][0][key] = value.clone())
    };
    // The run and its job, both of this commit.
    let all_of = |commit: &str| {
        run_with("head_sha", json!(commit))
            .change(AFTER_JOBS, |j| j["jobs"][0]["head_sha"] = json!(commit))
    };
    let ended = |conclusion: &str| checked("completed", json!(conclusion));
    let passed = || ("completed", json!("success"));
    let going = || ("in_progress", json!(null));
    let old_job = checked_again("completed", json!("success"))
        .change(AFTER_JOBS, |j| j["jobs"][0]["run_attempt"] = json!(1));
    let cut = Site::merged().change(PUSHED, |r| r["total_count"] = json!(2));
    let twice = Site::merged().change(AFTER_JOBS, |j| {
        let mut second = j["jobs"][0].clone();
        second["id"] = json!(1);
        j["jobs"].as_array_mut().unwrap().push(second);
        j["total_count"] = json!(2);
    });
    let cases: [(&str, Site, &str); 24] = [
        ("not started", unchecked(), "unknown"),
        ("queued", checked("queued", json!(null)), "pending"),
        ("going on", checked("in_progress", json!(null)), "pending"),
        (
            "run again",
            checked_again("in_progress", json!(null)),
            "pending",
        ),
        (
            "second goes on",
            checked_twice(passed(), going()),
            "pending",
        ),
        ("first goes on", checked_twice(going(), passed()), "pending"),
        ("skipped", ended("skipped"), "unknown"),
        ("neutral", ended("neutral"), "unknown"),
        ("stale", ended("stale"), "unknown"),
        ("unheard-of", ended("fine"), "unknown"),
        (
            "no conclusion",
            checked("completed", json!(null)),
            "unknown",
        ),
        ("run of the head", all_of(HEAD), "unknown"),
        ("run of another", all_of(OTHER), "unknown"),
        (
            "job of another",
            job_with("head_sha", json!(OTHER)),
            "unknown",
        ),
        (
            "job of another run",
            job_with("run_id", json!(11)),
            "unknown",
        ),
        ("job of an old attempt", old_job, "unknown"),
        (
            "another branch",
            run_with("head_branch", json!("main")),
            "unknown",
        ),
        (
            "another event",
            run_with("event", json!("pull_request")),
            "unknown",
        ),
        ("another workflow", run_with("path", json!(CI)), "unknown"),
        ("another job", job_with("name", json!(HOSTILE)), "unknown"),
        ("two such jobs", twice, "unknown"),
        ("list cut short", cut, "unknown"),
        ("runs unreadable", Site::merged().without(PUSHED), "unknown"),
        (
            "jobs unreadable",
            Site::merged().without(AFTER_JOBS),
            "unknown",
        ),
    ];
    for (at, (case, site, state)) in cases.into_iter().enumerate() {
        let mut world = World::new("no_success", self::ended(0, ""), site);
        let (outcome, audit) = world.run().execute();
        assert_eq!(outcome, Ok(Reconcile), "{case}");
        assert!(has_ref(&audit, &format!("post_merge:{state}")), "{case}");
        world.assert_waits(case);
        world.assert_stays(case);

        // It is settled once there is a clear result.
        let (site, expected) = if at % 2 == 0 {
            (Site::merged(), CompleteAndTrigger)
        } else {
            (ended("failure"), BlockDownstreamAndEscalate)
        };
        world.merging.after = site;
        assert_eq!(world.run().reconcile().0, Ok(expected), "{case}");
        assert_eq!(world.sends(), 1, "{case}");
    }
}

/// The run is on its second attempt. That the job passed counts only if it says to be of
/// that one; that it failed counts whichever it was.
#[test]
fn s_p3_04_4_job_has_to_be_of_the_attempt_that_counts() {
    let of_attempt = |conclusion: &str, attempt: Option<Value>| {
        checked_again("completed", json!(conclusion)).change(AFTER_JOBS, |j| {
            let job = j["jobs"][0].as_object_mut().unwrap();
            job.remove("run_attempt");
            if let Some(attempt) = &attempt {
                job.insert("run_attempt".into(), attempt.clone());
            }
        })
    };
    assert_eq!(after(&of_attempt("success", Some(json!(2)))), Passed);
    let others = [
        None,
        Some(json!(null)),
        Some(json!("2")),
        Some(json!(-2)),
        Some(json!(2.5)),
        Some(json!(0)),
        Some(json!(1)),
        Some(json!(3)),
    ];
    let mut passed = Vec::new();
    for attempt in others {
        let case = format!("{attempt:?}");
        if after(&of_attempt("success", attempt.clone())) != Unknown {
            passed.push(case.clone());
            continue;
        }
        let site = of_attempt("success", attempt.clone());
        let world = World::new("attempt", ended(0, ""), site);
        assert_eq!(world.run().execute().0, Ok(Reconcile), "{case}");
        world.assert_stays(&case);

        let site = of_attempt("failure", attempt);
        let mut world = World::new("attempt_failed", ended(0, ""), site);
        let outcome = world.run().execute().0;
        assert_eq!(outcome, Ok(BlockDownstreamAndEscalate), "{case}");
        assert_blocked(&mut world, &case);
    }
    assert_eq!(passed, [""; 0]);
}

/// It failed first and passed when it was run again. The latest attempt counts, for as long
/// as nobody has settled it as a failure.
#[test]
fn s_p3_04_4_failed_then_passed() {
    let failed = || checked("completed", json!("failure"));
    let passed = || ("completed", json!("success"));
    let again = checked_again("completed", json!("success"));
    let second = checked_twice(("completed", json!("failure")), passed());
    for (case, site) in [("run again", again), ("second run", second)] {
        // Looked at only afterwards, or first while it was going on.
        let mut world = World::new("passed_again", ended(0, ""), site);
        assert_eq!(world.run().execute().0, Ok(CompleteAndTrigger), "{case}");
        let mut later = World::new(
            "passed_later",
            ended(0, ""),
            checked_again("in_progress", json!(null)),
        );
        assert_eq!(later.run().execute().0, Ok(Reconcile), "{case}");
        later.assert_stays(case);
        std::mem::swap(&mut later.merging.after, &mut world.merging.after);
        assert_eq!(later.run().reconcile().0, Ok(CompleteAndTrigger), "{case}");
        assert_eq!(later.sends(), 1, "{case}");
    }
    let mut world = World::new("passed_too_late", ended(0, ""), failed());
    let outcome = world.run().execute().0;
    assert_eq!(outcome, Ok(BlockDownstreamAndEscalate));
    assert_blocked(&mut world, "failed first");
}

/// What comes after a failure is an operation of its own. For the same pull request with
/// another head, nothing is sent: it is merged already, and not as that head.
#[test]
fn s_p3_04_4_another_head_after_a_failure() {
    let failed = checked("completed", json!("failure"));
    let mut world = World::new("next", ended(0, ""), failed);
    let outcome = world.run().execute().0;
    assert_eq!(outcome, Ok(BlockDownstreamAndEscalate));
    let mut known = known();
    known.request.head_sha = Some(OTHER.into());
    let mut store = FileIdempotencyStore::open(&world.records).unwrap();
    let (grants, run) = (Grants(&world.registry), world.run());
    let mut audit = Kept::default();
    let outcome = with_kept(
        &known,
        &run,
        &mut audit,
        (&grants, &mut store),
        |mut ports| execute(&mut ports, &known.request, &made_up()),
    );
    assert!(matches!(outcome, Err(Refusal::Blocked(_))), "{outcome:?}");
    let key = OperationKey::for_request(&known.request);
    assert_eq!(store.state(&key), Ok(None));
    assert_blocked(&mut world, "next");
}

/// The merge was done or not, but its answer is lost: here with the process, or because it
/// never arrived. Whatever the platform shows then, it is only looked at.
#[test]
fn s_p3_04_7_lost_response_never_retried() {
    let failed = || checked("completed", json!("failure"));
    let cases: [(&str, Site, ExecutorOutcome); 5] = [
        ("not merged", Site::ready(), Reconcile),
        ("unreadable", Site::merged().without(PULL), Reconcile),
        ("unchecked", unchecked(), Reconcile),
        ("passed", Site::merged(), CompleteAndTrigger),
        ("failed", failed(), BlockDownstreamAndEscalate),
    ];
    for (case, site, expected) in cases {
        for is_stopped in [false, true] {
            let mut world = World::new("lost", no_answer(), Site::ready());
            if is_stopped {
                let stop = |_: usize, is_merge: bool| {
                    if is_merge {
                        std::panic::resume_unwind(Box::new("stopped"));
                    }
                    true
                };
                let run = std::panic::AssertUnwindSafe(|| world.run_with(&stop).execute().0);
                assert!(std::panic::catch_unwind(run).is_err(), "{case}");
            } else {
                assert_eq!(world.run().execute().0, Ok(Reconcile), "{case}");
            }
            world.assert_stays(case);
            world.merging.after = Site {
                answers: site.answers.clone(),
                ..Site::ready()
            };
            assert_eq!(world.run().execute().0, Ok(Reconcile), "{case}");
            assert_eq!(world.run().reconcile().0, Ok(expected), "{case}");
            if expected == Reconcile {
                world.assert_stays(case);
            }
            assert_eq!(world.sends(), 1, "{case}");
        }
    }
}
