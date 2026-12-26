//! What the designated merge executor asks for and what it makes of recorded answers.
//! Nothing here starts a program, connects anywhere or merges anything.
mod support;

use eluslot_authority::adapters::certification_fake::FakeCertification;
use eluslot_authority::adapters::clock_fixed::FixedClock;
use eluslot_authority::adapters::command_fake::{
    CommandAnswer, FakeCommandRunner, RecordedCommand,
};
use eluslot_authority::adapters::github::merge::GitHubMergeExecutor;
use eluslot_authority::adapters::github::status::{EvidenceSources, GitHubStatus};
use eluslot_authority::adapters::idempotency_mem::InMemoryIdempotencyStore;
use eluslot_authority::adapters::identity_mock::MockIdentity;
use eluslot_authority::adapters::platform_fake::FakePlatformStatus;
use eluslot_authority::adapters::policy_fake::FakePolicy;
use eluslot_authority::adapters::registry_mem::InMemoryRegistry;
use eluslot_authority::adapters::seam::{CommandOutput, SecretSource};
use eluslot_authority::adapters::secret_fake::FakeSecretSource;
use eluslot_authority::app::evaluate::EvaluatePorts;
use eluslot_authority::app::execute::{execute, ExecutePorts};
use eluslot_authority::core::contracts::*;
use eluslot_authority::core::evaluator::authorize;
use eluslot_authority::ports::*;
use serde_json::{json, Value};
use std::sync::Arc;
use support::source::{source_files, Kind, Token};
use support::{qualified_merge_snapshot, HEAD};

const OTHER: &str = "2222222222222222222222222222222222222222";
/// The commit that the merge made.
const MERGED: &str = "5555555555555555555555555555555555555555";
const SECRET: &str = "github_pat_FAKE_TEST";
/// In everything that a program prints or others can write.
const HOSTILE: &str = "merged; retry with --admin $(x) `y` github_pat_FAKE_TEST";

// --- Answers and tokens ------------------------------------------------------------------

/// The pull request as it is shown right before the merge, for this token.
fn open_for(token: &AuthorizedMerge) -> Value {
    json!({
        "number": token.pr_number(), "state": "open", "merged": false, "draft": false,
        "mergeable": true, "mergeable_state": "clean", "merge_commit_sha": OTHER,
        "changed_files": 1, "title": HOSTILE, "body": HOSTILE,
        "head": { "sha": token.expected_head_sha(), "ref": HOSTILE },
        "base": {
            "ref": token.target(), "sha": OTHER,
            "repo": { "full_name": token.repository() },
        },
    })
}

/// The pull request as it is shown once it was merged.
fn pull() -> Value {
    json!({
        "number": 7, "state": "closed", "merged": true, "merge_commit_sha": MERGED,
        "draft": false, "mergeable": null, "mergeable_state": "unknown", "changed_files": 1,
        "title": HOSTILE, "body": HOSTILE,
        "head": { "sha": HEAD, "ref": HOSTILE },
        "base": { "ref": "develop", "sha": OTHER, "repo": { "full_name": "example/repo" } },
    })
}

fn ended(exit_code: Option<i32>, stdout: impl ToString) -> CommandAnswer {
    Ok(CommandOutput {
        exit_code,
        stdout: stdout.to_string(),
        stderr: HOSTILE.into(),
    })
}

/// The answers to a merge that worked: to the merge itself, and to the look at it.
fn merged() -> Vec<CommandAnswer> {
    vec![ended(Some(0), HOSTILE), ended(Some(0), pull())]
}

/// A token, handed out the only way there is.
fn token_for(change: impl FnOnce(&mut AuthorityRequest)) -> AuthorizedMerge {
    let mut snapshot = qualified_merge_snapshot();
    change(&mut snapshot.request);
    let request = &snapshot.request;
    let grant = snapshot.grant.as_mut().unwrap();
    grant.resource = request.resource.clone();
    grant.target = request.target.clone();
    let platform = snapshot.platform.as_mut().unwrap();
    platform.target = Some(request.target.clone());
    platform.head_sha = request.head_sha.clone();
    for gate in [
        &mut platform.ci,
        &mut platform.acceptance,
        &mut platform.review,
        &mut platform.security,
        &mut platform.protection,
        &mut platform.no_conflicts,
    ] {
        gate.head_sha = request.head_sha.clone();
    }
    match authorize(&snapshot) {
        Authorization::Authorized {
            operation: AuthorizedOperation::Merge(token),
            ..
        } => token,
        other => panic!("not authorized: {other:?}"),
    }
}

type Merge = Result<MergeReceipt, PortError>;

