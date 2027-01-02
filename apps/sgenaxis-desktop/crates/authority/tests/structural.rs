//! The surface must offer no way around the platform rules. Checked by type and by
//! scanning `src/`; the samples below live in `tests/`, which is not scanned.
mod support;

use eluslot_authority::adapters::github::merge::GitHubMergeExecutor;
use eluslot_authority::adapters::seam::{CommandRunner, SecretSource};
use eluslot_authority::core::contracts::{AuthorityRequest, AuthorizedMerge};
use eluslot_authority::ports::{
    MergeExecutorPort, MergeReceipt, PlatformStatusPort, PolicyPort, PortError,
};
use std::mem::size_of;
use std::path::Path;
use support::source::{
    closing, conditional_code, files_under, forbidden_names, free_errors, layer, prints,
    source_files, starts_with, tokenize, told_secrets, without_tests, words, Kind, SourceFile,
    Token,
};

/// Autonomy may be read, or fixed to `false`; anything else could turn it on.
fn can_enable_autonomy(tokens: &[Token], i: usize) -> bool {
    if !words(&tokens[i].text).concat().contains("autonom") {
        return false;
    }
    let after = &tokens[i + 1..];
    let is_any = |forms: &[&[&str]]| forms.iter().any(|f| starts_with(after, f));
    let declares_fn = i > 0 && tokens[i - 1].is("fn");
    if declares_fn || is_any(&[&["("]]) {
        return !is_any(&[&["(", ")"], &["(", "&", "self", ")"]]);
    }
    is_any(&[&[":"], &["="], &["|", "="], &["^", "="]])
        && !is_any(&[
            &[":", ":"],
            &["=", "="],
            &["=", ">"],
            &["=", "false"],
            &[":", "false"],
            &[":", "bool", "=", "false"],
        ])
}

/// Core has to name what it refuses; `surface.rs` checks core and app by name.
fn forbidden_surface(file: &str, tokens: &[Token]) -> Vec<String> {
    let mut hits = Vec::new();
    if !matches!(layer(file), "core" | "app") {
        hits.extend(forbidden_names(tokens));
    }
    let enables = |i: &usize| tokens[*i].kind == Kind::Ident && can_enable_autonomy(tokens, *i);
    hits.extend((0..tokens.len()).filter(enables).map(|i| &tokens[i]));
    hits.iter()
        .map(|t| format!("{file}:{}: {}", t.line, t.text))
        .collect()
}

/// Names of the functions declared in the ports layer.
fn port_functions() -> Vec<String> {
    let mut names: Vec<String> = source_files()
        .iter()
        .filter(|(file, _)| layer(file) == "ports")
        .flat_map(|(_, tokens)| tokens.windows(2))
        .filter(|pair| pair[0].is("fn"))
        .map(|pair| pair[1].text.clone())
        .collect();
    names.sort();
    names
}

#[test]
fn s_da_structural_no_forbidden_surface() {
    let hits: Vec<String> = source_files()
        .iter()
        .flat_map(|(file, tokens)| forbidden_surface(file, tokens))
        .collect();
    assert!(hits.is_empty(), "forbidden surface: {hits:#?}");
}

/// Covers the surface part of S-DA-01-4; "only DENIED is reachable" needs the evaluator.
#[test]
fn s_da_01_4_no_bypass_force_selfgrant_autonomy_surface() {
    // A new port method, even a defaulted one, has to be reviewed here.
    assert_eq!(
        port_functions(),
        [
            "append",
            "apply_merge",
            "certification",
            "complete",
            "fmt",
            "grant",
            "in_flight",
            "next_decision_id",
            "now_utc",
            "policy",
            "publish_asset",
            "register_verified",
            "release",
            "reserve",
            "revoke",
            "state",
            "status",
            "verify",
        ]
    );
    // The token is all a merge can be told.
    type ApplyMerge =
        fn(&mut dyn MergeExecutorPort, AuthorizedMerge) -> Result<MergeReceipt, PortError>;
    let _: ApplyMerge = |port, operation| port.apply_merge(operation);
    // Callable through a shared reference, so these ports only read.
    let _ = |port: &dyn PlatformStatusPort, request: &AuthorityRequest| port.status(request);
    let _ = |port: &dyn PolicyPort, request: &AuthorityRequest| port.policy(request);
}

