//! Which versions of grants the Owner revoked, in a file of its own, and which attempts to
//! revoke one were refused.
//!
//! Every attempt is one line at the end and nothing is ever rewritten, so what is revoked
//! stays so. Every question reads the file anew. It needs the same kind of disk as the
//! registry, and like there, whole lines that went missing at the end are only noticed by
//! whoever has read them before.
use super::{add, load, random_id, rejected, unavailable, write};
use crate::core::contracts::{is_clear_text, utc_instant, FieldValue, Grant};
use crate::ports::PortError;
use serde_json::Value;
use std::collections::HashSet;
use std::fs::OpenOptions;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

/// The first line. Without it the file was not made here, or lost its content.
const HEADER: &str = "{\"revocations\":1}\n";

/// Takes one version of a grant back. It counts from when it is recorded, whatever time it
/// names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Revocation {
    pub grant_id: String,
    pub version: u64,
    pub reason: String,
    /// RFC 3339, UTC.
    pub revoked_at: String,
    /// Where the Owner approved all of the above.
    pub approval_ref: String,
}

/// Why an attempt changed nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefusedBecause {
    /// It came without any.
    NoProof,
    /// The Owner did not approve it, or approved something else.
    NotApproved,
    /// It could not be found out whether the Owner approved it.
    NotKnown,
    /// No such version is registered, and the Owner did not approve that it is revoked, or
    /// it could never be registered.
    NoSuchGrant,
    /// Another field is not in its form.
    NotValid,
}

const REASONS: [(RefusedBecause, &str); 5] = [
    (RefusedBecause::NoProof, "no_proof"),
    (RefusedBecause::NotApproved, "not_approved"),
    (RefusedBecause::NotKnown, "not_known"),
    (RefusedBecause::NoSuchGrant, "no_such_grant"),
    (RefusedBecause::NotValid, "not_valid"),
];

/// One line of the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RevocationRecord {
    Revoked(Revocation),
    /// Nobody vouches for what was asked for, so only what the registry knows is kept: the ID
    /// of a registered grant, and a version of it.
    Refused {
        grant_id: Option<String>,
        version: Option<u64>,
        because: RefusedBecause,
    },
}

/// Finds out what the Owner approved with a reference: the fields of the file, or `None` if
/// there is no such approval. The grant is the one that is to be revoked, if it is registered.
pub type ApprovedFields = dyn Fn(&str, Option<&Grant>) -> Result<Option<Vec<(String, FieldValue)>>, PortError>
    + Send
    + Sync;

/// A file that is missing, or not in the form in which it is written, is an error of every
/// call of the registry, which leaves nobody with a grant.
pub struct Revocations {
    path: PathBuf,
    approved: Arc<ApprovedFields>,
    /// The most that was ever read; the file only grows.
    seen: AtomicUsize,
}

impl Revocations {
    /// Makes the file, with nothing revoked. For the very first start only: rejects when
    /// there is something at the path already.
    pub fn create(path: impl AsRef<Path>) -> Result<(), PortError> {
        let file = OpenOptions::new().append(true).create_new(true).open(path);
        let mut file = file.map_err(|e| match e.kind() {
            ErrorKind::AlreadyExists => rejected("there are revocations already"),
            _ => unavailable("revocations cannot be created"),
        })?;
        write(&mut file, HEADER)
    }

    /// Never creates the file.
    pub fn open(
        path: impl Into<PathBuf>,
        approved: Arc<ApprovedFields>,
    ) -> Result<Self, PortError> {
        let revocations = Self {
            path: path.into(),
            approved,
            seen: AtomicUsize::new(0),
        };
        revocations.all()?;
        Ok(revocations)
    }

    /// Everything that is on record, in order.
    pub(super) fn all(&self) -> Result<Vec<RevocationRecord>, PortError> {
        Ok(replay(&self.read()?, None)?.0)
    }

    /// The ID and the version of each grant that does not count any more.
    pub(super) fn revoked(&self) -> Result<HashSet<(String, u64)>, PortError> {
        let of = |record| match record {
            RevocationRecord::Revoked(it) => Some((it.grant_id, it.version)),
            RevocationRecord::Refused { .. } => None,
        };
        Ok(self.all()?.into_iter().filter_map(of).collect())
    }

