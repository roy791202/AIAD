//! The sources of the assembly crate: what starts a program is the same in every build, and
//! no credential gets into a text. The scans are those of the engine, tried out there.
#[path = "../../authority/tests/support/mod.rs"]
mod support;

use std::fs;
use std::path::Path;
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
const LOCKS: [&str; 4] = [
    "#[cfg(windows)] fn keep_others_out(",
    "#[cfg(not(windows))] fn keep_others_out(",
    "#[cfg(windows)] pub(crate) fn keep_others_from_writing(",
    "#[cfg(not(windows))] pub(crate) fn keep_others_from_writing(",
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
        tokens[*i].is("impl")
            && (*i == 0 || ["}", ";", "]", "{"].iter().any(|t| tokens[i - 1].is(t)))
    });
    starts
        .map(|i| {
            let words = tokens[i..].iter().take_while(|t| !t.is("{"));
            words.map(text_of).collect::<Vec<_>>().join(" ")
        })
        .collect()
}

const SEEN: [&str; 33] = [
    "pub enum Check",
    "pub struct NotStarted",
    "pub check",
    "pub about",
    "pub why",
    "pub ( crate ) fn not_alone",
    "pub enum Purpose",
    "pub enum Credential",
    "pub struct Places",
    "pub records",
    "pub ( crate ) index",
    "pub stop",
    "pub ( crate ) lock",
    "pub fn in_folder",
    "pub ( crate ) fn is_same_folder",
    "pub ( crate ) fn is_on_its_disk",
    "pub ( crate ) fn real_path",
    // For the tests, which bring the sources in, and nobody else: see below.
    "pub ( crate ) struct Outside",
    "pub ( crate ) runner",
    "pub ( crate ) secrets",
    "pub ( crate ) other_secrets",
    "pub ( crate ) fn gh",
    "pub ( crate ) static CLOCK",
    "pub struct Assembly",
    "pub ( crate ) registry",
    "pub fn start",
    "pub ( crate ) fn start_with",
    "pub ( crate ) fn put_together",
    "pub struct Compared",
    "pub operations",
    "pub index",
    "pub fn send",
    "pub fn compared",
];

