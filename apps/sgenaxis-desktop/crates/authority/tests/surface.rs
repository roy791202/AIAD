//! Pins what the package may contain, declare and call. Scanning text has limits: it
//! cannot see macro output, built-up strings or a harmless name for a harmful thing.
mod support;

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
    assert_eq!(declared.len(), 10);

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
    let _: fn(&mut dyn IdempotencyStorePort, &Key, u64) -> PortResult<Option<OperationRecord>> =
        |p, k, v| p.reserve(k, v);
    let _: fn(&mut dyn IdempotencyStorePort, &Key, u64, ExecutorOutcome) -> PortResult<()> =
        |p, k, v, o| p.complete(k, v, o);
    let _: fn(&mut dyn IdempotencyStorePort, &Key, u64) -> PortResult<()> =
        |p, k, v| p.release(k, v);
    let _: fn(&dyn IdempotencyStorePort) -> PortResult<InFlight> = |p| p.in_flight();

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

/// Where the path that ends in the name at `i` begins.
fn path_start(tokens: &[Token], i: usize) -> usize {
    let mut start = i;
    while start >= 3 && tokens[start - 1].is(":") && tokens[start - 2].is(":") {
        start -= 3;
    }
    start
}

/// Whether the type name at `i` starts a struct literal or pattern.
fn builds(tokens: &[Token], i: usize) -> bool {
    if !tokens.get(i + 1).is_some_and(|t| t.is("{")) {
        return false;
    }
    let before = &tokens[..path_start(tokens, i)];
    let declares = before
        .last()
        .is_some_and(|t| ["struct", "enum", "impl", "for"].iter().any(|k| t.is(k)));
    let borrowed = before.last().is_some_and(|t| t.is("&"));
    let arrow_end = before.len() - usize::from(borrowed);
    let returned = arrow_end >= 2 && starts_with(&before[arrow_end - 2..], &["-", ">"]);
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

/// Structs whose content only core may decide, and all that each of them may derive.
const SEALED: [(&str, &str); 3] = [
    ("AuthorizedMerge", "Debug"),
    ("AuthorizedPublish", "Debug"),
    ("OperationKey", "Debug, Clone, PartialEq, Eq, Hash"),
];

/// Index of the name in every declaration of a sealed struct, with what it may derive.
fn sealed_structs(tokens: &[Token]) -> Vec<(usize, &'static str)> {
    (1..tokens.len())
        .filter(|i| tokens[*i - 1].is("struct"))
        .filter_map(|i| {
            let (_, derives) = SEALED.iter().find(|(name, _)| tokens[i].is(name))?;
            Some((i, *derives))
        })
        .collect()
}

/// The doctests cannot see a derive that is added together with a changed example.
fn token_derives(_file: &str, tokens: &[Token]) -> Vec<String> {
    let differs = |(i, derives): &(usize, &str)| {
        let expected = tokenize(&format!("#[derive({derives})] pub struct"));
        let start = i.saturating_sub(expected.len());
        let more = start > 0 && tokens[start - 1].is("]");
        let expected: Vec<&str> = expected.iter().map(|t| t.text.as_str()).collect();
        more || !starts_with(&tokens[start..*i], &expected)
    };
    sealed_structs(tokens)
        .into_iter()
        .filter(differs)
        .map(|(i, derives)| format!("{} derives other than {derives}", tokens[i].text))
        .collect()
}

/// Sealed fields are private and of plain types: a `Cell` could change behind `&self`.
fn unsealed_fields(file: &str, tokens: &[Token]) -> Vec<String> {
    const PLAIN: [&str; 3] = ["OperationKey", "String", "u64"];
    let mut hits = Vec::new();
    for (name, _) in sealed_structs(tokens) {
        let open = name + 1;
        let tuple = tokens[open].is("(");
        if !tuple && !tokens[open].is("{") {
            hits.push(at(file, &tokens[name]));
            continue;
        }
        for i in open + 1..closing(tokens, open) {
            let token = &tokens[i];
            let is_type = tuple || tokens[i - 1].is(":");
            let fine = match token.kind {
                Kind::Ident if is_type => PLAIN.iter().any(|p| token.is(p)),
                Kind::Ident => !token.is("pub"),
                _ => token.is(":") || token.is(","),
            };
            if !fine {
                hits.push(at(file, token));
            }
        }
    }
    hits
}

/// Ways to change a token or key after core made it: a `mut` anywhere in its `impl`, or
/// a mutable borrow or binding of its type.
fn mutable_access(file: &str, tokens: &[Token]) -> Vec<String> {
    let names = [&TOKEN_CARRIERS[..], &["OperationKey"]].concat();
    let mut hits = Vec::new();
    for i in (0..tokens.len()).filter(|i| mentions(&tokens[*i..=*i], &names)) {
        let before = &tokens[..path_start(tokens, i)];
        let borrowed = before.last().is_some_and(|t| t.is("mut"));
        let bound = before.len() >= 3
            && before[before.len() - 1].is(":")
            && before[before.len() - 3].is("mut");
        if borrowed || bound {
            hits.push(at(file, &tokens[i]));
        }
    }
    for (header, body) in impl_blocks(tokens) {
        let target = header.iter().position(|t| t.is("for")).map_or(0, |i| i + 1);
        if mentions(&header[target..], &names) {
            let changes = tokens[body].iter().filter(|t| t.is("mut"));
            hits.extend(changes.map(|t| at(file, t)));
        }
    }
    hits
}

/// Bodies of `OperationKey::for_request` and `AuditEvent::from_fields`, the two places
/// that may build a key. The second one only reads back what an audit event recorded.
fn key_builders(tokens: &[Token]) -> Vec<Range<usize>> {
    const BUILDERS: [(&str, &str); 2] = [
        ("OperationKey", "for_request"),
        ("AuditEvent", "from_fields"),
    ];
    let functions = functions(tokens);
    let mut bodies = Vec::new();
    for (header, body) in impl_blocks(tokens) {
        for (owner, name) in BUILDERS {
            let inside = |f: &&Function| f.name.is(name) && body.contains(&f.body.start);
            if header.len() == 1 && header[0].is(owner) {
                bodies.extend(functions.iter().filter(inside).map(|f| f.body.clone()));
            }
        }
    }
    bodies
}

/// Another way to build a key. The compiler already refuses it outside the contracts
/// module, where the text of a key is private; `unsealed_fields` keeps it private.
fn misplaced_keys(file: &str, tokens: &[Token]) -> Vec<String> {
    if !file.starts_with("core/contracts") {
        return Vec::new();
    }
    let builders = key_builders(tokens);
    let is_key = |i: &usize| tokens[*i].is("OperationKey");
    let next_is = |i: usize, text: &str| tokens.get(i + 1).is_some_and(|t| t.is(text));
    let mut hits = Vec::new();
    // Only a type, a declaration or a path may name it; `map(OperationKey)` builds one.
    for i in (0..tokens.len()).filter(is_key) {
        let previous = path_start(tokens, i).checked_sub(1).map(|p| &tokens[p]);
        let after = |names: &[&str]| previous.is_some_and(|t| names.iter().any(|n| t.is(n)));
        let as_type = after(&["&", ":", ">", "<"])
            && !next_is(i, "(")
            && !next_is(i, "as")
            && !builds(tokens, i);
        let named = after(&["struct", "impl", "for"]) || next_is(i, ":");
        if !as_type && !named && !builders.iter().any(|b| b.contains(&i)) {
            hits.push(at(file, &tokens[i]));
        }
    }
    for f in functions(tokens) {
        let owned = (0..f.returns.len())
            .any(|i| f.returns[i].is("OperationKey") && !(i > 0 && f.returns[i - 1].is("&")));
        if owned && !(f.name.is("for_request") && builders.contains(&f.body)) {
            hits.push(at(file, f.name));
        }
    }
    for (header, body) in impl_blocks(tokens) {
        let target = header.iter().position(|t| t.is("for")).map_or(0, |i| i + 1);
        if !mentions(&header[target..], &["OperationKey"]) {
            continue;
        }
        if target > 0 {
            hits.push(format!("{file}: trait implemented for a key"));
        }
        let selves = tokens[body].iter().filter(|t| t.is("Self"));
        hits.extend(selves.map(|t| at(file, t)));
    }
    hits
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
            (
                "core/contracts.rs",
                "#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)] pub struct OperationKey(String);",
            ),
        ],
    );
    assert_quiet(
        token_derives,
        &[
            (
                "core/contracts.rs",
                "#[derive(Debug)] pub struct AuthorizedMerge { }",
            ),
            (
                "core/contracts.rs",
                "#[derive(Debug, Clone, PartialEq, Eq, Hash)] pub struct OperationKey(String);",
            ),
        ],
    );
}

