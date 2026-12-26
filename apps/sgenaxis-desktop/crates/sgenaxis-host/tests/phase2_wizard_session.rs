//! PD-P1-M01-WIZARD-SESSION-01: consistency of wizard sessions and of the chosen place.
#![cfg(windows)]

use eluslot_adapters::{StdCreationCleanup, StdFileCommit, StdFileSystem};
use eluslot_host::project_definition::DefinitionLocation;
use eluslot_host::project_wizard::*;
use eluslot_host::project_wizard_recovery::*;
use eluslot_ports::{
    CommitError, CommitStage, FileCommitPort, FileWriteLease, PortError, RandomPort,
};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

/// Different bytes every time, like the operating system.
#[derive(Default)]
struct Numbers(AtomicU8);

impl RandomPort for Numbers {
    fn random_bytes(&self) -> Result<[u8; 16], PortError> {
        Ok([self.0.fetch_add(1, Ordering::Relaxed); 16])
    }
}

/// Fails from the call number `.0` on.
struct FailsAt(u8, AtomicU8);

impl RandomPort for FailsAt {
    fn random_bytes(&self) -> Result<[u8; 16], PortError> {
        if self.1.fetch_add(1, Ordering::Relaxed) >= self.0 {
            return Err(PortError::Other("no numbers".into()));
        }
        Ok([1; 16])
    }
}

struct Repeated;

impl RandomPort for Repeated {
    fn random_bytes(&self) -> Result<[u8; 16], PortError> {
        Ok([5; 16])
    }
}

#[derive(Clone, Default)]
struct Time(Arc<AtomicU64>);

impl Time {
    fn store(&self) -> WizardSessionStore {
        let time = self.0.clone();
        WizardSessionStore::with_clock(move || Duration::from_secs(time.load(Ordering::SeqCst)))
    }
    fn pass(&self, duration: Duration) {
        self.0.fetch_add(duration.as_secs(), Ordering::SeqCst);
    }
}

const SECOND: Duration = Duration::from_secs(1);

fn begin(
    random: &dyn RandomPort,
    store: &mut WizardSessionStore,
    window: &str,
    parent: &str,
    name: &str,
) -> Result<WizardToken, WizardBridgeError> {
    let snapshot = OwnerWindowSnapshot {
        owner_window: window.into(),
        selection_id: "selection".into(),
        session_id: "session".into(),
    };
    let authority = snapshot_definition_authority(&snapshot).unwrap();
    let location = DefinitionLocation::NewProject {
        canonical_parent: parent.into(),
        single_name: name.into(),
    };
    let begin = wizard_begin(random, store, authority, location, name, "")?;
    Ok(WizardToken::from_raw(begin.token))
}

fn is_unknown(result: Result<(), WizardBridgeError>) -> bool {
    matches!(result, Err(WizardBridgeError::UnknownToken))
}

fn is_unavailable(result: Result<String, WizardBridgeError>) -> bool {
    matches!(result, Err(WizardBridgeError::PlaceUnavailable))
}

#[test]
fn session_codes() {
    let mut store = WizardSessionStore::new();
    let mut seen = HashSet::new();
    for n in 0..4u8 {
        let random = Numbers(AtomicU8::new(n * 16));
        let token = begin(&random, &mut store, "main", "C:/x", "A").unwrap();
        // The identity and the code do not share their numbers.
        let bytes = format!("{:02x}", n * 16 + 1).repeat(16);
        assert!(token.as_str().contains(&bytes), "{token:?}");
        assert!(seen.insert(token.as_str().to_owned()));
    }
    // Even with a source that repeats itself, no session replaces another one.
    let first = begin(&Repeated, &mut store, "main", "C:/x", "A").unwrap();
    let second = begin(&Repeated, &mut store, "main", "C:/x", "B").unwrap();
    assert_ne!(first, second);
    assert_eq!(store.len(), 6);
    for made_up in ["", "wiz-0000000000000001", "wiz-", "1"] {
        assert!(is_unknown(
            store.admit(&WizardToken::from_raw(made_up), "main")
        ));
    }
}