const IMPLEMENTED: [&str; 9] = [
    "impl fmt : : Display for NotStarted",
    "impl std : : error : : Error for NotStarted",
    "impl NotStarted",
    "impl Places",
    "impl Outside",
    "impl fmt : : Debug for Assembly",
    "impl Opened",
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
        of("fn start(
            folder: &Path,
            index: &Path,
            credential: Credential,
            purpose: Purpose,
        ) -> Result<Assembly, NotStarted> {
            let places = Places::in_folder(folder, index)?;
            let outside = Outside::real(&places, credential)?;
            start_with(places, outside, purpose)
        }")
    );
    // Not without the last row of the table; only the tests may leave it out.
    assert_eq!(
        function(tokens, "start_with"),
        of("fn start_with(
            places: Places,
            outside: Outside,
            purpose: Purpose,
        ) -> Result<Assembly, NotStarted> {
            put_together(places, outside, purpose, check_modes)
        }")
    );
    // First what it was started for, and then whether the folder and the records are as they
    // have to be. Nothing is sent if not, and only through the index otherwise.
    let begins = |name: &str, with: &str| {
        let code = function(tokens, name);
        let at = code.find('{').unwrap();
        assert!(code[at..].starts_with(&of(with)), "{code}");
    };
    begins(
        "send",
        "{ if self.purpose == Purpose::Look {
            let reason = \"this program was only started to look, so nothing was sent\";
            return Err(blocked(reason, &[\"purpose:look\"]));
        }
        self.compared()?;",
    );
    begins(
        "compared",
        "{ if self.places.check().is_err() { let reason = ",
    );
    let send = function(tokens, "send");
    assert_eq!(send.matches(&of(".send(")).count(), 1);
    assert!(send.contains(&of("self.index.send(&self.requests, &mut ports, request)")));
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
        (
            "fn check_evidence",
            "mod other { impl Assembly { } } fn check_evidence",
        ),
        (
            "fn check_evidence",
            "const _ : ( ) = { impl Assembly { } } ; fn check_evidence",
        ),
    ] {
        let changed = whole.replacen(from, to, 1);
        assert_ne!(changed, whole, "{from}");
        let changed = tokenize(&changed);
        let is_same = seen(&changed) == SEEN && implemented(&changed) == IMPLEMENTED;
        assert!(!is_same, "{to}");
    }
    for (file, tokens) in files.iter().filter(|(f, _)| f != "assembly.rs") {
        for name in ["Outside", "start_with", "put_together", "Assembly"] {
            assert!(!tokens.iter().any(|t| t.is(name)), "{file}: {name}");
        }
    }
    assert_eq!(after(&["start_with"], 1), ["(", "("]);
    assert_eq!(after(&["put_together"], 1), ["(", "("]);
    assert_eq!(after(&["check_modes"], 1), [")", "("]);
    assert_eq!(after(&["=", "Assembly"], 1), ["{"]);
    assert_eq!(after(&["Ok", "(", "Assembly"], 1), [""; 0]);
    // The time is that of the system, wherever it is asked for. Nobody hands in another one.
    for (file, tokens) in &files {
        let tokens = without_tests(tokens);
        let calls = (0..tokens.len())
            .filter(|i| support::source::starts_with(&tokens[*i..], &[".", "operations", "("]));
        let given = calls.map(|i| {
            let given = tokens[i + 3..i + 6].iter().map(|t| t.text.as_str());
            given.collect::<Vec<_>>().join(" ")
        });
        let expected: &[&str] = match &**file {
            "assembly.rs" => &["& CLOCK )"],
            _ => &[],
        };
        assert_eq!(given.collect::<Vec<_>>(), expected, "{file}");
    }
    assert_eq!(
        after(&["static", "CLOCK"], 4),
        [": SystemClock = SystemClock"]
    );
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

/// What `std::fs` has that changes nothing. Everything else of it counts as a change.
const READS: [&str; 7] = [
    "read",
    "read_to_string",
    "read_dir",
    "metadata",
    "symlink_metadata",
    "canonicalize",
    "self",
];

/// Whoever has one of these can change a file or a record.
const WRITERS: [&str; 9] = [
    "OpenOptions",
    "OpenOptionsExt",
    "FileExt",
    "FileAuditStore",
    "FileIdempotencyStore",
    "FileRegistry",
    "Revocations",
    "RequestLog",
    "RecordIndex",
];

/// Called on something, or named by their path, these change a file or a record.
const CHANGES: [&str; 26] = [
    "append",
    "complete",
    "create",
    "create_new",
    "end",
    "options",
    "register",
    "register_verified",
    "release",
    "reserve",
    "revoke",
    "revoke_approved",
    "send",
    "send_by",
    "set_len",
    "set_modified",
    "set_permissions",
    "set_times",
    "settle",
    "store",
    "submit",
    "truncate",
    "write",
    "write_all",
    "write_fmt",
    "write_vectored",
];

/// The name of the type, the function and the functions in it, around each token.
fn scopes(tokens: &[Token]) -> Vec<String> {
    let (mut open, mut next): (Vec<String>, String) = (Vec::new(), String::new());
    let mut all = Vec::new();
    let mut brackets = 0;
    for (i, token) in tokens.iter().enumerate() {
        let is_start = i == 0 || ["}", ";", "]", "{"].iter().any(|t| tokens[i - 1].is(t));
        if token.is("impl") && is_start {
            let head = tokens[i..].iter().take_while(|t| !t.is("{"));
            let head: Vec<&str> = head.map(|t| t.text.as_str()).collect();
            let of = head.iter().position(|t| *t == "for").unwrap_or(0);
            let names = head[of + 1..].iter().scan(0, |depth, t| {
                *depth += i32::from(*t == "<") - i32::from(*t == ">");
                Some((*depth == 0 && *t != ">").then_some(*t))
            });
            next = names.flatten().last().unwrap_or_default().to_owned();
        } else if token.is("fn") && tokens.get(i + 1).is_some_and(|t| !t.is("(")) {
            next = tokens[i + 1].text.clone();
        }
        brackets += i32::from(token.is("(") || token.is("["));
        brackets -= i32::from(token.is(")") || token.is("]"));
        if token.is("{") {
            open.push(std::mem::take(&mut next));
        }
        let names = open.iter().chain([&next]).filter(|name| !name.is_empty());
        all.push(names.cloned().collect::<Vec<_>>().join("::"));
        if token.is("}") {
            open.pop();
        } else if token.is(";") && brackets == 0 {
            next.clear();
        }
    }
    all
}

/// Whatever can change a file or a record, by the function in which it is, in order.
/// Without a function it is called by the kind of the item, such as `use`.
fn changes(file: &str, tokens: &[Token]) -> Vec<String> {
    let tokens = without_tests(tokens);
    let scopes = scopes(&tokens);
    let is = |at: usize, text: &str| tokens.get(at).is_some_and(|t| t.is(text));
    let mut found: Vec<(String, String)> = Vec::new();
    let mut import = None;
    for (i, token) in tokens.iter().enumerate() {
        let name = token.text.as_str();
        if token.kind == support::source::Kind::Literal {
            continue;
        }
        if token.is("use") {
            import = Some(i);
        }
        // All behind `fs` in an import is of it, whatever else it is called.
        let of_fs = match import {
            Some(start) => tokens[start..i].iter().any(|t| t.is("fs")),
            None => i > 2 && is(i - 1, ":") && is(i - 2, ":") && is(i - 3, "fs"),
        };
        let is_word = name.starts_with(|c: char| c.is_alphabetic() || c == '_');
        let is_path = i > 1 && is(i - 1, ":") && is(i - 2, ":");
        let is_read = is(i + 1, ":") && is(i + 2, ":") && is(i + 3, "open") && name == "File";
        let what = if import.is_some() {
            // Not even under no name: what it is called here is what is looked for.
            let is_hidden = name == "as" || name == "*";
            let is_change = of_fs && is_word && !READS.contains(&name) && name != "File";
            let is_change = is_change && !WRITERS.contains(&name);
            (is_hidden || is_change || CHANGES.contains(&name)).then(|| format!("use {name}"))
        } else if (of_fs && is_word && !READS.contains(&name) && !is_read)
            || (name == "File" && !is_read && !of_fs)
            // Code from a file that nobody looks at here.
            || (name == "include" && is(i + 1, "!"))
            || (name == "path" && is(i + 1, "=") && is(i - 1, "["))
            // `RecordFile::Revocations` names a record and is no store.
            || (WRITERS.contains(&name) && !(is_path && is(i - 3, "RecordFile")))
            // A macro of this name writes a text.
            || (CHANGES.contains(&name) && i > 0 && (is(i - 1, ".") || is_path))
        {
            Some(name.to_owned())
        } else {
            None
        };
        if token.is(";") {
            import = None;
        }
        if let Some(what) = what {
            let scope = match scopes[i].as_str() {
                "" => "(no function)",
                scope => scope,
            };
            match found.last_mut().filter(|(last, _)| last == scope) {
                Some((_, all)) => *all += &format!(" {what}"),
                None => found.push((scope.to_owned(), what)),
            }
        }
    }
    let found = found.into_iter();
    found
        .map(|(scope, what)| format!("{file} {scope}: {what}"))
        .collect()
}

/// The part of the code between the brackets of each call of this method.
fn within<'a>(tokens: &'a [Token], method: &str) -> Vec<&'a [Token]> {
    let starts = (0..tokens.len())
        .filter(|i| support::source::starts_with(&tokens[*i..], &[".", method, "("]));
    starts
        .map(|start| {
            let mut depth = 0;
            let length = tokens[start + 2..].iter().take_while(|t| {
                depth += i32::from(t.is("(")) - i32::from(t.is(")"));
                depth > 0
            });
            let length = length.count();
            &tokens[start + 2..start + 2 + length]
        })
        .collect()
}

