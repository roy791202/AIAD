//! What the policy file allows, and that everything else denies. Recorded answers only:
//! nothing here connects anywhere or starts a program.
#[path = "../../authority/tests/support/mod.rs"]
mod support;

use eluslot_authority::adapters::audit_file::FileAuditStore;
use eluslot_authority::adapters::certification_fake::FakeCertification;
use eluslot_authority::adapters::clock_fixed::FixedClock;
use eluslot_authority::adapters::command_fake::CommandAnswer;
use eluslot_authority::adapters::github::status::{EvidenceSources, RequiredCheck, RequiredStatus};
use eluslot_authority::adapters::identity_mock::MockIdentity;
use eluslot_authority::adapters::platform_fake::FakePlatformStatus;
use eluslot_authority::adapters::registry_mem::InMemoryRegistry;
use eluslot_authority::adapters::seam::{CommandOutput, CommandRunner, Secret};
use eluslot_authority::adapters::secret_fake::FakeSecretSource;
use eluslot_authority::app::evaluate::{evaluate, EvaluatePorts};
use eluslot_authority::core::contracts::*;
use eluslot_authority::ports::*;
use eluslot_authority_runner::clock::SystemClock;
use eluslot_authority_runner::enablement;
use eluslot_authority_runner::local_stop::LocalStop;
use eluslot_authority_runner::policy::{RunningPolicy, RunningValues};
use eluslot_authority_runner::policy_file::{Identities, Identity, MergePolicy, Mode, MAX_BYTES};
use eluslot_authority_runner::trusted_file::TrustedFile;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use support::source::{
    checked_runs, files_under, source_files, starts_with, tokenize, Kind, SourceFile, Token,
};
use support::{qualified_merge_snapshot, qualified_publish_snapshot, HEAD};

const COMMIT: &str = "abcdefabcdefabcdefabcdefabcdefabcdefabcd";
const FINGERPRINT: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const SECRET: &str = "github_pat_FAKE_TEST";
const MAIN: &str = "repos/roy791202/AIAD/git/ref/heads/main";
const FILE: &str = "apps/sgenaxis-desktop/crates/authority/settings/merge_policy.json";

// --- The file --------------------------------------------------------------------------------

fn repository(name: &str, mode: &str) -> Value {
    json!({
        "name": name, "mode": mode, "max_merges_per_day": 10,
        "evidence_sources": {
            "ci": [{
                "check": "tests", "workflow": ".github/workflows/ci.yml",
                "event": "pull_request",
            }],
            "security": [{
                "check": "scan", "workflow": ".github/workflows/scan.yaml",
                "event": "pull_request",
            }],
            "post_merge": [{
                "check": "smoke", "workflow": ".github/workflows/after.yml", "event": "push",
            }],
            "acceptance": [{ "context": "acceptance", "bot_account_id": 200 }],
            "ci_confirmation": [{ "context": "confirmed/ci", "bot_account_id": 200 }],
            "security_confirmation": [{ "context": "confirmed/security", "bot_account_id": 200 }],
            "review": [{ "reviewer_account_id": 300 }],
        },
    })
}

fn file_of(repositories: &[Value]) -> Value {
    json!({
        "version": 2, "repositories": repositories,
        "protected_paths": ["apps/sgenaxis-desktop/crates/authority-runner/"],
        "identities": {
            "owner": { "name": "owner", "account_id": 300 },
            "engine": { "name": "agent", "account_id": 400 },
        },
    })
}

const SOURCES: [&str; 7] = [
    "ci",
    "ci_confirmation",
    "security",
    "security_confirmation",
    "post_merge",
    "acceptance",
    "review",
];

/// A file that lets `example/repo` through.
fn good() -> Value {
    file_of(&[repository("example/repo", "on")])
}

// --- The platform ----------------------------------------------------------------------------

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
    let lines: Vec<&str> = (0..out.len())
        .step_by(60)
        .map(|i| &out[i..out.len().min(i + 60)])
        .collect();
    lines.iter().map(|line| format!("{line}\n")).collect()
}

fn contents_path(commit: &str) -> String {
    format!("repos/roy791202/AIAD/contents/{FILE}?ref={commit}")
}

fn head_of_main() -> Value {
    json!({ "ref": "refs/heads/main", "object": { "type": "commit", "sha": COMMIT } })
}

fn contents(bytes: &[u8]) -> Value {
    json!({
        "type": "file", "path": FILE, "name": "merge_policy.json", "encoding": "base64",
        "size": bytes.len(), "content": base64(bytes), "sha": HEAD,
        "url": format!("https://api.github.com/{}", contents_path(COMMIT)),
    })
}

fn ended(exit_code: Option<i32>, stdout: impl ToString) -> CommandAnswer {
    Ok(CommandOutput {
        exit_code,
        stdout: stdout.to_string(),
        stderr: SECRET.into(),
    })
}

/// Answers the two questions that may be asked, and keeps what was asked.
struct Site {
    main: CommandAnswer,
    file: CommandAnswer,
    asked: std::sync::Mutex<Vec<String>>,
}

impl Site {
    fn with(main: CommandAnswer, file: CommandAnswer) -> Self {
        Self {
            main,
            file,
            asked: Default::default(),
        }
    }

    fn holding(bytes: &[u8]) -> Self {
        let file = ended(Some(0), contents(bytes));
        Self::with(ended(Some(0), head_of_main()), file)
    }
}

impl CommandRunner for Site {
    fn run(&self, program: &str, args: &[&str], secret: Option<&Secret>) -> CommandAnswer {
        assert_eq!((program, secret.is_some()), ("gh", true));
        let (path, options) = args.split_last().unwrap();
        let expected = [
            "api",
            "--method",
            "GET",
            "--hostname",
            "github.com",
            "--header",
            "Accept: application/vnd.github+json",
            "--header",
            "X-GitHub-Api-Version: 2022-11-28",
        ];
        assert_eq!(options, expected);
        self.asked.lock().unwrap().push((*path).to_owned());
        if *path == MAIN {
            return self.main.clone();
        }
        assert_eq!(*path, contents_path(COMMIT));
        self.file.clone()
    }
}

// --- What is running -------------------------------------------------------------------------

struct Running {
    fingerprint: Result<String, PortError>,
    others: Result<u64, PortError>,
}

impl Default for Running {
    fn default() -> Self {
        Self {
            fingerprint: Ok(FINGERPRINT.into()),
            others: Ok(0),
        }
    }
}

impl RunningValues for Running {
    fn loop_fingerprint(&self) -> Result<String, PortError> {
        self.fingerprint.clone()
    }
    fn others_today(&self, _: &AuthorityRequest) -> Result<u64, PortError> {
        self.others.clone()
    }
}

