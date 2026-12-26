//! PD-ALERT-GITHUB-01 adapter unit tests (no network: `gh` is replaced by a stub runner).
use eluslot_alert_monitor::adapters::github::{
    FakeGitHub, FakeScenario, GhCliGitHub, GhRunner, ProcessGhRunner,
};
use eluslot_alert_monitor::ports::{CiState, GitHubStatusPort, PortError};
use std::cell::RefCell;
use std::time::{Duration, Instant};

const TOKEN: &str = "ghp_SECRETTOKEN1234567890";

/// Stub `gh`: answers by the first two args ("pr list" / "run list"), records all args.
struct StubGh {
    pr: Result<String, String>,
    run: Result<String, String>,
    seen: RefCell<Vec<String>>,
}

impl StubGh {
    fn new(pr: Result<&str, &str>, run: Result<&str, &str>) -> Self {
        let own = |r: Result<&str, &str>| r.map(String::from).map_err(String::from);
        Self {
            pr: own(pr),
            run: own(run),
            seen: RefCell::new(Vec::new()),
        }
    }
}

impl GhRunner for StubGh {
    fn run(&self, args: &[&str], _token: &str) -> Result<String, String> {
        self.seen
            .borrow_mut()
            .extend(args.iter().map(|a| a.to_string()));
        if args.first() == Some(&"pr") {
            self.pr.clone()
        } else {
            self.run.clone()
        }
    }
}

fn adapter(stub: StubGh) -> GhCliGitHub<StubGh> {
    GhCliGitHub::new(stub, Some(TOKEN.to_string()))
}

fn pr_json(merged: bool, checks: &str) -> String {
    let merged_at = if merged {
        "\"2026-12-20T00:00:00Z\""
    } else {
        "null"
    };
    let merge_commit = if merged {
        "{\"oid\":\"abc123\"}"
    } else {
        "null"
    };
    format!(
        "[{{\"number\":42,\"state\":\"{}\",\"mergedAt\":{merged_at},\"mergeCommit\":{merge_commit},\"author\":{{\"login\":\"alice\"}},\"statusCheckRollup\":[{checks}]}}]",
        if merged { "MERGED" } else { "OPEN" }
    )
}

const RUNNING_CHECK: &str =
    "{\"__typename\":\"CheckRun\",\"status\":\"IN_PROGRESS\",\"conclusion\":\"\"}";
const GREEN_CHECK: &str =
    "{\"__typename\":\"CheckRun\",\"status\":\"COMPLETED\",\"conclusion\":\"SUCCESS\"}";
const RED_CHECK: &str =
    "{\"__typename\":\"CheckRun\",\"status\":\"COMPLETED\",\"conclusion\":\"FAILURE\"}";

#[test]
fn should_map_in_progress_check_to_running_with_owner() {
    let pr = pr_json(false, RUNNING_CHECK);
    let gh = adapter(StubGh::new(Ok(&pr), Ok("[]")));
    let s = gh.ci_status("feature/x").expect("status");
    assert_eq!(s.ci, CiState::Running);
    assert_eq!(s.pr_number, Some(42));
    assert!(!s.pr_merged);
    assert_eq!(s.main_ci_after_merge, None);
    assert_eq!(s.branch_owner.as_deref(), Some("alice"));
}

#[test]
fn should_map_all_success_to_green_and_any_failure_to_red() {
    let green = pr_json(false, &format!("{GREEN_CHECK},{GREEN_CHECK}"));
    let gh = adapter(StubGh::new(Ok(&green), Ok("[]")));
    assert_eq!(gh.ci_status("b").expect("green").ci, CiState::Green);
    let red = pr_json(false, &format!("{GREEN_CHECK},{RED_CHECK}"));
    let gh = adapter(StubGh::new(Ok(&red), Ok("[]")));
    assert_eq!(gh.ci_status("b").expect("red").ci, CiState::Red);
}

#[test]
fn should_report_none_when_branch_has_no_pr() {
    let gh = adapter(StubGh::new(Ok("[]"), Ok("[]")));
    let s = gh.ci_status("feature/none").expect("status");
    assert_eq!(s.ci, CiState::None);
    assert_eq!(s.pr_number, None);
    assert_eq!(s.branch_owner, None);
}

#[test]
fn should_report_main_red_after_merge() {
    let pr = pr_json(true, GREEN_CHECK);
    let run = "[{\"status\":\"completed\",\"conclusion\":\"failure\"}]";
    let gh = adapter(StubGh::new(Ok(&pr), Ok(run)));
    let s = gh.ci_status("b").expect("status");
    assert!(s.pr_merged);
    assert_eq!(s.main_ci_after_merge, Some(CiState::Red));
}

