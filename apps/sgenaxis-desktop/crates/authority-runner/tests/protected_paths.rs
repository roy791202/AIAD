//! Which files no merge may change by itself, from the list in the policy file to the merge
//! command. Recorded answers only: nothing here connects anywhere or merges anything.
#[path = "../../authority/tests/support/mod.rs"]
mod support;

use eluslot_authority::adapters::certification_fake::FakeCertification;
use eluslot_authority::adapters::clock_fixed::FixedClock;
use eluslot_authority::adapters::command_fake::CommandAnswer;
use eluslot_authority::adapters::github::merge::GitHubMergeExecutor;
use eluslot_authority::adapters::github::status::{EvidenceSources, GitHubStatus};
use eluslot_authority::adapters::idempotency_mem::InMemoryIdempotencyStore;
use eluslot_authority::adapters::identity_mock::MockIdentity;
use eluslot_authority::adapters::registry_mem::InMemoryRegistry;
use eluslot_authority::adapters::seam::{CommandOutput, CommandRunner, Secret};
use eluslot_authority::adapters::secret_fake::FakeSecretSource;
use eluslot_authority::app::evaluate::{evaluate, EvaluatePorts};
use eluslot_authority::app::execute::{execute, ExecutePorts};
use eluslot_authority::core::contracts::*;
use eluslot_authority::ports::*;
use eluslot_authority_runner::local_stop::LocalStop;
use eluslot_authority_runner::policy::{RunningPolicy, RunningValues};
use eluslot_authority_runner::trusted_file::TrustedFile;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use support::{qualified_merge_snapshot, HEAD};

const BASE: &str = "3333333333333333333333333333333333333333";
const COMMIT: &str = "abcdefabcdefabcdefabcdefabcdefabcdefabcd";
const FILE: &str = "apps/sgenaxis-desktop/crates/authority/settings/merge_policy.json";
const ENGINE: &str = "apps/sgenaxis-desktop/crates/authority/src/lib.rs";
/// Only the list of the policy file protects it.
const RUNNER: &str = "apps/sgenaxis-desktop/crates/authority-runner/src/policy.rs";
const ORDINARY: &str = "apps/shop/src/lib.rs";

// --- The policy file ---------------------------------------------------------------------

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../..")
}

/// The file as it is delivered, but it lets `example/repo` through: then only the paths decide.
/// That takes identities too, which the delivered file leaves open.
fn delivered() -> Value {
    let text = fs::read_to_string(root().join(FILE)).unwrap();
    let mut file: Value = serde_json::from_str(&text).unwrap();
    file["repositories"] = json!([{
        "name": "example/repo", "mode": "on", "max_merges_per_day": 10,
        "evidence_sources": {
            "ci": [], "ci_confirmation": [], "security": [], "security_confirmation": [],
            "post_merge": [], "acceptance": [], "review": [],
        },
    }]);
    file["identities"]["owner"] = json!({ "name": "owner", "account_id": 300 });
    file["identities"]["engine"] = json!({ "name": "agent", "account_id": 400 });
    file
}