#[test]
fn session_needs_numbers() {
    for calls in 0..2 {
        let mut store = WizardSessionStore::new();
        let random = FailsAt(calls, AtomicU8::new(0));
        let error = begin(&random, &mut store, "main", "C:/x", "A").unwrap_err();
        assert!(matches!(
            error,
            WizardBridgeError::IdentityUnavailable { .. }
        ));
        assert!(store.is_empty());
    }
    let mut store = WizardSessionStore::new();
    let offered = store.offer_place(&FailsAt(0, AtomicU8::new(0)), "main", "C:/x");
    assert!(offered.is_err());
}

#[test]
fn session_and_window() {
    let mut store = WizardSessionStore::new();
    let random = Numbers::default();
    let token = begin(&random, &mut store, "main", "C:/x", "A").unwrap();
    for window in ["other", "", "MAIN", "main "] {
        assert!(is_unknown(store.admit(&token, window)), "{window:?}");
    }
    store.admit(&token, "main").unwrap();
}

#[test]
fn session_place() {
    let mut store = WizardSessionStore::new();
    let random = Numbers::default();
    let first = store.offer_place(&random, "main", "C:/first").unwrap();
    let second = store.offer_place(&random, "main", "C:/second").unwrap();
    assert_ne!(first, second);
    assert!(!first.contains("first"));
    assert!(is_unavailable(store.take_place(&first, "other")));
    assert_eq!(store.take_place(&first, "main").unwrap(), "C:/first");
    assert!(is_unavailable(store.take_place(&first, "main")));
    let token = begin(&random, &mut store, "main", "C:/x", "A").unwrap();
    for unusable in ["", "C:/second", r"C:\second", "place-", token.as_str()] {
        assert!(is_unavailable(store.take_place(unusable, "main")));
    }
    assert!(is_unknown(
        store.admit(&WizardToken::from_raw(&*second), "main")
    ));
    assert_eq!(store.take_place(&second, "main").unwrap(), "C:/second");
}

#[test]
fn session_limits() {
    let time = Time::default();
    let mut store = time.store();
    let random = Numbers::default();
    let tokens: Vec<_> = (0..MAX_SESSIONS)
        .map(|_| begin(&random, &mut store, "main", "C:/x", "A").unwrap())
        .collect();
    let error = begin(&random, &mut store, "main", "C:/x", "A").unwrap_err();
    assert!(matches!(error, WizardBridgeError::TooManySessions));
    // Those that are open are not affected, and one that ends makes room.
    for token in &tokens {
        store.admit(token, "main").unwrap();
    }
    wizard_cancel(&mut store, &tokens[0]).unwrap();
    begin(&random, &mut store, "main", "C:/x", "A").unwrap();
    // So does time.
    time.pass(SESSION_IDLE);
    begin(&random, &mut store, "main", "C:/x", "A").unwrap();
    assert_eq!(store.len(), 1);

    let mut offer = |n: usize| {
        time.pass(SECOND);
        store.offer_place(&random, "main", &n.to_string()).unwrap()
    };
    let places: Vec<_> = (0..=MAX_PLACES).map(&mut offer).collect();
    assert!(is_unavailable(store.take_place(&places[0], "main")));
    for (n, code) in places.iter().enumerate().skip(1) {
        assert_eq!(store.take_place(code, "main").unwrap(), n.to_string());
    }
}

#[test]
fn session_time() {
    let time = Time::default();
    let mut store = time.store();
    let random = Numbers::default();
    let used = begin(&random, &mut store, "main", "C:/x", "A").unwrap();
    let idle = begin(&random, &mut store, "main", "C:/x", "B").unwrap();
    time.pass(SESSION_IDLE - SECOND);
    store.admit(&used, "main").unwrap();
    // Somebody else asking does not keep it alive.
    assert!(is_unknown(store.admit(&idle, "other")));
    time.pass(SECOND);
    store.admit(&used, "main").unwrap();
    assert!(is_unknown(store.admit(&idle, "main")));
    assert_eq!(store.len(), 1);

    let early = store.offer_place(&random, "main", "C:/x").unwrap();
    let late = store.offer_place(&random, "main", "C:/x").unwrap();
    time.pass(PLACE_VALID - SECOND);
    store.take_place(&early, "main").unwrap();
    time.pass(SECOND);
    assert!(is_unavailable(store.take_place(&late, "main")));
}