#[test]
fn should_report_main_running_after_merge_and_none_when_no_run() {
    let pr = pr_json(true, GREEN_CHECK);
    let run = "[{\"status\":\"in_progress\",\"conclusion\":\"\"}]";
    let gh = adapter(StubGh::new(Ok(&pr), Ok(run)));
    assert_eq!(
        gh.ci_status("b").expect("s").main_ci_after_merge,
        Some(CiState::Running)
    );
    let gh = adapter(StubGh::new(Ok(&pr), Ok("[]")));
    assert_eq!(
        gh.ci_status("b").expect("s").main_ci_after_merge,
        Some(CiState::None)
    );
}

#[test]
fn should_be_unavailable_without_token_and_never_call_gh() {
    let stub = StubGh::new(Ok("[]"), Ok("[]"));
    let gh = GhCliGitHub::new(stub, None);
    assert!(matches!(gh.ci_status("b"), Err(PortError::Unavailable(_))));
    let empty = GhCliGitHub::new(StubGh::new(Ok("[]"), Ok("[]")), Some(String::new()));
    assert!(matches!(
        empty.ci_status("b"),
        Err(PortError::Unavailable(_))
    ));
}

#[test]
fn should_be_unavailable_not_panic_on_gh_failure_or_bad_json() {
    let gh = adapter(StubGh::new(Err("network down"), Ok("[]")));
    assert!(matches!(gh.ci_status("b"), Err(PortError::Unavailable(_))));
    let gh = adapter(StubGh::new(Ok("not json {"), Ok("[]")));
    assert!(matches!(gh.ci_status("b"), Err(PortError::Unavailable(_))));
    let merged = pr_json(true, GREEN_CHECK);
    let gh = adapter(StubGh::new(Ok(&merged), Err("run list failed")));
    assert!(matches!(gh.ci_status("b"), Err(PortError::Unavailable(_))));
}

#[test]
fn should_not_leak_token_in_errors_args_or_debug() {
    let leaky = format!("HTTP 401: bad credentials for {TOKEN}");
    let stub = StubGh::new(Err(&leaky), Ok("[]"));
    let gh = adapter(stub);
    let err = gh.ci_status("b").expect_err("unavailable");
    assert!(!err.to_string().contains(TOKEN), "Display leaked: {err}");
    assert!(!format!("{err:?}").contains(TOKEN), "Debug leaked");
    assert!(!format!("{gh:?}").contains(TOKEN), "adapter Debug leaked");
    // token travels via env of the child only, never in argv
    let ok = pr_json(false, GREEN_CHECK);
    let gh = adapter(StubGh::new(Ok(&ok), Ok("[]")));
    let s = gh.ci_status("b").expect("status");
    assert!(!format!("{s:?}").contains(TOKEN));
    // (stub records argv)
}

#[test]
fn should_keep_token_out_of_gh_argv() {
    let ok = pr_json(true, GREEN_CHECK);
    let stub = StubGh::new(Ok(&ok), Ok("[]"));
    let gh = adapter(stub);
    let _ = gh.ci_status("feature/x");
    // reach into stub through a fresh run to assert recorded argv
    let seen = gh.runner().seen.borrow().join(" ");
    assert!(!seen.contains(TOKEN));
    assert!(seen.contains("feature/x"));
}

#[test]
fn should_fake_map_each_scenario_like_06_fixture() {
    let mut f = FakeGitHub::new();
    f.set("run", FakeScenario::Running)
        .set("none", FakeScenario::None)
        .set("red", FakeScenario::MainRedAfterMerge)
        .set("down", FakeScenario::Unavailable);
    assert_eq!(f.ci_status("run").expect("run").ci, CiState::Running);
    assert_eq!(f.ci_status("none").expect("none").ci, CiState::None);
    let red = f.ci_status("red").expect("red");
    assert!(red.pr_merged);
    assert_eq!(red.main_ci_after_merge, Some(CiState::Red));
    assert!(matches!(
        f.ci_status("down"),
        Err(PortError::Unavailable(_))
    ));
    // unknown branch: no PR
    assert_eq!(f.ci_status("other").expect("other").ci, CiState::None);
}

