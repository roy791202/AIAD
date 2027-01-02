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
    pub identities: Identities,
}

/// Who is meant by the names in a grant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identities {
    /// Whoever issues it.
    pub owner: Identity,
    /// Whoever it is issued to.
    pub engine: Identity,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    /// As it is written in a grant.
    pub name: String,
    /// What counts on the platform. 0 as long as nobody has filled it in, which is only
    /// valid while every repository is off.
    pub account_id: u64,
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

pub(crate) type Checked<T> = Result<T, InvalidPolicy>;

pub(crate) fn invalid<T>(at: &str, why: &'static str) -> Checked<T> {
    let at = at.to_owned();
    Err(InvalidPolicy { at, why })
}

impl MergePolicy {
    pub fn parse(bytes: &[u8]) -> Checked<Self> {
        let file = "the file";
        if bytes.len() > MAX_BYTES {
            return invalid(file, "is too large");
        }
        let Ok(text) = std::str::from_utf8(bytes) else {
            return invalid(file, "is not UTF-8");
        };
        let Some(whole) = parsed(text) else {
            return invalid(file, "is not JSON, or has a field twice");
        };
        let fields = object(
            &whole,
            file,
            &["version", "repositories", "protected_paths", "identities"],
        )?;
        if fields["version"].as_u64() != Some(2) {
            return invalid("version", "is not known");
        }
        let repositories = each(&fields["repositories"], "repositories", repository)?;
        let protected_paths = each(&fields["protected_paths"], "protected_paths", path)?;
        if protected_paths.is_empty() {
            return invalid("protected_paths", "is empty");
        }
        // The platform makes no difference between small and capital letters.
        let names = repositories.iter().map(|r| r.name.to_ascii_lowercase());
        if names.collect::<BTreeSet<String>>().len() < repositories.len() {
            return invalid("repositories", "names one twice");
        }
        let is_all_off = repositories.iter().all(|r| r.mode == Mode::Off);
        Ok(Self {
            identities: identities(&fields["identities"], is_all_off)?,
            repositories,
            protected_paths,
        })
    }

    /// `None` for a repository that is not listed, which is as good as `Off`.
    pub fn repository(&self, name: &str) -> Option<&RepositoryPolicy> {
        self.repositories.iter().find(|r| r.name == name)
    }
}

/// The names as they are delivered.
const NOT_SET: [&str; 2] = ["owner-not-set", "engine-not-set"];

fn identities(value: &Value, may_be_open: bool) -> Checked<Identities> {
    let of = |who: &str, value: &Value| {
        let at = format!("identities.{who}");
        let fields = object(value, &at, &["name", "account_id"])?;
        let number = &fields["account_id"];
        let name = text(&fields["name"], &format!("{at}.name"))?;
        let is_open = may_be_open && number.as_u64() == Some(0);
        let account_id = if is_open {
            0
        } else {
            account(number, &format!("{at}.account_id"))?
        };
        if !is_open && NOT_SET.contains(&name.as_str()) {
            return invalid(&format!("{at}.name"), "is not filled in");
        }
        Ok(Identity { name, account_id })
    };
    let fields = object(value, "identities", &["owner", "engine"])?;
    Ok(Identities {
        owner: of("owner", &fields["owner"])?,
        engine: of("engine", &fields["engine"])?,
    })
}

fn repository(value: &Value, at: &str) -> Checked<RepositoryPolicy> {
    let names = ["name", "mode", "max_merges_per_day", "evidence_sources"];
    let fields = object(value, at, &names)?;
    let within = |name: &str| format!("{at}.{name}");
    let name = fields["name"].as_str().filter(|name| is_repository(name));
    let Some(name) = name else {
        return invalid(&within("name"), "is not the name of one repository");
    };
    let mode = match fields["mode"].as_str() {
        Some("off") => Mode::Off,
        Some("observe") => Mode::Observe,
        Some("on") => Mode::On,
        _ => return invalid(&within("mode"), "is not off, observe or on"),
    };
    let Some(max_merges_per_day) = fields["max_merges_per_day"].as_u64() else {
        return invalid(&within("max_merges_per_day"), "is not a whole number");
    };
    let at = within("evidence_sources");
    let evidence_sources = sources(&fields["evidence_sources"], &at)?;
    Ok(RepositoryPolicy {
        name: name.to_owned(),
        mode,
        max_merges_per_day,
        evidence_sources,
    })
}

fn sources(value: &Value, at: &str) -> Checked<EvidenceSources> {
    let names = [
        "ci",
        "ci_confirmation",
        "security",
        "security_confirmation",
        "acceptance",
        "review",
        "post_merge",
    ];
    let fields = object(value, at, &names)?;
    let within = |name: &str| format!("{at}.{name}");
    // The event belongs to the gate: the engine counts no other one.
    let checks = |name: &str, event: &str| {
        each(&fields[name], &within(name), |value, at| {
            check(value, at, event)
        })
    };
    let statuses = |name: &str| each(&fields[name], &within(name), status);
    let confirmation = |name: &str| {
        let mut found = statuses(name)?;
        if found.len() > 1 {
            return invalid(&within(name), "has more than one entry");
        }
        Ok(found.pop())
    };
    let acceptance = statuses("acceptance")?;
    let ci_confirmation = confirmation("ci_confirmation")?;
    let security_confirmation = confirmation("security_confirmation")?;
    // Otherwise one status could stand for another one. Several entries of `acceptance` with
    // one name are no such case: all of them have to pass.
    let name_of = |status: &RequiredStatus| status.context.to_lowercase();
    let mut used: Vec<String> = acceptance.iter().map(name_of).collect();
    let confirmations = [&ci_confirmation, &security_confirmation];
    for name in confirmations.into_iter().flatten().map(name_of) {
        if used.contains(&name) {
            return invalid(at, "has a confirmation with the name of another status");
        }
        used.push(name);
    }
    Ok(EvidenceSources {
        ci: checks("ci", "pull_request")?,
        security: checks("security", "pull_request")?,
        post_merge: checks("post_merge", "push")?,
        ci_confirmation,
        security_confirmation,
        acceptance,
        reviewers: each(&fields["review"], &within("review"), |value, at| {
            let name = "reviewer_account_id";
            let fields = object(value, at, &[name])?;
            account(&fields[name], &format!("{at}.{name}"))
        })?,
    })
}

