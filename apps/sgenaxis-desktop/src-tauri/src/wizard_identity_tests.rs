//! PD-P1-M01-WIZARD-UUID-01: projects made by the assembled product, in this process and
//! in others, on the real file system.

use crate::commands::{AppState, HostState};
use crate::os_random::OsRandom;
use crate::wizard_calls::{self, Caller, WizardApplyStepArgs, WizardBeginArgs, WizardTokenArgs};
use eluslot_host::project_wizard::{WizardCommitReceipt, WizardDraftPatch, WizardStepDto};
use eluslot_host::project_wizard_recovery::WizardFailure;
use eluslot_ports::RandomPort;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Where the process started by the test puts its projects.
const PARENT: &str = "ELUSLOT_TEST_WIZARD_PARENT";
const EACH: usize = 4;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let folder = format!("eluslot-wizard-uuid-{}-{name}", std::process::id());
        let path = std::env::temp_dir().join(folder);
        std::fs::create_dir(&path).unwrap();
        Folder(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `path` as the folder dialog gives it: no short names, no verbatim prefix.
fn canonical(path: &Path) -> String {
    let path = path.canonicalize().unwrap();
    let path = path.to_str().unwrap();
    path.trim_start_matches(r"\\?\").to_owned()
}

/// The product and its main window.
struct Product {
    app: AppState,
    state: HostState,
    window: Caller,
}

impl Product {
    fn new() -> Self {
        Product {
            app: AppState::new(),
            state: HostState::boot().unwrap(),
            window: Caller {
                label: "main".into(),
                scheme: "http".into(),
                host: "tauri.localhost".into(),
                port: None,
            },
        }
    }
    /// The token of a wizard for `name` in the folder that the user picks.
    fn begin(&self, parent: &str, name: &str) -> String {
        let selection = wizard_calls::offer_place(&self.window, &self.state, parent).unwrap();
        let args = WizardBeginArgs {
            location_kind: "new".into(),
            selection,
            name: name.into(),
            purpose: None,
        };
        let begin = wizard_calls::begin(&self.window, &self.app, &self.state, &args);
        begin.unwrap().token
    }
    fn commit(&self, token: &str) -> Result<WizardCommitReceipt, WizardFailure> {
        let args = WizardTokenArgs {
            token: token.into(),
        };
        wizard_calls::commit(&self.window, &self.state, &args)
    }
}

/// Makes projects in `parent` the way a freshly started app does.
fn create_projects(parent: &Path) {
    let parent = canonical(parent);
    let product = Product::new();
    for n in 0..EACH {
        let token = product.begin(&parent, &format!("Project-{n}"));
        product.commit(&token).unwrap();
    }
}

fn identities(parent: &Path) -> Vec<String> {
    let read = |n| {
        let file = format!("Project-{n}/.sgenaxis/project-definition.json");
        let text = std::fs::read(parent.join(file)).unwrap();
        let definition: serde_json::Value = serde_json::from_slice(&text).unwrap();
        definition["projectUuid"].as_str().unwrap().to_owned()
    };
    (0..EACH).map(read).collect()
}

fn assert_distinct_v4(identities: &[String]) {
    for identity in identities {
        let uuid = uuid::Uuid::parse_str(identity).unwrap();
        assert_eq!(uuid.to_string(), *identity);
        assert_eq!(uuid.get_version(), Some(uuid::Version::Random));
        assert_eq!(uuid.get_variant(), uuid::Variant::RFC4122);
    }
    let distinct: HashSet<_> = identities.iter().collect();
    assert_eq!(distinct.len(), identities.len(), "{identities:?}");
}

/// Does nothing unless the test below starts it.
#[test]
fn child_creates_projects() {
    if let Some(parent) = std::env::var_os(PARENT) {
        create_projects(Path::new(&parent));
    }
}

#[test]
fn new_projects_differ_between_starts_and_between_processes() {
    let folders = ["first", "second", "third"].map(Folder::new);
    let start = |folder: &Folder| {
        let mut child = Command::new(std::env::current_exe().unwrap());
        child
            .args(["--exact", "wizard_identity_tests::child_creates_projects"])
            .env(PARENT, &folder.0)
            .stdout(Stdio::null());
        child.spawn().unwrap()
    };
    // Two at the same time, then the app is started once more.
    let mut together = [start(&folders[0]), start(&folders[1])];
    for child in &mut together {
        assert!(child.wait().unwrap().success());
    }
    assert!(start(&folders[2]).wait().unwrap().success());
    let all: Vec<_> = folders.iter().flat_map(|f| identities(&f.0)).collect();
    assert_eq!(all.len(), 3 * EACH);
    assert_distinct_v4(&all);
}

#[test]
fn os_random_does_not_repeat() {
    let batch: HashSet<_> = (0..1000)
        .map(|_| OsRandom.random_bytes().unwrap())
        .collect();
    assert_eq!(batch.len(), 1000);
}

/// PD-P1-M01-WIZARD-RENAME-01: folder, answer and file have the last name; a folder that is
/// there already keeps its files.
#[test]
fn renamed_project_is_made_under_its_last_name() {
    let folder = Folder::new("rename");
    let taken = folder.0.join("Taken");
    std::fs::create_dir(&taken).unwrap();
    std::fs::write(taken.join("notes.txt"), "mine").unwrap();
    let parent = canonical(&folder.0);
    let product = Product::new();
    let token = product.begin(&parent, "First");
    let rename_and_commit = |name: &str| {
        let args = WizardApplyStepArgs {
            token: token.clone(),
            step: WizardStepDto::Basics,
            patch: WizardDraftPatch {
                name: Some(name.into()),
                ..Default::default()
            },
        };
        wizard_calls::apply_step(&product.window, &product.state, args).unwrap();
        product.commit(&token)
    };
    // Windows does not tell upper and lower case apart.
    for name in ["Taken", "TAKEN", "a/b", ""] {
        rename_and_commit(name).expect_err(name);
    }
    let receipt = rename_and_commit("最後 名稱").unwrap();
    assert_eq!(receipt.project_root, format!(r"{parent}\最後 名稱"));
    let mut names: Vec<_> = std::fs::read_dir(&folder.0)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["Taken", "最後 名稱"]);
    let file = folder.0.join("最後 名稱/.sgenaxis/project-definition.json");
    let definition: serde_json::Value =
        serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    assert_eq!(definition["name"], "最後 名稱");
    assert_eq!(std::fs::read_dir(&taken).unwrap().count(), 1);
    assert_eq!(std::fs::read(taken.join("notes.txt")).unwrap(), b"mine");
}

/// Every `.rs` file below `folder`.
fn sources(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|e| e == "rs") {
            found.push(path);
        }
    }
}