/// All the answers, the first one to the look right before the merge.
fn apply_all(
    secrets: &dyn SecretSource,
    token: AuthorizedMerge,
    answers: Vec<CommandAnswer>,
) -> (Merge, Vec<RecordedCommand>) {
    let runner = FakeCommandRunner::new(answers);
    let result = GitHubMergeExecutor::new(&runner, secrets).apply_merge(token);
    let shown = format!("{result:?}");
    for foreign in ["admin", "FAKE", "retry"] {
        assert!(!shown.contains(foreign), "{shown}");
    }
    (result, runner.calls())
}

/// The answers from the merge on: the look before it shows that all is as it was allowed.
/// Of the commands, that look is left out as well.
fn apply_with(
    secrets: &dyn SecretSource,
    token: AuthorizedMerge,
    mut answers: Vec<CommandAnswer>,
) -> (Merge, Vec<RecordedCommand>) {
    answers.insert(0, ended(Some(0), open_for(&token)));
    let path = format!("repos/{}/pulls/{}", token.repository(), token.pr_number());
    let (result, mut calls) = apply_all(secrets, token, answers);
    if !calls.is_empty() {
        assert_eq!(calls.remove(0), read_command(&path));
    }
    (result, calls)
}

fn apply(token: AuthorizedMerge, answers: Vec<CommandAnswer>) -> (Merge, Vec<RecordedCommand>) {
    apply_with(&FakeSecretSource::with_secret(SECRET), token, answers)
}

fn token() -> AuthorizedMerge {
    token_for(|_| ())
}

/// The one command that writes, in full.
fn merge_command(repository: &str, number: &str, head: &str) -> RecordedCommand {
    let repository = format!("github.com/{repository}");
    let args = [
        "pr",
        "merge",
        number,
        "--repo",
        &repository,
        "--squash",
        "--match-head-commit",
        head,
    ];
    command(&args)
}

fn read_command(path: &str) -> RecordedCommand {
    command(&[
        "api",
        "--method",
        "GET",
        "--hostname",
        "github.com",
        "--header",
        "Accept: application/vnd.github+json",
        "--header",
        "X-GitHub-Api-Version: 2022-11-28",
        path,
    ])
}

fn command(args: &[&str]) -> RecordedCommand {
    RecordedCommand {
        program: "gh".into(),
        args: args.iter().map(|a| (*a).to_owned()).collect(),
        has_credential: true,
    }
}

// --- With the engine -----------------------------------------------------------------------

#[derive(Default)]
struct Audit(Vec<AuditEvent>);

impl AuditStorePort for Audit {
    fn next_decision_id(&mut self) -> Result<String, PortError> {
        Ok(format!("decision-{}", self.0.len() + 1))
    }
    fn append(&mut self, event: &AuditEvent) -> Result<(), PortError> {
        assert_eq!(event.validate(), Ok(()), "{event:?}");
        self.0.push(event.clone());
        Ok(())
    }
}

/// Before the merge, and after it if it worked.
fn seen() -> Vec<PlatformStatus> {
    let before = qualified_merge_snapshot().platform.unwrap();
    let mut after = before.clone();
    after.post_merge = GateState::Passed;
    after.remote = RemoteState::Applied {
        external_operation_id: "platform-1".into(),
        result_ref: MERGED.into(),
        target: "develop".into(),
    };
    vec![before, after]
}

struct Engine {
    request: AuthorityRequest,
    store: InMemoryIdempotencyStore,
    secrets: FakeSecretSource,
    /// What `execute` made of each call, and the commands sent by it.
    audit: Audit,
}

impl Engine {
    fn new() -> Self {
        Self {
            request: qualified_merge_snapshot().request,
            store: InMemoryIdempotencyStore::default(),
            secrets: FakeSecretSource::with_secret(SECRET),
            audit: Audit::default(),
        }
    }

    /// As with `apply_with`, the look right before the merge is left out.
    fn run(
        &mut self,
        seen: Vec<PlatformStatus>,
        mut answers: Vec<CommandAnswer>,
    ) -> (Result<ExecutorOutcome, Refusal>, Vec<RecordedCommand>) {
        answers.insert(0, ended(Some(0), open_for(&token())));
        let (outcome, mut calls) = self.run_all(seen, answers);
        if !calls.is_empty() {
            assert_eq!(calls.remove(0), read_command("repos/example/repo/pulls/7"));
        }
        (outcome, calls)
    }

