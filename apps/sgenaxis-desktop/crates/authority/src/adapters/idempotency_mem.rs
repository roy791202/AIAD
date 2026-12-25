//! In-memory records of what was sent. They end with the program, so they cannot protect
//! a real merge: before P3 enables one, a store that survives a restart has to replace it.
#![allow(unused)] // until it is implemented
use crate::core::contracts::{ExecutorOutcome, OperationKey};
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

impl IdempotencyStorePort for InMemoryIdempotencyStore {
    fn state(&self, operation_key: &OperationKey) -> Result<Option<OperationRecord>, PortError> {
        unimplemented!("PD-DA-IDEMPOTENCY-01")
    }

    fn reserve(
        &mut self,
        operation_key: &OperationKey,
        grant_version: u64,
    ) -> Result<Option<OperationRecord>, PortError> {
        unimplemented!("PD-DA-IDEMPOTENCY-01")
    }

    fn complete(
        &mut self,
        operation_key: &OperationKey,
        grant_version: u64,
        outcome: ExecutorOutcome,
    ) -> Result<(), PortError> {
        unimplemented!("PD-DA-IDEMPOTENCY-01")
    }

    fn release(
        &mut self,
        operation_key: &OperationKey,
        grant_version: u64,
    ) -> Result<(), PortError> {
        unimplemented!("PD-DA-IDEMPOTENCY-01")
    }

    fn in_flight(&self) -> Result<Vec<(String, OperationRecord)>, PortError> {
        unimplemented!("PD-DA-IDEMPOTENCY-01")
    }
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
        store.reserve(&key, 1).unwrap();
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
        failed(store.reserve(&key, 1).map(|_| ()));
        failed(store.complete(&key, 1, ExecutorOutcome::CompleteAndTrigger));
        failed(store.release(&key, 1));
        failed(store.in_flight().map(|_| ()));
    }
}
