//! The sources of this crate: nothing here writes to the platform, one file starts one
//! program, and nothing else uses this crate. The scans are those of the engine.
#[path = "../../authority/tests/support/mod.rs"]
mod support;

use eluslot_authority::adapters::github::cmd;
use eluslot_confirm_tool::commands::is_allowed;
use std::path::Path;
use support::source::{
    conditional_code, free_errors, prints, source_files, starts_with, told_secrets, without_tests,
    Kind, SourceFile, Token,
};

const STARTER: &str = "gh_runner.rs";
/// Runs when the tool is built, and asks Git for the commit.
const BUILD: &str = "build.rs";
const COMMIT: &str = "1111111111111111111111111111111111111111";

const SYSTEMS: [&str; 5] = [
    "#[cfg_attr(not(windows), allow(dead_code))] pub struct GhRunner {",
    "let is_program = !cfg!(windows) || program.extension().is_some_and(|e| e == \"exe\");",
    "#[cfg(not(windows))] fn start(",
    "#[cfg(windows)] use on_windows::start;",
    "#[cfg(windows)] #[allow(unsafe_code)] mod on_windows {",
];

fn count(files: &[SourceFile], what: &[&str]) -> Vec<String> {
    let mut hits = Vec::new();
    for (file, tokens) in files {
        for i in 0..tokens.len() {
            if starts_with(&tokens[i..], what) {
                hits.push(file.clone());
            }
        }
    }
    hits
}

fn literals(tokens: &[Token]) -> impl Iterator<Item = &str> {
    let literals = tokens.iter().filter(|token| token.kind == Kind::Literal);
    literals.map(|token| token.text.trim_matches('"'))
}

fn has(tokens: &[Token], name: &str) -> bool {
    tokens.iter().any(|token| token.is(name))
}

#[test]
fn s_p3_01_30_one_file_starts_one_program() {
    let files = source_files();
    for (file, tokens) in &files {
        let starts = ["Command", "process", "CreateProcessW", "libloading", "exec"];
        let hits: Vec<&str> = starts
            .into_iter()
            .filter(|name| has(tokens, name))
            .collect();
        let expected: &[&str] = match file.as_str() {
            STARTER | BUILD => &["Command", "process"],
            // The exit code.
            "main.rs" => &["process"],
            _ => &[],
        };
        assert_eq!(hits, expected, "{file}");
    }
    assert_eq!(
        count(&files, &["Command", ":", ":", "new"]),
        [BUILD, STARTER]
    );
    let of = |name: &str| &files.iter().find(|(file, _)| file == name).unwrap().1;
    let main: Vec<&str> = of("main.rs").iter().map(|token| &*token.text).collect();
    assert!(main.join(" ").contains("std : : process : : ExitCode"));
    // The one of the build starts Git alone, and asks for nothing but what is there.
    let calls = count(&files, &["Command", ":", ":", "new", "("]);
    assert_eq!(calls, [BUILD, STARTER]);
    let asked: Vec<&str> = literals(of(BUILD)).collect();
    assert!(asked.contains(&"git"));
    let writes = [
        "add", "commit", "checkout", "config", "fetch", "push", "reset", "gc",
    ];
    assert!(!asked.iter().any(|text| writes.contains(text)));
}

/// Nothing connects anywhere but `gh`. So there is no code for it, here or in a package that
/// only this crate would use.
#[test]
fn s_p3_01_30_no_network_but_that_of_gh() {
    for (file, tokens) in &source_files() {
        for name in [
            "net",
            "TcpStream",
            "TcpListener",
            "UdpSocket",
            "ToSocketAddrs",
            "connect",
            "http",
            "ureq",
            "reqwest",
            "hyper",
            "WinHttp",
            "WinSock",
            "Networking",
            "extern",
        ] {
            assert!(!has(tokens, name), "{file}: {name}");
        }
    }
    let package = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml"));
    let package = package.unwrap();
    let mut used = Vec::new();
    let mut is_listed = false;
    for line in package.lines() {
        if line.starts_with('[') {
            is_listed = line.contains("dependencies");
        } else if let (true, Some((name, _))) = (is_listed, line.split_once('=')) {
            used.push(name.trim());
        }
    }
    let expected = [
        "eluslot-authority",
        "eluslot-authority-runner",
        "serde_json",
        "windows-sys",
    ];
    assert_eq!(used, expected);
    assert!(!package.contains("WinHttp") && !package.contains("WinSock"));
}