#[test]
fn should_catch_forbidden_surface_in_any_spelling() {
    for (file, code) in [
        ("ports/mod.rs", "trait P { fn bypass_protection(&self); }"),
        ("ports/mod.rs", "trait P { fn /* c */ Force_Push(&self); }"),
        ("ports/mod.rs", "trait P { fn forcepush(&self); }"),
        ("ports/mod.rs", "trait P { fn merge(&self, force: bool); }"),
        ("ports/mod.rs", "trait P { fn r#self_grant(&self); }"),
        (
            "ports/mod.rs",
            "trait P { fn set_enabled(&self, on: bool); }",
        ),
        ("ports/new.rs", "struct SelfModifyAuthority;"),
        ("ports/new.rs", "const AUTO_MERGE: bool = true;"),
        ("adapters/x.rs", "// ok\nfn automerge() {}"),
        (
            "adapters/x.rs",
            "let u = \"http://x\"; push(\"--force-push\");",
        ),
        ("adapters/x.rs", "fn set_autonomous(&mut self, on: bool) {}"),
        ("adapters/x.rs", "fn enableAutonomy<T>(t: T) {}"),
        ("adapters/x.rs", "s.autonomous_enabled = true;"),
        ("adapters/x.rs", "S { AUTONOMOUS_ENABLED: true }"),
        ("moved/x.rs", "fn bypass() {}"),
        ("app/x.rs", "struct R { autonomous_enabled: bool }"),
    ] {
        let hits = forbidden_surface(file, &tokenize(code));
        assert!(!hits.is_empty(), "missed in {file}: {code}");
    }
}

#[test]
fn should_not_report_harmless_code_as_forbidden_surface() {
    for (file, code) in [
        (
            "ports/mod.rs",
            "/// never bypass, no force_push\ntrait P { fn status(&self); }",
        ),
        (
            "ports/mod.rs",
            "trait P { fn enforced(&self); fn asset_enabled(&self); }",
        ),
        (
            "ports/mod.rs",
            "trait P { fn autonomous_enabled(&self) -> bool; }",
        ),
        ("adapters/x.rs", "const AUTONOMOUS_ENABLED: bool = false;"),
        ("adapters/x.rs", "if s.autonomous_enabled == true {}"),
        ("core/x.rs", "enum Forbidden { SelfGrant, ForcePush }"),
    ] {
        let hits = forbidden_surface(file, &tokenize(code));
        assert!(hits.is_empty(), "false alarm: {hits:?}");
    }
}

// --- P3: the real adapters -----------------------------------------------------------

fn adapters() -> Vec<SourceFile> {
    let files = source_files().into_iter();
    let files: Vec<_> = files.filter(|(f, _)| layer(f) == "adapters").collect();
    // The real ones are among them.
    for real in ["github/merge.rs", "registry/mod.rs", "secrets/mod.rs"] {
        let real = format!("adapters/{real}");
        assert!(files.iter().any(|(file, _)| *file == real), "{real}");
    }
    files
}

/// `check` on every file, as `file:line: what`.
fn found_in(files: &[SourceFile], check: impl Fn(&[Token]) -> Vec<String>) -> Vec<String> {
    let of_file = |(file, tokens): &SourceFile| {
        let hits = check(tokens).into_iter();
        hits.map(|hit| format!("{file}:{hit}")).collect::<Vec<_>>()
    };
    files.iter().flat_map(of_file).collect()
}

/// A name put together from parts cannot be read here, so the ways to do so are refused.
fn bypass_names(tokens: &[Token]) -> Vec<String> {
    let is_built = |w: &&[Token]| (w[0].is("concat") || w[0].is("stringify")) && w[1].is("!");
    let built = tokens.windows(2).filter(is_built).map(|w| &w[0]);
    let hits = forbidden_names(tokens).into_iter().chain(built);
    hits.map(|t| format!("{}: {}", t.line, t.text)).collect()
}

