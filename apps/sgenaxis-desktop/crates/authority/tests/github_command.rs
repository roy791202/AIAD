//! Which commands may be run at all, and which credential they may be run with. Nothing here
//! starts a program or connects anywhere, and every credential is made up.
mod support;

use eluslot_authority::adapters::command_fake::{CommandAnswer, FakeCommandRunner};
use eluslot_authority::adapters::github::cmd::is_allowed;
use eluslot_authority::adapters::github::token::check_credential;
use eluslot_authority::adapters::seam::{CommandOutput, SecretSource};
use eluslot_authority::adapters::secret_fake::FakeSecretSource;
use eluslot_authority::adapters::secrets::{EnvSecretSource, PRODUCTION_VARIABLE, TEST_VARIABLE};
use eluslot_authority::ports::PortError;
use serde_json::{json, Value};
use support::source::{checked_runs, source_files, tokenize, Kind, Token};
use support::HEAD;

const BASE: &str = "3333333333333333333333333333333333333333";
const SECRET: &str = "github_pat_FAKE_TEST";
const POLICY_FILE: &str = "apps/sgenaxis-desktop/crates/authority/settings/merge_policy.json";
const GRANT_FILE: &str = "apps/sgenaxis-desktop/crates/authority/settings/merge_grant.json";
const REVOCATION_FILE: &str =
    "apps/sgenaxis-desktop/crates/authority/settings/merge_revocation.json";

fn read(path: &str) -> Vec<String> {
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
        path,
    ];
    args.map(str::to_owned).to_vec()
}

fn merge() -> Vec<String> {
    let args = [
        "pr",
        "merge",
        "7",
        "--repo",
        "github.com/example/repo",
        "--squash",
        "--match-head-commit",
        HEAD,
    ];
    args.map(str::to_owned).to_vec()
}

fn allows(args: &[String]) -> bool {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    is_allowed("gh", &args)
}

/// Every address that is read, one of each shape.
fn paths() -> Vec<String> {
    let repo = "repos/example/repo";
    let page = "per_page=100&page=1";
    vec![
        repo.to_owned(),
        format!("{repo}/pulls/7"),
        format!("{repo}/pulls/7/files?{page}"),
        format!("{repo}/pulls/7/reviews?{page}"),
        format!("{repo}/commits/{HEAD}/statuses?{page}"),
        format!("{repo}/rules/branches/release%2F1.0?per_page=100"),
        format!("{repo}/compare/{BASE}...{HEAD}?per_page=1&page=2"),
        format!("{repo}/git/trees/{HEAD}?recursive=1"),
        format!("{repo}/git/ref/heads/main"),
        format!("{repo}/actions/runs?event=pull_request&head_sha={HEAD}&{page}"),
        format!("{repo}/actions/runs?event=push&head_sha={HEAD}&{page}"),
        format!("{repo}/actions/runs/12/jobs?filter=latest&{page}"),
        format!("{repo}/contents/{POLICY_FILE}?ref={HEAD}"),
        format!("{repo}/contents/{GRANT_FILE}?ref={HEAD}"),
        format!("{repo}/contents/{REVOCATION_FILE}?ref={HEAD}"),
    ]
}

// --- 06-5: the list ----------------------------------------------------------------------

#[test]
fn s_p3_06_5_gh_command_allowlist() {
    assert!(allows(&merge()));
    for path in paths() {
        assert!(allows(&read(&path)), "{path}");
    }
    let refused: [&[&str]; 16] = [
        &[],
        &["api"],
        &["pr"],
        &["pr", "merge"],
        &["pr", "view", "7"],
        &["pr", "close", "7"],
        &["pr", "review", "7", "--approve"],
        &["repo", "delete", "example/repo"],
        &["auth", "token"],
        &["auth", "status"],
        &["config", "set", "git_protocol", "ssh"],
        &["alias", "set", "x", "pr merge"],
        &["extension", "exec", "x"],
        &["workflow", "run", "ci.yml"],
        &["secret", "list"],
        // An alias takes the place of a command.
        &["m", "7"],
    ];
    for args in refused {
        assert!(!is_allowed("gh", args), "{args:?}");
    }
}

