//! Tauri outer adapter: random numbers of the operating system for new identities.

use eluslot_ports::{PortError, RandomPort};

/// The only source of random numbers of the product.
pub(crate) struct OsRandom;

impl RandomPort for OsRandom {
    fn random_bytes(&self) -> Result<[u8; 16], PortError> {
        Err(PortError::Other("PD-P1-M01-WIZARD-UUID-01".into()))
    }
}
