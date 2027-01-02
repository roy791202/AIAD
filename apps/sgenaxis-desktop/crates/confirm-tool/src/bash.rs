//! The part of Bash that is read: words of a few signs, plain texts in quotes, variables by
//! name, the operators below, and a line that goes on between two words. It is read once,
//! from the left to the right, and everything else is unclear.
use crate::script::{is_plain_in_quotes, sets_harmless, Script, Started, Word};
use std::iter::Peekable;
use std::str::Chars;

/// In front of a command.
const LEAD: [&str; 6] = ["if", "then", "else", "elif", "fi", "!"];

/// What a word is made of, without quotes.
fn is_plain(c: char) -> bool {
    c.is_ascii_alphanumeric() || "_-./:=+,*?[]!".contains(c)
}

/// Where a word ends, and what is behind `>&2`.
fn is_end(c: Option<&char>) -> bool {
    c.map_or(true, |c| " \t\n;|&".contains(*c))
}

/// Something that the grammar does not have.
struct Unknown;

struct Reader<'t> {
    rest: Peekable<Chars<'t>>,
    line: usize,
    words: Vec<Word>,
    /// What is printed goes to the file of variables.
    is_to_variables: bool,
    script: Script,
}

pub(crate) fn read(text: &str, line: usize) -> Script {
    let mut reader = Reader {
        rest: text.chars().peekable(),
        line,
        words: Vec::new(),
        is_to_variables: false,
        script: Script::default(),
    };
    while reader.rest.peek().is_some() {
        if reader.token().is_err() {
            reader.script.unclear.insert(reader.line);
            // The text as a whole is unclear now. What follows is only read to be told.
            while reader.rest.next_if(|c| *c != '\n').is_some() {}
        }
    }
    reader.ends();
    reader.script
}

impl Reader<'_> {
    /// At the start of a word, or of something else.
    fn token(&mut self) -> Result<(), Unknown> {
        let Some(c) = self.rest.next_if(|c| " \t\n\\#;|&>".contains(*c)) else {
            let word = self.word()?;
            // A number right before it says what goes there.
            if self.rest.peek() == Some(&'>') {
                self.rest.next();
                let is_known = word.is_literal() && ["1", "2"].contains(&&*word.text);
                return if is_known {
                    self.redirection(false)
                } else {
                    Err(Unknown)
                };
            }
            self.words.push(word);
            return Ok(());
        };
        match c {
            '\n' => {
                self.ends();
                self.line += 1;
            }
            // Between two words.
            '\\' => {
                self.rest.next_if_eq(&'\n').ok_or(Unknown)?;
                self.line += 1;
            }
            '#' => while self.rest.next_if(|c| *c != '\n').is_some() {},
            ';' => self.ends(),
            '|' => {
                self.rest.next_if_eq(&'|');
                if self.rest.peek() == Some(&'&') {
                    return Err(Unknown);
                }
                self.ends();
            }
            '&' => {
                if self.rest.next_if_eq(&'&').is_none() && !is_end(self.rest.peek()) {
                    return Err(Unknown);
                }
                self.ends();
            }
            '>' => self.redirection(true)?,
            _ => {}
        }
        Ok(())
    }

    /// Behind `>`: to the other output, to nowhere, or to the file of variables.
    fn redirection(&mut self, is_output: bool) -> Result<(), Unknown> {
        if self.rest.next_if_eq(&'&').is_some() {
            self.rest.next_if(|c| "12".contains(*c)).ok_or(Unknown)?;
            return is_end(self.rest.peek()).then_some(()).ok_or(Unknown);
        }
        let is_added = self.rest.next_if_eq(&'>').is_some();
        while self.rest.next_if_eq(&' ').is_some() {}
        let word = self.word()?;
        if word.is_literal() && word.text == "/dev/null" {
            return Ok(());
        }
        let is_variables = word.text == "$GITHUB_ENV" && !word.is_single;
        if !is_variables || !is_added || !is_output {
            return Err(Unknown);
        }
        self.is_to_variables = true;
        Ok(())
    }

    fn word(&mut self) -> Result<Word, Unknown> {
        let mut word = Word::new(self.line);
        let mut is_empty = true;
        while !is_end(self.rest.peek()) && self.rest.peek() != Some(&'>') {
            is_empty = false;
            match self.rest.next() {
                Some('\'') => {
                    word.opens();
                    word.is_single = true;
                    loop {
                        match self.rest.next_if(|c| *c != '\n') {
                            Some('\'') => break,
                            Some(c) if is_plain_in_quotes(c) => word.text.push(c),
                            _ => return Err(Unknown),
                        }
                    }
                }
                Some('"') => {
                    word.opens();
                    loop {
                        match self.rest.next_if(|c| *c != '\n') {
                            Some('"') => break,
                            Some('$') => self.variable(&mut word)?,
                            Some('`' | '\\') => return Err(Unknown),
                            Some(c) if is_plain_in_quotes(c) => word.text.push(c),
                            _ => return Err(Unknown),
                        }
                    }
                }
                Some('$') => self.variable(&mut word)?,
                Some(c) if is_plain(c) => word.text.push(c),
                _ => return Err(Unknown),
            }
        }
        (!is_empty).then_some(word).ok_or(Unknown)
    }

    /// `$NAME` or `${NAME}`, and nothing else that starts with `$`.
    fn variable(&mut self, word: &mut Word) -> Result<(), Unknown> {
        let is_in_brackets = self.rest.next_if_eq(&'{').is_some();
        let first = self
            .rest
            .next_if(|c| c.is_ascii_alphabetic() || *c == '_')
            .ok_or(Unknown)?;
        word.text.extend(['$', first]);
        while let Some(c) = self
            .rest
            .next_if(|c| c.is_ascii_alphanumeric() || *c == '_')
        {
            word.text.push(c);
        }
        if is_in_brackets {
            self.rest.next_if_eq(&'}').ok_or(Unknown)?;
        }
        Ok(())
    }

    /// The end of a command.
    fn ends(&mut self) {
        let is_to_variables = std::mem::take(&mut self.is_to_variables);
        let mut words = std::mem::take(&mut self.words);
        let line = words.first().map_or(self.line, |word| word.line);
        while words
            .first()
            .is_some_and(|word| word.is_literal() && LEAD.contains(&&*word.text))
        {
            words.remove(0);
        }
        let is_export = words
            .first()
            .is_some_and(|word| word.is_literal() && word.text == "export");
        if is_export {
            words.remove(0);
        }
        // `NAME=…` in front, with the name outside of quotes.
        while let Some(name) = words.first().and_then(Word::set_variable) {
            if !sets_harmless(name) {
                self.script.unclear.insert(line);
            }
            let value = words.remove(0);
            self.script.values.push(value);
        }
        let is_known = match &words[..] {
            [] => !is_to_variables,
            _ if is_export => false,
            // One text, so one variable. What another one holds could have several lines.
            [echo, text] if is_to_variables => {
                let name = text.text.split_once('=').map(|(name, _)| name);
                let is_known = name.is_some_and(sets_harmless) && !text.text.contains(['\\', '$']);
                echo.text == "echo" && is_known
            }
            _ => !is_to_variables,
        };
        if !is_known {
            self.script.unclear.insert(line);
        }
        if !words.is_empty() {
            self.script.commands.push(Started { line, words });
        }
    }
}