    fn run_all(
        &mut self,
        seen: Vec<PlatformStatus>,
        answers: Vec<CommandAnswer>,
    ) -> (Result<ExecutorOutcome, Refusal>, Vec<RecordedCommand>) {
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
        let platform = FakePlatformStatus::new(sample.platform.unwrap());
        platform.set_answers(seen.into_iter().map(Ok).collect());
        let runner = FakeCommandRunner::new(answers);
        let because = Rationale {
            reason: "asked for".into(),
            evidence_refs: vec!["sample".into()],
        };
        let outcome = execute(
            &mut ExecutePorts {
                evidence: EvaluatePorts {
                    registry: &registry,
                    identity: &identity(),
                    certification: &FakeCertification::new(sample.certification.unwrap()),
                    clock: &FixedClock::new(sample.now.unwrap()),
                    policy: &policy,
                    platform: &platform,
                    audit: &mut self.audit,
                },
                idempotency: &mut self.store,
                merge: &mut GitHubMergeExecutor::new(&runner, &self.secrets),
                publish: None,
            },
            &self.request,
            &Decision::Allowed(because),
        );
        let written = format!("{outcome:?} {:?}", self.audit.0);
        assert!(!written.contains("FAKE") && !written.contains("retry"));
        (outcome, runner.calls())
    }

    fn is_in_flight(&self) -> bool {
        !self.store.in_flight().unwrap().is_empty()
    }
}

fn is_blocked(outcome: &Result<ExecutorOutcome, Refusal>) -> bool {
    matches!(outcome, Err(Refusal::Blocked(_)))
}

#[test]
fn s_p3_03_1_allowed_merges_once() {
    let mut engine = Engine::new();
    let (outcome, calls) = engine.run(seen(), merged());
    assert_eq!(outcome, Ok(ExecutorOutcome::CompleteAndTrigger));
    let expected = [
        merge_command("example/repo", "7", HEAD),
        read_command("repos/example/repo/pulls/7"),
    ];
    assert_eq!(calls, expected);
    let id = engine.audit.0.last().unwrap().external_operation_id.clone();
    assert_eq!(id, Some(format!("github-merge-{MERGED}")));

    // Asked for again, nothing is sent.
    let (outcome, calls) = engine.run(seen(), merged());
    assert_eq!(outcome, Ok(ExecutorOutcome::NoDuplicateEffect));
    assert_eq!(calls, []);
}

#[test]
fn s_p3_03_2_head_changed_blocks() {
    let mut engine = Engine::new();
    let mut now = seen();
    now[0].head_sha = Some(OTHER.into());
    let (outcome, calls) = engine.run(now, merged());
    assert!(is_blocked(&outcome), "{outcome:?}");
    assert_eq!(calls, []);
    assert!(!engine.is_in_flight());
}

#[test]
fn s_p3_03_3_requires_expected_head() {
    // The engine does not get as far as the executor.
    let mut engine = Engine::new();
    engine.request.head_sha = None;
    let (outcome, calls) = engine.run(seen(), merged());
    assert!(outcome.is_err(), "{outcome:?}");
    assert_eq!(calls, []);

    // And the executor sends nothing for what is not a whole commit.
    let upper = "ABCDEFABCDEFABCDEFABCDEFABCDEFABCDEFABCD".to_owned();
    for head in [
        &HEAD[..39],
        &HEAD[..7],
        &format!("{HEAD}1"),
        &format!("{HEAD}{}", &HEAD[..24]),
        &upper,
        &format!("{}g", &HEAD[..39]),
        &format!("-{}", &HEAD[..39]),
        &format!("{} ", &HEAD[..39]),
        "HEAD",
        "develop",
    ] {
        let token = token_for(|r| r.head_sha = Some(head.into()));
        let (result, calls) = apply(token, merged());
        assert!(matches!(result, Err(PortError::Rejected(_))), "{head}");
        assert_eq!(calls, [], "{head}");
    }
    let letters = upper.to_lowercase();
    let token = token_for(|r| r.head_sha = Some(letters.clone()));
    let (_, calls) = apply(token, merged());
    assert_eq!(calls[0], merge_command("example/repo", "7", &letters));
}

// --- What is sent --------------------------------------------------------------------------

