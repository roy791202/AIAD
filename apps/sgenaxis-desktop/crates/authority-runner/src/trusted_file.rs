//! Where the policy file is read from: one commit of the `main` branch of the repository that
//! the engine itself comes from. No other place can be named, so neither the repository to
//! merge into, nor a pull request, nor the files on this machine have a say.
use crate::policy_file::{parsed, MAX_BYTES};
use eluslot_authority::adapters::github::cmd::is_allowed;
use eluslot_authority::adapters::github::content::content_of;
use eluslot_authority::adapters::seam::{CommandRunner, Secret, SecretSource};
use eluslot_authority::ports::PortError;
use serde_json::Value;

/// Also the one in which grants and revocations are approved.
pub(crate) const REPOSITORY: &str = "roy791202/AIAD";
const BRANCH: &str = "heads/main";
const FILE: &str = "apps/sgenaxis-desktop/crates/authority/settings/merge_policy.json";

pub struct TrustedFile<'a> {
    runner: &'a dyn CommandRunner,
    secrets: &'a dyn SecretSource,
}

impl<'a> TrustedFile<'a> {
    pub fn new(runner: &'a dyn CommandRunner, secrets: &'a dyn SecretSource) -> Self {
        Self { runner, secrets }
    }

    /// The bytes of the file as they are now. Nothing is kept from an earlier time.
    pub fn read(&self) -> Result<Vec<u8>, PortError> {
        let unavailable = |why: &str| PortError::Unavailable(why.to_owned());
        let secret = self.secrets.secret();
        let secret = secret.map_err(|_| unavailable("no credential to read the policy file"))?;
        let commit = self
            .head_of_main(&secret)
            .ok_or_else(|| unavailable("it is not known which policy file is the current one"))?;
        self.file_of(&commit, &secret)
            .ok_or_else(|| unavailable("the policy file could not be read"))
    }

    fn head_of_main(&self, secret: &Secret) -> Option<String> {
        let answer = self.get(&format!("repos/{REPOSITORY}/git/ref/{BRANCH}"), secret)?;
        let object = &answer["object"];
        let is_asked =
            answer["ref"].as_str()? == format!("refs/{BRANCH}") && object["type"] == "commit";
        let commit = object["sha"].as_str().filter(|sha| is_commit(sha))?;
        is_asked.then(|| commit.to_owned())
    }

    /// `None` unless the answer is this file, of this commit, and all of it.
    fn file_of(&self, commit: &str, secret: &Secret) -> Option<Vec<u8>> {
        let path = format!("repos/{REPOSITORY}/contents/{FILE}?ref={commit}");
        let answer = self.get(&path, secret)?;
        content_of(&answer, REPOSITORY, FILE, commit, MAX_BYTES)
    }

    fn get(&self, path: &str, secret: &Secret) -> Option<Value> {
        let args = [
            "api",
            "--method",
            "GET",
            "--hostname",
            "github.com",
            "--header",
            "Accept: application/vnd.github+json",
            "--header",
            "X-GitHub-Api-Version: 2022-11-28",
            path,
        ];
        let program = "gh";
        if !is_allowed(program, &args) {
            return None;
        }
        let output = self.runner.run(program, &args, Some(secret)).ok()?;
        (output.exit_code == Some(0))
            .then(|| parsed(&output.stdout))
            .flatten()
    }
}

fn is_commit(text: &str) -> bool {
    text.len() == 40 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}
