//! The folders that the Owner approved for each repository: whatever a workflow refers to
//! has to be in one of them. The list is built in.
use crate::text::{folded, is_plain_path, is_repository, parsed};
use serde_json::Value;
use std::collections::BTreeSet;

pub const BUILT_IN: &[u8] = include_bytes!("../settings/workflow_sources.json");

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folders(Vec<(String, Vec<String>)>);

impl Folders {
    /// There are no defaults: with any mistake in it there is no list at all.
    pub fn parse(bytes: &[u8]) -> Result<Self, &'static str> {
        std::str::from_utf8(bytes)
            .ok()
            .and_then(parsed)
            .and_then(|file| listed(&file))
            .map(Self)
            .ok_or("the list of folders has a mistake in it")
    }

    /// `None` for a repository that is not listed.
    pub fn of(&self, repository: &str) -> Option<&[String]> {
        let mut entries = self.0.iter();
        entries
            .find(|(name, _)| name == repository)
            .map(|(_, folders)| &**folders)
    }
}

fn listed(file: &Value) -> Option<Vec<(String, Vec<String>)>> {
    let fields = file.as_object().filter(|fields| fields.len() == 2)?;
    if fields.get("version")?.as_u64()? != 1 {
        return None;
    }
    let entries = fields.get("repositories")?.as_array()?.iter().map(|entry| {
        let fields = entry.as_object().filter(|fields| fields.len() == 2)?;
        let name = fields.get("name")?.as_str().filter(|n| is_repository(n))?;
        let folders = fields.get("folders")?.as_array()?.iter();
        // Plain: no pattern, no way up, and never the repository as a whole.
        let folders = folders.map(|f| Some(f.as_str().filter(|f| is_plain_path(f))?.to_owned()));
        let folders: Vec<String> = folders.collect::<Option<_>>()?;
        let is_once = is_each_once(folders.iter());
        (is_once && !folders.is_empty()).then(|| (name.to_owned(), folders))
    });
    let entries: Vec<_> = entries.collect::<Option<_>>()?;
    is_each_once(entries.iter().map(|(name, _)| name)).then_some(entries)
}

/// The case makes no difference.
fn is_each_once<'a>(mut names: impl Iterator<Item = &'a String>) -> bool {
    let mut seen = BTreeSet::new();
    names.all(|name| seen.insert(folded(name)))
}

/// Whether the path is one of the folders or in one of them, however it is written.
pub(crate) fn is_within<S: AsRef<str>>(path: &str, folders: &[S]) -> bool {
    let path = folded(path);
    folders.iter().any(|folder| {
        let rest = path.strip_prefix(&folded(folder.as_ref()));
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    })
}
