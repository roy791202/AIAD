//! The sources of the assembly crate: what starts a program is the same in every build, and
//! no credential gets into a text. The scans are those of the engine, tried out there.
#[path = "../../authority/tests/support/mod.rs"]
mod support;

use support::source::{
    conditional_code, free_errors, prints, source_files, tokenize, told_secrets, without_tests,
    Token,
};

/// All that depends on the system in the file that starts the program. None of it is between
/// the check of the command and the start.
const SYSTEMS: [&str; 5] = [
    "#[cfg_attr(not(windows), allow(dead_code))] pub struct GhRunner {",
    "let is_program = !cfg!(windows) || program.extension().is_some_and(|e| e == \"exe\");",
    "#[cfg(not(windows))] fn start(",
    "#[cfg(windows)] use on_windows::start;",
    "#[cfg(windows)] #[allow(unsafe_code)] mod on_windows {",
];

/// The same for the lock. Where it cannot be had, the file is not even opened.
const LOCKS: [&str; 2] = [
    "#[cfg(windows)] fn keep_others_out(",
    "#[cfg(not(windows))] fn keep_others_out(",
];

fn conditional(file: &str, tokens: &[Token]) -> Vec<String> {
    let expected: &[&str] = match file {
        "gh_runner.rs" => &SYSTEMS,
        "alone.rs" => &LOCKS,
        _ => &[],
    };
    conditional_code(tokens, expected)
}

/// The check itself, its place and its import: `s_p3_06_6_the_list_is_asked_before_the_start`.
#[test]
fn s_p3_06_1_the_start_is_checked_in_every_build() {
    let files = source_files();
    for (file, tokens) in &files {
        let hits = conditional(file, tokens);
        assert!(hits.is_empty(), "{file}: {hits:?}");
    }
    // In front of each part of the way from the check to the start.
    let (_, tokens) = files.iter().find(|(f, _)| f == "gh_runner.rs").unwrap();
    let text: Vec<String> = tokens
        .iter()
        .map(|t| match t.kind {
            support::source::Kind::Literal => "\"\"".to_owned(),
            _ => t.text.clone(),
        })
        .collect();
    let text = text.join(" ");
    for part in [
        "use eluslot_authority : : adapters : : github : : cmd",
        "impl CommandRunner for GhRunner",
        "fn run (",
        "if ! is_allowed (",
        "return Err ( rejected (",
        "start ( self , args , credential )",
    ] {
        for attribute in [
            "#[cfg(debug_assertions)]",
            "#[cfg(windows)]",
            "#[cfg_attr(not(test), cfg(test))]",
        ] {
            let changed = text.replacen(part, &format!("{attribute} {part}"), 1);
            assert_ne!(changed, text, "{part}");
            let hits = conditional("gh_runner.rs", &tokenize(&changed));
            assert!(!hits.is_empty(), "{attribute} {part}");
        }
    }
    let other = "#[cfg(windows)] mod gh_runner;";
    assert!(!conditional("lib.rs", &tokenize(other)).is_empty());
}

#[test]
fn s_p3_02_3_no_secret_in_audit_log() {
    let files = source_files();
    for (file, tokens) in &files {
        for check in [prints, told_secrets, free_errors] {
            let hits = check(tokens);
            assert!(hits.is_empty(), "{file}: {hits:?}");
        }
    }
    // The text of the credential is taken out in one place, for these uses and no other.
    let mut lines = Vec::new();
    for (file, tokens) in &files {
        let tokens = without_tests(tokens);
        let uses = tokens.iter().enumerate();
        let uses = uses.filter(|(_, t)| t.is("reveal") || t.is("token"));
        for (i, _) in uses {
            let around: Vec<&str> = tokens[i - 2..=i + 2].iter().map(|t| &*t.text).collect();
            lines.push(format!("{file}: {}", around.join(" ")));
        }
    }
    assert_eq!(
        lines,
        [
            // The module with the check of the rights.
            "assembly.rs: : : token : :",
            // Only compared with each other.
            "assembly.rs: other . reveal ( )",
            "assembly.rs: used . reveal ( )",
            "gh_runner.rs: { let token = credential",
            "gh_runner.rs: : : reveal ) ;",
            "gh_runner.rs: ; if token . is_empty",
            "gh_runner.rs: GH_TOKEN , token ) .",
            "gh_runner.rs: replace ( token , [credential]",
        ]
    );
}

/// What can only stand in for something real, by its module or its type.
fn stand_ins(tokens: &[Token]) -> Vec<String> {
    let is_one = |name: &str| {
        ["_fake", "_mem", "_mock", "_fixed"]
            .iter()
            .any(|end| name.ends_with(end))
            || ["Fake", "Mock", "InMemory", "Fixed"]
                .iter()
                .any(|start| name.starts_with(start))
    };
    let tokens = without_tests(tokens);
    let found = tokens.iter().filter(|t| is_one(&t.text));
    found.map(|t| format!("{}: {}", t.line, t.text)).collect()
}

