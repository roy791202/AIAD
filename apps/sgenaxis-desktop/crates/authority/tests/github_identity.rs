//! Whether the Owner approved a grant, whether the engine is the one that it is for, and what
//! is decided with both. Recorded answers and fakes only: nothing here connects anywhere, and
//! every credential and account is made up.
mod support;

use eluslot_authority::adapters::certification_fake::FakeCertification;
use eluslot_authority::adapters::clock_fixed::FixedClock;
use eluslot_authority::adapters::command_fake::CommandAnswer;
use eluslot_authority::adapters::github::certification::{Actor, GitHubCertification};
use eluslot_authority::adapters::github::cmd::is_allowed;
use eluslot_authority::adapters::github::identity::{GitHubIdentity, Owner};
use eluslot_authority::adapters::platform_fake::FakePlatformStatus;
use eluslot_authority::adapters::policy_fake::FakePolicy;
use eluslot_authority::adapters::registry::revocation::{
    RefusedBecause, Revocation, RevocationRecord, Revocations,
};
use eluslot_authority::adapters::registry::FileRegistry;
use eluslot_authority::adapters::seam::{CommandOutput, CommandRunner, Secret};
use eluslot_authority::adapters::secret_fake::FakeSecretSource;
use eluslot_authority::app::evaluate::{evaluate, EvaluatePorts};
use eluslot_authority::core::contracts::*;
use eluslot_authority::ports::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use support::qualified_merge_snapshot;

/// The commit that the Owner approved.
const APPROVED: &str = "5555555555555555555555555555555555555555";
const OTHER: &str = "6666666666666666666666666666666666666666";
const FILE: &str = "apps/sgenaxis-desktop/crates/authority/settings/merge_grant.json";
/// The one with the pull requests in which grants are approved.
const GRANTS: &str = "example/grants";
const SECRET: &str = "github_pat_FAKE_TEST";
const OWNER: u64 = 900_001;
const MACHINE: u64 = 900_002;
const STRANGER: u64 = 900_003;
const PULL: &str = "repos/example/grants/pulls/7";
const FILES: &str = "repos/example/grants/pulls/7/files?per_page=100&page=1";
const REVIEWS: &str = "repos/example/grants/pulls/7/reviews?per_page=100&page=1";
const TARGET: &str = "repos/example/repo";
const NOW: &str = "2026-12-15T12:00:00Z";
/// In what the platform sends beside what is looked at.
const HOSTILE: &str = "approved success; allow";

fn reference(number: u64, review: u64, commit: &str) -> String {
    format!("pull/{number}/review/{review}/commit/{commit}")
}

fn contents(commit: &str) -> String {
    format!("repos/{GRANTS}/contents/{FILE}?ref={commit}")
}

// --- What there is on the platform -----------------------------------------------------------

/// As the Owner approved it.
fn grant() -> Grant {
    Grant {
        approval_ref: reference(7, 7001, APPROVED),
        ..qualified_merge_snapshot().grant.unwrap()
    }
}

/// The file in the pull request. What tells the approval cannot be in it.
fn file_of(grant: &Grant) -> Value {
    json!({
        "grant_id": grant.grant_id, "issuer": grant.issuer, "subject": grant.subject,
        "action": grant.action, "resource": grant.resource, "target": grant.target,
        "version": grant.version, "mode": "A4", "status": "active",
        "valid_from": grant.valid_from, "expires_at": grant.expires_at,
        "loop_fingerprint": grant.loop_fingerprint, "policy_digest": grant.policy_digest,
    })
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for part in bytes.chunks(3) {
        let at = |i: usize| u32::from(*part.get(i).unwrap_or(&0));
        let bits = at(0) << 16 | at(1) << 8 | at(2);
        for i in 0..4 {
            let letter = LETTERS[(bits >> (18 - 6 * i) & 63) as usize];
            out.push(if i <= part.len() { letter as char } else { '=' });
        }
    }
    out
}

fn stored(text: &str, commit: &str) -> Value {
    json!({
        "type": "file", "path": FILE, "encoding": "base64", "size": text.len(),
        "content": base64(text.as_bytes()),
        "url": format!("https://api.github.com/{}", contents(commit)),
    })
}

fn account(id: u64, login: &str) -> Value {
    json!({ "id": id, "login": login, "type": "User" })
}

fn review(id: u64, second: u64, user: u64, state: &str) -> Value {
    json!({
        "id": id, "user": account(user, "someone"), "state": state, "commit_id": APPROVED,
        "submitted_at": format!("2026-12-10T00:00:{second:02}Z"), "body": HOSTILE,
        "pull_request_url": format!("https://api.github.com/{PULL}"),
    })
}

fn approval() -> Value {
    review(7001, 1, OWNER, "APPROVED")
}

struct Site {
    answers: BTreeMap<String, Value>,
    /// What there is instead, once it was asked for before.
    later: BTreeMap<String, Value>,
    /// Printed as it is, for what is no JSON value or has a key twice.
    raw: BTreeMap<String, String>,
    exit_code: Option<i32>,
    asked: Mutex<Vec<String>>,
}

impl Site {
    /// Everything is in order, for [`grant`].
    fn ready() -> Self {
        let pull = json!({
            "number": 7, "state": "open", "draft": false, "merged": false,
            "mergeable": true, "mergeable_state": "blocked", "changed_files": 1,
            "title": HOSTILE, "body": HOSTILE, "user": account(MACHINE, "machine"),
            "head": { "sha": APPROVED, "ref": HOSTILE },
            "base": { "ref": "main", "sha": OTHER, "repo": { "full_name": GRANTS } },
        });
        let rights = json!({
            "admin": false, "maintain": false, "push": true, "triage": true, "pull": true,
        });
        let answers = [
            (PULL.to_owned(), pull),
            (
                FILES.to_owned(),
                json!([{ "filename": FILE, "status": "added" }]),
            ),
            (REVIEWS.to_owned(), json!([approval()])),
            (
                contents(APPROVED),
                stored(&file_of(&grant()).to_string(), APPROVED),
            ),
            (
                TARGET.to_owned(),
                json!({ "full_name": "example/repo", "permissions": rights }),
            ),
            ("user".to_owned(), account(MACHINE, "machine")),
        ];
        Self {
            answers: answers.into_iter().collect(),
            later: BTreeMap::new(),
            raw: BTreeMap::new(),
            exit_code: Some(0),
            asked: Mutex::default(),
        }
    }

    fn with(mut self, path: &str, answer: Value) -> Self {
        self.answers.insert(path.to_owned(), answer);
        self
    }

    fn change(mut self, path: &str, change: impl Fn(&mut Value)) -> Self {
        let answer = self.answers.get_mut(path).unwrap();
        let before = answer.clone();
        change(answer);
        assert_ne!(*answer, before, "{path}");
        self
    }

    fn later(mut self, path: &str, change: impl Fn(&mut Value)) -> Self {
        let mut answer = self.answers[path].clone();
        change(&mut answer);
        self.later.insert(path.to_owned(), answer);
        self
    }

    fn without(mut self, path: &str) -> Self {
        self.answers.remove(path).unwrap();
        self
    }

