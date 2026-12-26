//! Pins what the package may contain, declare and call. Scanning text has limits: it
//! cannot see macro output, built-up strings or a harmless name for a harmful thing.
mod support;

use eluslot_authority::adapters::seam::*;
use eluslot_authority::core::contracts::*;
use eluslot_authority::ports::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::ops::Range;
use std::process::Command;
use support::source::{
    closing, forbidden_names, layer, package_files, source_files, starts_with, tokenize, Kind,
    SourceFile, Token,
};

fn at(file: &str, token: &Token) -> String {
    format!("{file}:{}: {}", token.line, token.text)
}

/// Runs `check` on every file of `src/`.
fn in_sources(check: impl Fn(&str, &[Token]) -> Vec<String>) -> Vec<String> {
    let files = source_files();
    assert!(!files.is_empty(), "no sources found");
    files.iter().flat_map(|(f, t)| check(f, t)).collect()
}

fn assert_caught(check: impl Fn(&str, &[Token]) -> Vec<String>, samples: &[(&str, &str)]) {
    for (file, code) in samples {
        let hits = check(file, &tokenize(code));
        assert!(!hits.is_empty(), "missed in {file}: {code}");
    }
}

fn assert_quiet(check: impl Fn(&str, &[Token]) -> Vec<String>, samples: &[(&str, &str)]) {
    for (file, code) in samples {
        let hits = check(file, &tokenize(code));
        assert!(hits.is_empty(), "false alarm: {hits:?}");
    }
}

// --- Targets -------------------------------------------------------------------------

/// `surface.rs` is the one file that may start a process: it asks cargo for the manifest.
fn unexpected_target(file: &str, tokens: &[Token]) -> Vec<String> {
    let parts: Vec<&str> = file.split('/').collect();
    let expected = matches!(
        parts[..],
        ["src", "lib.rs"]
            | ["src", "core" | "app" | "ports" | "adapters", ..]
            | ["tests", _]
            | ["tests", "support", _]
    );
    if !expected {
        return vec![format!("{file}: unexpected source file")];
    }
    if parts[0] != "tests" {
        return Vec::new();
    }
    let reaches_out = |t: &&Token| {
        t.kind == Kind::Ident
            && (["net", "include", "macro_rules"].contains(&t.text.as_str())
                || (t.is("process") && file != "tests/surface.rs"))
    };
    tokens
        .iter()
        .filter(reaches_out)
        .map(|t| at(file, t))
        .collect()
}

#[test]
fn s_da_structural_only_expected_targets() {
    let files: Vec<SourceFile> = package_files();
    let hits: Vec<String> = files
        .iter()
        .flat_map(|(f, t)| unexpected_target(f, t))
        .collect();
    assert!(hits.is_empty(), "{hits:#?}");
    assert_caught(
        unexpected_target,
        &[
            ("build.rs", ""),
            ("examples/a.rs", ""),
            ("benches/a.rs", ""),
            ("src/bin/a.rs", ""),
            ("src/main.rs", ""),
            ("other/a.rs", ""),
            ("tests/a.rs", "use std::{fmt, net::TcpStream};"),
            ("tests/support/a.rs", "std::process::Command::new(x);"),
        ],
    );
    assert_quiet(
        unexpected_target,
        &[
            ("src/adapters/x.rs", ""),
            (
                "tests/a.rs",
                "let sample = \"use std::net;\"; // std::process",
            ),
        ],
    );
}

// --- Manifest ------------------------------------------------------------------------

fn manifest_violations(package: &Value) -> Vec<String> {
    let mut hits = Vec::new();
    for dependency in package["dependencies"].as_array().expect("dependencies") {
        let plain = dependency["name"] == "serde_json"
            && ["rename", "kind", "target", "path", "registry"]
                .iter()
                .all(|k| dependency[*k].is_null())
            && dependency["source"] == "registry+https://github.com/rust-lang/crates.io-index";
        if !plain {
            hits.push(format!("dependency: {dependency}"));
        }
    }
    for target in package["targets"].as_array().expect("targets") {
        let path = target["src_path"]
            .as_str()
            .expect("src_path")
            .replace('\\', "/");
        let expected = (target["kind"] == json!(["lib"])
            && path.ends_with("/authority/src/lib.rs"))
            || (target["kind"] == json!(["test"]) && path.contains("/authority/tests/"));
        if !expected {
            hits.push(format!("target: {target}"));
        }
    }
    if package["features"] != json!({}) {
        hits.push(format!("features: {}", package["features"]));
    }
    hits
}

fn cargo_package() -> Value {
    let output = Command::new(env!("CARGO"))
        .args([
            "metadata",
            "--no-deps",
            "--offline",
            "--format-version",
            "1",
        ])
        .args([
            "--manifest-path",
            concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml"),
        ])
        .output()
        .expect("run cargo metadata");
    assert!(output.status.success(), "cargo metadata failed");
    let metadata: Value = serde_json::from_slice(&output.stdout).expect("metadata JSON");
    let packages = metadata["packages"].as_array().expect("packages");
    let own = packages.iter().find(|p| p["name"] == "eluslot-authority");
    own.expect("own package").clone()
}

/// Read through cargo, so no spelling of the manifest can hide an entry. Indirect
/// dependencies are not checked here; `Cargo.lock` needs review for those.
#[test]
fn s_da_structural_manifest_is_closed() {
    let package = cargo_package();
    assert_eq!(manifest_violations(&package), Vec::<String>::new());
    assert_eq!(package["dependencies"].as_array().unwrap().len(), 1);

    let dependency = &package["dependencies"][0];
    let changed = |key: &str, value: Value| {
        let mut entry = dependency.clone();
        entry[key] = value;
        entry
    };
    for entry in [
        changed("name", json!("reqwest")),
        changed("rename", json!("json")),
        changed("kind", json!("build")),
        changed("kind", json!("dev")),
        changed("target", json!("cfg(windows)")),
        changed("source", json!("git+https://example.com/x")),
        changed("path", json!("../x")),
    ] {
        let mut bad = package.clone();
        bad["dependencies"].as_array_mut().unwrap().push(entry);
        assert_eq!(manifest_violations(&bad).len(), 1);
    }
    for target in [
        json!({"kind": ["custom-build"], "src_path": "x/authority/build.rs"}),
        json!({"kind": ["example"], "src_path": "x/authority/examples/a.rs"}),
        json!({"kind": ["bin"], "src_path": "x/authority/src/main.rs"}),
        json!({"kind": ["lib"], "src_path": "x/authority/src/other.rs"}),
        json!({"kind": ["test"], "src_path": "x/elsewhere/a.rs"}),
    ] {
        let mut bad = package.clone();
        bad["targets"].as_array_mut().unwrap().push(target);
        assert_eq!(manifest_violations(&bad).len(), 1);
    }
    let mut bad = package.clone();
    bad["features"] = json!({"testing": []});
    assert_eq!(manifest_violations(&bad).len(), 1);
}

