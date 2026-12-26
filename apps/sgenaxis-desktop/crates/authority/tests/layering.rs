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

/// How often a path in a file of an adapter may start with `super` and stay in it:
/// `adapters/x.rs` and `adapters/x/mod.rs` are the adapter, `adapters/x/y.rs` is inside.
fn depth_in_adapter(file: &str) -> usize {
    file.split('/').skip(2).filter(|p| *p != "mod.rs").count()
}

/// Adapters may use the seams and nothing else of one another. A path out of an adapter has
/// to be written as `crate::adapters::seam`; every other way there is refused.
fn uses_another_adapter(file: &str, tokens: &[Token]) -> Vec<String> {
    if layer(file) != "adapters" {
        return Vec::new();
    }
    let mut hits = Vec::new();
    // For every open brace, whether it opens an inline module, and an import group.
    let mut braces: Vec<(bool, bool)> = Vec::new();
    for (i, token) in tokens.iter().enumerate() {
        if token.is("{") {
            let opens = |before: usize, text| i >= before && tokens[i - before].is(text);
            braces.push((opens(2, "mod"), opens(1, ":")));
        } else if token.is("}") {
            braces.pop();
        }
        let leaves = if token.is("adapters") {
            let path = ["crate", ":", ":", "adapters", ":", ":", "seam"];
            !(i >= 3 && starts_with(&tokens[i - 3..], &path))
        } else if token.is("super") {
            let mut supers = 1;
            while i >= 3 * supers && starts_with(&tokens[i - 3 * supers..], &["super", ":", ":"]) {
                supers += 1;
            }
            let modules = braces.iter().filter(|(is_module, _)| *is_module).count();
            // In a group the path began earlier, so this one is not counted in full.
            let in_group = braces.iter().any(|(_, is_group)| *is_group);
            in_group || supers > depth_in_adapter(file) + modules
        } else {
            false
        };
        if leaves {
            hits.push(format!("{file}:{}: {}", token.line, token.text));
        }
    }
    hits
}

/// Adapters are called by `app` and know nothing of it. Reading the environment is left to
/// the one module that loads credentials.
fn oversteps_as_adapter(file: &str, tokens: &[Token]) -> Vec<String> {
    let is_adapter = layer(file) == "adapters";
    let reads_credentials = file == "adapters/secrets/mod.rs";
    let hits = tokens.iter().filter(|t| {
        (is_adapter && t.is("app")) || (!reads_credentials && t.is("env")) || t.is("option_env")
    });
    hits.map(|t| format!("{file}:{}: {}", t.line, t.text))
        .collect()
}

/// What is implemented in a file, as `trait for type` or `type`.
fn implementations(tokens: &[Token]) -> Vec<String> {
    let starts_item = |i: usize| {
        i == 0
            || ["}", ";", "]", "{", "unsafe"]
                .iter()
                .any(|t| tokens[i - 1].is(t))
    };
    let impls = (0..tokens.len()).filter(|i| tokens[*i].is("impl") && starts_item(*i));
    impls
        .map(|i| {
            let mut at = i + 1;
            if tokens.get(at).is_some_and(|t| t.is("<")) {
                let mut depth = 0;
                while let Some(token) = tokens.get(at) {
                    depth += i32::from(token.is("<")) - i32::from(token.is(">"));
                    at += 1;
                    if depth == 0 {
                        break;
                    }
                }
            }
            let header = tokens[at..].iter().take_while(|t| !t.is("{"));
            let words = header.map(|t| if t.is("for") { " for " } else { &t.text });
            words.collect()
        })
        .collect()
}

/// Names of all functions in a file, wherever they are declared.
fn functions_of(tokens: &[Token]) -> Vec<&str> {
    let named = tokens.windows(2).filter(|pair| pair[0].is("fn"));
    let named = named.filter(|pair| pair[1].kind == Kind::Ident);
    named.map(|pair| pair[1].text.as_str()).collect()
}

