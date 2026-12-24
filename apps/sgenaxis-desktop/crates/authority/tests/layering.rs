//! Layered dependency check: inner layers must not reference outer ones, and nothing
//! may reach the network or start a process.
//!
//! It reads tokens, not lines, so comments, strings and grouped imports cannot hide
//! or fake a reference. `structural.rs` reuses the tokenizer in this file.
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Ident,
    Literal,
    Punct,
}

#[derive(Debug, Clone)]
pub struct Token {
    pub kind: Kind,
    pub text: String,
    pub line: usize,
}

impl Token {
    pub fn is(&self, text: &str) -> bool {
        self.kind != Kind::Literal && self.text == text
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// End of the (nested) block comment that starts at `start`.
fn block_comment_end(chars: &[char], start: usize) -> usize {
    let (mut depth, mut i) = (1, start + 2);
    while i < chars.len() && depth > 0 {
        match (chars[i], chars.get(i + 1)) {
            ('/', Some('*')) => (depth, i) = (depth + 1, i + 2),
            ('*', Some('/')) => (depth, i) = (depth - 1, i + 2),
            _ => i += 1,
        }
    }
    i
}

/// `(content start, content end, token end)` of an escaped literal opened at `open`.
fn quoted(chars: &[char], open: usize) -> (usize, usize, usize) {
    let mut i = open + 1;
    while i < chars.len() && chars[i] != chars[open] {
        i += if chars[i] == '\\' { 2 } else { 1 };
    }
    let end = i.min(chars.len());
    (open + 1, end, end + 1)
}

/// The string, raw string or char literal starting at `i`, if there is one.
fn literal(chars: &[char], i: usize) -> Option<(usize, usize, usize)> {
    if chars[i] == '\'' {
        let is_char = chars.get(i + 1) == Some(&'\\') || chars.get(i + 2) == Some(&'\'');
        return is_char.then(|| quoted(chars, i));
    }
    let prefix = chars[i..]
        .iter()
        .take_while(|c| "bcr".contains(**c))
        .count();
    let open = i + prefix;
    if prefix == 0 || chars[open - 1] != 'r' {
        return match chars.get(open) {
            Some('"') => Some(quoted(chars, open)),
            Some('\'') if chars[i..open] == ['b'] => Some(quoted(chars, open)),
            _ => None,
        };
    }
    let hashes = chars[open..].iter().take_while(|c| **c == '#').count();
    if chars.get(open + hashes) != Some(&'"') {
        return None;
    }
    let (start, mut end) = (open + hashes + 1, open + hashes + 1);
    while end < chars.len()
        && !(chars[end] == '"'
            && chars[end + 1..].iter().take_while(|c| **c == '#').count() >= hashes)
    {
        end += 1;
    }
    Some((start, end, end + 1 + hashes))
}

/// Rust tokens without comments; `r#name` becomes `name`.
pub fn tokenize(source: &str) -> Vec<Token> {
    let chars: Vec<char> = source.chars().collect();
    let (mut tokens, mut i, mut line) = (Vec::new(), 0, 1);
    while i < chars.len() {
        let start = i;
        let rest = &chars[i..];
        let mut found = None;
        if rest.starts_with(&['/', '/']) {
            i += rest.iter().take_while(|c| **c != '\n').count();
        } else if rest.starts_with(&['/', '*']) {
            i = block_comment_end(&chars, i);
        } else if let Some((from, to, end)) = literal(&chars, i) {
            found = Some((Kind::Literal, from, to));
            i = end;
        } else if rest.starts_with(&['r', '#']) && rest.get(2).is_some_and(|c| is_word(*c)) {
            i += 2;
        } else if is_word(chars[i]) {
            i += rest.iter().take_while(|c| is_word(**c)).count();
            found = Some((Kind::Ident, start, i));
        } else {
            i += 1;
            found = (!chars[start].is_whitespace()).then_some((Kind::Punct, start, i));
        }
        if let Some((kind, from, to)) = found {
            let text = chars[from..to].iter().collect();
            tokens.push(Token { kind, text, line });
        }
        line += chars[start..i.min(chars.len())]
            .iter()
            .filter(|c| **c == '\n')
            .count();
    }
    tokens
}

fn collect(dir: &Path, prefix: &str, out: &mut Vec<(String, Vec<Token>)>) {
    for entry in fs::read_dir(dir).expect("read dir") {
        let path = entry.expect("entry").path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if path.is_dir() {
            collect(&path, &format!("{prefix}{name}/"), out);
        } else {
            let text = fs::read_to_string(&path).expect("read file");
            out.push((format!("{prefix}{name}"), tokenize(&text)));
        }
    }
}

/// Every file under `src/`, as (path relative to `src/`, tokens).
pub fn source_files() -> Vec<(String, Vec<Token>)> {
    let mut out = Vec::new();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    collect(&root, "", &mut out);
    out
}

/// First path component: the layer directory, or the file name directly under `src/`.
pub fn layer(file: &str) -> &str {
    file.split('/').next().unwrap_or(file)
}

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
    for (i, token) in tokens.iter().enumerate() {
        if token.kind != Kind::Ident {
            continue;
        }
        let next = tokens.get(i + 1);
        let hidden_source = (token.is("include") && next.is_some_and(|t| t.is("!")))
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

/// An HTTP or GitHub client would reach a remote without naming `std::net`.
#[test]
fn s_da_layering_only_dependency_is_serde_json() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let text = fs::read_to_string(manifest).expect("read Cargo.toml");
    let mut section = "";
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            section = line.trim_matches(['[', ']']);
            assert!(
                !section.contains("dependencies."),
                "dependency table: {line}"
            );
        } else if section.ends_with("dependencies") && !line.is_empty() && !line.starts_with('#') {
            assert_eq!(line, r#"serde_json = "1""#, "unexpected dependency");
        }
    }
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
        ("adapters/a.rs", "#[path = \"../x.rs\"] mod x;"),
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
        ("adapters/a.rs", "use std::fs; use serde_json::json;"),
    ] {
        let hits = layering_violations(file, &tokenize(code));
        assert!(hits.is_empty(), "false alarm: {hits:?}");
    }
}