#[test]
fn should_fake_not_leak_token_when_unavailable() {
    let mut f = FakeGitHub::new().with_token(TOKEN);
    f.set("down", FakeScenario::Unavailable);
    let err = f.ci_status("down").expect_err("unavailable");
    assert!(!err.to_string().contains(TOKEN));
    assert!(!format!("{f:?}").contains(TOKEN));
}

// ---- PD-ALERT-RUNTICK-M2-01: query by PR number ----

fn pr_object(checks: &str) -> String {
    let list = pr_json(false, checks);
    list[1..list.len() - 1].to_string()
}

fn repo_adapter(stub: StubGh) -> GhCliGitHub<StubGh> {
    adapter(stub).with_repo("owner/name")
}

#[test]
fn should_query_a_pr_by_number_in_the_configured_repo() {
    let pr = pr_object(GREEN_CHECK);
    let gh = repo_adapter(StubGh::new(Ok(&pr), Ok("[]")));
    assert_eq!(gh.repo(), "owner/name");
    let s = gh.pr_status(42).expect("status");
    assert_eq!(
        (s.pr_number, s.ci, s.checks_running),
        (Some(42), CiState::Green, false)
    );
    let seen = gh.runner().seen.borrow().join(" ");
    assert!(
        seen.starts_with("pr view 42 --repo owner/name --json "),
        "{seen}"
    );
    assert!(!seen.contains(TOKEN));
}

/// The stall signal does not use `main` CI, so it is not asked for.
#[test]
fn should_not_read_main_ci_for_a_merged_pr() {
    let list = pr_json(true, GREEN_CHECK);
    let run = "[{\"status\":\"completed\",\"conclusion\":\"failure\"}]";
    let gh = repo_adapter(StubGh::new(Ok(&list[1..list.len() - 1]), Ok(run)));
    let s = gh.pr_status(42).expect("status");
    assert!(s.pr_merged);
    assert_eq!(s.main_ci_after_merge, None);
    let seen = gh.runner().seen.borrow().join(" ");
    assert!(!seen.contains("run list"), "{seen}");
}

#[test]
fn should_flag_running_checks_without_changing_the_folded_ci() {
    let checks = format!("{RED_CHECK},{RUNNING_CHECK}");
    let pr = pr_object(&checks);
    let s = repo_adapter(StubGh::new(Ok(&pr), Ok("[]")))
        .pr_status(42)
        .expect("status");
    assert_eq!((s.ci, s.checks_running), (CiState::Red, true));
    let list = pr_json(false, &checks);
    let s = adapter(StubGh::new(Ok(&list), Ok("[]")))
        .ci_status("b")
        .expect("status");
    assert_eq!((s.ci, s.checks_running), (CiState::Red, true));
    let done = pr_object(&format!("{RED_CHECK},{GREEN_CHECK}"));
    let s = repo_adapter(StubGh::new(Ok(&done), Ok("[]")))
        .pr_status(42)
        .expect("status");
    assert!(!s.checks_running);
}

#[test]
fn should_reject_only_the_pr_that_cannot_be_read() {
    let gh = repo_adapter(StubGh::new(
        Err("GraphQL: Could not resolve to a PullRequest with the number of 42."),
        Ok("[]"),
    ));
    assert!(matches!(gh.pr_status(42), Err(PortError::Rejected(_))));
    let other = pr_object(GREEN_CHECK);
    for bad in [
        "not json {",
        "{}",
        "{\"number\":42}",
        "{\"number\":42,\"statusCheckRollup\":7}",
    ] {
        let gh = repo_adapter(StubGh::new(Ok(bad), Ok("[]")));
        assert!(
            matches!(gh.pr_status(42), Err(PortError::Rejected(_))),
            "{bad}"
        );
    }
    // An answer about another PR is not an answer.
    let gh = repo_adapter(StubGh::new(Ok(&other), Ok("[]")));
    assert!(matches!(gh.pr_status(7), Err(PortError::Rejected(_))));
}

#[test]
fn should_be_unavailable_for_failures_that_affect_every_pr() {
    for failure in [
        "gh timed out".to_string(),
        "HTTP 403: API rate limit exceeded".to_string(),
        format!("HTTP 401: bad credentials {TOKEN}"),
    ] {
        let gh = repo_adapter(StubGh::new(Err(&failure), Ok("[]")));
        let err = gh.pr_status(42).expect_err("unavailable");
        assert!(matches!(err, PortError::Unavailable(_)), "{err}");
        assert!(!format!("{err} {err:?}").contains(TOKEN));
    }
    let no_repo = adapter(StubGh::new(Ok("{}"), Ok("[]")));
    assert!(matches!(
        no_repo.pr_status(42),
        Err(PortError::Unavailable(_))
    ));
    assert!(
        no_repo.runner().seen.borrow().is_empty(),
        "no repo, no call"
    );
}