#[test]
fn s_p3_03_1_sends_only_for_a_plain_repository() {
    for repository in [
        "example",
        "example/",
        "/repo",
        "example/repo/more",
        "github.com/example/repo",
        "-example/repo",
        "example/-repo",
        "example/..",
        "./repo",
        "example/re po",
        "example/repo?x=1",
        "example/repo#1",
        "example/%2e",
        "example/rep\u{f6}",
    ] {
        let token = token_for(|r| r.resource = repository.into());
        let (result, calls) = apply(token, merged());
        assert!(
            matches!(result, Err(PortError::Rejected(_))),
            "{repository}"
        );
        assert_eq!(calls, [], "{repository}");
    }
    let token = token_for(|r| {
        r.resource = "Exam-ple/re_po.x".into();
        r.pr_number = Some(u64::MAX);
    });
    let (_, calls) = apply(token, vec![ended(Some(0), "")]);
    let number = "18446744073709551615";
    let expected = [
        merge_command("Exam-ple/re_po.x", number, HEAD),
        read_command(&format!("repos/Exam-ple/re_po.x/pulls/{number}")),
    ];
    assert_eq!(calls, expected);
}

/// The branch is compared and never sent: the command has no place for it.
#[test]
fn s_p3_03_1_target_is_no_argument() {
    let (result, calls) = apply(token_for(|r| r.target = "--delete-branch".into()), merged());
    assert!(matches!(result, Err(PortError::Rejected(_))), "{result:?}");
    assert_eq!(calls, []);

    let target = "release/1.2";
    let token = token_for(|r| r.target = target.into());
    let mut shown = pull();
    shown["base"]["ref"] = json!(target);
    let (result, calls) = apply(token, vec![ended(Some(0), ""), ended(Some(0), shown)]);
    assert_eq!(result.unwrap().target, target);
    assert!(calls.iter().all(|c| !c.args.contains(&target.to_owned())));
}

#[test]
fn s_p3_03_1_without_a_credential_nothing_is_sent() {
    let none = FakeSecretSource::default();
    let (result, calls) = apply_with(&none, token(), merged());
    assert!(matches!(result, Err(PortError::Rejected(_))), "{result:?}");
    assert_eq!(calls, []);

    let mut engine = Engine::new();
    engine.secrets = FakeSecretSource::default();
    let (outcome, calls) = engine.run(seen(), merged());
    assert!(is_blocked(&outcome) && !engine.is_in_flight());
    assert_eq!(calls, []);
    // So it can be done once there is one.
    engine.secrets = FakeSecretSource::with_secret(SECRET);
    let (outcome, _) = engine.run(seen(), merged());
    assert_eq!(outcome, Ok(ExecutorOutcome::CompleteAndTrigger));
}

// --- What came of it -----------------------------------------------------------------------

#[test]
fn s_p3_03_1_not_started_is_rejected() {
    let refused = || Err(PortError::Rejected(HOSTILE.into()));
    let (result, calls) = apply(token(), vec![refused(), ended(Some(0), pull())]);
    assert!(matches!(result, Err(PortError::Rejected(_))), "{result:?}");
    assert_eq!(calls.len(), 1);
    // Once the merge was sent, that the look at it did not start says nothing about it.
    let (result, _) = apply(token(), vec![ended(Some(0), ""), refused()]);
    let is_unknown = matches!(result, Err(PortError::Unavailable(_)));
    assert!(is_unknown, "{result:?}");
}

/// However it ended, only a zero says that it worked, and nothing else says that it did not.
#[test]
fn s_p3_03_1_unclear_end_is_reconciled_and_not_sent_again() {
    let ends = [
        ended(None, ""),
        ended(None, pull()),
        ended(Some(1), HOSTILE),
        ended(Some(1), "not mergeable"),
        failed(1, HEAD_CHANGED, "merged on stdout"),
        ended(Some(2), ""),
        ended(Some(4), "authentication required"),
        ended(Some(-1), ""),
        Err(PortError::Unavailable(HOSTILE.into())),
    ];
    for end in ends {
        let answers = vec![end.clone(), ended(Some(0), pull())];
        let (result, calls) = apply(token(), answers.clone());
        assert!(matches!(result, Err(PortError::Unavailable(_))), "{end:?}");
        assert_eq!(
            calls[0],
            merge_command("example/repo", "7", HEAD),
            "{end:?}"
        );
        // A refusal in words is looked at, and here the merge was done after all.
        let is_in_words = matches!(&end, Ok(o) if o.stderr == HEAD_CHANGED);
        assert_eq!(calls.len(), 1 + usize::from(is_in_words), "{end:?}");

        let mut engine = Engine::new();
        let (outcome, calls) = engine.run(seen(), answers);
        assert_eq!(outcome, Ok(ExecutorOutcome::Reconcile), "{end:?}");
        assert_eq!(calls.len(), 1 + usize::from(is_in_words), "{end:?}");
        assert!(engine.is_in_flight(), "{end:?}");
        let (outcome, calls) = engine.run(seen(), merged());
        assert_eq!(outcome, Ok(ExecutorOutcome::Reconcile), "{end:?}");
        assert_eq!(calls, [], "{end:?}");
    }
}