#[test]
fn s_p3_06_1_no_forbidden_identifiers() {
    let files = adapters();
    let hits = found_in(&files, bypass_names);
    assert!(hits.is_empty(), "{hits:#?}");
    for name in [
        "force_push",
        "ForcePush",
        "push_forced",
        "bypass",
        "BYPASS_PROTECTION",
        "self_grant",
        "selfGrant",
        "self_modify",
        "SelfModifyAuthority",
    ] {
        for code in [
            format!("pub fn {name}(&self) {{}}"),
            format!("fn f({name}: bool) {{}}"),
            format!("struct S {{ {name}: u8 }}"),
            format!("let a = [\"--{name}\"];"),
        ] {
            assert_eq!(bypass_names(&tokenize(&code)).len(), 1, "{code}");
        }
    }
    assert_eq!(
        bypass_names(&tokenize("concat!(\"self_\", \"grant\")")).len(),
        1
    );
    let harmless = "// bypass\nfn enforced(&self) { [a, b].concat(); }";
    assert!(bypass_names(&tokenize(harmless)).is_empty());
}

/// Every `impl` that is about this type, with the functions in it that others can call: those
/// of a trait, and those with any kind of `pub`.
fn surface_of(name: &str, tokens: &[Token]) -> Vec<String> {
    let text = |tokens: &[Token]| {
        let words: Vec<&str> = tokens.iter().map(|t| t.text.as_str()).collect();
        words.join(" ")
    };
    let mut found = Vec::new();
    for start in (0..tokens.len()).filter(|i| tokens[*i].is("impl")) {
        let Some(open) = (start..tokens.len()).find(|i| tokens[*i].is("{")) else {
            continue;
        };
        let header = &tokens[start..open];
        if !header.iter().any(|t| t.is(name)) {
            continue;
        }
        found.push(text(header));
        let is_of_trait = header.iter().any(|t| t.is("for"));
        let body = &tokens[open + 1..closing(tokens, open)];
        for at in (0..body.len()).filter(|i| body[*i].is("fn")) {
            let item = body[..at]
                .iter()
                .rposition(|t| ["}", ";", "{", "]"].iter().any(|end| t.is(end)));
            let item = item.map_or(0, |i| i + 1);
            let end = (at..body.len()).find(|i| body[*i].is("{")).unwrap();
            if is_of_trait || body[item..at].iter().any(|t| t.is("pub")) {
                found.push(text(&body[item..end]));
            }
        }
    }
    found
}

/// The port is told what to merge by a token alone. The token can be read but not changed,
/// and it names one pull request of one repository, its head, and its target.
#[test]
fn s_p3_06_3_merge_port_narrow() {
    type Merge = Result<MergeReceipt, PortError>;
    let _: fn(&mut dyn MergeExecutorPort, AuthorizedMerge) -> Merge =
        |p, token| p.apply_merge(token);
    let _: for<'a, 'b> fn(&'a mut GitHubMergeExecutor<'b>, AuthorizedMerge) -> Merge =
        |real, token| real.apply_merge(token);
    let _: [fn(&AuthorizedMerge) -> &str; 3] = [
        AuthorizedMerge::repository,
        AuthorizedMerge::expected_head_sha,
        AuthorizedMerge::target,
    ];
    let _: fn(&AuthorizedMerge) -> u64 = AuthorizedMerge::pr_number;

    // Nobody gives the token another function, or another trait, anywhere.
    let all = |files: &[SourceFile], name: &str| -> Vec<String> {
        let of_file = files
            .iter()
            .map(|(file, tokens)| (file, surface_of(name, tokens)));
        of_file
            .flat_map(|(file, found)| found.into_iter().map(move |f| format!("{file}: {f}")))
            .collect()
    };
    let files = source_files();
    let read = |name: &str, answer: &str| {
        format!("core/contracts.rs: pub fn {name} ( & self ) - > {answer}")
    };
    assert_eq!(
        all(&files, "AuthorizedMerge"),
        [
            "core/contracts.rs: impl AuthorizedMerge".to_owned(),
            read("operation_key", "& OperationKey"),
            read("grant_version", "u64"),
            read("repository", "& str"),
            read("pr_number", "u64"),
            read("expected_head_sha", "& str"),
            read("target", "& str"),
        ]
    );
    // The port is one function. What the executors are is checked in `executor_structural.rs`.
    let (_, ports) = files.iter().find(|(f, _)| f == "ports/mod.rs").unwrap();
    let port = (0..ports.len())
        .find(|i| starts_with(&ports[*i..], &["trait", "MergeExecutorPort", "{"]))
        .expect("the port, without another trait that it needs");
    let whole = tokenize(
        "{ fn apply_merge(&mut self, operation: AuthorizedMerge) -> Result<MergeReceipt, PortError>; }",
    );
    let whole: Vec<&str> = whole.iter().map(|t| t.text.as_str()).collect();
    assert!(starts_with(&ports[port + 2..], &whole));
}