fn listing(entries: Value) -> Value {
    let mut file = delivered();
    file["protected_paths"] = entries;
    file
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

// --- The platform --------------------------------------------------------------------------

/// What a pull request does to one file.
#[derive(Clone, Copy, Debug)]
enum Change<'a> {
    Modify(&'a str),
    Add(&'a str),
    Remove(&'a str),
    Rename(&'a str, &'a str),
    Copy(&'a str, &'a str),
}

/// GitHub: the policy file on `main`, and a pull request to merge.
struct Site {
    /// The bytes on `main`; `None` if they cannot be read.
    policy: Option<Vec<u8>>,
    file: Value,
    before: Vec<Value>,
    after: Vec<Value>,
    asked: Mutex<Vec<String>>,
}

impl Site {
    fn new(policy: &Value, change: Change<'_>) -> Self {
        let blob = |path: &str, content: &str| json!({ "path": path, "mode": "100644", "type": "blob", "sha": content });
        let (old, new) = (blob("docs/kept", BASE), blob("docs/kept", BASE));
        let (mut before, mut after) = (vec![old], vec![new]);
        let (name, status, previous) = match change {
            Change::Modify(path) => {
                before.push(blob(path, BASE));
                after.push(blob(path, HEAD));
                (path, "modified", None)
            }
            Change::Add(path) => {
                after.push(blob(path, HEAD));
                (path, "added", None)
            }
            Change::Remove(path) => {
                before.push(blob(path, BASE));
                (path, "removed", None)
            }
            Change::Rename(from, to) => {
                before.push(blob(from, HEAD));
                after.push(blob(to, HEAD));
                (to, "renamed", Some(from))
            }
            Change::Copy(from, to) => {
                before.push(blob(from, HEAD));
                after.extend([blob(from, HEAD), blob(to, HEAD)]);
                (to, "copied", Some(from))
            }
        };
        let commit = if status == "removed" { BASE } else { HEAD };
        let mut file = json!({
            "filename": name, "status": status,
            "contents_url":
                format!("https://api.github.com/repos/example/repo/contents/{name}?ref={commit}"),
        });
        if let Some(previous) = previous {
            file["previous_filename"] = json!(previous);
        }
        Self {
            policy: Some(policy.to_string().into_bytes()),
            file,
            before,
            after,
            asked: Mutex::default(),
        }
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }

    fn merges(&self) -> usize {
        let asked = self.asked();
        asked.iter().filter(|a| a.starts_with("pr merge")).count()
    }

    fn answer(&self, path: &str) -> Option<Value> {
        if let Some(path) = path.strip_prefix("repos/roy791202/AIAD/") {
            if path == "git/ref/heads/main" {
                let object = json!({ "type": "commit", "sha": COMMIT });
                return Some(json!({ "ref": "refs/heads/main", "object": object }));
            }
            let bytes = self.policy.as_ref()?;
            return (path == format!("contents/{FILE}?ref={COMMIT}")).then(|| {
                json!({
                    "type": "file", "path": FILE, "encoding": "base64", "size": bytes.len(),
                    "content": base64(bytes),
                    "url": format!("https://api.github.com/repos/roy791202/AIAD/{path}"),
                })
            });
        }
        let tree = |commit: &str, entries: &[Value]| json!({ "sha": commit, "truncated": false, "tree": entries });
        let compared = format!("compare/{BASE}...{HEAD}");
        let path = path.strip_prefix("repos/example/repo/")?;
        match path {
            "pulls/7" => Some(json!({
                "number": 7, "state": "open", "draft": false, "merged": false,
                "mergeable": true, "mergeable_state": "clean", "changed_files": 1,
                "user": { "id": 100, "login": "builder", "type": "User" },
                "head": { "sha": HEAD },
                "base": {
                    "ref": "develop", "sha": BASE, "repo": { "full_name": "example/repo" },
                },
            })),
            "pulls/7/files?per_page=100&page=1" => Some(json!([self.file])),
            _ if path.starts_with(&compared) => Some(json!({
                "url": format!("https://api.github.com/repos/example/repo/{compared}"),
                "base_commit": { "sha": BASE }, "merge_base_commit": { "sha": BASE },
            })),
            _ if path.contains(BASE) => Some(tree(BASE, &self.before)),
            _ if path.contains(HEAD) => Some(tree(HEAD, &self.after)),
            _ => None,
        }
    }
}

impl CommandRunner for Site {
    fn run(&self, _: &str, args: &[&str], _: Option<&Secret>) -> CommandAnswer {
        let is_merge = args.starts_with(&["pr", "merge"]);
        let path = args[args.len() - 1];
        let asked = if is_merge {
            args.join(" ")
        } else {
            path.to_owned()
        };
        self.asked.lock().unwrap().push(asked);
        let answer = if is_merge {
            Some(json!(""))
        } else {
            self.answer(path)
        };
        let answer = answer.ok_or_else(|| PortError::Unavailable("nothing there".into()))?;
        Ok(CommandOutput {
            exit_code: Some(0),
            stdout: answer.to_string(),
            stderr: String::new(),
        })
    }
}

/// All evidence is in order, and the changed paths are what the real adapter makes of the
/// answers.
struct Platform<'a>(GitHubStatus<'a>);

impl PlatformStatusPort for Platform<'_> {
    fn status(&self, request: &AuthorityRequest) -> Result<PlatformStatus, PortError> {
        Ok(PlatformStatus {
            diff_paths: self.0.status(request)?.diff_paths,
            ..qualified_merge_snapshot().platform.unwrap()
        })
    }
}

/// The changed paths as they are given here, for what git itself would not write like that.
struct Spelled<'a>(&'a str);

