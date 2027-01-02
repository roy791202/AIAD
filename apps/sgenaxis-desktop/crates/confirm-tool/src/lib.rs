//! For the verifier: whether the runs that `ci` and `security` of a pull request go by may be
//! confirmed. It goes through every rule of 09-open-decisions.md, section 2, and prints a
//! record. It only reads: there is no command here that writes, and no way to ask for one.
//!
//! What cannot be told counts as not shown, never as fine. The engine does not use anything
//! of this, and its own list of commands is not touched.
#![deny(unsafe_code)]
pub mod asked;
mod bash;
pub mod commands;
pub mod credential;
pub mod folders;
pub mod gh_runner;
mod loaded;
mod platform;
mod powershell;
pub mod record;
pub mod references;
pub mod rules;
mod script;
mod text;
mod yaml;

use asked::Asked;
use credential::Credential;
use eluslot_authority::adapters::seam::CommandRunner;
use eluslot_authority::ports::{ClockPort, PortError};
use folders::Folders;
use record::Record;
use std::ffi::OsString;
use std::io::Read;
use std::path::Path;

/// What is printed, and the exit code.
#[derive(Debug, PartialEq, Eq)]
pub struct Ended {
    pub code: u8,
    pub out: String,
    pub err: String,
}

/// What a run needs from outside.
pub struct Outside<'a> {
    /// Gives what starts `gh`, for the folder in which it may work.
    #[allow(clippy::type_complexity)]
    pub runner: &'a dyn Fn(&Path) -> Result<Box<dyn CommandRunner>, PortError>,
    pub clock: &'a dyn ClockPort,
    /// The list of the Owner, as it is built in.
    pub folders: &'a [u8],
    /// The commit that the tool was built of; empty if it is not known.
    pub built_of: &'a str,
}

/// 0: every rule holds, for every gate. 1: one does not, or cannot be told. 2: not checked.
pub fn run(args: impl Iterator<Item = OsString>, input: impl Read, outside: &Outside<'_>) -> Ended {
    match checked(args, input, outside) {
        Ok(record) => Ended {
            code: u8::from(!record.is_all_shown()),
            out: record.to_string(),
            err: String::new(),
        },
        Err(why) => Ended {
            code: 2,
            out: String::new(),
            err: format!("nothing was checked: {why}\n"),
        },
    }
}

fn checked(
    args: impl Iterator<Item = OsString>,
    input: impl Read,
    outside: &Outside<'_>,
) -> Result<Record, &'static str> {
    let asked = Asked::from(args)?;
    let folders = Folders::parse(outside.folders)?;
    let time = outside.clock.now_utc();
    let time = time.map_err(|_| "the time cannot be told")?;
    let credential = Credential::read(input)?;
    let runner = (outside.runner)(&asked.work);
    let runner = runner.map_err(|_| "gh cannot be started from there")?;
    let found = rules::check(&*runner, &credential, &folders, &asked, outside.built_of)?;
    Ok(Record {
        asked,
        time,
        built_of: outside.built_of.to_owned(),
        found,
    })
}
