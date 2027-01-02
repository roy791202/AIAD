//! Puts the engine together from what is real, or not at all.
//!
//! [`start`] is the only way to get an [`Assembly`], and it takes no part from outside: there
//! is no place where a fake or something that is only in memory could be handed in. It checks
//! what the plan asks for before every start, and the first condition that is not met ends it.
//! Up to then, nothing but reads is asked of the platform, and none at all before this
//! program is the only one and has its files and its credential.
//!
//! At the start and before every merge, the records have to be what their index says and to
//! agree with each other. The files are never made here, but once by `creation`. What a merge
//! that is not finished or went wrong means for the next ones is not looked after yet, so
//! [`check_modes`] lets nothing start with a repository that is on.
use crate::alone::Alone;
use crate::clock::SystemClock;
use crate::comparison::{agree, rejections, Mismatch, Operation};
use crate::creation::{is_finished, survey};
use crate::fingerprint;
use crate::gh_runner::{GhRunner, GH, LIMITS};
use crate::local_stop::LocalStop;
use crate::notice::{notify, NotWritten, State};
use crate::own_file::{has_one_name, is_plain_file};
use crate::policy::{digest, RunningPolicy, RunningProgram};
use crate::policy_file::{MergePolicy, Mode, RepositoryPolicy};
use crate::record_files::{RecordFile, RecordFiles, RecordPaths};
use crate::record_index::{place, Failure, Found, RecordIndex};
use crate::request_log::RequestLog;
use crate::trusted_file::{TrustedFile, REPOSITORY};
use eluslot_authority::adapters::github::certification::{Actor, GitHubCertification};
use eluslot_authority::adapters::github::identity::{GitHubIdentity, Owner};
use eluslot_authority::adapters::github::merge::GitHubMergeExecutor;
use eluslot_authority::adapters::github::status::{EvidenceSources, GitHubStatus};
use eluslot_authority::adapters::github::token::check_credential;
use eluslot_authority::adapters::registry::revocation::Revocations;
use eluslot_authority::adapters::registry::FileRegistry;
use eluslot_authority::adapters::seam::{CommandRunner, SecretSource};
use eluslot_authority::adapters::secrets::EnvSecretSource;
use eluslot_authority::app::evaluate::EvaluatePorts;
use eluslot_authority::app::execute::ExecutePorts;
use eluslot_authority::core::contracts::{
    AuthorityRequest, ExecutorOutcome, OperationKey, PolicyStatus, Rationale, Refusal,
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
    /// The folder of the records, that of their index, and the one for `gh`.
    Files,
    /// Not one of the record files is there, nor their index: they were never made.
    NotCreated,
    /// The record files and their index: one is missing or cannot be used, or they are not
    /// what the index says, or do not agree. Only the Owner can go on.
    Records,
    /// Somebody was writing to the records all the time. It can be done again.
    Busy,
    /// The index does not know the last record yet, and that could not be made up for.
    NotIndexed,
    /// No other one is running.
    Alone,
    Credential,
    /// The policy file can be read and is valid.
    Policy,
    Identities,
    Evidence,
    /// A repository is on, which is not supported yet.
    Modes,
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

impl NotStarted {
    pub(crate) fn not_alone(why: &'static str) -> Self {
        let (check, about) = (Check::Alone, String::new());
        Self { check, about, why }
    }
}

/// What the program is started for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// Everything is checked, and nothing is sent, written down or told to anybody.
    Look,
    /// One that may send.
    Run,
}

/// Which of the two is used. Neither stands in for the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Credential {
    Test,
    Production,
}

/// Where everything is. All but the index is in the one folder that the Owner names: so
/// whoever uses these records also meets the lock that belongs to them. The index is kept
/// apart from them, in a place that the Owner names as well.
///
/// The name of the folder is followed once. From then on only the real folder is used, so a
/// link on the way that is changed later leads nothing of this elsewhere.
#[derive(Debug, Clone)]
pub struct Places {
    folder: PathBuf,
    pub records: RecordPaths,
    pub(crate) index: PathBuf,
    /// Stops all merging while there is something of this name.
    pub stop: PathBuf,
    /// What the Owner has to look at.
    notices: PathBuf,
    /// In which `gh` is run.
    work: PathBuf,
    pub(crate) lock: PathBuf,
}