impl PlatformStatusPort for Spelled<'_> {
    fn status(&self, _: &AuthorityRequest) -> Result<PlatformStatus, PortError> {
        Ok(PlatformStatus {
            diff_paths: Some(vec![ORDINARY.into(), self.0.into()]),
            ..qualified_merge_snapshot().platform.unwrap()
        })
    }
}

// --- With the engine --------------------------------------------------------------------------

struct Running;

impl RunningValues for Running {
    fn loop_fingerprint(&self) -> Result<String, PortError> {
        Ok(qualified_merge_snapshot().policy.unwrap().loop_fingerprint)
    }
    fn others_today(&self, _: &AuthorityRequest) -> Result<u64, PortError> {
        Ok(0)
    }
}

#[derive(Default)]
struct Audit(usize);

impl AuditStorePort for Audit {
    fn next_decision_id(&mut self) -> Result<String, PortError> {
        self.0 += 1;
        Ok(format!("decision-{}", self.0))
    }
    fn append(&mut self, _: &AuditEvent) -> Result<(), PortError> {
        Ok(())
    }
}

/// Where there is certainly no stop.
fn no_stop() -> LocalStop {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("protected_paths_no_stop");
    fs::create_dir_all(&folder).unwrap();
    LocalStop::new(folder.join("STOP"))
}

/// What is decided with a grant for just this policy, and then told to merge all the same.
fn judged(site: &Site, spelled: Option<&str>) -> Decision {
    let sample = qualified_merge_snapshot();
    let secrets = FakeSecretSource::with_secret("github_pat_FAKE_TEST");
    let policy = RunningPolicy::new(TrustedFile::new(site, &secrets), no_stop(), &Running);
    let mut grant = sample.grant.unwrap();
    if let Ok(status) = policy.policy(&sample.request) {
        grant.policy_digest = status.policy_digest;
    }
    let identity = || {
        MockIdentity::default()
            .with_issuer("owner")
            .with_approval("owner", "approval-1")
    };
    let mut registry = InMemoryRegistry::new(Arc::new(identity()));
    registry.register_verified(grant).unwrap();
    let (identity, clock) = (identity(), FixedClock::new(sample.now.unwrap()));
    let certification = FakeCertification::new(sample.certification.unwrap());
    let read = Platform(GitHubStatus::new(
        site,
        &secrets,
        EvidenceSources::default(),
    ));
    let spelled = spelled.map(Spelled);
    let platform: &dyn PlatformStatusPort = match &spelled {
        Some(spelled) => spelled,
        None => &read,
    };
    let (mut first, mut second) = (Audit::default(), Audit::default());
    let evidence = |audit| EvaluatePorts {
        registry: &registry,
        identity: &identity,
        certification: &certification,
        clock: &clock,
        policy: &policy,
        platform,
        audit,
    };
    let decision = evaluate(&mut evidence(&mut first), &sample.request);
    let told = Decision::Allowed(Rationale {
        reason: "says who".into(),
        evidence_refs: vec!["nothing".into()],
    });
    let mut ports = ExecutePorts {
        evidence: evidence(&mut second),
        idempotency: &mut InMemoryIdempotencyStore::default(),
        merge: &mut GitHubMergeExecutor::new(site, &secrets),
        publish: None,
    };
    let outcome = execute(&mut ports, &sample.request, &told);
    let is_allowed = matches!(decision, Decision::Allowed(_));
    assert_eq!(outcome.is_ok(), is_allowed, "{decision:?} {outcome:?}");
    decision
}

fn assert_merged(site: &Site, case: &str) {
    let decision = judged(site, None);
    let is_allowed = matches!(decision, Decision::Allowed(_));
    assert!(is_allowed, "{case}: {decision:?}");
    assert_eq!(site.merges(), 1, "{case}");
}

fn assert_denied(site: &Site, spelled: Option<&str>, why: &str, case: &str) {
    let decision = judged(site, spelled);
    let Decision::Denied(found) = &decision else {
        panic!("{case}: {decision:?}");
    };
    let is_why = found.reason.contains(why) || found.evidence_refs.iter().any(|r| r == why);
    assert!(is_why, "{case}: {found:?}");
    assert_eq!(site.merges(), 0, "{case}");
}

