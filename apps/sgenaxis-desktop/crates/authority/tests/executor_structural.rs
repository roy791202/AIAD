//! Which merge executors there are: the fake, and the one designated for GitHub.
mod support;

use eluslot_authority::adapters::github::merge::GitHubMergeExecutor;
use eluslot_authority::adapters::merge_fake::{FakeMergeExecutor, MergeAnswer, MergeCall};
use eluslot_authority::core::contracts::*;
use eluslot_authority::core::evaluator::authorize;
use eluslot_authority::ports::{MergeExecutorPort, MergeReceipt, PortError};
use support::source::{layer, source_files, starts_with, tokenize, Kind, SourceFile, Token};
use support::{qualified_merge_snapshot, HEAD};

const OTHER_HEAD: &str = "2222222222222222222222222222222222222222";

/// Letters, so that a comparison that ignores their case shows.
const LETTERS: &str = "abcdefabcdefabcdefabcdefabcdefabcdefabcd";

/// A token, handed out the only way there is.
fn token() -> AuthorizedMerge {
    token_for(HEAD, "develop")
}

fn token_for(head: &str, target: &str) -> AuthorizedMerge {
    let mut snapshot = qualified_merge_snapshot();
    snapshot.request.head_sha = Some(head.into());
    snapshot.request.target = target.into();
    snapshot.grant.as_mut().unwrap().target = target.into();
    let platform = snapshot.platform.as_mut().unwrap();
    platform.head_sha = Some(head.into());
    platform.target = Some(target.into());
    for gate in [
        &mut platform.ci,
        &mut platform.acceptance,
        &mut platform.review,
        &mut platform.security,
        &mut platform.protection,
        &mut platform.no_conflicts,
    ] {
        gate.head_sha = Some(head.into());
    }
    match authorize(&snapshot) {
        Authorization::Authorized {
            operation: AuthorizedOperation::Merge(token),
            ..
        } => token,
        other => panic!("not authorized: {other:?}"),
    }
}

fn wrong_receipt() -> MergeReceipt {
    MergeReceipt {
        merge_sha: OTHER_HEAD.into(),
        target: "main".into(),
        external_operation_id: "fake-other".into(),
    }
}

fn expected_call() -> MergeCall {
    MergeCall {
        repository: "example/repo".into(),
        pr_number: 7,
        expected_head_sha: HEAD.into(),
        target: "develop".into(),
    }
}

// --- 04-2: nothing else can merge ----------------------------------------------------

/// All there may be (D-P3-6). The type of each is checked below as well.
const DESIGNATED: [&str; 2] = [
    "adapters/github/merge.rs: GitHubMergeExecutor<'_>",
    "adapters/merge_fake.rs: FakeMergeExecutor",
];

/// Types that implement the merge port, as `file: type`.
fn merge_executors(file: &str, tokens: &[Token]) -> Vec<String> {
    let after_name = |i: usize| &tokens[i + 1..];
    (0..tokens.len())
        .filter(|i| tokens[*i].is("MergeExecutorPort") && starts_with(after_name(*i), &["for"]))
        .map(|i| {
            let name = after_name(i)[1..].iter().take_while(|t| !t.is("{"));
            let name: String = name.map(|t| t.text.as_str()).collect();
            format!("{file}: {name}")
        })
        .collect()
}

fn all_merge_executors(files: &[SourceFile]) -> Vec<String> {
    let found = files.iter().flat_map(|(f, t)| merge_executors(f, t));
    let mut found: Vec<String> = found.collect();
    found.sort();
    found
}

/// Ways out of the process. `tests/layering.rs` covers `std::net` and `std::process` in
/// every spelling; this adds the names a remote adapter would need.
fn remote_access(file: &str, tokens: &[Token]) -> Vec<String> {
    const NAMES: [&str; 8] = [
        "net",
        "process",
        "Command",
        "TcpStream",
        "UdpSocket",
        "reqwest",
        "ureq",
        "extern",
    ];
    let is_remote = |t: &&Token| match t.kind {
        Kind::Ident => NAMES.contains(&t.text.as_str()),
        Kind::Literal => t.text.contains("://"),
        Kind::Punct => false,
    };
    let hits = tokens.iter().filter(is_remote);
    hits.map(|t| format!("{file}:{}: {}", t.line, t.text))
        .collect()
}