const UNRECOGNISED: [&str; 12] = [
    "null",
    "5",
    "\"SUCCESS\"",
    "{}",
    "{\"status\":\"COMPLETED\"}",
    "{\"status\":\"COMPLETED\",\"conclusion\":\"\"}",
    "{\"status\":\"COMPLETED\",\"conclusion\":null}",
    "{\"conclusion\":\"SUCCESS\"}",
    "{\"state\":\"\"}",
    "{\"state\":\"SOMETHING_NEW\"}",
    "{\"status\":\"COMPLETED\",\"conclusion\":\"SOMETHING_NEW\"}",
    "{\"status\":\"SOMETHING_NEW\"}",
];

fn answer_for(checks: &str) -> Result<eluslot_alert_monitor::ports::GitHubStatus, PortError> {
    let pr = pr_object(checks);
    repo_adapter(StubGh::new(Ok(&pr), Ok("[]"))).pr_status(42)
}

#[test]
fn should_not_guess_when_a_check_cannot_be_recognised() {
    for odd in UNRECOGNISED {
        for checks in [
            odd.to_string(),
            format!("{GREEN_CHECK},{odd}"),
            format!("{odd},{RED_CHECK}"),
        ] {
            let got = answer_for(&checks);
            assert!(
                matches!(got, Err(PortError::Rejected(_))),
                "{checks}: {got:?}"
            );
        }
    }
    let gh = repo_adapter(StubGh::new(
        Ok("{\"number\":42,\"statusCheckRollup\":null}"),
        Ok("[]"),
    ));
    assert!(matches!(gh.pr_status(42), Err(PortError::Rejected(_))));
}

#[test]
fn should_still_report_running_beside_an_unrecognised_check() {
    for odd in UNRECOGNISED {
        let s = answer_for(&format!("{odd},{RUNNING_CHECK}")).expect(odd);
        assert!(s.checks_running, "{odd}");
    }
}

#[test]
fn should_recognise_the_known_check_values() {
    let run = |status: &str, conclusion: &str| {
        format!("{{\"status\":\"{status}\",\"conclusion\":\"{conclusion}\"}}")
    };
    for status in ["QUEUED", "IN_PROGRESS", "WAITING", "PENDING", "REQUESTED"] {
        assert!(answer_for(&run(status, "")).expect(status).checks_running);
    }
    for conclusion in [
        "SUCCESS",
        "NEUTRAL",
        "SKIPPED",
        "FAILURE",
        "CANCELLED",
        "TIMED_OUT",
        "ACTION_REQUIRED",
        "STARTUP_FAILURE",
        "STALE",
    ] {
        let s = answer_for(&run("COMPLETED", conclusion)).expect(conclusion);
        assert!(!s.checks_running, "{conclusion}");
    }
    for state in ["SUCCESS", "FAILURE", "ERROR", "PENDING", "EXPECTED"] {
        let s = answer_for(&format!("{{\"state\":\"{state}\"}}")).expect(state);
        assert_eq!(s.checks_running, state == "PENDING" || state == "EXPECTED");
    }
    let none = answer_for("").expect("no checks");
    assert_eq!((none.ci, none.checks_running), (CiState::None, false));
}

#[test]
fn should_tell_an_outage_from_a_failure_it_cannot_classify() {
    let failing = |message: &str| {
        repo_adapter(StubGh::new(Err(message), Ok("[]")))
            .pr_status(42)
            .expect_err(message)
    };
    for outage in [
        "gh could not be started: NotFound",
        "gh timed out",
        "To get started with GitHub CLI, please run:  gh auth login",
        "HTTP 401: Bad credentials",
        "HTTP 403: Resource not accessible by integration",
        "GraphQL: API rate limit exceeded for user",
        "GraphQL: Could not resolve to a Repository with the name 'owner/name'.",
        "error connecting to api.github.com",
        "Post \"https://api.github.com/graphql\": dial tcp: lookup api.github.com: no such host",
        "HTTP 502: Bad Gateway",
    ] {
        let err = failing(outage);
        assert!(matches!(err, PortError::Unavailable(_)), "{outage}: {err}");
    }
    let odd = failing(&format!("something went sideways {TOKEN}"));
    assert!(matches!(odd, PortError::Unclassified(_)), "{odd}");
    assert!(!format!("{odd} {odd:?}").contains(TOKEN));
}

