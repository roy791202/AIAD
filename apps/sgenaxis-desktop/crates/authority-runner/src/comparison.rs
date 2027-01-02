//! Whether the records agree with each other. Before anything is sent or settled they have to:
//! whatever one of them names has to be in the others.
//!
//! Only reads, and never guesses or repairs. What is missing, older than the others, unreadable
//! or unclear is a [`Mismatch`], which says which comparison failed; then nothing may be sent
//! or settled until the Owner has looked at it. Only for merges: nothing else is let through.
//!
//! Only how often an operation was turned down is used so far; the rest is put in front of
//! every start, merge and periodic check by PD-P3-DA-ASSEMBLY-03.
use crate::record_files::{Current, RecordFile, RecordFiles, Records};
use crate::settlement::{Settlement, SettlementKind};
use eluslot_authority::adapters::registry::revocation::RevocationRecord;
use eluslot_authority::core::contracts::{
    Action, AuditEvent, AuthorityRequest, Decision, ExecutorOutcome, Grant, GrantStatus,
    OperationKey,
};
use eluslot_authority::ports::RegistryPort;
use std::collections::{BTreeMap, HashSet};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Comparison {
    /// The file is there, and in the form in which it is written.
    Readable(RecordFile),
    /// The file still holds all that this program has read from it.
    Continuity(RecordFile),
    /// Whatever was reserved or completed has its audit events.
    OperationsAndAudit,
    /// Whatever was let through has an operation record, or a later event that says why not.
    AuditAndOperations,
    /// Whatever was reserved has the request that it is about.
    OperationsAndRequests,
    /// Whatever was stored to be sent was let through.
    RequestsAndAudit,
    /// Every grant that the audit names is registered.
    GrantsAndAudit,
    /// Whatever was revoked is not in force, and what the two files say of each other is there.
    GrantsAndRevocations,
    /// What the Owner settled fits the other records.
    Settlements,
    /// The record index is there, whole, and in the form in which it is written.
    Index,
    /// The file is what the last entry of the record index says.
    RecordAndIndex(RecordFile),
}

/// The comparison that failed. Nothing may be sent, settled or changed then.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mismatch {
    pub comparison: Comparison,
    /// The one that it is about, if there is one.
    pub operation_key: Option<String>,
    /// A fixed text.
    pub why: &'static str,
}

impl Mismatch {
    pub(crate) fn of(comparison: Comparison, why: &'static str) -> Self {
        Self {
            comparison,
            operation_key: None,
            why,
        }
    }

    fn about(comparison: Comparison, key: &str, why: &'static str) -> Self {
        Self {
            operation_key: Some(key.to_owned()),
            ..Self::of(comparison, why)
        }
    }
}

impl fmt::Display for Mismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the records do not agree ({:?}): {}",
            self.comparison, self.why
        )
    }
}

/// Where an operation stands: its operation record, and what the audit says of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// No record, and never let through.
    NotAllowed,
    /// No record. It was let through, and a later event says that it was not sent.
    NotSent,
    /// No record. It was let through, and nothing says what became of it.
    Unresolved,
    /// It was sent, or was about to be; to be reconciled.
    InFlight,
    /// The audit has a failed check after the merge, whether or not the record is completed.
    Failed,
    /// Completed, and the check after the merge passed.
    Passed,
}