    /// `grant` is the registered one that the revocation names, if there is one.
    pub(super) fn submit(
        &self,
        revocation: &Revocation,
        grant: Option<&Grant>,
    ) -> Result<(), PortError> {
        let (because, why) = match check(revocation) {
            Err(refusal) => refusal,
            Ok(()) => match (self.approved)(&revocation.approval_ref, grant) {
                // Registered or not: then it never will be.
                Ok(Some(fields)) if is_covered(revocation, &fields) => {
                    let record = RevocationRecord::Revoked(revocation.clone());
                    // Asked for again, after an answer that was lost.
                    if self.all()?.contains(&record) {
                        return Ok(());
                    }
                    return self.append(record);
                }
                Ok(_) if grant.is_none() => (
                    RefusedBecause::NoSuchGrant,
                    "this version is not registered, and its revocation is not approved",
                ),
                Ok(_) => (
                    RefusedBecause::NotApproved,
                    "the revocation is not approved as it is",
                ),
                Err(_) => (
                    RefusedBecause::NotKnown,
                    "it is not known whether the revocation is approved",
                ),
            },
        };
        let version = grant.map(|grant| grant.version);
        let grant_id = grant.map(|grant| grant.grant_id.clone());
        Err(self.refuse(grant_id, version, because, why))
    }

    /// The error to answer with: why it is refused, or that this could not be recorded.
    pub(super) fn refuse(
        &self,
        grant_id: Option<String>,
        version: Option<u64>,
        because: RefusedBecause,
        why: &str,
    ) -> PortError {
        let record = RevocationRecord::Refused {
            grant_id,
            version,
            because,
        };
        match self.append(record) {
            Ok(()) => rejected(why),
            Err(error) => error,
        }
    }

    fn read(&self) -> Result<String, PortError> {
        // Asked for first: another thread may read more in the meantime.
        let seen = self.seen.load(Ordering::SeqCst);
        let text = load(&self.path).map_err(|_| unavailable("revocations cannot be read"))?;
        self.seen.fetch_max(text.len(), Ordering::SeqCst);
        if text.len() < seen {
            return Err(unavailable("revocations are fewer than before"));
        }
        Ok(text)
    }

    /// After an error it is open whether the line was written.
    fn append(&self, record: RevocationRecord) -> Result<(), PortError> {
        let text = self.read()?;
        // Nothing is written behind a damaged line.
        replay(&text, None)?;
        let entry = Entry {
            id: random_id(),
            after: text.len(),
            record,
        };
        add(&self.path, &entry.to_line())?;
        outcome_of(&self.read()?, &entry.id)
    }
}

/// Whether the line with this ID is there after it was written.
fn outcome_of(text: &str, id: &str) -> Result<(), PortError> {
    match replay(text, Some(id))? {
        (_, true) => Ok(()),
        _ => Err(unavailable("revocations have lost what was written")),
    }
}

/// What a revocation has to be like by itself. The texts never repeat what it says.
fn check(revocation: &Revocation) -> Result<(), (RefusedBecause, &'static str)> {
    let is_clear = |text: &str| is_clear_text(text) && text.trim() == text;
    let grant_id = &revocation.grant_id;
    let could_be_registered = is_clear(grant_id)
        && !grant_id.contains('*')
        && (1..=i64::MAX as u64).contains(&revocation.version);
    let not_valid = |why| Err((RefusedBecause::NotValid, why));
    if !could_be_registered {
        let why = "ID and version are none that could be a grant";
        Err((RefusedBecause::NoSuchGrant, why))
    } else if !is_clear(&revocation.reason) {
        not_valid("the reason is not one line of visible text, without blanks around it")
    } else if utc_instant(&revocation.revoked_at).is_none() {
        not_valid("the time of the revocation is not in RFC 3339 and UTC")
    } else if !is_clear(&revocation.approval_ref) {
        not_valid("the reference to the approval is not valid")
    } else {
        Ok(())
    }
}

/// Whether the approved file says just this: each field once, and nothing else.
fn is_covered(revocation: &Revocation, approved: &[(String, FieldValue)]) -> bool {
    let text = |text: &str| FieldValue::Text(text.to_owned());
    let expected = [
        ("grant_id", text(&revocation.grant_id)),
        (
            "version",
            i64::try_from(revocation.version).map_or(FieldValue::Other, FieldValue::Integer),
        ),
        ("reason", text(&revocation.reason)),
        ("revoked_at", text(&revocation.revoked_at)),
    ];
    approved.len() == expected.len()
        && expected.iter().all(|(name, value)| {
            let found = approved.iter().find(|(n, _)| n == name);
            found.is_some_and(|(_, found)| found == value)
        })
}

