//! PD-P1-M01-WIZARD-RECOVER-01: a wizard that cannot finish says why, takes back what it
//! created itself and nothing else, and can be used again. On the real file system.
#![cfg(windows)]

use eluslot_adapters::{StdCreationCleanup, StdFileCommit, StdFileSystem};
use eluslot_host::project_definition::DefinitionLocation;
use eluslot_host::project_preferences::PreferenceChoice;
use eluslot_host::project_wizard::*;
use eluslot_host::project_wizard_recovery::*;
use eluslot_ports::{
    CommitError, CommitReceipt, CommitStage, CreatedDirectory, CreatedFile, CreationCleanupPort,
    FileCommitPort, FileWriteLease, KeptItem, PortError, RandomPort,
};
use std::collections::BTreeMap;
use std::fs;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Barrier, Mutex};

const NAME: &str = "Demo";
const DEFINITION: &str = "Demo/.sgenaxis/project-definition.json";

struct Folder(PathBuf);

impl Folder {
    /// A folder for projects, with something of the user next to them.
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("eluslot-wizard-recover-{}-{n}", std::process::id());
        let path = std::env::temp_dir().canonicalize().unwrap().join(name);
        fs::create_dir(&path).unwrap();
        fs::write(path.join("neighbour.txt"), "mine").unwrap();
        Folder(path)
    }
    /// As the folder dialog gives it: no verbatim prefix.
    fn path(&self) -> String {
        let path = self.0.to_str().unwrap();
        path.trim_start_matches(r"\\?\").to_owned()
    }
    /// Everything below, links not followed; `None` is a folder or a link.
    fn tree(&self) -> BTreeMap<String, Option<Vec<u8>>> {
        let mut found = BTreeMap::new();
        let mut open = vec![self.0.clone()];
        while let Some(folder) = open.pop() {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                let kind = fs::symlink_metadata(&path).unwrap().file_type();
                let name = path.strip_prefix(&self.0).unwrap().to_str().unwrap();
                let bytes = kind.is_file().then(|| fs::read(&path).unwrap());
                found.insert(name.replace('\\', "/"), bytes);
                if kind.is_dir() && !kind.is_symlink() {
                    open.push(path);
                }
            }
        }
        found
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Asked at every step; an answer is the error of that step.
type Fault = Arc<dyn Fn(&str) -> Option<CommitError> + Send + Sync>;

/// The product's file system, interrupted.
struct Faulty(Fault);

struct FaultyLease(Box<dyn FileWriteLease>, Fault, String);

fn at(fault: &Fault, step: &str, path: &str) -> Result<(), CommitError> {
    let name = Path::new(path).file_name().unwrap().to_str().unwrap();
    fault(&format!("{step} {name}")).map_or(Ok(()), Err)
}

impl FileCommitPort for Faulty {
    fn create_directory_exclusive(&self, parent: &str, name: &str) -> Result<String, CommitError> {
        at(&self.0, "create", name)?;
        StdFileCommit::new().create_directory_exclusive(parent, name)
    }
    fn acquire_write(&self, path: &str) -> Result<Box<dyn FileWriteLease>, CommitError> {
        at(&self.0, "acquire", path)?;
        let lease = StdFileCommit::new().acquire_write(path)?;
        let lease = FaultyLease(lease, self.0.clone(), path.to_owned());
        Ok(Box::new(lease))
    }
}

impl FileWriteLease for FaultyLease {
    fn read_current(&self) -> Result<Option<Vec<u8>>, CommitError> {
        at(&self.1, "read", &self.2)?;
        self.0.read_current()
    }
    fn replace_checked(
        &mut self,
        expected: Option<&str>,
        bytes: &[u8],
    ) -> Result<CommitReceipt, CommitError> {
        at(&self.1, "write", &self.2)?;
        let receipt = self.0.replace_checked(expected, bytes)?;
        at(&self.1, "written", &self.2)?;
        Ok(receipt)
    }
}

fn storage(reason: &str) -> CommitError {
    CommitError::Storage {
        stage: CommitStage::Publish,
        path: "somewhere".into(),
        reason: reason.into(),
    }
}

/// Does `before` and then fails at `step`, the first time only.
fn once(step: &str, error: CommitError, before: impl Fn() + Send + Sync + 'static) -> Faulty {
    let left = Mutex::new(Some(error));
    let step = step.to_owned();
    Faulty(Arc::new(move |now| {
        let error = (now == step).then(|| left.lock().unwrap().take())??;
        before();
        Some(error)
    }))
}

struct Fixed(u8);

impl RandomPort for Fixed {
    fn random_bytes(&self) -> Result<[u8; 16], PortError> {
        Ok([self.0; 16])
    }
}

struct Wizard {
    store: WizardSessionStore,
    token: WizardToken,
}

impl Wizard {
    /// Everything filled in, with preferences so that every file gets written.
    fn ready(parent: &str, name: &str) -> Self {
        let mut store = WizardSessionStore::new();
        let snapshot = OwnerWindowSnapshot {
            owner_window: "main".into(),
            selection_id: "selection".into(),
            session_id: "session".into(),
        };
        let authority = snapshot_definition_authority(&snapshot).unwrap();
        let location = DefinitionLocation::NewProject {
            canonical_parent: parent.into(),
            single_name: name.into(),
        };
        let begin = wizard_begin(&Fixed(7), &mut store, authority, location, name, "p").unwrap();
        let token = WizardToken::from_raw(begin.token);
        let choice = PreferenceChoice::Preset("conservative");
        wizard_prepare_preferences(&mut store, &token, choice).unwrap();
        Wizard { store, token }
    }
    fn name(&mut self, name: &str) -> WizardValidationDto {
        let patch = WizardDraftPatch {
            name: Some(name.into()),
            ..Default::default()
        };
        let step = WizardStepDto::Basics;
        let answer = wizard_apply_step(&mut self.store, &self.token, step, patch);
        answer.unwrap().validation
    }
    fn create(
        &mut self,
        commit: &dyn FileCommitPort,
    ) -> Result<WizardCommitReceipt, WizardFailure> {
        self.create_with(commit, &StdCreationCleanup)
    }
    fn create_with(
        &mut self,
        commit: &dyn FileCommitPort,
        cleanup: &dyn CreationCleanupPort,
    ) -> Result<WizardCommitReceipt, WizardFailure> {
        let Wizard { store, token } = self;
        commit_or_clean_up(&StdFileSystem, commit, cleanup, store, token)
    }
}

/// Chinese, and nothing of how the program calls things.
fn assert_plain(message: &str) {
    assert!(message.contains('。'), "{message}");
    for internal in [
        "{",
        "}",
        "Some(",
        "None",
        "Target",
        "Error",
        "Storage",
        "Partial",
        "INVALID",
        "COMMIT",
        "UNKNOWN",
        "os error",
        "sha256",
        r"\\?\",
        "somewhere",
        "field",
    ] {
        assert!(!message.contains(internal), "{internal}: {message}");
    }
}

const STEPS: [&str; 10] = [
    "create Demo",
    "create .sgenaxis",
    "acquire project-definition.json",
    "read project-definition.json",
    "write project-definition.json",
    "written project-definition.json",
    "acquire preferences.json",
    "write preferences.json",
    "written preferences.json",
    "none",
];

#[test]
fn every_interrupted_step_is_taken_back_and_can_be_repeated() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    for step in STEPS {
        let folder = Folder::new();
        let before = folder.tree();
        let mut wizard = Wizard::ready(&folder.path(), NAME);
        if step != "none" {
            let faulty = once(step, storage("injected"), || ());
            let failure = wizard.create(&faulty).expect_err(step);
            assert_eq!(folder.tree(), before, "{step}");
            assert_eq!(failure.code, WizardFailureCode::Failed, "{step}");
            assert_plain(&failure.message);
            assert!(
                failure.message.contains("再按一次「建立專案」"),
                "{failure:?}"
            );
        }
        let log = seen.clone();
        let watched = Faulty(Arc::new(move |step| {
            log.lock().unwrap().push(step.to_owned());
            None
        }));
        let receipt = wizard.create(&watched).expect(step);
        assert_eq!(receipt.project_root, format!(r"{}\{NAME}", folder.path()));
        assert!(receipt.preferences_committed);
        assert!(folder.tree().contains_key(DEFINITION));
    }
    // The list above has every step that there is.
    let mut seen = seen.lock().unwrap().clone();
    seen.truncate(STEPS.len() - 1);
    assert_eq!(seen, STEPS[..STEPS.len() - 1]);
}