impl Standing {
    /// The kinds with which the Owner can settle it. If there are two, the Owner says which.
    pub fn settlements(self) -> &'static [SettlementKind] {
        match self {
            Standing::NotAllowed | Standing::Passed => &[],
            Standing::NotSent | Standing::Unresolved => &[SettlementKind::NotSent],
            Standing::InFlight => &[SettlementKind::NotMerged, SettlementKind::Merged],
            Standing::Failed => &[SettlementKind::FailedCheck],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Operation {
    pub operation_key: String,
    pub standing: Standing,
    /// Final: whatever the standing is, it is neither sent nor reconciled again.
    pub settled: Option<SettlementKind>,
}

/// Compares all records. If they agree, every operation and where it stands, sorted by key.
///
/// An operation that was let through and of which nothing says what became of it is a mismatch
/// until the Owner has settled it. One with a failed check is none: what it stops is the
/// repository, and that is up to the caller, as with one in flight.
pub fn agree(files: &RecordFiles, registry: &dyn RegistryPort) -> Result<Vec<Operation>, Mismatch> {
    let operations = standings(files, registry)?;
    let is_open = |o: &&Operation| o.standing == Standing::Unresolved && o.settled.is_none();
    match operations.iter().find(is_open) {
        Some(operation) => Err(Mismatch::about(
            Comparison::AuditAndOperations,
            &operation.operation_key,
            "it was let through, and nothing says whether it was sent",
        )),
        None => Ok(operations),
    }
}

/// As [`agree`], but an operation of which nothing says what became of it is among the answers.
/// For settling it, and not for deciding whether anything may be sent.
///
/// `registry` is the one that the engine asks; it has to give the answers that the files give.
pub fn standings(
    files: &RecordFiles,
    registry: &dyn RegistryPort,
) -> Result<Vec<Operation>, Mismatch> {
    standings_in(&files.read()?, registry)
}

/// Whether the Owner can settle this with these records, which do not contradict each other.
pub(crate) fn can_settle(
    files: &RecordFiles,
    registry: &dyn RegistryPort,
    settlement: &Settlement,
) -> Result<(), Mismatch> {
    let mut records = files.read()?;
    records.settlements.push(settlement.clone());
    standings_in(&records, registry).map(|_| ())
}

fn standings_in(
    records: &Records,
    registry: &dyn RegistryPort,
) -> Result<Vec<Operation>, Mismatch> {
    let said = Said::all(records)?;
    grants_and_audit(records)?;
    grants_and_revocations(records, registry)?;
    operations_and_audit(records, &said)?;
    audit_and_operations(records, &said)?;
    requests(records, &said)?;
    let operations = said.iter().map(|(key, said)| Operation {
        operation_key: (*key).to_owned(),
        standing: said.standing(records.operations.current.get(*key)),
        settled: None,
    });
    settled(records, &said, operations.collect())
}

/// How often the executor turned this operation down for certain, from the audit. Every time it
/// was reserved and released again has to be in there; otherwise nobody can tell.
pub(crate) fn rejections(files: &RecordFiles, key: &str) -> Result<usize, Mismatch> {
    let records = files.read()?;
    let said = Said::all(&records)?;
    let rejections = said.get(key).map_or(0, |said| said.rejections);
    let is_reserved = usize::from(records.operations.current.contains_key(key));
    if rejections + is_reserved != reservations(&records, key) {
        return Err(Mismatch::about(
            Comparison::OperationsAndAudit,
            key,
            "the audit does not tell how often it was turned down",
        ));
    }
    Ok(rejections)
}

/// What one event says. An event of the engine names its cause only by its texts, so they are
/// compared with what the engine writes, and nothing is made of one that is not known.
enum Event<'a> {
    Allowed,
    /// Judged again, and not let through any more.
    Ended,
    /// The executor did nothing, for certain. It was reserved before that.
    Rejected,
    /// The event that let it through, and why it was not sent.
    NotSent(&'a str, &'a str),
    /// From after it was sent, or may have been.
    AfterSending,
    Passed,
    Failed,
}

const PASSED: &str = "COMPLETE_AND_TRIGGER: ";
const FAILED: &str = "BLOCK_DOWNSTREAM_AND_ESCALATE: ";
const NOT_SENT: &str = "NOT_SENT: ";
const REJECTED: &str = "the executor refused the merge";
/// Recorded as blocked instead where the time or the policy could not be read.
const AFTER_SENDING: [&str; 3] = [
    "no answer from the executor; needs reconciling",
    "the result is not certain; needs reconciling",
    "the platform rejects the operation",
];
/// The evidence passed, but the platform did not show it as open.
const NOT_OPEN: &str = "all mandatory evidence passed";
/// Why the evaluator blocks something.
const BLOCKED: [&str; 8] = [
    "certificate is not valid",
    "certified loop fingerprint does not match",
    "certified policy digest does not match",
    "grant policy digest differs from the running policy",
    "grant loop fingerprint differs from the running policy",
    "no required evidence is defined for the action",
    "operation fields are missing",
    "no publish executor is connected",
];
/// The same, behind the name of a gate.
const BLOCKED_BY: [&str; 3] = [
    " evidence is missing",
    " did not pass",
    " is not bound to the requested head",
];

impl<'a> Event<'a> {
    fn of(event: &'a AuditEvent) -> Option<Self> {
        let (Decision::Allowed(why)
        | Decision::Denied(why)
        | Decision::Wait(why)
        | Decision::Blocked(why)
        | Decision::Reconcile(why)) = &event.decision;
        let reason = why.reason.as_str();
        // What was observed is left out before this, and is always denied.
        if why.evidence_refs.iter().any(|r| r == OBSERVED) {
            return None;
        }
        let named = [PASSED, FAILED, NOT_SENT].into_iter();
        let name = named
            .clone()
            .find(|name| reason.starts_with(name.trim_end_matches([':', ' '])));
        match (&event.decision, name) {
            (Decision::Allowed(_), Some(PASSED)) => Some(Self::Passed),
            (Decision::Blocked(_), Some(FAILED)) => Some(Self::Failed),
            (Decision::Blocked(_), Some(NOT_SENT)) => {
                let [dispatch, cause, decision] = &why.evidence_refs[..] else {
                    return None;
                };
                let id = decision.strip_prefix("decision:")?;
                (dispatch == "dispatch:not_sent").then_some(Self::NotSent(id, cause))
            }
            (_, Some(_)) => None,
            (Decision::Allowed(_), None) => Some(Self::Allowed),
            (Decision::Denied(_) | Decision::Wait(_), None) => Some(Self::Ended),
            (_, None) if AFTER_SENDING.contains(&reason) => Some(Self::AfterSending),
            (Decision::Reconcile(_), None) => (reason == NOT_OPEN).then_some(Self::Ended),
            (Decision::Blocked(_), None) if reason == REJECTED => Some(Self::Rejected),
            (Decision::Blocked(_), None) => is_judged(reason).then_some(Self::Ended),
        }
    }
}

/// Whether the evaluator gives these reasons, which it joins like this.
fn is_judged(reasons: &str) -> bool {
    let is_name =
        |name: &str| !name.is_empty() && name.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
    reasons.split("; ").all(|reason| {
        let mut names = BLOCKED_BY.iter().filter_map(|by| reason.strip_suffix(by));
        BLOCKED.contains(&reason) || names.any(is_name)
    })
}

/// In the evidence of an event that is no decision about a real operation.
const OBSERVED: &str = "mode:observe";

fn is_observed(event: &AuditEvent) -> bool {
    matches!(&event.decision, Decision::Denied(why) if why.evidence_refs.iter().any(|r| r == OBSERVED))
}

fn real_events(records: &Records) -> impl Iterator<Item = &AuditEvent> {
    records.events.iter().filter(|event| !is_observed(event))
}

/// All that the audit says of one operation.
#[derive(Default)]
struct Said<'a> {
    /// The events that let it through.
    allowed: Vec<&'a AuditEvent>,
    /// Whether something after the last one of them says that it was not sent.
    has_ended: bool,
    was_sent: bool,
    has_failed: bool,
    rejections: usize,
    /// Another call had reserved it, or completed it.
    met_record: bool,
    met_result: bool,
    /// It was stored, and then it could not be reserved.
    was_stored: bool,
}

