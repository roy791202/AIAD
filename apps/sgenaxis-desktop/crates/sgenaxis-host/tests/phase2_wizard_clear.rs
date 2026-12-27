//! PD-P1-M01-WIZARD-CLEAR-01: an answer that the user takes back is not in the project.
//! On the real file system, with patches as the UI sends them.
#![cfg(windows)]

use eluslot_adapters::{StdCreationCleanup, StdFileCommit, StdFileSystem};
use eluslot_host::project_definition::DefinitionLocation;
use eluslot_host::project_wizard::*;
use eluslot_host::project_wizard_recovery::{commit_or_clean_up, WizardFailure};
use eluslot_ports::{PortError, RandomPort};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

struct Fixed;

impl RandomPort for Fixed {
    fn random_bytes(&self) -> Result<[u8; 16], PortError> {
        Ok([7; 16])
    }
}

/// One wizard for the project `Demo` in a folder of its own.
struct Desk {
    folder: PathBuf,
    store: WizardSessionStore,
    token: WizardToken,
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

impl Desk {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("eluslot-wizard-clear-{}-{n}", std::process::id());
        let folder = std::env::temp_dir().canonicalize().unwrap().join(name);
        std::fs::create_dir(&folder).unwrap();
        let authority = snapshot_definition_authority(&OwnerWindowSnapshot {
            owner_window: "main".into(),
            selection_id: "selection".into(),
            session_id: "session".into(),
        })
        .unwrap();
        let parent = folder.to_str().unwrap().trim_start_matches(r"\\?\");
        let location = DefinitionLocation::NewProject {
            canonical_parent: parent.into(),
            single_name: "Demo".into(),
        };
        let mut store = WizardSessionStore::new();
        let begin = wizard_begin(&Fixed, &mut store, authority, location, "Demo", "").unwrap();
        Desk {
            folder,
            store,
            token: WizardToken::from_raw(begin.token),
        }
    }
    fn send(&mut self, step: &str, patch: Value) -> WizardStepView {
        let step = serde_json::from_value(json!(step)).unwrap();
        let patch = serde_json::from_value(patch).unwrap();
        wizard_apply_step(&mut self.store, &self.token, step, patch).unwrap()
    }
    fn commit(&mut self) -> Result<Value, WizardFailure> {
        commit_or_clean_up(
            &StdFileSystem,
            &StdFileCommit::new(),
            &StdCreationCleanup,
            &mut self.store,
            &self.token,
        )?;
        let file = self.folder.join("Demo/.sgenaxis/project-definition.json");
        Ok(serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap())
    }
    fn is_empty(&self) -> bool {
        std::fs::read_dir(&self.folder).unwrap().next().is_none()
    }
}

/// Step, field of the patch, a value, another value, what the UI sends once it is empty.
fn fields() -> Vec<(&'static str, &'static str, Value, Value, Value)> {
    let texts = [
        ("basics", "purpose"),
        ("delivery", "deliveryForm"),
        ("delivery", "deliveryPlatform"),
        ("delivery", "deliveryLanguage"),
        ("delivery", "deliveryFramework"),
        ("topology", "topology"),
        ("requirements", "requirementIntent"),
        ("technology-ui", "deliveryHost"),
        ("technology-ui", "deliveryHostVersion"),
        ("technology-ui", "deliveryToolchain"),
    ];
    let mut all: Vec<_> = texts
        .map(|(step, key)| (step, key, json!("old-value"), json!("new-value"), json!("")))
        .into();
    all.push((
        "delivery",
        "deliveryHasUi",
        json!(true),
        json!(false),
        Value::Null,
    ));
    all
}

/// The last step, as the UI would show it, and the project that is written.
fn result(desk: &mut Desk) -> (WizardDraftView, Value) {
    let view = desk.send("preview", json!({})).view;
    (
        WizardDraftView {
            location_preview: String::new(),
            ..view
        },
        desk.commit().unwrap(),
    )
}

/// A wizard in which only this patch was ever sent.
fn only(patch: Option<(&str, Value)>) -> (WizardDraftView, Value) {
    let mut desk = Desk::new();
    if let Some((step, patch)) = patch {
        desk.send(step, patch);
    }
    result(&mut desk)
}

#[test]
fn a_cleared_field_is_as_if_it_was_never_filled() {
    let untouched = only(None);
    for (step, key, old, _, cleared) in fields() {
        let mut desk = Desk::new();
        desk.send(step, json!({ key: old }));
        desk.send(step, json!({ key: cleared }));
        assert_eq!(result(&mut desk), untouched, "{key}");
    }
    for blank in ["", "  ", "\n\t"] {
        for (step, key, old, _, cleared) in fields() {
            if !cleared.is_null() {
                let mut desk = Desk::new();
                desk.send(step, json!({ key: old }));
                desk.send(step, json!({ key: blank }));
                assert_eq!(result(&mut desk), untouched, "{key} {blank:?}");
            }
        }
    }
}

#[test]
fn a_changed_or_refilled_field_has_its_last_value() {
    for (step, key, old, new, cleared) in fields() {
        let wanted = only(Some((step, json!({ key: new }))));
        assert!(wanted.1.to_string().contains(&new.to_string()), "{key}");
        for between in [None, Some(cleared)] {
            let mut desk = Desk::new();
            desk.send(step, json!({ key: old }));
            if let Some(cleared) = between {
                desk.send(step, json!({ key: cleared }));
            }
            desk.send(step, json!({ key: new }));
            assert_eq!(result(&mut desk), wanted, "{key}");
        }
    }
}

#[test]
fn clearing_one_field_leaves_the_others() {
    let every = fields();
    for (step, key, _, _, cleared) in &every {
        let mut desk = Desk::new();
        let mut wanted = Desk::new();
        for (step, key_of, value, _, _) in &every {
            desk.send(step, json!({ *key_of: value }));
            if key_of != key {
                wanted.send(step, json!({ *key_of: value }));
            }
        }
        desk.send(step, json!({ *key: cleared }));
        assert_eq!(result(&mut desk), result(&mut wanted), "{key}");
    }
}

#[test]
fn everything_cleared_leaves_nothing() {
    let mut desk = Desk::new();
    for (step, key, old, _, _) in fields() {
        desk.send(step, json!({ key: old }));
    }
    desk.send("requirements", json!({ "requirementAcceptance": "a\nb" }));
    for (step, key, _, _, cleared) in fields() {
        desk.send(step, json!({ key: cleared }));
    }
    desk.send("requirements", json!({ "requirementAcceptance": "" }));
    let (view, project) = result(&mut desk);
    assert_eq!((view.delivery_count, view.requirement_count), (0, 0));
    assert_eq!((view.purpose.as_str(), view.topology.as_ref()), ("", None));
    assert_eq!((view, project), only(None));
}

/// Nothing sent is nothing changed.
#[test]
fn a_field_that_is_not_sent_stays() {
    let mut desk = Desk::new();
    for (step, key, old, _, _) in fields() {
        desk.send(step, json!({ key: old }));
    }
    desk.send("requirements", json!({ "requirementAcceptance": "a\nb" }));
    let before = desk.send("preview", json!({})).view;
    for (step, ..) in fields() {
        desk.send(step, json!({}));
    }
    assert_eq!(desk.send("preview", json!({})).view, before);
    let project = desk.commit().unwrap();
    let requirement = &project["requirements"][0];
    assert_eq!(requirement["intent"], "old-value");
    assert_eq!(requirement["acceptance"], json!(["a", "b"]));
    assert_eq!(project["deliveryTargets"][0]["hasUi"], true);
}

#[test]
fn cleared_acceptance_leaves_the_requirement() {
    let both = json!({ "requirementIntent": "i", "requirementAcceptance": "a\nb" });
    let mut desk = Desk::new();
    desk.send("requirements", both.clone());
    let patch = json!({ "requirementIntent": "i", "requirementAcceptance": "" });
    assert!(desk.send("requirements", patch).validation.ok);
    let project = desk.commit().unwrap();
    assert_eq!(project["requirements"][0]["intent"], "i");
    assert_eq!(project["requirements"][0]["acceptance"], json!([]));

    // Both at once: the whole requirement is gone.
    let mut desk = Desk::new();
    desk.send("requirements", both);
    let patch = json!({ "requirementIntent": "", "requirementAcceptance": "" });
    let answer = desk.send("requirements", patch);
    assert!(answer.validation.ok);
    assert_eq!(answer.view.requirement_count, 0);
    assert_eq!(desk.commit().unwrap()["requirements"], json!([]));
}

#[test]
fn acceptance_without_intent_is_never_dropped_silently() {
    for before in [None, Some("old")] {
        for intent in ["", "  "] {
            let mut desk = Desk::new();
            if let Some(intent) = before {
                desk.send("requirements", json!({ "requirementIntent": intent }));
            }
            let patch = json!({ "requirementIntent": intent, "requirementAcceptance": "a" });
            let answer = desk.send("requirements", patch).validation;
            assert!(!answer.ok);
            assert_eq!(answer.invalid_field.as_deref(), Some("requirementIntent"));
            let message = answer.message.unwrap();
            assert!(message.contains("驗收標準") && message.contains("需求意圖"));

            // Other steps can still be corrected, but there is no project without an answer.
            assert!(desk.send("basics", json!({ "name": "Demo" })).validation.ok);
            assert!(!desk.send("preview", json!({})).validation.ok);
            let failure = desk.commit().unwrap_err();
            assert!(failure.message.starts_with(&message), "{failure:?}");
            assert!(desk.is_empty());

            let patch = json!({ "requirementIntent": "i", "requirementAcceptance": "a" });
            assert!(desk.send("requirements", patch).validation.ok);
            let project = desk.commit().unwrap();
            assert_eq!(project["requirements"][0]["intent"], "i");
            assert_eq!(project["requirements"][0]["acceptance"], json!(["a"]));
        }
    }
}