/// Only this program, and only by this name: a path or an ending could be another file.
#[test]
fn s_p3_06_5_no_other_program() {
    let args = merge();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    for program in [
        "",
        "GH",
        "Gh",
        "gh ",
        " gh",
        "gh.exe",
        "gh.cmd",
        "./gh",
        "C:\\gh",
        "/usr/bin/gh",
        "git",
        "cmd",
        "sh",
        "hub",
        "gh\0",
        "\"gh\"",
        "g\u{127}",
    ] {
        assert!(!is_allowed(program, &args), "{program:?}");
    }
}

/// One argument taken away, put in, written twice, exchanged with its neighbour or written
/// in another way: none of it is the same command.
#[test]
fn s_p3_06_5_no_command_can_be_varied() {
    let more = [
        "--admin",
        "--admin=true",
        "--ADMIN",
        "--force",
        "-f",
        "--auto",
        "--merge",
        "--rebase",
        "-s",
        "-m",
        "-r",
        "--delete-branch",
        "-d",
        "--disable-auto",
        "--squash",
        "--squash=true",
        "--squash=false",
        "--body",
        "--subject=x",
        "--author-email",
        "--method",
        "--method=GET",
        "--method=PUT",
        "-XPUT",
        "-X",
        "GET",
        "POST",
        "--field=a=b",
        "-Fa=b",
        "-fa=b",
        "--raw-field",
        "--input",
        "--input=-",
        "--paginate",
        "--hostname=example.com",
        "--repo=example/other",
        "-R",
        "-Rexample/other",
        "--match-head-commit=",
        "--cache=1h",
        "--jq",
        "--template",
        "--include",
        "--silent",
        "--verbose",
        "--header",
        "--help",
        "--",
        "-",
        "",
        " ",
        "7",
        HEAD,
        "github.com/example/repo",
    ];
    let mut commands = vec![merge()];
    commands.extend(paths().iter().map(|path| read(path)));
    for command in &commands {
        let is_refused = |changed: &Vec<String>| {
            assert!(!allows(changed), "{changed:?}");
        };
        for at in 0..=command.len() {
            for word in more {
                let mut longer = command.clone();
                longer.insert(at, word.into());
                is_refused(&longer);
            }
        }
        for at in 0..command.len() {
            let with = |text: String| {
                let mut changed = command.clone();
                changed[at] = text;
                changed
            };
            let mut shorter = command.clone();
            shorter.remove(at);
            is_refused(&shorter);
            let mut twice = command.clone();
            twice.insert(at, command[at].clone());
            is_refused(&twice);
            let word = &command[at];
            for changed in [
                String::new(),
                format!(" {word}"),
                format!("{word} "),
                format!("{word}\n"),
                format!("{word}\0"),
                format!("\"{word}\""),
                format!("{word}\u{200b}"),
                format!("{word}=true"),
                format!("-{word}"),
                "$GH_REPO".into(),
                "${GH_TOKEN}".into(),
                "%GH_HOST%".into(),
                "$(x)".into(),
                "`x`".into(),
                "@file".into(),
            ] {
                is_refused(&with(changed));
            }
            // Fixed words in capitals. A name may have them, and is looked at elsewhere.
            let is_name = word.starts_with("repos/") || word.starts_with("github.com/");
            for other in [word.to_uppercase(), word.to_lowercase()] {
                if !is_name && other != *word {
                    is_refused(&with(other));
                }
            }
            if at + 1 < command.len() {
                // An option and its value in one, joined in the ways that `gh` knows.
                for join in ["=", " ", ""] {
                    let mut joined = command.clone();
                    let value = joined.remove(at + 1);
                    joined[at] = format!("{word}{join}{value}");
                    is_refused(&joined);
                }
                let mut swapped = command.clone();
                swapped.swap(at, at + 1);
                if swapped != *command {
                    is_refused(&swapped);
                }
            }
        }
    }
}

