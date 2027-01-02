//! The commands in a step of a workflow, for Bash and PowerShell. It knows a few programs
//! and what they load; any other one, and any way of writing that hides what is started,
//! is unclear.
use crate::references::{is_loaded_from, joined, Finder};
use crate::yaml::Text;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Dialect {
    Bash,
    PowerShell,
}

struct Word {
    text: String,
    is_quoted: bool,
    /// Right behind it comes `(`, so something is called.
    is_called: bool,
}

/// The words between two signs that end a command.
#[derive(Default)]
struct Part {
    words: Vec<Word>,
    /// `&` of PowerShell stands in front of it.
    is_invoked: bool,
    /// It goes on with what came out of brackets.
    is_rest: bool,
}

/// What can build a command, start something in a text, or a text of several lines. And
/// `<# … #>`, a comment that ends within a line.
const HIDDEN: [&str; 16] = [
    "${{",
    "`",
    "$(",
    "<<",
    "<(",
    ">(",
    "@'",
    "@\"",
    "$'",
    "<#",
    "#>",
    "--%",
    "{#",
    "}#",
    "::add-path",
    "::set-env",
];
/// What later steps load is changed through this file.
const SEARCH_PATH: &str = "GITHUB_PATH";
/// And what they get as variables through this one.
const VARIABLES: &str = "GITHUB_ENV";

/// Words in front of a command.
const BASH_LEAD: [&str; 11] = [
    "if", "then", "else", "elif", "fi", "do", "done", "while", "until", "!", "export",
];
const POWERSHELL_LEAD: [&str; 13] = [
    "if", "else", "elseif", "while", "do", "try", "catch", "finally", "-not", "!",
    // They run what is behind them.
    "return", "throw", "exit",
];

/// They start nothing and load nothing.
const BASH_HARMLESS: [&str; 12] = [
    "echo", "exit", "return", "true", "false", "test", "[", "[[", "]", "]]", "set", "mkdir",
];
const POWERSHELL_HARMLESS: [&str; 14] = [
    "echo",
    "set",
    "mkdir",
    "write-host",
    "write-output",
    "foreach-object",
    "where-object",
    "select-object",
    "convertfrom-json",
    "convertto-json",
    "test-path",
    "resolve-path",
    "join-path",
    "out-null",
];

impl Dialect {
    fn lead(self) -> &'static [&'static str] {
        match self {
            Self::Bash => &BASH_LEAD,
            Self::PowerShell => &POWERSHELL_LEAD,
        }
    }

    fn harmless(self) -> &'static [&'static str] {
        match self {
            Self::Bash => &BASH_HARMLESS,
            Self::PowerShell => &POWERSHELL_HARMLESS,
        }
    }
}

/// A sign that looks like a blank, a quote or an option, and that the shells take for
/// something else, each in its own way.
fn is_odd(c: char) -> bool {
    !c.is_ascii() && (c.is_whitespace() || ('\u{2010}'..='\u{201f}').contains(&c))
}

/// What the lines start or name goes to `found`. They run in `folder`.
pub(crate) fn read(found: &mut Finder<'_>, dialect: Dialect, folder: &str, lines: &Text) {
    let (mut before, mut before_at) = (String::new(), None);
    for (i, line) in lines.text.split('\n').enumerate() {
        let number = lines.line + i;
        let mut whole = std::mem::take(&mut before) + line;
        if dialect == Dialect::PowerShell {
            whole = without_properties(&whole);
        }
        let is_hidden = HIDDEN.iter().any(|sign| whole.contains(sign))
            || whole.contains(is_odd)
            || whole.to_lowercase().contains("#requires")
            || whole.contains(SEARCH_PATH);
        if let (Dialect::Bash, Some(part)) = (dialect, whole.strip_suffix('\\')) {
            // The line goes on, unless this is the end of a comment. Within quotes and behind
            // another `\` it means something else, and that is unclear.
            if let Some((_, false)) = commands(part, dialect) {
                before = part.to_owned();
                // Not lost if the next line is not one that is read.
                before_at.get_or_insert(number);
                continue;
            }
        }
        before_at = None;
        let commands = commands(&whole, dialect).filter(|_| !is_hidden);
        let Some((commands, _)) = commands else {
            found.is_unclear(number);
            continue;
        };
        if whole.contains(VARIABLES) && !is_plainly_set(&commands) {
            found.is_unclear(number);
        }
        let mut reader = Reader {
            found,
            dialect,
            folder,
            line: number,
        };
        commands
            .into_iter()
            .for_each(|command| reader.command(command));
    }
    if let Some(line) = before_at {
        found.is_unclear(line);
    }
}

