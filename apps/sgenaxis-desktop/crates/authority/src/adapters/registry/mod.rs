//! The grants, in a file that outlives the program and that several processes may use.
//!
//! Every registration is one line at the end and nothing is ever rewritten, so the order of
//! the lines decides: a grant is written, everything up to it is read back, and it is
//! registered only if the rules allowed it at its place. Every question reads the file anew,
//! so what one process registers counts for all others from then on.
//!
//! This needs a disk that appends a line as a whole, as a local one does; a network share may
//! not. The file alone does not show every change that was made to it from outside, so
//! whoever starts the engine has to look after it (PD-P3-DA-ASSEMBLY-01).
//!
//! What the Owner revoked is in a second file, see [`revocation`]. Where the two do not agree,
//! the revocation counts.
pub mod revocation;

use self::revocation::{RefusedBecause, Revocation, RevocationRecord, Revocations};
use crate::core::contracts::{
    is_clear_text, Action, AuthorityRequest, FieldValue, Grant, GrantMode, GrantStatus,
};
use crate::ports::{IdentityPort, PortError, RegistryPort};
use serde_json::Value;
use std::collections::hash_map::RandomState;
use std::collections::{BTreeSet, HashSet};
use std::fs::{File, OpenOptions};
use std::hash::BuildHasher;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

/// The first line. Without it the file was not made here, or lost its content.
const HEADER: &str = "{\"grants\":1}\n";

/// Only for `pr.merge`, and only for the repositories that it is told. Their names are
/// compared as they are: no other spelling of one is registered or finds a grant.
///
/// A file that is missing, or not in the form in which it is written, is an error of every
/// call, which leaves nobody with a grant. It stays as it is until a person has looked at it.
pub struct FileRegistry {
    path: PathBuf,
    identity: Arc<dyn IdentityPort + Send + Sync>,
    repositories: BTreeSet<String>,
    revocations: Revocations,
    /// The most that was ever read; the file only grows.
    seen: AtomicUsize,
}

impl FileRegistry {
    /// Makes the file, without a grant in it. For the very first start only: rejects when
    /// there is something at the path already.
    pub fn create(path: impl AsRef<Path>) -> Result<(), PortError> {
        let file = OpenOptions::new().append(true).create_new(true).open(path);
        let mut file = file.map_err(|e| match e.kind() {
            ErrorKind::AlreadyExists => rejected("there is a registry already"),
            _ => unavailable("cannot be created"),
        })?;
        write(&mut file, HEADER)
    }

    /// Never creates the file. `repositories` are the names that the policy lists, each as
    /// the platform reports it.
    pub fn open(
        path: impl Into<PathBuf>,
        identity: Arc<dyn IdentityPort + Send + Sync>,
        repositories: impl IntoIterator<Item = String>,
        revocations: Revocations,
    ) -> Result<Self, PortError> {
        let registry = Self {
            path: path.into(),
            identity,
            repositories: repositories.into_iter().collect(),
            revocations,
            seen: AtomicUsize::new(0),
        };
        registry.read()?.grants()?;
        Ok(registry)
    }

    /// Takes one version of a grant back for good, if the Owner approved just that. It does
    /// not have to be registered, and then it cannot be any more. No other version is
    /// affected. What is refused is recorded and changes nothing else; after an error that is
    /// not a rejection it is open whether the version is revoked.
    pub fn revoke_approved(&mut self, revocation: &Revocation) -> Result<(), PortError> {
        let grants = self.read()?.grants()?;
        let grant = grants
            .0
            .iter()
            .find(|g| g.grant_id == revocation.grant_id && g.version == revocation.version);
        self.revocations.submit(revocation, grant)
    }

    /// Every attempt to revoke something, in order. Only reads.
    pub fn revocations(&self) -> Result<Vec<RevocationRecord>, PortError> {
        self.revocations.all()
    }

    fn read(&self) -> Result<Log, PortError> {
        // Asked for first: another thread may read more in the meantime.
        let seen = self.seen.load(Ordering::SeqCst);
        let text = load(&self.path)?;
        self.seen.fetch_max(text.len(), Ordering::SeqCst);
        if text.len() < seen {
            return Err(unavailable("holds less than before"));
        }
        Ok(Log { text })
    }
}