/// Every place that can change a file or a record, and why it may.
const MAY_CHANGE: [(&str, &str); 50] = [
    (
        "alone.rs (no function): File",
        "The lock of the program, held open. Never written to.",
    ),
    (
        "alone.rs Alone::with: OpenOptions write create truncate",
        "Makes that file, which is none of the records.",
    ),
    (
        "alone.rs keep_others_out: OpenOptions OpenOptions OpenOptions OpenOptions",
        "Says how a file is shared; opens none.",
    ),
    (
        "alone.rs keep_others_from_writing: OpenOptions OpenOptions OpenOptions OpenOptions",
        "The same.",
    ),
    (
        "assembly.rs Places::tidy: create_dir remove_dir_all",
        "The folder in which `gh` runs, and what was left in it.",
    ),
    (
        "assembly.rs (no function): RecordIndex RequestLog FileRegistry RecordIndex RequestLog FileRegistry",
        "Types and fields of the assembly.",
    ),
    (
        "assembly.rs Opened::with: RecordIndex Revocations FileRegistry RequestLog",
        "Opened to read; written is only through the index.",
    ),
    (
        "assembly.rs Assembly::send: send",
        "Through the index.",
    ),
    (
        "creation.rs create_with: RecordIndex",
        "Looks whether the index fits what was made.",
    ),
    (
        "creation.rs make: OpenOptions append create_new write_all",
        "Makes one of the seven, and never touches one that is there.",
    ),
    (
        "gh_runner.rs Folder::new: create_dir",
        "The folder of one call of `gh`.",
    ),
    (
        "gh_runner.rs Folder::drop: remove_dir_all",
        "The same one, when the call is over.",
    ),
    (
        "gh_runner.rs Started::drop: end",
        "Ends the program that was started.",
    ),
    (
        "gh_runner.rs read: send",
        "Hands on what the program printed, to another thread.",
    ),
    (
        "notice.rs notify: OpenOptions append create write_all",
        "What the Owner is told, in a file of its own.",
    ),
    (
        "policy.rs (no function): RequestLog",
        "Counts the requests of today; only reads.",
    ),
    (
        "record_files.rs (no function): Revocations",
        "The name of a record.",
    ),
    (
        "record_files.rs RecordFiles::registry: Revocations FileRegistry FileRegistry",
        "Only to read: nobody vouches for a grant.",
    ),
    (
        "record_files.rs RecordFiles::read: Revocations FileIdempotencyStore RequestLog",
        "Only to read, see `s_p3_04_15_comparing_changes_nothing`.",
    ),
    (
        "record_index.rs (no function): File RecordIndex File",
        "Types and fields of the index.",
    ),
    (
        "record_index.rs RecordIndex: RecordIndex",
        "The index itself.",
    ),
    (
        "record_index.rs RecordIndex::open: File write_all",
        "How a line of the index is written.",
    ),
    (
        "record_index.rs RecordIndex::audit: FileAuditStore",
        "Opened for the step that writes to it.",
    ),
    (
        "record_index.rs RecordIndex::operations: FileIdempotencyStore",
        "The same.",
    ),
    (
        "record_index.rs RecordIndex::send: RequestLog send_by write",
        "A step: stores one request.",
    ),
    (
        "record_index.rs RecordIndex::register: write Revocations FileRegistry register_verified",
        "A step: registers one grant.",
    ),
    (
        "record_index.rs RecordIndex::revoke: write Revocations revoke_approved",
        "A step: one line about a revocation.",
    ),
    (
        "record_index.rs RecordIndex::settle: write",
        "A step: one settlement.",
    ),
    (
        "record_index.rs RecordIndex::lock: OpenOptions append",
        "Opens the index, which is the lock.",
    ),
    (
        "record_index.rs RecordIndex::settle_index: OpenOptions append",
        "Has a record written to the disk, without a change.",
    ),
    (
        "record_index.rs RecordIndex::add_entry: write",
        "One line of the index.",
    ),
    (
        "record_index.rs RecordIndex::own_registry: FileRegistry Revocations",
        "Only to read.",
    ),
    (
        "record_index.rs (no function): RecordIndex FileAuditStore",
        "Types and fields of the index.",
    ),
    (
        "record_index.rs IndexedAudit::next_decision_id: store",
        "Asks for a number.",
    ),
    (
        "record_index.rs IndexedAudit::append: write store append",
        "A step: one event.",
    ),
    (
        "record_index.rs (no function): RecordIndex FileIdempotencyStore",
        "Types and fields of the index.",
    ),
    (
        "record_index.rs IndexedOperations::end: FileIdempotencyStore store write",
        "A step: ends one operation.",
    ),
    (
        "record_index.rs IndexedOperations::state: store",
        "Only reads.",
    ),
    (
        "record_index.rs IndexedOperations::reserve: store write reserve",
        "A step: reserves one operation.",
    ),
    (
        "record_index.rs IndexedOperations::complete: end complete",
        "Through `end`.",
    ),
    (
        "record_index.rs IndexedOperations::release: end release",
        "Through `end`.",
    ),
    (
        "record_index.rs IndexedOperations::in_flight: store",
        "Only reads.",
    ),
    (
        "record_index.rs add: OpenOptions append write_all",
        "Writes the line of a settlement, in its step.",
    ),
    (
        "request_log.rs (no function): RequestLog",
        "The store of the requests.",
    ),
    (
        "request_log.rs RequestLog: RequestLog",
        "The same.",
    ),
    (
        "request_log.rs RequestLog::create: OpenOptions append create_new",
        "Makes the file, for the first start.",
    ),
    (
        "request_log.rs RequestLog::send: send_by",
        "Without the index. Nobody in the program calls it, see `s_p3_06_8_assembly_is_made_of_real_parts`.",
    ),
    (
        "request_log.rs RequestLog::send_by: store",
        "Hands `store` to the index.",
    ),
    (
        "request_log.rs RequestLog::store: OpenOptions append",
        "One line, in the step of the index.",
    ),
    (
        "request_log.rs write: File write_all",
        "Writes that line.",
    ),
];

