//! Every request that was let through, in a file that outlives the program, and the one way
//! to have a request carried out: judge it, store it, send it.
//!
//! The file serves two purposes. How many requests were let through today is counted from it,
//! and after a restart it still says what an operation in flight was about.
//!
//! Every request is one line at the end; nothing is ever rewritten. What was stored counts,
//! whatever became of it, so the count may be too high but not too low. `execute` judges once
//! more, and by then the request is stored: of several programs that send at the same time,
//! each one sees all that stored before it, and so they cannot get past the limit together.
//! They may all be refused though; that only one runs at a time is up to the program that is
//! put together from this (T25).
//!
//! This needs a disk that appends a line as a whole and shows it to everyone at once, as a
//! local one does; a network share may not.
use crate::clock::utc_day;
use eluslot_authority::app::evaluate::evaluate;
use eluslot_authority::app::execute::{execute, ExecutePorts};
use eluslot_authority::core::contracts::{
    Action, AuthorityRequest, Decision, ExecutorOutcome, OperationKey, Rationale, Refusal,
};
use eluslot_authority::ports::{ClockPort, OperationState, PortError};
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::PathBuf;

/// The first line. Without it the file was not made here, or lost its content.
pub(crate) const HEADER: &str = "{\"stored_requests\":1}\n";

/// Content that cannot be read back exactly as it was written is an error of every call, and
/// never "no request"; it stays as it is until a person has looked at it. The one thing that
/// the file cannot show is that whole lines are missing at its end: that is noticed only by
/// who has seen them.
pub struct RequestLog<'a> {
    path: PathBuf,
    clock: &'a dyn ClockPort,
    /// The most that was ever read; the file only grows.
    seen: Cell<usize>,
    /// The request that is being sent, and the day for which it was stored.
    sending: RefCell<Option<(OperationKey, String)>>,
}

impl<'a> RequestLog<'a> {
    /// For the very first start only. Rejects when there is something at the path already.
    pub fn create(path: impl Into<PathBuf>, clock: &'a dyn ClockPort) -> Result<Self, PortError> {
        let path = path.into();
        let file = OpenOptions::new().append(true).create_new(true).open(&path);
        let file = file.map_err(|e| match e.kind() {
            ErrorKind::AlreadyExists => rejected("there are stored requests already"),
            _ => unavailable("cannot be created"),
        })?;
        write(file, HEADER)?;
        Self::open(path, clock)
    }

    /// Never creates the file: without it, nobody knows what was sent before.
    pub fn open(path: impl Into<PathBuf>, clock: &'a dyn ClockPort) -> Result<Self, PortError> {
        let log = Self {
            path: path.into(),
            clock,
            seen: Cell::new(0),
            sending: RefCell::new(None),
        };
        log.read()?;
        Ok(log)
    }

    /// Judges the request, stores it if it is `ALLOWED`, and only then has it carried out.
    /// What cannot be stored is not sent. The policy behind `ports` has to count with this
    /// same log.
    pub fn send(
        &self,
        ports: &mut ExecutePorts<'_>,
        request: &AuthorityRequest,
    ) -> Result<ExecutorOutcome, Refusal> {
        self.send_by(ports, request, |store| store())
    }

    /// `stored` is given what stores the request, and returns what that returned, so that
    /// something can be done around it. Only for `record_index`.
    pub(crate) fn send_by(
        &self,
        ports: &mut ExecutePorts<'_>,
        request: &AuthorityRequest,
        stored: impl FnOnce(&dyn Fn() -> Result<String, PortError>) -> Result<String, PortError>,
    ) -> Result<ExecutorOutcome, Refusal> {
        let decision = evaluate(&mut ports.evidence, request);
        if matches!(decision, Decision::Allowed(_)) {
            let key = OperationKey::for_request(request);
            match ports.idempotency.state(&key).map(|r| r.map(|r| r.state)) {
                Ok(None) => {
                    let day = stored(&|| self.store(request)).map_err(|_| not_stored())?;
                    *self.sending.borrow_mut() = Some((key, day));
                }
                // It is stored already. Not left to `execute`, which would send it if it
                // were released in the meantime.
                Ok(Some(OperationState::InFlight)) => return Ok(ExecutorOutcome::Reconcile),
                // For good, so it is not sent again.
                Ok(Some(OperationState::Completed { .. })) => {}
                Err(_) => return Err(not_stored()),
            }
        }
        // Judges once more, now that the others can see this one.
        let result = execute(ports, request, &decision);
        *self.sending.borrow_mut() = None;
        result
    }

    /// How many other merges into the same repository were stored today, in UTC. The one that
    /// is asked about never counts, nor does it matter who asked for it.
    pub fn others_today(&self, request: &AuthorityRequest) -> Result<u64, PortError> {
        // From before the file is read, so that nothing in it is later unless the clock was
        // put back.
        let now = self.clock.now_utc()?;
        let today = utc_day(&now).ok_or_else(no_day)?;
        let key = OperationKey::for_request(request);
        // One that was let through on the day before counts there, and not today.
        let is_late = |(sent, day): &(OperationKey, String)| *sent == key && day != today;
        if self.sending.borrow().as_ref().is_some_and(is_late) {
            return Err(unavailable("are of another day by now"));
        }
        let entries = self.read()?.entries;
        // Which day it really is, nobody knows then.
        if entries.iter().any(|entry| entry.day() > Some(today)) {
            return Err(unavailable("are later than it is now"));
        }
        let others: HashSet<String> = entries
            .iter()
            .filter(|entry| entry.day() == Some(today))
            // The platform makes no difference between small and capital letters.
            .filter(|entry| {
                let stored = &entry.request.resource;
                stored.eq_ignore_ascii_case(&request.resource)
            })
            .map(|entry| OperationKey::for_request(&entry.request))
            .filter(|other| *other != key)
            .map(|other| other.as_str().to_owned())
            .collect();
        Ok(others.len() as u64)
    }

