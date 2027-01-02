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

/// And for the names of a file. Elsewhere no file passes.
const NAMES: [&str; 2] = [
    "#[cfg(not(windows))] pub(crate) fn has_one_name(",
    "#[cfg(windows)] #[allow(unsafe_code)] pub(crate) fn has_one_name(",
];

fn conditional(file: &str, tokens: &[Token]) -> Vec<String> {
    let expected: &[&str] = match file {
        "gh_runner.rs" => &SYSTEMS,
        "alone.rs" => &LOCKS,
        "own_file.rs" => &NAMES,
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

fn text_of(token: &Token) -> String {
    match token.kind {
        support::source::Kind::Literal => "\"\"".to_owned(),
        _ => token.text.clone(),
    }
}

/// Everything that is seen outside of its module: how far, and what it is called.
fn seen(tokens: &[Token]) -> Vec<String> {
    let starts = (0..tokens.len()).filter(|i| tokens[*i].is("pub"));
    let text = |at: usize| tokens.get(at).map_or("", |t| t.text.as_str());
    starts
        .map(|i| {
            let mut end = i + 1;
            if text(end) == "(" {
                end += (end..).take_while(|i| text(*i) != ")").count() + 1;
            }
            // One word is the name of a field; of the others, all up to the name.
            while [
                "const", "unsafe", "async", "extern", "fn", "struct", "enum", "static",
            ]
            .contains(&text(end))
            {
                end += 1;
            }
            let words = tokens[i..tokens.len().min(end + 1)].iter();
            words.map(text_of).collect::<Vec<_>>().join(" ")
        })
        .collect()
}

/// What is implemented, and for what.
fn implemented(tokens: &[Token]) -> Vec<String> {
    let starts = (0..tokens.len()).filter(|i| {
        tokens[*i].is("impl") && (*i == 0 || ["}", ";", "]"].iter().any(|t| tokens[i - 1].is(t)))
    });
    starts
        .map(|i| {
            let words = tokens[i..].iter().take_while(|t| !t.is("{"));
            words.map(text_of).collect::<Vec<_>>().join(" ")
        })
        .collect()
}

const SEEN: [&str; 25] = [
    "pub enum Check",
    "pub struct NotStarted",
    "pub check",
    "pub about",
    "pub why",
    "pub enum Credential",
    "pub struct Places",
    "pub records",
    "pub stop",
    "pub fn in_folder",
    "pub ( crate ) fn is_on_its_disk",
    // For the tests, which bring the sources in, and nobody else: see below.
    "pub ( crate ) struct Outside",
    "pub ( crate ) runner",
    "pub ( crate ) secrets",
    "pub ( crate ) other_secrets",
    "pub ( crate ) fn gh",
    "pub ( crate ) struct Stores",
    "pub ( crate ) registry",
    "pub ( crate ) static CLOCK",
    "pub struct Assembly",
    "pub ( crate ) stores",
    "pub fn start",
    "pub ( crate ) fn start_with",
    "pub ( crate ) fn put_together",
    "pub fn send",
];

const IMPLEMENTED: [&str; 8] = [
    "impl fmt : : Display for NotStarted",
    "impl std : : error : : Error for NotStarted",
    "impl Places",
    "impl Outside",
    "impl Stores",
    "impl fmt : : Debug for Assembly",
    "impl Assembly",
    "impl PolicyPort for PolicyOfTheStart < \' _ >",
];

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
            let places = Places::in_folder(folder)?;
            let outside = Outside::real(&places, credential)?;
            start_with(places, outside)
        }"
        )
    );
    // Not without the last row of the table; only the tests may leave it out.
    assert_eq!(
        function(tokens, "start_with"),
        of(
            "fn start_with(places: Places, outside: Outside) -> Result<Assembly, NotStarted> {
            put_together(places, outside, check_comparison)
        }"
        )
    );
    // First whether it is still the same folder, and nothing is sent if not.
    let send = function(tokens, "send");
    let first = of("{ if self.places.check().is_err() { let reason = ");
    let at = send.find('{').unwrap();
    assert!(send[at..].starts_with(&first), "{send}");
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
    // Whatever is seen outside, and every place that could make one in another way.
    let tokens = without_tests(tokens);
    let after = |start: &[&str], count: usize| -> Vec<String> {
        let found =
            (0..tokens.len()).filter(|i| support::source::starts_with(&tokens[*i..], start));
        found
            .map(|i| tokens[i + start.len()..i + start.len() + count].iter())
            .map(|found| found.map(|t| t.text.as_str()).collect::<Vec<_>>().join(" "))
            .collect()
    };
    assert_eq!(seen(&tokens), SEEN);
    assert_eq!(implemented(&tokens), IMPLEMENTED);
    let own = after(&["pub", "struct", "Assembly", "{"], 26).remove(0);
    let fields = "places : Places , runner : Runner , secrets : Secrets , policy : MergePolicy ,";
    assert!(own.starts_with(fields), "{own}");
    // Whatever is added in one of these ways is noticed.
    let whole: Vec<String> = tokens.iter().map(text_of).collect();
    let whole = whole.join(" ");
    for (from, to) in [
        (
            "runner : Runner , secrets : Secrets , policy",
            "pub runner : Runner , secrets : Secrets , policy",
        ),
        (
            "fn check_evidence",
            "pub const fn other ( ) { } fn check_evidence",
        ),
        (
            "fn check_evidence",
            "pub unsafe fn other ( ) { } fn check_evidence",
        ),
        (
            "fn check_evidence",
            "pub ( in crate ) use self : : Outside as Other ; fn check_evidence",
        ),
        (
            "fn check_evidence",
            "pub ( super ) fn other ( ) { } fn check_evidence",
        ),
        (
            "fn check_evidence",
            "pub type Other = Outside ; fn check_evidence",
        ),
        (
            "fn check_evidence",
            "impl Extend < Runner > for Assembly { } fn check_evidence",
        ),
        ("fn check_evidence", "impl Assembly { } fn check_evidence"),
    ] {
        let changed = whole.replacen(from, to, 1);
        assert_ne!(changed, whole, "{from}");
        let changed = tokenize(&changed);
        let is_same = seen(&changed) == SEEN && implemented(&changed) == IMPLEMENTED;
        assert!(!is_same, "{to}");
    }
    for (file, tokens) in files.iter().filter(|(f, _)| f != "assembly.rs") {
        for name in [
            "Outside",
            "start_with",
            "put_together",
            "Assembly",
            "Stores",
            "stores",
        ] {
            assert!(!tokens.iter().any(|t| t.is(name)), "{file}: {name}");
        }
    }
    assert_eq!(after(&["start_with"], 1), ["(", "("]);
    assert_eq!(after(&["put_together"], 1), ["(", "("]);
    assert_eq!(after(&["check_comparison"], 1), [")", "("]);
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
