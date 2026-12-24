//! Layered dependency check: inner layers must not reference outer ones, and nothing
//! may reach the network or start a process.
mod support;

use support::source::{layer, source_files, starts_with, tokenize, Kind, Token};

fn followed_by_path(tokens: &[Token], i: usize) -> bool {
    tokens.len() > i + 2 && tokens[i + 1].is(":") && tokens[i + 2].is(":")
}

/// Names reached from the `std` token at `i`, grouped imports included. A form that
/// would make later paths unreadable (alias, glob) is returned as `*`.
fn std_names(tokens: &[Token], i: usize) -> Vec<&str> {
    if !followed_by_path(tokens, i) {
        let aliased = tokens.get(i + 1).is_some_and(|t| t.is("as"));
        return if aliased { vec!["*"] } else { Vec::new() };
    }
    let (mut names, mut depth, mut at) = (Vec::new(), 0, i + 3);
    let mut top_level = true;
    while let Some(token) = tokens.get(at) {
        let mut step = 1;
        match token.text.as_str() {
            "{" => depth += 1,
            "}" => depth -= 1,
            "," if depth == 1 => top_level = true,
            "," => {}
            "*" | "self" if top_level => names.push("*"),
            "*" | "self" => {}
            name => names.push(name),
        }
        if token.kind == Kind::Ident {
            top_level = false;
            if followed_by_path(tokens, at) {
                step = 3;
            } else if depth == 0 {
                break;
            }
        } else if depth == 0 {
            break;
        }
        at += step;
    }
    names
}

/// `lib.rs` and `adapters/mod.rs` only declare modules: a re-export there would give an
/// outer layer a second name that the rules below do not know.
fn declares_more_than_modules(file: &str, tokens: &[Token]) -> bool {
    let mut rest = match file {
        "lib.rs" => {
            let forbid = ["#", "!", "[", "forbid", "(", "unsafe_code", ")", "]"];
            if !starts_with(tokens, &forbid) {
                return true;
            }
            &tokens[forbid.len()..]
        }
        "adapters/mod.rs" => tokens,
        _ => return false,
    };
    while starts_with(rest, &["pub", "mod"]) && rest.get(3).is_some_and(|t| t.is(";")) {
        rest = &rest[4..];
    }
    !rest.is_empty()
}

/// Layer rules broken by one file.
fn layering_violations(file: &str, tokens: &[Token]) -> Vec<String> {
    let (names, std_modules): (&[&str], &[&str]) = match layer(file) {
        "core" => (
            &["adapters", "app", "ports", "serde_json"],
            &["fs", "net", "process"],
        ),
        "ports" => (
            &["adapters", "app", "serde_json"],
            &["fs", "net", "process"],
        ),
        "app" => (&["adapters", "serde_json"], &["fs", "net", "process"]),
        "adapters" | "lib.rs" => (&[], &["net", "process"]),
        _ => return vec![format!("{file}: outside core/app/ports/adapters")],
    };
    let mut hits = Vec::new();
    if declares_more_than_modules(file, tokens) {
        hits.push(format!("{file}: declares more than modules"));
    }
    for (i, token) in tokens.iter().enumerate() {
        // Rust skips some invisible characters, so they could split what is checked here.
        let invisible =
            token.kind == Kind::Punct && !token.text.chars().all(|c| c.is_ascii_graphic());
        if invisible {
            hits.push(format!(
                "{file}:{}: {}",
                token.line,
                token.text.escape_unicode()
            ));
        }
        if token.kind != Kind::Ident {
            continue;
        }
        let next = tokens.get(i + 1);
        // Code from elsewhere, or built by a macro, cannot be read here. An alias would
        // hide the `!`, so the names alone are refused.
        let hidden_source = ["macro_rules", "include", "include_str", "include_bytes"]
            .iter()
            .any(|name| token.is(name))
            // Neither is an import, and both look like one.
            || token.is("r#use")
            || (token.is("use") && next.is_some_and(|t| t.is("<")))
            || (token.is("path")
                && next.is_some_and(|t| t.is("="))
                && tokens.get(i + 2).is_some_and(|t| t.kind == Kind::Literal));
        let std_hit = token.is("std")
            && std_names(tokens, i)
                .iter()
                .any(|n| *n == "*" || std_modules.contains(n));
        if hidden_source || std_hit || names.contains(&token.text.as_str()) {
            hits.push(format!("{file}:{}: {}", token.line, token.text));
        }
    }
    hits
}

