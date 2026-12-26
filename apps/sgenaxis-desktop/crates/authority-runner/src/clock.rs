//! The time of this machine.
use eluslot_authority::ports::{ClockPort, PortError};
use std::time::SystemTime;

pub struct SystemClock;

impl ClockPort for SystemClock {
    fn now_utc(&self) -> Result<String, PortError> {
        text_of(SystemTime::now())
    }
}

/// `YYYY-MM-DDTHH:MM:SSZ`, never later than it is: what is left of a second is dropped.
fn text_of(_: SystemTime) -> Result<String, PortError> {
    Err(PortError::Unavailable("not there yet".to_owned()))
}

/// The day of a time as [`SystemClock`] writes it. Days written like this sort by time.
pub(crate) fn utc_day(_: &str) -> Option<&str> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    fn after(seconds: u64) -> Result<String, PortError> {
        text_of(UNIX_EPOCH + Duration::from_secs(seconds))
    }

    /// Worked out with another program.
    #[test]
    fn s_p3_08_11_time_of_this_machine() {
        for (seconds, text) in [
            (0, "1970-01-01T00:00:00Z"),
            (951_782_399, "2000-02-28T23:59:59Z"),
            (951_782_400, "2000-02-29T00:00:00Z"),
            (951_868_800, "2000-03-01T00:00:00Z"),
            (1_798_286_706, "2026-12-26T12:05:06Z"),
            (1_798_761_599, "2026-12-31T23:59:59Z"),
            (1_798_761_600, "2027-01-01T00:00:00Z"),
            (4_107_542_400, "2100-03-01T00:00:00Z"),
            (253_402_300_799, "9999-12-31T23:59:59Z"),
        ] {
            assert_eq!(after(seconds).as_deref(), Ok(text));
            assert_eq!(utc_day(text), Some(&text[..10]));
        }
        let nearly = UNIX_EPOCH + Duration::from_millis(1_798_761_599_999);
        assert_eq!(text_of(nearly).as_deref(), Ok("2026-12-31T23:59:59Z"));
    }

    #[test]
    fn s_p3_08_11_time_that_cannot_be_told() {
        for time in [
            UNIX_EPOCH - Duration::from_secs(1),
            UNIX_EPOCH + Duration::from_secs(253_402_300_800),
        ] {
            assert!(matches!(text_of(time), Err(PortError::Unavailable(_))));
        }
    }

    #[test]
    fn s_p3_08_11_only_a_plain_time_has_a_day() {
        for text in [
            "",
            "2026-12-26",
            "2026-12-26T12:05:06",
            "2026-12-26T12:05:06z",
            "2026-12-26 12:05:06Z",
            "2026-12-26T12:05:06.5Z",
            "2026-12-26T12:05:06+00:00",
            "2026-12-26T12:05:0xZ",
            "2026-1x-26T12:05:06Z",
            "2026-13-26T12:05:06Z",
            "2026-00-26T12:05:06Z",
            "2026-12-32T12:05:06Z",
            "2026-12-00T12:05:06Z",
            "2026-12-26T24:05:06Z",
            "2026-12-26T12:60:06Z",
            "2026-12-26T12:05:60Z",
            "+026-12-26T12:05:06Z",
            "2026-12-é6T12:05:6Z",
        ] {
            assert_eq!(utc_day(text), None, "{text}");
        }
    }
}
