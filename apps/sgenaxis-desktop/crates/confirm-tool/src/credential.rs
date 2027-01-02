//! The credential of the verification App, good for an hour. It is taken from the standard
//! input once and only handed on to `gh`. There is no other place that it may come from, and
//! no login that stands in for it.
use eluslot_authority::adapters::seam::{Secret, SecretSource};
use eluslot_authority::ports::PortError;
use std::io::Read;

/// Those of today have about 520 characters; the platform may make them longer.
const LONGEST: usize = 4096;
const START: &str = "ghs_";
const SHORTEST: usize = 40;

/// It cannot be printed.
pub struct Credential(Secret);

impl Credential {
    /// Everything up to the end of the input. One line break at the end does not belong to it.
    pub fn read(input: impl Read) -> Result<Self, &'static str> {
        // One answer for all that can be wrong: it must not tell anything about the content.
        const NONE: &str = "no usable credential came on the standard input";
        let mut text = String::new();
        let most = LONGEST as u64 + 3;
        input
            .take(most)
            .read_to_string(&mut text)
            .map_err(|_| NONE)?;
        let line = text.strip_suffix('\n').unwrap_or(&text);
        let line = line.strip_suffix('\r').unwrap_or(line);
        if !is_of_an_installation(line) {
            return Err(NONE);
        }
        Ok(Self(Secret::new(line)))
    }
}

impl SecretSource for Credential {
    fn secret(&self) -> Result<Secret, PortError> {
        Ok(Secret::new(self.0.reveal()))
    }
}

/// Only what an App gets for an installation. A token of a person is none, and the key of
/// the App even less.
fn is_of_an_installation(text: &str) -> bool {
    (SHORTEST..=LONGEST).contains(&text.len())
        && text.strip_prefix(START).is_some_and(|rest| {
            rest.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
        })
}