const PROTECTED: &str = "protected path";

// --- 03-9: the files ---------------------------------------------------------------------------

/// Every file below a folder of this repository, by its path from the root.
fn files_of(folder: &str) -> Vec<String> {
    let mut files = Vec::new();
    for entry in fs::read_dir(root().join(folder)).unwrap() {
        let entry = entry.unwrap();
        let path = format!("{folder}/{}", entry.file_name().to_str().unwrap());
        if entry.file_type().unwrap().is_dir() {
            files.extend(files_of(&path));
        } else {
            files.push(path);
        }
    }
    assert!(!files.is_empty(), "{folder}");
    files
}

/// The files as they are in this repository, so that moving one of them is noticed here.
#[test]
fn s_p3_03_9_every_rule_file_is_protected() {
    let mut files: Vec<String> = [
        // the policy, the registry and the engine, and what puts them together
        "apps/sgenaxis-desktop/crates/authority",
        "apps/sgenaxis-desktop/crates/authority-runner",
        // what the verifier checks with, and its list
        "apps/sgenaxis-desktop/crates/confirm-tool",
        // guard, CI and hooks
        ".github",
        ".githooks",
        ".ai-hooks",
        // rules for the AI agents
        ".agents",
        ".clinerules",
        ".windsurf",
    ]
    .into_iter()
    .flat_map(files_of)
    .collect();
    for rules in ["AGENTS.md", "CLAUDE.md", "GEMINI.md"] {
        assert!(root().join(rules).is_file(), "{rules}");
        files.push(rules.into());
    }
    for expected in [FILE, ENGINE, RUNNER] {
        assert!(files.iter().any(|file| file == expected), "{expected}");
    }
    let policy = delivered();
    for file in &files {
        let site = Site::new(&policy, Change::Modify(ORDINARY));
        assert_denied(&site, Some(file), PROTECTED, file);
    }
    // Files that are not there yet.
    for file in [
        "apps/sgenaxis-desktop/crates/authority/settings/authority_registry.json",
        "apps/sgenaxis-desktop/crates/authority/src/adapters/registry/mod.rs",
        "apps/sgenaxis-desktop/crates/authority-runner/src/main.rs",
        "apps/sgenaxis-desktop/crates/confirm-tool/src/new.rs",
        "CODEOWNERS",
        "docs/AGENTS.md",
    ] {
        let site = Site::new(&policy, Change::Add(file));
        assert_denied(&site, None, PROTECTED, file);
    }
}

/// The other side: the same policy lets the files of the product through, and the board
/// (D-P3-9).
#[test]
fn s_p3_03_9_product_files_and_the_board_are_not() {
    for path in [
        ORDINARY,
        "docs/board.json",
        "docs/guide.md",
        // Only begins like a protected one.
        "apps/sgenaxis-desktop/crates/authority-runner-notes.md",
        "apps/sgenaxis-desktop/crates/authorities/src/lib.rs",
    ] {
        for change in [
            Change::Modify(path),
            Change::Add(path),
            Change::Remove(path),
        ] {
            assert_merged(&Site::new(&delivered(), change), path);
        }
    }
    let moved = Change::Rename("docs/guide.md", ORDINARY);
    assert_merged(&Site::new(&delivered(), moved), "moved");
}

/// Either side of a rename is enough, and so is the source of a copy.
#[test]
fn s_p3_03_9_old_and_new_path_of_a_rename() {
    for path in [
        FILE,
        ENGINE,
        RUNNER,
        ".github/workflows/ci.yml",
        "AGENTS.md",
    ] {
        for change in [
            Change::Modify(path),
            Change::Add(path),
            Change::Remove(path),
            Change::Rename(path, ORDINARY),
            Change::Rename(ORDINARY, path),
            Change::Copy(path, ORDINARY),
            Change::Copy(ORDINARY, path),
        ] {
            let site = Site::new(&delivered(), change);
            assert_denied(&site, None, PROTECTED, &format!("{change:?}"));
        }
    }
}