/// Only core decides what a token or key says, and nothing changes it afterwards.
#[test]
fn s_da_structural_tokens_and_keys_are_sealed() {
    for check in [unsealed_fields, mutable_access, misplaced_keys] {
        let hits = in_sources(check);
        assert!(hits.is_empty(), "{hits:#?}");
    }
    let declared = in_sources(|_, tokens| {
        let structs = sealed_structs(tokens).into_iter();
        structs.map(|(i, _)| tokens[i].text.clone()).collect()
    });
    // A renamed or moved struct must not slip out of the checks above.
    assert_eq!(declared.len(), SEALED.len(), "{declared:?}");
    assert_caught(
        unsealed_fields,
        &[
            (
                "core/contracts.rs",
                "pub struct AuthorizedMerge { a: u64, pub target: String }",
            ),
            (
                "core/contracts.rs",
                "pub struct AuthorizedPublish { pub(crate) digest: String }",
            ),
            (
                "core/contracts.rs",
                "struct AuthorizedMerge { target: Cell<String> }",
            ),
            (
                "core/contracts.rs",
                "struct AuthorizedMerge { grant_version: AtomicU64 }",
            ),
            (
                "core/contracts.rs",
                "struct AuthorizedMerge<T> { target: T }",
            ),
            ("core/contracts.rs", "pub struct OperationKey(pub String);"),
            (
                "core/contracts.rs",
                "pub struct OperationKey(pub(in crate::core) String);",
            ),
        ],
    );
    assert_quiet(
        unsealed_fields,
        &[
            ("core/contracts.rs", "pub struct AuthorizedMerge { /* pub */ operation_key: OperationKey, pr_number: u64 }"),
            ("core/contracts.rs", "pub struct OperationKey(String);"),
            ("core/contracts.rs", "pub struct Grant { pub target: Option<String> }"),
        ],
    );
    assert_caught(
        mutable_access,
        &[
            ("core/contracts.rs", "impl AuthorizedMerge { pub fn retarget(&mut self, to: String) { self.target = to; } }"),
            ("core/contracts.rs", "impl AuthorizedMerge { fn target_mut(&mut self) -> &mut String { &mut self.target } }"),
            ("core/contracts.rs", "impl AuthorizedPublish { fn moved(mut self) -> u64 { 1 } }"),
            ("core/contracts.rs", "impl AuthorizedPublish { fn f(self: &mut Self) {} }"),
            ("core/contracts.rs", "impl AuthorizedOperation { fn inner(&mut self) {} }"),
            ("core/contracts.rs", "impl OperationKey { fn set(&mut self, to: String) { self.0 = to; } }"),
            ("core/contracts.rs", "fn retarget(token: &mut AuthorizedMerge) { token.target.clear(); }"),
            ("core/contracts.rs", "fn retarget(mut token: AuthorizedMerge) { token.target.clear(); }"),
            ("core/x.rs", "fn f(token: &mut contracts::AuthorizedOperation) {}"),
        ],
    );
    assert_quiet(
        mutable_access,
        &[
            (
                "core/contracts.rs",
                "impl AuthorizedMerge { pub fn target(&self) -> &str { &self.target } }",
            ),
            ("core/contracts.rs", "impl Grant { fn f(&mut self) {} }"),
            (
                "ports/mod.rs",
                "trait M { fn apply_merge(&mut self, o: AuthorizedMerge) -> R; }",
            ),
            (
                "adapters/x.rs",
                "impl S for X { fn reserve(&mut self, key: &OperationKey) { let mut n = 0; } }",
            ),
        ],
    );
    assert_caught(
        misplaced_keys,
        &[
            ("core/contracts.rs", "impl OperationKey { pub fn from_text(text: String) -> OperationKey { OperationKey(text) } }"),
            ("core/contracts.rs", "impl OperationKey { pub fn parse(text: String) -> Option<Self> { None } }"),
            ("core/contracts.rs", "impl OperationKey { fn f() { let key = Self(String::new()); } }"),
            ("core/contracts.rs", "impl From<String> for OperationKey { fn from(text: String) -> OperationKey { x } }"),
            ("core/contracts.rs", "impl Grant { fn from_fields() { OperationKey(text); } }"),
            ("core/contracts.rs", "impl Grant { fn for_request() -> OperationKey { OperationKey(text) } }"),
            ("core/contracts.rs", "fn for_request() { OperationKey(text); }"),
            (
                "core/contracts.rs",
                "fn f() { g(&OperationKey { 0: text }); }",
            ),
            ("core/contracts.rs", "fn f() { let key = OperationKey { 0: text }; }"),
            ("core/contracts.rs", "fn f(text: Option<String>) { text.map(OperationKey); }"),
            ("core/contracts.rs", "use self::OperationKey as Key;"),
            ("core/contracts.rs", "type Key = OperationKey;"),
            ("core/contracts/x.rs", "fn f() { super::OperationKey(text); }"),
        ],
    );
    assert_quiet(
        misplaced_keys,
        &[
            ("core/contracts.rs", "pub struct OperationKey(String); impl OperationKey { pub fn as_str(&self) -> &str { &self.0 } }"),
            ("core/contracts.rs", "impl OperationKey { fn for_request(r: &R) -> OperationKey { OperationKey(text) } }"),
            ("core/contracts.rs", "impl AuditEvent { fn from_fields() -> R { AuditEvent { operation_key: OperationKey(text) } } }"),
            ("core/contracts.rs", "impl AuthorizedMerge { fn operation_key(&self) -> &OperationKey { &self.operation_key } }"),
            ("core/contracts.rs", "fn f(r: &R) { let key = OperationKey::for_request(r); }"),
            ("ports/mod.rs", "use crate::core::contracts::{Grant, OperationKey};"),
        ],
    );
}