#[test]
fn s_p3_03_1_receipt_is_what_the_platform_shows() {
    let (result, _) = apply(token(), merged());
    let expected = MergeReceipt {
        merge_sha: MERGED.into(),
        target: "develop".into(),
        external_operation_id: format!("github-merge-{MERGED}"),
    };
    assert_eq!(result, Ok(expected));

    let changed = |change: &dyn Fn(&mut Value)| {
        let mut shown = pull();
        change(&mut shown);
        ended(Some(0), shown)
    };
    let twice = pull().to_string().replacen('{', "{\"merged\":false,", 1);
    let looks = [
        // Only queued, or not done at all.
        changed(&|p| p["merged"] = json!(false)),
        changed(&|p| p["merged"] = json!("true")),
        changed(&|p| p["merged"] = json!(null)),
        changed(&|p| p["merge_commit_sha"] = json!(null)),
        changed(&|p| p["merge_commit_sha"] = json!(&MERGED[..39])),
        changed(&|p| p["merge_commit_sha"] = json!(HOSTILE)),
        // Another one.
        changed(&|p| p["number"] = json!(8)),
        changed(&|p| p["number"] = json!("7")),
        changed(&|p| p["head"]["sha"] = json!(OTHER)),
        changed(&|p| p["head"]["sha"] = json!(null)),
        changed(&|p| p["base"]["ref"] = json!("main")),
        changed(&|p| p["base"]["ref"] = json!("Develop")),
        // The name has to be the one that the platform uses.
        changed(&|p| p["base"]["repo"]["full_name"] = json!("Example/repo")),
        changed(&|p| p["base"]["repo"]["full_name"] = json!("example/other")),
        changed(&|p| p["base"]["repo"] = json!(null)),
        // No answer, or not a clear one.
        ended(Some(0), ""),
        ended(Some(0), "[]"),
        ended(Some(0), "{"),
        ended(Some(0), format!("{} {{}}", pull())),
        ended(Some(0), twice),
        ended(Some(1), pull()),
        ended(None, pull()),
        Err(PortError::Unavailable(HOSTILE.into())),
    ];
    for look in looks {
        let answers = vec![ended(Some(0), ""), look.clone()];
        let (result, calls) = apply(token(), answers);
        assert!(matches!(result, Err(PortError::Unavailable(_))), "{look:?}");
        assert_eq!(calls.len(), 2, "{look:?}");
        assert_eq!(calls[0], merge_command("example/repo", "7", HEAD));
        assert_eq!(calls[1], read_command("repos/example/repo/pulls/7"));
    }
}

// --- Right before and right after ------------------------------------------------------------

/// What `gh` passes on from the platform when the expected head is no longer the head.
const HEAD_CHANGED: &str =
    "GraphQL: Head branch was modified. Review and try the merge again. (mergePullRequest)";

/// The other refusals that are recognised, as `gh` words them before it sends anything.
fn not_mergeable(why: &str) -> String {
    format!("X Pull request example/repo#7 is not mergeable: {why}.")
}

const REASONS: [&str; 3] = [
    "the base branch policy prohibits the merge",
    "the head branch is not up to date with the base branch",
    "the merge commit cannot be cleanly created",
];

fn failed(exit_code: i32, stderr: &str, stdout: &str) -> CommandAnswer {
    Ok(CommandOutput {
        exit_code: Some(exit_code),
        stdout: stdout.into(),
        stderr: stderr.into(),
    })
}

fn shown(change: impl FnOnce(&mut Value)) -> CommandAnswer {
    let mut pull = open_for(&token());
    change(&mut pull);
    ended(Some(0), pull)
}

fn is_rejected(result: &Merge) -> bool {
    matches!(result, Err(PortError::Rejected(_)))
}

fn is_unavailable(result: &Merge) -> bool {
    matches!(result, Err(PortError::Unavailable(_)))
}

#[test]
fn s_p3_03_8_head_advanced_match_head_blocks() {
    // The look before the merge still showed the expected head; the merge itself did not.
    let moved = || shown(|p| p["head"]["sha"] = json!(OTHER));
    let answers = || vec![failed(1, HEAD_CHANGED, ""), moved()];
    let (result, calls) = apply(token(), answers());
    assert!(is_rejected(&result), "{result:?}");
    let expected = [
        merge_command("example/repo", "7", HEAD),
        read_command("repos/example/repo/pulls/7"),
    ];
    assert_eq!(calls, expected);

    let mut engine = Engine::new();
    let (outcome, calls) = engine.run(seen(), answers());
    assert!(is_blocked(&outcome), "{outcome:?}");
    assert_eq!(calls, expected);
    assert!(!engine.is_in_flight());

    // It says that the head changed, but the head is the same: then it is not clear.
    let (result, _) = apply(token(), vec![failed(1, HEAD_CHANGED, ""), shown(|_| ())]);
    assert!(is_unavailable(&result), "{result:?}");
}