/// `$($name.property)` is a value like `$name`: nothing is started in it.
fn without_properties(line: &str) -> String {
    let mut parts = line.split("$($");
    let mut plain = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let is_name = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '.';
        let rest = part.trim_start_matches(is_name);
        plain.push_str(match rest.strip_prefix(')') {
            Some(_) => "$",
            None => "$($",
        });
        plain.push_str(rest.strip_prefix(')').unwrap_or(part));
    }
    plain
}

/// Whether the names of all variables that are set there can be read.
fn is_plainly_set(commands: &[Part]) -> bool {
    let words = commands.iter().flat_map(|command| &command.words);
    let mut names = words.filter_map(|word| Some(word.text.split_once('=')?.0));
    let is_plain = |name: &str| {
        !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    };
    names.clone().next().is_some() && names.all(is_plain)
}

/// What is on the line, and whether it ends with a comment. `None` if a quote is not closed
/// on the line, or if it is not clear what it says.
fn commands(line: &str, dialect: Dialect) -> Option<(Vec<Part>, bool)> {
    let line = line.replace("2>&1", " ").replace(">&2", " ");
    let mut commands = vec![Part::default()];
    let (mut word, mut is_comment) = (None::<Word>, false);
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        let is_sign = c.is_whitespace() || "|&;(){}<>".contains(c);
        if !is_sign && !(c == '#' && word.is_none()) {
            let word = word.get_or_insert(Word {
                text: String::new(),
                is_quoted: false,
                is_called: false,
            });
            match c {
                '\'' | '"' => {
                    word.is_quoted = true;
                    loop {
                        match chars.next()? {
                            end if end == c => break,
                            '\\' if c == '"' && dialect == Dialect::Bash => return None,
                            inner => word.text.push(inner),
                        }
                    }
                }
                '\\' if dialect == Dialect::Bash => return None,
                '$' if chars.peek() == Some(&'{') => {
                    word.text.push('$');
                    loop {
                        let inner = chars.next()?;
                        word.text.push(inner);
                        if inner == '}' {
                            break;
                        }
                        // It can hold more than a name, with quotes and brackets of its own.
                        if "'\"${\\".contains(inner) && !word.text.ends_with("${") {
                            return None;
                        }
                    }
                }
                _ => word.text.push(c),
            }
            continue;
        }
        let is_behind_a_word = word.is_some();
        let last = commands.last_mut()?;
        if let Some(mut word) = word.take() {
            word.is_called = c == '(';
            last.words.push(word);
        }
        match c {
            '#' => {
                is_comment = true;
                break;
            }
            _ if c.is_whitespace() || "<>".contains(c) => {}
            '&' if dialect == Dialect::PowerShell && chars.peek() != Some(&'&') => {
                // Otherwise it would start the command in the background.
                if is_behind_a_word || !last.words.is_empty() {
                    return None;
                }
                last.is_invoked = true;
            }
            _ => {
                if c == '&' || c == '|' {
                    chars.next_if_eq(&c);
                }
                commands.push(Part {
                    is_rest: c == ')',
                    ..Part::default()
                });
            }
        }
    }
    if let Some(word) = word {
        commands.last_mut()?.words.push(word);
    }
    Some((commands, is_comment))
}

struct Reader<'f, 'p> {
    found: &'f mut Finder<'p>,
    dialect: Dialect,
    folder: &'f str,
    line: usize,
}

impl Reader<'_, '_> {
    fn is_unclear(&mut self) {
        self.found.is_unclear(self.line);
    }

    fn must_be_there(&mut self, path: &str) {
        self.found.must_be_there(self.folder, path, self.line);
    }