// --- Names in core and app -----------------------------------------------------------

/// How `core/contracts.rs` names what it refuses: the variants, then `as_str`.
const REFUSED: [&str; 12] = [
    "SelfGrant",
    "SelfModifyAuthority",
    "BypassPlatformProtection",
    "ForcePush",
    "SelfGrant",
    "self_grant",
    "SelfModifyAuthority",
    "self_modify_authority",
    "BypassPlatformProtection",
    "bypass_platform_protection",
    "ForcePush",
    "force_push",
];

/// Stricter than declarations only: core and app have no reason to mention these names.
fn forbidden_inner_names(file: &str, tokens: &[Token]) -> Vec<String> {
    if !matches!(layer(file), "core" | "app") {
        return Vec::new();
    }
    let found = forbidden_names(tokens);
    if file == "core/contracts.rs" && found.iter().map(|t| t.text.as_str()).eq(REFUSED) {
        return Vec::new();
    }
    found.into_iter().map(|t| at(file, t)).collect()
}

#[test]
fn s_da_structural_inner_layers_declare_nothing_forbidden() {
    let hits = in_sources(forbidden_inner_names);
    assert!(hits.is_empty(), "{hits:#?}");
    assert_caught(
        forbidden_inner_names,
        &[
            ("core/x.rs", "pub enum MergeMode { Normal, Force }"),
            ("core/x.rs", "type ForcePush = u8;"),
            ("core/x.rs", "struct SelfGrant;"),
            ("app/x.rs", "const AUTO_MERGE: bool = true;"),
            ("app/x.rs", "use crate::core::x as bypass;"),
            ("app/x.rs", "fn run(force: bool) {}"),
            ("app/x.rs", "pub(crate) async fn admin_merge() {}"),
            ("core/x.rs", "trait P { fn force_push(&self) {} }"),
            (
                "core/x.rs",
                "pub struct R { pub bypass_platform_protection: bool }",
            ),
            (
                "core/contracts.rs",
                "enum ForbiddenAction { SelfGrant, ForcePush }",
            ),
        ],
    );
    assert_quiet(
        forbidden_inner_names,
        &[
            (
                "core/x.rs",
                "/// never bypass\nfn enforced(a: Action) { Forbidden(_) => a.as_str() }",
            ),
            ("app/x.rs", "let asset_enabled = reinforced;"),
        ],
    );
}

// --- Port signatures -----------------------------------------------------------------

/// Methods of every trait declared in a file, defaulted ones included.
fn trait_methods(tokens: &[Token]) -> BTreeMap<String, Vec<String>> {
    let mut traits = BTreeMap::new();
    for i in (0..tokens.len()).filter(|i| tokens[*i].is("trait")) {
        let open = (i..tokens.len())
            .find(|k| tokens[*k].is("{"))
            .expect("trait body");
        let body = &tokens[open..closing(tokens, open)];
        let methods = body.windows(2).filter(|pair| pair[0].is("fn"));
        traits.insert(
            tokens[i + 1].text.clone(),
            methods.map(|pair| pair[1].text.clone()).collect(),
        );
    }
    traits
}

/// A trait that is not listed here, or a method added to one that is, is reported.
fn unpinned_methods(_file: &str, tokens: &[Token]) -> Vec<String> {
    let pinned: BTreeMap<&str, &[&str]> = BTreeMap::from([
        (
            "RegistryPort",
            &["grant", "register_verified", "revoke"][..],
        ),
        ("IdentityPort", &["verify"]),
        ("CertificationPort", &["certification"]),
        ("ClockPort", &["now_utc"]),
        ("PolicyPort", &["policy"]),
        ("PlatformStatusPort", &["status"]),
        ("MergeExecutorPort", &["apply_merge"]),
        ("PublishExecutorPort", &["publish_asset"]),
        ("AuditStorePort", &["next_decision_id", "append"]),
        (
            "IdempotencyStorePort",
            &["state", "reserve", "complete", "release", "in_flight"],
        ),
        // PD-P3-DA-SHELL-01: not ports, but just as narrow.
        ("CommandRunner", &["run"]),
        ("HttpClient", &["get"]),
        ("SecretSource", &["secret"]),
    ]);
    trait_methods(tokens)
        .into_iter()
        .filter(|(name, methods)| {
            pinned
                .get(name.as_str())
                .map_or(true, |expected| methods != expected)
        })
        .map(|(name, methods)| format!("{name}: {methods:?}"))
        .collect()
}

type PortResult<T> = Result<T, PortError>;