/// A folder of its own, and empty.
fn folder(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("authority_runner")
        .join(name);
    if folder.exists() {
        fs::remove_dir_all(&folder).unwrap();
    }
    fs::create_dir_all(&folder).unwrap();
    folder
}

/// Where there is certainly no stop.
fn no_stop() -> LocalStop {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("authority_runner_no_stop");
    fs::create_dir_all(&folder).unwrap();
    LocalStop::new(folder.join("STOP"))
}

fn status(
    site: &Site,
    stop: LocalStop,
    running: &Running,
    request: &AuthorityRequest,
) -> Result<PolicyStatus, PortError> {
    let secrets = FakeSecretSource::with_secret(SECRET);
    let answer =
        RunningPolicy::new(TrustedFile::new(site, &secrets), stop, running).policy(request);
    let shown = format!("{answer:?}");
    assert!(!shown.contains("FAKE"), "{shown}");
    answer
}

fn request(repository: &str) -> AuthorityRequest {
    let mut request = qualified_merge_snapshot().request;
    request.resource = repository.into();
    request
}

/// Judged by the engine, with a grant for just this policy and everything else in order.
fn decided(site: &Site, stop: LocalStop, running: &Running, repository: &str) -> Decision {
    let sample = qualified_merge_snapshot();
    let request = request(repository);
    let mut grant = sample.grant.unwrap();
    grant.resource = repository.into();
    if let Ok(status) = status(site, no_stop(), running, &request) {
        grant.policy_digest = status.policy_digest;
    }
    let identity = || {
        MockIdentity::default()
            .with_issuer("owner")
            .with_approval("owner", "approval-1")
    };
    let mut registry = InMemoryRegistry::new(Arc::new(identity()));
    registry.register_verified(grant).unwrap();
    let secrets = FakeSecretSource::with_secret(SECRET);
    let file = folder(&format!("audit-{:?}", std::thread::current().id())).join("audit.jsonl");
    let mut audit = FileAuditStore::open(&file).unwrap();
    let mut ports = EvaluatePorts {
        registry: &registry,
        identity: &identity(),
        certification: &FakeCertification::new(sample.certification.unwrap()),
        clock: &FixedClock::new(sample.now.unwrap()),
        policy: &RunningPolicy::new(TrustedFile::new(site, &secrets), stop, running),
        platform: &FakePlatformStatus::new(sample.platform.unwrap()),
        audit: &mut audit,
    };
    evaluate(&mut ports, &request)
}

fn decided_by(site: &Site) -> Decision {
    decided(site, no_stop(), &Running::default(), "example/repo")
}

fn is_allowed(decision: &Decision) -> bool {
    matches!(decision, Decision::Allowed(_))
}

fn is_denied(decision: &Decision) -> bool {
    matches!(decision, Decision::Denied(_))
}

// --- 08-9: a file with any mistake -----------------------------------------------------------

fn assert_denies(bytes: &[u8], case: &str) {
    assert!(MergePolicy::parse(bytes).is_err(), "{case}");
    let decision = decided_by(&Site::holding(bytes));
    assert!(is_denied(&decision), "{case}: {decision:?}");
}

/// The value at this address.
fn at<'a>(file: &'a mut Value, address: &str) -> &'a mut Value {
    file.pointer_mut(address).expect(address)
}

#[test]
fn s_p3_08_9_bad_policy_file_denies() {
    let text = good().to_string();
    let decision = decided_by(&Site::holding(text.as_bytes()));
    assert!(is_allowed(&decision), "{decision:?}");

    let nested = "[".repeat(200) + &"]".repeat(200);
    let mut not_text = text.clone().into_bytes();
    // Within a name, where any other letter would be fine.
    let place = text.find("tests").unwrap();
    not_text[place] = 0xff;
    for (case, bytes) in [
        ("empty", Vec::new()),
        ("blank", b" \n".to_vec()),
        ("not UTF-8", not_text),
        ("byte order mark", format!("\u{feff}{text}").into_bytes()),
        (
            "UTF-16",
            text.encode_utf16().flat_map(u16::to_le_bytes).collect(),
        ),
        ("cut off", text.as_bytes()[..text.len() - 1].to_vec()),
        ("something after it", format!("{text} {{}}").into_bytes()),
        ("comment", format!("// x\n{text}").into_bytes()),
        ("comma at the end", text.replace("]}", "],}").into_bytes()),
        ("too deep", nested.into_bytes()),
        ("another kind", b"[]".to_vec()),
        ("null", b"null".to_vec()),
    ] {
        assert_denies(&bytes, case);
    }

    // As large as it may be, and one more.
    let filled = |size: usize| format!("{text}{}", " ".repeat(size - text.len()));
    assert!(is_allowed(&decided_by(&Site::holding(
        filled(MAX_BYTES).as_bytes()
    ))));
    assert_denies(filled(MAX_BYTES + 1).as_bytes(), "too large");
}

/// Every object of the file, with a field that does without one, has one more or has one twice.
#[test]
fn s_p3_08_9_every_field_is_there_once() {
    let objects = [
        "",
        "/identities",
        "/identities/owner",
        "/identities/engine",
        "/repositories/0",
        "/repositories/0/evidence_sources",
        "/repositories/0/evidence_sources/ci/0",
        "/repositories/0/evidence_sources/security/0",
        "/repositories/0/evidence_sources/post_merge/0",
        "/repositories/0/evidence_sources/acceptance/0",
        "/repositories/0/evidence_sources/ci_confirmation/0",
        "/repositories/0/evidence_sources/security_confirmation/0",
        "/repositories/0/evidence_sources/review/0",
    ];
    let mut fields = 0;
    for object in objects {
        let whole = at(&mut good(), object).as_object().unwrap().clone();
        for (key, value) in &whole {
            fields += 1;
            let case = format!("{object}/{key}");
            let mut file = good();
            at(&mut file, object).as_object_mut().unwrap().remove(key);
            assert_denies(file.to_string().as_bytes(), &format!("without {case}"));
            // Not even null, or under another name.
            *at(&mut file, object) = json!(whole);
            at(&mut file, object)[key] = json!(null);
            assert_denies(file.to_string().as_bytes(), &format!("null {case}"));
            at(&mut file, object).as_object_mut().unwrap().remove(key);
            at(&mut file, object)[key.to_uppercase()] = value.clone();
            assert_denies(file.to_string().as_bytes(), &format!("renamed {case}"));
            // Twice, even if it says the same or is spelled otherwise.
            let first = key.chars().next().unwrap();
            let escaped = format!("\\u{:04x}{}", first as u32, &key[1..]);
            for again in [key.as_str(), escaped.as_str()] {
                let mut file = good();
                at(&mut file, object)["PLACE"] = json!(0);
                let text = file.to_string();
                let text = text.replace("\"PLACE\":0", &format!("\"{again}\":{value}"));
                assert_ne!(text, file.to_string());
                assert_denies(text.as_bytes(), &format!("twice {case}"));
            }
        }
        let mut file = good();
        at(&mut file, object)["note"] = json!("x");
        assert_denies(
            file.to_string().as_bytes(),
            &format!("one more in {object}"),
        );
    }
    assert_eq!(fields, 4 + 2 + 2 * 2 + 4 + 7 + 3 * 3 + 3 * 2 + 1);
}

