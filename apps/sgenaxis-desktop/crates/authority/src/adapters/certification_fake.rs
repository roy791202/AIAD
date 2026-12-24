//! Certification fake: the same answer for every grant.
use crate::core::contracts::{CertificationStatus, Grant};
use crate::ports::{CertificationPort, PortError};
use std::sync::atomic::{AtomicBool, Ordering};

pub struct FakeCertification {
    status: CertificationStatus,
    unavailable: AtomicBool,
}

impl FakeCertification {
    pub fn new(status: CertificationStatus) -> Self {
        Self {
            status,
            unavailable: AtomicBool::new(false),
        }
    }

    pub fn set_unavailable(&self, unavailable: bool) {
        self.unavailable.store(unavailable, Ordering::SeqCst);
    }
}

impl CertificationPort for FakeCertification {
    fn certification(&self, _grant: &Grant) -> Result<CertificationStatus, PortError> {
        if self.unavailable.load(Ordering::SeqCst) {
            return Err(PortError::Unavailable("certification".to_owned()));
        }
        Ok(self.status)
    }
}
