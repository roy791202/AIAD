//! Puts the engine together from what is real, or not at all.
//!
//! [`start`] is the only way to get an [`Assembly`], and it takes no part from outside: there
//! is no place where a fake or something that is only in memory could be handed in. It checks
//! what the plan asks for before every start, and the first condition that is not met ends it.
//! Up to then, nothing but reads is asked of the platform, and none at all before this
//! program is the only one and has its files and its credential.
//!
//! The records are not compared with each other yet, neither here nor before a merge. That,
//! and making the files for the very first start, is up to PD-P3-DA-ASSEMBLY-03; until then
//! [`check_comparison`] lets nothing start with a repository that is on.
use crate::alone::Alone;
use crate::clock::SystemClock;
use crate::comparison::rejections;
use crate::fingerprint;
use crate::gh_runner::{GhRunner, GH, LIMITS};
use crate::local_stop::LocalStop;
use crate::notice::{notify, State};
use crate::own_file::{has_one_name, is_plain_file};
use crate::policy::{digest, RunningPolicy, RunningProgram};
use crate::policy_file::{MergePolicy, Mode, RepositoryPolicy};
use crate::record_files::{RecordFile, RecordFiles, RecordPaths};
use crate::request_log::RequestLog;
use crate::trusted_file::{TrustedFile, REPOSITORY};
use eluslot_authority::adapters::audit_file::FileAuditStore;
use eluslot_authority::adapters::github::certification::{Actor, GitHubCertification};
use eluslot_authority::adapters::github::identity::{GitHubIdentity, Owner};
use eluslot_authority::adapters::github::merge::GitHubMergeExecutor;
use eluslot_authority::adapters::github::status::{EvidenceSources, GitHubStatus};
use eluslot_authority::adapters::github::token::check_credential;
use eluslot_authority::adapters::idempotency_file::FileIdempotencyStore;
use eluslot_authority::adapters::registry::revocation::Revocations;
use eluslot_authority::adapters::registry::FileRegistry;
use eluslot_authority::adapters::seam::{CommandRunner, SecretSource};
use eluslot_authority::adapters::secrets::EnvSecretSource;
use eluslot_authority::app::evaluate::EvaluatePorts;
use eluslot_authority::app::execute::ExecutePorts;
use eluslot_authority::core::contracts::{
    AuthorityRequest, ExecutorOutcome, Grant, OperationKey, PolicyStatus, Rationale, Refusal,
};
use eluslot_authority::ports::{PolicyPort, PortError};
use std::fmt;
use std::fs;
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::Arc;

/// The condition that is not met.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Check {
    /// Every part is there, and a real one.
    Parts,
    /// The folder, and the files in it.
    Files,
    /// No other one is running.
    Alone,
    Credential,
    /// The policy file can be read and is valid.
    Policy,
    Identities,
    Evidence,
    /// The records are compared with each other.
    Records,
}

/// Why nothing was started. Returned from `main`, it makes the program end as failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotStarted {
    pub check: Check,
    /// A file, a repository or a place in the policy file; may be empty.
    pub about: String,
    /// A fixed text.
    pub why: &'static str,
}

impl fmt::Display for NotStarted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "not started ({:?}): ", self.check)?;
        if !self.about.is_empty() {
            write!(f, "{}: ", self.about)?;
        }
        f.write_str(self.why)
    }
}

impl std::error::Error for NotStarted {}

fn not<T>(check: Check, about: &str, why: &'static str) -> Result<T, NotStarted> {
    let about = about.to_owned();
    Err(NotStarted { check, about, why })
}

/// Which of the two is used. Neither stands in for the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Credential {
    Test,
    Production,
}

/// Where everything is, all in the one folder that the Owner names: so whoever uses these
/// records also meets the lock that belongs to them.
///
/// The name of the folder is followed once. From then on only the real folder is used, so a
/// link on the way that is changed later leads nothing of this elsewhere.
#[derive(Debug, Clone)]
pub struct Places {
    folder: PathBuf,
    pub records: RecordPaths,
    /// Stops all merging while there is something of this name.
    pub stop: PathBuf,
    /// What the Owner has to look at.
    notices: PathBuf,
    /// In which `gh` is run.
    work: PathBuf,
    lock: PathBuf,
}