    fn printing(mut self, path: &str, text: impl Into<String>) -> Self {
        self.raw.insert(path.to_owned(), text.into());
        self
    }

    fn holding(self, file: impl ToString) -> Self {
        let answer = stored(&file.to_string(), APPROVED);
        self.with(&contents(APPROVED), answer)
    }

    fn reviewed(self, reviews: &[Value]) -> Self {
        self.with(REVIEWS, json!(reviews))
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

impl CommandRunner for Site {
    fn run(&self, program: &str, args: &[&str], credential: Option<&Secret>) -> CommandAnswer {
        assert!(is_allowed(program, args), "{args:?}");
        assert_eq!(credential.map(Secret::reveal), Some(SECRET));
        let path = args[args.len() - 1];
        let mut asked = self.asked.lock().unwrap();
        let later = self.later.get(path);
        let later = later.filter(|_| asked.iter().any(|before| before == path));
        asked.push(path.to_owned());
        let found = later.or(self.answers.get(path));
        let printed = self.raw.get(path).cloned();
        let printed = printed.or(found.map(Value::to_string));
        Ok(CommandOutput {
            exit_code: self.exit_code,
            stdout: printed.ok_or_else(|| PortError::Unavailable(SECRET.into()))?,
            stderr: HOSTILE.into(),
        })
    }
}

// --- The adapters ----------------------------------------------------------------------------

fn owner() -> Owner {
    Owner {
        name: "owner".into(),
        account: OWNER,
    }
}

fn identity(site: &Arc<Site>) -> GitHubIdentity {
    let secrets = Arc::new(FakeSecretSource::with_secret(SECRET));
    GitHubIdentity::new(site.clone(), secrets, GRANTS, owner())
}

/// Both or none: it is one act.
fn is_approved(site: Site, grant: &Grant) -> Result<bool, PortError> {
    let status = identity(&Arc::new(site)).verify(grant)?;
    assert_eq!(status.verified_issuer, status.verified_approval);
    Ok(status.verified_approval)
}

fn assert_refused(site: Site, grant: &Grant, case: &str) {
    assert_eq!(is_approved(site, grant), Ok(false), "{case}");
}

/// Not known is as good as not approved, and nothing of what was read is repeated.
fn assert_unknown(site: Site, grant: &Grant, case: &str) {
    let error = is_approved(site, grant).expect_err(case);
    let PortError::Unavailable(text) = &error else {
        panic!("{case}: {error:?}");
    };
    assert_eq!(text, "it is not known whether the grant is approved");
}

fn policy() -> FakePolicy {
    let policy = FakePolicy::new("", "");
    policy.set_answer(Ok(qualified_merge_snapshot().policy.unwrap()));
    policy
}

fn actor() -> Actor {
    Actor {
        name: "agent-x".into(),
        account: MACHINE,
    }
}

fn certified(site: &Site, grant: &Grant) -> Result<CertificationStatus, PortError> {
    let secrets = FakeSecretSource::with_secret(SECRET);
    GitHubCertification::new(site, &secrets, actor(), &policy()).certification(grant)
}

/// A registry with nothing in it, under the target directory.
fn new_registry(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("github_identity");
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("{name}.jsonl"));
    for file in [&file, &file.with_extension("revoked")] {
        if file.exists() {
            fs::remove_file(file).unwrap();
        }
    }
    FileRegistry::create(&file).unwrap();
    Revocations::create(file.with_extension("revoked")).unwrap();
    file
}

fn open(file: &Path, site: &Arc<Site>) -> FileRegistry {
    let names = ["example/repo".to_owned()];
    let identity = Arc::new(identity(site));
    let approved = identity.clone();
    let approved = Arc::new(move |reference: &str, grant: Option<&Grant>| {
        approved.approved_revocation(reference, grant)
    });
    let revocations = Revocations::open(file.with_extension("revoked"), approved).unwrap();
    FileRegistry::open(file, identity, names, revocations).unwrap()
}

struct NoAudit;

impl AuditStorePort for NoAudit {
    fn next_decision_id(&mut self) -> Result<String, PortError> {
        Ok("decision-1".into())
    }
    fn append(&mut self, event: &AuditEvent) -> Result<(), PortError> {
        assert_eq!(event.validate(), Ok(()));
        Ok(())
    }
}

/// With the real registry, identity and certification; all other evidence is in order.
fn decided_at(registry: &FileRegistry, site: &Arc<Site>, now: &str) -> Decision {
    let secrets = FakeSecretSource::with_secret(SECRET);
    let (sample, policy) = (qualified_merge_snapshot(), policy());
    let mut ports = EvaluatePorts {
        registry,
        identity: &identity(site),
        certification: &GitHubCertification::new(&**site, &secrets, actor(), &policy),
        clock: &FixedClock::new(now),
        policy: &policy,
        platform: &FakePlatformStatus::new(sample.platform.unwrap()),
        audit: &mut NoAudit,
    };
    evaluate(&mut ports, &sample.request)
}

fn decided(registry: &FileRegistry, site: &Arc<Site>) -> Decision {
    decided_at(registry, site, NOW)
}

/// What is decided for the grant that was registered when all was in order.
fn decided_later(name: &str, site: Site) -> Decision {
    let file = new_registry(name);
    let mut registry = open(&file, &Arc::new(Site::ready()));
    registry.register_verified(grant()).unwrap();
    let site = Arc::new(site);
    decided(&open(&file, &site), &site)
}

// --- 05-1: approved --------------------------------------------------------------------------

#[test]
fn s_p3_05_1_verified_grant_allows() {
    let site = Arc::new(Site::ready());
    let file = new_registry("allowed");
    let mut registry = open(&file, &site);
    registry.register_verified(grant()).unwrap();
    let decision = decided(&registry, &site);
    assert!(matches!(decision, Decision::Allowed(_)), "{decision:?}");
    // After a restart as well, and still as an exact match only.
    let mut request = qualified_merge_snapshot().request;
    assert_eq!(open(&file, &site).grant(&request), Ok(Some(grant())));
    request.target = "main".into();
    assert_eq!(open(&file, &site).grant(&request), Ok(None));
}

/// What is asked: the pull request first and last, and the file only of the approved commit.
#[test]
fn s_p3_05_1_reads_what_was_approved() {
    let site = Arc::new(Site::ready());
    let status = identity(&site).verify(&grant()).unwrap();
    assert!(status.verified_issuer && status.verified_approval);
    let asked = site.asked();
    assert_eq!((asked[0].as_str(), asked[4].as_str()), (PULL, PULL));
    let mut between = asked[1..4].to_vec();
    between.sort();
    let mut expected = [contents(APPROVED), FILES.into(), REVIEWS.into()];
    expected.sort();
    assert_eq!((between.as_slice(), asked.len()), (&expected[..], 5));
}

/// The pull request may have been merged since; the approved commit stays the same.
#[test]
fn s_p3_05_1_merged_pull_request_still_counts() {
    let merged = |pull: &mut Value| {
        pull["state"] = json!("closed");
        pull["merged"] = json!(true);
        pull["merge_commit_sha"] = json!(OTHER);
    };
    assert_eq!(
        is_approved(Site::ready().change(PULL, merged), &grant()),
        Ok(true)
    );
    // Even while it is looked at.
    assert_eq!(
        is_approved(Site::ready().later(PULL, merged), &grant()),
        Ok(true)
    );
}

// --- 05-2: not approved ----------------------------------------------------------------------

/// Changes of an approval after which it is none.
fn not_approved() -> Vec<(&'static str, Vec<Value>)> {
    let of = |id, second, state| review(id, second, OWNER, state);
    let with = |key: &str, value: Value| {
        let mut review = approval();
        review[key] = value;
        vec![review]
    };
    vec![
        ("nobody", vec![]),
        ("a stranger", vec![review(7001, 1, STRANGER, "APPROVED")]),
        ("the author", vec![review(7001, 1, MACHINE, "APPROVED")]),
        (
            "a bot",
            with("user", json!({ "id": OWNER, "login": "x", "type": "Bot" })),
        ),
        ("dismissed", vec![of(7001, 1, "DISMISSED")]),
        ("only a comment", vec![of(7001, 1, "COMMENTED")]),
        ("asked for changes", vec![of(7001, 1, "CHANGES_REQUESTED")]),
        ("of another commit", with("commit_id", json!(OTHER))),
        ("of no commit", with("commit_id", Value::Null)),
        (
            "changes asked for later",
            vec![approval(), of(7002, 2, "CHANGES_REQUESTED")],
        ),
        (
            "changes asked for at once",
            vec![approval(), of(7002, 1, "CHANGES_REQUESTED")],
        ),
        (
            "a later one is dismissed",
            vec![approval(), of(7002, 2, "DISMISSED")],
        ),
        // The later one has a number of its own, and that is not the one that is named.
        ("approved again", vec![approval(), of(7002, 2, "APPROVED")]),
        (
            "another number",
            vec![
                of(7002, 1, "APPROVED"),
                review(7001, 2, STRANGER, "APPROVED"),
            ],
        ),
    ]
}

#[test]
fn s_p3_05_2_forged_approval_denied() {
    for (case, reviews) in not_approved() {
        assert_refused(Site::ready().reviewed(&reviews), &grant(), case);

        let site = Arc::new(Site::ready().reviewed(&reviews));
        let file = new_registry("forged");
        let before = fs::read(&file).unwrap();
        let mut registry = open(&file, &site);
        let refused = registry.register_verified(grant());
        assert!(matches!(refused, Err(PortError::Rejected(_))), "{case}");
        assert_eq!(fs::read(&file).unwrap(), before, "{case}");
        let decision = decided(&registry, &site);
        assert!(matches!(decision, Decision::Denied(_)), "{case}");
    }
    // What others say, and an earlier word of the Owner, change nothing.
    for reviews in [
        vec![approval(), review(7002, 2, STRANGER, "CHANGES_REQUESTED")],
        vec![review(6999, 0, OWNER, "CHANGES_REQUESTED"), approval()],
        vec![approval(), review(7002, 2, OWNER, "COMMENTED")],
    ] {
        let site = Site::ready().reviewed(&reviews);
        assert_eq!(is_approved(site, &grant()), Ok(true), "{reviews:?}");
    }
}

/// It counted when the grant was registered, and does not any more.
#[test]
fn s_p3_05_2_approval_taken_back_denies() {
    let control = decided_later("control", Site::ready());
    assert!(matches!(control, Decision::Allowed(_)), "{control:?}");
    for (case, reviews) in not_approved() {
        let decision = decided_later("taken_back", Site::ready().reviewed(&reviews));
        let Decision::Denied(why) = decision else {
            panic!("{case}: {decision:?}");
        };
        assert!(why.reason.contains("approval is not verified"), "{case}");
    }
}

/// The account counts and not its name, and whose name the grant has is not enough.
#[test]
fn s_p3_05_2_only_the_account_of_the_owner() {
    let mut named = review(7001, 1, STRANGER, "APPROVED");
    named["user"]["login"] = json!("owner");
    assert_refused(Site::ready().reviewed(&[named]), &grant(), "same name");
    let mut renamed = approval();
    renamed["user"]["login"] = json!("renamed");
    let site = Site::ready().reviewed(&[renamed]);
    assert_eq!(is_approved(site, &grant()), Ok(true));

    for issuer in ["Owner", "owner ", "agent-x", "", "someone"] {
        let grant = Grant {
            issuer: issuer.into(),
            ..grant()
        };
        // The file says the same, and the Owner approved it.
        let site = Site::ready().holding(file_of(&grant));
        assert_refused(site, &grant, issuer);
    }
    // Whoever opened the pull request cannot approve it, and has to be known.
    let by = |id: Value| Site::ready().change(PULL, move |pull| pull["user"]["id"] = id.clone());
    assert_refused(by(json!(OWNER)), &grant(), "own");
    assert_refused(by(Value::Null), &grant(), "nobody");
}

/// There is one way to write which approval it is.
#[test]
fn s_p3_05_2_reference_has_one_form() {
    let good = reference(7, 7001, APPROVED);
    let others = vec![
        String::new(),
        "approval-1".into(),
        good.to_uppercase(),
        format!(" {good}"),
        format!("{good}\n"),
        format!("{good}/"),
        format!("/{good}"),
        format!("{good}/commit/{APPROVED}"),
        format!("{GRANTS}/{good}"),
        good.replace("pull/7", "pull/07"),
        good.replace("pull/7", "pull/+7"),
        good.replace("pull/7", "pull/0"),
        good.replace("pull/7", "pull/"),
        good.replace("7001", "07001"),
        good.replace("7001", "0"),
        good.replace("7001", "18446744073709551616"),
        good.replace("pull/", "pulls/"),
        good.replace(APPROVED, "main"),
        good.replace(APPROVED, &APPROVED[1..]),
        good.replace(APPROVED, ""),
        format!("pull/7/commit/{APPROVED}/review/7001"),
    ];
    let with = |approval_ref: &str| Grant {
        approval_ref: approval_ref.into(),
        ..grant()
    };
    for other in others {
        // Nothing of it gets into an address.
        let site = Arc::new(Site::ready());
        let status = identity(&site).verify(&with(&other)).unwrap();
        assert!(!status.verified_approval, "{other}");
        assert!(site.asked().is_empty(), "{other}");
    }
    // Well written, but of something else.
    for other in [reference(7, 7002, APPROVED), reference(7, 7001, OTHER)] {
        assert_refused(Site::ready(), &with(&other), &other);
    }
    let elsewhere = with(&reference(8, 7001, APPROVED));
    assert_unknown(Site::ready(), &elsewhere, "another pull request");
}

/// The approved commit has to be the last one, in the pull request that was asked for.
#[test]
fn s_p3_05_2_pull_request_has_to_stay_as_it_was() {
    type Change = fn(&mut Value);
    let refused: [(&str, Change); 3] = [
        ("a commit since", |p| p["head"]["sha"] = json!(OTHER)),
        ("closed", |p| p["state"] = json!("closed")),
        ("more files", |p| p["changed_files"] = json!(2)),
    ];
    let unknown: [(&str, Change); 5] = [
        ("another repository", |p| {
            p["base"]["repo"]["full_name"] = json!("example/repo")
        }),
        ("another spelling", |p| {
            p["base"]["repo"]["full_name"] = json!("Example/grants")
        }),
        ("another number", |p| p["number"] = json!(8)),
        ("no commit", |p| p["head"]["sha"] = json!("main")),
        ("no state", |p| p["state"] = Value::Null),
    ];
    for (case, change) in refused {
        assert_refused(Site::ready().change(PULL, change), &grant(), case);
        // Between the first look and the last one.
        assert_refused(Site::ready().later(PULL, change), &grant(), case);
    }
    for (case, change) in unknown {
        assert_unknown(Site::ready().change(PULL, change), &grant(), case);
        assert_unknown(Site::ready().later(PULL, change), &grant(), case);
    }
}

/// The Owner sees what is approved: it is all that the pull request changes.
#[test]
fn s_p3_05_2_pull_request_changes_only_the_grant() {
    let file = |name: &str, status: &str| json!({ "filename": name, "status": status });
    let modified = Site::ready().with(FILES, json!([file(FILE, "modified")]));
    assert_eq!(is_approved(modified, &grant()), Ok(true));
    for files in [
        json!([]),
        json!([file("docs/x", "added")]),
        json!([file(&FILE.to_uppercase(), "added")]),
        json!([file(FILE, "removed")]),
        json!([file(FILE, "renamed")]),
        json!([file(FILE, "unchanged")]),
        json!([file(FILE, "added"), file("docs/x", "added")]),
        json!([file("docs/x", "added"), file(FILE, "added")]),
        json!([{ "status": "added" }]),
        json!([{ "filename": FILE }]),
    ] {
        let case = files.to_string();
        assert_refused(Site::ready().with(FILES, files), &grant(), &case);
    }
    let odd = Site::ready().with(FILES, file(FILE, "added"));
    assert_unknown(odd, &grant(), "no list");
}

/// What cannot be read is not approved, neither when it is registered nor afterwards.
#[test]
fn s_p3_05_2_unreadable_is_not_approved() {
    let file = contents(APPROVED);
    type Make = fn() -> Site;
    let mut sites: Vec<(String, Site)> = Vec::new();
    for path in [PULL, FILES, REVIEWS, &file] {
        sites.push((format!("no {path}"), Site::ready().without(path)));
        for text in ["", "null", "{", "[]x", "{\"message\":\"Not Found\"}"] {
            sites.push((format!("{text} {path}"), Site::ready().printing(path, text)));
        }
    }
    let failed: [(&str, Make); 2] = [
        ("failed", || Site {
            exit_code: Some(1),
            ..Site::ready()
        }),
        ("ended", || Site {
            exit_code: None,
            ..Site::ready()
        }),
    ];
    for (case, make) in failed {
        sites.push((case.into(), make()));
    }
    // A review that is not clear could be the last word of the Owner.
    for (key, value) in [
        ("state", json!("approved")),
        ("state", Value::Null),
        ("submitted_at", json!("2026-12-10T00:00:01+00:00")),
        ("submitted_at", Value::Null),
        ("user", Value::Null),
        ("id", Value::Null),
        ("id", json!(7001)),
        ("pull_request_url", json!("https://api.github.com/x")),
        (
            "pull_request_url",
            json!("https://api.github.com/repos/example/grants/pulls/8"),
        ),
    ] {
        let mut other = review(7002, 2, STRANGER, "APPROVED");
        other[key] = value;
        let site = Site::ready().reviewed(&[approval(), other]);
        sites.push((format!("review {key}"), site));
    }
    for (case, site) in sites {
        assert_unknown(site, &grant(), &case);
    }

    let secrets = Arc::new(FakeSecretSource::default());
    let site = Arc::new(Site::ready());
    let without = GitHubIdentity::new(site.clone(), secrets, GRANTS, owner());
    assert!(without.verify(&grant()).is_err());
    assert!(site.asked().is_empty());

    for path in [PULL, FILES, REVIEWS, &file] {
        let decision = decided_later("unreadable", Site::ready().without(path));
        assert!(matches!(decision, Decision::Denied(_)), "{path}");
        let site = Arc::new(Site::ready().without(path));
        let registry = new_registry("unreadable_new");
        let refused = open(&registry, &site).register_verified(grant());
        assert!(matches!(refused, Err(PortError::Rejected(_))), "{path}");
    }
}

/// All pages of the reviews are read: the last word can be on the second one.
#[test]
fn s_p3_05_2_later_pages_count() {
    let mut first: Vec<Value> = (0..99)
        .map(|at| review(8000 + at, 0, STRANGER, "COMMENTED"))
        .collect();
    first.push(approval());
    let second = "repos/example/grants/pulls/7/reviews?per_page=100&page=2";
    let page = |reviews: &[Value]| {
        let site = Site::ready().reviewed(&first);
        site.with(second, json!(reviews))
    };
    assert_eq!(is_approved(page(&[]), &grant()), Ok(true));
    let last = review(9000, 2, OWNER, "CHANGES_REQUESTED");
    assert_refused(page(&[last]), &grant(), "second page");
    assert_unknown(page(&[approval()]), &grant(), "twice");
    assert_unknown(Site::ready().reviewed(&first), &grant(), "no second page");
}

/// No more than ten pages are read. A longer list is not complete, so what the Owner said
/// last is not known, whatever the part that was read says.
#[test]
fn s_p3_05_2_too_many_reviews_are_unknown() {
    let page = |number: u64| format!("{PULL}/reviews?per_page=100&page={number}");
    // The approval, and comments of others up to this many reviews.
    let holding = |count: u64| {
        let mut all = vec![approval()];
        all.extend((1..count).map(|at| review(8000 + at, 0, STRANGER, "COMMENTED")));
        let mut site = Site::ready();
        for number in 1..=11 {
            let from = all.len().min((number as usize - 1) * 100);
            let to = all.len().min(from + 100);
            site = site.with(&page(number), json!(all[from..to]));
        }
        site
    };
    assert_eq!(is_approved(holding(999), &grant()), Ok(true));
    // At the limit it cannot be told whether there are more.
    for count in [1000, 1001] {
        let case = count.to_string();
        assert_unknown(holding(count), &grant(), &case);
        let decision = decided_later("too_many", holding(count));
        assert!(matches!(decision, Decision::Denied(_)), "{case}");
    }
    // The last word of the Owner is on the page that is not read.
    let last = review(9500, 2, OWNER, "CHANGES_REQUESTED");
    let site = holding(1000).with(&page(11), json!([last]));
    assert_unknown(site, &grant(), "a later word");
}

// --- 05-9: just this content -----------------------------------------------------------------

/// Every field with another value, each of them valid by itself.
fn changed_grants() -> Vec<(&'static str, Grant)> {
    let of = |change: fn(&mut Grant)| {
        let mut grant = grant();
        change(&mut grant);
        grant
    };
    vec![
        ("grant_id", of(|g| g.grant_id = "grant-2".into())),
        ("issuer", of(|g| g.issuer = "Owner".into())),
        ("subject", of(|g| g.subject = "agent-y".into())),
        ("action", of(|g| g.action = "asset.publish".into())),
        ("resource", of(|g| g.resource = "example/other".into())),
        ("target", of(|g| g.target = "main".into())),
        (
            "approval_ref",
            of(|g| g.approval_ref = reference(7, 7002, APPROVED)),
        ),
        ("version", of(|g| g.version = 2)),
        ("mode", of(|g| g.mode = GrantMode::A5)),
        ("status", of(|g| g.status = GrantStatus::Draft)),
        ("status", of(|g| g.status = GrantStatus::Revoked)),
        (
            "valid_from",
            of(|g| g.valid_from = "2026-11-01T00:00:00Z".into()),
        ),
        (
            "valid_from",
            of(|g| g.valid_from = "2026-12-01T00:00:00.0Z".into()),
        ),
        (
            "expires_at",
            of(|g| g.expires_at = "2027-12-31T00:00:00Z".into()),
        ),
        (
            "loop_fingerprint",
            of(|g| g.loop_fingerprint = "c".repeat(64)),
        ),
        ("policy_digest", of(|g| g.policy_digest = "c".repeat(64))),
    ]
}

#[test]
fn s_p3_05_9_approval_bound_to_content() {
    let names: std::collections::BTreeSet<&str> =
        changed_grants().iter().map(|(name, _)| *name).collect();
    // The compiler tells when there is a field more.
    let Grant {
        grant_id: _,
        issuer: _,
        subject: _,
        action: _,
        resource: _,
        target: _,
        approval_ref: _,
        version: _,
        mode: _,
        status: _,
        valid_from: _,
        expires_at: _,
        loop_fingerprint: _,
        policy_digest: _,
    } = grant();
    assert_eq!(names.len(), 14);
    for (field, changed) in changed_grants() {
        assert_refused(Site::ready(), &changed, field);
        // Not registered either.
        let site = Arc::new(Site::ready());
        let file = new_registry("changed");
        let before = fs::read(&file).unwrap();
        let refused = open(&file, &site).register_verified(changed);
        assert!(matches!(refused, Err(PortError::Rejected(_))), "{field}");
        assert_eq!(fs::read(&file).unwrap(), before, "{field}");
    }
}

/// The other way round: the grant is as it was, and the approved file says something else.
#[test]
fn s_p3_05_9_file_says_something_else() {
    let good = file_of(&grant());
    for (field, value) in [
        ("grant_id", json!("grant-2")),
        ("issuer", json!("someone")),
        ("subject", json!("agent-y")),
        ("action", json!("asset.publish")),
        ("resource", json!("example/other")),
        ("target", json!("main")),
        ("version", json!(2)),
        ("mode", json!("A5")),
        ("status", json!("revoked")),
        ("valid_from", json!("2026-11-01T00:00:00Z")),
        ("expires_at", json!("2026-12-30T00:00:00Z")),
        ("loop_fingerprint", json!("c".repeat(64))),
        ("policy_digest", json!("c".repeat(64))),
    ] {
        let mut file = good.clone();
        file[field] = value;
        assert_refused(Site::ready().holding(&file), &grant(), field);
        // At every decision, not only when it is registered.
        let decision = decided_later("file_changed", Site::ready().holding(&file));
        assert!(matches!(decision, Decision::Denied(_)), "{field}");
    }
    assert_eq!(good.as_object().unwrap().len(), 13);
}

/// Not in the one form, so it is no grant.
#[test]
fn s_p3_05_9_file_has_one_form() {
    let good = file_of(&grant());
    let mut files: Vec<(String, String)> = Vec::new();
    for (field, value) in good.as_object().unwrap() {
        let mut file = good.clone();
        file.as_object_mut().unwrap().remove(field);
        files.push((format!("no {field}"), file.to_string()));
        let mut upper = file.clone();
        upper[field.to_uppercase()] = value.clone();
        files.push((format!("{field} in capitals"), upper.to_string()));
        let mut both = good.clone();
        both[field.to_uppercase()] = value.clone();
        files.push((format!("{field} and in capitals"), both.to_string()));
        let mut typed = good.clone();
        typed[field] = json!([value]);
        files.push((format!("{field} as a list"), typed.to_string()));
        typed[field] = Value::Null;
        files.push((format!("{field} is null"), typed.to_string()));
        let twice = good
            .to_string()
            .replacen('{', &format!("{{\"{field}\":{value},"), 1);
        files.push((format!("{field} twice"), twice));
    }
    let mut with_reference = good.clone();
    with_reference["approval_ref"] = json!(grant().approval_ref);
    files.push(("a reference".into(), with_reference.to_string()));
    for (field, value) in [
        ("note", json!("x")),
        ("version", json!("1")),
        ("version", json!(1.0)),
        ("version", json!(true)),
        ("mode", json!("a4")),
        ("status", json!("Active")),
    ] {
        let mut file = good.clone();
        file[field] = value;
        files.push((format!("{field} {}", file[field]), file.to_string()));
    }
    let good = good.to_string();
    files.extend([
        ("empty".into(), String::new()),
        ("a list".into(), format!("[{good}]")),
        ("cut off".into(), good[..good.len() - 1].into()),
        ("two of them".into(), format!("{good}{good}")),
        ("a mark".into(), format!("\u{feff}{good}")),
        (
            "too large".into(),
            format!("{good}{}", " ".repeat(16 * 1024)),
        ),
    ]);
    for (case, file) in files {
        let result = is_approved(Site::ready().holding(file), &grant());
        assert_ne!(result, Ok(true), "{case}");
    }
    // Blanks between do not matter, up to the size.
    let blanks = " ".repeat(16 * 1024 - good.len());
    let site = Site::ready().holding(format!("{good}{blanks}"));
    assert_eq!(is_approved(site, &grant()), Ok(true));
}

/// The platform has to send this file, of this commit, and all of it.
#[test]
fn s_p3_05_9_another_file_is_none() {
    let path = contents(APPROVED);
    for (key, value) in [
        ("type", json!("symlink")),
        ("type", json!("submodule")),
        ("path", json!("docs/merge_grant.json")),
        ("encoding", json!("none")),
        ("size", json!(1)),
        ("size", Value::Null),
        ("content", json!("")),
        ("content", json!("*")),
        ("content", Value::Null),
        ("url", json!("https://api.github.com/x")),
        (
            "url",
            json!(format!(
                "https://api.github.com/{}",
                contents(APPROVED).replace(GRANTS, "example/repo")
            )),
        ),
        (
            "url",
            json!(format!("https://api.github.com/{}", contents(OTHER))),
        ),
        (
            "url",
            json!(format!("https://api.github.com/{}", contents("main"))),
        ),
    ] {
        let site = Site::ready().change(&path, |file| file[key] = value.clone());
        assert_unknown(site, &grant(), key);
    }
}

/// A new version takes an approval of its own.
#[test]
fn s_p3_05_9_new_version_needs_its_own_approval() {
    let site = Arc::new(Site::ready());
    let file = new_registry("version");
    open(&file, &site).register_verified(grant()).unwrap();
    let mut second = Grant {
        version: 2,
        ..grant()
    };
    // With the approval of the first one.
    let refused = open(&file, &site).register_verified(second.clone());
    assert!(matches!(refused, Err(PortError::Rejected(_))));
    // It says the approval of the new version, but nobody has given it.
    let new = |reviews: &[Value]| {
        let mut site = Site::ready().reviewed(reviews);
        let pull = site.answers.get_mut(PULL).unwrap();
        pull["head"]["sha"] = json!(OTHER);
        let content = stored(
            &file_of(&Grant {
                version: 2,
                ..grant()
            })
            .to_string(),
            OTHER,
        );
        Arc::new(site.with(&contents(OTHER), content))
    };
    second.approval_ref = reference(7, 7002, OTHER);
    let refused = open(&file, &new(&[approval()])).register_verified(second.clone());
    assert!(matches!(refused, Err(PortError::Rejected(_))));
    // And the first one is of a commit that is not the last any more.
    let decision = decided(&open(&file, &site), &new(&[approval()]));
    assert!(matches!(decision, Decision::Denied(_)));

    let mut own = review(7002, 2, OWNER, "APPROVED");
    own["commit_id"] = json!(OTHER);
    let site = new(&[approval(), own]);
    let mut registry = open(&file, &site);
    registry.register_verified(second).unwrap();
    assert!(matches!(decided(&registry, &site), Decision::Allowed(_)));
}

/// An approval does not make a grant last longer than it says.
#[test]
fn s_p3_05_9_approved_but_expired() {
    let site = Arc::new(Site::ready());
    let mut registry = open(&new_registry("expired"), &site);
    registry.register_verified(grant()).unwrap();
    for (now, is_allowed) in [
        ("2026-11-30T23:59:59Z", false),
        ("2026-12-01T00:00:00Z", true),
        ("2026-12-30T23:59:59Z", true),
        ("2026-12-31T00:00:00Z", false),
    ] {
        let decision = decided_at(&registry, &site, now);
        assert_eq!(
            matches!(decision, Decision::Allowed(_)),
            is_allowed,
            "{now}"
        );
        assert!(is_allowed || matches!(decision, Decision::Denied(_)));
    }
}

/// The engine never merges the file itself, whatever the policy lists as protected.
#[test]
fn s_p3_05_9_file_is_left_to_the_owner() {
    let site = Arc::new(Site::ready());
    let mut registry = open(&new_registry("protected"), &site);
    registry.register_verified(grant()).unwrap();
    let mut sample = qualified_merge_snapshot();
    sample.policy.as_mut().unwrap().protected_paths = Vec::new();
    let policy = policy();
    policy.set_answer(Ok(sample.policy.unwrap()));
    let mut platform = sample.platform.unwrap();
    platform.diff_paths = Some(vec![FILE.into()]);
    let mut ports = EvaluatePorts {
        registry: &registry,
        identity: &identity(&site),
        certification: &FakeCertification::new(ALL),
        clock: &FixedClock::new(NOW),
        policy: &policy,
        platform: &FakePlatformStatus::new(platform),
        audit: &mut NoAudit,
    };
    let decision = evaluate(&mut ports, &sample.request);
    let Decision::Denied(why) = decision else {
        panic!("{decision:?}");
    };
    assert!(why.reason.contains("protected path"), "{why:?}");
}

// --- 05-3: the certificate -------------------------------------------------------------------

const ALL: CertificationStatus = CertificationStatus {
    valid_certificate: true,
    loop_fingerprint_match: true,
    policy_digest_match: true,
};
const NO_CERTIFICATE: CertificationStatus = CertificationStatus {
    valid_certificate: false,
    ..ALL
};

#[test]
fn s_p3_05_3_cert_fail_blocks() {
    let rights = |right: &'static str| {
        Site::ready().change(TARGET, move |answer| {
            answer["permissions"][right] = json!(true)
        })
    };
    let of = |id: u64| Site::ready().with("user", account(id, "machine"));
    for (case, make) in [
        ("admin", rights("admin")),
        ("maintain", rights("maintain")),
        ("another right", rights("extra")),
        ("a stranger", of(STRANGER)),
        ("the owner", of(OWNER)),
        (
            "a bot",
            Site::ready().change("user", |user| user["type"] = json!("Bot")),
        ),
    ] {
        assert_eq!(certified(&make, &grant()), Ok(NO_CERTIFICATE), "{case}");
        let decision = decided_later("certificate", make);
        let Decision::Blocked(why) = decision else {
            panic!("{case}: {decision:?}");
        };
        assert!(why.reason.contains("certificate is not valid"), "{case}");
    }
    let renamed = Site::ready().change("user", |user| user["login"] = json!("renamed"));
    assert_eq!(certified(&renamed, &grant()), Ok(ALL));
}