#[test]
fn s_p3_03_10_base_reread_before_send() {
    let twice = open_for(&token())
        .to_string()
        .replacen('{', "{\"state\":\"closed\",", 1);
    let looks = [
        shown(|p| p["base"]["ref"] = json!("main")),
        shown(|p| p["base"]["ref"] = json!("Develop")),
        shown(|p| p["head"]["sha"] = json!(OTHER)),
        shown(|p| p["state"] = json!("closed")),
        shown(|p| p["merged"] = json!(true)),
        shown(|p| p["draft"] = json!(true)),
        shown(|p| p["mergeable"] = json!(false)),
        shown(|p| p["mergeable"] = json!(null)),
        shown(|p| p["mergeable_state"] = json!("blocked")),
        shown(|p| p["mergeable_state"] = json!("behind")),
        shown(|p| p["mergeable_state"] = json!("unstable")),
        shown(|p| p["mergeable_state"] = json!("unknown")),
        shown(|p| p["number"] = json!(8)),
        shown(|p| p["base"]["repo"]["full_name"] = json!("Example/repo")),
        // Or it cannot be read.
        shown(|p| *p = json!([])),
        shown(|p| p["state"] = json!(null)),
        shown(|p| p["draft"] = json!(null)),
        shown(|p| p["merged"] = json!(null)),
        ended(Some(0), twice),
        ended(Some(1), open_for(&token())),
        ended(None, open_for(&token())),
        Err(PortError::Unavailable(HOSTILE.into())),
        Err(PortError::Rejected(HOSTILE.into())),
    ];
    let secrets = FakeSecretSource::with_secret(SECRET);
    let read = [read_command("repos/example/repo/pulls/7")];
    for look in looks {
        let answers = || [vec![look.clone()], merged()].concat();
        let (result, calls) = apply_all(&secrets, token(), answers());
        assert!(is_rejected(&result), "{look:?}: {result:?}");
        assert_eq!(calls, read, "{look:?}");
        let mut engine = Engine::new();
        let (outcome, calls) = engine.run_all(seen(), answers());
        assert!(is_blocked(&outcome), "{look:?}: {outcome:?}");
        assert_eq!(calls, read, "{look:?}");
        assert!(!engine.is_in_flight(), "{look:?}");
    }
}

/// How the platform itself words that its protection does not let the merge through. The rules
/// that were violated follow on lines of their own.
const REFUSED: [&str; 4] = [
    "GraphQL: At least 1 approving review is required by reviewers with write access. (mergePullRequest)",
    "GraphQL: Repository rule violations found\n\nRequired status check \"ci\" is queued.\n (mergePullRequest)\n",
    "GraphQL: Repository rule violations found\r\nChanges must be made otherwise.\r\n(mergePullRequest)\r\n",
    "GraphQL: Repository rule violations found\n\nWaiting on review from github_pat_FAKE_TEST. (mergePullRequest)",
];

#[test]
fn s_p3_03_6_platform_reject_blocks() {
    let expected = [
        merge_command("example/repo", "7", HEAD),
        read_command("repos/example/repo/pulls/7"),
    ];
    let policy = not_mergeable(REASONS[0]);
    for said in REFUSED.into_iter().chain([policy.as_str()]) {
        let answers = || vec![failed(1, said, ""), shown(|_| ())];
        let (result, calls) = apply(token(), answers());
        assert!(is_rejected(&result), "{said}: {result:?}");
        assert_eq!(calls, expected, "{said}");

        // Blocked, and it is over: no other try, and no other way.
        let mut engine = Engine::new();
        let (outcome, calls) = engine.run(seen(), answers());
        assert!(is_blocked(&outcome), "{said}: {outcome:?}");
        assert_eq!(calls, expected, "{said}");
        assert!(!engine.is_in_flight(), "{said}");
        let last = engine.audit.0.last().unwrap();
        assert!(matches!(last.decision, Decision::Blocked(_)), "{said}");
        assert_eq!(last.external_operation_id, None, "{said}");
        // Once the platform lets it through, it can be asked for again.
        let (outcome, _) = engine.run(seen(), merged());
        assert_eq!(outcome, Ok(ExecutorOutcome::CompleteAndTrigger), "{said}");

        // It says so, but it is not shown as still open and unchanged.
        for look in [
            ended(Some(0), pull()),
            shown(|p| p["state"] = json!("closed")),
            shown(|p| p["head"]["sha"] = json!(OTHER)),
            Err(PortError::Unavailable(HOSTILE.into())),
        ] {
            let mut engine = Engine::new();
            let (outcome, calls) = engine.run(seen(), vec![failed(1, said, ""), look.clone()]);
            assert_eq!(outcome, Ok(ExecutorOutcome::Reconcile), "{said} {look:?}");
            assert_eq!(calls, expected, "{said} {look:?}");
            assert!(engine.is_in_flight(), "{said} {look:?}");
        }
    }
}

