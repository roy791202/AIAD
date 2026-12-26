//! Where the policy file is read from: one commit of the `main` branch of the repository that
//! the engine itself comes from. No other place can be named, so neither the repository to
//! merge into, nor a pull request, nor the files on this machine have a say.
use eluslot_authority::adapters::seam::{CommandRunner, SecretSource};
use eluslot_authority::ports::PortError;

pub struct TrustedFile<'a> {
    runner: &'a dyn CommandRunner,
    secrets: &'a dyn SecretSource,
}

impl<'a> TrustedFile<'a> {
    pub fn new(runner: &'a dyn CommandRunner, secrets: &'a dyn SecretSource) -> Self {
        Self { runner, secrets }
    }

    /// The bytes of the file as they are now. Nothing is kept from an earlier time.
    pub fn read(&self) -> Result<Vec<u8>, PortError> {
        let _ = (self.runner, self.secrets);
        Err(PortError::Unavailable("not implemented".to_owned()))
    }
}
