//! Reads for the adapters that look at who is who: one address, or a whole list.
use super::cmd::{is_allowed, read};
use super::text::{is_each_once, parsed};
use crate::adapters::seam::{CommandRunner, Secret, SecretSource};
use serde_json::Value;

const PAGE: usize = 100;
/// Nobody goes through more than this; a longer list counts as not read.
const MOST_PAGES: usize = 10;

pub(super) struct Reader<'a> {
    runner: &'a dyn CommandRunner,
    secret: Secret,
}

impl<'a> Reader<'a> {
    /// `None` without a credential.
    pub(super) fn new(runner: &'a dyn CommandRunner, secrets: &dyn SecretSource) -> Option<Self> {
        let secret = secrets.secret().ok()?;
        Some(Self { runner, secret })
    }

    /// `None` whatever went wrong: what the program printed is not to be repeated anywhere.
    pub(super) fn get(&self, path: &str) -> Option<Value> {
        let (program, args) = ("gh", read(path));
        if !is_allowed(program, &args) {
            return None;
        }
        let output = self.runner.run(program, &args, Some(&self.secret)).ok()?;
        let is_answer = output.exit_code == Some(0);
        is_answer.then(|| parsed(&output.stdout)).flatten()
    }

    /// Every page of a list, which ends with one that is not full. `None` unless each entry
    /// has a number of its own.
    pub(super) fn get_list(&self, path: &str) -> Option<Vec<Value>> {
        let mut all = Vec::new();
        for page in 1..=MOST_PAGES {
            let answer = self.get(&format!("{path}?per_page={PAGE}&page={page}"))?;
            let Value::Array(entries) = answer else {
                return None;
            };
            let is_last = entries.len() < PAGE;
            all.extend(entries);
            if is_last {
                return is_each_once(&all).then_some(all);
            }
        }
        None
    }
}
