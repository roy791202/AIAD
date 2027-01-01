//! M01-S3 wizard command-bridge RED contract. The bridge wraps the S2
//! project-definition DOMAIN as a step-wise lifecycle (begin → apply → prepare
//! → commit). This test drives the end-to-end bridge and asserts the commit
//! persists the project + `.sgenaxis/` definition.
//!
//! SKELETON: `wizard_commit` is not yet implemented and returns the
//! `NotImplemented` sentinel, so the end-to-end success assertion fails here
//! (valid RED). begin/apply/prepare/cancel are in-flight scaffolding only.
//!
//! The bridge commit binds through the S2 domain (bind_definition), which
//! rejects a non-absolute project root; the fixtures use Win32 roots
//! ("C:/owned-fixture-parent/..."), so on Linux the end-to-end commit fails
//! with a path mismatch. Gate the whole file to Windows (as with
//! phase1_project_definition.rs); Windows CI (rust-windows) keeps covering it.
#![cfg(windows)]

use eluslot_host::project_definition::DefinitionAuthorityContext;
use eluslot_host::project_definition::DefinitionLocation;
use eluslot_host::project_preferences::PreferenceChoice;
use eluslot_host::project_wizard::*;
use eluslot_ports::{
    CommitError, CommitReceipt, FileCommitPort, FileSystemPort, FileWriteLease, PortError,
    RandomPort,
};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const PARENT: &str = "C:/owned-fixture-parent";
const NAME: &str = "Project-A";
const ROOT: &str = "C:/owned-fixture-parent/Project-A";
const PATH: &str = "C:/owned-fixture-parent/Project-A/.sgenaxis/project-definition.json";

// ── Minimal in-memory Port rig (FileSystemPort + FileCommitPort) ─────────────

#[derive(Debug, Clone, PartialEq, Eq)]
enum Node {
    Dir,
    File(Vec<u8>),
}

#[derive(Clone, Default)]
struct Rig(Arc<Mutex<BTreeMap<String, Node>>>);

impl Rig {
    fn tree(&self) -> BTreeMap<String, Node> {
        self.0.lock().unwrap().clone()
    }
}

/// Same digest form the HOST codec verifies receipts against.
fn digest(b: &[u8]) -> String {
    format!("sha256:{}", eluslot_spec::packet::source_sha256(b))
}

impl FileSystemPort for Rig {
    fn exists(&self, p: &str) -> Result<bool, PortError> {
        Ok(self.0.lock().unwrap().contains_key(p))
    }
    fn is_file(&self, p: &str) -> Result<bool, PortError> {
        Ok(matches!(self.0.lock().unwrap().get(p), Some(Node::File(_))))
    }
    fn read(&self, p: &str) -> Result<Vec<u8>, PortError> {
        match self.0.lock().unwrap().get(p) {
            Some(Node::File(b)) => Ok(b.clone()),
            _ => Err(PortError::NotFound(p.into())),
        }
    }
    fn read_to_string(&self, p: &str) -> Result<String, PortError> {
        String::from_utf8(self.read(p)?).map_err(|e| PortError::Other(e.to_string()))
    }
    fn write_atomic(&self, p: &str, _: &[u8]) -> Result<(), PortError> {
        Err(PortError::Other(format!("forbidden HOST write: {p}")))
    }
    fn create_dir_all(&self, p: &str) -> Result<(), PortError> {
        Err(PortError::Other(format!("forbidden recursive create: {p}")))
    }
    fn remove_file(&self, p: &str) -> Result<(), PortError> {
        Err(PortError::Other(format!("forbidden delete: {p}")))
    }
}

impl FileCommitPort for Rig {
    fn create_directory_exclusive(&self, parent: &str, name: &str) -> Result<String, CommitError> {
        let p = format!("{}/{name}", parent.trim_end_matches(['/', '\\']));
        let mut tree = self.0.lock().unwrap();
        if tree.contains_key(&p) {
            return Err(CommitError::AlreadyExists { path: p });
        }
        tree.insert(p.clone(), Node::Dir);
        Ok(p)
    }
    fn acquire_write(&self, p: &str) -> Result<Box<dyn FileWriteLease>, CommitError> {
        Ok(Box::new(Lease {
            rig: self.clone(),
            path: p.into(),
        }))
    }
}