#[test]
fn s_da_structural_port_signatures_are_pinned() {
    let hits = in_sources(unpinned_methods);
    assert!(hits.is_empty(), "{hits:#?}");
    let declared = in_sources(|_, tokens| trait_methods(tokens).into_keys().collect());
    assert_eq!(declared.len(), 13);

    type Key = OperationKey;
    type Req = AuthorityRequest;
    type InFlight = Vec<(String, OperationRecord)>;
    let _: fn(&dyn RegistryPort, &Req) -> PortResult<Option<Grant>> = |p, r| p.grant(r);
    let _: fn(&mut dyn RegistryPort, Grant) -> PortResult<()> = |p, g| p.register_verified(g);
    let _: fn(&mut dyn RegistryPort, &str) -> PortResult<()> = |p, id| p.revoke(id);
    let _: fn(&dyn IdentityPort, &Grant) -> PortResult<IdentityStatus> = |p, g| p.verify(g);
    let _: fn(&dyn CertificationPort, &Grant) -> PortResult<CertificationStatus> =
        |p, g| p.certification(g);
    let _: fn(&dyn ClockPort) -> PortResult<String> = |p| p.now_utc();
    let _: fn(&dyn PolicyPort, &Req) -> PortResult<PolicyStatus> = |p, r| p.policy(r);
    let _: fn(&dyn PlatformStatusPort, &Req) -> PortResult<PlatformStatus> = |p, r| p.status(r);
    let _: fn(&mut dyn MergeExecutorPort, AuthorizedMerge) -> PortResult<MergeReceipt> =
        |p, o| p.apply_merge(o);
    let _: fn(&mut dyn PublishExecutorPort, AuthorizedPublish) -> PortResult<PublishReceipt> =
        |p, o| p.publish_asset(o);
    let _: fn(&mut dyn AuditStorePort) -> PortResult<String> = |p| p.next_decision_id();
    let _: fn(&mut dyn AuditStorePort, &AuditEvent) -> PortResult<()> = |p, e| p.append(e);
    let _: fn(&dyn IdempotencyStorePort, &Key) -> PortResult<Option<OperationRecord>> =
        |p, k| p.state(k);
    let _: fn(
        &mut dyn IdempotencyStorePort,
        &Key,
        u64,
        &str,
    ) -> PortResult<Option<OperationRecord>> = |p, k, v, t| p.reserve(k, v, t);
    let _: fn(&mut dyn IdempotencyStorePort, &Key, u64, ExecutorOutcome, &str) -> PortResult<()> =
        |p, k, v, o, id| p.complete(k, v, o, id);
    let _: fn(&mut dyn IdempotencyStorePort, &Key, u64) -> PortResult<()> =
        |p, k, v| p.release(k, v);
    let _: fn(&dyn IdempotencyStorePort) -> PortResult<InFlight> = |p| p.in_flight();
    type Run = fn(&dyn CommandRunner, &str, &[&str], Option<&Secret>) -> PortResult<CommandOutput>;
    let _: Run = |r, program, args, secret| r.run(program, args, secret);
    let _: fn(&dyn HttpClient, &str, Option<&Secret>) -> PortResult<HttpResponse> =
        |c, url, secret| c.get(url, secret);
    let _: fn(&dyn SecretSource) -> PortResult<Secret> = |s| s.secret();

    assert_caught(
        unpinned_methods,
        &[
            ("ports/mod.rs", "pub trait Extra { fn skip_checks(&self); }"),
            ("app/x.rs", "trait Local { fn override_rules(&self) {} }"),
            (
                "ports/mod.rs",
                "trait ClockPort { fn now_utc(&self); fn set(&mut self) {} }",
            ),
            ("ports/mod.rs", "trait IdentityPort { }"),
            (
                "adapters/seam.rs",
                "trait HttpClient { fn get(&self); fn post(&self); }",
            ),
        ],
    );
    assert_quiet(
        unpinned_methods,
        &[
            (
                "ports/mod.rs",
                "pub trait ClockPort: Send { fn now_utc(&self) -> [u8; 4]; }",
            ),
            (
                "adapters/x.rs",
                "impl ClockPort for X { fn now_utc(&self) {} } impl X { fn new() {} }",
            ),
        ],
    );
    // An added parameter breaks the pointers above; its name is reported as well.
    for name in ["overwrite", "replace_existing"] {
        let code = format!("fn publish_asset(&mut self, {name}: bool);");
        assert_eq!(forbidden_names(&tokenize(&code)).len(), 1);
    }
}

// --- Registering grants --------------------------------------------------------------

/// Only definitions may name it: calls, paths and function values are all reported.
fn grant_registrations(file: &str, tokens: &[Token]) -> Vec<String> {
    (0..tokens.len())
        .filter(|i| tokens[*i].is("register_verified") && !(*i > 0 && tokens[*i - 1].is("fn")))
        .map(|i| at(file, &tokens[i]))
        .collect()
}

#[test]
fn s_da_structural_nothing_registers_grants() {
    let hits = in_sources(grant_registrations);
    assert!(hits.is_empty(), "{hits:#?}");
    assert_caught(
        grant_registrations,
        &[
            (
                "adapters/x.rs",
                "fn seed(r: &mut R, g: Grant) { r.register_verified(g); }",
            ),
            ("app/x.rs", "RegistryPort::register_verified(r, g);"),
            (
                "app/x.rs",
                "let f = <R as RegistryPort>::r#register_verified;",
            ),
        ],
    );
    assert_quiet(
        grant_registrations,
        &[
            (
                "ports/mod.rs",
                "trait RegistryPort { fn register_verified(&mut self, g: Grant); }",
            ),
            (
                "adapters/x.rs",
                "// r.register_verified(g)\nimpl R { fn registered(&self) {} }",
            ),
        ],
    );
}

// --- Tokens and call sites -----------------------------------------------------------

const TOKENS: [&str; 2] = ["AuthorizedMerge", "AuthorizedPublish"];
const TOKEN_CARRIERS: [&str; 4] = [
    "AuthorizedMerge",
    "AuthorizedPublish",
    "AuthorizedOperation",
    "Authorization",
];

fn mentions(tokens: &[Token], names: &[&str]) -> bool {
    tokens.iter().any(|t| names.iter().any(|n| t.is(n)))
}

struct Function<'a> {
    name: &'a Token,
    returns: &'a [Token],
    body: Range<usize>,
}

/// Every named function; `returns` is everything between the parameters and the body.
fn functions(tokens: &[Token]) -> Vec<Function<'_>> {
    let mut found = Vec::new();
    for i in (0..tokens.len()).filter(|i| tokens[*i].is("fn")) {
        let Some(name) = tokens.get(i + 1).filter(|t| t.kind == Kind::Ident) else {
            continue; // a function pointer type
        };
        let (mut at, mut angle) = (i + 2, 0);
        while at < tokens.len() && (angle > 0 || !tokens[at].is("(")) {
            if tokens[at].is("<") {
                angle += 1;
            } else if tokens[at].is(">") && !tokens[at - 1].is("-") {
                angle -= 1;
            }
            at += 1;
        }
        let returns = closing(tokens, at) + 1;
        let mut end = returns;
        while end < tokens.len() && !tokens[end].is("{") && !tokens[end].is(";") {
            end = if tokens[end].is("[") {
                closing(tokens, end)
            } else {
                end
            } + 1;
        }
        let has_body = tokens.get(end).is_some_and(|t| t.is("{"));
        let body = end..if has_body { closing(tokens, end) } else { end };
        found.push(Function {
            name,
            returns: &tokens[returns.min(end)..end],
            body,
        });
    }
    found
}

