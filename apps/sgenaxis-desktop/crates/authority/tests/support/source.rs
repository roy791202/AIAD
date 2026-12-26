//! Reads Rust source as tokens, so comments, strings, letter case, separators and
//! grouped imports can neither hide nor fake a name. It does not expand macros.
use std::fs;
use std::path::Path;

/// (path relative to the scanned directory, tokens)
pub type SourceFile = (String, Vec<Token>);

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

/// A raw identifier spelled like one of these is a plain name, not the keyword.
const KEYWORDS: [&str; 17] = [
    "as", "const", "enum", "extern", "fn", "for", "impl", "in", "mod", "mut", "pub", "static",
    "struct", "trait", "type", "use", "where",
];

/// Whether `r#…` starts here and has to keep its prefix.
fn is_raw_keyword(rest: &[char]) -> bool {
    let name: String = rest[2..].iter().take_while(|c| is_word(**c)).collect();
    KEYWORDS.contains(&name.as_str())
}

/// Rust tokens without comments; `r#name` becomes `name`, but `r#use` stays as it is. Only
/// plain spaces and line breaks are dropped: any other blank becomes a token.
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
            if is_raw_keyword(rest) {
                i += rest[2..].iter().take_while(|c| is_word(**c)).count();
                found = Some((Kind::Ident, start, i));
            }
        } else if is_word(chars[i]) {
            i += rest.iter().take_while(|c| is_word(**c)).count();
            found = Some((Kind::Ident, start, i));
        } else {
            i += 1;
            found = (![' ', '\t', '\r', '\n'].contains(&chars[start])).then_some((
                Kind::Punct,
                start,
                i,
            ));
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

fn collect(dir: &Path, prefix: &str, out: &mut Vec<SourceFile>) {
    for entry in fs::read_dir(dir).expect("read dir") {
        let path = entry.expect("entry").path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if path.is_dir() {
            collect(&path, &format!("{prefix}{name}/"), out);
        } else if name.to_lowercase().ends_with(".rs") || dir.ends_with("src") {
            let text = fs::read_to_string(&path).expect("read file");
            out.push((format!("{prefix}{name}"), tokenize(&text)));
        }
    }
}

/// Every Rust file in there, relative to it.
pub fn files_under(dir: &Path) -> Vec<SourceFile> {
    let mut out = Vec::new();
    collect(dir, "", &mut out);
    out
}

/// Every Rust file of the package, relative to its root.
pub fn package_files() -> Vec<SourceFile> {
    files_under(Path::new(env!("CARGO_MANIFEST_DIR")))
}

/// Every Rust file under `src/`, relative to `src/`.
pub fn source_files() -> Vec<SourceFile> {
    package_files()
        .into_iter()
        .filter_map(|(file, tokens)| Some((file.strip_prefix("src/")?.to_owned(), tokens)))
        .collect()
}

/// First path component: the layer directory, or the file name directly under `src/`.
pub fn layer(file: &str) -> &str {
    file.split('/').next().unwrap_or(file)
}

pub fn starts_with(tokens: &[Token], expected: &[&str]) -> bool {
    tokens.len() >= expected.len() && tokens.iter().zip(expected).all(|(t, e)| t.is(e))
}

/// Index of the bracket that closes the one at `open`.
pub fn closing(tokens: &[Token], open: usize) -> usize {
    let mut depth = 0usize;
    for (i, token) in tokens.iter().enumerate().skip(open) {
        if ["(", "[", "{"].iter().any(|b| token.is(b)) {
            depth += 1;
        } else if [")", "]", "}"].iter().any(|b| token.is(b)) {
            depth -= 1;
            if depth == 0 {
                return i;
            }
        }
    }
    tokens.len()
}

/// Names compared after dropping case and separators.
const FORBIDDEN: [&str; 9] = [
    "bypass",
    "forcepush",
    "selfgrant",
    "selfmodify",
    "automerge",
    "adminmerge",
    "disablegate",
    "overwrite",
    "replaceexisting",
];

/// `force_pushNow` → `force`, `push`, `now`.
pub fn words(name: &str) -> Vec<String> {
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

/// Every name or string that says something the engine must not be able to do.
pub fn forbidden_names(tokens: &[Token]) -> Vec<&Token> {
    tokens.iter().filter(|t| is_forbidden(&t.text)).collect()
}

/// How often something named `run` is called, and how many of these calls come right after a
/// check that turns back whatever is not on the list of commands. Only this one form counts:
///
/// ```text
/// if !is_allowed(program, args) { return <None or Err(..)>; }
/// [let output =] [self.]runner.run(program, args, ..)
/// ```
///
/// So the answer cannot be ignored, and nothing can be exchanged between the two.
pub fn checked_runs(tokens: &[Token]) -> (usize, usize) {
    let is_call = |i: &usize| {
        let is_name = tokens[*i].is("run") && *i > 0 && !tokens[*i - 1].is("fn");
        is_name && tokens.get(*i + 1).is_some_and(|t| t.is("("))
    };
    let runs: Vec<usize> = (0..tokens.len()).filter(is_call).collect();
    // Something else of the same name would answer instead of the list.
    let is_redefined = tokens.windows(2).any(|w| {
        w[1].is("is_allowed") && ["fn", "as", "let", "mut", "mod"].iter().any(|t| w[0].is(t))
    });
    if is_redefined {
        return (runs.len(), 0);
    }
    let checked = runs.iter().filter(|run| is_checked(tokens, **run)).count();
    (runs.len(), checked)
}

fn is_checked(tokens: &[Token], run: usize) -> bool {
    const LEAD: [&str; 6] = ["let", "output", "=", "self", ".", "runner"];
    // What is run is what was checked.
    let given: Vec<&Token> = tokens[run + 1..].iter().filter(|t| !t.is("&")).collect();
    let is_the_same = ["(", "program", ",", "args", ","];
    if given.len() < 5 || !(0..5).all(|i| given[i].is(is_the_same[i])) {
        return false;
    }
    // Back over the start of the statement to the end of the block before it.
    let lead = tokens[..run].iter().rev();
    let lead = lead.take_while(|t| LEAD.iter().any(|word| t.is(word)));
    let Some(end) = run.checked_sub(lead.count() + 1) else {
        return false;
    };
    let Some(start) = tokens[..end].iter().rposition(|t| t.is("{") || t.is("}")) else {
        return false;
    };
    let block = &tokens[start..=end];
    let is_turned_back = block[0].is("{")
        && block[block.len() - 1].is("}")
        && block.len() > 4
        && block[1].is("return")
        && (block[2].is("None") || block[2].is("Err"))
        && block.iter().filter(|t| t.is(";")).count() == 1;
    let check: Vec<&Token> = tokens[..start]
        .iter()
        .rev()
        .filter(|t| !t.is("&"))
        .take(9)
        .collect();
    let expected = [")", "args", ",", "program", "(", "is_allowed", "!", "if"];
    // It is a statement of its own: not an `else if`, which is asked only sometimes, and
    // without an attribute, which can leave it out of a build.
    is_turned_back
        && check.len() == 9
        && (0..8).all(|i| check[i].is(expected[i]))
        && ["{", "}", ";"].iter().any(|end| check[8].is(end))
}
