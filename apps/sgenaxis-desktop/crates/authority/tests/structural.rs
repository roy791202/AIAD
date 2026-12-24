//! The surface must offer no way around the platform rules. Checked by type and by
//! scanning `src/`; the samples below live in `tests/`, which is not scanned.
#[path = "layering.rs"]
mod layering;

use eluslot_authority::core::contracts::OperationKey;
use eluslot_authority::ports::{MergeExecutorPort, MergeReceipt, PlatformStatusPort, PortError};
use layering::{layer, source_files, tokenize, Kind, Token};

/// Compared after dropping case and separators.
const FORBIDDEN: [&str; 7] = [
    "bypass",
    "forcepush",
    "selfgrant",
    "selfmodify",
    "automerge",
    "adminmerge",
    "disablegate",
];

/// `force_pushNow` → `force`, `push`, `now`.
fn words(name: &str) -> Vec<String> {
    let chars: Vec<char> = name.chars().collect();
    let mut words = vec![String::new()];
    for (i, c) in chars.iter().enumerate() {
        let after_lower = i > 0 && !chars[i - 1].is_uppercase();
        let before_lower = chars.get(i + 1).is_some_and(|n| n.is_lowercase());
        if !c.is_alphanumeric() || (c.is_uppercase() && (after_lower || before_lower)) {
            words.push(String::new());
        }
        if c.is_alphanumeric() {
            words.last_mut().unwrap().extend(c.to_lowercase());
        }
    }
    words.retain(|w| !w.is_empty());
    words
}

fn is_forbidden(name: &str) -> bool {
    let words = words(name);
    let joined = words.concat();
    // Whole words only: `enforce` and `asset_enabled` are fine.
    FORBIDDEN.iter().any(|f| joined.contains(f))
        || words.iter().any(|w| w == "force" || w == "forced")
        || joined == "setenabled"
        || words.windows(2).any(|w| w == ["set", "enabled"])
}

fn starts_with(tokens: &[Token], expected: &[&str]) -> bool {
    tokens.len() >= expected.len() && tokens.iter().zip(expected).all(|(t, e)| t.is(e))
}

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

/// Whether the name at `i` declares a public function, a field or a parameter.
fn is_declared_surface(tokens: &[Token], i: usize) -> bool {
    let after = &tokens[i + 1..];
    if starts_with(after, &[":"]) && !starts_with(after, &[":", ":"]) {
        return true;
    }
    i > 0
        && tokens[i - 1].is("fn")
        && tokens[..i - 1]
            .iter()
            .rev()
            .take_while(|t| t.kind == Kind::Ident || t.is("(") || t.is(")"))
            .any(|t| t.is("pub"))
}

/// Ports, adapters and any file that declares a trait may not mention a forbidden name
/// at all. Core and app have to name what they refuse, so there only declarations count.
fn forbidden_surface(file: &str, tokens: &[Token]) -> Vec<String> {
    let names_refusals = matches!(layer(file), "core" | "app");
    let strict = !names_refusals || tokens.iter().any(|t| t.is("trait"));
    let mut hits = Vec::new();
    for (i, token) in tokens.iter().enumerate() {
        let named = is_forbidden(&token.text)
            && (strict || (token.kind == Kind::Ident && is_declared_surface(tokens, i)));
        if named || (token.kind == Kind::Ident && can_enable_autonomy(tokens, i)) {
            hits.push(format!("{file}:{}: {}", token.line, token.text));
        }
    }
    hits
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
            "now_utc",
            "publish_asset",
            "register_verified",
            "reserve",
            "revoke",
            "state",
            "status",
            "verify",
        ]
    );
    // Key, expected head and target are all a merge can be told.
    type ApplyMerge = fn(
        &mut dyn MergeExecutorPort,
        &OperationKey,
        &str,
        &str,
    ) -> Result<MergeReceipt, PortError>;
    let _: ApplyMerge = |port, key, head, target| port.apply_merge(key, head, target);
    // Callable through a shared reference, so the platform port only reads.
    let _ = |port: &dyn PlatformStatusPort, request: &_| port.status(request);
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
        ("core/x.rs", "trait P { fn force_push(&self) {} }"),
        (
            "core/x.rs",
            "pub struct R { pub bypass_platform_protection: bool }",
        ),
        ("app/x.rs", "pub(crate) async fn admin_merge() {}"),
        ("app/x.rs", "fn run(auto_merge: bool) {}"),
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
        (
            "core/x.rs",
            "fn is_self_grant(a: &str) -> bool { a == \"self_grant\" }",
        ),
    ] {
        let hits = forbidden_surface(file, &tokenize(code));
        assert!(hits.is_empty(), "false alarm: {hits:?}");
    }
}