/// `(header, body)` of every `impl` block.
fn impl_blocks(tokens: &[Token]) -> Vec<(&[Token], Range<usize>)> {
    let starts_item = |i: usize| i == 0 || ["}", ";", "]", "{"].iter().any(|p| tokens[i - 1].is(p));
    (0..tokens.len())
        .filter(|i| tokens[*i].is("impl") && starts_item(*i))
        .filter_map(|i| {
            let open = (i..tokens.len()).find(|k| tokens[*k].is("{"))?;
            Some((&tokens[i + 1..open], open..closing(tokens, open)))
        })
        .collect()
}

/// Whether the type name at `i` starts a struct literal or pattern.
fn builds(tokens: &[Token], i: usize) -> bool {
    if !tokens.get(i + 1).is_some_and(|t| t.is("{")) {
        return false;
    }
    let mut start = i;
    while start >= 3 && tokens[start - 1].is(":") && tokens[start - 2].is(":") {
        start -= 3;
    }
    let before = &tokens[..start];
    let declares = before
        .last()
        .is_some_and(|t| ["struct", "enum", "impl", "for"].iter().any(|k| t.is(k)));
    let returned = before.len() >= 2 && starts_with(&before[before.len() - 2..], &["-", ">"]);
    !declares && !returned
}

/// Calls, paths and function values outside the one file that may use them.
fn misplaced_calls(file: &str, tokens: &[Token]) -> Vec<String> {
    const EXECUTE: &str = "app/execute.rs";
    const EVALUATOR: &str = "core/evaluator.rs";
    let rules = [
        // name, where it is defined ("" = any port or adapter), who may use it
        ("apply_merge", "", EXECUTE),
        ("publish_asset", "", EXECUTE),
        ("authorize", EVALUATOR, EXECUTE),
        ("for_allowed_request", "core/contracts.rs", EVALUATOR),
    ];
    let mut hits = Vec::new();
    for (i, token) in tokens.iter().enumerate() {
        for (name, home, user) in rules {
            let defines = i > 0 && tokens[i - 1].is("fn");
            let allowed = if defines {
                home.is_empty() || home == file
            } else {
                user == file
            };
            if token.is(name) && !allowed {
                hits.push(at(file, token));
            }
        }
    }
    hits
}

/// Another way to build, copy, rename or pass on a snapshot or a token.
fn misplaced_construction(file: &str, tokens: &[Token]) -> Vec<String> {
    let functions = functions(tokens);
    let mint = functions
        .iter()
        .find(|f| file == "core/contracts.rs" && f.name.is("for_allowed_request"))
        .map_or(0..0, |f| f.body.clone());
    let mut hits = Vec::new();
    for (i, token) in tokens.iter().enumerate() {
        let is_token = TOKENS.iter().any(|t| token.is(t));
        let is_snapshot = token.is("RequestSnapshot");
        let allowed = if is_token {
            mint.contains(&i)
        } else {
            file == "app/evaluate.rs"
        };
        let aliased = tokens.get(i + 1).is_some_and(|t| t.is("as"))
            || (i > 0 && tokens[i - 1].is("=") && tokens.get(i + 1).is_some_and(|t| t.is(";")));
        let carries = TOKEN_CARRIERS.iter().any(|t| token.is(t));
        if ((is_token || is_snapshot) && builds(tokens, i) && !allowed)
            || ((carries || is_snapshot) && aliased)
        {
            hits.push(at(file, token));
        }
    }
    for f in &functions {
        let allowed = match file {
            "core/contracts.rs" => f.name.is("for_allowed_request"),
            "core/evaluator.rs" => f.name.is("authorize"),
            _ => false,
        };
        if mentions(f.returns, &TOKEN_CARRIERS) && !allowed {
            hits.push(at(file, f.name));
        }
    }
    for (header, body) in impl_blocks(tokens) {
        let target = header.iter().position(|t| t.is("for")).map_or(0, |i| i + 1);
        let (of_token, of_snapshot) = (
            mentions(&header[target..], &TOKEN_CARRIERS),
            mentions(&header[target..], &["RequestSnapshot"]),
        );
        if of_token && target > 0 {
            hits.push(format!("{file}: trait implemented for a token"));
        }
        for i in body
            .clone()
            .filter(|i| (of_token || of_snapshot) && tokens[*i].is("Self"))
        {
            if builds(tokens, i) {
                hits.push(at(file, &tokens[i]));
            }
        }
        for f in functions
            .iter()
            .filter(|f| of_token && body.contains(&f.body.start))
        {
            if mentions(f.returns, &["Self"]) && f.body != mint {
                hits.push(at(file, f.name));
            }
        }
    }
    hits
}

/// The doctests cannot see a derive that is added together with a changed example.
fn token_derives(_file: &str, tokens: &[Token]) -> Vec<String> {
    let debug_only = ["#", "[", "derive", "(", "Debug", ")", "]", "pub", "struct"];
    (0..tokens.len())
        .filter(|i| {
            *i > 0 && tokens[*i - 1].is("struct") && TOKENS.iter().any(|t| tokens[*i].is(t))
        })
        .filter(|i| {
            let start = i.saturating_sub(debug_only.len());
            let more = start > 0 && tokens[start - 1].is("]");
            more || !starts_with(&tokens[start..*i], &debug_only)
        })
        .map(|i| format!("{} derives more than Debug", tokens[i].text))
        .collect()
}

