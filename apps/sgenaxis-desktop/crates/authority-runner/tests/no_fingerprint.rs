//! A program of which nobody knows the version starts nothing. The sources of the crate are
//! taken in as they are, but for the one that says which version this is.
#![allow(dead_code)]
#[path = "../src/alone.rs"]
mod alone;
#[path = "../src/assembly.rs"]
mod assembly;
#[path = "../src/clock.rs"]
mod clock;
#[path = "../src/comparison.rs"]
mod comparison;
#[path = "../src/creation.rs"]
mod creation;
#[path = "../src/enablement.rs"]
mod enablement;
#[path = "../src/gh_runner.rs"]
mod gh_runner;
#[path = "../src/local_stop.rs"]
mod local_stop;
#[path = "../src/notice.rs"]
mod notice;
#[path = "../src/own_file.rs"]
mod own_file;
#[path = "../src/policy.rs"]
mod policy;
#[path = "../src/policy_file.rs"]
mod policy_file;
#[path = "../src/record_files.rs"]
mod record_files;
#[path = "../src/record_index.rs"]
mod record_index;
#[path = "../src/request_log.rs"]
mod request_log;
#[path = "../src/settlement.rs"]
mod settlement;
#[path = "../src/trusted_file.rs"]
mod trusted_file;

/// As when it could not be worked out while the program was built.
mod fingerprint {
    use eluslot_authority::ports::PortError;

    pub fn of_this_build() -> Result<String, PortError> {
        Err(PortError::Unavailable("not known".into()))
    }
}

use assembly::{start_with, Check, Outside, Places, Purpose};
use eluslot_authority::adapters::command_fake::CommandAnswer;
use eluslot_authority::adapters::seam::{CommandRunner, Secret};
use eluslot_authority::adapters::secret_fake::FakeSecretSource;
use std::fs;
use std::path::Path;
use std::sync::Arc;

struct NeverAsked;

impl CommandRunner for NeverAsked {
    fn run(&self, _: &str, _: &[&str], _: Option<&Secret>) -> CommandAnswer {
        panic!("the platform was asked");
    }
}

#[test]
fn s_p3_06_8_without_a_fingerprint_nothing_is_put_together() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("authority_runner_no_fingerprint");
    if folder.exists() {
        fs::remove_dir_all(&folder).unwrap();
    }
    fs::create_dir_all(&folder).unwrap();
    let index = folder.with_file_name("index of authority_runner_no_fingerprint");
    if index.exists() {
        fs::remove_dir_all(&index).unwrap();
    }
    fs::create_dir(&index).unwrap();
    let index = index.join("index.jsonl");
    creation::create(&folder, &index).unwrap();
    let secrets = |text: &str| Arc::new(FakeSecretSource::with_secret(text));
    let outside = Outside {
        runner: Arc::new(NeverAsked),
        secrets: secrets("github_pat_FAKE_TEST"),
        other_secrets: secrets("github_pat_FAKE_OTHER"),
    };
    let places = Places::in_folder(&folder, &index).unwrap();
    let why = start_with(places, outside, Purpose::Run).unwrap_err();
    assert_eq!((why.check, &*why.about), (Check::Parts, "the program"));
}