#[test]
fn s_p3_08_9_only_known_values() {
    let numbers = [
        json!(-1),
        json!(1.5),
        json!(10.0),
        json!("10"),
        json!([1]),
        json!(true),
    ];
    let no_number_of_an_account = [&numbers[..], &[json!(0)]].concat();
    let texts = [
        json!(""),
        json!(" "),
        json!(" tests"),
        json!("tests "),
        json!("te\nsts"),
        json!("te\u{200b}sts"),
        json!("*"),
        json!("te*"),
        json!(7),
        json!(["tests"]),
    ];
    let no_list = [json!({}), json!("x"), json!(0)];
    let repo = "/repositories/0";
    let sources = "/repositories/0/evidence_sources";
    let mut cases: Vec<(String, Vec<Value>)> = vec![
        (
            "/version".into(),
            vec![
                json!(0),
                json!(1),
                json!(3),
                json!("2"),
                json!(2.0),
                json!(true),
            ],
        ),
        ("/repositories".into(), no_list.to_vec()),
        (
            repo.into(),
            vec![json!("example/repo"), json!([]), json!(null)],
        ),
        (
            format!("{repo}/name"),
            [
                "example",
                "example/",
                "/repo",
                "example/repo/x",
                "example/*",
                "*/repo",
                "*",
                "example/re?o",
                "example/..",
                "example/repo ",
                " example/repo",
                "example\\repo",
                "example/rep\u{f6}",
                "https://github.com/example/repo",
                "",
            ]
            .map(|name| json!(name))
            .to_vec(),
        ),
        (
            format!("{repo}/mode"),
            vec![
                json!("On"),
                json!("on "),
                json!("enabled"),
                json!(""),
                json!(true),
            ],
        ),
        (format!("{repo}/max_merges_per_day"), numbers.to_vec()),
        (
            "/protected_paths".into(),
            [&no_list[..], &[json!([])]].concat(),
        ),
        (
            "/protected_paths/0".into(),
            [
                "",
                " ",
                "/",
                ".",
                "./docs",
                "../x",
                "docs/../x",
                "docs//x",
                "/docs",
                "docs\\x",
                "C:/x",
                "*",
                "*.rs",
                "apps/*/x",
                "docs/?",
                "docs/[a]",
                " docs",
                "docs\u{200b}",
            ]
            .map(|path| json!(path))
            .into_iter()
            .chain([json!(1), json!(["docs"])])
            .collect(),
        ),
    ];
    for gate in SOURCES {
        cases.push((format!("{sources}/{gate}"), no_list.to_vec()));
        cases.push((format!("{sources}/{gate}/0"), vec![json!("x"), json!([])]));
    }
    for (gate, other_event) in [
        ("ci", "push"),
        ("security", "push"),
        ("post_merge", "pull_request"),
    ] {
        cases.push((format!("{sources}/{gate}/0/check"), texts.to_vec()));
        let events = [other_event, "pull_request_target", "workflow_dispatch", ""];
        let events = events.map(|event| json!(event)).to_vec();
        cases.push((format!("{sources}/{gate}/0/event"), events));
        let workflows = [
            "ci.yml",
            "",
            ".github/workflows/",
            ".github/workflows/.yml",
            ".github/workflows/ci",
            ".github/workflows/ci.yml@main",
            ".github/workflows/x/ci.yml",
            ".github/workflows/../ci.yml",
            ".github/workflows/*.yml",
            "/.github/workflows/ci.yml",
            "example/repo/.github/workflows/ci.yml",
        ];
        let workflows = workflows.map(|path| json!(path)).to_vec();
        cases.push((format!("{sources}/{gate}/0/workflow"), workflows));
    }
    let no_number = no_number_of_an_account.to_vec();
    for gate in ["acceptance", "ci_confirmation", "security_confirmation"] {
        let entry = format!("{sources}/{gate}/0");
        cases.push((format!("{entry}/context"), texts.to_vec()));
        cases.push((format!("{entry}/bot_account_id"), no_number.clone()));
    }
    let reviewer = format!("{sources}/review/0/reviewer_account_id");
    cases.push((reviewer, no_number.clone()));
    for who in ["owner", "engine"] {
        let identity = format!("/identities/{who}");
        cases.push((identity.clone(), vec![json!("x"), json!([]), json!(300)]));
        cases.push((format!("{identity}/name"), texts.to_vec()));
        // 0 is only for a file that turns nothing on.
        cases.push((format!("{identity}/account_id"), no_number.clone()));
    }
    cases.push(("/identities".into(), no_list.to_vec()));
    for (address, values) in cases {
        for value in values {
            let mut file = good();
            *at(&mut file, &address) = value.clone();
            assert_denies(file.to_string().as_bytes(), &format!("{address} = {value}"));
        }
    }
}

/// The form from before, and each half of the way from it to this one.
#[test]
fn s_p3_08_9_version_and_identities_belong_together() {
    let mut without = good();
    without.as_object_mut().unwrap().remove("identities");
    for (version, file) in [(1, &without), (2, &without), (1, &good())] {
        let mut file = file.clone();
        file["version"] = json!(version);
        assert_denies(file.to_string().as_bytes(), &format!("{version}: {file}"));
    }
}

/// Whoever is left open is no mistake as long as nothing is turned on or watched.
#[test]
fn s_p3_08_9_open_identities_turn_nothing_on() {
    for who in ["owner", "engine"] {
        let field = format!("/identities/{who}/account_id");
        for (modes, is_valid) in [
            (vec![], true),
            (vec!["off"], true),
            (vec!["off", "on"], false),
            (vec!["observe", "off"], false),
        ] {
            let names = ["example/repo", "example/other"];
            let listed = names.iter().zip(&modes);
            let listed: Vec<Value> = listed.map(|(name, mode)| repository(name, mode)).collect();
            let mut file = file_of(&listed);
            *at(&mut file, &field) = json!(0);
            let bytes = file.to_string().into_bytes();
            let read = MergePolicy::parse(&bytes);
            assert_eq!(read.is_ok(), is_valid, "{who} {modes:?}: {read:?}");
            if let Err(why) = read {
                assert_eq!(why.at, field[1..].replace('/', "."));
            }
            for name in names {
                let site = Site::holding(&bytes);
                let decision = decided(&site, no_stop(), &Running::default(), name);
                assert!(is_denied(&decision), "{who} {modes:?}: {decision:?}");
            }
        }
    }
}

