//! The seams for real adapters and their fakes. Nothing here starts or connects anything.
use eluslot_authority::adapters::command_fake::{FakeCommandRunner, RecordedCommand};
use eluslot_authority::adapters::http_fake::{FakeHttpClient, RecordedGet};
use eluslot_authority::adapters::seam::*;
use eluslot_authority::adapters::secret_fake::FakeSecretSource;
use eluslot_authority::ports::PortError;

/// Looks like a token; must never come out anywhere.
const SECRET: &str = "ghp_FAKE0SECRET0FOR0TESTS";

fn is_unavailable<T>(result: Result<T, PortError>) -> bool {
    matches!(result, Err(PortError::Unavailable(_)))
}

#[test]
fn s_p3_06_2_command_fake_answers_in_order() {
    let output = |code, stdout: &str| CommandOutput {
        exit_code: code,
        stdout: stdout.into(),
        stderr: String::new(),
    };
    let answers = vec![
        Ok(output(Some(0), "first")),
        // A program that fails is an answer.
        Ok(output(Some(1), "")),
        Err(PortError::Rejected("not started".into())),
        Ok(output(None, "ended")),
    ];
    let fake = FakeCommandRunner::new(answers.clone());
    let runner: &dyn CommandRunner = &fake;
    let secret = Secret::new(SECRET);
    let first = runner.run("gh", &["pr", "view", "7 && x"], Some(&secret));
    assert_eq!(first, answers[0]);
    for answer in &answers[1..] {
        assert_eq!(&runner.run("gh", &[], None), answer);
    }
    for _ in 0..2 {
        assert!(is_unavailable(runner.run("gh", &[], None)));
    }
    let calls = fake.calls();
    assert_eq!(calls.len(), 6);
    let expected = RecordedCommand {
        program: "gh".into(),
        args: ["pr", "view", "7 && x"].map(String::from).to_vec(),
        has_credential: true,
    };
    assert_eq!(calls[0], expected);
    assert!(calls[1..].iter().all(|c| !c.has_credential));
    assert!(!format!("{calls:?}").contains(SECRET));
}

#[test]
fn s_p3_06_2_http_fake_answers_in_order() {
    let answers = vec![
        Ok(HttpResponse {
            status: 200,
            body: "first".into(),
        }),
        // A refusal is an answer.
        Ok(HttpResponse {
            status: 403,
            body: String::new(),
        }),
        Err(PortError::Unavailable("timeout".into())),
    ];
    let fake = FakeHttpClient::new(answers.clone());
    let client: &dyn HttpClient = &fake;
    let secret = Secret::new(SECRET);
    assert_eq!(client.get("example/a", Some(&secret)), answers[0]);
    for answer in &answers[1..] {
        assert_eq!(&client.get("example/b", None), answer);
    }
    assert!(is_unavailable(client.get("example/c", None)));
    let calls = fake.calls();
    let asked = [
        ("example/a", true),
        ("example/b", false),
        ("example/b", false),
        ("example/c", false),
    ];
    let asked = asked.map(|(url, has_credential)| RecordedGet {
        url: url.into(),
        has_credential,
    });
    assert_eq!(calls, asked);
    assert!(!format!("{calls:?}").contains(SECRET));
}

#[test]
fn s_p3_06_2_secret_fake_has_one_or_none() {
    let source: &dyn SecretSource = &FakeSecretSource::with_secret(SECRET);
    for _ in 0..2 {
        assert_eq!(source.secret().unwrap().reveal(), SECRET);
    }
    let none: &dyn SecretSource = &FakeSecretSource::default();
    assert!(is_unavailable(none.secret()));
}

/// Not even as a part of something that is printed.
#[test]
fn s_p3_06_2_secret_is_never_printed() {
    let secret = Secret::new(SECRET);
    for shown in [
        format!("{secret:?}"),
        format!("{secret:#?}"),
        format!("{:?}", Some(&secret)),
        format!("{:?}", FakeSecretSource::with_secret(SECRET).secret()),
    ] {
        assert!(shown.contains("Secret"), "{shown}");
        assert!(!shown.contains("ghp_") && !shown.contains("TESTS"));
        // Nor how long it is.
        assert!(!shown.contains(&SECRET.len().to_string()), "{shown}");
    }
}