/// Nobody writes to a record but with the index. Whatever could is named above, one by one,
/// so nobody is added without being seen.
#[test]
fn s_p3_04_19_records_are_written_with_the_index_only() {
    let files = source_files();
    let found: Vec<String> = files.iter().flat_map(|(f, t)| changes(f, t)).collect();
    assert_eq!(found, MAY_CHANGE.map(|(place, _)| place));
    assert!(MAY_CHANGE.iter().all(|(_, why)| !why.is_empty()));
    assert!(MAY_CHANGE.iter().all(|(_, why)| !why.is_empty()));

    let (_, tokens) = files.iter().find(|(f, _)| f == "record_index.rs").unwrap();
    let tokens = without_tests(tokens);
    let count = |tokens: &[Token]| -> usize {
        let of_a_store = [
            "append",
            "complete",
            "register_verified",
            "release",
            "reserve",
            "revoke_approved",
        ];
        let called = (1..tokens.len()).filter(|i| tokens[i - 1].is("."));
        let called = called.filter(|i| of_a_store.iter().any(|name| tokens[*i].is(name)));
        // `OpenOptions::append(true)` opens something.
        let changes = called.filter(|i| !tokens[i + 2].is("true")).count();
        let calls = |name: &str, next: &str| {
            let of = [name, "(", next];
            let all = (0..tokens.len()).filter(|i| tokens[*i].is(of[0]));
            all.filter(|i| support::source::starts_with(&tokens[*i..], &of))
                .filter(|i| *i == 0 || !tokens[*i - 1].is("fn"))
                .count()
        };
        changes + calls("add", "&") + calls("store", ")") + calls("act", "store")
    };
    let steps = within(&tokens, "write");
    assert_eq!(steps.len(), 7);
    let named = ["Requests", "Grants", "Revocations", "Settlements", "Audit"];
    let named = named.iter().chain(&["Operations", "Operations"]);
    for (step, file) in steps.iter().zip(named) {
        let begin = ["(", "RecordFile", ":", ":", file, ","];
        assert!(support::source::starts_with(step, &begin), "{file}");
        assert_eq!(count(step), 1, "{file}");
    }
    // The two that end an operation go through `end`, which is one of the steps, and sending
    // is what one of the steps is a part of.
    let ends: usize = within(&tokens, "end").iter().map(|end| count(end)).sum();
    assert_eq!((ends, within(&tokens, "send_by").len()), (2, 1));
    assert_eq!(count(&tokens), steps.len() + ends);
    // Any other way, put in any of the files, is noticed.
    for code in [
        "fn x(p: &Path) { fs::write(p, \"\"); }",
        "fn x(p: &Path) { std::fs::write(p, \"\"); }",
        "fn x(p: &Path) { let w = fs::write; w(p, \"\"); }",
        "fn x(p: &Path) { fs::copy(p, q); }",
        "fn x(p: &Path) { fs::rename(p, q); }",
        "fn x(p: &Path) { fs::remove_file(p); }",
        "fn x(p: &Path) { fs::hard_link(p, q); }",
        "fn x(p: &Path) { OpenOptions::new().append(true).open(p); }",
        "fn x(p: &Path) { File::create(p); }",
        "fn x(p: &Path) { fs::File::create(p); }",
        "fn x(p: &Path) { File::options().write(true).open(p); }",
        "fn x(file: &mut File) { }",
        "fn x(log: &mut dyn AuditStorePort) { log.append(&event); }",
        "fn x() { AuditStorePort::append(a, e); }",
        "fn x() { <_ as AuditStorePort>::append(a, e); }",
        "fn x() { let act = AuditStorePort::append; act(a, e); }",
        "fn x() { let a = FileAuditStore::open(path); }",
        "fn x(o: &mut O) { o.reserve(&key, 1, now); }",
        "fn x(l: &L) { l.send(&mut ports, &request); }",
        "type Other = RequestLog<'static>;",
        "use eluslot_authority::adapters::audit_file::FileAuditStore as Other;",
        "use eluslot_authority::adapters::audit_file as other;",
        "use eluslot_authority::ports::{AuditStorePort as _, ClockPort};",
        "use eluslot_authority::ports::*;",
        "use std::{fs as other};",
        "use std::fs::write;",
        "use std::fs::{self, copy};",
        "use std::fs::*;",
        "pub use crate::request_log::*;",
        "mod x { impl Other { fn x(p: &Path) { fs::write(p, \"\"); } } }",
        "const X: fn(&Path, &str) = fs::write;",
        "include!(\"../other.rs\");",
        "#[path = \"../other.rs\"] mod other;",
    ] {
        assert!(!changes("x.rs", &tokenize(code)).is_empty(), "{code}");
        for (file, tokens) in &files {
            let more = [&tokens[..], &tokenize(code)].concat();
            assert_ne!(
                changes(file, &more),
                changes(file, tokens),
                "{file}: {code}"
            );
        }
    }
    // Inside of a function that is on the list already, too.
    let (_, tokens) = files.iter().find(|(f, _)| f == "notice.rs").unwrap();
    let whole: Vec<String> = tokens.iter().map(text_of).collect();
    let whole = whole.join(" ");
    let from = "let mut options = OpenOptions : : new ( ) ;";
    let more = whole.replacen(from, &format!("fs::write(path, line); {from}"), 1);
    assert_ne!(more, whole);
    let same = changes("notice.rs", &tokenize(&whole));
    assert_ne!(changes("notice.rs", &tokenize(&more)), same);
    for code in [
        "fn x(p: &Path) { fs::read(p); fs::read_to_string(p); File::open(p); fs::File::open(p); }",
        "use std::fs::{self, File};",
        "fn x(f: &mut fmt::Formatter<'_>) { write!(f, \"\") }",
        "fn reserve() { }",
    ] {
        assert_eq!(changes("x.rs", &tokenize(code)), [""; 0], "{code}");
    }
}

