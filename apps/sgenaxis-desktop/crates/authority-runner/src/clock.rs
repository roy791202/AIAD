//! The time of this machine.
use eluslot_authority::ports::{ClockPort, PortError};
use std::time::{SystemTime, UNIX_EPOCH};

pub struct SystemClock;

impl ClockPort for SystemClock {
    fn now_utc(&self) -> Result<String, PortError> {
        text_of(SystemTime::now())
    }
}

/// `YYYY-MM-DDTHH:MM:SSZ`, never later than it is: what is left of a second is dropped.
fn text_of(time: SystemTime) -> Result<String, PortError> {
    let unknown = || PortError::Unavailable("the time of this machine cannot be told".to_owned());
    let seconds = time.duration_since(UNIX_EPOCH).map_err(|_| unknown())?;
    let seconds = seconds.as_secs();
    if seconds > LAST_SECOND {
        return Err(unknown());
    }
    let (year, month, day) = date_of(seconds / SECONDS_OF_A_DAY);
    let (hour, minute) = (seconds / 3600 % 24, seconds / 60 % 60);
    let second = seconds % 60;
    Ok(format!(
        "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z"
    ))
}

const SECONDS_OF_A_DAY: u64 = 86_400;
/// Of the year 9999: a later one has five digits.
const LAST_SECOND: u64 = 253_402_300_799;

/// Year, month and day of the day that is so many days after 1970-01-01.
fn date_of(mut days: u64) -> (u64, u64, u64) {
    let is_leap = |year: u64| year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let mut year = 1970;
    while days >= 365 + u64::from(is_leap(year)) {
        days -= 365 + u64::from(is_leap(year));
        year += 1;
    }
    let february = 28 + u64::from(is_leap(year));
    let mut month = 1;
    for length in [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30] {
        if days < length {
            break;
        }
        days -= length;
        month += 1;
    }
    (year, month, days + 1)
}

/// The day of a time as [`SystemClock`] writes it. Days written like this sort by time.
pub(crate) fn utc_day(text: &str) -> Option<&str> {
    let is_written_so = text.len() == PATTERN.len()
        && text
            .bytes()
            .zip(PATTERN.bytes())
            .all(|(found, at)| match at {
                b'0' => found.is_ascii_digit(),
                _ => found == at,
            });
    let within = |from: usize, least: &str, most: &str| {
        let found = text.get(from..from + 2);
        found.is_some_and(|found| (least..=most).contains(&found))
    };
    let is_time = is_written_so
        && within(5, "01", "12")
        && within(8, "01", "31")
        && within(11, "00", "23")
        && within(14, "00", "59")
        && within(17, "00", "59");
    is_time.then(|| &text[..10])
}

const PATTERN: &str = "0000-00-00T00:00:00Z";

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

    /// The last day of every month, and the first one after it.
    #[test]
    fn s_p3_08_11_every_month() {
        for (month, (seconds, last)) in (1..).zip([
            (1_769_817_600, "2026-01-31T00:00:00Z"),
            (1_772_236_800, "2026-02-28T00:00:00Z"),
            (1_774_915_200, "2026-03-31T00:00:00Z"),
            (1_777_507_200, "2026-04-30T00:00:00Z"),
            (1_780_185_600, "2026-05-31T00:00:00Z"),
            (1_782_777_600, "2026-06-30T00:00:00Z"),
            (1_785_456_000, "2026-07-31T00:00:00Z"),
            (1_788_134_400, "2026-08-31T00:00:00Z"),
            (1_790_726_400, "2026-09-30T00:00:00Z"),
            (1_793_404_800, "2026-10-31T00:00:00Z"),
            (1_795_996_800, "2026-11-30T00:00:00Z"),
            (1_798_675_200, "2026-12-31T00:00:00Z"),
        ]) {
            assert_eq!(after(seconds).as_deref(), Ok(last));
            let (year, next) = if month == 12 {
                (2027, 1)
            } else {
                (2026, month + 1)
            };
            let first = format!("{year}-{next:02}-01T00:00:00Z");
            assert_eq!(after(seconds + 86_400), Ok(first));
        }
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
