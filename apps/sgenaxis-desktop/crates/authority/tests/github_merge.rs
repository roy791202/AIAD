//! What the designated merge executor asks for and what it makes of recorded answers.
//! Nothing here starts a program, connects anywhere or merges anything.
mod support;

use eluslot_authority::adapters::certification_fake::FakeCertification;
use eluslot_authority::adapters::clock_fixed::FixedClock;
use eluslot_authority::adapters::command_fake::{
    CommandAnswer, FakeCommandRunner, RecordedCommand,
};
use eluslot_authority::adapters::github::merge::GitHubMergeExecutor;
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

/// The pull request as it is shown once it was merged.
fn pull() -> Value {
    json!({
        "number": 7, "state": "closed", "merged": true, "merge_commit_sha": MERGED,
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

fn apply_with(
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

    fn run(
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
    let target = "--delete-branch";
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
        ended(Some(2), ""),
        ended(Some(4), "authentication required"),
        ended(Some(-1), ""),
        Err(PortError::Unavailable(HOSTILE.into())),
    ];
    for end in ends {
        let answers = vec![end.clone(), ended(Some(0), pull())];
        let (result, calls) = apply(token(), answers.clone());
        assert!(matches!(result, Err(PortError::Unavailable(_))), "{end:?}");
        assert_eq!(calls, [merge_command("example/repo", "7", HEAD)], "{end:?}");

        let mut engine = Engine::new();
        let (outcome, calls) = engine.run(seen(), answers);
        assert_eq!(outcome, Ok(ExecutorOutcome::Reconcile), "{end:?}");
        assert_eq!(calls.len(), 1, "{end:?}");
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