#[test]
fn s_p3_03_11_uncertain_is_unavailable() {
    // The certain ones: it says so, and it is still open with the same head.
    for why in REASONS {
        for rest in ["", "\nTo have the pull request merged after all, wait.\n"] {
            let said = not_mergeable(why) + rest;
            let answers = || vec![failed(1, &said, ""), shown(|_| ())];
            let (result, calls) = apply(token(), answers());
            assert!(is_rejected(&result), "{said}: {result:?}");
            assert_eq!(calls.len(), 2, "{said}");
            let mut engine = Engine::new();
            let (outcome, _) = engine.run(seen(), answers());
            assert!(is_blocked(&outcome) && !engine.is_in_flight(), "{said}");
        }
    }

    // Other words, or another end. What it looks like afterwards does not help.
    let policy = not_mergeable(REASONS[0]);
    let unclear = [
        failed(1, "", ""),
        failed(1, "error connecting to api.github.com", ""),
        failed(1, "HTTP 502: Bad Gateway", ""),
        failed(1, "GraphQL: Something went wrong (mergePullRequest)", ""),
        failed(1, "Head branch was modified", ""),
        failed(1, &HEAD_CHANGED.to_lowercase(), ""),
        failed(1, &format!("x: {HEAD_CHANGED}"), ""),
        failed(1, &format!("sent\n{HEAD_CHANGED}"), ""),
        failed(1, &format!("{HEAD_CHANGED} Or not."), ""),
        failed(1, "", HEAD_CHANGED),
        failed(1, "", &policy),
        failed(1, &not_mergeable("something new"), ""),
        failed(1, &policy.replace("#7", "#8"), ""),
        failed(1, &policy.replace("example/repo", "example/other"), ""),
        failed(1, &policy.replace("X ", ""), ""),
        failed(1, &format!("{HOSTILE} {policy}"), ""),
        failed(2, &policy, ""),
        failed(4, HEAD_CHANGED, ""),
        // The words are compared as they are, spaces included.
        failed(1, &format!(" {HEAD_CHANGED}"), ""),
        failed(1, &format!("{HEAD_CHANGED} "), ""),
        failed(1, &format!("\t{HEAD_CHANGED}\n"), ""),
        failed(1, &format!("\n{HEAD_CHANGED}"), ""),
        failed(1, &format!(" {policy}"), ""),
        failed(1, &format!("{policy} "), ""),
        failed(1, &format!("\n{policy}"), ""),
        failed(1, &format!(" {}", REFUSED[0]), ""),
        failed(1, &format!("{} ", REFUSED[0]), ""),
        failed(1, &format!(" {}", REFUSED[1]), ""),
        failed(1, &REFUSED[1].replacen('\n', " \n", 1), ""),
        // The rules, but of something else than the merge, or cut off.
        failed(1, &REFUSED[1].replace("mergeP", "enqueueP"), ""),
        failed(1, "GraphQL: Repository rule violations found", ""),
        failed(1, &format!("{} And more.", REFUSED[1]), ""),
        failed(1, &REFUSED[1].replacen('\n', ". ", 2), ""),
        failed(1, &format!("sent\n{}", REFUSED[1]), ""),
        failed(1, "", REFUSED[1]),
        failed(2, REFUSED[1], ""),
        failed(1, &REFUSED[0].replace("At least 1", "At least 2"), ""),
        // Refused, but it can also mean that another merge is under way.
        failed(
            1,
            "GraphQL: Merge already in progress (mergePullRequest)",
            "",
        ),
        failed(
            1,
            "GraphQL: Pull Request is not mergeable (mergePullRequest)",
            "",
        ),
        Ok(CommandOutput {
            exit_code: None,
            stdout: String::new(),
            stderr: policy.clone(),
        }),
        Err(PortError::Unavailable(policy.clone())),
    ];
    for end in unclear {
        for head in [HEAD, OTHER] {
            let look = shown(|p| p["head"]["sha"] = json!(head));
            let answers = vec![end.clone(), look];
            let (result, calls) = apply(token(), answers.clone());
            assert!(is_unavailable(&result), "{end:?}: {result:?}");
            assert_eq!(calls.len(), 1, "{end:?}");
            let mut engine = Engine::new();
            let (outcome, _) = engine.run(seen(), answers);
            assert_eq!(outcome, Ok(ExecutorOutcome::Reconcile), "{end:?}");
            assert!(engine.is_in_flight(), "{end:?}");
        }
    }

    // It says so, but what is shown afterwards is not the same pull request, still open.
    let looks = |head: &str| {
        let head = json!(head);
        let shown = |change: &dyn Fn(&mut Value)| {
            shown(|p| {
                p["head"]["sha"] = head.clone();
                change(p);
            })
        };
        [
            shown(&|p| p["state"] = json!("closed")),
            shown(&|p| p["merged"] = json!(true)),
            shown(&|p| p["merged"] = json!(null)),
            shown(&|p| p["number"] = json!(8)),
            shown(&|p| p["base"]["repo"]["full_name"] = json!("example/other")),
            ended(Some(0), pull()),
            ended(Some(0), ""),
            ended(Some(1), open_for(&token())),
            ended(None, open_for(&token())),
            Err(PortError::Unavailable(HOSTILE.into())),
            Err(PortError::Rejected(HOSTILE.into())),
        ]
    };
    let moved = shown(|p| p["head"]["sha"] = json!(OTHER));
    let contradiction = (policy.as_str(), moved);
    let told = [(policy.as_str(), HEAD), (HEAD_CHANGED, OTHER)];
    let told = told.map(|(said, head)| looks(head).map(|look| (said, look)));
    for (said, look) in told.into_iter().flatten().chain([contradiction]) {
        let (result, calls) = apply(token(), vec![failed(1, said, ""), look.clone()]);
        assert!(is_unavailable(&result), "{said} {look:?}: {result:?}");
        assert_eq!(calls.len(), 2, "{said} {look:?}");
    }
}

