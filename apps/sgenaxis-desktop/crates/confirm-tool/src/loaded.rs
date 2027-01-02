//! What lies in the root of the repository. Programs look there for settings, modules and
//! other programs without being told to, and nobody can list all that they look for. The list
//! of folders cannot hold single files either. So everything there has to be as in `main`,
//! apart from a few names of which it is known that they are only read.
use crate::folders::is_within;
use crate::platform::Tree;
use std::collections::{BTreeMap, BTreeSet};

/// Only text, for people. No program looks for these names; a check that reads the first one
/// compares what it says. Written just like this, and plain files.
const TEXTS: [&str; 2] = ["CHANGELOG.md", "PYSIDE_CPP_ARCHITECTURE.md"];

/// What the gates are about, and the documents. They may be new as well.
const CHECKED: [&str; 2] = ["apps", "docs"];

/// Folders with documents, pictures and samples, if `main` has them. What is in any other one
/// counts, unless it is in the list of folders: another rule looks at those.
const DATA: [&str; 7] = [
    ".clinerules",
    ".github",
    ".windsurf",
    "AI_INSTRUCTIONS",
    "fixtures",
    "icon",
    "reports",
];

pub(crate) struct Loaded<'l> {
    /// The folders in the root of `main`.
    known: BTreeSet<&'l str>,
    listed: &'l [&'l str],
}

impl<'l> Loaded<'l> {
    pub(crate) fn of(main: &'l Tree, listed: &'l [&'l str]) -> Self {
        let in_the_root = main.folders.iter().filter(|folder| !folder.contains('/'));
        Self {
            known: in_the_root.map(|folder| &**folder).collect(),
            listed,
        }
    }

    pub(crate) fn has(&self, path: &str) -> bool {
        if is_within(path, self.listed) {
            return false;
        }
        match path.split_once('/') {
            None => !TEXTS.contains(&path),
            Some((first, _)) if CHECKED.contains(&first) => false,
            Some((first, _)) if !self.known.contains(first) => true,
            Some((first, _)) => !DATA.contains(&first),
        }
    }

    /// All of them that are there, and the texts if they are something else than a file.
    pub(crate) fn all_of(&self, tree: &Tree) -> BTreeMap<String, (String, String)> {
        let files = tree.files.iter().filter(|(path, (mode, _))| {
            self.has(path) || (mode != "100644" && !path.contains('/'))
        });
        files.map(|(p, c)| (p.clone(), c.clone())).collect()
    }
}
