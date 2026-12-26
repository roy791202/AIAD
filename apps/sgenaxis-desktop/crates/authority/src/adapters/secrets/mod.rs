//! Loads the platform credential from the environment, each time it is asked for. This is
//! the only place that may read the environment.
//!
//! The test and the production credential are two sources, and neither stands in for the
//! other. There is no fallback to a login that happens to be on the machine: it could
//! belong to a person.
use crate::adapters::seam::{Secret, SecretSource};
use crate::ports::PortError;
use std::ffi::OsString;

/// The names of the variables. Besides this only a test spells them out, so that they do
/// not change unnoticed.
pub const TEST_VARIABLE: &str = "ELUSLOT_AUTHORITY_TEST_GITHUB_TOKEN";
pub const PRODUCTION_VARIABLE: &str = "ELUSLOT_AUTHORITY_PROD_GITHUB_TOKEN";

pub struct EnvSecretSource {
    variable: &'static str,
    read: fn(&str) -> Option<OsString>,
}

impl EnvSecretSource {
    pub fn for_test() -> Self {
        Self::reading(TEST_VARIABLE)
    }

    pub fn for_production() -> Self {
        Self::reading(PRODUCTION_VARIABLE)
    }

    fn reading(variable: &'static str) -> Self {
        Self {
            variable,
            read: |variable| std::env::var_os(variable),
        }
    }
}

impl SecretSource for EnvSecretSource {
    fn secret(&self) -> Result<Secret, PortError> {
        let text = (self.read)(self.variable).and_then(|text| text.into_string().ok());
        // One answer for all that can be wrong: it must not tell anything about the content.
        text.filter(|text| is_fine_grained_token(text))
            .map(Secret::new)
            .ok_or_else(|| {
                PortError::Unavailable(format!("no usable credential in {}", self.variable))
            })
    }
}

/// Only the kind of token that can be limited to one repository (P3-OQ-2). Nothing is
/// trimmed: a value with anything around it was not set as intended.
fn is_fine_grained_token(text: &str) -> bool {
    const LONGEST: usize = 255;
    let rest = text.strip_prefix("github_pat_").unwrap_or_default();
    !rest.is_empty()
        && text.len() <= LONGEST
        && rest.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Every source here reads from a stand-in, never from the real environment.
#[cfg(test)]
mod tests {
    use super::*;

    /// Shaped like a token, and none.
    const FAKE: &str = "github_pat_FAKE_TEST";

    fn with(read: fn(&str) -> Option<OsString>) -> EnvSecretSource {
        EnvSecretSource {
            read,
            ..EnvSecretSource::for_test()
        }
    }

    #[test]
    fn s_p3_02_1_loads_from_source() {
        let source = with(|_| Some(FAKE.into()));
        for _ in 0..2 {
            assert_eq!(source.secret().unwrap().reveal(), FAKE);
        }
        assert!(!format!("{:?}", source.secret()).contains("FAKE"));
        // The longest one that is accepted.
        let longest = with(|_| Some(format!("{FAKE:0<255}").into()));
        assert_eq!(longest.secret().unwrap().reveal().len(), 255);
    }

    /// As settled in 09 of the P3 plan. A common name could hold a login of a person.
    #[test]
    fn s_p3_02_1_variables_have_the_settled_names() {
        assert_eq!(TEST_VARIABLE, "ELUSLOT_AUTHORITY_TEST_GITHUB_TOKEN");
        assert_eq!(PRODUCTION_VARIABLE, "ELUSLOT_AUTHORITY_PROD_GITHUB_TOKEN");
    }

    /// Each source asks for its own variable, and for no other one when that has nothing.
    #[test]
    fn s_p3_02_1_each_source_has_its_own_variable() {
        let test = EnvSecretSource {
            read: |name| (name == TEST_VARIABLE).then(|| "github_pat_FAKE_1".into()),
            ..EnvSecretSource::for_test()
        };
        assert_eq!(test.secret().unwrap().reveal(), "github_pat_FAKE_1");
        let production = EnvSecretSource {
            read: |name| (name == PRODUCTION_VARIABLE).then(|| "github_pat_FAKE_2".into()),
            ..EnvSecretSource::for_production()
        };
        assert_eq!(production.secret().unwrap().reveal(), "github_pat_FAKE_2");

        // Everything else is set, and none of it is taken.
        let test = EnvSecretSource {
            read: |name| (name != TEST_VARIABLE).then(|| FAKE.into()),
            ..EnvSecretSource::for_test()
        };
        let production = EnvSecretSource {
            read: |name| (name != PRODUCTION_VARIABLE).then(|| FAKE.into()),
            ..EnvSecretSource::for_production()
        };
        for source in [test, production] {
            let error = source.secret().unwrap_err();
            // Which variable is missing is no secret, and is what a person has to know.
            assert_eq!(
                error,
                PortError::Unavailable(format!("no usable credential in {}", source.variable))
            );
        }
    }

    /// The same answer whatever is wrong, so that it says nothing about the content.
    #[test]
    fn s_p3_02_2_missing_is_unavailable_no_leak() {
        let refused: [fn(&str) -> Option<OsString>; 14] = [
            |_| None,
            |_| Some("".into()),
            |_| Some(" \t\n".into()),
            |_| Some("github_pat_".into()),
            |_| Some("FAKE_TEST".into()),
            |_| Some("ghp_FAKE_TEST".into()),
            |_| Some("GITHUB_PAT_FAKE_TEST".into()),
            // Not tidied up: whoever set it has to look at it.
            |_| Some(format!(" {FAKE}").into()),
            |_| Some(format!("{FAKE}\n").into()),
            |_| Some(format!("{FAKE} {FAKE}").into()),
            |_| Some(format!("\"{FAKE}\"").into()),
            |_| Some(format!("{FAKE}\u{200b}").into()),
            |_| Some(format!("{FAKE}\u{e9}").into()),
            |_| Some(format!("{FAKE:0<256}").into()),
        ];
        for (i, read) in refused.into_iter().enumerate() {
            let answer = with(read).secret();
            let expected =
                PortError::Unavailable(format!("no usable credential in {TEST_VARIABLE}"));
            assert_eq!(answer.unwrap_err(), expected, "case {i}");
        }
    }

    /// Text that is not Unicode cannot be a token, and must not be shown either.
    #[test]
    #[cfg(any(unix, windows))]
    fn s_p3_02_2_unreadable_text_is_unavailable() {
        #[cfg(unix)]
        fn broken(_: &str) -> Option<OsString> {
            use std::os::unix::ffi::OsStringExt;
            let bytes = [FAKE.as_bytes(), &[0xff]].concat();
            Some(OsString::from_vec(bytes))
        }
        #[cfg(windows)]
        fn broken(_: &str) -> Option<OsString> {
            use std::os::windows::ffi::OsStringExt;
            let wide: Vec<u16> = FAKE.encode_utf16().chain([0xd800]).collect();
            Some(OsString::from_wide(&wide))
        }
        let expected = PortError::Unavailable(format!("no usable credential in {TEST_VARIABLE}"));
        assert_eq!(with(broken).secret().unwrap_err(), expected);
    }
}
