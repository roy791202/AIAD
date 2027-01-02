//! The part of PowerShell that is read. A text is taken apart into tokens, each with its
//! end, and the tokens have to be statements of a small grammar:
//!
//! ```text
//! statement: if ( condition ) { statements } | exit [value] | throw text
//!          | $name = pipeline | text >> $env:GITHUB_ENV | pipeline
//! pipeline:  ( value | command | ( command )[.Path] ) { | command }
//! command:   [&] word { word | text | variable }
//!          | ForEach-Object { pipeline } | Where-Object { condition }
//! condition: [-not] term { (-and | -or | -eq | -ne) [-not] term }
//! term:      value | ( condition ) | ( command )
//! ```
//! Everything else is unclear.
use crate::script::{is_plain_in_quotes, sets_harmless, Script, Started, Word};
use std::iter::Peekable;
use std::str::Chars;

/// The names that a script may give to what it keeps. Others can have a meaning for
/// PowerShell itself.
const NAMES: [&str; 4] = ["$artifacts", "$helper", "$normal", "$fixture"];

#[derive(Debug, Clone, PartialEq, Eq)]
enum Kind {
    Word,
    Text,
    /// With the properties that are asked for.
    Variable,
    /// `.Path` right behind `)`.
    Property,
    /// One of `(){}|;&`, `>` for `>>`, and the end of a line.
    Sign(char),
    /// Not one of these.
    Unknown,
}

#[derive(Debug, Clone)]
struct Token {
    kind: Kind,
    word: Word,
}

fn is_end(c: Option<&char>) -> bool {
    c.map_or(true, |c| " \t\n;|)}".contains(*c))
}

fn is_in_name(c: &char) -> bool {
    c.is_ascii_alphanumeric() || *c == '_'
}

struct Tokens<'t> {
    rest: Peekable<Chars<'t>>,
}

impl Tokens<'_> {
    /// `None` if it is not a token that is known.
    fn next(&mut self, word: &mut Word) -> Option<Kind> {
        let kind = match self.rest.next()? {
            '\'' => {
                word.opens();
                loop {
                    match self.rest.next_if(|c| *c != '\n')? {
                        '\'' => break,
                        c if is_plain_in_quotes(c) => word.text.push(c),
                        _ => return None,
                    }
                }
                Kind::Text
            }
            '"' => {
                word.opens();
                loop {
                    match self.rest.next_if(|c| *c != '\n')? {
                        '"' => break,
                        '$' if self.rest.next_if_eq(&'(').is_some() => {
                            self.rest.next_if_eq(&'$')?;
                            self.variable(word)?;
                            self.properties(word)?;
                            self.rest.next_if_eq(&')')?;
                        }
                        '$' => self.variable(word)?,
                        '`' => return None,
                        c if is_plain_in_quotes(c) => word.text.push(c),
                        _ => return None,
                    }
                }
                Kind::Text
            }
            '$' => {
                self.variable(word)?;
                self.properties(word)?;
                Kind::Variable
            }
            '>' => {
                self.rest.next_if_eq(&'>')?;
                return Some(Kind::Sign('>'));
            }
            // It would start the command in the background behind another word; the grammar
            // has it only in front.
            c @ ('&' | '(' | '{' | '|' | ';' | '\n') => return Some(Kind::Sign(c)),
            '}' => Kind::Sign('}'),
            ')' if self.rest.peek() == Some(&'.') => return Some(Kind::Sign(')')),
            ')' => Kind::Sign(')'),
            '.' if word.is_behind_bracket => {
                self.rest
                    .next_if(|c| c.is_ascii_alphabetic())
                    .map(|c| word.text.push(c))?;
                while let Some(c) = self.rest.next_if(is_in_name) {
                    word.text.push(c);
                }
                Kind::Property
            }
            first => {
                let is_plain = |c: &char| c.is_ascii_alphanumeric() || "_-./\\:=+*?".contains(*c);
                let mut next = Some(first).filter(is_plain);
                next?;
                while let Some(c) = next {
                    word.text.push(c);
                    next = self.rest.next_if(is_plain);
                }
                Kind::Word
            }
        };
        is_end(self.rest.peek()).then_some(kind)
    }

    /// Behind `$`: a name, or `env:` and a name.
    fn variable(&mut self, word: &mut Word) -> Option<()> {
        let start = word.text.len();
        word.text.push('$');
        for _ in 0..2 {
            let length = word.text.len();
            while let Some(c) = self.rest.next_if(is_in_name) {
                word.text.push(c);
            }
            if word.text.len() == length {
                return None;
            }
            if self.rest.peek() != Some(&':') {
                return Some(());
            }
            if !word.text[start..].eq_ignore_ascii_case("$env") {
                return None;
            }
            self.rest.next();
            word.text.push(':');
        }
        None
    }

    fn properties(&mut self, word: &mut Word) -> Option<()> {
        while self.rest.next_if_eq(&'.').is_some() {
            word.text.push('.');
            word.text
                .push(self.rest.next_if(|c| c.is_ascii_alphabetic())?);
            while let Some(c) = self.rest.next_if(is_in_name) {
                word.text.push(c);
            }
        }
        Some(())
    }
}