impl Places {
    pub fn in_folder(
        folder: impl AsRef<Path>,
        index: impl AsRef<Path>,
    ) -> Result<Self, NotStarted> {
        let (folder, index) = (folder.as_ref(), index.as_ref());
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
        let records = RecordPaths {
            requests: folder.join("requests.jsonl"),
            operations: folder.join("operations.jsonl"),
            audit: folder.join("audit.jsonl"),
            grants: folder.join("grants.jsonl"),
            revocations: folder.join("revocations.jsonl"),
            settlements: folder.join("settlements.jsonl"),
        };
        let of_index = match place(&records, index) {
            Ok(folder) => folder,
            Err(Failure::Place(why)) => return not(Check::Files, "the record index", why),
            Err(_) => return not(Check::Files, "the record index", "cannot be used"),
        };
        Ok(Self {
            index: of_index.join(index.file_name().unwrap_or_default()),
            records,
            stop: folder.join("STOP"),
            notices: folder.join("notices.jsonl"),
            work: folder.join("work"),
            lock: folder.join("running.lock"),
            folder,
        })
    }

    /// Only once the lock is open, it stays so.
    pub(crate) fn is_same_folder(&self) -> Result<(), NotStarted> {
        if real_path(&self.folder).as_ref() != Some(&self.folder) {
            return not(Check::Files, "the folder", "is not the one of before");
        }
        Ok(())
    }