/// A number that is filled in belongs to a name that is filled in as well.
#[test]
fn s_p3_08_9_number_with_an_open_name_is_invalid() {
    for who in ["owner", "engine"] {
        for name in ["owner-not-set", "engine-not-set"] {
            for mode in ["off", "on"] {
                let mut file = file_of(&[repository("example/repo", mode)]);
                *at(&mut file, &format!("/identities/{who}/name")) = json!(name);
                let bytes = file.to_string().into_bytes();
                let why = MergePolicy::parse(&bytes).unwrap_err();
                assert_eq!(why.at, format!("identities.{who}.name"), "{name} {mode}");
                assert_denies(&bytes, name);
            }
        }
    }
}

#[test]
fn s_p3_08_9_nothing_is_listed_twice() {
    // The platform makes no difference between small and capital letters in a name.
    for again in ["example/repo", "Example/Repo"] {
        for mode in ["on", "off"] {
            let file = file_of(&[repository("example/repo", "on"), repository(again, mode)]);
            assert_denies(file.to_string().as_bytes(), again);
        }
    }
    let sources = "/repositories/0/evidence_sources";
    let lists = SOURCES.map(|gate| format!("{sources}/{gate}"));
    for list in lists.into_iter().chain(["/protected_paths".into()]) {
        let mut file = good();
        let entries = at(&mut file, &list).as_array_mut().unwrap();
        entries.push(entries[0].clone());
        assert_denies(file.to_string().as_bytes(), &list);
    }
}

/// It says where the mistake is, and nothing of what is written there.
#[test]
fn s_p3_08_9_mistake_is_named() {
    let mut file = file_of(&[repository("a/b", "off"), repository("c/d", "on")]);
    *at(&mut file, "/repositories/1/mode") = json!(SECRET);
    let why = MergePolicy::parse(file.to_string().as_bytes()).unwrap_err();
    assert_eq!(why.at, "repositories[1].mode");
    assert!(!why.to_string().contains("FAKE"));
    at(&mut file, "/repositories/1")[SECRET] = json!(1);
    let why = MergePolicy::parse(file.to_string().as_bytes()).unwrap_err();
    assert_eq!(why.at, "repositories[1]");
    assert!(!format!("{why} {why:?}").contains("FAKE"));

    // The likely mistake: the number of the App for the one of its account.
    let mut file = good();
    let bot = "/repositories/0/evidence_sources/acceptance/0";
    *at(&mut file, bot) = json!({ "context": "acceptance", "app_id": 200 });
    let why = MergePolicy::parse(file.to_string().as_bytes()).unwrap_err();
    assert_eq!(why.at, "repositories[0].evidence_sources.acceptance[0]");
}

#[test]
fn s_p3_08_9_what_the_file_says() {
    let policy = MergePolicy::parse(good().to_string().as_bytes()).unwrap();
    let check = |workflow: &str, job: &str| {
        vec![RequiredCheck {
            workflow: workflow.into(),
            job: job.into(),
        }]
    };
    let status = |context: &str| RequiredStatus {
        context: context.into(),
        bot: 200,
    };
    let expected = EvidenceSources {
        ci: check(".github/workflows/ci.yml", "tests"),
        security: check(".github/workflows/scan.yaml", "scan"),
        post_merge: check(".github/workflows/after.yml", "smoke"),
        ci_confirmation: Some(status("confirmed/ci")),
        security_confirmation: Some(status("confirmed/security")),
        acceptance: vec![status("acceptance")],
        reviewers: vec![300],
    };
    let listed = policy.repository("example/repo").unwrap();
    assert_eq!(listed.evidence_sources, expected);
    assert_eq!((listed.mode, listed.max_merges_per_day), (Mode::On, 10));
    let identity = |name: &str, account_id| Identity {
        name: name.into(),
        account_id,
    };
    let expected = Identities {
        owner: identity("owner", 300),
        engine: identity("agent", 400),
    };
    assert_eq!(policy.identities, expected);
    assert_eq!(
        policy.protected_paths,
        ["apps/sgenaxis-desktop/crates/authority-runner/"]
    );

    // Nobody named for a gate: it stays unknown. And none at all may be merged.
    let mut file = good();
    for gate in SOURCES {
        *at(
            &mut file,
            &format!("/repositories/0/evidence_sources/{gate}"),
        ) = json!([]);
    }
    *at(&mut file, "/repositories/0/max_merges_per_day") = json!(0);
    let policy = MergePolicy::parse(file.to_string().as_bytes()).unwrap();
    assert_eq!(
        policy.repositories[0].evidence_sources,
        EvidenceSources::default()
    );
    assert_eq!(policy.repositories[0].max_merges_per_day, 0);
}

/// Each kind of status has a name of its own, and each gate at most one confirmation.
#[test]
fn s_p3_08_9_confirmations_are_told_apart() {
    let place = |gate: &str| format!("/repositories/0/evidence_sources/{gate}");
    let confirmations = ["ci_confirmation", "security_confirmation"];
    let pairs = [
        ("ci_confirmation", "acceptance"),
        ("security_confirmation", "acceptance"),
        ("security_confirmation", "ci_confirmation"),
    ];
    for (one, other) in pairs {
        // Whoever writes it, and however its letters are written.
        for bot in [200, 201] {
            for name in ["same/name", "Same/Name"] {
                let mut file = good();
                *at(&mut file, &place(other)) =
                    json!([{ "context": "same/name", "bot_account_id": 200 }]);
                *at(&mut file, &place(one)) = json!([{ "context": name, "bot_account_id": bot }]);
                assert_denies(file.to_string().as_bytes(), &format!("{one} as {other}"));
            }
        }
    }
    // Also if it is not the first one.
    let mut file = good();
    let entries = at(&mut file, &place("acceptance")).as_array_mut().unwrap();
    entries.push(json!({ "context": "confirmed/ci", "bot_account_id": 200 }));
    assert_denies(file.to_string().as_bytes(), "second acceptance");
    for gate in confirmations {
        let mut file = good();
        let entries = at(&mut file, &place(gate)).as_array_mut().unwrap();
        entries.push(json!({ "context": "another", "bot_account_id": 200 }));
        assert_denies(file.to_string().as_bytes(), &format!("two for {gate}"));

        // None is no mistake in the file, but only that one is missing then.
        let mut file = good();
        *at(&mut file, &place(gate)) = json!([]);
        let policy = MergePolicy::parse(file.to_string().as_bytes()).unwrap();
        let listed = &policy.repositories[0].evidence_sources;
        let is_there = [&listed.ci_confirmation, &listed.security_confirmation];
        assert_eq!(
            is_there.map(Option::is_some),
            confirmations.map(|c| c != gate)
        );
    }
}