#[test]
fn s_da_structural_call_sites_are_fixed() {
    for check in [misplaced_calls, misplaced_construction, token_derives] {
        let hits = in_sources(check);
        assert!(hits.is_empty(), "{hits:#?}");
    }
    assert_caught(
        misplaced_calls,
        &[
            ("adapters/x.rs", "port.apply_merge(token);"),
            ("app/reconcile.rs", "MergeExecutorPort::apply_merge(p, t);"),
            (
                "app/evaluate.rs",
                "let f = PublishExecutorPort::publish_asset;",
            ),
            (
                "app/reconcile.rs",
                "use crate::core::evaluator::{authorize as a};",
            ),
            ("core/x.rs", "fn authorize() {}"),
            (
                "core/diff_scope.rs",
                "AuthorizedOperation::for_allowed_request(r, 1);",
            ),
        ],
    );
    assert_quiet(
        misplaced_calls,
        &[
            (
                "app/execute.rs",
                "authorize(&s); ports.merge.apply_merge(t);",
            ),
            (
                "adapters/x.rs",
                "impl MergeExecutorPort for F { fn apply_merge(&mut self) {} }",
            ),
            (
                "app/evaluate.rs",
                "// authorize\nlet authorized = \"authorize\";",
            ),
        ],
    );
    assert_caught(
        misplaced_construction,
        &[
            (
                "app/execute.rs",
                "let s = RequestSnapshot { now: None, ..old };",
            ),
            ("core/x.rs", "contracts::RequestSnapshot { now }"),
            (
                "app/execute.rs",
                "use crate::core::contracts::RequestSnapshot as S;",
            ),
            ("app/execute.rs", "type S = RequestSnapshot;"),
            (
                "core/contracts.rs",
                "impl RequestSnapshot { fn f() { Self { now } } }",
            ),
            (
                "core/contracts.rs",
                "fn mint() { AuthorizedMerge { target }; }",
            ),
            (
                "core/evaluator.rs",
                "fn for_allowed_request() { AuthorizedPublish { digest }; }",
            ),
            (
                "core/contracts.rs",
                "impl AuthorizedMerge { fn f(&self) { Self { target }; } }",
            ),
            (
                "core/contracts.rs",
                "impl AuthorizedMerge { fn again(&self) -> Option<Self> {} }",
            ),
            (
                "core/contracts.rs",
                "impl Clone for AuthorizedMerge { fn clone(&self) -> Self {} }",
            ),
            ("core/contracts.rs", "type T = AuthorizedMerge;"),
            (
                "core/x.rs",
                "fn f<F: Fn(u8) -> u8>(f: F) -> Vec<AuthorizedOperation> {}",
            ),
            ("app/execute.rs", "fn again(s: &S) -> Authorization { }"),
        ],
    );
    assert_quiet(
        misplaced_construction,
        &[
            ("app/evaluate.rs", "fn c() -> RequestSnapshot { RequestSnapshot { now } }"),
            ("app/x.rs", "fn f(s: &RequestSnapshot) -> RequestSnapshot { s.clone() }"),
            ("core/contracts.rs", "pub struct AuthorizedMerge { a: u8 } impl AuthorizedMerge { fn a(&self) -> u8 {} }"),
            (
                "core/contracts.rs",
                "impl AuthorizedOperation { fn for_allowed_request() -> Option<Self> { AuthorizedMerge { target } } }",
            ),
            ("core/evaluator.rs", "pub fn authorize(s: &S) -> Authorization { }"),
            ("ports/mod.rs", "trait M { fn apply_merge(&mut self, o: AuthorizedMerge) -> R; }"),
        ],
    );
    assert_caught(
        token_derives,
        &[
            (
                "core/contracts.rs",
                "#[derive(Debug, Clone)] pub struct AuthorizedMerge { }",
            ),
            (
                "core/contracts.rs",
                "#[derive(Clone)] #[derive(Debug)] pub struct AuthorizedPublish { }",
            ),
        ],
    );
    assert_quiet(
        token_derives,
        &[(
            "core/contracts.rs",
            "#[derive(Debug)] pub struct AuthorizedMerge { }",
        )],
    );
}

// --- Every use of a token or key -----------------------------------------------------
//
// An allowlist: the four names below may appear in `src/` only as written here. A later
// ticket that needs another use, or changes pinned code, updates `PINNED` or `USAGES` in
// the same PR, so that the reviewer sees it. Comments and whitespace do not matter.
//
// `core/contracts.rs` can reach the private fields, so all of it stays free of `mut`,
// child modules, field assignments and `use` lines that are not pinned.

const SEALED: [&str; 4] = [
    "AuthorizedMerge",
    "AuthorizedPublish",
    "AuthorizedOperation",
    "OperationKey",
];