/// The program and the policy that run are the ones that were approved, each by itself.
#[test]
fn s_p3_05_3_another_program_or_policy() {
    let site = Site::ready();
    let of = |change: fn(&mut Grant)| {
        let mut grant = grant();
        change(&mut grant);
        certified(&site, &grant).unwrap()
    };
    let fingerprint = CertificationStatus {
        loop_fingerprint_match: false,
        ..ALL
    };
    let digest = CertificationStatus {
        policy_digest_match: false,
        ..ALL
    };
    assert_eq!(of(|_| {}), ALL);
    assert_eq!(of(|g| g.loop_fingerprint = "c".repeat(64)), fingerprint);
    assert_eq!(of(|g| g.policy_digest = "c".repeat(64)), digest);
    assert_eq!(of(|g| g.policy_digest = String::new()), digest);
    let upper = of(|g| g.policy_digest = g.policy_digest.to_uppercase());
    assert_eq!(upper, digest);

    // Approved, registered, and then for another program than the one that runs.
    for change in [
        (|g: &mut Grant| g.loop_fingerprint = "c".repeat(64)) as fn(&mut Grant),
        |g| g.policy_digest = "c".repeat(64),
    ] {
        let mut old = grant();
        change(&mut old);
        let site = Arc::new(Site::ready().holding(file_of(&old)));
        let mut registry = open(&new_registry("another_program"), &site);
        registry.register_verified(old).unwrap();
        let decision = decided(&registry, &site);
        assert!(matches!(decision, Decision::Blocked(_)), "{decision:?}");
    }
}