struct Lease {
    rig: Rig,
    path: String,
}

impl FileWriteLease for Lease {
    fn read_current(&self) -> Result<Option<Vec<u8>>, CommitError> {
        Ok(match self.rig.0.lock().unwrap().get(&self.path) {
            Some(Node::File(b)) => Some(b.clone()),
            _ => None,
        })
    }
    fn replace_checked(
        &mut self,
        expected: Option<&str>,
        bytes: &[u8],
    ) -> Result<CommitReceipt, CommitError> {
        let mut tree = self.rig.0.lock().unwrap();
        let old = match tree.get(&self.path) {
            Some(Node::File(b)) => Some(digest(b)),
            _ => None,
        };
        if old.as_deref() != expected {
            return Err(CommitError::Conflict {
                expected: expected.map(String::from),
                observed: old,
            });
        }
        tree.insert(self.path.clone(), Node::File(bytes.to_vec()));
        Ok(CommitReceipt {
            target_path: self.path.clone(),
            previous_digest: old,
            committed_digest: digest(bytes),
            transaction_id: "0123456789abcdef0123456789abcdef".into(),
        })
    }
}

/// The bytes a test asks for. There is no such source outside of tests.
struct Fixed([u8; 16]);

impl RandomPort for Fixed {
    fn random_bytes(&self) -> Result<[u8; 16], PortError> {
        Ok(self.0)
    }
}

/// An operating system without random numbers.
struct NoRandom;

impl RandomPort for NoRandom {
    fn random_bytes(&self) -> Result<[u8; 16], PortError> {
        Err(PortError::Other("no random numbers".into()))
    }
}

// ── Fixtures ─────────────────────────────────────────────────────────────────

fn snapshot() -> OwnerWindowSnapshot {
    OwnerWindowSnapshot {
        owner_window: "main".into(),
        selection_id: "selection-A".into(),
        session_id: "session-A".into(),
    }
}

fn authority() -> DefinitionAuthorityContext {
    snapshot_definition_authority(&snapshot()).expect("fixture owner snapshot is authorized")
}

fn new_location() -> DefinitionLocation {
    DefinitionLocation::NewProject {
        canonical_parent: PARENT.into(),
        single_name: NAME.into(),
    }
}

const STEPS: [WizardStepDto; 6] = [
    WizardStepDto::Basics,
    WizardStepDto::Delivery,
    WizardStepDto::Topology,
    WizardStepDto::Requirements,
    WizardStepDto::TechnologyUi,
    WizardStepDto::Preview,
];

// ── RED: end-to-end bridge persists the definition ───────────────────────────

#[test]
fn wizard_bridge_new_project_commit_persists_definition() {
    let rig = Rig::default();
    let mut store = WizardSessionStore::new();

    // begin → opaque token + initial Basics view.
    let begin = wizard_begin(
        &Fixed([7; 16]),
        &mut store,
        authority(),
        new_location(),
        NAME,
        "先保存需求草稿",
    )
    .expect("wizard_begin should open an in-flight draft and return a token");
    assert_eq!(begin.step, WizardStepDto::Basics);
    assert_eq!(begin.view.name, NAME);
    let token = WizardToken::from_raw(&begin.token);
    assert_eq!(store.len(), 1);

    // apply each of the six steps (Basics patch carries name/purpose).
    for step in STEPS {
        let patch = if step == WizardStepDto::Basics {
            WizardDraftPatch {
                name: Some(NAME.into()),
                purpose: Some("先保存需求草稿".into()),
                ..Default::default()
            }
        } else {
            WizardDraftPatch::default()
        };
        let applied = wizard_apply_step(&mut store, &token, step, patch)
            .expect("wizard_apply_step should validate/apply one step");
        assert!(applied.validation.ok, "step {step:?} validation: {applied:?}");
    }

    // prepare preferences (skip plan).
    let plan = wizard_prepare_preferences(&mut store, &token, PreferenceChoice::Skip)
        .expect("wizard_prepare_preferences should wrap the domain preparer");
    assert_eq!(plan.kind, PreferencePlanKind::Skip);

    // commit: GREEN must bind + save, writing root + .sgenaxis/ definition.
    let receipt = wizard_commit(&rig, &rig, &mut store, &token)
        .expect("end-to-end wizard commit should persist the project definition (RED)");

    // Desired GREEN postconditions (unreached while commit returns the sentinel).
    assert_eq!(receipt.project_root, ROOT);
    assert_eq!(receipt.relative_path, ".sgenaxis/project-definition.json");
    assert!(
        matches!(rig.tree().get(ROOT), Some(Node::Dir)),
        "project root created"
    );
    assert!(
        matches!(rig.tree().get(PATH), Some(Node::File(_))),
        "definition persisted under .sgenaxis/"
    );
    assert_eq!(store.len(), 0, "token cleared after commit");
}

