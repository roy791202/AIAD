//! Where the evidence of each gate may come from. Recorded answers only: nothing here
//! connects anywhere.
mod support;

use eluslot_authority::adapters::certification_fake::FakeCertification;
use eluslot_authority::adapters::clock_fixed::FixedClock;
use eluslot_authority::adapters::command_fake::CommandAnswer;
use eluslot_authority::adapters::github::status::{
    EvidenceSources, GitHubStatus, RequiredCheck, RequiredStatus,
};
use eluslot_authority::adapters::idempotency_mem::InMemoryIdempotencyStore;
use eluslot_authority::adapters::identity_mock::MockIdentity;
use eluslot_authority::adapters::policy_fake::FakePolicy;
use eluslot_authority::adapters::registry_mem::InMemoryRegistry;
use eluslot_authority::adapters::seam::{CommandOutput, CommandRunner, Secret};
use eluslot_authority::adapters::secret_fake::FakeSecretSource;
use eluslot_authority::app::evaluate::EvaluatePorts;
use eluslot_authority::app::reconcile::{reconcile, ReconcilePorts};
use eluslot_authority::core::contracts::*;
use eluslot_authority::core::evaluator::authorize;
use eluslot_authority::ports::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use support::{qualified_merge_snapshot, HEAD};
use GateState::{Failed, Passed, Pending, Unknown};

const OTHER: &str = "2222222222222222222222222222222222222222";
const BASE: &str = "3333333333333333333333333333333333333333";
const MERGED: &str = "5555555555555555555555555555555555555555";
const CI: &str = ".github/workflows/ci.yml";
const SCAN: &str = ".github/workflows/scan.yml";
const AFTER: &str = ".github/workflows/after.yml";
const CONTEXT: &str = "acceptance";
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
        "conclusion": conclusion, "steps": [{ "name": HOSTILE }],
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

fn review_of(at: u64, user: Value, state: &str) -> Value {
    json!({
        "id": 7000 + at, "user": user, "state": state, "commit_id": HEAD, "body": HOSTILE,
        "submitted_at": time(at),
        "pull_request_url": "https://api.github.com/repos/example/repo/pulls/7",
    })
}

struct Site {
    answers: BTreeMap<String, Value>,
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
            (STATUSES.to_owned(), json!([status_of(1, bot(), "success")])),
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
        let secrets = FakeSecretSource::with_secret("github_pat_FAKE_TEST");
        let request = qualified_merge_snapshot().request;
        let status = GitHubStatus::new(self, &secrets, sources).status(&request);
        status.expect("a status")
    }

    fn gate(&self, gate: Gate) -> GateState {
        let status = self.read(sources());
        // The others do not depend on it.
        for (name, other) in GATES {
            if name != gate.0 {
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
        self.asked.lock().unwrap().push(path.to_owned());
        let unavailable = || PortError::Unavailable("nothing there".into());
        let answer = self.answers.get(path).ok_or_else(unavailable)?;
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

fn sources() -> EvidenceSources {
    EvidenceSources {
        ci: check(CI, "tests"),
        security: check(SCAN, "scan"),
        post_merge: check(AFTER, "smoke"),
        acceptance: vec![RequiredStatus {
            context: CONTEXT.into(),
            bot: BOT,
        }],
        reviewers: vec![OWNER],
    }
}

type Gate = (&'static str, fn(&PlatformStatus) -> GateState);
const SECURITY: Gate = ("security", |s| s.security.state);
const ACCEPTANCE: Gate = ("acceptance", |s| s.acceptance.state);
const REVIEW: Gate = ("review", |s| s.review.state);
const GATES: [Gate; 4] = [("ci", |s| s.ci.state), SECURITY, ACCEPTANCE, REVIEW];

fn decided(status: PlatformStatus) -> Authorization {
    let mut snapshot = qualified_merge_snapshot();
    snapshot.platform = Some(status);
    authorize(&snapshot)
}

fn acceptance(statuses: &[Value]) -> GateState {
    let site = Site::ready().with(STATUSES, json!(statuses));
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
    assert_eq!(by(BOT, "verifier[bot]", "Bot").gate(ACCEPTANCE), Unknown);
    assert_eq!(by(OWNER, "the-owner", "User").gate(REVIEW), Unknown);
    // Who it was cannot be told.
    for user in [json!(null), json!({ "login": "builder" }), json!("builder")] {
        let site = Site::ready().change(PULL, |pull| pull["user"] = user.clone());
        let status = site.read(sources());
        let found = (status.acceptance.state, status.review.state);
        assert_eq!(found, (Unknown, Unknown), "{user}");
        assert_eq!((status.ci.state, status.security.state), (Passed, Passed));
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
        let site = Site::ready().with(STATUSES, json!(states));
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
    let accepting = blocked().with(STATUSES, json!([status_of(1, bot(), "pending")]));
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
        let found = |answer: Value| Site::ready().with(path, answer).gate(gate);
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
            .with(STATUSES, json!([status_of(1, stranger(), "success")]))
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
    let identity = || {
        MockIdentity::default()
            .with_issuer("owner")
            .with_approval("owner", "approval-1")
    };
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
