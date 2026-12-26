//! `ClockPort` over the system clock: UTC, whole seconds, ending in `Z`.
use crate::ports::ClockPort;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl ClockPort for SystemClock {
    fn now_rfc3339(&self) -> String {
        // A clock set before 1970 reads as 1970: every baseline is then in the
        // future, and nothing is judged.
        let since = SystemTime::now().duration_since(UNIX_EPOCH);
        utc_rfc3339(since.map_or(0, |d| d.as_secs()))
    }
}

/// `YYYY-MM-DDTHH:MM:SSZ` of seconds since 1970-01-01.
pub fn utc_rfc3339(epoch_secs: u64) -> String {
    let (days, secs) = (epoch_secs / 86_400, epoch_secs % 86_400);
    // Years start in March here, so a leap day is the last day of its year.
    let shifted = days + 719_468;
    let era = shifted / 146_097;
    let doe = shifted % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        secs / 3600,
        secs / 60 % 60,
        secs % 60
    )
}