struct NoCleanup;

impl CreationCleanupPort for NoCleanup {
    fn directory_identity(&self, path: &str) -> Result<String, PortError> {
        StdCreationCleanup.directory_identity(path)
    }
    fn remove_created(&self, _: &[CreatedDirectory], _: &[CreatedFile]) -> Vec<KeptItem> {
        panic!("nothing may be removed");
    }
}

#[test]
fn a_finished_project_is_never_cleaned_up() {
    let folder = Folder::new();
    let mut wizard = Wizard::ready(&folder.path(), NAME);
    let made = wizard.create_with(&StdFileCommit::new(), &NoCleanup);
    made.expect("created");
    let before = folder.tree();
    // The answer got lost and the user asks again.
    let again = wizard.create_with(&StdFileCommit::new(), &NoCleanup);
    let failure = again.expect_err("used up");
    assert_eq!(failure.code, WizardFailureCode::SessionEnded);
    assert_plain(&failure.message);
    assert_eq!(folder.tree(), before);
}

#[test]
fn a_folder_that_was_there_is_not_touched() {
    let folder = Folder::new();
    for file in [false, true] {
        let taken = folder.0.join(NAME);
        if file {
            fs::remove_dir_all(&taken).unwrap();
            fs::write(&taken, "mine").unwrap();
        } else {
            fs::create_dir_all(taken.join(".sgenaxis")).unwrap();
            fs::write(folder.0.join(DEFINITION), "mine").unwrap();
        }
        let before = folder.tree();
        let mut wizard = Wizard::ready(&folder.path(), NAME);
        let failure = wizard
            .create_with(&StdFileCommit::new(), &NoCleanup)
            .expect_err("taken");
        assert_eq!(failure.code, WizardFailureCode::FolderTaken);
        // What the UI receives.
        let sent = serde_json::json!({ "code": "folder-taken", "message": failure.message });
        assert_eq!(serde_json::to_value(&failure).unwrap(), sent);
        assert_plain(&failure.message);
        for part in [
            format!(r"{}\{NAME}", folder.path()),
            "改名".into(),
            "另選位置".into(),
        ] {
            assert!(failure.message.contains(&part), "{part}: {failure:?}");
        }
        assert_eq!(folder.tree(), before);
    }
}