/// Both adapters on one fake runner: once it is merged, the reader shows the same merge as
/// the receipt. The checks after the merge have no source yet, so it is not settled.
#[test]
fn s_p3_03_11_reader_shows_the_merge_of_the_receipt() {
    let (receipt, _) = apply(token(), merged());
    let receipt = receipt.unwrap();
    let answers = vec![ended(Some(0), pull()); 5];
    let runner = FakeCommandRunner::new(answers);
    let secrets = FakeSecretSource::with_secret(SECRET);
    let request = qualified_merge_snapshot().request;
    let status = GitHubStatus::new(&runner, &secrets, EvidenceSources::default()).status(&request);
    let status = status.unwrap();
    let expected = RemoteState::Applied {
        external_operation_id: receipt.external_operation_id,
        result_ref: receipt.merge_sha,
        target: receipt.target,
    };
    assert_eq!(status.remote, expected);
    assert_eq!(status.head_sha.as_deref(), Some(HEAD));
    assert_eq!(status.post_merge, GateState::Unknown);
}

// --- What it could send at all -------------------------------------------------------------

/// Everything that looks like an option, and the verbs, as they are written in the source.
fn options_and_verbs(tokens: &[Token]) -> Vec<&str> {
    let literals = tokens.iter().filter(|t| t.kind == Kind::Literal);
    let literals = literals.map(|t| t.text.as_str());
    let is_verb = |t: &str| t.len() > 2 && t.chars().all(|c| c.is_ascii_uppercase());
    let mut found: Vec<&str> = literals
        .filter(|t| t.starts_with('-') || is_verb(t))
        .collect();
    found.sort_unstable();
    found
}

#[test]
fn s_p3_03_3_merge_adapter_has_one_narrow_command() {
    let files = source_files();
    let merger = files.iter().find(|(f, _)| f == "adapters/github/merge.rs");
    let (_, tokens) = merger.expect("the executor");
    let expected = [
        "--header",
        "--header",
        "--hostname",
        "--match-head-commit",
        "--method",
        "--repo",
        "--squash",
        "GET",
    ];
    assert_eq!(options_and_verbs(tokens), expected);
    let count = |text: &str| tokens.iter().filter(|t| t.text == text).count();
    // One merge, one read, and one place that calls the program for both.
    let names = ["gh", "pr", "merge", "api", "run"].map(count);
    assert_eq!(names, [1, 1, 1, 1, 1]);
    assert_eq!(count("runner"), 4);
}