#[test]
fn s_p3_06_5_merge_names_exactly_one_thing() {
    let with = |at: usize, text: &str| {
        let mut args = merge();
        args[at] = text.into();
        args
    };
    for number in ["1", "4294967296", "18446744073709551615"] {
        assert!(allows(&with(2, number)), "{number}");
    }
    for number in [
        "0",
        "07",
        "+7",
        "-7",
        "7.0",
        "0x7",
        "#7",
        "7,8",
        "7 8",
        "\u{ff17}",
        "18446744073709551616",
        "feature",
        "github.com/example/repo/pull/7",
    ] {
        assert!(!allows(&with(2, number)), "{number}");
    }
    assert!(allows(&with(4, "github.com/Example/My_repo-1.x")));
    for repository in [
        "example/repo",
        "repo",
        "github.com/repo",
        "github.com/example/repo/x",
        "github.com/example/",
        "github.com//repo",
        "github.com/example/..",
        "github.com/-example/repo",
        "github.com/example/-repo",
        "github.com/example/re%70o",
        "github.com/example/repo?x",
        "github.com/example/repo#x",
        "github.com/ex\u{e4}mple/repo",
        "GitHub.com/example/repo",
        "github.com.example.com/example/repo",
        "example.com/example/repo",
        "example@github.com/example/repo",
        "github.com\\example\\repo",
    ] {
        assert!(!allows(&with(4, repository)), "{repository}");
    }
    let letters = "abcdef".repeat(7);
    let upper = letters[..40].to_uppercase();
    assert!(allows(&with(7, &letters[..40])));
    for head in ["", "HEAD", "main", &HEAD[1..], &format!("{HEAD}1"), &upper] {
        assert!(!allows(&with(7, head)), "{head}");
    }
}

