//! PD-SETTINGS-LIVE-SWITCH-01: asks which folder is at a path, and never waits longer for it than
//! a user can. A drive that does not answer may hold a call for minutes, and nothing can end it;
//! so the call is made in a thread of its own, and there is at most one for a path.

use std::collections::HashMap;
use std::sync::{mpsc, Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use eluslot_ports::{FolderIdentityPort, PortError};

/// How long a check of the project folder may take.
pub const FOLDER_TIME_LIMIT: Duration = Duration::from_secs(5);

const NOT_FOUND: &str = "找不到專案資料夾";
const UNKNOWN: &str = "無法確認專案資料夾";
const TOO_SLOW: &str = "專案資料夾太久沒有回應";

/// Which folder is there, or why that is not known.
pub type FolderFound = Result<String, &'static str>;

pub struct FolderChecks {
    folders: Arc<dyn FolderIdentityPort>,
    limit: Duration,
    calls: Arc<Calls>,
}

/// The paths for which a call is on its way, and since when.
#[derive(Default)]
struct Calls {
    since: Mutex<HashMap<String, Instant>>,
    one_ended: Condvar,
}

/// One call. It ends in any case, also by a panic.
struct Call {
    calls: Arc<Calls>,
    path: String,
}

impl Drop for Call {
    fn drop(&mut self) {
        let mut since = self
            .calls
            .since
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        since.remove(&self.path);
        self.calls.one_ended.notify_all();
    }
}

impl FolderChecks {
    pub fn new(folders: Arc<dyn FolderIdentityPort>) -> Self {
        Self::with_limit(folders, FOLDER_TIME_LIMIT)
    }

    pub fn with_limit(folders: Arc<dyn FolderIdentityPort>, limit: Duration) -> Self {
        Self {
            folders,
            limit,
            calls: Arc::default(),
        }
    }

    /// The folder that is at `path` now: the answer is never older than the question. It waits,
    /// so it is not for the main thread, nor for who holds a lock.
    pub fn ask(&self, path: &str) -> FolderFound {
        let asked = Instant::now();
        let mut since = self
            .calls
            .since
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        while let Some(begun) = since.get(path) {
            // A call that is late already will not be quicker for this question.
            let waited = begun.elapsed().max(asked.elapsed());
            if waited >= self.limit {
                return Err(TOO_SLOW);
            }
            let ended = &self.calls.one_ended;
            since = ended
                .wait_timeout(since, self.limit - waited)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        since.insert(path.to_owned(), Instant::now());
        drop(since);

        let call = Call {
            calls: self.calls.clone(),
            path: path.to_owned(),
        };
        let folders = self.folders.clone();
        let (answer, answered) = mpsc::channel();
        let thread = std::thread::Builder::new().name("folder-check".into());
        let begun = thread.spawn(move || {
            let found = folders.folder_identity(&call.path);
            drop(call);
            // Nobody listens any more if it took too long.
            let _ = answer.send(found);
        });
        if begun.is_err() {
            return Err(UNKNOWN);
        }
        match answered.recv_timeout(self.limit.saturating_sub(asked.elapsed())) {
            Ok(Ok(folder)) => Ok(folder),
            Ok(Err(PortError::NotFound(_))) => Err(NOT_FOUND),
            Err(mpsc::RecvTimeoutError::Timeout) => Err(TOO_SLOW),
            _ => Err(UNKNOWN),
        }
    }
}

#[cfg(test)]
#[path = "folder_check_tests.rs"]
mod tests;