/// Only one file starts programs; the guard on what it starts is there.
#[test]
fn s_p3_06_6_only_one_file_starts_programs() {
    let starts = |tokens: &[Token]| {
        let names = ["Command", "CommandExt", "process", "CreateProcessW"];
        let tokens = without_tests(tokens);
        tokens
            .iter()
            .any(|t| t.kind != support::source::Kind::Literal && names.iter().any(|n| t.is(n)))
    };
    let files = source_files();
    let found = files.iter().filter(|(_, tokens)| starts(tokens));
    assert_eq!(
        found.map(|(f, _)| &**f).collect::<Vec<_>>(),
        ["gh_runner.rs"]
    );
    for code in [
        "fn x() { Command::new(gh).status(); }",
        "fn x() { std::process::Command::new(gh); }",
        "use std::process::Command as Other;",
        "use std::process;",
        "use std::{process as other};",
        "use std::process::*;",
        "fn x(c: &mut Command) { c.spawn(); }",
    ] {
        assert!(starts(&tokenize(code)), "{code}");
    }
    for code in [
        "fn x(r: &dyn CommandRunner) { }",
        "const X: &str = \"Command\";",
    ] {
        assert!(!starts(&tokenize(code)), "{code}");
    }
}

/// The index asks the engine about a grant again, and hears only of what is denied. So each
/// rule about a grant has to deny, and they are all in these functions.
#[test]
fn s_p3_04_19_rules_about_the_grant_deny() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../authority/src/core/evaluator.rs");
    let engine = without_tests(&tokenize(&fs::read_to_string(source).unwrap()));
    let body = |code: &[Token], name: &str| tokenize(&function(code, name));
    let asks = |code: &[Token]| -> Vec<String> {
        let names = (0..code.len()).filter(|i| code[*i].is("fn") && code[i + 2].is("("));
        let names = names.map(|i| code[i + 1].text.clone());
        let asks = names.filter(|name| {
            let body = body(code, name);
            (1..body.len()).any(|i| body[i].is("grant") && body[i - 1].is("."))
        });
        asks.collect()
    };
    // The third one compares it with the policy, which was judged before; the last one is
    // given what was judged.
    assert_eq!(
        asks(&engine),
        ["evaluate_core", "check_time", "check_policy", "authorize"]
    );
    let may_be_less = |code: &[Token], name: &str| {
        let body = body(code, name);
        let other = ["Wait", "Block"];
        body.iter().any(|t| other.iter().any(|o| t.is(o)))
    };
    for name in ["check_grant", "check_time"] {
        assert!(!may_be_less(&engine, name), "{name}");
    }
    let before = body(&engine, "evaluate_core");
    let calls: Vec<&str> = (1..before.len() - 1)
        .filter(|i| before[*i].text.starts_with("check_") && before[i + 1].is("("))
        .map(|i| before[i].text.as_str())
        .collect();
    assert_eq!(
        calls,
        [
            "check_request",
            "check_grant",
            "check_time",
            "check_identity",
            "check_certification",
            "check_policy",
            "check_merge_scope",
            "check_gates",
        ]
    );
    let changed = "fn check_grant(f: &mut F, g: &Grant) { f.require(g.x, Severity::Wait, why); }";
    assert!(may_be_less(&tokenize(changed), "check_grant"));
}