/// Reads of the shapes above, of fixed commits, one page at a time, and nothing next to them.
#[test]
fn s_p3_06_5_reads_only_the_known_addresses() {
    for path in [
        format!("repos/example/repo/git/trees/{BASE}?recursive=1"),
        "repos/Example/My_repo-1.x".into(),
        "repos/example/repo/rules/branches/develop?per_page=100".into(),
        "repos/example/repo/pulls/7/files?per_page=100&page=30".into(),
        // Whose credential it is.
        "user".into(),
    ] {
        assert!(allows(&read(&path)), "{path}");
    }
    let mut refused: Vec<String> = [
        "",
        "/",
        "graphql",
        "user/",
        "/user",
        "USER",
        "User",
        "user ",
        "user?x=1",
        "user#x",
        "user/1",
        "user/keys",
        "user/emails",
        "https://api.github.com/user",
        "user/repos",
        "users/example",
        "orgs/example/repos",
        "repos",
        "repos/",
        "repos/example",
        "repos/example/",
        "repos/example/repo/",
        "repos/example/repo?x=1",
        "repos/example/..",
        "repos/../user",
        "repos/{owner}/{repo}",
        "repos/:owner/:repo/pulls/7",
        "repos/example/re%70o",
        "repos/example/repo/pulls",
        "repos/example/repo/pulls/07",
        "repos/example/repo/pulls/0",
        "repos/example/repo/pulls/7?x=1",
        "repos/example/repo/pulls/7/merge",
        "repos/example/repo/pulls/7/reviews",
        "repos/example/repo/pulls/7/../8",
        "repos/example/repo/pulls/7/files",
        "repos/example/repo/pulls/07/files?per_page=100&page=1",
        "repos/example/repo/pulls/x/reviews?per_page=100&page=1",
        "repos/example/repo/pulls/7/commits?per_page=100&page=1",
        "repos/example/repo/pulls/7/files?per_page=100",
        "repos/example/repo/pulls/7/files?per_page=99&page=1",
        "repos/example/repo/pulls/7/files?page=1&per_page=100",
        "repos/example/repo/pulls/7/files?per_page=100&page=0",
        "repos/example/repo/pulls/7/files?per_page=100&page=01",
        "repos/example/repo/pulls/7/files?per_page=100&page=",
        "repos/example/repo/pulls/7/files?per_page=100&page=1&page=2",
        "repos/example/repo/rules/branches/release/1.0?per_page=100",
        "repos/example/repo/rules/branches/release%2f1.0?per_page=100",
        "repos/example/repo/rules/branches/release%2F?per_page=100",
        "repos/example/repo/rules/branches/%2E%2E?per_page=100",
        "repos/example/repo/rules/branches/?per_page=100",
        "repos/example/repo/rules/branches/develop",
        "repos/example/repo/rulesets",
        "repos/example/repo/branches/main/protection",
        "repos/example/repo/actions/secrets",
        "repos/example/repo/actions/runs?event=pull_request",
        "repos/example/repo/actions/runs/0/jobs?filter=latest&per_page=100&page=1",
        "repos/example/repo/actions/runs/12/jobs?filter=all&per_page=100&page=1",
        "repos/example/repo/actions/runs/12/jobs?per_page=100&page=1",
        "repos/example/repo/actions/runs/12/rerun",
        "repos/example/repo/actions/runs/12/logs",
        "repos/example/repo/git/ref/heads/other",
        "repos/example/repo/git/ref/heads/main?x=1",
        "repos/example/repo/git/refs/heads/main",
        "repos/example/repo/git/trees/main?recursive=1",
        "repos/example/repo/git/trees/HEAD?recursive=1",
        "repos/example/repo/collaborators",
        "repos/example/repo/keys",
        "repos/example/repo/hooks",
    ]
    .map(str::to_owned)
    .to_vec();
    let letters = "ABCDEF".repeat(7);
    let upper = &letters[..40];
    let short = &HEAD[1..];
    let page = "per_page=100&page=1";
    refused.extend([
        format!("repos/example/repo/git/trees/{HEAD}"),
        format!("repos/example/repo/git/trees/{HEAD}?recursive=0"),
        format!("repos/example/repo/git/trees/{HEAD}?recursive=1&x=1"),
        format!("repos/example/repo/git/trees/{HEAD}?RECURSIVE=1"),
        format!("repos/example/repo/git/trees/{HEAD}/?recursive=1"),
        format!("repos/example/repo/git/trees/{upper}?recursive=1"),
        format!("repos/example/repo/git/trees/{short}?recursive=1"),
        format!("repos/example/repo/git/trees/{HEAD}1?recursive=1"),
        format!("repos/example/repo/git/trees/{HEAD}?recursive=1#x"),
        format!("repos/example/repo/git/blobs/{HEAD}"),
        format!("repos/example/repo/statuses/{HEAD}"),
        format!("repos/example/repo/commits/{HEAD}/status?{page}"),
        format!("repos/example/repo/commits/main/statuses?{page}"),
        format!("repos/example/repo/compare/{BASE}..{HEAD}?per_page=1&page=2"),
        format!("repos/example/repo/compare/main...{HEAD}?per_page=1&page=2"),
        format!("repos/example/repo/compare/{BASE}...{HEAD}...{HEAD}?per_page=1&page=2"),
        format!("repos/example/repo/compare/{BASE}...other:{HEAD}?per_page=1&page=2"),
        format!("repos/example/repo/compare/{BASE}...{HEAD}?per_page=1&page=1"),
        format!("repos/example/repo/actions/runs?event=schedule&head_sha={HEAD}&{page}"),
        format!("repos/example/repo/actions/runs?event=push&head_sha=main&{page}"),
        format!("repos/example/repo/actions/runs?event=push&event=push&head_sha={HEAD}&{page}"),
        format!("repos/example/repo/actions/runs?head_sha={HEAD}&event=push&{page}"),
        format!("repos/example/repo/contents/{POLICY_FILE}"),
        format!("repos/example/repo/contents/{POLICY_FILE}?ref=main"),
        format!("repos/example/repo/contents/{POLICY_FILE}?ref={HEAD}&ref=main"),
        format!("repos/example/repo/contents/other.json?ref={HEAD}"),
        format!("repos/example/repo/contents/{GRANT_FILE}"),
        format!("repos/example/repo/contents/{GRANT_FILE}?ref=main"),
        format!("repos/example/repo/contents/{GRANT_FILE}?ref={short}"),
        format!("repos/example/repo/contents/{GRANT_FILE}?ref={upper}"),
        format!("repos/example/repo/contents/{GRANT_FILE}?ref={HEAD}&ref=main"),
        format!("repos/example/repo/contents//{GRANT_FILE}?ref={HEAD}"),
        format!("repos/example/repo/contents/{GRANT_FILE}/x?ref={HEAD}"),
        format!("repos/example/repo/{GRANT_FILE}?ref={HEAD}"),
        format!("repos/example/repo/contents/{REVOCATION_FILE}"),
        format!("repos/example/repo/contents/{REVOCATION_FILE}?ref=main"),
        format!("repos/example/repo/contents/{REVOCATION_FILE}?ref={short}"),
        format!("repos/example/repo/contents/{REVOCATION_FILE}?ref={upper}"),
        format!("repos/example/repo/contents/{REVOCATION_FILE}?ref={HEAD}&ref=main"),
        format!("repos/example/repo/contents//{REVOCATION_FILE}?ref={HEAD}"),
        format!("repos/example/repo/contents/{REVOCATION_FILE}/x?ref={HEAD}"),
        format!("repos/example/repo/{REVOCATION_FILE}?ref={HEAD}"),
        format!("repos/example/repo/contents/merge_revocation.json?ref={HEAD}"),
        format!("repos/example/repo/contents/?ref={HEAD}"),
    ]);
    for path in paths() {
        refused.push(format!("/{path}"));
        refused.push(format!("https://api.github.com/{path}"));
        refused.push(format!("https://example.com/{path}"));
        refused.push(path.replace("repos/", "Repos/"));
        refused.push(path.replace("repos/", "repos//"));
        refused.push(path.replace("example/repo", "example/repo/x"));
        refused.push(format!("{path}#x"));
        refused.push(format!("{path}&x=1"));
        refused.push(format!("{path}%00"));
    }
    for path in refused {
        assert!(!allows(&read(&path)), "{path}");
    }
}