type ByKey<'a> = BTreeMap<&'a str, Said<'a>>;

impl<'a> Said<'a> {
    fn all(records: &'a Records) -> Result<ByKey<'a>, Mismatch> {
        let mut all = ByKey::new();
        for event in real_events(records) {
            let key = event.operation_key.as_str();
            let failed = |why| Mismatch::about(Comparison::AuditAndOperations, key, why);
            let what = Event::of(event).ok_or_else(|| {
                failed("an event does not say clearly whether the operation was sent")
            })?;
            let said = all.entry(key).or_default();
            let is_result = !matches!(what, Event::Allowed | Event::Ended);
            if is_result && said.allowed.is_empty() {
                return Err(failed(
                    "an event tells of an operation that was never let through",
                ));
            }
            match what {
                Event::Allowed => {
                    said.allowed.push(event);
                    said.has_ended = false;
                }
                Event::Ended => said.has_ended = true,
                Event::Rejected => {
                    said.has_ended = true;
                    said.rejections += 1;
                }
                Event::NotSent(id, cause) => {
                    if !said.allowed.iter().any(|e| e.decision_id == id) {
                        return Err(failed("an event names another one that is not there"));
                    }
                    // Of an earlier one it says nothing about the last one.
                    let last = said.allowed.last().map(|e| e.decision_id.as_str());
                    said.has_ended |= last == Some(id);
                    said.met_record |= cause == "record:in_flight";
                    said.met_result |= cause == "record:completed";
                    said.was_stored |= cause == "reserve:failed";
                }
                Event::AfterSending | Event::Passed => said.was_sent = true,
                Event::Failed => said.has_failed = true,
            }
        }
        Ok(all)
    }

    /// Only for records that do not contradict each other.
    fn standing(&self, record: Option<&Current>) -> Standing {
        match record.map(|record| &record.result) {
            None if self.allowed.is_empty() => Standing::NotAllowed,
            None if self.has_ended => Standing::NotSent,
            None => Standing::Unresolved,
            Some(_) if self.has_failed => Standing::Failed,
            Some(None) => Standing::InFlight,
            Some(Some(_)) => Standing::Passed,
        }
    }
}

fn grants_and_audit(records: &Records) -> Result<(), Mismatch> {
    for event in real_events(records) {
        let is_named = |g: &Grant| {
            event.grant_id.as_ref() == Some(&g.grant_id)
                && event.grant_version == Some(g.version)
                && (&event.subject, &event.action) == (&g.subject, &g.action)
                && (&event.resource, &event.target) == (&g.resource, &g.target)
        };
        let names_none = event.grant_id.is_none() && event.grant_version.is_none();
        let is_fine = match event.decision {
            Decision::Allowed(_) => false,
            _ => names_none,
        };
        if !is_fine && !records.grants.iter().any(is_named) {
            return Err(Mismatch::about(
                Comparison::GrantsAndAudit,
                event.operation_key.as_str(),
                "an event names a grant that is not registered for it",
            ));
        }
    }
    Ok(())
}

fn grants_and_revocations(records: &Records, registry: &dyn RegistryPort) -> Result<(), Mismatch> {
    let failed = |why| Err(Mismatch::of(Comparison::GrantsAndRevocations, why));
    let mut revoked = HashSet::new();
    for record in &records.revocations {
        match record {
            // It need not be registered; then it never will be.
            RevocationRecord::Revoked(it) => {
                revoked.insert((it.grant_id.as_str(), it.version));
            }
            // Names a grant only if it was registered by then.
            RevocationRecord::Refused {
                grant_id, version, ..
            } => {
                let is_named = |g: &Grant| {
                    grant_id.as_ref().map_or(true, |id| *id == g.grant_id)
                        && version.map_or(true, |version| version == g.version)
                };
                let names_none = grant_id.is_none() && version.is_none();
                if !names_none && !records.grants.iter().any(is_named) {
                    return failed("a revocation names a grant that is not registered");
                }
            }
        }
    }
    let status_of = |g: &Grant| match revoked.contains(&(g.grant_id.as_str(), g.version)) {
        true => GrantStatus::Revoked,
        false => g.status,
    };
    for event in real_events(records) {
        let Decision::Denied(why) = &event.decision else {
            continue;
        };
        let is_ours = |g: &&Grant| {
            event.grant_id.as_ref() == Some(&g.grant_id) && event.grant_version == Some(g.version)
        };
        let status = records.grants.iter().find(is_ours).map(status_of);
        let says_revoked = why.reason.split("; ").any(|r| r == "grant is revoked");
        if says_revoked && status != Some(GrantStatus::Revoked) {
            return failed("the audit tells of a revocation that is not there");
        }
    }
    // The latest one of each scope is what the engine is given.
    for (i, grant) in records.grants.iter().enumerate() {
        let scope = |g: &Grant| {
            let text = [&g.subject, &g.action, &g.resource, &g.target];
            text.map(String::clone)
        };
        if records.grants[i + 1..]
            .iter()
            .any(|g| scope(g) == scope(grant))
        {
            continue;
        }
        let request = AuthorityRequest {
            subject: grant.subject.clone(),
            action: Action::PrMerge,
            resource: grant.resource.clone(),
            target: grant.target.clone(),
            pr_number: None,
            head_sha: None,
            asset: None,
        };
        let expected = Grant {
            status: status_of(grant),
            ..grant.clone()
        };
        match registry.grant(&request) {
            // Then nobody has it, which is never too much.
            Ok(None) => {}
            Ok(Some(found)) if found == expected => {}
            Ok(Some(_)) => return failed("the registry gives another grant than the files"),
            Err(_) => return failed("the registry cannot be asked"),
        }
    }
    Ok(())
}

fn operations_and_audit(records: &Records, said: &ByKey<'_>) -> Result<(), Mismatch> {
    let failed = |key: &str, why| Err(Mismatch::about(Comparison::OperationsAndAudit, key, why));
    let operations = &records.operations;
    for reserved in &operations.reserved {
        let (key, version) = reserved;
        // Each was let through by an event of its own.
        let times = operations
            .reserved
            .iter()
            .filter(|r| *r == reserved)
            .count();
        let allowed = said.get(key.as_str()).map_or(0, |said| {
            let allowed = said.allowed.iter();
            allowed
                .filter(|e| e.grant_version == Some(*version))
                .count()
        });
        if allowed < times {
            return failed(key, "it was reserved without having been let through");
        }
    }
    for (key, record) in &operations.current {
        let Some((outcome, decision_id)) = &record.result else {
            continue;
        };
        let event = real_events(records)
            .find(|e| e.decision_id == *decision_id && e.operation_key.as_str() == key);
        let is_ours = event.is_some_and(|event| match (outcome, Event::of(event)) {
            (ExecutorOutcome::CompleteAndTrigger, Some(Event::Passed)) => {
                event.grant_version == Some(record.version)
            }
            // A failure is one, whatever became of the grant since.
            (ExecutorOutcome::BlockDownstreamAndEscalate, Some(Event::Failed)) => true,
            _ => false,
        });
        if !is_ours {
            return failed(key, "its result is not the one of the event that it names");
        }
        let has_failed = said.get(key.as_str()).is_some_and(|said| said.has_failed);
        if *outcome == ExecutorOutcome::CompleteAndTrigger && has_failed {
            return failed(
                key,
                "it is completed as passed, and the audit has a failed check",
            );
        }
    }
    Ok(())
}

fn audit_and_operations(records: &Records, said: &ByKey<'_>) -> Result<(), Mismatch> {
    for (key, said) in said {
        let failed = |why| Err(Mismatch::about(Comparison::AuditAndOperations, key, why));
        let record = records.operations.current.get(*key);
        if (said.was_sent || said.has_failed) && record.is_none() {
            return failed("the audit has a result of an operation that is not on record");
        }
        let reserved = reservations(records, key);
        if said.rejections > reserved || (said.met_record && reserved == 0) {
            return failed("the audit tells of a reservation that is not on record");
        }
        if said.met_result && !record.is_some_and(|record| record.result.is_some()) {
            return failed("the audit tells of a completed operation that is not on record");
        }
    }
    Ok(())
}

fn reservations(records: &Records, key: &str) -> usize {
    let reserved = records.operations.reserved.iter();
    reserved.filter(|(reserved, _)| reserved == key).count()
}

/// The stored requests, with the operations and with the audit.
fn requests(records: &Records, said: &ByKey<'_>) -> Result<(), Mismatch> {
    let keys = records.requests.iter().map(OperationKey::for_request);
    let keys: Vec<OperationKey> = keys.collect();
    let stored = |key: &str| keys.iter().filter(|k| k.as_str() == key).count();
    for (key, _) in &records.operations.reserved {
        // Each was stored before it was reserved.
        if stored(key) < reservations(records, key) {
            return Err(Mismatch::about(
                Comparison::OperationsAndRequests,
                key,
                "there is no stored request for what was reserved",
            ));
        }
    }
    let failed = |key: &str, why| Err(Mismatch::about(Comparison::RequestsAndAudit, key, why));
    for (request, key) in records.requests.iter().zip(&keys) {
        let key = key.as_str();
        let allowed = said.get(key).map_or(&[][..], |said| &said.allowed);
        let by_subject = allowed.iter().filter(|e| e.subject == request.subject);
        let same = records.requests.iter().zip(&keys);
        let of_subject = same.filter(|(r, k)| k.as_str() == key && r.subject == request.subject);
        // Judged once before it is stored, and once more before it is reserved.
        if by_subject.count() < of_subject.count()
            || allowed.len() < stored(key) + reservations(records, key)
        {
            return failed(key, "a request was stored without having been let through");
        }
    }
    for (key, said) in said {
        if said.was_stored && stored(key) == 0 {
            return failed(key, "the audit tells of a stored request that is not there");
        }
    }
    Ok(())
}

/// Adds what the Owner settled, if each of them fits its operation.
fn settled(
    records: &Records,
    said: &ByKey<'_>,
    mut operations: Vec<Operation>,
) -> Result<Vec<Operation>, Mismatch> {
    for settlement in &records.settlements {
        let key = settlement.operation_key.as_str();
        let failed = |why| Err(Mismatch::about(Comparison::Settlements, key, why));
        let (Some(said), Some(operation)) = (
            said.get(key),
            operations.iter_mut().find(|o| o.operation_key == key),
        ) else {
            return failed("the audit does not know the operation");
        };
        if operation.settled.is_some() {
            return failed("it is settled twice");
        }
        if !said
            .allowed
            .iter()
            .any(|event| is_grant_of(settlement, event))
        {
            return failed("it was not let through by this grant");
        }
        let record = records.operations.current.get(key);
        if record.is_some_and(|record| record.version != settlement.version) {
            return failed("it was sent with another version of the grant");
        }
        if !operation.standing.settlements().contains(&settlement.kind) {
            return failed("the kind does not fit where the operation stands");
        }
        operation.settled = Some(settlement.kind);
    }
    Ok(operations)
}

fn is_grant_of(settlement: &Settlement, event: &AuditEvent) -> bool {
    event.grant_id.as_ref() == Some(&settlement.grant_id)
        && event.grant_version == Some(settlement.version)
}