// ── Guard: the opaque token is single-use and cleared on commit ──────────────

#[test]
fn wizard_commit_clears_token_and_rejects_reuse() {
    let rig = Rig::default();
    let mut store = WizardSessionStore::new();
    let begin = wizard_begin(
        &Fixed([7; 16]),
        &mut store,
        authority(),
        new_location(),
        NAME,
        "p",
    )
    .expect("begin");
    let token = WizardToken::from_raw(&begin.token);
    for step in STEPS {
        wizard_apply_step(&mut store, &token, step, WizardDraftPatch::default()).expect("apply");
    }
    wizard_prepare_preferences(&mut store, &token, PreferenceChoice::Skip).expect("prepare");

    wizard_commit(&rig, &rig, &mut store, &token).expect("commit should persist the definition");
    assert_eq!(store.len(), 0, "token cleared on commit");

    // A reused token no longer maps to a live session.
    let err = wizard_commit(&rig, &rig, &mut store, &token)
        .expect_err("a reused (single-use) token must be rejected");
    assert!(
        matches!(err, WizardBridgeError::UnknownToken),
        "reused token must be UnknownToken, got {err:?}"
    );
}

// ── invalid step input is rejected (validation.ok == false) ──────────────────

#[test]
fn wizard_apply_step_rejects_invalid_name() {
    let mut store = WizardSessionStore::new();
    let begin = wizard_begin(
        &Fixed([7; 16]),
        &mut store,
        authority(),
        new_location(),
        NAME,
        "p",
    )
    .expect("begin");
    let token = WizardToken::from_raw(&begin.token);
    // "CON" is a reserved device name → validate_definition rejects it.
    let applied = wizard_apply_step(
        &mut store,
        &token,
        WizardStepDto::Basics,
        WizardDraftPatch {
            name: Some("CON".into()),
            ..Default::default()
        },
    )
    .expect("apply returns Ok with the validation verdict");
    assert!(!applied.validation.ok, "invalid name must not validate");
    assert_eq!(applied.validation.invalid_field.as_deref(), Some("name"));
}

// ── full per-step data round-trips through commit ────────────────────────────

