//! Which version of the program this is: `build.rs` works it out from the sources when the
//! program is built. What it covers, and how, is written there.
use eluslot_authority::ports::PortError;

/// Of the sources that this program was built from.
pub fn of_this_build() -> Result<String, PortError> {
    checked(env!("AUTHORITY_LOOP_FINGERPRINT"))
}

/// Empty if it could not be worked out. The program is built all the same, and lets nothing
/// through.
fn checked(text: &str) -> Result<String, PortError> {
    let is_digit = |b: u8| matches!(b, b'0'..=b'9' | b'a'..=b'f');
    if text.len() != 64 || !text.bytes().all(is_digit) {
        let why = "it is not known which version of the program this is";
        return Err(PortError::Unavailable(why.to_owned()));
    }
    Ok(text.to_owned())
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