// --- 06-5: by the source -------------------------------------------------------------------

/// Texts with which a command could write, or get around the platform, however written.
fn risky_texts(tokens: &[Token]) -> Vec<String> {
    const WORDS: [&str; 8] = [
        "admin", "force", "bypass", "post", "put", "patch", "delete", "--auto",
    ];
    const OPTIONS: [&str; 6] = ["-f", "-F", "--field", "--raw-field", "--input", "-X"];
    let is_risky = |text: &str| {
        let lower = text.to_lowercase();
        let mut words = lower.split(|c: char| !c.is_ascii_alphanumeric() && c != '-');
        // As a command; the answers of `gh` that are known here start with the same word.
        lower == "graphql"
            || OPTIONS.iter().any(|option| text.starts_with(option))
            || words.any(|word| {
                let bare = word.trim_start_matches('-');
                WORDS.iter().any(|risky| word == *risky || bare == *risky)
            })
    };
    let literals = tokens.iter().filter(|t| t.kind == Kind::Literal);
    literals
        .filter(|t| is_risky(&t.text))
        .map(|t| format!("{}: {}", t.line, t.text))
        .collect()
}

#[test]
fn s_p3_06_5_every_command_is_checked_by_source() {
    let files = source_files();
    let github: Vec<_> = files
        .iter()
        .filter(|(file, _)| file.starts_with("adapters/github/"))
        .collect();
    assert_eq!(github.len(), 11);
    for (file, tokens) in &github {
        // `token` names the right that it refuses.
        let is_named = |hit: &String| file.ends_with("token.rs") && hit.ends_with(": admin");
        let mut hits = risky_texts(tokens);
        hits.retain(|hit| !is_named(hit));
        assert!(hits.is_empty(), "{file}: {hits:?}");
    }
    // Whoever runs a program asks the list first, and nobody else runs one.
    let runs: Vec<(&str, (usize, usize))> = files
        .iter()
        .map(|(file, tokens)| (file.as_str(), checked_runs(tokens)))
        .filter(|(_, (runs, _))| *runs > 0)
        .collect();
    let expected = [
        ("adapters/github/merge.rs", (1, 1)),
        ("adapters/github/read.rs", (1, 1)),
        ("adapters/github/status.rs", (1, 1)),
        ("adapters/github/token.rs", (1, 1)),
    ];
    assert_eq!(runs, expected);

    for code in [
        "let a = [\"pr\", \"merge\", \"--admin\"];",
        "let a = \"--admin=true\";",
        "let a = \"-XPUT\";",
        "let a = [\"--method\", \"Patch\"];",
        "let a = \"--force\";",
        "let a = \"-fa=b\";",
        "let a = \"graphql\";",
    ] {
        assert!(!risky_texts(&tokenize(code)).is_empty(), "{code}");
    }
    assert!(risky_texts(&tokenize("let a = [\"--repo\", \"compute\", \"output\"];")).is_empty());
}

