//! Which files of the repository a workflow refers to directly: what its steps start, load or
//! name, and the folders that they run in (D-P3-34). What these load in turn is not looked
//! at; the Owner confirms that with the list of folders.
//!
//! A workflow may only have what is in `shapes.rs`. Everything else is unclear, and then
//! nothing is confirmed.
use crate::shapes::{
    is_version, Shell, ACTIONS, CONDITION, OF_JOB, OF_RUN, OF_USES, OF_WORKFLOW, ROOT, SHAPES,
    SYSTEMS, VARIABLES,
};
use crate::text::folded;
use crate::yaml::{self, Entry, Node, Text};
use std::collections::{BTreeMap, BTreeSet};

/// Everything in the repository.
pub struct Paths {
    files: BTreeSet<String>,
    folders: BTreeSet<String>,
    /// How many have this name for a system that ignores the case.
    alike: BTreeMap<String, usize>,
}

impl Paths {
    /// From the paths of all files.
    pub fn new<'a>(files: impl Iterator<Item = &'a str>) -> Self {
        let files: BTreeSet<String> = files.map(str::to_owned).collect();
        let parents = files.iter().flat_map(|file| {
            file.match_indices('/')
                .map(|(end, _)| file[..end].to_owned())
        });
        let folders: BTreeSet<String> = parents.collect();
        let mut alike = BTreeMap::new();
        for path in files.iter().chain(&folders) {
            *alike.entry(folded(path)).or_default() += 1;
        }
        Self {
            files,
            folders,
            alike,
        }
    }

    /// Just this one, and no other that some system takes for it.
    fn has(&self, among: &BTreeSet<String>, path: &str) -> bool {
        among.contains(path) && self.alike.get(&folded(path)) == Some(&1)
    }

    fn has_file(&self, path: &str) -> bool {
        self.has(&self.files, path)
    }

    fn has_any(&self, path: &str) -> bool {
        self.has_file(path) || self.has(&self.folders, path)
    }
}

/// What a workflow refers to, each with its line, from 1.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Direct {
    pub paths: BTreeSet<(usize, String)>,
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

struct Finder<'a> {
    paths: &'a Paths,
    direct: Direct,
}

/// The text of this key; `Err` if there is something else.
fn text_of<'n>(entries: &'n [Entry], key: &str) -> Result<Option<&'n str>, ()> {
    match entries.iter().find(|entry| entry.key == key) {
        None => Ok(None),
        Some(Entry {
            node: Node::Text(text),
            ..
        }) => Ok(Some(&text.text)),
        Some(_) => Err(()),
    }
}

impl Finder<'_> {
    fn is_unclear(&mut self, line: usize) {
        self.direct.unclear.insert(line);
    }

    fn refers_to(&mut self, path: &str, line: usize, is_there: bool) {
        if is_there {
            self.direct.paths.insert((line, path.to_owned()));
        } else {
            self.is_unclear(line);
        }
    }

    fn only(&mut self, entries: &[Entry], known: &[&str]) {
        for entry in entries {
            if !known.contains(&&*entry.key) {
                self.is_unclear(entry.line);
            }
        }
    }

    fn workflow(&mut self, entries: &[Entry]) {
        self.only(entries, &OF_WORKFLOW);
        let Some(Node::Map(jobs)) = entries.iter().find(|e| e.key == "jobs").map(|e| &e.node)
        else {
            return self.is_unclear(1);
        };
        for job in jobs {
            match &job.node {
                Node::Map(entries) => self.job(job.line, entries),
                _ => self.is_unclear(job.line),
            }
        }
    }

    fn job(&mut self, line: usize, entries: &[Entry]) {
        self.only(entries, &OF_JOB);
        let system = text_of(entries, "runs-on");
        let steps = entries.iter().find(|entry| entry.key == "steps");
        let (Ok(Some(system)), Some(Node::List(steps))) = (system, steps.map(|e| &e.node)) else {
            return self.is_unclear(line);
        };
        for step in steps {
            let Node::Map(entries) = step else {
                self.is_unclear(line);
                continue;
            };
            let is_run = entries.iter().any(|entry| entry.key == "run");
            self.only(entries, if is_run { &OF_RUN } else { &OF_USES });
            let line = entries.first().map_or(line, |entry| entry.line);
            if text_of(entries, "if").map_or(true, |text| text.is_some_and(|t| t != CONDITION)) {
                self.is_unclear(line);
            }
            if is_run {
                self.runs(system, line, entries);
            } else {
                self.uses(line, entries);
            }
        }
    }

    fn uses(&mut self, line: usize, entries: &[Entry]) {
        let action = text_of(entries, "uses").ok().flatten();
        let known = ACTIONS.iter().find(|(name, _)| action == Some(name));
        let with = entries.iter().find(|entry| entry.key == "with");
        let is_known = match (known, with.map(|with| &with.node)) {
            (Some(_), None) => true,
            (Some((_, Some(setting))), Some(Node::Map(with))) => with.iter().all(|entry| {
                entry.key == *setting
                    && matches!(&entry.node, Node::Text(text) if is_version(&text.text))
            }),
            _ => false,
        };
        if !is_known {
            self.is_unclear(line);
        }
    }

    fn runs(&mut self, system: &str, line: usize, entries: &[Entry]) {
        for entry in entries {
            match (&*entry.key, &entry.node) {
                ("env", Node::Map(variables)) => self.variables(variables),
                ("env", _) => self.is_unclear(entry.line),
                _ => {}
            }
        }
        let shell = text_of(entries, "shell");
        let of_it = SYSTEMS
            .iter()
            .find(|(s, name, _)| (*s, Ok(*name)) == (system, shell));
        let folder = text_of(entries, "working-directory").map(Option::unwrap_or_default);
        let run = entries.iter().find(|entry| entry.key == "run");
        let (Some((_, _, shell)), Ok(folder), Some(Node::Text(lines))) =
            (of_it, folder, run.map(|run| &run.node))
        else {
            return self.is_unclear(line);
        };
        self.lines(*shell, folder, lines);
    }

    fn lines(&mut self, shell: Shell, folder: &str, lines: &Text) {
        // Modules and settings are looked for there. The root has a rule of its own.
        if folder != ROOT {
            self.refers_to(
                folder,
                lines.line,
                self.paths.has(&self.paths.folders, folder),
            );
        }
        for (i, text) in lines.text.split('\n').enumerate() {
            let line = lines.line + i;
            if text.is_empty() {
                continue;
            }
            let found = SHAPES
                .iter()
                .filter(|shape| (shape.shell, shape.folder) == (shell, folder))
                .find_map(|shape| Some((shape, shape.files_of(text)?)));
            let Some((shape, files)) = found else {
                self.is_unclear(line);
                continue;
            };
            for file in files {
                self.refers_to(&file, line, self.paths.has_file(&file));
            }
            for path in shape.loads {
                let path = match folder {
                    ROOT => (*path).to_owned(),
                    _ => format!("{folder}/{path}"),
                };
                self.refers_to(&path, line, self.paths.has_any(&path));
            }
        }
    }

    fn variables(&mut self, variables: &[Entry]) {
        for entry in variables {
            let known = VARIABLES.iter().find(|(name, value, _)| {
                entry.key == *name && matches!(&entry.node, Node::Text(t) if t.text == *value)
            });
            match known {
                Some((_, _, Some(file))) => {
                    self.refers_to(file, entry.line, self.paths.has_file(file));
                }
                Some(_) => {}
                None => self.is_unclear(entry.line),
            }
        }
    }
}