#[test]
fn s_da_04_2_executors_are_a_named_list_structural() {
    // The token is all the port can be told: no flag, no option.
    type ApplyMerge =
        fn(&mut FakeMergeExecutor, AuthorizedMerge) -> Result<MergeReceipt, PortError>;
    let _: ApplyMerge = <FakeMergeExecutor as MergeExecutorPort>::apply_merge;

    type Designated = for<'a, 'b> fn(
        &'a mut GitHubMergeExecutor<'b>,
        AuthorizedMerge,
    ) -> Result<MergeReceipt, PortError>;
    let _: Designated = |executor, operation| executor.apply_merge(operation);

    let files = source_files();
    assert_eq!(all_merge_executors(&files), DESIGNATED);
    let adapters = files.iter().filter(|(file, _)| layer(file) == "adapters");
    let hits: Vec<String> = adapters.flat_map(|(f, t)| remote_access(f, t)).collect();
    assert!(hits.is_empty(), "{hits:#?}");
}

#[test]
fn s_p3_06_7_designated_executors() {
    let files = source_files();
    assert_eq!(all_merge_executors(&files), DESIGNATED);
    // One fewer.
    for missing in ["adapters/github/merge.rs", "adapters/merge_fake.rs"] {
        let rest = files.iter().filter(|(file, _)| file != missing);
        let rest: Vec<SourceFile> = rest.cloned().collect();
        assert_eq!(all_merge_executors(&rest).len(), 1, "{missing}");
    }
    // One more, wherever it is, or the same name in another file.
    for (file, code) in [
        ("adapters/other.rs", "impl MergeExecutorPort for Other { }"),
        (
            "adapters/github/merge.rs",
            "impl ports::MergeExecutorPort for Other<'_> { }",
        ),
        (
            "adapters/github/other.rs",
            "impl MergeExecutorPort for GitHubMergeExecutor<'_> { }",
        ),
        ("app/other.rs", "impl MergeExecutorPort for Other { }"),
    ] {
        let mut more = files.clone();
        more.push((file.into(), tokenize(code)));
        assert_ne!(all_merge_executors(&more), DESIGNATED, "{file}: {code}");
    }
}

#[test]
fn should_catch_another_executor_or_a_way_out() {
    for code in [
        "impl MergeExecutorPort for GitHub { }",
        "impl<T> crate::ports::MergeExecutorPort for Box<T> { }",
    ] {
        assert_eq!(
            merge_executors("adapters/x.rs", &tokenize(code)).len(),
            1,
            "{code}"
        );
    }
    for code in [
        "use std::{fmt, net::TcpStream};",
        "std::process::exit(1);",
        "Command::new(\"gh\");",
        "let u = \"https://api.github.com\";",
        "extern crate reqwest;",
    ] {
        assert!(
            !remote_access("adapters/x.rs", &tokenize(code)).is_empty(),
            "{code}"
        );
    }
    let harmless = "// std::net\nuse crate::ports::MergeExecutorPort; fn processed(network: u8) {}";
    assert!(merge_executors("adapters/x.rs", &tokenize(harmless)).is_empty());
    assert!(remote_access("adapters/x.rs", &tokenize(harmless)).is_empty());
}

// --- What the later tickets rely on --------------------------------------------------