/// Runs into an error at the last file after `change`; returns what it says.
fn left_over(folder: &Folder, change: impl Fn(&Path) + Send + Sync + 'static) -> WizardFailure {
    let root = folder.0.clone();
    let faulty = once("acquire preferences.json", storage("injected"), move || {
        change(&root)
    });
    let mut wizard = Wizard::ready(&folder.path(), NAME);
    let failure = wizard.create(&faulty).expect_err("interrupted");
    assert_eq!(folder.tree()["neighbour.txt"], Some(b"mine".to_vec()));
    assert_eq!(failure.code, WizardFailureCode::LeftOver, "{failure:?}");
    assert_plain(&failure.message);
    // The folder is taken now, so only another name or place helps.
    assert!(
        !failure.message.contains("再按一次「建立專案」"),
        "{failure:?}"
    );
    assert!(failure.message.contains("另選位置"), "{failure:?}");
    failure
}

#[test]
fn files_of_the_user_stay_and_are_named() {
    let folder = Folder::new();
    let failure = left_over(&folder, |root| {
        fs::write(root.join("Demo/notes.txt"), "mine").unwrap();
        fs::create_dir(root.join("Demo/pictures")).unwrap();
        fs::write(root.join("Demo/pictures/cat.png"), "cat").unwrap();
        fs::write(root.join("Demo/.sgenaxis/own.json"), "own").unwrap();
    });
    let names: Vec<_> = folder.tree().into_keys().collect();
    let expected = [
        "Demo",
        "Demo/.sgenaxis",
        "Demo/.sgenaxis/own.json",
        "Demo/notes.txt",
        "Demo/pictures",
        "Demo/pictures/cat.png",
        "neighbour.txt",
    ];
    assert_eq!(names, expected);
    assert_eq!(folder.tree()["Demo/notes.txt"], Some(b"mine".to_vec()));
    for name in [
        r"Demo\notes.txt",
        r"Demo\pictures",
        r"Demo\.sgenaxis\own.json",
    ] {
        assert!(failure.message.contains(name), "{name}: {failure:?}");
    }
    assert!(!failure.message.contains("project-definition.json"));
}

