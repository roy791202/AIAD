//! Which version of the program this is: `build.rs` works it out from the sources when the
//! program is built. What it covers, and how, is written there.
use eluslot_authority::ports::PortError;

/// Of the sources that this program was built from.
pub fn of_this_build() -> Result<String, PortError> {
    checked("")
}

fn checked(_: &str) -> Result<String, PortError> {
    Err(PortError::Unavailable("not there yet".to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn s_p3_08_11_fingerprint_that_is_missing() {
        let good = "0123456789abcdef".repeat(4);
        assert_eq!(checked(&good), Ok(good.clone()));
        for text in [
            "",
            "0",
            &good[1..],
            &format!("{good}0"),
            &"g".repeat(64),
            &"A".repeat(64),
        ] {
            assert!(
                matches!(checked(text), Err(PortError::Unavailable(_))),
                "{text}"
            );
        }
    }
}