    fn command(&mut self, command: Part) {
        let Part {
            mut words,
            is_invoked,
            is_rest,
        } = command;
        for (i, word) in words.iter().enumerate() {
            // Where tests look for modules: which ones they load is theirs to say, so it
            // belongs to what the Owner confirms. And a pattern for names in the folder that
            // is given.
            let before = i.checked_sub(1).map_or("", |before| &words[before].text);
            let is_place = before == "-o" && word.text.starts_with("pythonpath=");
            let is_pattern = before == "-p" && words.iter().any(|word| word.text == "discover");
            if is_place || is_pattern {
                continue;
            }
            self.found.named(self.folder, &word.text, self.line);
            if word.is_called && !self.dialect.lead().contains(&&*word.text) {
                self.is_unclear();
            }
            // `NAME=…` for what comes later, wherever it is written to.
            let name = word.text.split('=').next().unwrap_or_default();
            if word.text.contains('=') && is_loaded_from(name) {
                self.is_unclear();
            }
        }
        while !is_invoked && self.is_lead(&words) {
            words.remove(0);
        }
        if words.is_empty() {
            if is_invoked {
                self.is_unclear();
            }
            return;
        }
        let first = &words[0];
        if self.dialect == Dialect::PowerShell && !is_invoked {
            let is_property = is_rest && first.text.starts_with('.') && words.len() == 1;
            let is_number = first.text.parse::<i64>().is_ok();
            let is_variable = first.text.starts_with('$');
            let is_compared = is_rest && first.text.starts_with('-');
            if first.is_quoted || is_number || is_variable || is_property || is_compared {
                // A value, not a command, unless something is set to what a command gives.
                if words
                    .iter()
                    .any(|word| !word.is_quoted && word.text.contains('='))
                {
                    self.is_unclear();
                }
                return;
            }
        }
        let name = match self.dialect {
            Dialect::Bash => first.text.clone(),
            Dialect::PowerShell => first.text.to_lowercase(),
        };
        let args: Vec<&str> = words[1..].iter().map(|word| &*word.text).collect();
        self.program(&name, &first.text, &args);
    }

    /// Whether the first word is not yet the command: a word of the shell, or what a
    /// variable is set to.
    fn is_lead(&mut self, words: &[Word]) -> bool {
        let Some(first) = words.first().filter(|word| !word.is_quoted) else {
            return false;
        };
        if self.dialect.lead().contains(&&*first.text) {
            return true;
        }
        match self.dialect {
            Dialect::Bash => first.text.split_once('=').is_some_and(|(name, _)| {
                let is_part = |c: char| c.is_ascii_alphanumeric() || c == '_';
                !name.is_empty() && name.chars().all(is_part)
            }),
            Dialect::PowerShell => {
                let is_set = words.get(1).is_some_and(|word| word.text == "=");
                let name = first.text.strip_prefix('$').filter(|_| is_set);
                let is_taken = name.is_some_and(|name| {
                    let name = name.to_lowercase();
                    name.strip_prefix("env:").is_some_and(is_loaded_from)
                });
                if is_taken {
                    self.is_unclear();
                }
                first.text == "=" || name.is_some()
            }
        }
    }