impl RegistryPort for FileRegistry {
    fn grant(&self, request: &AuthorityRequest) -> Result<Option<Grant>, PortError> {
        let grants = self.read()?.grants()?;
        let latest = grants.0.into_iter().rev().find(|g| {
            g.subject == request.subject
                && g.action == request.action.as_str()
                && g.resource == request.resource
                && g.target == request.target
        });
        // Read after the grants, so that one that is revoked meanwhile is, and always: if it
        // cannot be read, nobody has a grant.
        let revoked = self.revocations.revoked()?;
        // One that is not listed any more has no grant either.
        if !self.repositories.contains(&request.resource) {
            return Ok(None);
        }
        Ok(latest.map(|grant| match revoked.contains(&key_of(&grant)) {
            true => Grant {
                status: GrantStatus::Revoked,
                ..grant
            },
            false => grant,
        }))
    }

    /// After an error that is not a rejection it is open whether the grant is registered.
    fn register_verified(&mut self, grant: Grant) -> Result<(), PortError> {
        let log = self.read()?;
        let mut grants = log.grants()?;
        check(&grant)?;
        if !self.repositories.contains(&grant.resource) {
            return Err(rejected("resource is not the name of a listed repository"));
        }
        // The Owner can revoke a version before it gets here, or after this file lost it.
        if self.revocations.revoked()?.contains(&key_of(&grant)) {
            return Err(rejected("this version is revoked"));
        }
        grants.add(grant.clone())?;
        // An identity service that cannot answer has verified nothing.
        match self.identity.verify(&grant) {
            Ok(status) if status.verified_issuer && status.verified_approval => {}
            _ => return Err(rejected("issuer or approval is not verified")),
        }
        let id = random_id();
        let after = log.text.len();
        let entry = Entry { id, after, grant };
        let line = entry.to_line();
        if Entry::from_line(&line).is_none() {
            return Err(rejected("version, time or digest is not valid"));
        }
        add(&self.path, &line)?;
        self.read()?.outcome_of(&entry.id)
    }

    /// Always refuses, and records that: it is not told who asks, and only the Owner may
    /// revoke, by [`FileRegistry::revoke_approved`]. What an approved newer version of the
    /// grant says, `revoked` included, counts at once.
    fn revoke(&mut self, grant_id: &str) -> Result<(), PortError> {
        let grants = self.read()?.grants()?;
        let grant = grants.0.iter().find(|g| g.grant_id == grant_id);
        let grant_id = grant.map(|g| g.grant_id.clone());
        let (because, why) = (
            RefusedBecause::NoProof,
            "a revocation needs proof that covers it",
        );
        Err(self.revocations.refuse(grant_id, None, because, why))
    }
}

/// What a revocation names.
fn key_of(grant: &Grant) -> (String, u64) {
    (grant.grant_id.clone(), grant.version)
}

/// What a grant has to be like by itself. The texts are fixed, at most with a field name:
/// they never repeat what the grant says.
fn check(grant: &Grant) -> Result<(), PortError> {
    let names = [
        ("grant_id", &grant.grant_id),
        ("issuer", &grant.issuer),
        ("subject", &grant.subject),
        ("action", &grant.action),
        ("resource", &grant.resource),
        ("target", &grant.target),
        ("approval_ref", &grant.approval_ref),
    ];
    for (field, text) in names {
        if !is_clear_text(text) || text.trim() != text {
            return Err(rejected(&format!("{field} is not a clear name")));
        }
        if text.contains('*') {
            return Err(rejected("wildcards are not supported"));
        }
    }
    if grant.action != Action::PrMerge.as_str() {
        return Err(rejected("only merging can be granted"));
    }
    if grant.issuer.to_lowercase() == grant.subject.to_lowercase() {
        return Err(rejected("issuer and subject are the same"));
    }
    Ok(())
}

/// In order of registration. Nothing is ever removed.
struct Grants(Vec<Grant>);