#[test]
fn a_file_that_was_changed_or_linked_since_stays() {
    for link in [false, true] {
        let folder = Folder::new();
        let failure = left_over(&folder, move |root| {
            let definition = root.join(DEFINITION);
            if link {
                fs::hard_link(definition, root.join("second.json")).unwrap();
            } else {
                fs::write(definition, "edited").unwrap();
            }
        });
        let there = folder.tree()[DEFINITION].clone().unwrap();
        assert_eq!(there == b"edited", !link);
        assert!(failure.message.contains(r"\project-definition.json"));
    }
}

#[test]
fn a_link_is_neither_followed_nor_removed() {
    let folder = Folder::new();
    let failure = left_over(&folder, |root| {
        let elsewhere = root.join("elsewhere");
        fs::rename(root.join("Demo/.sgenaxis"), &elsewhere).unwrap();
        let junction = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J", r"Demo\.sgenaxis", "elsewhere"])
            .current_dir(root.to_str().unwrap().trim_start_matches(r"\\?\"))
            .output()
            .unwrap();
        assert!(junction.status.success(), "{junction:?}");
    });
    let tree = folder.tree();
    assert!(tree.contains_key("elsewhere/project-definition.json"));
    let link = fs::symlink_metadata(folder.0.join("Demo/.sgenaxis")).unwrap();
    assert!(link.file_type().is_symlink(), "the link is still there");
    assert!(failure.message.contains(r"Demo\.sgenaxis"), "{failure:?}");
}

#[test]
fn another_folder_of_the_same_name_stays() {
    let folder = Folder::new();
    let failure = left_over(&folder, |root| {
        fs::remove_dir_all(root.join(NAME)).unwrap();
        fs::create_dir(root.join(NAME)).unwrap();
    });
    assert!(folder.tree().contains_key(NAME), "{failure:?}");
}

#[test]
fn a_cleanup_that_fails_says_what_is_left_and_why() {
    let folder = Folder::new();
    let held = Arc::new(Mutex::new(None));
    let hold = held.clone();
    let failure = left_over(&folder, move |root| {
        // Like a virus scanner: reads, and does not let anyone delete meanwhile.
        let mut open = fs::OpenOptions::new();
        let open = open.read(true).share_mode(1).open(root.join(DEFINITION));
        *hold.lock().unwrap() = Some(open.unwrap());
    });
    assert!(folder.tree().contains_key(DEFINITION));
    assert!(failure.message.contains(r"\project-definition.json"));
    assert!(failure.message.contains("其他程式"), "{failure:?}");
    drop(held.lock().unwrap().take());
}

/// R-M01-17: what the disk holds is unknown, so nothing is removed.
#[test]
fn an_uncertain_write_is_left_for_the_user() {
    let folder = Folder::new();
    let error = CommitError::RecoveryRequired {
        target_path: "somewhere".into(),
        journal_path: "somewhere".into(),
        old_version_path: None,
        new_version_path: None,
        reason: "injected".into(),
    };
    let mut wizard = Wizard::ready(&folder.path(), NAME);
    let faulty = once("written project-definition.json", error, || ());
    let failure = wizard
        .create_with(&faulty, &NoCleanup)
        .expect_err("uncertain");
    assert_eq!(failure.code, WizardFailureCode::LeftOver);
    assert_plain(&failure.message);
    let root = format!(r"{}\{NAME}", folder.path());
    assert!(failure.message.contains(&root), "{failure:?}");
    assert!(folder.tree().contains_key(DEFINITION));
}

#[test]
fn two_wizards_at_once_do_not_disturb_each_other() {
    for _ in 0..20 {
        let folder = Folder::new();
        let start = Arc::new(Barrier::new(3));
        let run = |name: &'static str, step: &'static str| {
            let (parent, start) = (folder.path(), start.clone());
            std::thread::spawn(move || {
                let mut wizard = Wizard::ready(&parent, name);
                let faulty = once(step, storage("injected"), || ());
                start.wait();
                wizard.create(&faulty)
            })
        };
        let same = [run(NAME, "none"), run(NAME, "none")];
        let other = run("Other", "acquire preferences.json");
        let same = same.map(|t| t.join().unwrap());
        assert_eq!(same.iter().filter(|r| r.is_ok()).count(), 1, "{same:?}");
        let loser = same.iter().find_map(|r| r.as_ref().err()).unwrap();
        assert_eq!(loser.code, WizardFailureCode::FolderTaken);
        let failure = other.join().unwrap().expect_err("interrupted");
        assert_eq!(failure.code, WizardFailureCode::Failed);
        let tree = folder.tree();
        assert!(tree.contains_key(DEFINITION));
        assert!(tree.contains_key("Demo/.sgenaxis/preferences.json"));
        assert!(!tree.contains_key("Other"));
    }
}

#[test]
fn the_reason_is_in_plain_words() {
    let busy = CommitError::Busy {
        path: "somewhere".into(),
    };
    let place = CommitError::InvalidPath {
        reason: "reparse paths are not accepted".into(),
    };
    for (error, words) in [
        (storage("存取被拒。 (os error 5)"), "權限"),
        (storage("x (os error 19)"), "唯讀"),
        (storage("x (os error 3)"), "找不到"),
        (storage("x (os error 112)"), "空間"),
        (storage("x (os error 206)"), "太長"),
        (storage("x (os error 32)"), "其他程式"),
        (storage("x (os error 1234)"), "1234"),
        (storage("injected"), "寫入"),
        (busy, "其他程式"),
        (place, "這個位置"),
    ] {
        for step in ["create Demo", "written project-definition.json"] {
            let folder = Folder::new();
            let before = folder.tree();
            let mut wizard = Wizard::ready(&folder.path(), NAME);
            let faulty = once(step, error.clone(), || ());
            let failure = wizard.create(&faulty).expect_err(words);
            assert_plain(&failure.message);
            assert!(failure.message.contains(words), "{words}: {failure:?}");
            assert_eq!(folder.tree(), before);
        }
    }
}

#[test]
fn a_parent_that_does_not_work_is_explained() {
    let folder = Folder::new();
    for parent in [
        format!(r"{}\missing", folder.path()),
        r"\\server\share".into(),
        "relative".into(),
    ] {
        let failure = Wizard::ready(&parent, NAME)
            .create(&StdFileCommit::new())
            .expect_err(&parent);
        assert_eq!(failure.code, WizardFailureCode::Failed);
        assert_plain(&failure.message);
        assert!(failure.message.contains("另選位置"), "{failure:?}");
    }
}

#[test]
fn an_unusable_name_is_explained_in_the_first_step() {
    let folder = Folder::new();
    let too_long = "長".repeat(121);
    for (name, words) in [
        ("", "空白"),
        ("  ", "空白"),
        (too_long.as_str(), "121"),
        ("a/b*c/", "/ *"),
        (r"a\b", r"\"),
        ("a\tb", "看不見"),
        ("a\u{feff}b", "看不見"),
        ("end.", "句點"),
        ("..", "句點"),
        ("CON", "「CON」"),
        ("com1.txt", "「com1.txt」"),
        ("CONIN$", "「CONIN$」"),
        ("conout$.x", "「conout$.x」"),
    ] {
        let mut wizard = Wizard::ready(&folder.path(), NAME);
        let validation = wizard.name(name);
        assert!(!validation.ok, "{name:?}");
        assert_eq!(validation.invalid_field.as_deref(), Some("name"));
        let shown = serde_json::to_value(&validation).unwrap();
        let message = shown["message"].as_str().unwrap_or("");
        assert_plain(message);
        assert!(message.contains(words), "{words}: {message}");
        // Asked to create all the same: the same words, and nothing is made.
        let failure = wizard.create(&StdFileCommit::new()).expect_err(name);
        assert_plain(&failure.message);
        assert!(failure.message.contains(words), "{words}: {failure:?}");
        assert_eq!(folder.tree().len(), 1, "{name:?}");
        assert!(wizard.name(NAME).ok);
    }
}

#[test]
fn every_error_of_the_bridge_is_in_plain_words() {
    let text = || "Internal { detail }".to_owned();
    for error in [
        WizardBridgeError::Unauthorized,
        WizardBridgeError::UnknownToken,
        WizardBridgeError::InvalidInput { field: text() },
        WizardBridgeError::Commit { message: text() },
        WizardBridgeError::IdentityUnavailable { message: text() },
        WizardBridgeError::NotImplemented { detail: text() },
    ] {
        let failure = explain(&error);
        assert_plain(&failure.message);
        assert!(!failure.message.contains("Internal"), "{failure:?}");
    }
}