    /// What an operation in flight was about, to reconcile it: the latest request with this
    /// key. While it is in flight no other one with its key is stored.
    pub fn request(&self, operation_key: &str) -> Result<Option<AuthorityRequest>, PortError> {
        let requests = self.read()?.entries.into_iter().map(|entry| entry.request);
        let mut fitting =
            requests.filter(|r| OperationKey::for_request(r).as_str() == operation_key);
        Ok(fitting.next_back())
    }

    /// Everything that is stored, in order.
    pub(crate) fn requests(&self) -> Result<Vec<AuthorityRequest>, PortError> {
        let entries = self.read()?.entries.into_iter();
        Ok(entries.map(|entry| entry.request).collect())
    }

    /// Returns the day for which it is stored, once it can be read back. After an error it
    /// may be there all the same, and then it counts.
    fn store(&self, request: &AuthorityRequest) -> Result<String, PortError> {
        let entry = Entry {
            after: self.read()?.length,
            stored_at: self.clock.now_utc()?,
            request: request.clone(),
        };
        let line = entry.to_line();
        // What could not be read again must not be written.
        let (Some(day), true) = (
            entry.day(),
            Entry::from_line(&line).as_ref() == Some(&entry),
        ) else {
            return Err(rejected("this is not a request to store"));
        };
        let file = OpenOptions::new().append(true).open(&self.path);
        write(file.map_err(|_| unavailable("cannot be opened"))?, &line)?;
        if !self.read()?.entries.contains(&entry) {
            return Err(unavailable("have lost what was written"));
        }
        Ok(day.to_owned())
    }

    fn read(&self) -> Result<Content, PortError> {
        let text = fs::read_to_string(&self.path).map_err(|_| unavailable("cannot be read"))?;
        if text.len() < self.seen.get() {
            return Err(unavailable("are fewer than before"));
        }
        self.seen.set(text.len());
        let damaged = || unavailable("hold a damaged line");
        let lines = text.strip_prefix(HEADER).ok_or_else(damaged)?;
        let (mut entries, mut at) = (Vec::new(), HEADER.len());
        for line in lines.split_inclusive('\n') {
            // If its writer had read more than there is before it, something is gone.
            let entry = Entry::from_line(line).filter(|entry| entry.after <= at);
            entries.push(entry.ok_or_else(damaged)?);
            at += line.len();
        }
        Ok(Content {
            entries,
            length: text.len(),
        })
    }
}

struct Content {
    entries: Vec<Entry>,
    length: usize,
}

/// One line.
#[derive(PartialEq, Eq)]
struct Entry {
    /// How long the file was when its writer looked.
    after: usize,
    stored_at: String,
    request: AuthorityRequest,
}

impl Entry {
    fn day(&self) -> Option<&str> {
        utc_day(&self.stored_at)
    }

    /// In a fixed order: that of a `serde_json` object depends on how the library was built.
    /// Only for a merge: that is all that the policy allows.
    fn to_line(&self) -> String {
        let quoted = |text: &str| Value::from(text).to_string();
        format!(
            "{{\"after\":{},\"stored_at\":{},\"subject\":{},\"repository\":{},\"target\":{},\
             \"pr_number\":{},\"head_sha\":{}}}\n",
            self.after,
            quoted(&self.stored_at),
            quoted(&self.request.subject),
            quoted(&self.request.resource),
            quoted(&self.request.target),
            self.request.pr_number.unwrap_or_default(),
            quoted(self.request.head_sha.as_deref().unwrap_or_default()),
        )
    }

    /// Only a line exactly as [`Entry::to_line`] writes it, its end included. `serde_json`
    /// would silently keep the last of two equal fields; the comparison refuses that and every
    /// other field.
    fn from_line(line: &str) -> Option<Self> {
        let fields: Value = serde_json::from_str(line).ok()?;
        let text = |name: &str| fields.get(name)?.as_str().map(str::to_owned);
        let entry = Self {
            after: usize::try_from(fields.get("after")?.as_u64()?).ok()?,
            stored_at: text("stored_at")?,
            request: AuthorityRequest {
                subject: text("subject")?,
                action: Action::PrMerge,
                resource: text("repository")?,
                target: text("target")?,
                pr_number: Some(fields.get("pr_number")?.as_u64()?),
                head_sha: Some(text("head_sha")?),
                asset: None,
            },
        };
        (entry.day().is_some() && entry.to_line() == line).then_some(entry)
    }
}

fn write(mut file: File, line: &str) -> Result<(), PortError> {
    let written = file
        .write_all(line.as_bytes())
        .and_then(|()| file.sync_data());
    written.map_err(|_| unavailable("may not have been written"))
}

fn not_stored() -> Refusal {
    Refusal::Blocked(Rationale {
        reason: "the request could not be stored, so it was not sent".to_owned(),
        evidence_refs: vec!["missing:request_record".to_owned()],
    })
}

fn no_day() -> PortError {
    PortError::Unavailable("the clock gives no usable time".to_owned())
}

fn unavailable(what: &str) -> PortError {
    PortError::Unavailable(format!("the stored requests {what}"))
}

fn rejected(reason: &str) -> PortError {
    PortError::Rejected(reason.to_owned())
}