/// It is made from what runs the program and where the credential is, has room for nothing
/// else, and can only be told to merge.
#[test]
fn s_p3_03_5_no_force_bypass_param() {
    type New<'a> = fn(&'a dyn CommandRunner, &'a dyn SecretSource) -> GitHubMergeExecutor<'a>;
    let _: New<'_> = GitHubMergeExecutor::new;
    let two = size_of::<&dyn CommandRunner>() + size_of::<&dyn SecretSource>();
    assert_eq!(size_of::<GitHubMergeExecutor<'_>>(), two);

    let surface = |files: &[SourceFile]| -> Vec<String> {
        let of_file = |(_, tokens): &SourceFile| surface_of("GitHubMergeExecutor", tokens);
        files.iter().flat_map(of_file).collect()
    };
    let expected = [
        "impl < ' a > GitHubMergeExecutor < ' a >",
        "pub fn new ( runner : & ' a dyn CommandRunner , secrets : & ' a dyn SecretSource ) - > Self",
        "impl MergeExecutorPort for GitHubMergeExecutor < ' _ >",
        "fn apply_merge ( & mut self , operation : AuthorizedMerge ) - > Result < MergeReceipt , PortError >",
    ];
    let files = source_files();
    assert_eq!(surface(&files), expected);
    // Nothing else in its file is for others, and no name there says anything else.
    let (_, tokens) = files
        .iter()
        .find(|(f, _)| f == "adapters/github/merge.rs")
        .unwrap();
    assert_eq!(tokens.iter().filter(|t| t.is("pub")).count(), 2);
    assert!(forbidden_names(tokens).is_empty());

    for more in [
        "impl GitHubMergeExecutor<'_> { pub fn set_strict(&mut self, on: bool) {} }",
        "impl GitHubMergeExecutor<'_> { fn a() {} pub(super) fn to(&mut self, target: &str) {} }",
        "impl Extend<u8> for GitHubMergeExecutor<'_> { fn extend(&mut self) {} }",
    ] {
        let mut changed = files.clone();
        changed.push(("adapters/github/more.rs".into(), tokenize(more)));
        assert_eq!(surface(&changed).len(), expected.len() + 2, "{more}");
    }
    let private = surface_of(
        "X",
        &tokenize("impl X { fn a() {} } impl Y { pub fn b() {} }"),
    );
    assert_eq!(private, ["impl X"]);
}

/// What the adapters declare for credentials: everything in `secrets` and its fake, and what
/// in the seams has a credential in it.
fn credential_types(files: &[SourceFile]) -> Vec<String> {
    let mut found = Vec::new();
    for (file, tokens) in files {
        let is_own = file.starts_with("adapters/secret");
        let tokens = without_tests(tokens);
        for i in 0..tokens.len().saturating_sub(1) {
            let declares = ["struct", "enum", "trait", "type", "union"];
            if !declares.iter().any(|t| tokens[i].is(t)) {
                continue;
            }
            let end = |i: usize| ["{", ";"].iter().any(|t| tokens[i].is(t));
            let end = (i..tokens.len()).find(|i| end(*i)).unwrap();
            let body = &tokens[i..=closing(&tokens, end).min(tokens.len() - 1)];
            if is_own || (file == "adapters/seam.rs" && body.iter().any(|t| t.is("Secret"))) {
                found.push(tokens[i + 1].text.clone());
            }
        }
    }
    found
}

fn is_inner(file: &str) -> bool {
    matches!(layer(file), "core" | "ports" | "app")
}

#[test]
fn s_p3_02_4_cred_type_not_in_inner() {
    let files = source_files();
    let types = credential_types(&files);
    for known in [
        "Secret",
        "SecretSource",
        "EnvSecretSource",
        "CommandRunner",
        "HttpClient",
    ] {
        assert!(types.iter().any(|t| t == known), "{known}: {types:?}");
    }
    let names = |tokens: &[Token]| -> Vec<String> {
        let is_one = |t: &&Token| types.iter().any(|name| t.is(name)) || t.is("reveal");
        let hits = tokens.iter().filter(is_one);
        hits.map(|t| format!("{}: {}", t.line, t.text)).collect()
    };
    let inner: Vec<SourceFile> = files.into_iter().filter(|(f, _)| is_inner(f)).collect();
    assert!(!inner.is_empty());
    let hits = found_in(&inner, names);
    assert!(hits.is_empty(), "{hits:#?}");
    assert_eq!(names(&tokenize("fn f(with: &seam::Secret) {}")).len(), 1);
    assert!(names(&tokenize("// Secret\nlet s = \"Secret\";")).is_empty());
}

/// A type, a field or a parameter that is named after a credential. To look for texts that
/// resemble one is the work of `app`, so other names are no sign of anything.
fn credential_places(tokens: &[Token]) -> Vec<String> {
    const WORDS: [&str; 6] = ["secret", "credential", "token", "password", "bearer", "pat"];
    let is_place = |i: &usize| {
        let declares = ["struct", "enum", "trait", "type", "union"];
        let is = |at: usize, text: &str| tokens.get(at).is_some_and(|t| t.is(text));
        let is_type = *i > 0 && declares.iter().any(|t| tokens[*i - 1].is(t));
        let is_field = is(*i + 1, ":") && !is(*i + 2, ":") && !(*i > 0 && is(*i - 1, ":"));
        let words = words(&tokens[*i].text);
        let is_named = WORDS.iter().any(|w| words.iter().any(|word| word == w));
        tokens[*i].kind == Kind::Ident && (is_type || is_field) && is_named
    };
    let found = (0..tokens.len()).filter(is_place);
    found
        .map(|i| format!("{}: {}", tokens[i].line, tokens[i].text))
        .collect()
}

#[test]
fn s_p3_06_4_no_cred_type_leak() {
    let files = source_files().into_iter();
    let inner: Vec<SourceFile> = files.filter(|(f, _)| is_inner(f)).collect();
    for layer in ["core/", "ports/", "app/"] {
        assert!(inner.iter().any(|(f, _)| f.starts_with(layer)), "{layer}");
    }
    let hits = found_in(&inner, credential_places);
    assert!(hits.is_empty(), "{hits:#?}");
    for code in [
        "pub struct ApiToken(String);",
        "type Credential = String;",
        "pub struct Ports { pub github_token: String }",
        "trait P { fn status(&self, credential: &str); }",
        "enum E { A { secret: u8 } }",
    ] {
        assert_eq!(credential_places(&tokenize(code)).len(), 1, "{code}");
    }
    let harmless = "fn has_token(text: &str) { Merge(token) => token::x(), \"secret:\" }";
    assert!(credential_places(&tokenize(harmless)).is_empty());
}

/// Nothing is printed or logged, no credential, approval or output of a program is put into
/// a text, and where a program is asked the errors are fixed texts. That the values do not
/// come out is tested with the adapters themselves, as in `s_p3_03_7_no_secret_in_audit`.
#[test]
fn s_p3_02_3_no_secret_in_audit_log() {
    let files = source_files();
    for check in [prints, told_secrets, free_errors, approvals_read, reveals] {
        let hits = found_in(&files, check);
        assert!(hits.is_empty(), "{hits:#?}");
    }
    for code in [
        "println!(\"x\");",
        "dbg!(x);",
        "log::info!(\"x\");",
        "writeln!(std::io::stderr(), \"x\");",
        "use std::io::stdout;",
        "let mut o = io::stdout();",
    ] {
        assert!(!prints(&tokenize(code)).is_empty(), "{code}");
    }
    assert!(prints(&tokenize("o.stdout; c.stdout(Stdio::piped()); e.error(x)")).is_empty());
    for code in [
        "format!(\"for {approval_ref}\")",
        "format!(\"for {approval_ref:?}\")",
        "format!(\"for {}\", grant.approval_ref)",
        "panic!(\"{}\", secret.reveal())",
        "PortError::Rejected(grant.approval_ref.clone())",
        "let why = &grant.approval_ref; PortError::Rejected(why.clone())",
        "let mut a = secret.reveal().to_owned(); format!(\"{a}\")",
        "fn no(why: &str) -> PortError { x } no(&output.stderr)",
        "let no = |why: &str| Err(PortError::Rejected(why.into())); no(token)",
        "Rationale { reason: grant.approval_ref.clone(), evidence_refs }",
        "AuditEvent { external_operation_id: Some(token), ..event }",
        "x.expect(&credential)",
    ] {
        assert!(!told_secrets(&tokenize(code)).is_empty(), "{code}");
    }
    for code in [
        "format!(\"{{token}} {field}\")",
        "PortError::Rejected(\"no credential\".into())",
        "let found = named_by(&grant.approval_ref); format!(\"{found}\")",
        "fn because(a: u8) -> Rationale { f(token) }",
        "#[cfg(test)] mod tests { fn f() { format!(\"{token}\"); } }",
    ] {
        assert!(told_secrets(&tokenize(code)).is_empty(), "{code}");
    }
    let asking = |code: &str| free_errors(&tokenize(&format!("use CommandRunner; {code}")));
    for code in [
        "PortError::Rejected(answer)",
        "PortError::Rejected(format!(\"x\"))",
        "run().map_err(PortError::Unavailable)",
        "use PortError::Rejected as No;",
        "let no = |why: &str| PortError::Rejected(other.into());",
        "let no = |why: &str| PortError::Rejected(why.into()); no(said)",
        "fn no(why: &str) -> PortError { PortError::Rejected(why.into()) } no(&said)",
    ] {
        assert!(!asking(code).is_empty(), "{code}");
    }
    for code in [
        "Err(PortError::Rejected(_)) => Err(PortError::Unavailable(\"x\".into()))",
        "let no = |why: &str| PortError::Rejected(why.into()); no(\"x\"); no(NOT_KNOWN)",
        "fn no(why: &str) -> PortError { PortError::Rejected(why.into()) } no(\"x\")",
        "let no = || PortError::Rejected(\"x\".into()); x.ok_or_else(no)",
    ] {
        assert!(asking(code).is_empty(), "{code}");
    }
    assert!(free_errors(&tokenize("PortError::Rejected(answer)")).is_empty());
}

/// `core`, which decides, reads the reference for one thing: whether it is a clear name.
fn approvals_read(tokens: &[Token]) -> Vec<String> {
    // An adapter compares and stores it.
    if !tokens.iter().any(|t| t.is("RequestSnapshot")) {
        return Vec::new();
    }
    let known = ["(", "approval_ref", ",", "&", "grant", "."];
    let is_known = |i: usize| {
        i >= 6 && (0..6).all(|k| tokens[i - 6 + k].text == known[k]) && tokens[i + 1].is(")")
    };
    let is_read = |i: &usize| tokens[*i].is("approval_ref") && *i > 0 && tokens[*i - 1].is(".");
    let found = (0..tokens.len()).filter(|i| is_read(i) && !is_known(*i));
    found
        .map(|i| format!("{}: {}", tokens[i].line, tokens[i].text))
        .collect()
}

/// The engine never takes the text out of a credential; whoever starts the program does.
fn reveals(tokens: &[Token]) -> Vec<String> {
    let tokens = without_tests(tokens);
    let is_use = |i: &usize| tokens[*i].is("reveal") && !(*i > 0 && tokens[*i - 1].is("fn"));
    let found = (0..tokens.len()).filter(is_use);
    found
        .map(|i| format!("{}: reveal", tokens[i].line))
        .collect()
}

/// The list of commands and all that asks it are the same in every build. Elsewhere only
/// the kind of system makes a difference.
#[test]
fn s_p3_06_1_the_command_check_is_in_every_build() {
    let conditional = |file: &str, tokens: &[Token]| {
        let asks = ["is_allowed", "CommandRunner"];
        let has_commands = file.starts_with("adapters/github/")
            || tokens.iter().any(|t| asks.iter().any(|name| t.is(name)));
        let systems: &[&str] = match has_commands {
            true => &[],
            false => &["#[cfg(windows)]", "#[cfg(not(windows))]"],
        };
        conditional_code(tokens, systems)
    };
    let files = source_files();
    assert!(files.iter().any(|(f, _)| f == "adapters/github/cmd.rs"));
    for (file, tokens) in &files {
        let hits = conditional(file, tokens);
        assert!(hits.is_empty(), "{file}: {hits:?}");
    }
    for code in [
        "#[cfg(debug_assertions)] fn is_allowed() {}",
        "#[cfg(not(windows))] fn is_allowed() {}",
        "#[cfg_attr(all(), cfg(test))] use super::cmd::is_allowed;",
        "fn is_allowed() -> bool { cfg!(debug_assertions) && is_merge() }",
        "debug_assert!(is_allowed(program, args));",
        "#[cfg(test)] fn is_allowed() {}",
        "#![cfg(test)] fn is_allowed() {}",
        "#[path = \"other.rs\"] mod cmd;",
        "#[r#cfg(test)] mod cmd;",
    ] {
        let hits = conditional("adapters/github/x.rs", &tokenize(code));
        assert!(!hits.is_empty(), "{code}");
    }
    let harmless = "// cfg\n#[cfg(test)] mod tests { #[cfg(unix)] fn f() {} } fn g(path: &str) {}";
    assert!(conditional("adapters/github/x.rs", &tokenize(harmless)).is_empty());
    assert!(!conditional(
        "adapters/x.rs",
        &tokenize("#[cfg(debug_assertions)] fn f() {}")
    )
    .is_empty());
}

/// Each place that names the executor that really merges, with what is around it.
fn named_executor(files: &[SourceFile]) -> Vec<String> {
    let mut found = Vec::new();
    for (file, tokens) in files {
        for i in (0..tokens.len()).filter(|i| tokens[*i].is("GitHubMergeExecutor")) {
            let around = &tokens[i.saturating_sub(1)..tokens.len().min(i + 2)];
            let around: Vec<&str> = around.iter().map(|t| t.text.as_str()).collect();
            found.push(format!("{file}: {}", around.join(" ")));
        }
    }
    found
}

/// Only its own file and the one that puts the engine together name it, so it has no second
/// name there or anywhere else that the other checks would overlook. Another file that is to
/// use it has to be reviewed here.
#[test]
fn s_p3_04_15_only_one_file_names_the_executor() {
    let runner = Path::new(env!("CARGO_MANIFEST_DIR")).join("../authority-runner/src");
    let mut files = source_files();
    let of_the_engine = files.len();
    files.extend(files_under(&runner));
    assert!(of_the_engine < files.len() && files.iter().any(|(f, _)| f == "comparison.rs"));
    let own = [
        "adapters/github/merge.rs: struct GitHubMergeExecutor <",
        "adapters/github/merge.rs: > GitHubMergeExecutor <",
        "adapters/github/merge.rs: for GitHubMergeExecutor <",
        // Something has to hand it to the engine. It is brought in by its own name, and made
        // once, as one of the ports of `execute` (PD-P3-DA-ASSEMBLY-01).
        "assembly.rs: : GitHubMergeExecutor ;",
        "assembly.rs: mut GitHubMergeExecutor :",
    ];
    assert_eq!(named_executor(&files), own);
    for code in [
        "use eluslot_authority::adapters::github::merge::GitHubMergeExecutor;",
        "use super::merge::GitHubMergeExecutor as Merge;",
        "pub use merge::{other, GitHubMergeExecutor as _};",
        "type Merge<'a> = merge::GitHubMergeExecutor<'a>;",
        "fn with(x: &mut GitHubMergeExecutor<'_>) {}",
        "let name = r#GitHubMergeExecutor::new(a, b);",
    ] {
        for file in [
            "adapters/github/merge.rs",
            "app/execute.rs",
            "assembly.rs",
            "comparison.rs",
        ] {
            let mut more = files.clone();
            more.push((file.to_owned(), tokenize(code)));
            assert_ne!(named_executor(&more), own, "{file}: {code}");
        }
    }
    let harmless = tokenize("// GitHubMergeExecutor\nlet s = \"GitHubMergeExecutor\";");
    assert!(named_executor(&[("x.rs".to_owned(), harmless)]).is_empty());
}
