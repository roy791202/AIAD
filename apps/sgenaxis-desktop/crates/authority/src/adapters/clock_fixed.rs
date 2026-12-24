//! Clock fake: always the same time.
use crate::ports::{ClockPort, PortError};
use std::sync::atomic::{AtomicBool, Ordering};

pub struct FixedClock {
    now: String,
    unavailable: AtomicBool,
}

impl FixedClock {
    /// `now` is returned as given, even when it is not a valid time.
    pub fn new(now: impl Into<String>) -> Self {
        Self {
            now: now.into(),
            unavailable: AtomicBool::new(false),
        }
    }

    pub fn set_unavailable(&self, unavailable: bool) {
        self.unavailable.store(unavailable, Ordering::SeqCst);
    }
}

impl ClockPort for FixedClock {
    fn now_utc(&self) -> Result<String, PortError> {
        if self.unavailable.load(Ordering::SeqCst) {
            return Err(PortError::Unavailable("clock".to_owned()));
        }
        Ok(self.now.clone())
    }
}
