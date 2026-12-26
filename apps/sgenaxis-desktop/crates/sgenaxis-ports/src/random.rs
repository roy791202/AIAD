//! Random numbers from the operating system.

use crate::PortError;

/// Source of the random part of a new identity.
///
/// An adapter gives bytes nobody can predict, or an error. It never falls back to a
/// constant, a counter or the time: two projects would then get the same identity.
pub trait RandomPort {
    fn random_bytes(&self) -> Result<[u8; 16], PortError>;
}