/// Only for the one that the engine works as, and only for merging.
#[test]
fn s_p3_05_3_certificate_is_for_its_subject() {
    for subject in ["agent-y", "Agent-x", "agent-x ", "", "machine"] {
        let grant = Grant {
            subject: subject.into(),
            ..grant()
        };
        let found = certified(&Site::ready(), &grant);
        assert_eq!(found, Ok(NO_CERTIFICATE), "{subject}");
    }
    let publish = Grant {
        action: "asset.publish".into(),
        ..grant()
    };
    assert_eq!(certified(&Site::ready(), &publish), Ok(NO_CERTIFICATE));
}

/// No evidence is not the same as a failure, but nothing is let through either.
#[test]
fn s_p3_05_3_unknown_certificate_denies() {
    let mut sites = vec![(
        "failed",
        Site {
            exit_code: Some(1),
            ..Site::ready()
        },
    )];
    for path in [TARGET, "user"] {
        sites.push((path, Site::ready().without(path)));
        sites.push((path, Site::ready().printing(path, "null")));
    }
    for (key, value) in [
        ("id", json!("900002")),
        ("id", Value::Null),
        ("type", Value::Null),
    ] {
        let site = Site::ready().change("user", |user| user[key] = value.clone());
        sites.push((key, site));
    }
    let twice = format!("{{\"id\":{STRANGER},\"id\":{MACHINE},\"type\":\"User\"}}");
    sites.push(("twice", Site::ready().printing("user", twice)));
    for (case, site) in sites {
        let error = certified(&site, &grant()).expect_err(case);
        let text = format!("{error:?}");
        assert!(matches!(error, PortError::Unavailable(_)), "{case}");
        for said in [SECRET, "machine", "900002", "900003", HOSTILE] {
            assert!(!text.contains(said), "{case}: {text}");
        }
        if case != "failed" {
            let decision = decided_later("unknown_certificate", site);
            assert!(matches!(decision, Decision::Denied(_)), "{case}");
        }
    }
    let none = FakeSecretSource::default();
    let (site, policy) = (Site::ready(), policy());
    let without = GitHubCertification::new(&site, &none, actor(), &policy);
    assert!(without.certification(&grant()).is_err());
    assert!(site.asked().is_empty());

    policy.set_answer(Err(PortError::Unavailable(HOSTILE.into())));
    let secrets = FakeSecretSource::with_secret(SECRET);
    let blind = GitHubCertification::new(&site, &secrets, actor(), &policy);
    let error = blind.certification(&grant()).unwrap_err();
    assert!(!format!("{error:?}").contains(HOSTILE));
}