fn failure_of(message: &str) -> PortError {
    repo_adapter(StubGh::new(Err(message), Ok("[]")))
        .pr_status(42)
        .expect_err(message)
}

#[test]
fn should_recognise_broken_connections_and_server_errors_as_an_outage() {
    let api = "https://api.github.com/graphql";
    let mut outages = vec![
        format!(
            "Post \"{api}\": read tcp 10.0.0.2:5000->140.82.0.1:443: wsarecv: An existing \
             connection was forcibly closed by the remote host."
        ),
        format!("Post \"{api}\": unexpected EOF"),
        format!(
            "Post \"{api}\": tls: failed to verify certificate: x509: certificate signed by \
             unknown authority"
        ),
        format!("Post \"{api}\": context deadline exceeded (Client.Timeout exceeded)"),
        "HTTP 520".to_string(),
        "non-200 OK status code: 520  body: \"\"".to_string(),
    ];
    outages.extend([500, 501, 502, 503, 504, 520, 599].map(|n| format!("HTTP {n}: odd ({api})")));
    for outage in outages {
        let err = failure_of(&outage);
        assert!(matches!(err, PortError::Unavailable(_)), "{outage}: {err}");
    }
}

/// Neither a 404 nor digits or names inside its address speak for GitHub as a whole.
#[test]
fn should_not_take_one_missing_pr_for_an_outage() {
    for single in [
        "HTTP 404: Not Found (https://api.github.com/repos/owner/name/pulls/42)",
        "HTTP 404: Not Found (https://api.github.com/repos/owner/name/pulls/520)",
        "HTTP 404: Not Found (https://api.github.com/repos/owner/x509-authentication/pulls/42)",
        "HTTP 422: Unprocessable (https://api.github.com/repos/owner/x509/pulls/500)",
        "HTTP 5: odd",
        "HTTP 5000: odd",
    ] {
        let err = failure_of(single);
        assert!(matches!(err, PortError::Unclassified(_)), "{single}: {err}");
    }
    let err = failure_of("GraphQL: Could not resolve to a PullRequest with the number of 520.");
    assert!(matches!(err, PortError::Rejected(_)), "{err}");
}

#[test]
fn should_hand_the_remaining_time_to_the_runner() {
    struct Limited(RefCell<Vec<Duration>>);
    impl GhRunner for Limited {
        fn run(&self, _: &[&str], _: &str) -> Result<String, String> {
            panic!("called without a limit")
        }
        fn run_within(&self, _: &[&str], _: &str, limit: Duration) -> Result<String, String> {
            self.0.borrow_mut().push(limit);
            Err("gh timed out".into())
        }
    }
    let runner = Limited(RefCell::default());
    let gh = GhCliGitHub::new(runner, Some(TOKEN.into())).with_repo("owner/name");
    let left = Duration::from_secs(7);
    assert!(gh.pr_status_within(42, left).is_err());
    assert_eq!(*gh.runner().0.borrow(), vec![left]);
}

const HANG: &str = "ALERT_FAKE_GH_HANGS";

/// Not a check of its own: a copy of this test binary plays a `gh` that hangs.
#[test]
fn fake_gh_that_hangs() {
    if std::env::var_os(HANG).is_some_and(|dir| {
        std::env::current_exe().is_ok_and(|exe| exe.starts_with(std::path::Path::new(&dir)))
    }) {
        std::thread::sleep(Duration::from_secs(10));
    }
}

#[test]
fn should_end_a_real_gh_process_at_the_remaining_time() {
    let dir = std::env::temp_dir().join(format!("alert-fake-gh-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let gh = dir.join(format!("gh{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(std::env::current_exe().unwrap(), &gh).unwrap();
    // First on PATH; no other test in this binary starts a process.
    let old = std::env::var_os("PATH").unwrap_or_default();
    let dirs = std::iter::once(dir.clone()).chain(std::env::split_paths(&old));
    std::env::set_var("PATH", std::env::join_paths(dirs).unwrap());
    std::env::set_var(HANG, &dir);

    let start = Instant::now();
    let args = ["--exact", "fake_gh_that_hangs"];
    let result = ProcessGhRunner.run_within(&args, TOKEN, Duration::from_millis(500));
    let took = start.elapsed();
    // The ended process may hold its file for a moment.
    for _ in 0..50 {
        if std::fs::remove_dir_all(&dir).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(result, Err("gh timed out".to_string()));
    assert!(took < Duration::from_secs(5), "{took:?}");
}