/// What the delivered file has to protect, in addition to the engine itself. There may be
/// more of it, but not less (D-P3-22).
const REQUIRED: [&str; 11] = [
    "apps/sgenaxis-desktop/crates/authority-runner/",
    "apps/sgenaxis-desktop/crates/confirm-tool/",
    "apps/sgenaxis-desktop/Cargo.toml",
    "apps/sgenaxis-desktop/Cargo.lock",
    "apps/sgenaxis-desktop/crates/Cargo.toml",
    "apps/sgenaxis-desktop/crates/sgenaxis-adapters/examples/",
    "apps/sgenaxis-desktop/src-tauri/build.rs",
    "apps/sgenaxis-desktop/src-tauri/Cargo.toml",
    "apps/sgenaxis-desktop/src-tauri/Cargo.lock",
    "docs/product-plan/delegated-authority/",
    "docs/product-plan/delegated-authority-p3/",
];

fn delivered(name: &str) -> Vec<u8> {
    let settings = Path::new(env!("CARGO_MANIFEST_DIR")).join("../authority/settings");
    fs::read(settings.join(name)).unwrap()
}

/// Whether these two files may be delivered together.
fn may_be_delivered(policy: &[u8], records: &[u8]) -> Result<(), String> {
    let policy = MergePolicy::parse(policy).map_err(|why| why.to_string())?;
    for required in REQUIRED {
        if !policy.protected_paths.iter().any(|path| path == required) {
            return Err(format!("{required} is not protected"));
        }
    }
    if policy.repositories.iter().any(|r| r.mode == Mode::Observe) {
        return Err("a repository is observed".into());
    }
    let now = SystemClock.now_utc().unwrap();
    enablement::check(&policy, records, &now[..10]).map_err(|why| why.to_string())
}

/// The file that is delivered lets nobody merge, and protects all that it has to. One that
/// lets somebody merge needs the record of it.
#[test]
fn s_p3_08_9_delivered_file_lists_no_repository() {
    let (bytes, records) = (delivered("merge_policy.json"), delivered("enablement.json"));
    assert_eq!(may_be_delivered(&bytes, &records), Ok(()));
    let policy = MergePolicy::parse(&bytes).unwrap();
    let listed = policy.repositories.iter().filter(|r| r.mode == Mode::Off);
    let listed = listed.map(|r| r.name.as_str());
    for repository in listed.chain(["example/repo", "roy791202/AIAD"]) {
        let site = Site::holding(&bytes);
        let decision = decided(&site, no_stop(), &Running::default(), repository);
        assert!(is_denied(&decision), "{decision:?}");
    }

    let file: Value = serde_json::from_slice(&bytes).unwrap();
    let refused = |file: &Value, case: &str| {
        let result = may_be_delivered(file.to_string().as_bytes(), &records);
        assert!(result.is_err(), "{case}");
    };
    for required in REQUIRED {
        let mut less = file.clone();
        let paths = less["protected_paths"].as_array_mut().unwrap();
        paths.retain(|path| path != required);
        refused(&less, required);
    }
    let mut more = file.clone();
    let paths = more["protected_paths"].as_array_mut().unwrap();
    paths.push(json!("docs/more/"));
    let result = may_be_delivered(more.to_string().as_bytes(), &records);
    assert_eq!(result, Ok(()));
    for mode in ["on", "observe"] {
        let mut turned_on = file.clone();
        turned_on["repositories"] = json!([repository("example/new", mode)]);
        refused(&turned_on, mode);
        for who in ["owner", "engine"] {
            turned_on["identities"][who] = json!({ "name": "x", "account_id": 300 });
        }
        refused(&turned_on, mode);
    }
}

// --- 08-10: from where, and the stop -----------------------------------------------------------

#[test]
fn s_p3_08_10_trusted_commit_and_local_stop() {
    let bytes = good().to_string();
    let site = Site::holding(bytes.as_bytes());
    let mut asked_for = request("example/repo");
    let read = |request: &AuthorityRequest| {
        site.asked.lock().unwrap().clear();
        let status = status(&site, no_stop(), &Running::default(), request).unwrap();
        (status, site.asked.lock().unwrap().clone())
    };
    let (found, asked) = read(&asked_for);
    assert!(found.dispatch_enabled && found.budget_available);
    // First which commit it is, then the file of that commit. And nothing else.
    assert_eq!(asked, [MAIN.to_owned(), contents_path(COMMIT)]);
    // Whatever is to be merged, it is read from there.
    asked_for.target = "other".into();
    asked_for.pr_number = Some(8);
    asked_for.head_sha = Some(HEAD.into());
    asked_for.resource = "example/other".into();
    let (found, again) = read(&asked_for);
    assert!(!found.dispatch_enabled);
    assert_eq!(again, asked);
}

/// Each time anew: what was read before is not used again.
#[test]
fn s_p3_08_10_read_each_time() {
    let mut site = Site::holding(good().to_string().as_bytes());
    assert!(is_allowed(&decided_by(&site)));
    let good_file = std::mem::replace(&mut site.file, ended(Some(1), ""));
    assert!(is_denied(&decided_by(&site)));
    site.file = good_file;
    assert!(is_allowed(&decided_by(&site)));
    site.main = Err(PortError::Unavailable(SECRET.into()));
    assert!(is_denied(&decided_by(&site)));
}