fn tokens(text: &str, mut line: usize) -> Vec<Token> {
    let mut reader = Tokens {
        rest: text.chars().peekable(),
    };
    let mut all: Vec<Token> = Vec::new();
    loop {
        let is_blank = reader.rest.next_if(|c| " \t".contains(*c)).is_some();
        if is_blank {
            continue;
        }
        let mut word = Word::new(line);
        let is_comment = reader.rest.peek() == Some(&'#');
        let is_behind = all.last().is_some_and(|last| last.kind == Kind::Sign(')'));
        word.is_behind_bracket = is_behind;
        let kind = if reader.rest.peek().is_none() {
            return all;
        } else if is_comment {
            let mut comment = String::new();
            while let Some(c) = reader.rest.next_if(|c| *c != '\n') {
                comment.push(c);
            }
            // `#Requires` is none.
            if !comment.to_lowercase().contains("requires") {
                continue;
            }
            None
        } else {
            reader.next(&mut word)
        };
        let kind = kind.unwrap_or_else(|| {
            while reader.rest.next_if(|c| *c != '\n').is_some() {}
            Kind::Unknown
        });
        if kind == Kind::Sign('\n') {
            line += 1;
        }
        all.push(Token { kind, word });
    }
}

/// Something that the grammar does not have, or the end of a part of it.
struct Unknown;
type Read<T> = Result<T, Unknown>;

struct Parser {
    tokens: Vec<Token>,
    at: usize,
    script: Script,
}

pub(crate) fn read(text: &str, line: usize) -> Script {
    let mut parser = Parser {
        tokens: tokens(text, line),
        at: 0,
        script: Script::default(),
    };
    while parser.at < parser.tokens.len() {
        if parser.statements().is_err() || parser.at < parser.tokens.len() {
            let at = parser.at.min(parser.tokens.len().saturating_sub(1));
            if let Some(token) = parser.tokens.get(at) {
                parser.script.unclear.insert(token.word.line);
            }
            // The text as a whole is unclear now. What follows is only read to be told.
            while parser.tokens.get(parser.at).is_some() && !parser.is(&Kind::Sign('\n')) {
                parser.at += 1;
            }
        }
    }
    parser.script
}

impl Parser {
    fn is(&self, kind: &Kind) -> bool {
        self.tokens.get(self.at).is_some_and(|t| t.kind == *kind)
    }

    fn take(&mut self, kind: &Kind) -> Read<Word> {
        let token = self.tokens.get(self.at).filter(|t| t.kind == *kind);
        let word = token.ok_or(Unknown)?.word.clone();
        self.at += 1;
        Ok(word)
    }

    fn sign(&mut self, sign: char) -> Read<()> {
        self.take(&Kind::Sign(sign)).map(|_| ())
    }

    /// The next word, in small letters.
    fn lower(&self) -> Option<String> {
        let token = self.tokens.get(self.at)?;
        (token.kind == Kind::Word).then(|| token.word.text.to_lowercase())
    }

    fn is_word(&self, text: &str) -> bool {
        self.lower().is_some_and(|word| word == text)
    }

    fn statements(&mut self) -> Read<()> {
        loop {
            while self.sign(';').is_ok() || self.sign('\n').is_ok() {}
            if self.at == self.tokens.len() || self.is(&Kind::Sign('}')) {
                return Ok(());
            }
            self.statement()?;
            let is_over = self.at == self.tokens.len()
                || [';', '\n', '}'].iter().any(|s| self.is(&Kind::Sign(*s)));
            if !is_over {
                return Err(Unknown);
            }
        }
    }