/// Code that must exist exactly once, word for word. It holds every method of a token or
/// key and every place that builds one.
const PINNED: &[(&str, &str)] = &[
    (
        "core/contracts.rs",
        "use std::ops::Range;",
    ),
    (
        "core/contracts.rs",
        r#"
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct OperationKey(String);
"#,
    ),
    (
        "core/contracts.rs",
        r#"
impl OperationKey {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn for_request(request: &AuthorityRequest) -> OperationKey {
        let pr_number = request.pr_number.map(|n| n.to_string());
        let head_sha = request.head_sha.as_deref();
        let asset = request.asset.as_ref();
        let details = match request.action {
            Action::PrMerge => vec![pr_number.as_deref(), head_sha],
            Action::AssetPublish => vec![
                asset.map(|a| a.version.as_str()),
                asset.map(|a| a.digest.as_str()),
            ],
            Action::Forbidden(_) => vec![
                pr_number.as_deref(),
                head_sha,
                asset.map(|a| a.version.as_str()),
                asset.map(|a| a.digest.as_str()),
            ],
        };
        let common = [request.action.as_str(), &request.resource, &request.target];
        let segments = common.into_iter().map(Some).chain(details);
        OperationKey(segments.map(key_segment).collect())
    }
}
"#,
    ),
    (
        "core/contracts.rs",
        r#"
#[derive(Debug)]
pub struct AuthorizedMerge {
    operation_key: OperationKey,
    grant_version: u64,
    repository: String,
    pr_number: u64,
    expected_head_sha: String,
    target: String,
}
"#,
    ),
    (
        "core/contracts.rs",
        r#"
impl AuthorizedMerge {
    pub fn operation_key(&self) -> &OperationKey {
        &self.operation_key
    }
    pub fn grant_version(&self) -> u64 {
        self.grant_version
    }
    pub fn repository(&self) -> &str {
        &self.repository
    }
    pub fn pr_number(&self) -> u64 {
        self.pr_number
    }
    pub fn expected_head_sha(&self) -> &str {
        &self.expected_head_sha
    }
    pub fn target(&self) -> &str {
        &self.target
    }
}
"#,
    ),
    (
        "core/contracts.rs",
        r#"
#[derive(Debug)]
pub struct AuthorizedPublish {
    operation_key: OperationKey,
    grant_version: u64,
    asset_id: String,
    channel: String,
    version: String,
    digest: String,
}
"#,
    ),
    (
        "core/contracts.rs",
        r#"
impl AuthorizedPublish {
    pub fn operation_key(&self) -> &OperationKey {
        &self.operation_key
    }
    pub fn grant_version(&self) -> u64 {
        self.grant_version
    }
    pub fn asset_id(&self) -> &str {
        &self.asset_id
    }
    pub fn channel(&self) -> &str {
        &self.channel
    }
    pub fn version(&self) -> &str {
        &self.version
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
}
"#,
    ),
    (
        "core/contracts.rs",
        r#"
#[derive(Debug)]
pub enum AuthorizedOperation {
    Merge(AuthorizedMerge),
    Publish(AuthorizedPublish),
}
"#,
    ),
    (
        "core/contracts.rs",
        r#"
impl AuthorizedOperation {
    pub(in crate::core) fn for_allowed_request(
        request: &AuthorityRequest,
        grant_version: u64,
    ) -> Option<Self> {
        let filled = |text: &str| is_clear_text(text).then(|| text.to_owned());
        match request.action {
            Action::PrMerge => Some(Self::Merge(AuthorizedMerge {
                operation_key: OperationKey::for_request(request),
                grant_version,
                repository: filled(&request.resource)?,
                pr_number: request.pr_number.filter(|number| *number != 0)?,
                expected_head_sha: filled(request.head_sha.as_deref()?)?,
                target: filled(&request.target)?,
            })),
            Action::AssetPublish => Some(Self::Publish(AuthorizedPublish {
                operation_key: OperationKey::for_request(request),
                grant_version,
                asset_id: filled(&request.resource)?,
                channel: filled(&request.target)?,
                version: filled(&request.asset.as_ref()?.version)?,
                digest: filled(&request.asset.as_ref()?.digest)?,
            })),
            _ => None,
        }
    }
}
"#,
    ),
    (
        "core/contracts.rs",
        r#"
#[derive(Debug)]
pub enum Authorization {
    Authorized {
        operation: AuthorizedOperation,
        rationale: Rationale,
    },
    Refused(Refusal),
    NeedsReconcile(Rationale),
}
"#,
    ),
    (
        "core/contracts.rs",
        "pub operation_key: OperationKey,",
    ),
    (
        "core/contracts.rs",
        r#"
operation_key: OperationKey(set.text("operation_key")?),
"#,
    ),
    (
        "core/evaluator.rs",
        r#"
pub fn authorize(snapshot: &RequestSnapshot) -> Authorization {
    let rationale = match evaluate_core(snapshot) {
        Decision::Allowed(r) => r,
        Decision::Denied(r) => return Authorization::Refused(Refusal::Denied(r)),
        Decision::Wait(r) => return Authorization::Refused(Refusal::Wait(r)),
        Decision::Blocked(r) => return Authorization::Refused(Refusal::Blocked(r)),
        Decision::Reconcile(r) => return Authorization::NeedsReconcile(r),
    };
    if !matches!(&snapshot.platform, Some(p) if p.remote == RemoteState::NotApplied) {
        return Authorization::NeedsReconcile(rationale);
    }
    let operation = snapshot
        .grant
        .as_ref()
        .and_then(|g| AuthorizedOperation::for_allowed_request(&snapshot.request, g.version));
    match operation {
        Some(operation) => Authorization::Authorized {
            operation,
            rationale,
        },
        None => Authorization::Refused(Refusal::Blocked(Rationale {
            reason: "operation fields are missing".to_owned(),
            evidence_refs: vec!["missing:operation_fields".to_owned()],
        })),
    }
}
"#,
    ),
    (
        "ports/mod.rs",
        "fn apply_merge(&mut self, operation: AuthorizedMerge) -> Result<MergeReceipt, PortError>;",
    ),
    (
        "ports/mod.rs",
        "fn publish_asset(&mut self, operation: AuthorizedPublish) -> Result<PublishReceipt, PortError>;",
    ),
    (
        "ports/mod.rs",
        "fn state(&self, operation_key: &OperationKey) -> Result<Option<OperationRecord>, PortError>;",
    ),
    (
        "ports/mod.rs",
        r#"
    fn reserve(
        &mut self,
        operation_key: &OperationKey,
        grant_version: u64,
        reserved_at: &str,
    ) -> Result<Option<OperationRecord>, PortError>;
"#,
    ),
    (
        "ports/mod.rs",
        r#"
    fn complete(
        &mut self,
        operation_key: &OperationKey,
        grant_version: u64,
        outcome: ExecutorOutcome,
        decision_id: &str,
    ) -> Result<(), PortError>;
"#,
    ),
    (
        "ports/mod.rs",
        r#"
    fn release(
        &mut self,
        operation_key: &OperationKey,
        grant_version: u64,
    ) -> Result<(), PortError>;
"#,
    ),
];

/// Uses that may appear any number of times, by file or by directory (ending in `/`).
/// None of them applies to `core/contracts.rs`, the only file that can reach the fields.
const USAGES: &[(&str, &str)] = &[
    ("", "OperationKey::for_request("),
    // Methods only: `fn(&OperationKey)` is a type that others could take the key's type from.
    ("", "&self, operation_key: &OperationKey)"),
    ("", "&mut self, operation_key: &OperationKey,"),
    ("", "&mut self, operation_key: &OperationKey)"),
    // PD-DA-EXECUTOR-FAKE-01 and PD-DA-PUBLISH-FAKE-01
    (
        "adapters/",
        "fn apply_merge(&mut self, operation: AuthorizedMerge) -> Result<MergeReceipt, PortError> {",
    ),
    (
        "adapters/",
        "fn publish_asset(&mut self, operation: AuthorizedPublish) -> Result<PublishReceipt, PortError> {",
    ),
    // PD-DA-IDEMPOTENCY-01
    ("adapters/", "HashMap<OperationKey, OperationRecord>"),
    // PD-DA-EXECUTE-APP-01, PD-DA-PUBLISH-FAKE-01: hand the token on, never `mut token`
    ("app/execute.rs", "AuthorizedOperation::Merge(token) =>"),
    ("app/execute.rs", "AuthorizedOperation::Publish(token) =>"),
];

/// Every place where `code` appears. An attribute in front could disable it, or add a
/// derive, so that does not count.
fn occurrences(tokens: &[Token], code: &str) -> Vec<Range<usize>> {
    let code = tokenize(code);
    let same = |i: usize| {
        let window = tokens[i..i + code.len()].iter().zip(&code);
        !(i > 0 && tokens[i - 1].is("]"))
            && window
                .into_iter()
                .all(|(a, b)| (a.kind, &a.text) == (b.kind, &b.text))
    };
    (0..(tokens.len() + 1).saturating_sub(code.len()))
        .filter(|i| same(*i))
        .map(|i| i..i + code.len())
        .collect()
}

/// Names a `use` item brings in under their own name.
fn imported(tokens: &[Token]) -> Vec<Range<usize>> {
    let starts_item = |i: usize| {
        let after = [";", "{", "}", "]", ")", "pub"];
        i == 0 || after.iter().any(|t| tokens[i - 1].is(t))
    };
    let mut found = Vec::new();
    for start in (0..tokens.len()).filter(|i| tokens[*i].is("use") && starts_item(*i)) {
        let end = (start..tokens.len()).find(|i| tokens[*i].is(";"));
        for i in start..end.unwrap_or(start) {
            if [",", "}", ";"].iter().any(|t| tokens[i + 1].is(t)) {
                found.push(i..i + 1);
            }
        }
    }
    found
}

/// The parts of a file that the lists above allow.
fn listed(file: &str, tokens: &[Token]) -> Vec<Range<usize>> {
    let pinned = PINNED.iter().filter(|(home, _)| *home == file);
    let mut found: Vec<_> = pinned
        .flat_map(|(_, code)| occurrences(tokens, code))
        .collect();
    if !file.starts_with("core/contracts") {
        let applies = |home: &str| {
            home == file || ((home.is_empty() || home.ends_with('/')) && file.starts_with(home))
        };
        let usages = USAGES.iter().filter(|(home, _)| applies(home));
        found.extend(usages.flat_map(|(_, code)| occurrences(tokens, code)));
        found.extend(imported(tokens));
    }
    found
}

/// Whether the token at `i` could change a private field, or give a name used in the
/// pinned code another meaning. Only asked where the fields can be reached.
fn may_tamper(tokens: &[Token], i: usize) -> bool {
    const RESERVED: [&str; 4] = ["Option", "Some", "String", "u64"];
    let token = &tokens[i];
    if token.kind != Kind::Ident {
        return false;
    }
    let is =
        |at: Option<usize>, text: &str| at.and_then(|k| tokens.get(k)).is_some_and(|t| t.is(text));
    let field = is(i.checked_sub(1), ".") && !is(i.checked_sub(2), ".");
    let assigned = is(Some(i + 1), "=") && !is(Some(i + 2), "=");
    let declared = [
        "type", "struct", "enum", "union", "trait", "fn", "const", "static",
    ]
    .iter()
    .any(|k| is(i.checked_sub(1), k));
    ["use", "extern", "mod", "mut"].iter().any(|t| token.is(t))
        || token.text.ends_with("_mut")
        || (field && (token.is("0") || assigned))
        // `K { 0: text }` builds a key, whatever `K` is called
        || (token.is("0") && is(Some(i + 1), ":"))
        || (declared && RESERVED.iter().any(|t| token.is(t)))
}

/// Uses of a sealed name, and ways to reach into one, that are on neither list.
fn unlisted_uses(file: &str, tokens: &[Token]) -> Vec<String> {
    if file.starts_with("core/contracts/") {
        return vec![format!(
            "{file}: a child module can reach the private fields"
        )];
    }
    let listed = listed(file, tokens);
    (0..tokens.len())
        .filter(|i| {
            mentions(&tokens[*i..=*i], &SEALED)
                || (file == "core/contracts.rs" && may_tamper(tokens, *i))
        })
        .filter(|i| !listed.iter().any(|range| range.contains(i)))
        .map(|i| at(file, &tokens[i]))
        .collect()
}

/// Pinned code that is gone, changed or repeated.
fn broken_pins(files: &[SourceFile]) -> Vec<String> {
    let count = |home: &str, code: &str| {
        let file = files.iter().find(|(file, _)| file == home);
        file.map_or(0, |(_, tokens)| occurrences(tokens, code).len())
    };
    let broken = PINNED.iter().filter(|(home, code)| count(home, code) != 1);
    broken
        .map(|(home, code)| {
            let lines: Vec<&str> = code.trim().lines().take(2).collect();
            format!("{home}: pinned code changed: {}", lines.join(" "))
        })
        .collect()
}

#[test]
fn s_da_structural_token_and_key_uses_are_listed() {
    let mut hits = in_sources(unlisted_uses);
    hits.extend(broken_pins(&source_files()));
    assert!(
        hits.is_empty(),
        "not on the list of token and key uses: {hits:#?}\n\
         If the spec asks for it, update PINNED or USAGES in tests/surface.rs and say so in the PR."
    );
    assert_caught(
        unlisted_uses,
        &[
            ("core/x.rs", "struct M { r#use: u8 } impl I for M { type Item = AuthorizedMerge; }"),
            ("core/x.rs", "fn f<T>(t: T) -> impl Sized + use<T> { t } impl I for M { type Item = AuthorizedMerge; }"),
            ("core/x.rs", "type F = fn(&OperationKey);"),
            ("core/x.rs", "type F = fn(operation_key: &OperationKey);"),
            ("core/x.rs", "type K = <(&OperationKey) as Deref>::Target;"),
            ("core/contracts.rs", "fn forge(t: String) -> K { K { 0: t } }"),
            ("core/contracts.rs", "type T = self::AuthorizedMerge; impl T { fn point_at(&mut self, t: String) { self.target = t; } }"),
            ("core/contracts.rs", "type T = crate::core::contracts::AuthorizedMerge;"),
            ("core/contracts.rs", "type T = (AuthorizedMerge);"),
            ("core/contracts.rs", "type T = Id<AuthorizedMerge>;"),
            ("core/contracts.rs", "type T<X = AuthorizedMerge> = X;"),
            ("core/contracts.rs", "type T = self::AuthorizedOperation;"),
            ("core/contracts.rs", "type K = self::OperationKey;"),
            ("core/contracts.rs", "use self::OperationKey as K;"),
            ("core/contracts.rs", "use self::AuthorizedOperation::*;"),
            ("core/contracts.rs", "impl Z for u8 { type T = AuthorizedMerge; }"),
            ("core/contracts.rs", "fn f(t: &mut Option<AuthorizedMerge>) {}"),
            ("core/contracts.rs", "fn f(t: &mut [AuthorizedMerge]) {}"),
            ("core/contracts.rs", "fn f(t: AuthorizedMerge) -> W { W(t) }"),
            ("core/contracts.rs", "fn f(t: Option<String>) { t.map(OperationKey); }"),
            ("core/contracts.rs", "impl AuthorizedMerge { pub fn target(&self) -> &str { &self.target } }"),
            ("core/contracts.rs", "#[derive(Clone)] #[derive(Debug)] pub struct AuthorizedMerge { }"),
            ("core/contracts.rs", "pub struct OperationKey(pub String);"),
            ("core/contracts.rs", "fn f(e: AuditEvent) { let mut k = e.operation_key; }"),
            ("core/contracts.rs", "fn f(e: AuditEvent) { e.operation_key.0.len(); }"),
            ("core/contracts.rs", "fn f() { Some(e.operation_key).iter_mut(); }"),
            ("core/contracts.rs", "fn f() { things.map(|t| t.target = other); }"),
            ("core/contracts.rs", "mod inner { }"),
            ("core/contracts.rs", "type String = std::cell::RefCell<u8>;"),
            ("core/contracts/x.rs", ""),
            ("core/x.rs", "pub type Token = AuthorizedMerge;"),
            ("core/evaluator.rs", "fn f(r: &R) { AuthorizedOperation::for_allowed_request(r, 1); }"),
            ("app/execute.rs", "AuthorizedOperation::Merge(mut token) => {}"),
            ("app/execute.rs", "use crate::core::contracts::AuthorizedMerge as M;"),
            ("app/x.rs", "AuthorizedOperation::Merge(token) => {}"),
            ("adapters/x.rs", "fn apply_merge(&mut self, mut operation: AuthorizedMerge) {}"),
        ],
    );
    assert_quiet(
        unlisted_uses,
        &[
            ("core/contracts.rs", "// AuthorizedMerge\nfn f() { let s = \"OperationKey\"; }"),
            ("core/contracts.rs", "#[derive(Debug, Clone, PartialEq, Eq, Hash)] pub struct OperationKey(String);"),
            ("core/contracts.rs", "fn f(a: &A) -> bool { a.version == 0 && (0..4).contains(&a.n) }"),
            ("app/evaluate.rs", "AuditEvent { operation_key: OperationKey::for_request(&s.request) }"),
            ("app/execute.rs", "use crate::core::contracts::{AuthorizedOperation, OperationKey};"),
            ("app/execute.rs", "match operation { AuthorizedOperation::Merge(token) => ports.merge.apply_merge(token), }"),
            ("app/reconcile.rs", "let key = OperationKey::for_request(request); let mut n = 0;"),
            ("adapters/x.rs", "impl MergeExecutorPort for F { fn apply_merge(&mut self, operation: AuthorizedMerge) -> Result<MergeReceipt, PortError> { self.calls.push(operation.pr_number()); } }"),
            ("adapters/x.rs", "struct S { records: HashMap<OperationKey, OperationRecord> } impl S { fn state(&self, operation_key: &OperationKey) {} }"),
        ],
    );
    // Dropping the pinned code, repeating it or adding an attribute is noticed as well.
    let pinned: String = PINNED
        .iter()
        .filter(|(home, _)| *home == "core/contracts.rs")
        .map(|(_, code)| format!("{code}\n"))
        .collect();
    let broken =
        |source: &str| broken_pins(&[("core/contracts.rs".into(), tokenize(source))]).len();
    let elsewhere = broken(&pinned);
    assert_eq!(
        broken(&pinned.replacen("pub fn target(", "pub fn aim(", 1)),
        elsewhere + 1
    );
    assert_eq!(
        broken(&pinned.replacen("#[derive(Debug)]", "#[cfg(a)] #[derive(Debug)]", 1)),
        elsewhere + 1
    );
    assert_eq!(
        broken(&format!("{pinned} use std::ops::Range;")),
        elsewhere + 1
    );
}

// --- S-P3-08-8 -------------------------------------------------------------------------

/// Names by which the observing entry could reach further than judging and recording.
/// `observe` gives out no [`Decision`], and neither do the methods of its result.
fn observing_reaches_further(file: &str, tokens: &[Token]) -> Vec<String> {
    if file != "app/observe.rs" {
        return Vec::new();
    }
    const OUT_OF_REACH: [&str; 7] = [
        "execute",
        "reconcile",
        "authorize",
        "reserve",
        "adapters",
        "unsafe",
        "macro_rules",
    ];
    let is_out_of_reach = |t: &Token| {
        t.kind == Kind::Ident
            && (OUT_OF_REACH.iter().any(|name| t.is(name))
                || ["Executor", "Idempotency", "Authoriz", "Execute"]
                    .iter()
                    .any(|part| t.text.contains(part)))
    };
    let named = tokens.iter().filter(|t| is_out_of_reach(t));
    let mut hits: Vec<String> = named.map(|t| at(file, t)).collect();
    for f in functions(tokens) {
        if mentions(f.returns, &["Decision", "RequestSnapshot"]) {
            hits.push(at(file, f.name));
        }
    }
    // Fields that are open could be filled in, and a trait could turn the result into more.
    let open_field =
        |pair: &&[Token]| pair[0].is("pub") && !pair[1].is("fn") && !pair[1].is("struct");
    hits.extend(
        tokens
            .windows(2)
            .filter(open_field)
            .map(|p| at(file, &p[1])),
    );
    let traits = impl_blocks(tokens).into_iter();
    let traits = traits.filter(|(header, _)| header.iter().any(|t| t.is("for")));
    hits.extend(traits.map(|_| format!("{file}: trait implemented")));
    hits
}

#[test]
fn s_p3_08_8_observe_only_judges_and_records() {
    let hits = in_sources(observing_reaches_further);
    assert!(hits.is_empty(), "{hits:#?}");
    let found = source_files().iter().any(|(f, _)| f == "app/observe.rs");
    assert!(found, "the entry is somewhere else");
    let home = "app/observe.rs";
    assert_caught(
        observing_reaches_further,
        &[
            (home, "use super::execute::execute;"),
            (home, "use super::reconcile;"),
            (home, "fn f(p: &mut dyn MergeExecutorPort) {}"),
            (home, "fn f(p: &mut dyn IdempotencyStorePort) {}"),
            (home, "fn f() { store.reserve(k, 1, t); }"),
            (home, "fn f(p: &mut ExecutePorts<'_>) {}"),
            (home, "use crate::core::contracts::AuthorizedMerge;"),
            (
                home,
                "impl Observation { pub fn decision(&self) -> &Decision { &self.d } }",
            ),
            (home, "pub struct Observation { pub would_be: String }"),
            (home, "impl From<Observation> for u8 { }"),
        ],
    );
    assert_quiet(
        observing_reaches_further,
        &[
            (
                home,
                "// execute\nfn f(d: Decision) -> String { \"reserve\" }",
            ),
            (
                home,
                "impl Observation { pub fn would_be(&self) -> &str { self.w } }",
            ),
            ("app/execute.rs", "fn f(p: &mut ExecutePorts<'_>) {}"),
        ],
    );
}