/// Fixed sources are for tests only: what is built into the product has one adapter.
#[test]
fn product_has_no_other_source_of_random_numbers() {
    let app = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut files = Vec::new();
    sources(&app.join("src-tauri/src"), &mut files);
    for member in std::fs::read_dir(app.join("crates")).unwrap() {
        sources(&member.unwrap().path().join("src"), &mut files);
    }
    let wanted = concat!("RandomPort", " for ");
    let mut adapters = Vec::new();
    // Whoever implements it under another name has to import it first.
    let mut mentions = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        let name = file.strip_prefix(app).unwrap().to_str().unwrap();
        if text.contains("RandomPort") && !name.ends_with("wizard_identity_tests.rs") {
            assert!(!text.contains("RandomPort as "), "{name}");
            mentions.push(name.replace('\\', "/"));
        }
        for _ in text.matches(wanted) {
            adapters.push(file.file_name().unwrap().to_str().unwrap().to_owned());
        }
    }
    assert_eq!(adapters, ["os_random.rs"]);
    mentions.sort();
    let known = [
        "crates/sgenaxis-host/src/project_wizard.rs",
        "crates/sgenaxis-ports/src/lib.rs",
        "crates/sgenaxis-ports/src/random.rs",
        "src-tauri/src/os_random.rs",
    ];
    assert_eq!(mentions, known);
}