    fn statement(&mut self) -> Read<()> {
        if self.is_word("if") {
            self.at += 1;
            self.sign('(')?;
            self.condition()?;
            self.sign(')')?;
            self.sign('{')?;
            self.statements()?;
            return self.sign('}');
        }
        if self.is_word("exit") {
            self.at += 1;
            // A value, or nothing.
            let _ = self.value();
            return Ok(());
        }
        if self.is_word("throw") {
            self.at += 1;
            let text = self.take(&Kind::Text)?;
            self.script.values.push(text);
            return Ok(());
        }
        let next = self.tokens.get(self.at + 1);
        let is_set = next.is_some_and(|t| t.kind == Kind::Word && t.word.text == "=");
        if self.is(&Kind::Variable) && is_set {
            let name = self.take(&Kind::Variable)?;
            let is_known = match name.text.strip_prefix("$env:") {
                Some(name) => sets_harmless(name),
                None => NAMES.contains(&&*name.text),
            };
            if !is_known {
                self.script.unclear.insert(name.line);
            }
            self.at += 1;
            return self.pipeline();
        }
        let is_added = next.is_some_and(|t| t.kind == Kind::Sign('>'));
        if self.is(&Kind::Text) && is_added {
            let text = self.take(&Kind::Text)?;
            self.at += 1;
            let to = self.take(&Kind::Variable)?;
            let name = text.text.split_once('=').map(|(name, _)| name);
            if !name.is_some_and(sets_harmless) || to.text != "$env:GITHUB_ENV" {
                self.script.unclear.insert(text.line);
            }
            self.script.values.push(text);
            return Ok(());
        }
        self.pipeline()
    }

    /// A text, a variable or a number.
    fn value(&mut self) -> Read<()> {
        let is_number = self
            .lower()
            .is_some_and(|word| word.bytes().all(|b| b.is_ascii_digit()));
        let kind = [Kind::Text, Kind::Variable]
            .into_iter()
            .find(|kind| self.is(kind))
            .or(is_number.then_some(Kind::Word));
        let word = self.take(&kind.ok_or(Unknown)?)?;
        self.script.values.push(word);
        Ok(())
    }

    fn pipeline(&mut self) -> Read<()> {
        if self.sign('(').is_ok() {
            self.command()?;
            self.sign(')')?;
            if self.is(&Kind::Property) && self.take(&Kind::Property)?.text != "Path" {
                return Err(Unknown);
            }
        } else if self.value().is_err() {
            self.command()?;
        }
        while self.sign('|').is_ok() {
            self.command()?;
        }
        Ok(())
    }

    fn command(&mut self) -> Read<()> {
        if self.is_word("foreach-object") {
            self.at += 1;
            self.sign('{')?;
            self.pipeline()?;
            return self.sign('}');
        }
        if self.is_word("where-object") {
            self.at += 1;
            self.sign('{')?;
            self.condition()?;
            return self.sign('}');
        }
        let is_called = self.sign('&').is_ok();
        let mut words = Vec::new();
        let name = match self.take(&Kind::Word) {
            Err(Unknown) if is_called => self.take(&Kind::Text)?,
            name => name?,
        };
        let line = name.line;
        // Otherwise it can be a word of the language.
        if is_called && !name.text.contains(['/', '\\']) {
            return Err(Unknown);
        }
        words.push(name);
        let kinds = [Kind::Word, Kind::Text, Kind::Variable];
        while let Some(kind) = kinds.iter().find(|kind| self.is(kind)) {
            words.push(self.take(kind)?);
        }
        self.script.commands.push(Started { line, words });
        Ok(())
    }

    fn condition(&mut self) -> Read<()> {
        loop {
            while self.is_word("-not") {
                self.at += 1;
            }
            self.term()?;
            let operators = ["-and", "-or", "-eq", "-ne"];
            if !operators.iter().any(|operator| self.is_word(operator)) {
                return Ok(());
            }
            self.at += 1;
        }
    }

    fn term(&mut self) -> Read<()> {
        if self.sign('(').is_err() {
            return self.value();
        }
        let is_command = self
            .lower()
            .is_some_and(|word| word != "-not" && !word.bytes().all(|b| b.is_ascii_digit()));
        if is_command {
            self.command()?;
        } else {
            self.condition()?;
        }
        self.sign(')')
    }
}