fn status(value: &Value, at: &str) -> Checked<RequiredStatus> {
    let fields = object(value, at, &["context", "bot_account_id"])?;
    Ok(RequiredStatus {
        context: text(&fields["context"], &format!("{at}.context"))?,
        bot: account(&fields["bot_account_id"], &format!("{at}.bot_account_id"))?,
    })
}

fn check(value: &Value, at: &str, event: &str) -> Checked<RequiredCheck> {
    let fields = object(value, at, &["check", "workflow", "event"])?;
    let workflow = fields["workflow"].as_str().filter(|path| is_workflow(path));
    let Some(workflow) = workflow else {
        return invalid(&format!("{at}.workflow"), "is not the path of a workflow");
    };
    if fields["event"].as_str() != Some(event) {
        return invalid(&format!("{at}.event"), "does not belong to this gate");
    }
    Ok(RequiredCheck {
        workflow: workflow.to_owned(),
        job: text(&fields["check"], &format!("{at}.check"))?,
    })
}

/// An object with these fields and no other.
pub(crate) fn object<'a>(
    value: &'a Value,
    at: &str,
    names: &[&str],
) -> Checked<&'a Map<String, Value>> {
    let Some(fields) = value.as_object() else {
        return invalid(at, "is not an object");
    };
    if fields.len() != names.len() || !names.iter().all(|name| fields.contains_key(*name)) {
        return invalid(at, "has a field too few or one that is not known");
    }
    Ok(fields)
}

/// Every entry of a list, none of them twice.
pub(crate) fn each<T: PartialEq>(
    value: &Value,
    at: &str,
    read: impl Fn(&Value, &str) -> Checked<T>,
) -> Checked<Vec<T>> {
    let Some(entries) = value.as_array() else {
        return invalid(at, "is not a list");
    };
    let mut found = Vec::new();
    for (i, entry) in entries.iter().enumerate() {
        let at = format!("{at}[{i}]");
        let entry = read(entry, &at)?;
        if found.contains(&entry) {
            return invalid(&at, "is there twice");
        }
        found.push(entry);
    }
    Ok(found)
}

/// A name that is compared as it is, so nothing in it may be overlooked or taken for a
/// pattern.
fn text(value: &Value, at: &str) -> Checked<String> {
    let text = value.as_str().filter(|text| is_exact(text));
    text.map_or_else(
        || invalid(at, "is not a plain name"),
        |text| Ok(text.to_owned()),
    )
}

/// The number of an account. The one of an App looks the same but is another one, so the
/// field has the account in its name.
fn account(value: &Value, at: &str) -> Checked<u64> {
    let number = value.as_u64().filter(|number| *number > 0);
    number.map_or_else(|| invalid(at, "is not the number of an account"), Ok)
}

/// From the root of the repository; a folder may end with `/`.
fn path(value: &Value, at: &str) -> Checked<String> {
    let is_plain = |part: &str| !matches!(part, "" | "." | "..") && is_exact(part);
    let is_path = |path: &&str| {
        let path = path.strip_suffix('/').unwrap_or(path);
        !path.contains(['\\', ':', '?', '[']) && path.split('/').all(is_plain)
    };
    let path = value.as_str().filter(is_path);
    path.map_or_else(
        || invalid(at, "is not a path from the root"),
        |path| Ok(path.to_owned()),
    )
}

fn is_exact(text: &str) -> bool {
    is_clear_text(text) && text.trim() == text && !text.contains('*')
}

pub(crate) fn is_repository(name: &str) -> bool {
    let is_plain = |part: &str| {
        part.contains(|c: char| c != '.')
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    };
    let parts: Vec<&str> = name.split('/').collect();
    parts.len() == 2 && parts.into_iter().all(is_plain)
}

fn is_workflow(path: &str) -> bool {
    let name = path.strip_prefix(".github/workflows/").and_then(|name| {
        let ending = name.strip_suffix(".yml");
        ending.or(name.strip_suffix(".yaml"))
    });
    name.is_some_and(|name| {
        !name.is_empty() && is_exact(name) && !name.contains(['/', '\\', '?', '['])
    })
}

/// One JSON value in which no key is repeated.
pub(crate) fn parsed(json: &str) -> Option<Value> {
    let value = serde_json::from_str(json).ok()?;
    (count_colons(json) == count_keys(&value)).then_some(value)
}

/// Keys of all objects, at every depth.
fn count_keys(value: &Value) -> usize {
    match value {
        Value::Object(fields) => fields.values().map(|v| 1 + count_keys(v)).sum(),
        Value::Array(items) => items.iter().map(count_keys).sum(),
        _ => 0,
    }
}

/// Colons outside of texts, for valid JSON: one for each key that was written. A repeated
/// key is written twice and kept once, so then there are more of them than keys.
fn count_colons(json: &str) -> usize {
    let (mut colons, mut in_text, mut is_escaped) = (0, false, false);
    for byte in json.bytes() {
        match byte {
            _ if is_escaped => is_escaped = false,
            b'\\' => is_escaped = true,
            b'"' => in_text = !in_text,
            b':' if !in_text => colons += 1,
            _ => {}
        }
    }
    colons
}