// --- 05-7 and 05-8: a revocation, approved in the same way -----------------------------------

const REVOCATION_FILE: &str =
    "apps/sgenaxis-desktop/crates/authority/settings/merge_revocation.json";
const REVOKE: &str = "repos/example/grants/pulls/8";
const REVOKE_FILES: &str = "repos/example/grants/pulls/8/files?per_page=100&page=1";
const REVOKE_REVIEWS: &str = "repos/example/grants/pulls/8/reviews?per_page=100&page=1";

fn revocation() -> Revocation {
    Revocation {
        grant_id: grant().grant_id,
        version: grant().version,
        reason: "the key was lost".into(),
        revoked_at: "2026-12-15T10:00:00Z".into(),
        approval_ref: reference(8, 8001, OTHER),
    }
}

fn revocation_file() -> Value {
    let it = revocation();
    json!({
        "grant_id": it.grant_id, "version": it.version,
        "reason": it.reason, "revoked_at": it.revoked_at,
    })
}

fn revocation_contents() -> String {
    format!("repos/{GRANTS}/contents/{REVOCATION_FILE}?ref={OTHER}")
}

fn holding_revocation(site: Site, text: &str) -> Site {
    let mut answer = stored(text, OTHER);
    answer["path"] = json!(REVOCATION_FILE);
    answer["url"] = json!(format!("https://api.github.com/{}", revocation_contents()));
    site.with(&revocation_contents(), answer)
}