/// Asking the list is not enough: its answer has to decide, about this very command.
#[test]
fn s_p3_06_5_an_ignored_answer_is_found() {
    const RUN: &str = "self.runner.run(program, args, None)";
    let runs = |code: String| checked_runs(&tokenize(&code));
    for check in [
        "if !is_allowed(program, args) { return None; }",
        "if !is_allowed(program, &args) { return Err(unclear()); }",
    ] {
        assert_eq!(runs(format!("{{ {check} {RUN} }}")), (1, 1), "{check}");
        let kept = format!("{{ {check} let output = runner.run(program, &args, x).ok()?; }}");
        assert_eq!(runs(kept), (1, 1), "{check}");
    }
    let check = "if !is_allowed(program, args) { return None; }";
    for ignored in [
        String::new(),
        "is_allowed(program, args);".into(),
        "let _ = is_allowed(program, args);".into(),
        "let ok = is_allowed(program, args);".into(),
        "drop(is_allowed(program, args));".into(),
        "assert!(is_allowed(program, args));".into(),
        "debug_assert!(is_allowed(program, args));".into(),
        "if is_allowed(program, args) { return None; }".into(),
        "if !is_allowed(program, args) { }".into(),
        "if !is_allowed(program, args) { log(); }".into(),
        "if !is_allowed(program, args) { log(); return None; }".into(),
        "if !is_allowed(program, args) && strict { return None; }".into(),
        "if strict && !is_allowed(program, args) { return None; }".into(),
        "if !is_allowed(program, args) || lax { return None; }".into(),
        "if !!is_allowed(program, args) { return None; }".into(),
        "if lax { } else if !is_allowed(program, args) { return None; }".into(),
        "if !is_allowed(\"gh\", args) { return None; }".into(),
        "if !is_allowed(program, other) { return None; }".into(),
        "if !is_allowed(program, args) { return Ok(output); }".into(),
        "// if !is_allowed(program, args) { return None; }\n".into(),
        // Not there in every build, or not a statement of its own.
        format!("#[cfg(test)] {check}"),
        format!("#[cfg_attr(all(), cfg(debug_assertions))] {check}"),
        format!("#![cfg(test)] {check}"),
        format!("let program = \"gh\"; #[cfg(windows)] {check}"),
        format!("{check} #[cfg(test)]"),
        "if !is_allowed(program, args) { #[cfg(test)] return None; }".into(),
        format!("let check = || {check};"),
        format!("strict && {check}"),
        format!("if strict {{ {check} }}"),
        format!("{check} let args = other;"),
        format!("{check} args = other;"),
        format!("{check} let program = other;"),
        format!("{check} self.change();"),
        format!("let check = || {{ {check} }};"),
    ] {
        assert_eq!(runs(format!("{{ {ignored} {RUN} }}")), (1, 0), "{ignored}");
    }
    for other in [
        "self.runner.run(program, other, None)",
        "self.runner.run(other, args, None)",
        "self.runner.run(\"gh\", args, None)",
        "CommandRunner::run(self.runner, program, args, None)",
    ] {
        assert_eq!(runs(format!("{{ {check} {other} }}")), (1, 0), "{other}");
    }
    for own in [
        "fn is_allowed() { }",
        "use x::y as is_allowed;",
        "let is_allowed = f;",
    ] {
        assert_eq!(runs(format!("{own} {{ {check} {RUN} }}")), (1, 0), "{own}");
    }
    // One check is for one command.
    assert_eq!(runs(format!("{{ {check} {RUN}; {RUN} }}")), (2, 1));
}

// --- 02-5: the credential --------------------------------------------------------------------

fn answered(exit_code: Option<i32>, stdout: impl ToString) -> CommandAnswer {
    Ok(CommandOutput {
        exit_code,
        stdout: stdout.to_string(),
        stderr: "FAKE stderr".into(),
    })
}

/// What the platform shows of the repository to a login that may only write.
fn repository() -> Value {
    json!({
        "full_name": "example/repo",
        "permissions": {
            "admin": false, "maintain": false, "push": true, "triage": true, "pull": true,
        },
    })
}

fn checked(answer: CommandAnswer) -> Result<(), PortError> {
    let runner = FakeCommandRunner::new(vec![answer]);
    let secrets = FakeSecretSource::with_secret(SECRET);
    let result = check_credential(&runner, &secrets, "example/repo");
    let calls = runner.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].program, "gh");
    assert_eq!(calls[0].args, read("repos/example/repo"));
    assert!(calls[0].has_credential);
    if let Err(PortError::Rejected(text) | PortError::Unavailable(text)) = &result {
        for foreign in ["FAKE", "github_pat", "example", "stderr"] {
            assert!(!text.contains(foreign), "{text}");
        }
    }
    result
}