impl Places {
    pub fn in_folder(folder: impl AsRef<Path>) -> Result<Self, NotStarted> {
        let folder = folder.as_ref();
        let of_folder = |why| not(Check::Files, "the folder", why);
        if !folder.is_absolute() {
            return of_folder("is not named by its full path");
        }
        if !folder.is_dir() {
            return of_folder("is not there");
        }
        if !is_on_its_disk(folder) {
            return of_folder("is not on the local disk that its path names");
        }
        let Some(folder) = real_path(folder) else {
            return of_folder("has a name that cannot be used");
        };
        Ok(Self {
            records: RecordPaths {
                requests: folder.join("requests.jsonl"),
                operations: folder.join("operations.jsonl"),
                audit: folder.join("audit.jsonl"),
                grants: folder.join("grants.jsonl"),
                revocations: folder.join("revocations.jsonl"),
                settlements: folder.join("settlements.jsonl"),
            },
            stop: folder.join("STOP"),
            notices: folder.join("notices.jsonl"),
            work: folder.join("work"),
            lock: folder.join("running.lock"),
            folder,
        })
    }

    /// Everything that has to be there before, without making any of it. Also before every
    /// merge: it is still the same folder, and nobody can get at the records past the lock.
    fn check(&self) -> Result<(), NotStarted> {
        if real_path(&self.folder).as_ref() != Some(&self.folder) {
            return not(Check::Files, "the folder", "is not the one of before");
        }
        let records = &self.records;
        for (file, path) in [
            (RecordFile::Requests, &records.requests),
            (RecordFile::Operations, &records.operations),
            (RecordFile::Audit, &records.audit),
            (RecordFile::Grants, &records.grants),
            (RecordFile::Revocations, &records.revocations),
            (RecordFile::Settlements, &records.settlements),
        ] {
            let why = if !is_plain_file(path) {
                "is missing, or no file"
            } else if !has_one_name(path) {
                "has another name as well"
            } else {
                continue;
            };
            return not(Check::Files, &format!("{file:?}"), why);
        }
        Ok(())
    }

    /// Makes the folder for `gh` if it is not there, and removes what earlier programs left
    /// in it when they were cut off. Only for the one that is alone: another one may be using
    /// what is in there.
    fn tidy(&self, _: &Alone) -> Result<(), NotStarted> {
        let unusable = || not(Check::Files, "the folder for gh", "cannot be used");
        let is_folder = || fs::symlink_metadata(&self.work).is_ok_and(|found| found.is_dir());
        if !is_folder() && (fs::create_dir(&self.work).is_err() || !is_folder()) {
            return unusable();
        }
        let Ok(entries) = fs::read_dir(&self.work) else {
            return unusable();
        };
        for entry in entries.flatten() {
            let is_folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
            if is_folder && entry.file_name().to_str().is_some_and(is_left_over) {
                // One that cannot be removed is in nobody's way.
                let _ = fs::remove_dir_all(entry.path());
            }
        }
        Ok(())
    }
}

/// `gh-<process>-<number>`, as `gh_runner` names them.
fn is_left_over(name: &str) -> bool {
    let is_number = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    let numbers = name.strip_prefix("gh-").and_then(|n| n.split_once('-'));
    numbers.is_some_and(|(program, number)| is_number(program) && is_number(number))
}

/// Whether the path begins with the letter of a disk, and still does when every link on the
/// way is followed. A share on the network has no letter then.
pub(crate) fn is_on_its_disk(folder: &Path) -> bool {
    let disk = |path: &Path| match path.components().next() {
        Some(Component::Prefix(prefix)) => match prefix.kind() {
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
                Some(letter.to_ascii_uppercase())
            }
            _ => None,
        },
        _ => None,
    };
    let found = fs::canonicalize(folder).ok();
    disk(folder).is_some() && found.and_then(|found| disk(&found)) == disk(folder)
}

/// The folder without any link on the way, written as `gh` takes it too.
pub(crate) fn real_path(folder: &Path) -> Option<PathBuf> {
    let found = fs::canonicalize(folder).ok()?;
    let mut parts = found.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return None;
    };
    let Prefix::VerbatimDisk(letter) = prefix.kind() else {
        return None;
    };
    let plain = PathBuf::from(format!("{}:", char::from(letter))).join(parts.as_path());
    // Some names mean something else when they are written like this.
    (fs::canonicalize(&plain).ok()? == found).then_some(plain)
}

type Runner = Arc<dyn CommandRunner + Send + Sync>;
type Secrets = Arc<dyn SecretSource + Send + Sync>;

