//! STUB
use crate::adapters::seam::{CommandRunner, SecretSource};
use crate::ports::PortError;
pub fn check_credential(
    _runner: &dyn CommandRunner,
    _secrets: &dyn SecretSource,
    _repository: &str,
) -> Result<(), PortError> {
    Ok(())
}
