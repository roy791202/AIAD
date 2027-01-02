//! The commands in a step of a workflow. A text is accepted only if all of it is made of
//! what the two small grammars have (`bash.rs`, `powershell.rs`), and if it starts nothing
//! but the programs below, with the options below. Everything else is unclear.
use crate::references::{joined, Finder, HARMLESS};
use crate::yaml::Text;
use crate::{bash, powershell};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Dialect {
    Bash,
    PowerShell,
}

/// A variable in it is `$` and its name.
#[derive(Debug, Clone, Default)]
pub(crate) struct Word {
    pub(crate) line: usize,
    pub(crate) text: String,
    /// Where the first quotes are.
    quoted_from: Option<usize>,
    pub(crate) is_single: bool,
    pub(crate) is_behind_bracket: bool,
}

impl Word {
    pub(crate) fn new(line: usize) -> Self {
        Self {
            line,
            ..Self::default()
        }
    }

    /// Quotes begin here.
    pub(crate) fn opens(&mut self) {
        self.quoted_from.get_or_insert(self.text.len());
    }

    /// Without quotes and variables.
    pub(crate) fn is_literal(&self) -> bool {
        self.quoted_from.is_none() && !self.text.contains('$')
    }

    /// The name in `NAME=…`, if the shell takes it for that.
    pub(crate) fn set_variable(&self) -> Option<&str> {
        let (name, _) = self.text.split_once('=')?;
        let is_name = name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            && name.starts_with(|c: char| !c.is_ascii_digit())
            && self.quoted_from.map_or(true, |from| from > name.len());
        is_name.then_some(name)
    }
}

#[derive(Debug)]
pub(crate) struct Started {
    pub(crate) line: usize,
    /// The first one is the program.
    pub(crate) words: Vec<Word>,
}

#[derive(Debug, Default)]
pub(crate) struct Script {
    pub(crate) commands: Vec<Started>,
    /// What is set, compared or said, rather than started.
    pub(crate) values: Vec<Word>,
    pub(crate) unclear: BTreeSet<usize>,
}

/// Within quotes, apart from the signs that end them or start something.
pub(crate) fn is_plain_in_quotes(c: char) -> bool {
    (' '..='~').contains(&c) || (!c.is_ascii() && c.is_alphanumeric())
}

/// Whether nothing is loaded because of what the variable is set to.
pub(crate) fn sets_harmless(name: &str) -> bool {
    HARMLESS.contains(&name)
}

/// What the lines start or name goes to `found`. They run in `folder`.
pub(crate) fn read(found: &mut Finder<'_>, dialect: Dialect, folder: &str, lines: &Text) {
    // The platform puts something else there before a shell reads it, wherever it stands.
    for (i, line) in lines.text.split('\n').enumerate() {
        if line.contains("${{") {
            found.is_unclear(lines.line + i);
        }
    }
    let script = match dialect {
        Dialect::Bash => bash::read(&lines.text, lines.line),
        Dialect::PowerShell => powershell::read(&lines.text, lines.line),
    };
    script
        .unclear
        .iter()
        .for_each(|line| found.is_unclear(*line));
    let mut reader = Reader {
        found,
        dialect,
        folder,
        line: lines.line,
    };
    for word in &script.values {
        reader.named(word);
    }
    for command in &script.commands {
        reader.line = command.line;
        reader.command(&command.words);
    }
}

