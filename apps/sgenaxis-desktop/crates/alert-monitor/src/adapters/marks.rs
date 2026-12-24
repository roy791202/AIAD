//! What the monitor must not lose (PD-ALERT-MARKS-01). Skeleton: nothing is kept yet.
use crate::ports::PortError;
use std::path::Path;

/// What the monitor writes to one card in one go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark {
    pub card_id: String,
}

#[derive(Debug, Clone, Default)]
pub struct Memory;

impl Memory {
    pub fn load(_path: &Path) -> Result<Self, PortError> {
        Ok(Self)
    }
    pub fn recovered(&self, _board: &Path) -> Result<Self, PortError> {
        Ok(Self)
    }
    pub fn red_since(&self, _card_id: &str) -> Option<&str> {
        None
    }
    pub fn written(&self) -> &[Mark] {
        &[]
    }
}
