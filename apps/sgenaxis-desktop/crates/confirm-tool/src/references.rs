//! Which files of the repository a workflow refers to directly: what its steps start or
//! name, and the workflows and actions that it uses (D-P3-34). What these load in turn is
//! not looked at; the Owner confirms that with the list of folders.
//!
//! Whatever is not understood is unclear, and then nothing is confirmed. So this knows a
//! few programs and actions, and the plain way to write a workflow, and no more.
use crate::script::{self, Dialect};
use crate::text::folded;
use crate::yaml::{self, Entry, Node, Text};
use std::collections::{BTreeMap, BTreeSet};

/// Everything in the repository, files and folders.
pub struct Paths(BTreeMap<String, Vec<String>>);

impl Paths {
    /// From the paths of all files.
    pub fn new<'a>(files: impl Iterator<Item = &'a str>) -> Self {
        let mut all = BTreeSet::new();
        for file in files {
            let folders = file.match_indices('/').map(|(end, _)| &file[..end]);
            all.extend(folders.chain([file]));
        }
        let mut paths: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for path in all {
            paths.entry(folded(path)).or_default().push(path.to_owned());
        }
        Self(paths)
    }

    /// As they are written there. Some systems take another case for the same.
    fn find(&self, path: &str) -> &[String] {
        self.0.get(&folded(path)).map_or(&[], |found| found)
    }
}

/// What a workflow refers to, each with its line, from 1.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Direct {
    /// Empty for the repository as a whole.
    pub paths: BTreeSet<(usize, String)>,
    /// Other workflows of the repository that it runs; they are in `paths` too.
    pub workflows: BTreeSet<String>,
    /// Where it cannot be told.
    pub unclear: BTreeSet<usize>,
}

/// `text` is the workflow, `paths` the repository that it is of.
pub fn direct(text: &str, paths: &Paths) -> Direct {
    let mut found = Finder {
        paths,
        direct: Direct::default(),
    };
    match yaml::parsed(text) {
        Ok(Node::Map(entries)) => found.workflow(&entries),
        Ok(_) => found.is_unclear(1),
        Err(line) => found.is_unclear(line),
    }
    found.direct
}

/// What these programs load from places that they are told in these variables.
const LOADED: [&str; 17] = [
    "PATH",
    "PYTHONPATH",
    "PYTHONHOME",
    "PYTHONSTARTUP",
    "PYTEST_ADDOPTS",
    "PYTEST_PLUGINS",
    "NODE_PATH",
    "NODE_OPTIONS",
    "BASH_ENV",
    "ENV",
    "LD_PRELOAD",
    "LD_LIBRARY_PATH",
    "PSMODULEPATH",
    "RUSTC",
    "RUSTC_WRAPPER",
    "RUSTFLAGS",
    "PATHEXT",
];

pub(crate) fn is_loaded_from(variable: &str) -> bool {
    LOADED.contains(&&*variable.to_uppercase())
}

/// Actions of others that read no file of the repository unless they are told to, and the
/// settings for which that holds.
const ACTIONS: [(&str, &[&str]); 6] = [
    ("actions/checkout", &["fetch-depth", "persist-credentials"]),
    ("actions/setup-python", &["python-version"]),
    ("actions/setup-node", &["node-version"]),
    ("actions/setup-dotnet", &["dotnet-version"]),
    (
        "actions/upload-artifact",
        &["name", "path", "if-no-files-found", "retention-days"],
    ),
    (
        "dtolnay/rust-toolchain",
        &["toolchain", "components", "targets"],
    ),
];

pub(crate) struct Finder<'a> {
    paths: &'a Paths,
    direct: Direct,
}

/// What a step takes over from its job and its workflow.
#[derive(Clone, Copy, Default)]
struct Defaults<'a> {
    shell: Option<&'a Node>,
    folder: Option<&'a Node>,
}