/// Options of `cargo` that take nothing, and those that take the next word.
const CARGO: [&str; 9] = [
    "--workspace",
    "--all",
    "--locked",
    "--lib",
    "--release",
    "--all-features",
    "--all-targets",
    "--no-run",
    "--message-format=json",
];
const CARGO_WITH: [&str; 5] = ["-p", "--package", "--example", "--test", "--features"];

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

    fn is_clear_if(&mut self, is_known: bool) {
        if !is_known {
            self.is_unclear();
        }
    }

    fn must_be_there(&mut self, path: &str) {
        // Which one is found first cannot be told.
        self.is_clear_if(!path.contains(['*', '?', '[']));
        self.found.must_be_there(self.folder, path, self.line);
    }

    fn named(&mut self, word: &Word) {
        self.found.named(self.folder, &word.text, word.line);
        // The platform reads what is printed, and it keeps files for what steps set.
        let text = word.text.to_lowercase();
        let is_read = text.contains("::") || text.contains("##[");
        // And what somebody outside writes can come with any other variable of PowerShell.
        let mut of_env = text.split("$env:").skip(1);
        if is_read || text.contains("$github_") || of_env.any(|name| name != "runner_temp") {
            self.found.is_unclear(word.line);
        }
    }

    fn command(&mut self, words: &[Word]) {
        let Some((name, args)) = words.split_first() else {
            return;
        };
        for (i, word) in words.iter().enumerate() {
            // The root, where tests look for modules: `pytest` below. And a pattern for names
            // in the folder that is given.
            let before = i.checked_sub(1).map_or("", |before| &words[before].text);
            let is_root = before == "-o" && word.text == "pythonpath=.";
            let is_pattern = before == "-p" && words.iter().any(|word| word.text == "discover");
            if !is_root && !is_pattern {
                self.named(word);
            }
        }
        let texts: Vec<&str> = args.iter().map(|word| &*word.text).collect();
        let is_known = match self.dialect {
            Dialect::Bash => self.builtin(&name.text, args, &texts),
            Dialect::PowerShell => self.cmdlet(&name.text.to_lowercase(), args),
        };
        if !is_known {
            self.program(&name.text, &texts);
        }
    }

    /// Whether it is one of Bash itself that starts and loads nothing.
    fn builtin(&mut self, name: &str, args: &[Word], texts: &[&str]) -> bool {
        match name {
            "echo" | "exit" | "true" | "false" => {}
            "set" => {
                let known = [
                    "-e", "-u", "-x", "-eu", "-eux", "-euo", "-euxo", "-o", "pipefail",
                ];
                self.is_clear_if(!args.is_empty() && texts.iter().all(|arg| known.contains(arg)));
            }
            // Some of its operators run what is in a text, so the form has to be certain.
            "[" => {
                let unary = ["f", "d", "e", "s", "n", "z"];
                let binary = ["=", "==", "!=", "-eq", "-ne", "-gt", "-lt", "-ge", "-le"];
                let is_one = |word: &Word| !word.text.contains('$') || word.quoted_from == Some(0);
                let count = usize::from(texts.first() == Some(&"!"));
                let is_known = match &texts[count..] {
                    [operator, _, "]"] => operator
                        .strip_prefix('-')
                        .is_some_and(|operator| unary.contains(&operator)),
                    [_, operator, _, "]"] => binary.contains(operator),
                    _ => false,
                };
                self.is_clear_if(is_known && args.iter().all(is_one));
            }
            _ => return false,
        }
        true
    }

    /// Whether it is one of PowerShell itself that starts and loads nothing.
    fn cmdlet(&mut self, name: &str, args: &[Word]) -> bool {
        let options: &[&str] = match name {
            "echo" | "write-output" | "write-host" | "convertfrom-json" => &[],
            "select-object" => &["-first", "-last"],
            "test-path" | "resolve-path" | "join-path" => &["-path", "-literalpath"],
            _ => return false,
        };
        let mut given = args.iter().filter(|word| word.text.starts_with('-'));
        let is_known =
            given.all(|word| word.is_literal() && options.contains(&&*word.text.to_lowercase()));
        self.is_clear_if(is_known);
        true
    }

    fn program(&mut self, name: &str, args: &[&str]) {
        let is_only_asked = match name {
            "python" | "python3" | "node" | "npm" | "cargo" | "dotnet" => args == ["--version"],
            "rustc" => matches!(args, ["--version"] | ["--version", "--verbose"]),
            _ => false,
        };
        match name {
            _ if is_only_asked => {}
            "python" | "python3" => self.python(args),
            "pip" | "pip3" => self.pip(args),
            "npm" => {
                // Its scripts are in there.
                self.must_be_there("package.json");
                let is_known =
                    matches!(args, ["ci" | "install" | "test"] | ["test", "--if-present"]);
                self.is_clear_if(is_known);
            }
            "node" => match args {
                // All of a pattern, but it must not find a name that is an option.
                ["--test", files @ ..] if !files.is_empty() => {
                    for file in files {
                        self.is_clear_if(!file.starts_with(['-', '*', '?', '[']));
                        self.found.must_be_there(self.folder, file, self.line);
                    }
                }
                _ => self.is_unclear(),
            },
            "cargo" => self.cargo(args),
            "dotnet" => {
                let is_plain = |arg: &str| {
                    arg.starts_with(|c: char| c.is_ascii_alphanumeric())
                        && arg.chars().all(|c| c.is_ascii_alphanumeric() || c == '.')
                };
                let is_known = matches!(args, ["tool", "install", "--global", tool, "--version", version]
                    if is_plain(tool) && is_plain(version));
                self.is_clear_if(is_known);
            }
            "bash" | "sh" => self.shell(args, &["-e", "-u", "-x"]),
            "pwsh" | "powershell" => {
                self.shell(args, &["-noprofile", "-noninteractive", "-file"]);
            }
            "." | "source" => match args {
                [file] => self.must_be_there(file),
                _ => self.is_unclear(),
            },
            _ if name.contains(['/', '\\']) => {
                // The name of a file, not of a folder.
                let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
                self.is_clear_if(!["", ".", ".."].contains(&last));
                self.must_be_there(name);
            }
            _ => self.is_unclear(),
        }
    }

    /// A file, behind options that are known. What follows is for the file.
    fn shell(&mut self, args: &[&str], known: &[&str]) {
        let count = args.iter().take_while(|arg| arg.starts_with('-')).count();
        let (options, rest) = args.split_at(count);
        // Those of PowerShell are words, in any case.
        let is_known = |arg: &str| {
            known.contains(&arg) || (arg.len() > 2 && known.contains(&&*arg.to_lowercase()))
        };
        let is_known = options.iter().all(|arg| is_known(arg));
        match rest.first().filter(|_| is_known) {
            Some(file) => self.must_be_there(file),
            None => self.is_unclear(),
        }
    }

    fn cargo(&mut self, args: &[&str]) {
        let known = ["build", "test", "clippy", "fmt", "check"];
        let Some((_, mut rest)) = args.split_first().filter(|(name, _)| known.contains(name))
        else {
            return self.is_unclear();
        };
        let mut manifest = "Cargo.toml";
        let mut is_known = true;
        loop {
            rest = match rest {
                [] => break,
                ["--manifest-path", path, rest @ ..] => {
                    manifest = path;
                    rest
                }
                [option, name, rest @ ..] if CARGO_WITH.contains(option) => {
                    is_known &= !name.contains('$') && !name.starts_with('-');
                    rest
                }
                [option, rest @ ..] => {
                    is_known &= CARGO.contains(option);
                    rest
                }
            };
        }
        self.must_be_there(manifest);
        self.is_clear_if(is_known);
    }

    fn python(&mut self, mut args: &[&str]) {
        while let ["-I" | "-B" | "-u" | "-s" | "-E", rest @ ..] = args {
            args = rest;
        }
        match args {
            ["-m", "pip", rest @ ..] => self.pip(rest),
            ["-m", "pytest", rest @ ..] => self.pytest(rest),
            ["-m", "unittest", "discover", "-s", folder, rest @ ..] => {
                self.must_be_there(folder);
                let is_known = matches!(rest, [] | ["-v"] | ["-p", _] | ["-p", _, "-v"]);
                self.is_clear_if(is_known && !rest.iter().any(|arg| arg.contains('$')));
            }
            [file, ..] if !file.starts_with('-') => self.must_be_there(file),
            _ => self.is_unclear(),
        }
    }

    /// Packages from outside, by name and version, or the folder itself.
    fn pip(&mut self, args: &[&str]) {
        let is_plain = |arg: &str| {
            let (name, version) = arg.split_once("==").unwrap_or((arg, "1"));
            let is_in_name = |c: char| c.is_ascii_alphanumeric() || "-_".contains(c);
            name.starts_with(|c: char| c.is_ascii_alphanumeric())
                && name.chars().all(is_in_name)
                && version.starts_with(|c: char| c.is_ascii_digit())
                && version.chars().all(|c| c.is_ascii_digit() || c == '.')
        };
        match args {
            ["install", "."] => self.must_be_there("."),
            ["install", packages @ ..] if !packages.is_empty() => {
                self.is_clear_if(packages.iter().all(|arg| is_plain(arg)));
            }
            _ => self.is_unclear(),
        }
    }

    /// Without the name of a file or a folder it would look for tests everywhere.
    fn pytest(&mut self, mut args: &[&str]) {
        let mut count = 0;
        loop {
            args = match args {
                [] => break,
                ["-q" | "-v" | "-x" | "--tb=short", rest @ ..] => rest,
                // The root. What is new there is looked at by a rule of its own.
                ["-o", "pythonpath=.", rest @ ..] if self.folder.is_empty() => rest,
                ["-o", folder, rest @ ..] => {
                    match folder.strip_prefix("pythonpath=") {
                        Some(folder) if joined(self.folder, folder).is_some() => {
                            self.must_be_there(folder);
                        }
                        _ => self.is_unclear(),
                    }
                    rest
                }
                [file, rest @ ..] => {
                    count += 1;
                    self.is_clear_if(!file.starts_with('-'));
                    self.must_be_there(file);
                    rest
                }
            };
        }
        self.is_clear_if(count > 0);
    }
}