#[test]
fn wizard_full_fields_commit_persists_delivery_and_topology() {
    let rig = Rig::default();
    let mut store = WizardSessionStore::new();
    let begin = wizard_begin(
        &Fixed([7; 16]),
        &mut store,
        authority(),
        new_location(),
        NAME,
        "先保存需求草稿",
    )
    .expect("begin");
    let token = WizardToken::from_raw(&begin.token);

    wizard_apply_step(
        &mut store,
        &token,
        WizardStepDto::Basics,
        WizardDraftPatch {
            name: Some(NAME.into()),
            purpose: Some("桌面工具".into()),
            ..Default::default()
        },
    )
    .expect("basics");
    let delivery = wizard_apply_step(
        &mut store,
        &token,
        WizardStepDto::Delivery,
        WizardDraftPatch {
            delivery_form: Some("desktop".into()),
            delivery_platform: Some("windows".into()),
            delivery_language: Some("rust".into()),
            delivery_framework: Some("tauri".into()),
            delivery_has_ui: Some(Some(true)),
            ..Default::default()
        },
    )
    .expect("delivery");
    assert!(delivery.validation.ok);
    assert_eq!(delivery.view.delivery_count, 1);
    wizard_apply_step(
        &mut store,
        &token,
        WizardStepDto::Topology,
        WizardDraftPatch {
            topology: Some("single-crate".into()),
            ..Default::default()
        },
    )
    .expect("topology");
    wizard_apply_step(
        &mut store,
        &token,
        WizardStepDto::Requirements,
        WizardDraftPatch {
            requirement_intent: Some("建立專案骨架".into()),
            requirement_acceptance: Some("骨架存在\n可編譯".into()),
            ..Default::default()
        },
    )
    .expect("requirements");
    wizard_apply_step(
        &mut store,
        &token,
        WizardStepDto::TechnologyUi,
        WizardDraftPatch {
            delivery_host_version: Some("2".into()),
            delivery_toolchain: Some("cargo, rustc".into()),
            ..Default::default()
        },
    )
    .expect("technology-ui");
    let preview = wizard_apply_step(
        &mut store,
        &token,
        WizardStepDto::Preview,
        WizardDraftPatch::default(),
    )
    .expect("preview");
    assert_eq!(preview.view.topology.as_deref(), Some("single-crate"));
    assert_eq!(preview.view.requirement_count, 1);

    wizard_prepare_preferences(&mut store, &token, PreferenceChoice::Skip).expect("prepare");
    let receipt =
        wizard_commit(&rig, &rig, &mut store, &token).expect("commit persists full definition");
    assert_eq!(receipt.project_root, ROOT);

    // Decode the on-disk bytes: delivery target + topology survived the codec.
    let bytes = match rig.tree().get(PATH).expect("definition written") {
        Node::File(b) => b.clone(),
        _ => panic!("definition is not a file"),
    };
    let def = eluslot_host::project_definition::decode_definition(&bytes)
        .expect("written definition decodes");
    assert_eq!(def.draft.delivery_targets.len(), 1);
    assert_eq!(def.draft.requirements.len(), 1);
    assert!(matches!(
        def.draft.topology,
        eluslot_work::project_definition::FieldState::Confirmed(ref v) if v == "single-crate"
    ));
}

// ── cancel drops in-flight state ─────────────────────────────────────────────

#[test]
fn wizard_cancel_drops_in_flight_session() {
    let mut store = WizardSessionStore::new();
    let begin = wizard_begin(
        &Fixed([7; 16]),
        &mut store,
        authority(),
        new_location(),
        NAME,
        "p",
    )
    .expect("begin");
    let token = WizardToken::from_raw(&begin.token);
    assert_eq!(store.len(), 1);
    wizard_cancel(&mut store, &token).expect("cancel");
    assert_eq!(store.len(), 0);
    assert!(matches!(
        wizard_cancel(&mut store, &token),
        Err(WizardBridgeError::UnknownToken)
    ));
}

// ── PD-P1-M01-WIZARD-UUID-01: identity of a new project ──────────────────────

/// Creates a project and returns the identity in its definition file.
fn created_identity(store: &mut WizardSessionStore, random: &dyn RandomPort) -> String {
    let rig = Rig::default();
    let begin = wizard_begin(random, store, authority(), new_location(), NAME, "p").expect("begin");
    let token = WizardToken::from_raw(&begin.token);
    wizard_commit(&rig, &rig, store, &token).expect("commit");
    let definition: serde_json::Value =
        serde_json::from_slice(&rig.read(PATH).expect("definition")).expect("json");
    definition["projectUuid"]
        .as_str()
        .expect("projectUuid")
        .to_owned()
}

#[test]
fn new_project_identity_is_a_v4_uuid_of_the_random_bytes() {
    let counting = std::array::from_fn(|i| i as u8 * 0x11);
    for (bytes, expected) in [
        // Only the version and the variant are not random.
        ([0x00; 16], "00000000-0000-4000-8000-000000000000"),
        ([0xff; 16], "ffffffff-ffff-4fff-bfff-ffffffffffff"),
        (counting, "00112233-4455-4677-8899-aabbccddeeff"),
    ] {
        // Whatever was created before has no influence.
        let mut store = WizardSessionStore::new();
        for _ in 0..2 {
            assert_eq!(created_identity(&mut store, &Fixed(bytes)), expected);
        }
    }
}

