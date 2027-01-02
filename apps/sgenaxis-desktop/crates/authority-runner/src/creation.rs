//! Makes the record files and their index, for the very first start and only then. The Owner
//! does this once, as an act of its own: a start never makes one of them.
//!
//! The six records come first and the index last, so it is done only when the index has its
//! first line. Whatever stands in the way, or is left when this is cut off, stays as it is:
//! nothing is ever removed or made complete here. Until the Owner has looked at it and put it
//! away, neither this nor a start goes on.
use crate::alone::Alone;
use crate::assembly::{NotStarted, Places};
use crate::own_file::{has_one_name, is_plain_file};
use crate::record_files::RecordFile;
use crate::record_index::{first_entry, Found, RecordIndex};
use crate::{request_log, settlement};
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

/// One of the seven.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kept {
    Record(RecordFile),
    Index,
}

/// How one of the seven is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Missing,
    /// It has nothing but what it is made with, or a part of that if this was cut off.
    AsMade,
    /// There is something in it, or it is no single plain file, or it cannot be read.
    Other,
}

/// All seven, in the order in which they are made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Survey(pub Vec<(Kept, State)>);

impl Survey {
    pub fn has_none(&self) -> bool {
        self.0.iter().all(|(_, state)| *state == State::Missing)
    }

    pub fn has_all(&self) -> bool {
        self.0.iter().all(|(_, state)| *state != State::Missing)
    }
}

impl fmt::Display for Survey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, (file, state)) in self.0.iter().enumerate() {
            let state = match state {
                State::Missing => "missing",
                State::AsMade => "as it was made",
                State::Other => "not as it was made",
            };
            let comma = if i == 0 { "" } else { ", " };
            match file {
                Kept::Record(file) => write!(f, "{comma}{file:?} {state}")?,
                Kept::Index => write!(f, "{comma}Index {state}")?,
            }
        }
        Ok(())
    }
}

/// Why it is not done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotCreated {
    /// The places cannot be used, or somebody is using them. Nothing was made.
    Places(NotStarted),
    /// All seven are there, so this was done before. Nothing was changed.
    Before(Survey),
    /// Some of them are there, or not all are finished: from an earlier time, or because it
    /// went wrong now. It is for the Owner to put them away.
    Left(Survey),
    /// It went wrong, and not one of them is there.
    Nothing,
}

impl fmt::Display for NotCreated {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Places(why) => write!(f, "not created: {why}"),
            Self::Before(found) => write!(f, "created before: {found}"),
            Self::Left(found) => write!(f, "not created, and only the Owner can go on: {found}"),
            Self::Nothing => f.write_str("not created; no file was made"),
        }
    }
}

impl std::error::Error for NotCreated {}

/// What each of them is made with. Those of the engine are its own; that they are the same is
/// for the tests to say.
const MADE_WITH: [(RecordFile, &str); 6] = [
    (RecordFile::Requests, request_log::HEADER),
    (RecordFile::Operations, "{\"operation_records\":1}\n"),
    (RecordFile::Audit, ""),
    (RecordFile::Grants, "{\"grants\":1}\n"),
    (RecordFile::Revocations, "{\"revocations\":1}\n"),
    (RecordFile::Settlements, settlement::HEADER),
];

/// Looks at all seven and changes nothing.
pub(crate) fn survey(places: &Places) -> Survey {
    let records = MADE_WITH.iter().map(|(file, text)| {
        let state = state(places.records.of(*file), text);
        (Kept::Record(*file), state)
    });
    let mut all: Vec<(Kept, State)> = records.collect();
    // Without the six there is no first line; then only an empty one is as it was made.
    let line = first_entry(&places.records).unwrap_or_default();
    all.push((Kept::Index, state(&places.index, &line)));
    Survey(all)
}

fn state(path: &Path, made_with: &str) -> State {
    match fs::symlink_metadata(path) {
        Err(why) if why.kind() == ErrorKind::NotFound => return State::Missing,
        Err(_) => return State::Other,
        Ok(_) if !is_plain_file(path) || !has_one_name(path) => return State::Other,
        Ok(_) => {}
    }
    match fs::read_to_string(path) {
        Ok(text) if made_with.starts_with(&text) => State::AsMade,
        _ => State::Other,
    }
}

/// `folder` is where the records will be, and `index` the full path of their index. Both
/// folders have to be there.
pub fn create(folder: &Path, index: &Path) -> Result<(), NotCreated> {
    create_with(folder, index, &|_| {})
}

/// `before` is told of each file right before it is made. Only for the tests, which are not
/// part of the program and get in the way there.
pub(crate) fn create_with(
    folder: &Path,
    index: &Path,
    before: &dyn Fn(Kept),
) -> Result<(), NotCreated> {
    let places = Places::in_folder(folder, index).map_err(NotCreated::Places)?;
    let _alone =
        Alone::with(&places.lock).map_err(|why| NotCreated::Places(NotStarted::not_alone(why)))?;
    places.is_same_folder().map_err(NotCreated::Places)?;
    let found = survey(&places);
    if !found.has_none() {
        return Err(if is_finished(&places) {
            NotCreated::Before(found)
        } else {
            NotCreated::Left(found)
        });
    }
    let made = make_all(&places, before);
    let index = RecordIndex::open(&places.records, &places.index);
    let is_done = || index.is_ok_and(|index| index.look() == Ok(Found::Same));
    if made.is_some() && is_done() {
        return Ok(());
    }
    let found = survey(&places);
    Err(match found.has_none() {
        true => NotCreated::Nothing,
        false => NotCreated::Left(found),
    })
}

fn make_all(places: &Places, before: &dyn Fn(Kept)) -> Option<()> {
    for (file, text) in MADE_WITH {
        before(Kept::Record(file));
        make(places.records.of(file), text)?;
    }
    before(Kept::Index);
    let line = first_entry(&places.records).ok()?;
    make(&places.index, &line)
}

/// Never touches one that is there.
fn make(path: &PathBuf, text: &str) -> Option<()> {
    let file = OpenOptions::new().append(true).create_new(true).open(path);
    let mut file = file.ok()?;
    file.write_all(text.as_bytes()).ok()?;
    file.sync_all().ok()
}

/// All seven are there, and the index has its first line at least. What is wrong with them
/// otherwise is for a start to say.
pub(crate) fn is_finished(places: &Places) -> bool {
    let is_plain = |path: &Path| is_plain_file(path) && has_one_name(path);
    let records = MADE_WITH.iter().map(|(file, _)| places.records.of(*file));
    let text = fs::read_to_string(&places.index).unwrap_or_default();
    records.chain([&places.index]).all(|path| is_plain(path)) && text.contains('\n')
}