/// What reaches out of this program. Only [`start`] makes one; the tests, which are not part
/// of the program, put recorded answers in its place.
pub(crate) struct Outside {
    pub(crate) runner: Runner,
    pub(crate) secrets: Secrets,
    /// The one that is not used. It only has to be another one.
    pub(crate) other_secrets: Secrets,
}

impl Outside {
    fn real(places: &Places, credential: Credential) -> Result<Self, NotStarted> {
        let test: Secrets = Arc::new(EnvSecretSource::for_test());
        let production: Secrets = Arc::new(EnvSecretSource::for_production());
        let (secrets, other_secrets) = match credential {
            Credential::Test => (test, production),
            Credential::Production => (production, test),
        };
        Ok(Self {
            runner: Arc::new(gh(Path::new(GH), &places.work)?),
            secrets,
            other_secrets,
        })
    }
}

pub(crate) fn gh(program: &Path, work: &Path) -> Result<GhRunner, NotStarted> {
    let missing = || not(Check::Parts, "gh", "is not where it is installed");
    if !program.is_file() {
        return missing();
    }
    GhRunner::new(program, work, LIMITS).or_else(|_| missing())
}

/// The files that are written while the program runs, opened in this one place. Whatever is
/// written goes through one of these.
pub(crate) struct Stores {
    requests: RequestLog<'static>,
    operations: FileIdempotencyStore,
    audit: FileAuditStore,
    pub(crate) registry: FileRegistry,
}

pub(crate) static CLOCK: SystemClock = SystemClock;

impl Stores {
    /// Only what is there already, which `Places::check` has looked at.
    fn open(
        paths: &RecordPaths,
        identity: &Arc<GitHubIdentity>,
        repositories: &[RepositoryPolicy],
    ) -> Result<Self, PortError> {
        let approved = identity.clone();
        let approved = move |reference: &str, grant: Option<&Grant>| {
            approved.approved_revocation(reference, grant)
        };
        let revocations = Revocations::open(&paths.revocations, Arc::new(approved))?;
        let names = repositories.iter().map(|r| r.name.clone());
        Ok(Self {
            requests: RequestLog::open(&paths.requests, &CLOCK)?,
            operations: FileIdempotencyStore::open(&paths.operations)?,
            audit: FileAuditStore::open(&paths.audit)?,
            registry: FileRegistry::open(&paths.grants, identity.clone(), names, revocations)?,
        })
    }
}

/// The engine as it runs, the only one there is with these records.
pub struct Assembly {
    places: Places,
    runner: Runner,
    secrets: Secrets,
    /// From one read, at the start. The registry has its repositories from the same one.
    policy: MergePolicy,
    policy_digest: String,
    identity: Arc<GitHubIdentity>,
    records: RecordFiles,
    pub(crate) stores: Stores,
    /// The last one to go.
    _alone: Alone,
}

impl fmt::Debug for Assembly {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Assembly(..)")
    }
}

/// `folder` is where the records are. Whoever gets an error has to end its program with it.
pub fn start(folder: &Path, credential: Credential) -> Result<Assembly, NotStarted> {
    let places = Places::in_folder(folder)?;
    let outside = Outside::real(&places, credential)?;
    start_with(places, outside)
}

pub(crate) fn start_with(places: Places, outside: Outside) -> Result<Assembly, NotStarted> {
    put_together(places, outside, check_comparison)
}

/// `compared` is [`check_comparison`]. Only the tests give another one, for what is behind it.
pub(crate) fn put_together(
    places: Places,
    outside: Outside,
    compared: fn(&MergePolicy) -> Result<(), NotStarted>,
) -> Result<Assembly, NotStarted> {
    let alone = Alone::with(&places.lock).or_else(|why| not(Check::Alone, "", why))?;
    // Only now: as long as the lock is open, the folder cannot be exchanged any more.
    places.check()?;
    places.tidy(&alone)?;
    if fingerprint::of_this_build().is_err() {
        let why = "it is not known which version this is";
        return not(Check::Parts, "the program", why);
    }
    check_secrets(&outside)?;

    let Outside {
        runner, secrets, ..
    } = outside;
    let Ok(bytes) = TrustedFile::new(&*runner, &*secrets).read() else {
        return not(Check::Policy, "the policy file", "cannot be read");
    };
    let policy = MergePolicy::parse(&bytes).or_else(|e| not(Check::Policy, &e.at, e.why))?;
    check_identities(&policy)?;
    check_evidence(&policy)?;
    compared(&policy)?;

    let owner = Owner {
        name: policy.identities.owner.name.clone(),
        account: policy.identities.owner.account_id,
    };
    let identity = GitHubIdentity::new(runner.clone(), secrets.clone(), REPOSITORY, owner);
    let identity = Arc::new(identity);
    let records = RecordFiles::new(places.records.clone());
    if let Err(mismatch) = records.read() {
        return not(Check::Files, "the records", mismatch.why);
    }
    let Ok(stores) = Stores::open(&places.records, &identity, &policy.repositories) else {
        return not(Check::Files, "the records", "cannot be opened");
    };
    for repository in policy.repositories.iter().filter(|r| r.mode != Mode::Off) {
        if check_credential(&*runner, &*secrets, &repository.name).is_err() {
            let why = "the rights of the credential are too many, or not known";
            return not(Check::Credential, &repository.name, why);
        }
    }
    Ok(Assembly {
        places,
        runner,
        secrets,
        policy_digest: digest(&bytes),
        policy,
        identity,
        records,
        stores,
        _alone: alone,
    })
}