#[test]
fn new_project_needs_random_numbers() {
    let mut store = WizardSessionStore::new();
    let begin = wizard_begin(
        &NoRandom,
        &mut store,
        authority(),
        new_location(),
        NAME,
        "p",
    );
    let error = begin.expect_err("no identity may be made up");
    assert!(
        matches!(error, WizardBridgeError::IdentityUnavailable { .. }),
        "{error:?}"
    );
    let shown = error.to_string();
    assert!(shown.starts_with("IDENTITY_UNAVAILABLE: "), "{shown}");
    assert!(shown.contains("no random numbers"), "{shown}");
    assert!(store.is_empty(), "no session is left to commit");
}

/// The Owner decided that projects keep the identity they have, even one that was counted.
#[test]
fn existing_project_keeps_its_identity() {
    let rig = Rig::default();
    let mut store = WizardSessionStore::new();
    let begin = wizard_begin(
        &Fixed([0; 16]),
        &mut store,
        authority(),
        new_location(),
        NAME,
        "p",
    );
    let token = WizardToken::from_raw(begin.expect("begin").token);
    wizard_commit(&rig, &rig, &mut store, &token).expect("commit");
    let before = rig.tree();

    let existing = DefinitionLocation::ExistingProject {
        canonical_root: ROOT.into(),
    };
    for location in [existing, new_location()] {
        let random = Fixed([9; 16]);
        let begin = wizard_begin(&random, &mut store, authority(), location, NAME, "p");
        let token = WizardToken::from_raw(begin.expect("begin").token);
        let error = wizard_commit(&rig, &rig, &mut store, &token).expect_err("is there already");
        assert!(
            matches!(error, WizardBridgeError::Commit { .. }),
            "{error:?}"
        );
        assert_eq!(rig.tree(), before);
    }
}

// ── PD-P1-M01-WIZARD-RENAME-01: the folder of a new project has its name ─────

fn begin_at(store: &mut WizardSessionStore, location: DefinitionLocation) -> WizardToken {
    let begin = wizard_begin(&Fixed([7; 16]), store, authority(), location, NAME, "p");
    WizardToken::from_raw(begin.expect("begin").token)
}

/// Goes through the six steps with `name` in the first one and returns the last answer.
fn walk(store: &mut WizardSessionStore, token: &WizardToken, name: &str) -> WizardStepView {
    let mut last = None;
    for step in STEPS {
        let patch = WizardDraftPatch {
            name: (step == WizardStepDto::Basics).then(|| name.to_owned()),
            ..Default::default()
        };
        last = Some(wizard_apply_step(store, token, step, patch).expect("apply"));
    }
    last.unwrap()
}

/// Where the confirm page says that the project will be, as the UI receives it.
fn location_preview(view: &WizardDraftView) -> String {
    let view = serde_json::to_value(view).expect("json");
    view["locationPreview"].as_str().unwrap_or("").to_owned()
}

fn saved_name(rig: &Rig, root: &str) -> String {
    let file = format!("{root}/.sgenaxis/project-definition.json");
    let bytes = rig.read(&file).expect("definition");
    let definition: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
    definition["name"].as_str().expect("name").to_owned()
}

fn folders(rig: &Rig) -> Vec<String> {
    let tree = rig.tree().into_iter();
    tree.filter(|(path, node)| *node == Node::Dir && !path.ends_with("/.sgenaxis"))
        .map(|(path, _)| path)
        .collect()
}