/// Types that implement a seam, as `file: seam for type`, and seams or ports that get
/// another name.
fn seam_implementations(file: &str, tokens: &[Token]) -> Vec<String> {
    const SEAMS: [&str; 3] = ["CommandRunner", "HttpClient", "SecretSource"];
    let is_contract = |t: &Token| SEAMS.iter().any(|s| t.is(s));
    // Another name for one would hide what is implemented, so it counts as well.
    let is_renamed = |i: usize| {
        (is_contract(&tokens[i])
            || (tokens[i].kind == Kind::Ident && tokens[i].text.ends_with("Port")))
            && tokens.get(i + 1).is_some_and(|t| t.is("as"))
            && !tokens.get(i + 2).is_some_and(|t| t.is("_"))
    };
    let implements =
        |i: usize| is_contract(&tokens[i]) && tokens.get(i + 1).is_some_and(|t| t.is("for"));
    (0..tokens.len())
        .filter(|i| implements(*i) || is_renamed(*i))
        .map(|i| {
            let name = tokens[i + 1..].iter().take_while(|t| !t.is("{"));
            let name: Vec<&str> = name.map(|t| t.text.as_str()).collect();
            format!("{file}: {} {}", tokens[i].text, name.join(" "))
        })
        .collect()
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
fn s_p3_06_2_layering() {
    for inner in ["core", "ports", "app"] {
        assert_layer_clean(inner);
    }
    let hits: Vec<String> = source_files()
        .iter()
        .flat_map(|(file, tokens)| uses_another_adapter(file, tokens))
        .collect();
    assert!(hits.is_empty(), "{hits:#?}");
}

/// Starting a program and reading the web: so far nothing does. A credential is read in one
/// place.
#[test]
fn s_p3_06_2_seams_have_only_fakes() {
    let mut found: Vec<String> = source_files()
        .iter()
        .flat_map(|(file, tokens)| seam_implementations(file, tokens))
        .collect();
    found.sort();
    assert_eq!(
        found,
        [
            "adapters/command_fake.rs: CommandRunner for FakeCommandRunner",
            "adapters/http_fake.rs: HttpClient for FakeHttpClient",
            "adapters/secret_fake.rs: SecretSource for FakeSecretSource",
            "adapters/secrets/mod.rs: SecretSource for EnvSecretSource",
        ]
    );
    // The seams themselves are contracts, with nothing to do anything with.
    let seam = source_files()
        .into_iter()
        .find(|(file, _)| file == "adapters/seam.rs");
    let (_, tokens) = seam.expect("the seams");
    let std_paths = (0..tokens.len()).filter(|i| tokens[*i].is("std"));
    let used: Vec<&str> = std_paths.flat_map(|i| std_names(&tokens, i)).collect();
    assert_eq!(used, ["fmt"]);
    // No seam, no port and nothing else is implemented there.
    assert_eq!(
        implementations(&tokens),
        ["Secret", "fmt::Debug for Secret"]
    );
    let functions = ["new", "reveal", "fmt", "run", "get", "secret"];
    assert_eq!(functions_of(&tokens), functions);
    for code in [
        "impl CommandRunner for Real { }",
        "impl crate::adapters::seam::HttpClient for Real { }",
        "impl<T> SecretSource for Box<T> { }",
        // Under another name it could not be told apart below.
        "use crate::adapters::seam::SecretSource as S; impl S for Real { }",
        "use crate::adapters::seam::{HttpClient as _H, Secret};",
        "use crate::ports::MergeExecutorPort as M; impl M for Real { }",
    ] {
        let found = seam_implementations("adapters/x.rs", &tokenize(code));
        assert_eq!(found.len(), 1, "{code}");
    }
    let harmless = "use crate::adapters::seam::{HttpClient as _, Secret as S}; let x = 1 as u8;";
    let found = seam_implementations("adapters/x.rs", &tokenize(harmless));
    assert!(found.is_empty(), "{found:?}");
    let code = "impl<T: Into<X>> ports::P for Box<T> { fn f() -> impl Sized { 1 } } impl A<u8> { }";
    let expected = ["ports::P for Box<T>", "A<u8>"];
    assert_eq!(implementations(&tokenize(code)), expected);
    // Wherever it is put.
    for code in [
        "const _: () = { impl ports::P for A { } };",
        "fn f() { impl ports::P for A { } }",
        "mod m { #[x] impl ports::P for A { } }",
        "struct A; unsafe impl ports::P for A { }",
    ] {
        let found = implementations(&tokenize(code));
        assert_eq!(found, ["ports::P for A"], "{code}");
    }
    let code = "fn a() { fn b() {} } const F: fn(u8) = |_| {}; pub(crate) const fn c() {}";
    assert_eq!(functions_of(&tokenize(code)), ["a", "b", "c"]);
}

#[test]
fn s_p3_06_2_adapters_do_not_overstep() {
    let files = source_files();
    let hits: Vec<String> = files
        .iter()
        .flat_map(|(file, tokens)| oversteps_as_adapter(file, tokens))
        .collect();
    assert!(hits.is_empty(), "{hits:#?}");
    // The one read there is.
    let secrets = files.iter().find(|(f, _)| f == "adapters/secrets/mod.rs");
    let (_, tokens) = secrets.expect("the module that loads credentials");
    let reads: Vec<usize> = (0..tokens.len()).filter(|i| tokens[*i].is("env")).collect();
    assert_eq!(reads.len(), 1);
    // With what it is given, and nothing around it.
    let read = tokenize("read: |variable| std::env::var_os(variable), }");
    let read: Vec<&str> = read.iter().map(|t| t.text.as_str()).collect();
    assert!(starts_with(&tokens[reads[0] - 8..], &read));
    for (file, code) in [
        ("adapters/a.rs", "use crate::app::execute::execute;"),
        ("adapters/a.rs", "use crate::{app, ports::X};"),
        ("adapters/a.rs", "use crate as c; use c::app::execute;"),
        (
            "adapters/a/x.rs",
            "fn f() { super::super::super::app::go(); }",
        ),
        ("adapters/seam.rs", "use crate::app::X;"),
        ("adapters/secrets/mod.rs", "use crate::app::X;"),
        ("adapters/a.rs", "let t = std::env::var(\"X\");"),
        ("adapters/a.rs", "use std::{env, fmt};"),
        ("adapters/a.rs", "use std::env as e;"),
        ("adapters/a.rs", "let t = env!(\"X\");"),
        ("adapters/a.rs", "let t = option_env!(\"X\");"),
        ("adapters/secrets/x.rs", "let t = std::env::var(\"X\");"),
        ("adapters/secrets/mod.rs", "let t = option_env!(\"X\");"),
        ("adapters/secret_fake.rs", "let t = std::env::var(\"X\");"),
        ("core/a.rs", "let t = std::env::var(\"X\");"),
        ("ports/a.rs", "let t = std::env::var(\"X\");"),
        ("app/a.rs", "let t = std::env::var(\"X\");"),
        ("lib.rs", "let t = std::env::var(\"X\");"),
    ] {
        let hits = oversteps_as_adapter(file, &tokenize(code));
        assert!(!hits.is_empty(), "missed in {file}: {code}");
    }
    for (file, code) in [
        ("adapters/secrets/mod.rs", "std::env::var_os(name);"),
        ("adapters/a.rs", "// env, crate::app\nlet s = \"env app\";"),
        ("adapters/a.rs", "let (environment, apply) = (1, 2);"),
        ("app/a.rs", "use crate::app::execute::execute;"),
        ("lib.rs", "pub mod app;"),
    ] {
        let hits = oversteps_as_adapter(file, &tokenize(code));
        assert!(hits.is_empty(), "false alarm: {hits:?}");
    }
}

#[test]
fn s_p3_06_2_should_catch_one_adapter_using_another() {
    for (file, code) in [
        ("adapters/a.rs", "use crate::adapters::b::B;"),
        ("adapters/a.rs", "use crate::{adapters::b, ports::X};"),
        ("adapters/a.rs", "use crate::adapters::{seam::Secret, b};"),
        ("adapters/a.rs", "use crate::adapters::*;"),
        ("adapters/a.rs", "use crate::adapters as all;"),
        ("adapters/a.rs", "use crate::r#adapters::b;"),
        ("adapters/a.rs", "use crate as c; use c::adapters::b;"),
        (
            "adapters/a.rs",
            "fn f() { crate :: /* c */ adapters::b::go(); }",
        ),
        ("adapters/a.rs", "use eluslot_authority::adapters::seam;"),
        ("adapters/a.rs", "use super::b::B;"),
        ("adapters/a.rs", "use super::seam::Secret;"),
        ("adapters/a.rs", "use super::*;"),
        ("adapters/a.rs", "use self::super::b;"),
        ("adapters/a.rs", "type B = super::b::B;"),
        ("adapters/a.rs", "fn f() { super::b::go(); }"),
        ("adapters/a.rs", "mod tests { use super::super::b; }"),
        ("adapters/a.rs", "mod tests { use super::{super::b, X}; }"),
        ("adapters/a.rs", "mod tests { use super::{X, super::b}; }"),
        ("adapters/a.rs", "mod tests { } use super::b;"),
        ("adapters/a.rs", "mod tests { fn f() {} } use super::b;"),
        ("adapters/a/mod.rs", "use super::b;"),
        ("adapters/a/x.rs", "use super::super::b;"),
        ("adapters/a/x/mod.rs", "use super::super::b;"),
        ("adapters/a/x.rs", "mod m { use super::super::super::b; }"),
        // The seams use no adapter, not even themselves this way.
        ("adapters/seam.rs", "pub use crate::adapters::b::B;"),
        ("adapters/seam.rs", "pub use super::b::B;"),
    ] {
        let hits = uses_another_adapter(file, &tokenize(code));
        assert!(!hits.is_empty(), "missed in {file}: {code}");
    }
    for (file, code) in [
        ("adapters/a.rs", "use crate::adapters::seam::{Secret, X};"),
        ("adapters/a.rs", "use crate::adapters::seam as s;"),
        ("adapters/a.rs", "use crate::ports::PortError; // super::b"),
        ("adapters/a.rs", "let s = \"crate::adapters::b\";"),
        ("adapters/a.rs", "mod tests { use super::*; }"),
        ("adapters/a.rs", "mod tests { fn f() { super::go(); } }"),
        ("adapters/a.rs", "mod m { mod n { use super::super::X; } }"),
        ("adapters/a/x.rs", "use super::y::Y;"),
        ("adapters/a/x/y.rs", "use super::super::Z;"),
        ("adapters/a/x.rs", "use crate::adapters::seam::Secret;"),
        ("app/x.rs", "use super::evaluate::evaluate;"),
    ] {
        let hits = uses_another_adapter(file, &tokenize(code));
        assert!(hits.is_empty(), "false alarm: {hits:?}");
    }
    assert_eq!(depth_in_adapter("adapters/a.rs"), 0);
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