/// The one that is used is there and in its form, and the other one is not the same. That one
/// may be missing: then it is no credential at all.
fn check_secrets(outside: &Outside) -> Result<(), NotStarted> {
    let Ok(used) = outside.secrets.secret() else {
        return not(Check::Credential, "", "it is missing or not in its form");
    };
    let other = outside.other_secrets.secret();
    if other.is_ok_and(|other| other.reveal() == used.reveal()) {
        let why = "the same one is used for test and production";
        return not(Check::Credential, "", why);
    }
    Ok(())
}

/// Whose status is looked at.
fn bots(sources: &EvidenceSources) -> impl Iterator<Item = u64> + '_ {
    let confirmations = [&sources.ci_confirmation, &sources.security_confirmation];
    let confirmations = confirmations.into_iter().flatten();
    sources
        .acceptance
        .iter()
        .chain(confirmations)
        .map(|s| s.bot)
}

/// Only those in the policy file. Who wrote a pull request is looked at with each of them.
fn check_identities(policy: &MergePolicy) -> Result<(), NotStarted> {
    let (owner, engine) = (&policy.identities.owner, &policy.identities.engine);
    let failed = |about: &str, why| not(Check::Identities, about, why);
    let both = [owner.account_id, engine.account_id];
    if both.contains(&0) {
        return failed("identities", "the Owner or the engine is not filled in");
    }
    if both[0] == both[1] || owner.name.to_lowercase() == engine.name.to_lowercase() {
        return failed("identities", "the Owner and the engine are the same");
    }
    let all = policy.repositories.iter().map(|r| &r.evidence_sources);
    let all_bots: Vec<u64> = all.flat_map(bots).collect();
    for repository in &policy.repositories {
        let (name, sources) = (&repository.name, &repository.evidence_sources);
        let bots: Vec<u64> = bots(sources).collect();
        if bots.iter().any(|bot| *bot != bots[0]) {
            return failed(name, "acceptance and confirmations are of several accounts");
        }
        if bots.iter().any(|bot| both.contains(bot)) {
            return failed(name, "the Owner or the engine also verifies");
        }
        let is_taken = |account: &u64| *account == engine.account_id || all_bots.contains(account);
        if sources.reviewers.iter().any(is_taken) {
            return failed(name, "the engine or whoever verifies also reviews");
        }
    }
    Ok(())
}

fn check_evidence(policy: &MergePolicy) -> Result<(), NotStarted> {
    for repository in &policy.repositories {
        let sources = &repository.evidence_sources;
        let failed = |why| not(Check::Evidence, &repository.name, why);
        let is_unconfirmed = (!sources.ci.is_empty() && sources.ci_confirmation.is_none())
            || (!sources.security.is_empty() && sources.security_confirmation.is_none());
        if is_unconfirmed {
            return failed("ci or security is without its confirmation");
        }
        let is_incomplete = sources.ci.is_empty()
            || sources.security.is_empty()
            || sources.post_merge.is_empty()
            || sources.acceptance.is_empty()
            || sources.reviewers.is_empty();
        if merges(repository) && is_incomplete {
            return failed("there is evidence without a source");
        }
    }
    Ok(())
}

/// Whether anything is merged there.
fn merges(repository: &RepositoryPolicy) -> bool {
    !matches!(repository.mode, Mode::Off | Mode::Observe)
}

