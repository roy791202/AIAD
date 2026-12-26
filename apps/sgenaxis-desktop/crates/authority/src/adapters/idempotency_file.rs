//! Records of what was sent, in a file that outlives the program. Shell: keeps nothing yet.
use crate::core::contracts::{ExecutorOutcome, OperationKey};
use crate::ports::{IdempotencyStorePort, OperationRecord, PortError};
use std::path::PathBuf;

pub struct FileIdempotencyStore;

impl FileIdempotencyStore {
    pub fn create(_path: impl Into<PathBuf>) -> Result<Self, PortError> {
        Ok(Self)
    }

    pub fn open(_path: impl Into<PathBuf>) -> Result<Self, PortError> {
        Ok(Self)
    }
}

fn not_yet<T>() -> Result<T, PortError> {
    Err(PortError::Unavailable("operation records".to_owned()))
}

impl IdempotencyStorePort for FileIdempotencyStore {
    fn state(&self, _: &OperationKey) -> Result<Option<OperationRecord>, PortError> {
        not_yet()
    }
    fn reserve(
        &mut self,
        _: &OperationKey,
        _: u64,
        _: &str,
    ) -> Result<Option<OperationRecord>, PortError> {
        not_yet()
    }
    fn complete(
        &mut self,
        _: &OperationKey,
        _: u64,
        _: ExecutorOutcome,
        _: &str,
    ) -> Result<(), PortError> {
        not_yet()
    }
    fn release(&mut self, _: &OperationKey, _: u64) -> Result<(), PortError> {
        not_yet()
    }
    fn in_flight(&self) -> Result<Vec<(String, OperationRecord)>, PortError> {
        not_yet()
    }
}
