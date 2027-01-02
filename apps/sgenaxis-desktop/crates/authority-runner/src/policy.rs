//! What the engine is told for one request, from the policy file and from what is running.
use crate::fingerprint;
use crate::local_stop::LocalStop;
use crate::policy_file::{MergePolicy, Mode};
use crate::request_log::RequestLog;
use crate::trusted_file::TrustedFile;
use eluslot_authority::core::contracts::{Action, AuthorityRequest, PolicyStatus};
use eluslot_authority::ports::{PolicyPort, PortError};
use sha2::{Digest, Sha256};

/// What the file cannot know.
pub trait RunningValues {
    /// Which version of the program this is.
    fn loop_fingerprint(&self) -> Result<String, PortError>;

    /// How many other requests were let through today for the repository of this one.
    fn others_today(&self, request: &AuthorityRequest) -> Result<u64, PortError>;
}

/// The program as it was built, and the requests that it stored.
pub struct RunningProgram<'a>(pub &'a RequestLog<'a>);

impl RunningValues for RunningProgram<'_> {
    fn loop_fingerprint(&self) -> Result<String, PortError> {
        fingerprint::of_this_build()
    }

    fn others_today(&self, request: &AuthorityRequest) -> Result<u64, PortError> {
        self.0.others_today(request)
    }
}

pub struct RunningPolicy<'a> {
    file: TrustedFile<'a>,
    stop: LocalStop,
    running: &'a dyn RunningValues,
}

impl<'a> RunningPolicy<'a> {
    pub fn new(file: TrustedFile<'a>, stop: LocalStop, running: &'a dyn RunningValues) -> Self {
        Self {
            file,
            stop,
            running,
        }
    }
}

impl PolicyPort for RunningPolicy<'_> {
    fn policy(&self, request: &AuthorityRequest) -> Result<PolicyStatus, PortError> {
        let bytes = self.file.read()?;
        let policy = MergePolicy::parse(&bytes)
            .map_err(|why| PortError::Unavailable(format!("the policy file is invalid: {why}")))?;
        // The policy is about merging into repositories, whatever else is called the same.
        let is_merge = request.action == Action::PrMerge;
        let listed = policy.repository(&request.resource).filter(|_| is_merge);
        let is_on = listed.is_some_and(|r| r.mode == Mode::On);
        // Not known is as good as used up.
        let has_budget = listed.is_some_and(|r| {
            let others = self.running.others_today(request);
            others.is_ok_and(|others| others < r.max_merges_per_day)
        });
        Ok(PolicyStatus {
            budget_available: has_budget,
            policy_digest: digest(&bytes),
            loop_fingerprint: self.running.loop_fingerprint()?,
            // Looked for last, so that a stop made meanwhile counts as well.
            dispatch_enabled: is_on && !self.stop.is_set(),
            protected_paths: policy.protected_paths,
        })
    }
}

/// SHA-256 of the file as it is stored, in small letters.
pub(crate) fn digest(bytes: &[u8]) -> String {
    let hash = Sha256::digest(bytes);
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}