/// The last condition of a start: the records agree with each other, and the record index
/// knows them. Neither is looked at yet, so it is not met, and nothing that is on is started.
///
/// This is the only place that says so. PD-P3-DA-ASSEMBLY-03 puts the comparison itself here,
/// and in front of every merge.
fn check_comparison(policy: &MergePolicy) -> Result<(), NotStarted> {
    match policy.repositories.iter().find(|r| merges(r)) {
        Some(repository) => {
            let why = "it is on, and the records are not compared with each other yet";
            not(Check::Records, &repository.name, why)
        }
        None => Ok(()),
    }
}

/// The first time, and two more. Only for what was turned down for certain: what may have
/// been done is never sent again.
const MOST_TIMES: usize = 3;

impl Assembly {
    /// Has the request judged, and carried out if it is allowed. Nothing else here sends.
    ///
    /// When it was turned down for the last time, the Owner is told. If that fails, it is a
    /// refusal of its own, with `notice:not_written`: then nobody knows unless this program
    /// says so.
    pub fn send(&mut self, request: &AuthorityRequest) -> Result<ExecutorOutcome, Refusal> {
        if self.places.check().is_err() {
            let reason = "the folder or a file in it is not as it was at the start";
            return Err(blocked(reason, &["files:changed"]));
        }
        let key = OperationKey::for_request(request);
        match rejections(&self.records, key.as_str()) {
            Ok(times) if times < MOST_TIMES => {}
            Ok(_) => {
                self.tell_owner(&key)?;
                let reason = "it was turned down three times; the Owner has to look at it";
                return Err(blocked(reason, &["retries:used_up"]));
            }
            Err(_) => {
                let reason = "it is not known how often it was turned down";
                return Err(blocked(reason, &["retries:unknown"]));
            }
        }
        let (runner, secrets) = (&*self.runner, &*self.secrets);
        let stores = &mut self.stores;
        let running = RunningProgram(&stores.requests);
        let file = TrustedFile::new(runner, secrets);
        let policy = PolicyOfTheStart {
            now: RunningPolicy::new(file, LocalStop::new(&self.places.stop), &running),
            digest: &self.policy_digest,
        };
        // One that is not listed has none, and is refused by the policy as well.
        let listed = self.policy.repository(&request.resource);
        let sources = listed.map(|r| r.evidence_sources.clone());
        let engine = &self.policy.identities.engine;
        let actor = Actor {
            name: engine.name.clone(),
            account: engine.account_id,
        };
        let mut ports = ExecutePorts {
            evidence: EvaluatePorts {
                registry: &stores.registry,
                identity: &*self.identity,
                certification: &GitHubCertification::new(runner, secrets, actor, &policy),
                clock: &CLOCK,
                policy: &policy,
                platform: &GitHubStatus::new(runner, secrets, sources.unwrap_or_default()),
                audit: &mut stores.audit,
            },
            idempotency: &mut stores.operations,
            merge: &mut GitHubMergeExecutor::new(runner, secrets),
            publish: None,
        };
        let result = stores.requests.send(&mut ports, request);
        // That may have been the last time, and nobody has to ask again.
        if rejections(&self.records, key.as_str()).is_ok_and(|times| times >= MOST_TIMES) {
            self.tell_owner(&key)?;
        }
        result
    }

    fn tell_owner(&self, key: &OperationKey) -> Result<(), Refusal> {
        let state = State::RetriesUsedUp;
        notify(&self.places.notices, &CLOCK, key.as_str(), state, None).map_err(|_| {
            let reason = "it was turned down three times, and the Owner could not be told";
            blocked(reason, &["retries:used_up", "notice:not_written"])
        })
    }
}

/// Neither goes into the audit: the engine did not decide it.
fn blocked(reason: &str, evidence_refs: &[&str]) -> Refusal {
    Refusal::Blocked(Rationale {
        reason: reason.to_owned(),
        evidence_refs: evidence_refs.iter().map(|r| (*r).to_owned()).collect(),
    })
}

/// The policy as it is now, as long as it is the file that was checked at the start: the
/// registry, the identities and the sources are from that one.
struct PolicyOfTheStart<'a> {
    now: RunningPolicy<'a>,
    digest: &'a str,
}

impl PolicyPort for PolicyOfTheStart<'_> {
    fn policy(&self, request: &AuthorityRequest) -> Result<PolicyStatus, PortError> {
        let now = self.now.policy(request)?;
        if now.policy_digest != self.digest {
            return Err(PortError::Unavailable(
                "the policy file is another one than at the start".to_owned(),
            ));
        }
        Ok(now)
    }
}