impl Grants {
    /// Registers a grant if the earlier ones allow that.
    fn add(&mut self, grant: Grant) -> Result<(), PortError> {
        // An operation key names neither the subject nor the grant, so the version has to
        // tell all grants of a target apart. The action is always the same.
        let is_same_target = |g: &Grant| g.resource == grant.resource && g.target == grant.target;
        // Otherwise the previous version would stay in force where the grant used to be.
        let mut previous = self.0.iter().filter(|g| g.grant_id == grant.grant_id);
        if previous.any(|g| g.subject != grant.subject || !is_same_target(g)) {
            return Err(rejected("a grant cannot change its scope"));
        }
        let mut related = self.0.iter().filter(|g| is_same_target(g));
        if related.any(|g| g.version >= grant.version) {
            return Err(rejected("version is not newer"));
        }
        self.0.push(grant);
        Ok(())
    }
}

struct Log {
    text: String,
}

impl Log {
    fn grants(&self) -> Result<Grants, PortError> {
        Ok(self.replay(None)?.0)
    }

    /// Whether the entry with this ID was registered. What comes behind it is not looked at:
    /// another process may still be writing there.
    fn outcome_of(&self, id: &str) -> Result<(), PortError> {
        let (_, outcome) = self.replay(Some(id))?;
        outcome.ok_or_else(|| unavailable("has lost what was written"))?
    }

    #[allow(clippy::type_complexity)]
    fn replay(
        &self,
        last_id: Option<&str>,
    ) -> Result<(Grants, Option<Result<(), PortError>>), PortError> {
        let damaged = || unavailable("holds a damaged line");
        let entries = self.text.strip_prefix(HEADER).ok_or_else(damaged)?;
        let (mut grants, mut ids) = (Grants(Vec::new()), HashSet::new());
        let mut at = HEADER.len();
        for line in entries.split_inclusive('\n') {
            let entry = Entry::from_line(line).ok_or_else(damaged)?;
            // Its writer had read more than there is before it, so something is gone.
            if entry.after > at || !ids.insert(entry.id.clone()) {
                return Err(damaged());
            }
            at += line.len();
            // One that came second has no effect.
            let outcome = grants.add(entry.grant);
            if last_id == Some(entry.id.as_str()) {
                return Ok((grants, Some(outcome)));
            }
        }
        Ok((grants, None))
    }
}

/// One line.
struct Entry {
    /// Tells the line of one call from an equal one of another.
    id: String,
    /// How long the file was when its writer decided on it.
    after: usize,
    grant: Grant,
}

impl Entry {
    /// In a fixed order: that of a `serde_json` object depends on how the library was built.
    fn to_line(&self) -> String {
        let grant = &self.grant;
        let mode = match grant.mode {
            GrantMode::A3 => "A3",
            GrantMode::A4 => "A4",
            GrantMode::A5 => "A5",
        };
        let status = match grant.status {
            GrantStatus::Draft => "draft",
            GrantStatus::Active => "active",
            GrantStatus::Revoked => "revoked",
        };
        let fields = [
            ("grant_id", Value::from(grant.grant_id.as_str())),
            ("issuer", grant.issuer.as_str().into()),
            ("subject", grant.subject.as_str().into()),
            ("action", grant.action.as_str().into()),
            ("resource", grant.resource.as_str().into()),
            ("target", grant.target.as_str().into()),
            ("approval_ref", grant.approval_ref.as_str().into()),
            ("version", grant.version.into()),
            ("mode", mode.into()),
            ("status", status.into()),
            ("valid_from", grant.valid_from.as_str().into()),
            ("expires_at", grant.expires_at.as_str().into()),
            ("loop_fingerprint", grant.loop_fingerprint.as_str().into()),
            ("policy_digest", grant.policy_digest.as_str().into()),
        ];
        let fields = fields.map(|(name, value)| format!("\"{name}\":{value}"));
        let id = Value::from(self.id.as_str());
        format!(
            "{{\"id\":{id},\"after\":{},\"grant\":{{{}}}}}\n",
            self.after,
            fields.join(",")
        )
    }

