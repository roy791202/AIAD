//! The surface must offer no way around the platform rules. Checked by type and by
//! scanning `src/`; the samples below live in `tests/`, which is not scanned.
mod support;

use eluslot_authority::core::contracts::{AuthorityRequest, AuthorizedMerge};
use eluslot_authority::ports::{
    MergeExecutorPort, MergeReceipt, PlatformStatusPort, PolicyPort, PortError,
};
use support::source::{
    forbidden_names, layer, source_files, starts_with, tokenize, words, Kind, Token,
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
