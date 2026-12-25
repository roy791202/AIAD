//! In-memory records of what was sent. They end with the program, so they cannot protect
//! a real merge: before P3 enables one, a store that survives a restart has to replace it.
use crate::core::contracts::{is_clear_text, utc_instant, ExecutorOutcome, OperationKey};
use crate::ports::{IdempotencyStorePort, OperationRecord, OperationState, PortError};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// A clone is another handle to the same records, for callers that run side by side.
#[derive(Debug, Clone, Default)]
pub struct InMemoryIdempotencyStore {
    shared: Arc<Mutex<Shared>>,
}

#[derive(Debug, Default)]
struct Shared {
    records: HashMap<OperationKey, OperationRecord>,
    unavailable: bool,
}

impl InMemoryIdempotencyStore {
    /// While set, every call fails and changes nothing.
    pub fn set_unavailable(&self, unavailable: bool) {
        let shared = self.shared.lock();
        shared.unwrap_or_else(PoisonError::into_inner).unavailable = unavailable;
    }

    /// One call holds the lock from its check to its change, so calls cannot interleave.
    /// Records that a panic may have left half changed are an error, never "no record".
    fn open(&self) -> Result<MutexGuard<'_, Shared>, PortError> {
        let shared = self.shared.lock().ok().filter(|s| !s.unavailable);
        shared.ok_or_else(|| PortError::Unavailable("operation records".to_owned()))
    }
}

impl Shared {
    /// The record, if it is in flight for this grant version.
    fn in_flight(
        &mut self,
        operation_key: &OperationKey,
        grant_version: u64,
    ) -> Result<&mut OperationRecord, PortError> {
        let record = self.records.get_mut(operation_key);
        record
            .filter(|r| r.grant_version == grant_version && r.state == OperationState::InFlight)
            .ok_or_else(|| rejected("the operation is not in flight for this grant version"))
    }
}

impl IdempotencyStorePort for InMemoryIdempotencyStore {
    fn state(&self, operation_key: &OperationKey) -> Result<Option<OperationRecord>, PortError> {
        Ok(self.open()?.records.get(operation_key).cloned())
    }

    fn reserve(
        &mut self,
        operation_key: &OperationKey,
        grant_version: u64,
        reserved_at: &str,
    ) -> Result<Option<OperationRecord>, PortError> {
        let mut shared = self.open()?;
        if utc_instant(reserved_at).is_none() {
            return Err(rejected("this is not a real time"));
        }
        if let Some(record) = shared.records.get(operation_key) {
            return Ok(Some(record.clone()));
        }
        let record = OperationRecord {
            grant_version,
            reserved_at: reserved_at.to_owned(),
            state: OperationState::InFlight,
        };
        shared.records.insert(operation_key.clone(), record);
        Ok(None)
    }

    fn complete(
        &mut self,
        operation_key: &OperationKey,
        grant_version: u64,
        outcome: ExecutorOutcome,
        decision_id: &str,
    ) -> Result<(), PortError> {
        let mut shared = self.open()?;
        match outcome {
            ExecutorOutcome::CompleteAndTrigger | ExecutorOutcome::BlockDownstreamAndEscalate => {}
            _ => return Err(rejected("this outcome does not end an operation")),
        }
        if !is_clear_text(decision_id) {
            return Err(rejected("the result names no audit event"));
        }
        let record = shared.in_flight(operation_key, grant_version)?;
        record.state = OperationState::Completed {
            outcome,
            decision_id: decision_id.to_owned(),
        };
        Ok(())
    }

    fn release(
        &mut self,
        operation_key: &OperationKey,
        grant_version: u64,
    ) -> Result<(), PortError> {
        let mut shared = self.open()?;
        shared.in_flight(operation_key, grant_version)?;
        shared.records.remove(operation_key);
        Ok(())
    }

    /// Sorted by key.
    fn in_flight(&self) -> Result<Vec<(String, OperationRecord)>, PortError> {
        let shared = self.open()?;
        let stuck = shared.records.iter();
        let stuck = stuck.filter(|(_, record)| record.state == OperationState::InFlight);
        let mut stuck: Vec<_> = stuck
            .map(|(key, record)| (key.as_str().to_owned(), record.clone()))
            .collect();
        stuck.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(stuck)
    }
}

fn rejected(reason: &str) -> PortError {
    PortError::Rejected(reason.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::contracts::{Action, AuthorityRequest};

    /// Only from in here can the lock be held while something panics.
    #[test]
    fn s_da_05_3_damaged_records_are_an_error() {
        let key = OperationKey::for_request(&AuthorityRequest {
            subject: "agent-x".to_owned(),
            action: Action::PrMerge,
            resource: "example/repo".to_owned(),
            target: "develop".to_owned(),
            pr_number: Some(7),
            head_sha: Some("1".repeat(40)),
            asset: None,
        });
        let mut store = InMemoryIdempotencyStore::default();
        store.reserve(&key, 1, "2026-12-15T00:00:00Z").unwrap();
        let other = store.clone();
        let panicked = std::thread::spawn(move || {
            let _held = other.shared.lock();
            std::panic::resume_unwind(Box::new("stopped"));
        });
        assert!(panicked.join().is_err());
        // Switching the fake off and on does not repair it.
        store.set_unavailable(false);
        let failed = |result: Result<(), PortError>| {
            assert!(matches!(result, Err(PortError::Unavailable(_))));
        };
        failed(store.state(&key).map(|_| ()));
        failed(store.reserve(&key, 1, "2026-12-15T00:00:01Z").map(|_| ()));
        failed(store.complete(&key, 1, ExecutorOutcome::CompleteAndTrigger, "decision-1"));
        failed(store.release(&key, 1));
        failed(store.in_flight().map(|_| ()));
    }
}