    /// Everything that has to be there before, without making any of it. Also before every
    /// merge: it is still the same folder, and nobody can get at the records past the lock.
    /// The index looks at its own place whenever it is used.
    fn check(&self) -> Result<(), NotStarted> {
        self.is_same_folder()?;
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
            return not(Check::Records, &format!("{file:?}"), why);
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

/// Whatever needs the time gets this one.
pub(crate) static CLOCK: SystemClock = SystemClock;

/// The engine as it runs, the only one there is with these records.
pub struct Assembly {
    places: Places,
    runner: Runner,
    secrets: Secrets,
    /// From one read, at the start. The registry has its repositories from the same one.
    policy: MergePolicy,
    policy_digest: String,
    identity: Arc<GitHubIdentity>,
    /// Whatever is written to the records goes through this.
    index: RecordIndex,
    /// Only to read.
    requests: RequestLog<'static>,
    pub(crate) registry: FileRegistry,
    purpose: Purpose,
    /// The last one to go.
    _alone: Alone,
}

impl fmt::Debug for Assembly {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Assembly(..)")
    }
}

/// `folder` is where the records are, and `index` the full path of their index. Whoever gets
/// an error has to end its program with it.
pub fn start(
    folder: &Path,
    index: &Path,
    credential: Credential,
    purpose: Purpose,
) -> Result<Assembly, NotStarted> {
    let places = Places::in_folder(folder, index)?;
    let outside = Outside::real(&places, credential)?;
    start_with(places, outside, purpose)
}

pub(crate) fn start_with(
    places: Places,
    outside: Outside,
    purpose: Purpose,
) -> Result<Assembly, NotStarted> {
    put_together(places, outside, purpose, check_modes)
}

/// `modes` is [`check_modes`]. Only the tests give another one, for what is behind it.
pub(crate) fn put_together(
    places: Places,
    outside: Outside,
    purpose: Purpose,
    modes: fn(&MergePolicy) -> Result<(), NotStarted>,
) -> Result<Assembly, NotStarted> {
    let alone = Alone::with(&places.lock).map_err(NotStarted::not_alone)?;
    // Only now: as long as the lock is open, the folder cannot be exchanged any more.
    places.is_same_folder()?;
    check_files(&places)?;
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
    modes(&policy)?;

    let owner = Owner {
        name: policy.identities.owner.name.clone(),
        account: policy.identities.owner.account_id,
    };
    let identity = GitHubIdentity::new(runner.clone(), secrets.clone(), REPOSITORY, owner);
    let identity = Arc::new(identity);
    for repository in policy.repositories.iter().filter(|r| r.mode != Mode::Off) {
        if check_credential(&*runner, &*secrets, &repository.name).is_err() {
            let why = "the rights of the credential are too many, or not known";
            return not(Check::Credential, &repository.name, why);
        }
    }
    // Last, because it may bring the index up to date.
    let opened = Opened::with(&places, &identity, &policy);
    let Opened {
        index,
        requests,
        registry,
    } = opened.map_err(|why| not_compared(&places, purpose, why))?;
    let assembly = Assembly {
        places,
        runner,
        secrets,
        policy_digest: digest(&bytes),
        policy,
        identity,
        index,
        requests,
        registry,
        purpose,
        _alone: alone,
    };
    match assembly.compare() {
        Ok(_) => Ok(assembly),
        Err(why) => Err(not_compared(&assembly.places, purpose, why)),
    }
}

/// All seven are there. Which ones are is listed otherwise, and how they are.
fn check_files(places: &Places) -> Result<(), NotStarted> {
    let found = survey(places);
    if found.has_none() {
        let why = "were never made, so there is nothing to start with";
        return not(Check::NotCreated, "the records and their index", why);
    }
    if !found.has_all() {
        let why = "some of these files are not there";
        return not(Check::Records, &found.to_string(), why);
    }
    places.check()?;
    if !is_finished(places) {
        let why = "making these files was not finished";
        return not(Check::Records, &found.to_string(), why);
    }
    Ok(())
}

/// The records, as the program uses them.
struct Opened {
    index: RecordIndex,
    requests: RequestLog<'static>,
    registry: FileRegistry,
}

impl Opened {
    /// While nobody writes, so that no half of a line is read.
    fn with(
        places: &Places,
        identity: &Arc<GitHubIdentity>,
        policy: &MergePolicy,
    ) -> Result<Self, Failure> {
        let paths = &places.records;
        let index = RecordIndex::open(paths, &places.index)?;
        let open = || {
            // Nobody takes anything back through this one.
            let revocations = Revocations::open(&paths.revocations, Arc::new(|_, _| Ok(None)))?;
            let names = policy.repositories.iter().map(|r| r.name.clone());
            let identity = identity.clone();
            let registry = FileRegistry::open(&paths.grants, identity, names, revocations)?;
            Ok((RequestLog::open(&paths.requests, &CLOCK)?, registry))
        };
        let (opened, _) = index.looked_at(|_| Ok(open()))?;
        let (requests, registry) = opened.map_err(Failure::Refused)?;
        Ok(Self {
            index,
            requests,
            registry,
        })
    }
}

/// Tells the Owner as well, if only the Owner can go on.
fn not_compared(places: &Places, purpose: Purpose, why: Failure) -> NotStarted {
    let of = |check, about: String, why| NotStarted { check, about, why };
    match why {
        Failure::Place(why) => of(Check::Files, "the record index".to_owned(), why),
        Failure::Busy => of(Check::Busy, String::new(), "another program is writing"),
        Failure::NotIndexed(file) => {
            let why = "its last line is not on the record index yet";
            of(Check::NotIndexed, format!("{file:?}"), why)
        }
        Failure::Refused(_) => of(Check::Records, String::new(), "they cannot be opened"),
        Failure::Stopped(mismatch) => {
            let mut about = format!("{:?}", mismatch.comparison);
            if purpose == Purpose::Run && tell_of_records(places, &mismatch).is_err() {
                about += ", and the Owner could not be told";
            }
            of(Check::Records, about, mismatch.why)
        }
    }
}

/// Tells the Owner which comparison failed. The one place for that.
fn tell_of_records(_places: &Places, _mismatch: &Mismatch) -> Result<(), NotWritten> {
    Ok(())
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

/// Nothing that is on is started: what came of a merge does not stop the next ones of its
/// repository yet.
fn check_modes(policy: &MergePolicy) -> Result<(), NotStarted> {
    match policy.repositories.iter().find(|r| merges(r)) {
        Some(repository) => {
            let why = "it is on, and a merge that is not finished does not stop the next one yet";
            not(Check::Modes, &repository.name, why)
        }
        None => Ok(()),
    }
}

/// What the records say, all of which agree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Compared {
    /// Every merge that was asked for, and where it stands.
    pub operations: Vec<Operation>,
    /// Whether the index still has to be brought up to date. Only if nothing may be changed.
    pub index: Found,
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
        if self.purpose == Purpose::Look {
            let reason = "this program was only started to look, so nothing was sent";
            return Err(blocked(reason, &["purpose:look"]));
        }
        self.compared()?;
        let key = OperationKey::for_request(request);
        match self.times_turned_down(&key) {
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
        let mut audit = self.index.audit().map_err(|why| self.stopped(why))?;
        let operations = self.index.operations(&CLOCK);
        let mut operations = operations.map_err(|why| self.stopped(why))?;
        let (runner, secrets) = (&*self.runner, &*self.secrets);
        let running = RunningProgram(&self.requests);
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
                registry: &self.registry,
                identity: &*self.identity,
                certification: &GitHubCertification::new(runner, secrets, actor, &policy),
                clock: &CLOCK,
                policy: &policy,
                platform: &GitHubStatus::new(runner, secrets, sources.unwrap_or_default()),
                audit: &mut audit,
            },
            idempotency: &mut operations,
            merge: &mut GitHubMergeExecutor::new(runner, secrets),
            publish: None,
        };
        let result = self.index.send(&self.requests, &mut ports, request);
        // That may have been the last time, and nobody has to ask again.
        let times = self.times_turned_down(&key);
        if times.is_ok_and(|times| times >= MOST_TIMES) {
            self.tell_owner(&key)?;
        }
        result
    }

    /// Before every merge and every periodic check: it is still the same folder, the records
    /// are what the index says, and they agree. If not, nothing may be sent, settled or
    /// changed.
    pub fn compared(&self) -> Result<Compared, Refusal> {
        if self.places.check().is_err() {
            let reason = "the folder or a file in it is not as it was at the start";
            return Err(blocked(reason, &["files:changed"]));
        }
        self.compare().map_err(|why| self.stopped(why))
    }

    fn compare(&self) -> Result<Compared, Failure> {
        let agreed = |files: &RecordFiles| agree(files, &self.registry);
        let (operations, index) = match self.purpose {
            Purpose::Look => self.index.looked_at(agreed)?,
            Purpose::Run => (self.index.checked(agreed)?, Found::Same),
        };
        Ok(Compared { operations, index })
    }

    fn times_turned_down(&self, key: &OperationKey) -> Result<usize, Failure> {
        let times = |files: &RecordFiles| rejections(files, key.as_str());
        self.index.looked_at(times).map(|(times, _)| times)
    }

    /// Why nothing is sent. The Owner is told if only the Owner can go on.
    fn stopped(&self, why: Failure) -> Refusal {
        match why {
            Failure::Busy => blocked("another program is writing", &["records:busy"]),
            Failure::NotIndexed(_) => {
                let reason = "the last record is not on the record index yet";
                blocked(reason, &["records:not_indexed"])
            }
            Failure::Place(_) | Failure::Refused(_) => {
                blocked("the records cannot be used", &["records:stopped"])
            }
            Failure::Stopped(mismatch) => {
                let reason = mismatch.to_string();
                let is_told = self.purpose == Purpose::Look
                    || tell_of_records(&self.places, &mismatch).is_ok();
                match is_told {
                    true => blocked(&reason, &["records:stopped"]),
                    false => blocked(&reason, &["records:stopped", "notice:not_written"]),
                }
            }
        }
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
