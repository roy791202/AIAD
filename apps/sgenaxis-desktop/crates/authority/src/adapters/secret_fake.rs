//! Secret fake: holds a made-up credential, or none. Never give it a real one.
use crate::adapters::seam::{Secret, SecretSource};
use crate::ports::PortError;

#[derive(Default)]
pub struct FakeSecretSource {
    text: Option<String>,
}

impl FakeSecretSource {
    /// Without this it has none.
    pub fn with_secret(text: impl Into<String>) -> Self {
        Self {
            text: Some(text.into()),
        }
    }
}

impl SecretSource for FakeSecretSource {
    fn secret(&self) -> Result<Secret, PortError> {
        let text = self.text.clone();
        text.map(Secret::new)
            .ok_or_else(|| PortError::Unavailable("no credential".to_owned()))
    }
}