fn assert_layer_clean(name: &str) {
    let files: Vec<_> = source_files()
        .into_iter()
        .filter(|(file, _)| layer(file) == name)
        .collect();
    assert!(!files.is_empty(), "layer {name} has no files");
    let hits: Vec<String> = files
        .iter()
        .flat_map(|(file, tokens)| layering_violations(file, tokens))
        .collect();
    assert!(hits.is_empty(), "{name} breaks the layering: {hits:#?}");
}

#[test]
fn s_da_layering_core_does_not_import_adapters() {
    assert_layer_clean("core");
}

#[test]
fn s_da_layering_ports_declare_contracts_only() {
    assert_layer_clean("ports");
}

#[test]
fn s_da_layering_app_does_not_import_adapters() {
    assert_layer_clean("app");
}

#[test]
fn s_da_layering_adapters_no_net_or_process() {
    assert_layer_clean("adapters");
}

#[test]
fn s_da_layering_every_source_file_belongs_to_a_layer() {
    let hits: Vec<String> = source_files()
        .iter()
        .flat_map(|(file, tokens)| layering_violations(file, tokens))
        .collect();
    assert!(hits.is_empty(), "{hits:#?}");
}

#[test]
fn should_catch_layering_violations_in_any_spelling() {
    for (file, code) in [
        ("core/a.rs", "use crate::adapters::x;"),
        ("core/a.rs", "use crate::{contracts, ports};"),
        ("core/a.rs", "use super::super::app;"),
        ("core/deep/a.rs", "use std::{fmt, fs as files};"),
        ("core/a.rs", "let u = \"http://x\"; std::fs::read(u);"),
        ("core/a.rs", "use serde_json::Value;"),
        ("ports/a.rs", "use crate::r#adapters::x;"),
        ("ports/a.rs", "use std /* c */ :: // c\n net::TcpStream;"),
        ("app/a.rs", "use crate::{\n    adapters::x,\n};"),
        ("app/a.rs", "std::process::Command::new(\"gh\");"),
        ("adapters/a.rs", "use ::std::{io::{self, Read}, net};"),
        ("adapters/a.rs", "use std::os::unix::net::UnixStream;"),
        ("adapters/a.rs", "use std as s;"),
        ("adapters/a.rs", "use std::{self as s};"),
        ("adapters/a.rs", "use std::*;"),
        ("adapters/a.rs", "include!(\"../x.rs\");"),
        ("core/a.rs", "pub(crate) use std::include as inc;"),
        ("core/a.rs", "use core::{include_str as text};"),
        ("app/a.rs", "std::include_bytes!(\"x\");"),
        ("core/a.rs", "struct S { pub r#use: u8 }"),
        ("core/a.rs", "fn f<T>(t: T) -> impl Sized + use<T> { t }"),
        ("core/a.rs", "key.\u{200e}0.push_str(x);"),
        ("core/a.rs", "let a =\u{2028}1;"),
        ("core/a.rs", "\u{feff}fn f() {}"),
        ("adapters/a.rs", "#[path = \"../x.rs\"] mod x;"),
        (
            "adapters/a.rs",
            "macro_rules! m { ($a:ident) => { use std::$a::net; } }",
        ),
        (
            "lib.rs",
            "#![forbid(unsafe_code)] pub use adapters as outer;",
        ),
        ("lib.rs", "#![forbid(unsafe_code)] pub mod core { }"),
        ("lib.rs", "pub mod core;"),
        ("adapters/mod.rs", "pub mod x; pub use x::Y;"),
        ("moved.rs", ""),
    ] {
        let hits = layering_violations(file, &tokenize(code));
        assert!(!hits.is_empty(), "missed in {file}: {code}");
    }
}

#[test]
fn should_not_report_harmless_code_as_layering_violation() {
    for (file, code) in [
        (
            "core/a.rs",
            "// crate::adapters\n/* std::fs /* x */ std::net */",
        ),
        ("core/a.rs", "let s = r#\"std::fs \" crate::ports\"#;"),
        ("core/a.rs", "fn f<'a>(process: &'a str) { let c = '\"'; }"),
        ("ports/a.rs", "use crate::core::contracts::Grant;"),
        ("app/a.rs", "use std::{collections::*, io::{self}, fmt};"),
        ("adapters/mod.rs", "//! doc\npub mod x;\npub mod y;"),
        ("lib.rs", "//! doc\n#![forbid(unsafe_code)]\npub mod core;"),
        ("adapters/a.rs", "use std::fs; use serde_json::json;"),
        (
            "core/a.rs",
            "// \u{200e}\nlet s = \"\u{202e}\"; struct S { r#type: u8 }",
        ),
        ("core/a.rs", "let included = 1; // include!(x)"),
    ] {
        let hits = layering_violations(file, &tokenize(code));
        assert!(hits.is_empty(), "false alarm: {hits:?}");
    }
}