#[test]
fn s_da_04_1_fake_records_and_reports_the_merge() {
    let mut executor = FakeMergeExecutor::new(HEAD);
    assert!(executor.calls().is_empty() && executor.merged().is_empty());
    let first = executor.apply_merge(token()).unwrap();
    assert_eq!(first.target, "develop");
    assert_eq!(first.merge_sha.len(), 40);
    assert!(first.merge_sha.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_ne!(first.merge_sha, HEAD);
    assert!(first.external_operation_id.starts_with("fake-"));
    assert_eq!(executor.calls(), [expected_call()]);
    assert_eq!(executor.merged(), [expected_call()]);

    // A caller that merges twice is not covered up, and the two can be told apart.
    let second = executor.apply_merge(token()).unwrap();
    assert_eq!(executor.merged().len(), 2);
    assert_ne!(first.merge_sha, second.merge_sha);
    assert_ne!(first.external_operation_id, second.external_operation_id);
    // The first receipt is always the same, so a platform fake can be set up for it.
    let again = FakeMergeExecutor::new(HEAD).apply_merge(token());
    assert_eq!(again, Ok(first));
}

#[test]
fn s_da_04_4_fake_refuses_another_head() {
    let answers = [
        MergeAnswer::Merge,
        MergeAnswer::Reject,
        MergeAnswer::UnavailableNotMerged,
        MergeAnswer::UnavailableMerged,
        MergeAnswer::Report(wrong_receipt()),
    ];
    for answer in answers {
        for head in [OTHER_HEAD, "", &HEAD[..7]] {
            let mut executor = FakeMergeExecutor::new(HEAD);
            executor.set_answer(answer.clone());
            executor.set_head_sha(head);
            let result = executor.apply_merge(token());
            assert!(
                matches!(result, Err(PortError::Rejected(_))),
                "{answer:?}, {head:?}"
            );
            assert_eq!(executor.calls(), [expected_call()]);
            assert_eq!(executor.merged(), [], "{answer:?}, {head:?}");
        }
    }
}

#[test]
fn s_da_04_5_fake_can_refuse_or_leave_the_result_unknown() {
    for (answer, is_rejected, merges) in [
        (MergeAnswer::Reject, true, 0),
        (MergeAnswer::UnavailableNotMerged, false, 0),
        (MergeAnswer::UnavailableMerged, false, 1),
    ] {
        let mut executor = FakeMergeExecutor::new(HEAD);
        executor.set_answer(answer.clone());
        let error = executor.apply_merge(token()).unwrap_err();
        assert_eq!(
            matches!(error, PortError::Rejected(_)),
            is_rejected,
            "{answer:?}"
        );
        assert_eq!(executor.calls(), [expected_call()], "{answer:?}");
        assert_eq!(executor.merged().len(), merges, "{answer:?}");
        // Back to normal once the answer is changed.
        executor.set_answer(MergeAnswer::Merge);
        assert!(executor.apply_merge(token()).is_ok());
        assert_eq!(executor.merged().len(), merges + 1);
    }
}

/// The caller must not learn from the text which of the two it was.
#[test]
fn s_da_04_5_fake_unknown_results_look_the_same() {
    let error = |answer| {
        let mut executor = FakeMergeExecutor::new(HEAD);
        executor.set_answer(answer);
        executor.apply_merge(token()).unwrap_err()
    };
    assert_eq!(
        error(MergeAnswer::UnavailableMerged),
        error(MergeAnswer::UnavailableNotMerged)
    );
}

#[test]
fn s_da_04_4_fake_compares_the_head_exactly() {
    let mut executor = FakeMergeExecutor::new(LETTERS.to_uppercase());
    let result = executor.apply_merge(token_for(LETTERS, "develop"));
    assert!(matches!(result, Err(PortError::Rejected(_))));
    assert_eq!(executor.merged(), []);
    executor.set_head_sha(LETTERS);
    assert!(executor.apply_merge(token_for(LETTERS, "develop")).is_ok());
    assert_eq!(executor.merged()[0].expected_head_sha, LETTERS);
}

#[test]
fn s_da_04_1_fake_can_report_something_else() {
    let mut executor = FakeMergeExecutor::new(HEAD);
    executor.set_answer(MergeAnswer::Report(wrong_receipt()));
    assert_eq!(executor.apply_merge(token()), Ok(wrong_receipt()));
    assert_eq!(executor.merged(), [expected_call()]);
}

#[test]
fn s_da_04_1_fake_receipt_names_the_requested_target() {
    let mut executor = FakeMergeExecutor::new(HEAD);
    for target in ["develop", "main", "release/1.0"] {
        let receipt = executor.apply_merge(token_for(HEAD, target)).unwrap();
        assert_eq!(receipt.target, target);
        assert_eq!(executor.calls().last().unwrap().target, target);
        assert_eq!(executor.merged().last().unwrap().target, target);
    }
}

#[test]
fn s_da_04_5_fake_answer_stays_until_changed() {
    for (answer, merges) in [
        (MergeAnswer::Reject, 0),
        (MergeAnswer::UnavailableNotMerged, 0),
        (MergeAnswer::UnavailableMerged, 3),
        (MergeAnswer::Report(wrong_receipt()), 3),
    ] {
        let mut executor = FakeMergeExecutor::new(HEAD);
        executor.set_answer(answer.clone());
        let first = executor.apply_merge(token());
        assert_eq!(executor.apply_merge(token()), first, "{answer:?}");
        assert_eq!(executor.apply_merge(token()), first, "{answer:?}");
        // Another answer keeps the record of what happened before.
        executor.set_answer(MergeAnswer::Merge);
        assert_eq!(executor.calls().len(), 3, "{answer:?}");
        assert_eq!(executor.merged().len(), merges, "{answer:?}");
    }
}

/// A platform fake that is set up for the first merge has to fit after refusals too.
#[test]
fn s_da_04_1_fake_numbers_merges_and_not_calls() {
    let first = FakeMergeExecutor::new(HEAD).apply_merge(token());
    let mut executor = FakeMergeExecutor::new(OTHER_HEAD);
    assert!(executor.apply_merge(token()).is_err());
    executor.set_head_sha(HEAD);
    for answer in [MergeAnswer::Reject, MergeAnswer::UnavailableNotMerged] {
        executor.set_answer(answer);
        assert!(executor.apply_merge(token()).is_err());
    }
    executor.set_answer(MergeAnswer::Merge);
    assert_eq!(executor.apply_merge(token()), first);
}