impl<'a> Defaults<'a> {
    fn of(self, node: &'a Node) -> Self {
        let run = node
            .get("defaults")
            .and_then(|defaults| defaults.get("run"));
        let of = |key| run.and_then(|run| run.get(key));
        Self {
            shell: of("shell").or(self.shell),
            folder: of("working-directory").or(self.folder),
        }
    }
}

impl Finder<'_> {
    pub(crate) fn is_unclear(&mut self, line: usize) {
        self.direct.unclear.insert(line);
    }

    fn only(&mut self, entries: &[Entry], known: &[&str]) {
        for entry in entries {
            if !known.contains(&&*entry.key) {
                self.is_unclear(entry.line);
            }
        }
    }

    fn workflow(&mut self, entries: &[Entry]) {
        let known = [
            "name",
            "run-name",
            "on",
            "permissions",
            "concurrency",
            "env",
            "defaults",
            "jobs",
        ];
        self.only(entries, &known);
        let whole = Node::Map(entries.to_vec());
        self.defaults(&whole);
        self.variables(whole.get("env"));
        let defaults = Defaults::default().of(&whole);
        match whole.get("jobs") {
            Some(Node::Map(jobs)) => {
                for job in jobs {
                    match &job.node {
                        Node::Map(entries) => self.job(&job.node, entries, defaults),
                        _ => self.is_unclear(job.line),
                    }
                }
            }
            _ => self.is_unclear(1),
        }
    }

    fn defaults(&mut self, node: &Node) {
        if let Some(Node::Map(entries)) = node.get("defaults") {
            self.only(entries, &["run"]);
            if let Some(Node::Map(entries)) = entries.first().map(|entry| &entry.node) {
                self.only(entries, &["shell", "working-directory"]);
            }
        }
    }

    fn job(&mut self, job: &Node, entries: &[Entry], defaults: Defaults<'_>) {
        // Not a container or a service: what those do with the files cannot be told.
        let known = [
            "name",
            "runs-on",
            "needs",
            "if",
            "permissions",
            "environment",
            "concurrency",
            "outputs",
            "env",
            "defaults",
            "timeout-minutes",
            "continue-on-error",
            "strategy",
            "steps",
            "uses",
            "with",
            "secrets",
        ];
        self.only(entries, &known);
        self.defaults(job);
        self.condition(job.get("if"));
        self.variables(job.get("env"));
        if let Some(strategy) = job.get("strategy") {
            self.values(strategy);
        }
        if let Some(with) = job.get("with") {
            self.values(with);
        }
        if let Some(entry) = entries.iter().find(|entry| entry.key == "uses") {
            self.called(entry);
        }
        let defaults = defaults.of(job);
        // Without a shell of its own a step gets that of the system.
        let system = match job.get("runs-on") {
            Some(Node::Text(t)) if t.text.starts_with("windows-") => Some(Dialect::PowerShell),
            Some(Node::Text(t)) if ["ubuntu-", "macos-"].iter().any(|s| t.text.starts_with(s)) => {
                Some(Dialect::Bash)
            }
            _ => None,
        };
        let Some(entry) = entries.iter().find(|entry| entry.key == "steps") else {
            return;
        };
        let Node::List(steps) = &entry.node else {
            return self.is_unclear(entry.line);
        };
        for step in steps {
            match step {
                Node::Map(entries) => self.step(step, entries, defaults, system),
                _ => self.is_unclear(entry.line),
            }
        }
    }

    fn step(
        &mut self,
        step: &Node,
        entries: &[Entry],
        defaults: Defaults<'_>,
        system: Option<Dialect>,
    ) {
        let known = [
            "id",
            "name",
            "if",
            "uses",
            "run",
            "shell",
            "working-directory",
            "with",
            "env",
            "continue-on-error",
            "timeout-minutes",
        ];
        self.only(entries, &known);
        self.condition(step.get("if"));
        self.variables(step.get("env"));
        for entry in entries {
            match (&*entry.key, &entry.node) {
                ("uses", Node::Text(action)) => self.action(action, step.get("with")),
                ("run", Node::Text(lines)) => {
                    let shell = step.get("shell").or(defaults.shell);
                    let dialect = match shell {
                        None => system,
                        Some(Node::Text(shell)) => match &*shell.text {
                            "bash" | "sh" => Some(Dialect::Bash),
                            "pwsh" | "powershell" => Some(Dialect::PowerShell),
                            _ => None,
                        },
                        Some(_) => None,
                    };
                    let folder = step.get("working-directory").or(defaults.folder);
                    let folder = match folder {
                        None => Some(String::new()),
                        Some(Node::Text(folder)) => joined("", &folder.text),
                        Some(_) => None,
                    };
                    match (dialect, folder) {
                        (Some(dialect), Some(folder)) => {
                            script::read(self, dialect, &folder, lines);
                        }
                        _ => self.is_unclear(entry.line),
                    }
                }
                ("uses" | "run", _) => self.is_unclear(entry.line),
                _ => {}
            }
        }
    }

    fn action(&mut self, action: &Text, with: Option<&Node>) {
        let line = action.line;
        if let Some(with) = with {
            self.values(with);
        }
        if action.text.starts_with("./") {
            return self.must_be_there("", &action.text, line);
        }
        let known = action.text.split_once('@').and_then(|(name, version)| {
            let is_plain = !version.is_empty() && !version.contains(['$', '/', '@']);
            let known = ACTIONS.iter().find(|(known, _)| *known == name);
            known.filter(|_| is_plain)
        });
        match (known, with) {
            (Some(_), None) => {}
            (Some((_, settings)), Some(Node::Map(entries))) => self.only(entries, settings),
            _ => self.is_unclear(line),
        }
    }

    /// A workflow that a job runs. One of another repository could do anything here.
    fn called(&mut self, entry: &Entry) {
        let Node::Text(Text { text, line }) = &entry.node else {
            return self.is_unclear(entry.line);
        };
        let file = text.strip_prefix("./").unwrap_or_default();
        if crate::text::is_workflow(file) && self.paths.find(file) == [file] {
            self.direct.paths.insert((*line, file.to_owned()));
            self.direct.workflows.insert(file.to_owned());
        } else {
            self.is_unclear(*line);
        }
    }

    fn variables(&mut self, node: Option<&Node>) {
        match node {
            None | Some(Node::Empty) => {}
            Some(Node::Map(entries)) => {
                for entry in entries {
                    if is_loaded_from(&entry.key) {
                        self.is_unclear(entry.line);
                    }
                }
                self.values(&Node::Map(entries.clone()));
            }
            // One text for all of them.
            Some(Node::Text(text)) => self.is_unclear(text.line),
            Some(Node::List(_)) => self.is_unclear(1),
        }
    }

    fn condition(&mut self, node: Option<&Node>) {
        match node {
            None | Some(Node::Empty) => {}
            Some(Node::Text(text)) => {
                let inner = text.text.trim();
                let inner = inner.strip_prefix("${{").unwrap_or(inner);
                let inner = inner.strip_suffix("}}").unwrap_or(inner);
                self.expression(inner, text.line, true);
            }
            Some(_) => self.is_unclear(1),
        }
    }

    fn values(&mut self, node: &Node) {
        match node {
            Node::Empty => {}
            Node::Text(text) => self.value(text),
            Node::List(nodes) => nodes.iter().for_each(|node| self.values(node)),
            Node::Map(entries) => entries.iter().for_each(|entry| self.values(&entry.node)),
        }
    }

    fn value(&mut self, value: &Text) {
        for (i, line) in value.text.split('\n').enumerate() {
            let number = value.line + i;
            let mut plain = String::new();
            let mut parts = line.split("${{");
            plain.push_str(parts.next().unwrap_or_default());
            for part in parts {
                let Some((inner, rest)) = part.split_once("}}") else {
                    self.is_unclear(number);
                    continue;
                };
                self.expression(inner, number, false);
                // It stands for something that is not known here.
                plain.push('$');
                plain.push_str(rest);
            }
            self.named("", &plain, number);
        }
    }

    /// What is in `${{ }}`: its texts can name files, and its names stand for a value. A
    /// condition only decides, so its names may be any.
    fn expression(&mut self, inner: &str, line: usize, is_condition: bool) {
        let mut parts = inner.split('\'');
        let mut code = String::from(parts.next().unwrap_or_default());
        while let Some(text) = parts.next() {
            self.named("", text, line);
            let Some(rest) = parts.next() else {
                return self.is_unclear(line);
            };
            code.push(' ');
            code.push_str(rest);
        }
        let is_part = |c: char| c.is_ascii_alphanumeric() || "_.-*".contains(c);
        for name in code.split(|c| !is_part(c)) {
            let is_told = name.is_empty()
                || name.starts_with(|c: char| c.is_ascii_digit())
                || ["join", "true", "false", "runner.os"].contains(&name)
                || ["github.event.", "secrets."]
                    .iter()
                    .any(|s| name.starts_with(s))
                || ["github.token", "github.sha", "github.ref", "github.actor"].contains(&name);
            if !is_told && !is_condition {
                self.is_unclear(line);
            }
        }
    }

    /// Everything in the text that is the name of a file or a folder, seen from `folder` or
    /// from the root.
    pub(crate) fn named(&mut self, folder: &str, text: &str, line: usize) {
        let ends = |c: char| c.is_whitespace() || "=,;'\"()|<>".contains(c);
        for word in text.split(ends).filter(|word| !word.contains("://")) {
            // `name:path`, but not the drive of a full path.
            for part in word.split(':').filter(|part| !part.is_empty()) {
                // The tests of the shells, and what else starts with one of these.
                if part.starts_with(['[', ']']) {
                    if !["[", "[[", "]", "]]"].contains(&part) {
                        self.is_unclear(line);
                    }
                    continue;
                }
                let has_slash = part.contains(['/', '\\']);
                // A pattern is never meant from the root, but the name of a file can be.
                let is_pattern = part.contains(['*', '?', '[']);
                let from = [folder, if is_pattern { folder } else { "" }];
                if has_slash && part.contains(['$', '~', '%']) {
                    self.is_unclear(line);
                } else if !self.finds(&from, part, line) && has_slash {
                    // What is made below `apps/` belongs there.
                    let is_of_apps = joined(folder, part).is_some_and(|p| p.starts_with("apps/"));
                    if !is_of_apps {
                        self.is_unclear(line);
                    }
                }
            }
        }
    }

    /// Something that is started or loaded, seen from `folder`: it has to be there.
    pub(crate) fn must_be_there(&mut self, folder: &str, path: &str, line: usize) {
        if path.contains(['$', '~', '%']) || !self.finds(&[folder], path, line) {
            self.is_unclear(line);
        }
    }

    fn finds(&mut self, folders: &[&str], path: &str, line: usize) -> bool {
        // With a pattern it is the folder in which the pattern starts.
        let path = match path.find(['*', '?', '[']) {
            Some(at) => path[..at]
                .rfind(['/', '\\'])
                .map_or(".", |end| &path[..end]),
            None => path,
        };
        let mut is_found = false;
        for from in folders {
            let Some(path) = joined(from, path) else {
                continue;
            };
            if path.is_empty() {
                is_found = true;
                self.direct.paths.insert((line, path));
                continue;
            }
            for path in self.paths.find(&path) {
                is_found = true;
                self.direct.paths.insert((line, path.clone()));
            }
        }
        is_found
    }
}

/// The path from the root. `None` if it leads out, or does not start in the folder.
pub(crate) fn joined(folder: &str, path: &str) -> Option<String> {
    let path = path.replace('\\', "/");
    if path.is_empty() || path.starts_with('/') || path.contains(['$', '~', ':']) {
        return None;
    }
    let mut parts: Vec<&str> = folder.split('/').filter(|part| !part.is_empty()).collect();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}