#[test]
fn s_p3_02_5_overprivileged_token_refused() {
    assert_eq!(checked(answered(Some(0), repository())), Ok(()));
    let mut less = repository();
    less["permissions"]["push"] = json!(false);
    assert_eq!(checked(answered(Some(0), less)), Ok(()));

    for right in ["admin", "maintain", "something_new"] {
        let mut more = repository();
        more["permissions"][right] = json!(true);
        let result = checked(answered(Some(0), more));
        assert!(
            matches!(result, Err(PortError::Rejected(_))),
            "{right}: {result:?}"
        );
    }
}

/// What it may do has to be said clearly, and by this repository.
#[test]
fn s_p3_02_5_unclear_token_is_not_accepted() {
    let changed = |change: fn(&mut Value)| {
        let mut answer = repository();
        change(&mut answer);
        answered(Some(0), answer)
    };
    let twice =
        repository()
            .to_string()
            .replacen("\"admin\":false", "\"admin\":true,\"admin\":false", 1);
    for (i, answer) in [
        changed(|a| a["permissions"] = json!(null)),
        changed(|a| a["permissions"] = json!({})),
        changed(|a| a["permissions"] = json!([])),
        changed(|a| a["permissions"]["admin"] = json!(null)),
        changed(|a| a["permissions"]["admin"] = json!("false")),
        changed(|a| a["permissions"]["maintain"] = json!(0)),
        changed(|a| a["permissions"]["push"] = json!("yes")),
        changed(|a| drop(a["permissions"].as_object_mut().unwrap().remove("admin"))),
        changed(|a| drop(a["permissions"].as_object_mut().unwrap().remove("maintain"))),
        changed(|a| a["full_name"] = json!("example/other")),
        changed(|a| a["full_name"] = json!("Example/repo")),
        changed(|a| a["full_name"] = json!(null)),
        answered(Some(0), twice),
        answered(Some(0), ""),
        answered(Some(0), "[]"),
        answered(Some(1), repository()),
        answered(None, repository()),
        Err(PortError::Unavailable("FAKE".into())),
        Err(PortError::Rejected("FAKE".into())),
    ]
    .into_iter()
    .enumerate()
    {
        let result = checked(answer);
        assert!(
            matches!(result, Err(PortError::Unavailable(_))),
            "{i}: {result:?}"
        );
    }
}

/// Without a credential, or for something that is no repository, nothing is asked.
#[test]
fn s_p3_02_5_nothing_is_asked_without_need() {
    let runner = FakeCommandRunner::new(vec![answered(Some(0), repository())]);
    let missing = check_credential(&runner, &FakeSecretSource::default(), "example/repo");
    assert!(matches!(missing, Err(PortError::Unavailable(_))));
    let secrets = FakeSecretSource::with_secret(SECRET);
    for name in [
        "",
        "repo",
        "example/repo/pulls/7",
        "example/repo?x=1",
        "../user",
    ] {
        assert!(check_credential(&runner, &secrets, name).is_err(), "{name}");
    }
    assert_eq!(runner.calls(), []);
}

/// Two variables, and each source names its own one only. Neither is set where tests run.
#[test]
fn s_p3_02_5_test_and_production_token_are_apart() {
    assert_ne!(TEST_VARIABLE, PRODUCTION_VARIABLE);
    assert!(!TEST_VARIABLE.contains("PROD") && !PRODUCTION_VARIABLE.contains("TEST"));
    let missing = |source: EnvSecretSource, own: &str, other: &str| {
        // Never look at what a real one holds.
        if std::env::var_os(own).is_some() {
            return;
        }
        let Err(PortError::Unavailable(text)) = source.secret() else {
            panic!("a credential from somewhere else");
        };
        assert!(text.contains(own) && !text.contains(other), "{text}");
    };
    missing(
        EnvSecretSource::for_test(),
        TEST_VARIABLE,
        PRODUCTION_VARIABLE,
    );
    missing(
        EnvSecretSource::for_production(),
        PRODUCTION_VARIABLE,
        TEST_VARIABLE,
    );
}