    fn program(&mut self, name: &str, written: &str, args: &[&str]) {
        let is_option = |arg: &&str| arg.starts_with('-');
        let is_only_asked = !args.is_empty()
            && args
                .iter()
                .all(|arg| ["--version", "--verbose", "-V"].contains(arg));
        match name {
            "python" | "python3" | "node" | "npm" | "cargo" | "rustc" | "dotnet"
                if is_only_asked => {}
            _ if self.dialect.harmless().contains(&name) => {}
            "python" | "python3" => self.python(args),
            "pip" | "pip3" => self.pip(args),
            "npm" => {
                let is_known = args
                    .first()
                    .is_some_and(|arg| ["ci", "install", "test"].contains(arg));
                // Its scripts are in there.
                self.must_be_there("package.json");
                if !is_known || args[1..].iter().any(|arg| *arg != "--if-present") {
                    self.is_unclear();
                }
            }
            "node" => {
                let files = args.iter().filter(|arg| !is_option(arg));
                let options = args.iter().filter(|arg| is_option(arg));
                if files.clone().count() == 0 || options.clone().any(|arg| *arg != "--test") {
                    self.is_unclear();
                }
                files.for_each(|file| self.must_be_there(file));
            }
            "cargo" => {
                let known = ["build", "test", "clippy", "fmt", "check", "run"];
                let is_known = args.first().is_some_and(|arg| known.contains(arg));
                let is_told = args.iter().any(|arg| {
                    ["--config", "--manifest-path=", "-Z", "-C"]
                        .iter()
                        .any(|s| arg.starts_with(s))
                });
                let of = args.iter().position(|arg| *arg == "--manifest-path");
                let of = of.map(|at| args.get(at + 1).copied().unwrap_or_default());
                self.must_be_there(of.unwrap_or("Cargo.toml"));
                if !is_known || is_told {
                    self.is_unclear();
                }
            }
            "dotnet" => {
                let is_known = args.len() > 2 && args[..2] == ["tool", "install"];
                let known = ["--global", "--version"];
                let mut options = args.iter().filter(|arg| is_option(arg));
                if !is_known || options.any(|arg| !known.contains(arg)) {
                    self.is_unclear();
                }
            }
            "bash" | "sh" | "pwsh" | "powershell" => {
                let known = ["-e", "-u", "-x", "-noprofile", "-noninteractive", "-file"];
                let count = args.iter().take_while(|arg| is_option(arg)).count();
                let (options, rest) = args.split_at(count);
                let is_known = |arg: &&str| known.contains(&&*arg.to_lowercase());
                match rest.first().filter(|_| options.iter().all(is_known)) {
                    Some(file) => self.must_be_there(file),
                    None => self.is_unclear(),
                }
            }
            "." | "source" => match args {
                [file] => self.must_be_there(file),
                _ => self.is_unclear(),
            },
            _ if written.contains(['/', '\\']) => self.must_be_there(written),
            _ => self.is_unclear(),
        }
    }

    fn python(&mut self, mut args: &[&str]) {
        while let [option, rest @ ..] = args {
            args = match *option {
                "-I" | "-B" | "-u" | "-s" | "-E" => rest,
                "-X" | "-W" if !rest.is_empty() => &rest[1..],
                _ => break,
            };
        }
        match args {
            ["-m", "pip", rest @ ..] => self.pip(rest),
            ["-m", "pytest", rest @ ..] => self.pytest(rest),
            ["-m", "unittest", "discover", "-s", folder, rest @ ..] => {
                self.must_be_there(folder);
                let is_known = matches!(rest, [] | ["-v"] | ["-p", _] | ["-p", _, "-v"]);
                if !is_known {
                    self.is_unclear();
                }
            }
            [file, ..] if !file.starts_with('-') => self.must_be_there(file),
            _ => self.is_unclear(),
        }
    }

    /// Packages from outside. What is taken from the repository has a name there, or is the
    /// folder itself.
    fn pip(&mut self, args: &[&str]) {
        let is_plain = |arg: &&str| {
            arg.chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_=.<>[],".contains(c))
                && !arg.starts_with(['-', '.'])
        };
        match args {
            ["install", packages @ ..] if !packages.is_empty() => {
                if !packages.iter().all(is_plain) {
                    self.is_unclear();
                }
            }
            _ => self.is_unclear(),
        }
    }

    /// Without the name of a file or a folder it would look for tests everywhere.
    fn pytest(&mut self, args: &[&str]) {
        let (mut count, mut rest) = (0, args.iter());
        while let Some(arg) = rest.next() {
            match *arg {
                "-q" | "-v" | "-x" | "--tb=short" => {}
                "-o" => {
                    let folder = rest.next().and_then(|arg| arg.strip_prefix("pythonpath="));
                    if folder
                        .and_then(|folder| joined(self.folder, folder))
                        .is_none()
                    {
                        self.is_unclear();
                    }
                }
                "-k" => {
                    rest.next();
                }
                file if !file.starts_with('-') => {
                    count += 1;
                    self.must_be_there(file);
                }
                _ => self.is_unclear(),
            }
        }
        if count == 0 {
            self.is_unclear();
        }
    }
}