/// However the path is written, in the change or in the list.
#[test]
fn s_p3_03_9_spelling_is_no_way_around() {
    let spellings = |path: &str| {
        [
            path.to_uppercase(),
            path.replace("apps", "Apps"),
            format!("./{path}"),
            path.replace('/', "/./"),
            path.replace('/', "//"),
            path.replace('/', "\\"),
            path.replacen('/', "\\", 1),
            format!("{path}/"),
            format!("{path}\\"),
            format!("{path}."),
            format!("{path} "),
            path.replace("crates", "crates."),
            format!("docs/../{path}"),
            path.replace("crates", "other/../crates"),
            format!("{path}::$DATA"),
            path.replace("settings", "SETTIN~1"),
            path.replace("crates", "cra\u{200b}tes"),
        ]
    };
    for path in [FILE, ENGINE, RUNNER] {
        for spelled in spellings(path) {
            let site = Site::new(&delivered(), Change::Modify(ORDINARY));
            assert_denied(&site, Some(&spelled), PROTECTED, &spelled);
        }
    }
    let folder = "apps/sgenaxis-desktop/crates/authority-runner";
    for entry in [
        folder.to_owned(),
        format!("{folder}/"),
        folder.to_uppercase(),
        folder.replace("crates", "crates."),
        "apps/sgenaxis-desktop/crates/authority-runner/src/policy.rs".to_owned(),
    ] {
        let site = Site::new(&listing(json!([entry])), Change::Modify(RUNNER));
        assert_denied(&site, None, PROTECTED, &entry);
    }
    // Not taken as they are: the whole file is invalid.
    for entry in [
        format!("./{folder}"),
        format!("/{folder}"),
        folder.replace('/', "\\"),
        folder.replace('/', "//"),
        format!("{folder}//"),
        format!("docs/../{folder}"),
        format!("{folder}/*"),
        format!(" {folder}"),
        ".".to_owned(),
        String::new(),
    ] {
        let site = Site::new(&listing(json!([entry])), Change::Modify(ORDINARY));
        assert_denied(&site, None, "missing:policy", &entry);
    }
}

/// One file for each entry that the list adds to those of the engine, without the one that is
/// tested everywhere else here.
const ADDED: [(&str, &str); 9] = [
    (
        "apps/sgenaxis-desktop/Cargo.toml",
        "apps/sgenaxis-desktop/Cargo.toml",
    ),
    (
        "apps/sgenaxis-desktop/Cargo.lock",
        "apps/sgenaxis-desktop/Cargo.lock",
    ),
    (
        "apps/sgenaxis-desktop/crates/Cargo.toml",
        "apps/sgenaxis-desktop/crates/Cargo.toml",
    ),
    (
        "apps/sgenaxis-desktop/crates/sgenaxis-adapters/examples/",
        "apps/sgenaxis-desktop/crates/sgenaxis-adapters/examples/more/probe.rs",
    ),
    (
        "apps/sgenaxis-desktop/src-tauri/build.rs",
        "apps/sgenaxis-desktop/src-tauri/build.rs",
    ),
    (
        "apps/sgenaxis-desktop/src-tauri/Cargo.toml",
        "apps/sgenaxis-desktop/src-tauri/Cargo.toml",
    ),
    (
        "apps/sgenaxis-desktop/src-tauri/Cargo.lock",
        "apps/sgenaxis-desktop/src-tauri/Cargo.lock",
    ),
    (
        "docs/product-plan/delegated-authority/",
        "docs/product-plan/delegated-authority/07-tasks.md",
    ),
    (
        "docs/product-plan/delegated-authority-p3/",
        "docs/product-plan/delegated-authority-p3/09-open-decisions.md",
    ),
];

