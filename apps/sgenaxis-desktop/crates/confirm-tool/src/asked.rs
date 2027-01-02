//! What the verifier asks for.
use crate::text::{is_number, is_repository};
use std::ffi::OsString;
use std::path::PathBuf;

pub const USAGE: &str = "expected: --repository <owner/name> --pull-request <number> \
    --work <full path of an existing folder>, each once, and the credential on the standard input";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    pub repository: String,
    pub number: u64,
    /// Where `gh` gets an empty folder of its own.
    pub work: PathBuf,
}

impl Asked {
    /// Each of them has to be there once, and nothing else is known. The error repeats
    /// nothing of what was given: it could be a credential in the wrong place.
    pub fn from(mut args: impl Iterator<Item = OsString>) -> Result<Self, &'static str> {
        let (mut repository, mut number, mut work) = (None, None, None);
        while let Some(name) = args.next() {
            let value = args.next().ok_or(USAGE)?;
            let is_again = match name.to_str() {
                Some("--work") => work.replace(PathBuf::from(value)).is_some(),
                Some("--repository") => repository.replace(value).is_some(),
                Some("--pull-request") => number.replace(value).is_some(),
                _ => true,
            };
            if is_again {
                return Err(USAGE);
            }
        }
        let text = |value: Option<OsString>| value.and_then(|value| value.into_string().ok());
        Ok(Self {
            repository: text(repository)
                .filter(|name| is_repository(name))
                .ok_or(USAGE)?,
            number: text(number)
                .filter(|number| is_number(number))
                .and_then(|number| number.parse().ok())
                .ok_or(USAGE)?,
            work: work.filter(|work| work.is_absolute()).ok_or(USAGE)?,
        })
    }
}