    /// Only a line exactly as [`Entry::to_line`] writes it, its end included, with a grant
    /// that could be registered. `serde_json` would silently keep the last of two equal
    /// fields; the comparison refuses that and every other field.
    fn from_line(line: &str) -> Option<Self> {
        let value: Value = serde_json::from_str(line).ok()?;
        let fields = value["grant"].as_object()?.iter();
        let fields: Vec<(String, FieldValue)> = fields
            .map(|(name, value)| {
                let value = match value {
                    Value::String(text) => FieldValue::Text(text.clone()),
                    value => value
                        .as_i64()
                        .map_or(FieldValue::Other, FieldValue::Integer),
                };
                (name.clone(), value)
            })
            .collect();
        let entry = Self {
            id: value["id"].as_str()?.to_owned(),
            after: usize::try_from(value["after"].as_u64()?).ok()?,
            grant: Grant::from_fields(&fields).ok()?,
        };
        (check(&entry.grant).is_ok() && entry.to_line() == line).then_some(entry)
    }
}

/// The standard library seeds these keys from the operating system.
fn random_id() -> String {
    let random = || RandomState::new().hash_one(0);
    format!("{:016x}{:016x}", random(), random())
}

fn load(path: &Path) -> Result<String, PortError> {
    let mut file = File::open(path).map_err(|_| unavailable("cannot be opened"))?;
    let mut text = String::new();
    file.read_to_string(&mut text)
        .map_err(|_| unavailable("cannot be read"))?;
    Ok(text)
}

fn add(path: &Path, line: &str) -> Result<(), PortError> {
    let file = OpenOptions::new().append(true).open(path);
    write(
        &mut file.map_err(|_| unavailable("cannot be opened"))?,
        line,
    )
}

fn write(file: &mut File, line: &str) -> Result<(), PortError> {
    let written = file.write_all(line.as_bytes());
    written
        .and_then(|()| file.sync_data())
        .map_err(|_| unavailable("may not have been written"))
}

fn unavailable(what: &str) -> PortError {
    PortError::Unavailable(format!("registry {what}"))
}

fn rejected(reason: &str) -> PortError {
    PortError::Rejected(reason.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grant(version: u64) -> Grant {
        Grant {
            grant_id: "G1".into(),
            issuer: "owner".into(),
            subject: "agent-x".into(),
            action: "pr.merge".into(),
            resource: "example/repo".into(),
            target: "develop".into(),
            approval_ref: "approval-1".into(),
            version,
            mode: GrantMode::A4,
            status: GrantStatus::Active,
            valid_from: "2026-12-01T00:00:00Z".into(),
            expires_at: "2026-12-31T00:00:00Z".into(),
            loop_fingerprint: "b".repeat(64),
            policy_digest: "a".repeat(64),
        }
    }

    fn line(id: &str, after: usize, version: u64) -> String {
        let (id, grant) = (id.to_owned(), grant(version));
        Entry { id, after, grant }.to_line()
    }

    /// The disk said that the line is written, but it is not there afterwards.
    #[test]
    fn s_p3_05_6_own_line_not_found_is_no_success() {
        let log = Log {
            text: format!("{HEADER}{}", line("a", HEADER.len(), 1)),
        };
        assert_eq!(log.outcome_of("a"), Ok(()));
        let lost = Err(unavailable("has lost what was written"));
        assert_eq!(log.outcome_of("b"), lost);
    }

    /// Two processes found the version free, and both wrote. Which one looks first, and
    /// whether another one is still writing, makes no difference.
    #[test]
    fn s_p3_05_6_first_line_wins() {
        let first = format!("{HEADER}{}", line("a", HEADER.len(), 1));
        let both = format!("{first}{}", line("b", HEADER.len(), 1));
        let writing = format!("{both}{{\"id\":");
        for text in [&first, &both, &writing] {
            let log = Log { text: text.clone() };
            assert_eq!(log.outcome_of("a"), Ok(()));
        }
        let second = Log { text: both }.outcome_of("b");
        assert!(matches!(second, Err(PortError::Rejected(_))));
        assert!(Log { text: writing }.grants().is_err());
    }
}