/// All records, or those up to the one with this ID and whether it is there. What comes
/// behind that one is not looked at: another process may still be writing there.
fn replay(text: &str, last_id: Option<&str>) -> Result<(Vec<RevocationRecord>, bool), PortError> {
    let damaged = || unavailable("revocations hold a damaged line");
    let entries = text.strip_prefix(HEADER).ok_or_else(damaged)?;
    let (mut records, mut ids) = (Vec::new(), HashSet::new());
    let mut at = HEADER.len();
    for line in entries.split_inclusive('\n') {
        let entry = Entry::from_line(line).ok_or_else(damaged)?;
        // Its writer had read more than there is before it, so something is gone.
        if entry.after > at || !ids.insert(entry.id.clone()) {
            return Err(damaged());
        }
        at += line.len();
        records.push(entry.record);
        if last_id == Some(entry.id.as_str()) {
            return Ok((records, true));
        }
    }
    Ok((records, false))
}

struct Entry {
    /// Tells the line of one call from an equal one of another.
    id: String,
    /// How long the file was when its writer decided on it.
    after: usize,
    record: RevocationRecord,
}

impl Entry {
    /// In a fixed order: that of a `serde_json` object depends on how the library was built.
    fn to_line(&self) -> String {
        let text = |text: &str| Value::from(text);
        let (kind, fields) = match &self.record {
            RevocationRecord::Revoked(it) => (
                "revoked",
                vec![
                    ("grant_id", text(&it.grant_id)),
                    ("version", it.version.into()),
                    ("reason", text(&it.reason)),
                    ("revoked_at", text(&it.revoked_at)),
                    ("approval_ref", text(&it.approval_ref)),
                ],
            ),
            RevocationRecord::Refused {
                grant_id,
                version,
                because,
            } => {
                let name = REASONS.iter().find(|(reason, _)| reason == because);
                (
                    "refused",
                    vec![
                        ("grant_id", grant_id.as_deref().into()),
                        ("version", (*version).into()),
                        ("because", name.map(|(_, name)| *name).into()),
                    ],
                )
            }
        };
        let fields: Vec<String> = fields
            .iter()
            .map(|(name, value)| format!("\"{name}\":{value}"))
            .collect();
        let (id, fields) = (text(&self.id), fields.join(","));
        format!(
            "{{\"id\":{id},\"after\":{},\"{kind}\":{{{fields}}}}}\n",
            self.after
        )
    }

    /// Only a line exactly as [`Entry::to_line`] writes it, its end included. `serde_json`
    /// would silently keep the last of two equal fields; the comparison refuses that and
    /// every other field.
    fn from_line(line: &str) -> Option<Self> {
        let value: Value = serde_json::from_str(line).ok()?;
        let text = |value: &Value| value.as_str().map(str::to_owned);
        let (revoked, refused) = (&value["revoked"], &value["refused"]);
        let record = if revoked.is_object() {
            let revocation = Revocation {
                grant_id: text(&revoked["grant_id"])?,
                version: revoked["version"].as_u64()?,
                reason: text(&revoked["reason"])?,
                revoked_at: text(&revoked["revoked_at"])?,
                approval_ref: text(&revoked["approval_ref"])?,
            };
            RevocationRecord::Revoked(Some(revocation).filter(|it| check(it).is_ok())?)
        } else {
            let mut reasons = REASONS.iter();
            RevocationRecord::Refused {
                grant_id: text(&refused["grant_id"]),
                version: refused["version"].as_u64(),
                because: reasons.find(|(_, name)| refused["because"] == *name)?.0,
            }
        };
        let entry = Self {
            id: text(&value["id"])?,
            after: usize::try_from(value["after"].as_u64()?).ok()?,
            record,
        };
        (entry.to_line() == line).then_some(entry)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(id: &str, after: usize) -> String {
        let record = RevocationRecord::Refused {
            grant_id: None,
            version: None,
            because: RefusedBecause::NoProof,
        };
        let id = id.to_owned();
        Entry { id, after, record }.to_line()
    }

    /// The disk said that the line is written, but it is not there afterwards.
    #[test]
    fn s_p3_05_8_own_line_not_found_is_no_success() {
        let text = format!("{HEADER}{}", line("a", HEADER.len()));
        assert_eq!(outcome_of(&text, "a"), Ok(()));
        let lost = Err(unavailable("revocations have lost what was written"));
        for other in [HEADER, &text] {
            assert_eq!(outcome_of(other, "b"), lost);
        }
        // Someone else is still writing behind it.
        assert_eq!(outcome_of(&format!("{text}{{\"id"), "a"), Ok(()));
        assert!(outcome_of(&format!("{text}{{\"id"), "b").is_err());
        assert!(outcome_of("", "a").is_err());
    }
}