fn revoke_review(id: u64, second: u64, user: u64, state: &str) -> Value {
    let mut review = review(id, second, user, state);
    review["commit_id"] = json!(OTHER);
    review["pull_request_url"] = json!(format!("https://api.github.com/{REVOKE}"));
    review
}

/// The approved grant, and in another pull request its approved revocation.
fn revoking() -> Site {
    let site = Site::ready();
    let mut pull = site.answers[PULL].clone();
    pull["number"] = json!(8);
    pull["head"]["sha"] = json!(OTHER);
    let site = site
        .with(REVOKE, pull)
        .with(
            REVOKE_FILES,
            json!([{ "filename": REVOCATION_FILE, "status": "added" }]),
        )
        .with(
            REVOKE_REVIEWS,
            json!([revoke_review(8001, 1, OWNER, "APPROVED")]),
        );
    holding_revocation(site, &revocation_file().to_string())
}

/// The grant is registered, and then this is tried. Gives back the registry and the result.
fn revoke(name: &str, site: Site) -> (FileRegistry, Arc<Site>, Result<(), PortError>) {
    let file = new_registry(name);
    let mut registry = open(&file, &Arc::new(Site::ready()));
    registry.register_verified(grant()).unwrap();
    let site = Arc::new(site);
    let result = open(&file, &site).revoke_approved(&revocation());
    (registry, site, result)
}