#[test]
fn s_p3_08_10_unclear_answer_denies() {
    let changed = |mut answer: Value, key: &str, value: Value| {
        *answer.pointer_mut(key).unwrap() = value;
        ended(Some(0), answer)
    };
    let failures = || {
        [
            Err(PortError::Unavailable(SECRET.into())),
            Err(PortError::Rejected(SECRET.into())),
            ended(Some(0), ""),
            ended(Some(0), "null"),
            ended(Some(0), "{"),
        ]
    };
    let main = |key, value| changed(head_of_main(), key, value);
    let twice = |answer: Value| {
        let text = answer.to_string();
        ended(
            Some(0),
            text.replacen('{', "{\"ref\":\"x\",\"path\":\"x\",", 1),
        )
    };
    let mut mains = failures().to_vec();
    mains.extend([
        ended(Some(1), head_of_main()),
        ended(None, head_of_main()),
        twice(head_of_main()),
        main("/ref", json!("refs/heads/main2")),
        main("/ref", json!("refs/tags/main")),
        main("/ref", json!(null)),
        main("/object/type", json!("tag")),
        main("/object/sha", json!(COMMIT[..39])),
        main("/object/sha", json!(COMMIT.to_uppercase())),
        main("/object/sha", json!("main")),
        main("/object/sha", json!(null)),
        // The form of an answer with more than one of them.
        ended(Some(0), json!([head_of_main()])),
    ]);
    // Of a length that has to be filled up.
    let text = good().to_string();
    let text = format!("{text}{}", " ".repeat((4 - text.len() % 3) % 3));
    let bytes = text.as_bytes();
    assert!(base64(bytes).ends_with("==\n") && is_allowed(&decided_by(&Site::holding(bytes))));
    for answer in mains {
        let site = Site::with(answer.clone(), ended(Some(0), contents(bytes)));
        let decision = decided_by(&site);
        assert!(is_denied(&decision), "{answer:?}: {decision:?}");
        let asked = site.asked.lock().unwrap();
        assert!(asked.iter().all(|path| path == MAIN), "{answer:?}");
    }

    let file = |key, value| changed(contents(bytes), key, value);
    let encoded = base64(bytes);
    let elsewhere = |commit: &str, repository: &str| {
        let path = contents_path(commit).replace("roy791202/AIAD", repository);
        json!(format!("https://api.github.com/{path}"))
    };
    let mut files = failures().to_vec();
    files.extend([
        ended(Some(1), contents(bytes)),
        ended(None, contents(bytes)),
        twice(contents(bytes)),
        file("/type", json!("symlink")),
        file("/type", json!("submodule")),
        file("/type", json!("dir")),
        file("/path", json!("settings/merge_policy.json")),
        file("/path", json!(null)),
        // Of another commit or repository.
        file("/url", elsewhere(HEAD, "roy791202/AIAD")),
        file("/url", elsewhere("main", "roy791202/AIAD")),
        file("/url", elsewhere(COMMIT, "example/repo")),
        file("/url", json!(null)),
        // Not all of it.
        file("/encoding", json!("none")),
        file("/encoding", json!("utf-8")),
        file("/size", json!(bytes.len() + 1)),
        file("/size", json!(null)),
        file("/content", json!("")),
        file("/content", json!(null)),
        file("/content", json!(encoded.trim_end_matches(['\n', '=']))),
        file("/content", json!(format!("{encoded}===="))),
        file("/content", json!(format!("={}", &encoded[1..]))),
        file("/content", json!(encoded.replacen('e', "-", 1))),
        file("/content", json!(encoded.replacen('e', " ", 1))),
        // The list of a folder.
        ended(Some(0), json!([contents(bytes)])),
    ]);
    for answer in files {
        let site = Site::with(ended(Some(0), head_of_main()), answer.clone());
        let decision = decided_by(&site);
        assert!(is_denied(&decision), "{answer:?}: {decision:?}");
    }

    // Without a credential, nothing is asked.
    let site = Site::holding(bytes);
    let none = FakeSecretSource::default();
    assert!(TrustedFile::new(&site, &none).read().is_err());
    assert!(site.asked.lock().unwrap().is_empty());
}

#[test]
fn s_p3_08_10_file_is_read_as_it_is_stored() {
    for length in 0..8 {
        for part in [[0; 3], [0x7f; 3], [0xff; 3], [0xfb, 0xef, 0xbe]] {
            let bytes = [part.repeat(length), b"\r\n".to_vec()].concat();
            let site = Site::holding(&bytes);
            let secrets = FakeSecretSource::with_secret(SECRET);
            assert_eq!(TrustedFile::new(&site, &secrets).read(), Ok(bytes));
        }
    }
    // Filled up in the middle, with other signs in between, or cut off: not for the size.
    for (content, size) in [
        ("QQ==QQ==", 2),
        ("QUFB QUFB", 6),
        ("QUFB\tQUFB", 6),
        ("QUFBQQ", 4),
    ] {
        let mut answer = contents(&vec![b'A'; size]);
        answer["content"] = json!(content);
        let site = Site::with(ended(Some(0), head_of_main()), ended(Some(0), answer));
        let secrets = FakeSecretSource::with_secret(SECRET);
        let read = TrustedFile::new(&site, &secrets).read();
        assert!(read.is_err(), "{content}: {read:?}");
    }
    // As the platform wrote it.
    let mut answer = contents(b"[package]\nname = \"eluslot-authority\"\nversion = \"0.1.0\"\n");
    answer["content"] =
        json!("W3BhY2thZ2VdCm5hbWUgPSAiZWx1c2xvdC1hdXRob3JpdHkiCnZlcnNpb24g\nPSAiMC4xLjAiCg==\n");
    let site = Site::with(ended(Some(0), head_of_main()), ended(Some(0), answer));
    let secrets = FakeSecretSource::with_secret(SECRET);
    let read = TrustedFile::new(&site, &secrets).read().unwrap();
    assert!(read.starts_with(b"[package]\nname") && read.ends_with(b"\"0.1.0\"\n"));
}

/// Set in every way, and wherever it cannot be told whether it is.
#[test]
fn s_p3_08_10_local_stop_only_stops() {
    let folder = folder("stop");
    let there = |name: &str| folder.join(name).join("STOP");
    for name in ["none", "file", "empty", "folder", "extension", "small"] {
        fs::create_dir(folder.join(name)).unwrap();
    }
    fs::write(there("file"), "{\"mode\":\"on\"}").unwrap();
    fs::write(there("empty"), "").unwrap();
    fs::create_dir(there("folder")).unwrap();
    fs::write(there("extension").with_extension("txt"), "").unwrap();
    fs::write(there("small").with_file_name("stop"), "").unwrap();
    fs::write(folder.join("no_folder"), "").unwrap();
    // Something else there does not count.
    fs::write(there("none").with_file_name("audit.jsonl"), "").unwrap();
    fs::write(there("none").with_file_name("NONSTOP"), "").unwrap();

    let file = file_of(&[
        repository("example/repo", "on"),
        repository("example/off", "off"),
        repository("example/observe", "observe"),
    ]);
    let site = Site::holding(file.to_string().as_bytes());
    let running = Running::default();
    let read = |stop: LocalStop, name: &str| status(&site, stop, &running, &request(name)).unwrap();
    assert!(read(LocalStop::new(there("none")), "example/repo").dispatch_enabled);

    let stops = [
        there("file"),
        there("empty"),
        there("folder"),
        there("extension"),
        there("small"),
        // Its folder is missing, or is none.
        there("missing"),
        there("no_folder"),
        PathBuf::from("STOP"),
        // The folder is there, but it depends on where the program was started.
        PathBuf::from("./STOP"),
        PathBuf::from("./no_folder/STOP"),
        PathBuf::new(),
        folder.ancestors().last().unwrap().to_path_buf(),
    ];
    for path in stops {
        let decision = decided(&site, LocalStop::new(&path), &running, "example/repo");
        assert!(is_denied(&decision), "{path:?}: {decision:?}");
        for name in [
            "example/repo",
            "example/off",
            "example/observe",
            "example/x",
        ] {
            let without = read(no_stop(), name);
            let with = read(LocalStop::new(&path), name);
            // It changes this one value, and only to off.
            assert!(!with.dispatch_enabled, "{path:?} {name}");
            let expected = PolicyStatus {
                dispatch_enabled: false,
                ..without
            };
            assert_eq!(with, expected, "{path:?} {name}");
        }
    }
}

