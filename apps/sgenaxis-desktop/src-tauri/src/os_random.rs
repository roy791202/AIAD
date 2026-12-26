//! Tauri outer adapter: random numbers of the operating system for new identities.

use eluslot_ports::{PortError, RandomPort};

/// The only source of random numbers of the product.
pub(crate) struct OsRandom;

impl RandomPort for OsRandom {
    fn random_bytes(&self) -> Result<[u8; 16], PortError> {
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes).map_err(|e| {
            PortError::Other(format!("the operating system gave no random numbers: {e}"))
        })?;
        Ok(bytes)
    }
}