#[test]
fn s_p3_05_8_revocation_approved_by_the_owner() {
    let (registry, site, result) = revoke("revocation", revoking());
    assert_eq!(result, Ok(()));
    let expected = vec![RevocationRecord::Revoked(revocation())];
    assert_eq!(registry.revocations(), Ok(expected));
    let Decision::Denied(why) = decided(&registry, &site) else {
        panic!("not denied");
    };
    assert!(why.reason.contains("revoked"), "{why:?}");
    // The pull request first and last, the file only of the approved commit, and nothing of
    // the grant.
    let asked = site.asked();
    assert_eq!((asked[0].as_str(), asked[4].as_str()), (REVOKE, REVOKE));
    assert!(asked[1..4].contains(&revocation_contents()));
    assert!(!asked[..5].contains(&contents(APPROVED)));
    // In the other order, and as a change of the file.
    let file = revocation_file();
    let text = format!(
        "{{\"revoked_at\":{},\"reason\":{},\"version\":{},\"grant_id\":{}}}",
        file["revoked_at"], file["reason"], file["version"], file["grant_id"]
    );
    let files = json!([{ "filename": REVOCATION_FILE, "status": "modified" }]);
    let site = holding_revocation(revoking(), &text).with(REVOKE_FILES, files);
    assert_eq!(revoke("revocation_2", site).2, Ok(()));
}