/// A link of that name counts, also if it leads nowhere.
#[test]
fn s_p3_08_10_link_is_a_stop() {
    #[cfg(unix)]
    use std::os::unix::fs::symlink;
    #[cfg(windows)]
    use std::os::windows::fs::symlink_file as symlink;
    let folder = folder("link");
    let link = symlink("nowhere", folder.join("STOP"));
    // Windows lets only some accounts make links.
    if cfg!(windows) && link.as_ref().is_err_and(|e| e.raw_os_error() == Some(1314)) {
        return eprintln!("not checked: this account may not make links");
    }
    link.unwrap();
    assert!(LocalStop::new(folder.join("STOP")).is_set());
}

/// Made while the file was being read, it counts already.
#[test]
fn s_p3_08_10_stop_during_the_reading() {
    struct Late<'a>(&'a Site, PathBuf);
    impl CommandRunner for Late<'_> {
        fn run(&self, program: &str, args: &[&str], secret: Option<&Secret>) -> CommandAnswer {
            fs::write(&self.1, "").unwrap();
            self.0.run(program, args, secret)
        }
    }
    let path = folder("late").join("STOP");
    let site = Site::holding(good().to_string().as_bytes());
    let late = Late(&site, path.clone());
    let secrets = FakeSecretSource::with_secret(SECRET);
    let running = Running::default();
    let file = TrustedFile::new(&late, &secrets);
    let policy = RunningPolicy::new(file, LocalStop::new(path), &running);
    let found = policy.policy(&request("example/repo")).unwrap();
    assert!(!found.dispatch_enabled);
}

/// The one place that asks for a command has it checked against the list of the engine.
#[test]
fn s_p3_06_5_policy_command_is_checked() {
    let files = source_files();
    let runs = files
        .iter()
        .map(|(file, t)| (file.as_str(), checked_runs(t)));
    let runs: Vec<_> = runs.filter(|(_, (runs, _))| *runs > 0).collect();
    assert_eq!(runs, [("trusted_file.rs", (1, 1))]);
}

/// Only the stop and the records are files of this machine, and nothing here starts or reaches
/// anything. The one value from outside is the fingerprint, fixed when it was built.
#[test]
fn s_p3_08_10_reads_no_other_file() {
    let mut files = source_files();
    assert_eq!(files.len(), 18);
    let build = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("build.rs"));
    files.push(("build.rs".into(), tokenize(&build.unwrap())));
    let of_the_build = [
        ("fingerprint.rs", "AUTHORITY_LOOP_FINGERPRINT"),
        ("build.rs", "CARGO_MANIFEST_DIR"),
    ];
    for (file, tokens) in &files {
        // It starts the program; how it does so is checked below.
        let is_runner = file == "gh_runner.rs";
        let names = tokens.iter().filter(|t| t.kind == Kind::Ident);
        for token in names {
            let name = token.text.as_str();
            let reaches_out = ["net", "extern", "option_env", "macro_rules"];
            assert!(!reaches_out.contains(&name), "{file}: {name}");
            let of_the_runner = ["process", "Command", "unsafe", "unsafe_code", "windows_sys"];
            let is_known = is_runner || (file == "lib.rs" && name == "unsafe_code");
            // Asks Windows how many names a file has, which the library does not tell yet.
            let asks = ["unsafe", "unsafe_code", "windows_sys"];
            let is_known = is_known || (file == "own_file.rs" && asks.contains(&name));
            assert!(is_known || !of_the_runner.contains(&name), "{file}: {name}");
            assert!(!name.starts_with("include"), "{file}: {name}");
            assert!(!name.contains("Fake") && !name.contains("InMemory"));
            let with_files = [
                "alone.rs",
                "assembly.rs",
                "gh_runner.rs",
                "local_stop.rs",
                "notice.rs",
                "own_file.rs",
                "record_files.rs",
                "record_index.rs",
                "request_log.rs",
                "build.rs",
            ];
            assert!(name != "fs" || with_files.contains(&&**file), "{file}");
        }
        // The runner sets some for the program, and reads none.
        let is_set = |i: usize| is_runner && tokens[i - 1].is(".") && tokens[i + 1].is("(");
        let values: Vec<usize> = (0..tokens.len())
            .filter(|i| tokens[*i].kind == Kind::Ident && tokens[*i].text == "env")
            .filter(|i| !is_set(*i))
            .collect();
        let known = of_the_build.iter().find(|(name, _)| name == file);
        assert_eq!(values.len(), usize::from(known.is_some()), "{file}");
        for (at, (_, value)) in values.into_iter().zip(known) {
            assert!(starts_with(&tokens[at..], &["env", "!", "("]), "{file}");
            assert_eq!(tokens[at + 3].text, *value, "{file}");
            assert!(tokens[at + 4].is(")"), "{file}");
        }
        let forbidden = support::source::forbidden_names(tokens);
        assert!(forbidden.is_empty(), "{file}: {forbidden:?}");
    }
}

// --- 08-12: each repository by itself --------------------------------------------------------

#[test]
fn s_p3_08_12_mode_per_repository() {
    let names = ["example/on", "example/observe", "example/off"];
    let file = |modes: [&str; 3]| {
        let listed: Vec<Value> = names
            .iter()
            .zip(modes)
            .map(|(name, mode)| repository(name, mode))
            .collect();
        Site::holding(file_of(&listed).to_string().as_bytes())
    };
    let running = Running::default();
    let modes = ["on", "observe", "off"];
    for first in modes {
        for second in modes {
            for third in modes {
                let all = [first, second, third];
                let site = file(all);
                for (name, mode) in names.iter().zip(all) {
                    let decision = decided(&site, no_stop(), &running, name);
                    assert_eq!(is_allowed(&decision), mode == "on", "{all:?} {name}");
                    assert_eq!(is_denied(&decision), mode != "on", "{all:?} {name}");
                }
                // Not listed, or not written like that.
                for name in ["example/none", "Example/on", "example/ON", "example/o"] {
                    let decision = decided(&site, no_stop(), &running, name);
                    assert!(is_denied(&decision), "{all:?} {name}");
                }
            }
        }
    }
}