#[test]
fn renamed_project_gets_a_folder_of_the_last_name() {
    let longest = "長".repeat(120);
    let same = [NAME];
    let once = [NAME, "Project-B"];
    let many = [NAME, "Project-B", "專案 C.v2", NAME, "Project-D"];
    let there_and_back = [NAME, "Project-B", NAME];
    let spaces = ["  Project-B  "];
    let long = [longest.as_str()];
    let cases: [&[&str]; 6] = [&same, &once, &many, &there_and_back, &spaces, &long];
    for names in cases {
        let rig = Rig::default();
        let mut store = WizardSessionStore::new();
        let token = begin_at(&mut store, new_location());
        let mut root = String::new();
        for name in names {
            let answer = walk(&mut store, &token, name);
            assert!(answer.validation.ok, "{answer:?}");
            root = format!("{PARENT}/{}", name.trim());
            assert_eq!(answer.view.name, name.trim());
            assert_eq!(location_preview(&answer.view), root);
        }
        let receipt = wizard_commit(&rig, &rig, &mut store, &token).expect("commit");
        assert_eq!(receipt.project_root, root);
        assert_eq!(folders(&rig), [root.as_str()], "no other folder was made");
        assert_eq!(saved_name(&rig, &root), names.last().unwrap().trim());
    }
}

#[test]
fn begin_already_shows_where_the_project_will_be() {
    let mut store = WizardSessionStore::new();
    let begin = wizard_begin(
        &Fixed([7; 16]),
        &mut store,
        authority(),
        new_location(),
        NAME,
        "p",
    );
    assert_eq!(location_preview(&begin.expect("begin").view), ROOT);
}

#[test]
fn unusable_name_creates_nothing_and_can_be_corrected() {
    let too_long = "x".repeat(121);
    for bad in [
        "", "   ", ".", "..", "a/b", r"a\b", "../x", "C:x", "a*b", "a?", "a\"b", "<a>", "a|b",
        "a\tb", "end.", "NUL", "com1.txt", &too_long,
    ] {
        let rig = Rig::default();
        let mut store = WizardSessionStore::new();
        let token = begin_at(&mut store, new_location());
        walk(&mut store, &token, "Project-B");
        let answer = walk(&mut store, &token, bad);
        assert!(!answer.validation.ok, "{bad:?}");
        assert_eq!(answer.validation.invalid_field.as_deref(), Some("name"));
        let shown = location_preview(&answer.view);
        assert!(!shown.contains("Project-B"), "{bad:?}: {shown}");
        wizard_commit(&rig, &rig, &mut store, &token).expect_err(bad);
        assert!(rig.tree().is_empty(), "{bad:?}: {:?}", rig.tree());

        walk(&mut store, &token, "Project-C");
        let receipt = wizard_commit(&rig, &rig, &mut store, &token).expect("commit");
        assert_eq!(receipt.project_root, format!("{PARENT}/Project-C"));
        assert_eq!(saved_name(&rig, &receipt.project_root), "Project-C");
    }
}

/// REQ-08: a folder that is there is never written to; changing the name is a way out.
#[test]
fn taken_folder_is_left_alone_and_a_new_name_helps() {
    let rig = Rig::default();
    let taken = format!("{PARENT}/Project-B");
    let mut there = rig.0.lock().unwrap();
    there.insert(taken.clone(), Node::Dir);
    there.insert(format!("{taken}/notes.txt"), Node::File(b"mine".to_vec()));
    drop(there);
    let before = rig.tree();

    let mut store = WizardSessionStore::new();
    let token = begin_at(&mut store, new_location());
    walk(&mut store, &token, "Project-B");
    let error = wizard_commit(&rig, &rig, &mut store, &token).expect_err("taken");
    assert!(error.to_string().contains("ExistingTarget"), "{error}");
    assert_eq!(rig.tree(), before);

    walk(&mut store, &token, "Project-C");
    let receipt = wizard_commit(&rig, &rig, &mut store, &token).expect("commit");
    assert_eq!(receipt.project_root, format!("{PARENT}/Project-C"));
    assert_eq!(folders(&rig), [taken.clone(), receipt.project_root]);
    for (path, node) in before {
        assert_eq!(rig.tree().get(&path), Some(&node), "{path}");
    }
}

#[test]
fn a_new_name_never_moves_an_existing_project() {
    let mut store = WizardSessionStore::new();
    let existing = DefinitionLocation::ExistingProject {
        canonical_root: ROOT.into(),
    };
    let token = begin_at(&mut store, existing);
    let answer = walk(&mut store, &token, "Project-B");
    assert_eq!(answer.view.name, "Project-B");
    assert_eq!(location_preview(&answer.view), ROOT);
}