/// D-P3-22. Each entry by itself: with it nothing gets through, and without it all of it does.
#[test]
fn s_p3_03_9_every_added_entry_protects() {
    for (entry, path) in ADDED {
        let mut others = delivered()["protected_paths"].clone();
        let listed = others.as_array_mut().unwrap();
        let before = listed.len();
        listed.retain(|other| other != entry);
        assert_eq!(listed.len(), before - 1, "{entry} is not in the list");
        for change in [
            Change::Add(path),
            Change::Modify(path),
            Change::Remove(path),
            Change::Rename(path, ORDINARY),
            Change::Rename(ORDINARY, path),
        ] {
            let site = Site::new(&delivered(), change);
            assert_denied(&site, None, PROTECTED, &format!("{change:?}"));
            let site = Site::new(&listing(others.clone()), change);
            assert_merged(&site, &format!("without {entry}: {change:?}"));
        }
    }
    // What is next to them is as free as before.
    for path in [
        "apps/sgenaxis-desktop/src-tauri/src/main.rs",
        "apps/sgenaxis-desktop/crates/sgenaxis-adapters/src/lib.rs",
        "apps/sgenaxis-desktop/crates/sgenaxis-adapters/Cargo.toml",
        "apps/sgenaxis-desktop/ui/app.js",
        "docs/product-plan/delegated-authority-notes.md",
        "docs/product-plan/README.md",
    ] {
        for change in [Change::Add(path), Change::Modify(path)] {
            assert_merged(&Site::new(&delivered(), change), path);
        }
    }
}

// --- 03-9: the list ----------------------------------------------------------------------------

/// The list decides about what only it names, and can take nothing from what the engine
/// protects by itself.
#[test]
fn s_p3_03_9_list_only_adds() {
    let other = listing(json!(["docs/other/"]));
    assert_merged(&Site::new(&other, Change::Modify(RUNNER)), "not listed");
    for path in [FILE, ENGINE, ".github/workflows/ci.yml", "AGENTS.md"] {
        let site = Site::new(&other, Change::Modify(path));
        assert_denied(&site, None, PROTECTED, path);
    }
    let site = Site::new(&other, Change::Modify("docs/other/x"));
    assert_denied(&site, None, PROTECTED, "listed");
}

/// The list comes from `main` of the repository of the engine. The version that the pull
/// request brings along is not even asked for.
#[test]
fn s_p3_03_9_list_of_the_trusted_commit_counts() {
    let expected = [
        "repos/roy791202/AIAD/git/ref/heads/main".to_owned(),
        format!("repos/roy791202/AIAD/contents/{FILE}?ref={COMMIT}"),
    ];
    for path in [FILE, RUNNER] {
        let site = Site::new(&delivered(), Change::Modify(path));
        assert_denied(&site, None, PROTECTED, path);
        let asked = site.asked();
        let of_policy = asked
            .iter()
            .filter(|a| a.contains("AIAD") || a.contains("contents/"));
        let of_policy: Vec<_> = of_policy.cloned().collect();
        // For the grant, to decide, and to merge: read anew each time.
        assert_eq!(of_policy, [&expected[..]; 3].concat(), "{path}");
    }
    // As soon as `main` lists more, more is protected.
    let mut entries = delivered()["protected_paths"].clone();
    assert_merged(&Site::new(&delivered(), Change::Modify(ORDINARY)), "before");
    entries.as_array_mut().unwrap().push(json!("apps/shop/"));
    let site = Site::new(&listing(entries), Change::Modify(ORDINARY));
    assert_denied(&site, None, PROTECTED, "after");
}

#[test]
fn s_p3_03_9_no_readable_list_denies() {
    let mut no_field = delivered();
    no_field.as_object_mut().unwrap().remove("protected_paths");
    let lists = [
        json!([]),
        json!(null),
        json!("apps/"),
        json!({ "0": "docs/x" }),
        json!([7]),
        json!([null]),
        json!([["docs/x"]]),
        json!([" "]),
        json!(["docs/x", ""]),
        json!(["docs/x", "docs/x"]),
    ];
    let files = lists.into_iter().map(listing).chain([no_field, json!([])]);
    for file in files {
        let site = Site::new(&file, Change::Modify(ORDINARY));
        assert_denied(&site, None, "missing:policy", &file.to_string());
    }
    let good = delivered().to_string().into_bytes();
    let cut = good[..good.len() - 1].to_vec();
    for policy in [None, Some(Vec::new()), Some(cut)] {
        let mut site = Site::new(&delivered(), Change::Modify(ORDINARY));
        site.policy = policy;
        assert_denied(&site, None, "missing:policy", "not readable");
    }
    // An entry that can be written in the file, but stands for no path: everything counts.
    let site = Site::new(&listing(json!(["docs/x~1"])), Change::Modify(ORDINARY));
    assert_denied(&site, None, PROTECTED, "unclear entry");
}