/// The modes are for merging. Something else of the same name is not let through by them.
#[test]
fn s_p3_08_12_only_for_merging() {
    let mut request = qualified_publish_snapshot().request;
    request.resource = "example/repo".into();
    let site = Site::holding(good().to_string().as_bytes());
    let found = status(&site, no_stop(), &Running::default(), &request).unwrap();
    assert!(!found.dispatch_enabled && !found.budget_available);
}

/// What the file and the program say goes to the engine as it is.
#[test]
fn s_p3_08_12_values_of_the_running_program() {
    let limit = |max: u64, others: Result<u64, PortError>| {
        let mut file = good();
        *at(&mut file, "/repositories/0/max_merges_per_day") = json!(max);
        let site = Site::holding(file.to_string().as_bytes());
        let running = Running {
            others,
            ..Running::default()
        };
        is_allowed(&decided(&site, no_stop(), &running, "example/repo"))
    };
    let unknown = || Err(PortError::Unavailable("x".into()));
    assert!(limit(1, Ok(0)) && limit(10, Ok(9)));
    assert!(!limit(0, Ok(0)) && !limit(1, Ok(1)) && !limit(10, Ok(10)));
    assert!(!limit(1, Ok(2)) && !limit(10, unknown()));

    let file = concat!(
        r#"{"version":2,"repositories":[],"protected_paths":["x"],"identities":{"#,
        r#""owner":{"name":"o","account_id":1},"engine":{"name":"e","account_id":2}}}"#
    );
    let site = Site::holding(file.as_bytes());
    let found = status(&site, no_stop(), &Running::default(), &request("a/b")).unwrap();
    // Worked out with another program.
    assert_eq!(
        found.policy_digest,
        "393e53f908bf2bc07dac7d6bb98a146149c65eb313f289cb3d0f2cf2265b70f6"
    );
    assert_eq!(found.loop_fingerprint, FINGERPRINT);
    assert_eq!(found.protected_paths, ["x"]);
    let running = Running {
        fingerprint: unknown().map(|_: u64| String::new()),
        ..Running::default()
    };
    let site = Site::holding(good().to_string().as_bytes());
    let decision = decided(&site, no_stop(), &running, "example/repo");
    assert!(is_denied(&decision), "{decision:?}");
}

/// Which type implements the runner, in which file.
fn runners(files: &[SourceFile]) -> Vec<String> {
    let mut found = Vec::new();
    for (file, tokens) in files {
        for at in 0..tokens.len() {
            if starts_with(&tokens[at..], &["CommandRunner", "for"]) {
                found.push(format!("{file}: {}", tokens[at + 2].text));
            }
        }
    }
    found
}

fn count(tokens: &[Token], expected: &[&str]) -> usize {
    let at = |i: &usize| starts_with(&tokens[*i..], expected);
    (0..tokens.len()).filter(at).count()
}

#[test]
fn s_p3_06_6_engine_has_no_process() {
    let engine = files_under(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../authority/src"));
    assert!(engine.len() > 20);
    for (file, tokens) in &engine {
        for token in tokens.iter().filter(|t| t.kind == Kind::Ident) {
            let name = &*token.text;
            let reaches_out = [
                "process",
                "net",
                "Command",
                "unsafe",
                "extern",
                "windows_sys",
            ];
            assert!(!reaches_out.contains(&name), "{file}: {name}");
        }
    }
    let fake = ["adapters/command_fake.rs: FakeCommandRunner"];
    assert_eq!(runners(&engine), fake);
    // No other file here can start a program: see `s_p3_08_10_reads_no_other_file`.
    assert_eq!(runners(&source_files()), ["gh_runner.rs: GhRunner"]);
}

/// The one file that starts a program asks the list first, in every build, and has one place
/// where it does so.
#[test]
fn s_p3_06_6_the_list_is_asked_before_the_start() {
    let files = source_files();
    let runner = files.iter().find(|(file, _)| file == "gh_runner.rs");
    let (_, tokens) = runner.unwrap();
    let body = (0..tokens.len())
        .find(|i| starts_with(&tokens[*i..], &["CommandRunner", "for", "GhRunner"]))
        .unwrap();
    let whole = tokenize(
        "CommandRunner for GhRunner {
            fn run(
                &self,
                program: &str,
                args: &[&str],
                credential: Option<&Secret>,
            ) -> Result<CommandOutput, PortError> {
                if !is_allowed(program, args) {
                    return Err(rejected(\"\"));
                }
                start(self, args, credential)
            }
        }",
    );
    for (is, expected) in tokens[body..].iter().zip(&whole) {
        let is_text = expected.kind == Kind::Literal;
        let is_same = is.kind == expected.kind && (is_text || is.text == expected.text);
        assert!(is_same, "line {}: {}", is.line, is.text);
    }
    let once: [&[&str]; 9] = [
        &[
            "use",
            "eluslot_authority",
            ":",
            ":",
            "adapters",
            ":",
            ":",
            "github",
            ":",
            ":",
            "cmd",
            ":",
            ":",
            "is_allowed",
            ";",
        ],
        &["use", "on_windows", ":", ":", "start", ";"],
        // The program is the one that the runner was made with.
        &[
            "Command", ":", ":", "new", "(", "&", "runner", ".", "program", ")",
        ],
        &["Command", ":", ":"],
        &["command", ".", "spawn", "("],
        &["Started", ":", ":", "new", "("],
        // Not before it is in the job.
        &[
            "creation_flags",
            "(",
            "CREATE_SUSPENDED",
            "|",
            "CREATE_NO_WINDOW",
            ")",
        ],
        &["creation_flags"],
        &["env_clear", "(", ")"],
    ];
    for expected in once {
        assert_eq!(count(tokens, expected), 1, "{expected:?}");
    }
    // One for each kind of system, and the one call.
    assert_eq!(count(tokens, &["start", "("]), 3);
    assert_eq!(count(tokens, &["fn", "start", "("]), 2);
    assert_eq!(count(tokens, &["is_allowed"]), 2);
    // Other ways to start one, or to give it what this process has.
    for other in ["output", "status", "raw_arg", "exec"] {
        assert_eq!(count(tokens, &[".", other, "("]), 0, "{other}");
    }
    for other in [
        "env_remove",
        "vars",
        "vars_os",
        "var",
        "var_os",
        "transmute",
        "asm",
    ] {
        assert_eq!(count(tokens, &[other]), 0, "{other}");
    }
}
