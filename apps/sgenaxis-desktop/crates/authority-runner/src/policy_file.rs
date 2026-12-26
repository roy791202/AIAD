//! What the policy file may say. Every field has to be there, once, with a value that is
//! known here; otherwise the whole file is invalid. There are no defaults.
use eluslot_authority::adapters::github::status::{EvidenceSources, RequiredCheck, RequiredStatus};
use eluslot_authority::core::contracts::is_clear_text;
use serde_json::{Map, Value};
use std::collections::BTreeSet;
use std::fmt;

/// Far more than a list of repositories needs.
pub const MAX_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergePolicy {
    pub repositories: Vec<RepositoryPolicy>,
    /// In addition to what the engine protects by itself.
    pub protected_paths: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepositoryPolicy {
    /// `owner/name`, exactly as the platform writes it.
    pub name: String,
    pub mode: Mode,
    /// 0: none at all.
    pub max_merges_per_day: u64,
    pub evidence_sources: EvidenceSources,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Off,
    /// Only records what would have been decided. Nothing is merged.
    Observe,
    On,
}

/// Where the file is wrong, and how. It does not repeat what is written there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidPolicy {
    pub at: String,
    pub why: &'static str,
}

impl fmt::Display for InvalidPolicy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.at, self.why)
    }
}

type Checked<T> = Result<T, InvalidPolicy>;

fn invalid<T>(at: &str, why: &'static str) -> Checked<T> {
    let at = at.to_owned();
    Err(InvalidPolicy { at, why })
}

impl MergePolicy {
    pub fn parse(_bytes: &[u8]) -> Checked<Self> {
        invalid("the file", "not implemented")
    }

    /// `None` for a repository that is not listed, which is as good as `Off`.
    pub fn repository(&self, name: &str) -> Option<&RepositoryPolicy> {
        self.repositories.iter().find(|r| r.name == name)
    }
}