/// Three options, and each needs a value. No other one is prepared anywhere.
#[test]
fn s_p3_01_30_three_options_and_no_more() {
    let files = source_files();
    let (_, asked) = files.iter().find(|(file, _)| file == "asked.rs").unwrap();
    let mut options: Vec<&str> = literals(asked).filter(|t| t.starts_with("--")).collect();
    options.sort_unstable();
    assert_eq!(options, ["--pull-request", "--repository", "--work"]);
    // Nobody else looks at what was given.
    assert_eq!(count(&files, &["args_os"]), ["main.rs"]);
    assert!(count(&files, &["env", ":", ":", "args", "("]).is_empty());
    assert!(count(&files, &["env", ":", ":", "var"]).is_empty());
}

/// The writing part is another card. Until then there is no command for it, no option, and
/// nothing that is prepared.
#[test]
fn s_p3_01_30_nothing_here_writes() {
    let files = source_files();
    for (file, tokens) in &files {
        for token in tokens.iter().filter(|token| token.kind == Kind::Literal) {
            let text = token.text.trim_matches('"');
            let upper = ["POST", "PUT", "PATCH", "DELETE"];
            assert!(!upper.iter().any(|m| text.contains(m)), "{file}: {text}");
            let options = [
                "--input",
                "--field",
                "--raw-field",
                "-f",
                "-F",
                "-X",
                "graphql",
            ];
            let is_option = options.contains(&text) && (file, text) != (&"script.rs".into(), "-X");
            assert!(!is_option, "{file}: {text}");
            assert!(!text.contains("statuses/"), "{file}: {text}");
            let is_asked = text.starts_with("--write") || text.starts_with("--confirm");
            assert!(!is_asked, "{file}: {text}");
        }
        // No file is made either, but for the folder of `gh`.
        for name in [
            "File",
            "OpenOptions",
            "write",
            "create_dir_all",
            "rename",
            "copy",
        ] {
            assert!(!has(tokens, name), "{file}: {name}");
        }
        let makes = ["create_dir", "remove_dir", "remove_dir_all", "remove_file"];
        let is_made = makes.iter().any(|name| has(tokens, name));
        assert_eq!(is_made, file == STARTER, "{file}");
    }
    // The commands are in one file and only read.
    let of_get = files.iter().filter(|(_, tokens)| {
        let mut literals = tokens.iter().filter(|token| token.kind == Kind::Literal);
        literals.any(|token| token.text.trim_matches('"') == "GET")
    });
    let of_get: Vec<&str> = of_get.map(|(file, _)| &**file).collect();
    assert_eq!(of_get, ["commands.rs"]);
    let asked = count(&files, &["runner", ".", "run", "("]);
    assert_eq!(asked, ["platform.rs"]);
    // Each of them was compared with the list right before.
    let of = files
        .iter()
        .find(|(file, _)| file == "platform.rs")
        .unwrap();
    assert_eq!(support::source::checked_runs(&of.1), (1, 1));
    let args = [
        "api",
        "--method",
        "GET",
        "--hostname",
        "github.com",
        "--header",
        "Accept: application/vnd.github+json",
        "--header",
        "X-GitHub-Api-Version: 2022-11-28",
    ];
    let status = format!("repos/example/repo/statuses/{COMMIT}");
    let paths = [
        "repos/example/repo/pulls/7".to_owned(),
        format!("repos/example/repo/git/trees/{COMMIT}?recursive=1"),
    ];
    for path in &paths {
        let good = [&args[..], &[path]].concat();
        assert!(is_allowed("gh", &good), "{path}");
        for method in ["POST", "PUT", "PATCH", "DELETE", "get"] {
            let mut other = good.clone();
            other[2] = method;
            assert!(!is_allowed("gh", &other), "{method}");
        }
        // Two that belong together, at every place.
        for more in [
            ["-f", "state=success"],
            ["--method", "POST"],
            ["--input", "x"],
        ] {
            for at in 0..=good.len() {
                let mut other = good.clone();
                other.splice(at..at, more);
                assert!(!is_allowed("gh", &other), "{more:?} {at}");
            }
        }
        for more in ["-f", "--input", "state=success", "-XPOST"] {
            for at in 0..=good.len() {
                let mut other = good.clone();
                other.insert(at, more);
                assert!(!is_allowed("gh", &other), "{more} {at}");
            }
        }
    }
    for path in [
        &*status,
        &*format!("{status}?per_page=100&page=1"),
        &*format!("repos/example/repo/commits/{COMMIT}/statuses?per_page=100&page=1"),
        "graphql",
        "user",
        "repos/example/repo",
        "repos/example/repo/actions/secrets",
        "repos/example/repo/pulls/7/merge",
        "repos/example/repo/pulls/7?x=1",
        "repos/example/repo/../other/pulls/7",
        "repos/example/repo/contents/setup.py?ref=main",
        "/repos/example/repo/pulls/7",
        "https://example.com/repos/example/repo/pulls/7",
        "repos/../repo/pulls/7",
        "repos/exa mple/repo/pulls/7",
        "repos/example/repo/contents/.github/workflows/ci.yml?ref=main",
    ] {
        assert!(!is_allowed("gh", &[&args[..], &[path]].concat()), "{path}");
    }
    assert!(!is_allowed("git", &[&args[..], &[&paths[0]]].concat()));
}

