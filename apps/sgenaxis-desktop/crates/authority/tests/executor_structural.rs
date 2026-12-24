//! The merge executor of P2 is a fake, and there is no other.
mod support;

use eluslot_authority::adapters::merge_fake::{FakeMergeExecutor, MergeAnswer, MergeCall};
use eluslot_authority::core::contracts::*;
use eluslot_authority::core::evaluator::authorize;
use eluslot_authority::ports::{MergeExecutorPort, MergeReceipt, PortError};
use support::source::{layer, source_files, starts_with, tokenize, Kind, Token};
use support::{qualified_merge_snapshot, HEAD};

const OTHER_HEAD: &str = "2222222222222222222222222222222222222222";

/// A token, handed out the only way there is.
fn token() -> AuthorizedMerge {
    match authorize(&qualified_merge_snapshot()) {
        Authorization::Authorized {
            operation: AuthorizedOperation::Merge(token),
            ..
        } => token,
        other => panic!("not authorized: {other:?}"),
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
fn s_da_04_2_executor_fake_only_structural() {
    // The token is all the port can be told: no flag, no option.
    type ApplyMerge =
        fn(&mut FakeMergeExecutor, AuthorizedMerge) -> Result<MergeReceipt, PortError>;
    let _: ApplyMerge = <FakeMergeExecutor as MergeExecutorPort>::apply_merge;

    let files = source_files();
    let executors: Vec<String> = files
        .iter()
        .flat_map(|(f, t)| merge_executors(f, t))
        .collect();
    assert_eq!(executors, ["adapters/merge_fake.rs: FakeMergeExecutor"]);
    let adapters = files.iter().filter(|(file, _)| layer(file) == "adapters");
    let hits: Vec<String> = adapters.flat_map(|(f, t)| remote_access(f, t)).collect();
    assert!(hits.is_empty(), "{hits:#?}");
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
fn s_da_04_1_fake_can_report_something_else() {
    let wrong = MergeReceipt {
        merge_sha: OTHER_HEAD.into(),
        target: "main".into(),
        external_operation_id: "fake-other".into(),
    };
    let mut executor = FakeMergeExecutor::new(HEAD);
    executor.set_answer(MergeAnswer::Report(wrong.clone()));
    assert_eq!(executor.apply_merge(token()), Ok(wrong));
    assert_eq!(executor.merged(), [expected_call()]);
}