#[test]
fn session_release() {
    let mut store = WizardSessionStore::new();
    let random = Numbers::default();
    let main = begin(&random, &mut store, "main", "C:/x", "A").unwrap();
    let other = begin(&random, &mut store, "other", "C:/x", "A").unwrap();
    let place = store.offer_place(&random, "main", "C:/x").unwrap();
    let kept = store.offer_place(&random, "other", "C:/x").unwrap();
    store.release_window("main");
    assert!(is_unknown(store.admit(&main, "main")));
    assert!(is_unavailable(store.take_place(&place, "main")));
    store.admit(&other, "other").unwrap();
    store.take_place(&kept, "other").unwrap();
}

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("eluslot-wizard-session-{}-{n}", std::process::id());
        let path = std::env::temp_dir().canonicalize().unwrap().join(name);
        std::fs::create_dir(&path).unwrap();
        Folder(path)
    }
    fn path(&self) -> &str {
        self.0.to_str().unwrap().trim_start_matches(r"\\?\")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Stops before the definition is written until it is told how to go on.
struct Paused {
    reached: Mutex<mpsc::Sender<()>>,
    fail: Mutex<mpsc::Receiver<bool>>,
}

impl FileCommitPort for Paused {
    fn create_directory_exclusive(&self, parent: &str, name: &str) -> Result<String, CommitError> {
        StdFileCommit::new().create_directory_exclusive(parent, name)
    }
    fn acquire_write(&self, path: &str) -> Result<Box<dyn FileWriteLease>, CommitError> {
        self.reached.lock().unwrap().send(()).unwrap();
        if self.fail.lock().unwrap().recv().unwrap() {
            return Err(CommitError::Storage {
                stage: CommitStage::Publish,
                path: path.into(),
                reason: "injected".into(),
            });
        }
        StdFileCommit::new().acquire_write(path)
    }
}

#[test]
fn session_release_during_creation() {
    for fail in [false, true] {
        let folder = Folder::new();
        let time = Time::default();
        let store = Arc::new(Mutex::new(time.store()));
        let random = Numbers::default();
        let token = begin(
            &random,
            &mut store.lock().unwrap(),
            "main",
            folder.path(),
            "Demo",
        )
        .unwrap();
        let (reached, at_pause) = mpsc::channel();
        let (go_on, answer) = mpsc::channel();
        let creating = {
            let store = store.clone();
            std::thread::spawn(move || {
                let paused = Paused {
                    reached: Mutex::new(reached),
                    fail: Mutex::new(answer),
                };
                let mut store = store.lock().unwrap();
                store.admit(&token, "main").unwrap();
                let cleanup = StdCreationCleanup;
                commit_or_clean_up(&StdFileSystem, &paused, &cleanup, &mut store, &token)
            })
        };
        at_pause.recv().unwrap();
        // Everything that could end the session comes now.
        time.pass(SESSION_IDLE * 2);
        assert!(
            store.try_lock().is_err(),
            "a creation has the store to itself"
        );
        let releasing = {
            let store = store.clone();
            std::thread::spawn(move || store.lock().unwrap().release_window("main"))
        };
        go_on.send(fail).unwrap();
        let result = creating.join().unwrap();
        releasing.join().unwrap();
        assert!(store.lock().unwrap().is_empty());
        let file = Path::new("Demo/.sgenaxis/project-definition.json");
        assert_eq!(result.is_ok(), !fail);
        assert_eq!(folder.0.join(file).is_file(), !fail);
        assert_eq!(folder.0.join("Demo").exists(), !fail);
    }
}

#[test]
fn session_messages() {
    for error in [
        WizardBridgeError::UnknownToken,
        WizardBridgeError::PlaceUnavailable,
        WizardBridgeError::TooManySessions,
    ] {
        let message = explain(&error).message;
        assert!(message.contains("請"), "{message}");
        for internal in ["代碼", "視窗", "token", "code", "8", "main", "_"] {
            assert!(!message.contains(internal), "{internal}: {message}");
        }
    }
}