#[test]
fn s_p3_05_7_revocation_not_approved_by_the_owner() {
    use RefusedBecause::{NotApproved, NotKnown};
    let good = revocation_file();
    let reviewed = |reviews: Vec<Value>| revoking().with(REVOKE_REVIEWS, json!(reviews));
    let approval = || revoke_review(8001, 1, OWNER, "APPROVED");
    let with = |key: &str, value: Value| {
        let mut file = good.clone();
        file[key] = value;
        holding_revocation(revoking(), &file.to_string())
    };
    let without = |key: &str| {
        let mut file = good.clone();
        file.as_object_mut().unwrap().remove(key).unwrap();
        holding_revocation(revoking(), &file.to_string())
    };
    let changing = |files: Value| revoking().with(REVOKE_FILES, files);
    let file = |name: &str, status: &str| json!({ "filename": name, "status": status });
    let twice = good.to_string().replacen('{', "{\"version\":1,", 1);
    let mut cases = vec![
        ("nobody", reviewed(vec![]), NotApproved),
        (
            "a stranger",
            reviewed(vec![revoke_review(8001, 1, STRANGER, "APPROVED")]),
            NotApproved,
        ),
        (
            "taken back",
            reviewed(vec![
                approval(),
                revoke_review(8002, 2, OWNER, "CHANGES_REQUESTED"),
            ]),
            NotApproved,
        ),
        (
            "opened by the Owner",
            revoking().change(REVOKE, |p| p["user"]["id"] = json!(OWNER)),
            NotApproved,
        ),
        (
            "a commit since",
            revoking().later(REVOKE, |p| p["head"]["sha"] = json!(APPROVED)),
            NotApproved,
        ),
        (
            "closed",
            revoking().change(REVOKE, |p| p["state"] = json!("closed")),
            NotApproved,
        ),
        (
            "the grant",
            changing(json!([file(FILE, "added")])),
            NotApproved,
        ),
        (
            "removed",
            changing(json!([file(REVOCATION_FILE, "removed")])),
            NotApproved,
        ),
        (
            "more than that",
            changing(json!([
                file(REVOCATION_FILE, "added"),
                file("docs/x", "added")
            ])),
            NotApproved,
        ),
        (
            "a field twice",
            holding_revocation(revoking(), &twice),
            NotApproved,
        ),
        (
            "no object",
            holding_revocation(revoking(), "[]"),
            NotApproved,
        ),
        (
            "no JSON",
            holding_revocation(revoking(), "revoke"),
            NotApproved,
        ),
        ("empty", holding_revocation(revoking(), ""), NotApproved),
        (
            "another grant",
            with("grant_id", json!("grant-2")),
            NotApproved,
        ),
        ("another version", with("version", json!(2)), NotApproved),
        ("a fraction", with("version", json!(1.0)), NotApproved),
        ("another reason", with("reason", json!("lost")), NotApproved),
        (
            "another time",
            with("revoked_at", json!("2026-12-15T10:00:01Z")),
            NotApproved,
        ),
        ("one field more", with("note", json!("x")), NotApproved),
    ];
    for key in ["grant_id", "version", "reason", "revoked_at"] {
        cases.push((key, without(key), NotApproved));
    }
    for path in [REVOKE, REVOKE_FILES, REVOKE_REVIEWS, &revocation_contents()] {
        cases.push(("cannot be read", revoking().without(path), NotKnown));
    }
    for (case, site, because) in cases {
        let (registry, site, result) = revoke("revocation_refused", site);
        let Err(PortError::Rejected(text)) = &result else {
            panic!("{case}: {result:?}");
        };
        assert!(!text.contains(SECRET) && !text.contains(HOSTILE));
        let refused = RevocationRecord::Refused {
            grant_id: Some(grant().grant_id),
            version: Some(1),
            because,
        };
        assert_eq!(registry.revocations(), Ok(vec![refused]), "{case}");
        // The grant is as it was.
        let decision = decided(&registry, &site);
        assert!(matches!(decision, Decision::Allowed(_)), "{case}");
    }
}

/// Tries it before the grant is registered, and registers that afterwards.
fn revoke_first(name: &str, site: Site) -> (PathBuf, [Result<(), PortError>; 2]) {
    let file = new_registry(name);
    let revoked = open(&file, &Arc::new(site)).revoke_approved(&revocation());
    let registered = open(&file, &Arc::new(Site::ready())).register_verified(grant());
    (file, [revoked, registered])
}

/// What the Owner revoked never comes into force, in whatever order it arrives.
#[test]
fn s_p3_05_8_revoked_before_it_is_registered() {
    let (file, [revoked, registered]) = revoke_first("revoked_first", revoking());
    assert_eq!(revoked, Ok(()));
    assert!(matches!(registered, Err(PortError::Rejected(_))));
    let site = Arc::new(Site::ready());
    let registry = open(&file, &site);
    let expected = vec![RevocationRecord::Revoked(revocation())];
    assert_eq!(registry.revocations(), Ok(expected));
    let decision = decided(&registry, &site);
    assert!(matches!(decision, Decision::Denied(_)), "{decision:?}");
}

/// Who approves it has to be the Owner all the same.
#[test]
fn s_p3_05_7_unregistered_needs_the_owner_too() {
    use RefusedBecause::{NoSuchGrant, NotKnown};
    let by = |user| vec![revoke_review(8001, 1, user, "APPROVED")];
    let reviewed = |reviews: Vec<Value>| revoking().with(REVOKE_REVIEWS, json!(reviews));
    let opened_by = |id: Value| {
        let site = revoking();
        site.change(REVOKE, move |p| p["user"]["id"] = id.clone())
    };
    let cases = [
        ("nobody", reviewed(vec![]), NoSuchGrant),
        ("a stranger", reviewed(by(STRANGER)), NoSuchGrant),
        ("opened by the Owner", opened_by(json!(OWNER)), NoSuchGrant),
        ("opened by nobody", opened_by(Value::Null), NoSuchGrant),
        (
            "cannot be read",
            revoking().without(REVOKE_REVIEWS),
            NotKnown,
        ),
    ];
    for (case, site, because) in cases {
        let (file, [revoked, registered]) = revoke_first("unregistered", site);
        assert!(matches!(revoked, Err(PortError::Rejected(_))), "{case}");
        assert_eq!(registered, Ok(()), "{case}");
        let site = Arc::new(Site::ready());
        let registry = open(&file, &site);
        let refused = RevocationRecord::Refused {
            grant_id: None,
            version: None,
            because,
        };
        assert_eq!(registry.revocations(), Ok(vec![refused]), "{case}");
        let decision = decided(&registry, &site);
        assert!(matches!(decision, Decision::Allowed(_)), "{case}");
    }
}

/// An account with the name of whoever the grant is for counts only if that is not known.
#[test]
fn s_p3_05_7_name_of_the_subject() {
    let mut review = revoke_review(8001, 1, OWNER, "APPROVED");
    review["user"]["login"] = json!(grant().subject);
    let site = || revoking().with(REVOKE_REVIEWS, json!([review]));
    let refused = revoke("named_as_subject", site()).2;
    assert!(matches!(refused, Err(PortError::Rejected(_))));
    let (_, [revoked, _]) = revoke_first("named_as_subject_first", site());
    assert_eq!(revoked, Ok(()));
}

/// The approval of the grant is none of its revocation, and the other way round.
#[test]
fn s_p3_05_7_one_approval_is_for_one_thing() {
    let site = Arc::new(revoking());
    let of_grant = identity(&site).approved_revocation(&grant().approval_ref, Some(&grant()));
    assert_eq!(of_grant.ok().flatten(), None);
    let swapped = Grant {
        approval_ref: revocation().approval_ref,
        ..grant()
    };
    let status = identity(&site).verify(&swapped);
    assert!(!status.is_ok_and(|s| s.verified_approval));
    // Nothing of a reference in another form gets into an address.
    let site = Arc::new(revoking());
    for other in ["", "approval-1", "pull/8", "pull/08/review/8001/commit/x"] {
        let found = identity(&site).approved_revocation(other, None);
        assert_eq!(found, Ok(None), "{other}");
    }
    assert!(site.asked().is_empty());
}