/// Each list is asked only by its own program, and the one of the engine is as it was: it
/// does not know what only this tool asks for.
#[test]
fn s_p3_01_30_the_list_of_the_engine_is_another_one() {
    let args = [
        "api",
        "--method",
        "GET",
        "--hostname",
        "github.com",
        "--header",
        "Accept: application/vnd.github+json",
        "--header",
        "X-GitHub-Api-Version: 2022-11-28",
    ];
    for path in [
        "repos/example/repo/issues/7/timeline?per_page=100&page=1",
        "repos/example/repo/activity?ref=refs/heads/main&activity_type=force_push&per_page=100",
        "repos/example/repo/pulls?state=all&head=example:work&per_page=100&page=1",
    ] {
        let args = [&args[..], &[path]].concat();
        assert!(
            is_allowed("gh", &args) && !cmd::is_allowed("gh", &args),
            "{path}"
        );
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut packages = vec![root.join("../src-tauri/Cargo.toml")];
    for entry in std::fs::read_dir(root).unwrap() {
        let path = entry.unwrap().path();
        if !path.ends_with("confirm-tool") && path.join("Cargo.toml").is_file() {
            packages.push(path.join("Cargo.toml"));
        }
    }
    assert!(packages.len() > 3);
    for path in packages {
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("confirm-tool"), "{}", path.display());
    }
}

#[test]
fn s_p3_01_30_no_credential_in_a_text() {
    let files = source_files();
    let mut uses = Vec::new();
    for (file, tokens) in &files {
        // What is built for some systems only; the build has nothing of the kind.
        let expected: &[&str] = if file == STARTER { &SYSTEMS } else { &[] };
        let hits = conditional_code(tokens, expected);
        assert!(hits.is_empty(), "{file}: {hits:?}");
        if file != BUILD {
            for check in [told_secrets, free_errors] {
                let hits = check(tokens);
                assert!(hits.is_empty(), "{file}: {hits:?}");
            }
            // The record and the error, both made in the library.
            let expected = if file == "main.rs" { 2 } else { 0 };
            assert_eq!(prints(tokens).len(), expected, "{file}");
        }
        let tokens = without_tests(tokens);
        for i in tokens.iter().enumerate().filter(|(_, t)| t.is("reveal")) {
            let around = tokens[i.0 - 2..=i.0 + 2].iter().map(|t| &*t.text);
            uses.push(format!("{file}: {}", around.collect::<Vec<_>>().join(" ")));
        }
    }
    assert_eq!(
        uses,
        [
            "credential.rs: 0 . reveal ( )",
            "gh_runner.rs: : : reveal ) ;"
        ]
    );
}
