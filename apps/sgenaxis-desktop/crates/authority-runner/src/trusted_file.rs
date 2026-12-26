//! Where the policy file is read from: one commit of the `main` branch of the repository that
//! the engine itself comes from. No other place can be named, so neither the repository to
//! merge into, nor a pull request, nor the files on this machine have a say.
use crate::policy_file::{parsed, MAX_BYTES};
use eluslot_authority::adapters::github::cmd::is_allowed;
use eluslot_authority::adapters::seam::{CommandRunner, Secret, SecretSource};
use eluslot_authority::ports::PortError;
use serde_json::Value;

const REPOSITORY: &str = "roy791202/AIAD";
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
        let is_asked = answer["type"] == "file"
            && answer["path"] == FILE
            && answer["url"].as_str()? == format!("https://api.github.com/{path}")
            && answer["encoding"] == "base64";
        let size = usize::try_from(answer["size"].as_u64()?).ok()?;
        if !is_asked || size > MAX_BYTES {
            return None;
        }
        decoded(answer["content"].as_str()?).filter(|bytes| bytes.len() == size)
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

/// Base64 in lines, as the platform sends it. `None` if a letter does not belong there.
fn decoded(text: &str) -> Option<Vec<u8>> {
    let letters: Vec<u8> = text.bytes().filter(|b| *b != b'\n').collect();
    let mut bytes = Vec::new();
    let mut groups = letters.chunks(4).peekable();
    while let Some(group) = groups.next() {
        // Only the last group may be filled up, with one or two signs.
        let filling = group.iter().rev().take_while(|b| **b == b'=').count();
        if group.len() != 4 || filling > 2 || (filling > 0 && groups.peek().is_some()) {
            return None;
        }
        let mut bits = 0;
        for letter in &group[..4 - filling] {
            bits = bits << 6 | value_of(*letter)?;
        }
        bits <<= 6 * filling;
        bytes.extend_from_slice(&bits.to_be_bytes()[1..4 - filling]);
    }
    Some(bytes)
}

fn value_of(letter: u8) -> Option<u32> {
    let value = match letter {
        b'A'..=b'Z' => letter - b'A',
        b'a'..=b'z' => letter - b'a' + 26,
        b'0'..=b'9' => letter - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        _ => return None,
    };
    Some(value.into())
}