/// The code of a function, from its name to its end.
fn function(tokens: &[Token], name: &str) -> String {
    let tokens = without_tests(tokens);
    let mut starts = (0..tokens.len())
        .filter(|i| support::source::starts_with(&tokens[*i..], &["fn", name, "("]));
    let start = starts.next().unwrap();
    assert!(starts.next().is_none(), "{name}");
    let (mut depth, mut text) = (0, Vec::new());
    for token in &tokens[start..] {
        text.push(token.text.as_str());
        depth += i32::from(token.is("{")) - i32::from(token.is("}"));
        if depth == 0 && token.is("}") {
            break;
        }
    }
    text.join(" ")
}

/// A fake cannot be handed in, because nothing can: what is used is named here, and there is
/// one way to start.
#[test]
fn s_p3_06_8_assembly_is_made_of_real_parts() {
    let files = source_files();
    for (file, tokens) in &files {
        let hits = stand_ins(tokens);
        assert!(hits.is_empty(), "{file}: {hits:?}");
    }
    let (_, tokens) = files.iter().find(|(f, _)| f == "assembly.rs").unwrap();
    let of = |code: &str| {
        let code: Vec<String> = tokenize(code).iter().map(|t| t.text.clone()).collect();
        code.join(" ")
    };
    assert_eq!(
        function(tokens, "start"),
        of(
            "fn start(folder: &Path, credential: Credential) -> Result<Assembly, NotStarted> {
            let places = Places::in_folder(folder);
            let outside = Outside::real(&places, credential)?;
            start_with(places, outside)
        }"
        )
    );
    assert_eq!(
        function(tokens, "real"),
        of(
            "fn real(places: &Places, credential: Credential) -> Result<Self, NotStarted> {
            let test: Secrets = Arc::new(EnvSecretSource::for_test());
            let production: Secrets = Arc::new(EnvSecretSource::for_production());
            let (secrets, other_secrets) = match credential {
                Credential::Test => (test, production),
                Credential::Production => (production, test),
            };
            Ok(Self {
                runner: Arc::new(gh(Path::new(GH), &places.work)?),
                secrets,
                other_secrets,
            })
        }"
        )
    );
    // Whatever is public, and every place that could make one in another way.
    let tokens = without_tests(tokens);
    let after = |start: &[&str], count: usize| -> Vec<String> {
        let found =
            (0..tokens.len()).filter(|i| support::source::starts_with(&tokens[*i..], start));
        found
            .map(|i| tokens[i + start.len()..i + start.len() + count].iter())
            .map(|found| found.map(|t| t.text.as_str()).collect::<Vec<_>>().join(" "))
            .collect()
    };
    assert_eq!(after(&["pub", "fn"], 1), ["in_folder", "start", "send"]);
    // For the tests, which bring the sources in, and nobody else: see below.
    assert_eq!(
        after(&["pub", "(", "crate", ")"], 2),
        [
            "fn is_on_its_disk",
            "struct Outside",
            "runner :",
            "secrets :",
            "other_secrets :",
            "fn gh",
            "struct Stores",
            "registry :",
            "static CLOCK",
            "stores :",
            "fn start_with",
        ]
    );
    for (file, tokens) in files.iter().filter(|(f, _)| f != "assembly.rs") {
        for name in ["Outside", "start_with", "Assembly", "Stores", "stores"] {
            assert!(!tokens.iter().any(|t| t.is(name)), "{file}: {name}");
        }
    }
    assert_eq!(after(&["start_with"], 1), ["(", "("]);
    assert_eq!(after(&["Ok", "(", "Assembly"], 1), ["{"]);
    for code in [
        "use eluslot_authority::adapters::merge_fake::FakeMergeExecutor;",
        "use eluslot_authority::adapters::idempotency_mem as store;",
        "let clock = FixedClock::new(now);",
        "let identity = MockIdentity::default();",
    ] {
        assert!(!stand_ins(&tokenize(code)).is_empty(), "{code}");
    }
}

/// The comparison of the records only reads, and decides and sends nothing.
#[test]
fn s_p3_04_15_comparing_changes_nothing() {
    let files = source_files();
    let of = |name: &str| &files.iter().find(|(file, _)| file == name).unwrap().1;
    let used = |tokens: &[Token], of: &str| -> Vec<String> {
        let found = (0..tokens.len())
            .filter(|i| support::source::starts_with(&tokens[*i..], &[of, ":", ":"]));
        found.map(|i| tokens[i + 3].text.clone()).collect()
    };
    assert_eq!(used(of("record_files.rs"), "fs"), ["read_to_string"]);
    for (store, calls) in [
        ("FileIdempotencyStore", vec!["open"]),
        ("RequestLog", vec!["open"]),
        ("Revocations", vec!["open"]),
        ("FileRegistry", vec!["open"]),
    ] {
        assert_eq!(used(of("record_files.rs"), store), calls, "{store}");
    }
    for file in ["record_files.rs", "comparison.rs", "settlement.rs"] {
        for name in [
            "File",
            "OpenOptions",
            "write",
            "create",
            "append",
            "remove_file",
            "rename",
            "reserve",
            "complete",
            "release",
            "submit",
            "revoke",
            "revoke_approved",
            "register_verified",
            "execute",
            "reconcile",
            "evaluate",
            "send",
        ] {
            let hits = of(file).iter().filter(|t| t.is(name)).count();
            // Writes its text for whoever shows it.
            let expected = usize::from(file == "comparison.rs" && name == "write");
            assert_eq!(hits, expected, "{file}: {name}");
        }
    }
}
