//! Revoking a grant, and what is decided afterwards. A restart is a registry that is opened
//! anew; two processes are two of them that share nothing but the files. What the Owner
//! approved is handed in; how that is found out is tested in `github_identity.rs`.
mod support;

use eluslot_authority::adapters::certification_fake::FakeCertification;
use eluslot_authority::adapters::clock_fixed::FixedClock;
use eluslot_authority::adapters::idempotency_mem::InMemoryIdempotencyStore;
use eluslot_authority::adapters::identity_mock::MockIdentity;
use eluslot_authority::adapters::merge_fake::FakeMergeExecutor;
use eluslot_authority::adapters::platform_fake::FakePlatformStatus;
use eluslot_authority::adapters::policy_fake::FakePolicy;
use eluslot_authority::adapters::registry::revocation::{
    ApprovedFields, RefusedBecause, Revocation, RevocationRecord, Revocations,
};
use eluslot_authority::adapters::registry::FileRegistry;
use eluslot_authority::app::evaluate::{evaluate, EvaluatePorts};
use eluslot_authority::app::execute::{execute, ExecutePorts};
use eluslot_authority::app::reconcile::{reconcile, ReconcilePorts};
use eluslot_authority::core::contracts::*;
use eluslot_authority::ports::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Barrier, Mutex};
use support::qualified_merge_snapshot;

type Fields = Vec<(String, FieldValue)>;
type Answer = Result<Option<Fields>, PortError>;

/// The registry and the revocations.
#[derive(Clone)]
struct Files {
    grants: PathBuf,
    revocations: PathBuf,
}

/// Paths of their own under the target directory, with nothing there.
fn no_files(name: &str) -> Files {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("registry_revocation");
    fs::create_dir_all(&dir).unwrap();
    let file = |kind: &str| {
        let file = dir.join(format!("{name}_{kind}.jsonl"));
        if file.exists() {
            fs::remove_file(&file).unwrap();
        }
        file
    };
    Files {
        grants: file("grants"),
        revocations: file("revocations"),
    }
}

/// With `G1`, version 1, in force.
fn granted(name: &str) -> Files {
    let files = no_files(name);
    FileRegistry::create(&files.grants).unwrap();
    Revocations::create(&files.revocations).unwrap();
    let mut registry = open(&files, approving(&[]));
    registry.register_verified(grant("G1", 1)).unwrap();
    files
}

fn identity() -> MockIdentity {
    MockIdentity::default()
        .with_issuer("owner")
        .with_approval("owner", "approval-1")
}

/// The Owner approved these, each with its own reference.
fn approving(approved: &[Revocation]) -> Arc<ApprovedFields> {
    let approved = approved.to_vec();
    Arc::new(move |reference, _| {
        let of_reference = approved.iter().find(|r| r.approval_ref == reference);
        Ok(of_reference.map(fields_of))
    })
}

fn answering(answer: Answer) -> Arc<ApprovedFields> {
    Arc::new(move |_, _| answer.clone())
}

fn fields_of(revocation: &Revocation) -> Fields {
    let text = |text: &str| FieldValue::Text(text.to_owned());
    let version = FieldValue::Integer(revocation.version as i64);
    [
        ("grant_id", text(&revocation.grant_id)),
        ("version", version),
        ("reason", text(&revocation.reason)),
        ("revoked_at", text(&revocation.revoked_at)),
    ]
    .map(|(name, value)| (name.to_owned(), value))
    .into()
}

fn opened(files: &Files, approved: Arc<ApprovedFields>) -> Result<FileRegistry, PortError> {
    let revocations = Revocations::open(&files.revocations, approved)?;
    let names = ["example/repo".to_owned()];
    FileRegistry::open(&files.grants, Arc::new(identity()), names, revocations)
}

fn open(files: &Files, approved: Arc<ApprovedFields>) -> FileRegistry {
    opened(files, approved).unwrap()
}

fn request() -> AuthorityRequest {
    qualified_merge_snapshot().request
}

fn grant(grant_id: &str, version: u64) -> Grant {
    Grant {
        grant_id: grant_id.into(),
        version,
        ..qualified_merge_snapshot().grant.unwrap()
    }
}

fn revocation(version: u64) -> Revocation {
    Revocation {
        grant_id: "G1".into(),
        version,
        reason: "the \"key\" was lost \\ 遺失".into(),
        revoked_at: "2026-12-15T00:00:00Z".into(),
        approval_ref: format!("proof-{version}"),
    }
}

/// Revokes this version as the Owner.
fn revoke(files: &Files, version: u64) {
    let mut owner = open(files, approving(&[revocation(version)]));
    assert_eq!(owner.revoke_approved(&revocation(version)), Ok(()));
}

fn refused(version: Option<u64>, because: RefusedBecause) -> RevocationRecord {
    RevocationRecord::Refused {
        grant_id: Some("G1".into()),
        version,
        because,
    }
}

/// Keeps the events for a look at them.
#[derive(Default)]
struct Events(Vec<AuditEvent>);

impl AuditStorePort for Events {
    fn next_decision_id(&mut self) -> Result<String, PortError> {
        Ok(format!("decision-{}", self.0.len()))
    }
    fn append(&mut self, event: &AuditEvent) -> Result<(), PortError> {
        self.0.push(event.clone());
        Ok(())
    }
}

/// Everything but the grant is in order.
struct Evidence {
    identity: MockIdentity,
    certification: FakeCertification,
    clock: FixedClock,
    policy: FakePolicy,
    platform: FakePlatformStatus,
    audit: Events,
}

impl Evidence {
    /// The platform shows `remote`.
    fn with(remote: RemoteState) -> Self {
        let sample = qualified_merge_snapshot();
        let policy = FakePolicy::new("", "");
        policy.set_answer(Ok(sample.policy.unwrap()));
        Self {
            identity: identity(),
            certification: FakeCertification::new(sample.certification.unwrap()),
            clock: FixedClock::new(sample.now.unwrap()),
            policy,
            platform: FakePlatformStatus::new(PlatformStatus {
                remote,
                post_merge: GateState::Passed,
                ..sample.platform.unwrap()
            }),
            audit: Events::default(),
        }
    }

    fn ports<'a>(&'a mut self, registry: &'a dyn RegistryPort) -> EvaluatePorts<'a> {
        EvaluatePorts {
            registry,
            identity: &self.identity,
            certification: &self.certification,
            clock: &self.clock,
            policy: &self.policy,
            platform: &self.platform,
            audit: &mut self.audit,
        }
    }
}

fn decided(registry: &dyn RegistryPort) -> Decision {
    let mut evidence = Evidence::with(RemoteState::NotApplied);
    evaluate(&mut evidence.ports(registry), &request())
}

/// Settles what was sent, which the platform shows merged and checked.
fn settled(
    registry: &dyn RegistryPort,
    records: &mut InMemoryIdempotencyStore,
) -> Result<ExecutorOutcome, Refusal> {
    let mut evidence = Evidence::with(RemoteState::Applied {
        external_operation_id: "github-merge-1".into(),
        result_ref: "7".repeat(40),
        target: request().target,
    });
    let mut ports = ReconcilePorts {
        evidence: evidence.ports(registry),
        idempotency: records,
    };
    reconcile(&mut ports, &request())
}

fn is_allowed(registry: &dyn RegistryPort) -> bool {
    match decided(registry) {
        Decision::Allowed(_) => true,
        Decision::Denied(_) => false,
        other => panic!("{other:?}"),
    }
}

/// The text says nothing of what was asked for, of what is in the files or where they are.
fn assert_says_nothing(error: &PortError, why: &str) {
    let text = format!("{error} {error:?}").to_lowercase();
    for word in ["example", "agent", "proof-", "g1", "jsonl", "key", "遺失"] {
        assert!(!text.contains(word), "{why}: {text}");
    }
}

fn assert_rejected<T: std::fmt::Debug>(result: Result<T, PortError>, why: &str) {
    let Err(error @ PortError::Rejected(_)) = &result else {
        panic!("{why}: {result:?}");
    };
    assert_says_nothing(error, why);
}

fn assert_unavailable<T: std::fmt::Debug>(result: Result<T, PortError>, why: &str) {
    let Err(error @ PortError::Unavailable(_)) = &result else {
        panic!("{why}: {result:?}");
    };
    assert_says_nothing(error, why);
}

// --- S-P3-05-7 -----------------------------------------------------------------------------

/// No proof, one that cannot be looked at, or one for something else: the grant stays as it
/// is, and the attempt is on record, also after a restart.
#[test]
fn s_p3_05_7_unproven_revocation_refused() {
    let files = granted("unproven");
    let grants = fs::read(&files.grants).unwrap();
    let changed = |name: &str, value: Option<FieldValue>| {
        let mut fields = fields_of(&revocation(1));
        fields.retain(|(n, _)| n != name);
        fields.extend(value.map(|value| (name.to_owned(), value)));
        Ok(Some(fields))
    };
    let text = |text: &str| Some(FieldValue::Text(text.into()));
    let mut twice = fields_of(&revocation(1));
    twice.push(twice[0].clone());
    let unknown = Err(PortError::Unavailable("example secret".into()));
    let rejected = Err(PortError::Rejected("example secret".into()));
    let (not_approved, not_known) = (RefusedBecause::NotApproved, RefusedBecause::NotKnown);
    let cases: Vec<(&str, Answer, RefusedBecause)> = vec![
        ("none", Ok(None), not_approved),
        ("no answer", unknown, not_known),
        ("turned down", rejected, not_known),
        ("nothing", Ok(Some(vec![])), not_approved),
        (
            "another grant",
            changed("grant_id", text("G2")),
            not_approved,
        ),
        (
            "another case",
            changed("grant_id", text("g1")),
            not_approved,
        ),
        ("no grant", changed("grant_id", None), not_approved),
        (
            "another version",
            changed("version", Some(FieldValue::Integer(2))),
            not_approved,
        ),
        (
            "version as text",
            changed("version", text("1")),
            not_approved,
        ),
        ("no version", changed("version", None), not_approved),
        (
            "another reason",
            changed("reason", text("lost")),
            not_approved,
        ),
        ("no reason", changed("reason", None), not_approved),
        (
            "another time",
            changed("revoked_at", text("2026-12-15T00:00:01Z")),
            not_approved,
        ),
        ("no time", changed("revoked_at", None), not_approved),
        ("one field more", changed("note", text("x")), not_approved),
        ("a field twice", Ok(Some(twice)), not_approved),
    ];
    let mut expected = Vec::new();
    for (case, approved, because) in cases {
        let before = fs::read(&files.revocations).unwrap();
        let mut registry = open(&files, answering(approved));
        assert_rejected(registry.revoke_approved(&revocation(1)), case);
        expected.push(refused(Some(1), because));
        for registry in [&registry, &open(&files, approving(&[]))] {
            assert_eq!(registry.revocations().as_ref(), Ok(&expected), "{case}");
            assert_eq!(registry.grant(&request()), Ok(Some(grant("G1", 1))));
            assert!(is_allowed(registry), "{case}");
        }
        let after = fs::read(&files.revocations).unwrap();
        assert!(after.starts_with(&before) && after.len() > before.len());
    }
    assert_eq!(fs::read(&files.grants).unwrap(), grants);
    // What nobody vouches for is not repeated in the record. The ID of a line is left out: it
    // is random, so it may look like a part of the time.
    let text = fs::read_to_string(&files.revocations).unwrap();
    for line in text.lines().skip(1) {
        let value: serde_json::Value = serde_json::from_str(line).unwrap();
        let id = value["id"].as_str().unwrap();
        let is_random = id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit());
        assert!(is_random, "{id}");
        let rest = line.replacen(id, "", 1);
        for word in ["遺失", "proof-", "secret", "2026"] {
            assert!(!rest.contains(word), "{word}: {line}");
        }
    }
}

/// The port is not told who asks, so nothing is revoked by it.
#[test]
fn s_p3_05_7_direct_call_is_refused_and_recorded() {
    let files = granted("direct");
    let grants = fs::read(&files.grants).unwrap();
    // Even if the Owner has approved a revocation.
    let mut registry = open(&files, approving(&[revocation(1)]));
    let because = RefusedBecause::NoProof;
    let of_nobody = RevocationRecord::Refused {
        grant_id: None,
        version: None,
        because,
    };
    for grant_id in ["G1", "G2", "", "*", "ghp_x", "g1"] {
        assert_rejected(registry.revoke(grant_id), grant_id);
    }
    let mut expected = vec![of_nobody; 6];
    expected[0] = refused(None, because);
    assert_eq!(registry.revocations(), Ok(expected));
    assert_eq!(fs::read(&files.grants).unwrap(), grants);
    assert!(is_allowed(&registry));
    let text = fs::read_to_string(&files.revocations).unwrap();
    assert!(!text.contains("ghp_x"));
}

/// Approved or not: what names nothing that could be a grant, or is not in its form, is
/// refused before anybody is asked for the approval.
#[test]
fn s_p3_05_7_unknown_or_malformed_is_refused() {
    type Change = fn(&mut Revocation);
    let (no_grant, not_valid) = (RefusedBecause::NoSuchGrant, RefusedBecause::NotValid);
    let cases: [(&str, Change, RefusedBecause); 13] = [
        ("a space", |r| r.grant_id = "G1 ".into(), no_grant),
        ("no grant", |r| r.grant_id = String::new(), no_grant),
        ("all grants", |r| r.grant_id = "*".into(), no_grant),
        ("version 0", |r| r.version = 0, no_grant),
        ("the largest version", |r| r.version = u64::MAX, no_grant),
        ("no reason", |r| r.reason = String::new(), not_valid),
        ("a blank reason", |r| r.reason = " ".into(), not_valid),
        (
            "an invisible sign",
            |r| r.reason = "lo\u{200b}st".into(),
            not_valid,
        ),
        ("a line break", |r| r.reason = "lo\nst".into(), not_valid),
        ("a tab", |r| r.reason = "lo\tst".into(), not_valid),
        ("no time", |r| r.revoked_at = "now".into(), not_valid),
        (
            "a placeholder",
            |r| r.revoked_at = AUDIT_TIME_PLACEHOLDER.into(),
            not_valid,
        ),
        ("no proof", |r| r.approval_ref = String::new(), not_valid),
    ];
    for (case, change, because) in cases {
        let files = granted("malformed");
        let mut other = revocation(1);
        change(&mut other);
        let fields = Ok(Some(fields_of(&other)));
        let asked = Arc::new(AtomicBool::new(false));
        let approved: Arc<ApprovedFields> = {
            let asked = asked.clone();
            Arc::new(move |_, _| {
                asked.store(true, Ordering::SeqCst);
                fields.clone()
            })
        };
        let mut registry = open(&files, approved);
        assert_rejected(registry.revoke_approved(&other), case);
        let expected = match because {
            RefusedBecause::NotValid => refused(Some(1), because),
            _ => RevocationRecord::Refused {
                grant_id: None,
                version: None,
                because,
            },
        };
        assert_eq!(registry.revocations(), Ok(vec![expected]), "{case}");
        assert!(!asked.load(Ordering::SeqCst), "{case}");
        assert!(is_allowed(&registry), "{case}");
    }
}

/// Nothing of this is registered, and nobody approved it.
#[test]
fn s_p3_05_7_unregistered_needs_proof() {
    let of = |grant_id: &str, version: u64| Revocation {
        grant_id: grant_id.into(),
        ..revocation(version)
    };
    for other in [of("G2", 1), of("g1", 1), of("G1", 2)] {
        let another = Revocation {
            version: 3,
            ..other.clone()
        };
        let (none, unknown) = (Ok(None), Err(PortError::Unavailable("x".into())));
        for (answer, because) in [
            (none, RefusedBecause::NoSuchGrant),
            (Ok(Some(fields_of(&another))), RefusedBecause::NoSuchGrant),
            (unknown, RefusedBecause::NotKnown),
        ] {
            let files = granted("unregistered");
            let mut registry = open(&files, answering(answer));
            assert_rejected(registry.revoke_approved(&other), "no proof");
            let refused = RevocationRecord::Refused {
                grant_id: None,
                version: None,
                because,
            };
            assert_eq!(registry.revocations(), Ok(vec![refused]));
            assert_eq!(registry.register_verified(grant("G1", 2)), Ok(()));
            assert!(is_allowed(&registry));
        }
    }
}

/// Whoever asks learns what was wrong, without what was asked for.
#[test]
fn s_p3_05_7_error_tells_the_cause() {
    type Change = fn(&mut Revocation);
    let unknown = Err(PortError::Unavailable("x".into()));
    let good = Ok(Some(fields_of(&revocation(1))));
    let cases: [(&str, Change, Answer); 9] = [
        ("reason", |r| r.reason = "lo\nst".into(), good.clone()),
        ("reason", |r| r.reason = "lo\tst".into(), good.clone()),
        ("time", |r| r.revoked_at = "now".into(), good.clone()),
        ("reference", |r| r.approval_ref = " ".into(), good.clone()),
        (
            "could be a grant",
            |r| r.grant_id = "*".into(),
            good.clone(),
        ),
        ("could be a grant", |r| r.version = 0, good),
        ("not approved", |_| (), Ok(None)),
        ("not known", |_| (), unknown),
        ("not registered", |r| r.version = 2, Ok(None)),
    ];
    for (part, change, answer) in cases {
        let files = granted("cause");
        let mut other = revocation(1);
        change(&mut other);
        let result = open(&files, answering(answer)).revoke_approved(&other);
        assert_rejected(result.clone(), part);
        let text = result.unwrap_err().to_string();
        assert!(text.contains(part), "{part}: {text}");
    }
}

/// Which approval it is, and of which grant, is passed on as it is.
#[test]
fn s_p3_05_7_asks_for_the_approval_it_names() {
    let files = granted("asked");
    let asked = Arc::new(Mutex::new(Vec::new()));
    let approved: Arc<ApprovedFields> = {
        let asked = asked.clone();
        Arc::new(move |reference, grant| {
            let mut asked = asked.lock().unwrap();
            asked.push((reference.to_owned(), grant.cloned()));
            Ok(None)
        })
    };
    let mut registry = open(&files, approved);
    assert!(registry.revoke_approved(&revocation(1)).is_err());
    // Of one that is not registered there is nothing to pass on.
    assert!(registry.revoke_approved(&revocation(2)).is_err());
    let expected = vec![
        ("proof-1".to_owned(), Some(grant("G1", 1))),
        ("proof-2".to_owned(), None),
    ];
    assert_eq!(*asked.lock().unwrap(), expected);
}

// --- S-P3-05-8 -----------------------------------------------------------------------------

/// It counts at once, also for a registry that was opened before, and after a restart.
#[test]
fn s_p3_05_8_proven_revocation() {
    let files = granted("proven");
    let grants = fs::read(&files.grants).unwrap();
    let before = fs::read(&files.revocations).unwrap();
    let running = open(&files, approving(&[]));
    assert!(is_allowed(&running));
    revoke(&files, 1);
    let revoked = Grant {
        status: GrantStatus::Revoked,
        ..grant("G1", 1)
    };
    // The approval is not needed any more: nobody can take the revocation back.
    for registry in [&running, &open(&files, approving(&[]))] {
        assert_eq!(registry.grant(&request()), Ok(Some(revoked.clone())));
        let Decision::Denied(why) = decided(registry) else {
            panic!("not denied");
        };
        assert!(why.reason.contains("revoked"), "{why:?}");
        let expected = vec![RevocationRecord::Revoked(revocation(1))];
        assert_eq!(registry.revocations(), Ok(expected));
    }
    assert_eq!(fs::read(&files.grants).unwrap(), grants);
    assert!(fs::read(&files.revocations).unwrap().starts_with(&before));
}

/// Only the version that it names is revoked, and only a newer one helps.
#[test]
fn s_p3_05_8_only_a_new_version_counts_again() {
    let files = granted("versions");
    revoke(&files, 1);
    let mut registry = open(&files, approving(&[]));
    assert_rejected(registry.register_verified(grant("G1", 1)), "same");
    assert!(!is_allowed(&registry));
    assert_eq!(registry.register_verified(grant("G1", 2)), Ok(()));
    assert!(is_allowed(&registry));
    revoke(&files, 2);
    assert!(!is_allowed(&registry));
    // The same version of another grant, for another target.
    let elsewhere = Grant {
        target: "main".into(),
        ..grant("G3", 1)
    };
    assert_eq!(registry.register_verified(elsewhere.clone()), Ok(()));
    let of_elsewhere = AuthorityRequest {
        target: "main".into(),
        ..request()
    };
    assert_eq!(registry.grant(&of_elsewhere), Ok(Some(elsewhere)));
    // Neither of an earlier version nor of another grant.
    assert_eq!(registry.register_verified(grant("G2", 3)), Ok(()));
    assert_eq!(registry.register_verified(grant("G2", 4)), Ok(()));
    revoke(&files, 1);
    assert!(is_allowed(&registry));
    let other = Revocation {
        grant_id: "G2".into(),
        ..revocation(3)
    };
    let mut owner = open(&files, approving(std::slice::from_ref(&other)));
    assert_eq!(owner.revoke_approved(&other), Ok(()));
    assert!(is_allowed(&registry));
}

/// The answer was lost, and it is asked for again.
#[test]
fn s_p3_05_8_asked_for_twice_is_recorded_once() {
    let files = granted("twice");
    revoke(&files, 1);
    let text = fs::read(&files.revocations).unwrap();
    revoke(&files, 1);
    assert_eq!(fs::read(&files.revocations).unwrap(), text);
    // For another reason it is another revocation.
    let other = Revocation {
        reason: "left the team".into(),
        approval_ref: "proof-9".into(),
        ..revocation(1)
    };
    let mut owner = open(&files, approving(std::slice::from_ref(&other)));
    assert_eq!(owner.revoke_approved(&other), Ok(()));
    let expected = [revocation(1), other].map(RevocationRecord::Revoked);
    assert_eq!(owner.revocations(), Ok(expected.into()));
    // And without proof it is refused even though it is revoked already.
    let mut nobody = open(&files, approving(&[]));
    assert_rejected(nobody.revoke_approved(&revocation(1)), "no proof");
    assert!(!is_allowed(&nobody));
}

/// The registry lost the version, so it would be free. The revocation still counts.
#[test]
fn s_p3_05_8_revocation_outlives_the_registry() {
    let files = granted("outlives");
    revoke(&files, 1);
    fs::remove_file(&files.grants).unwrap();
    FileRegistry::create(&files.grants).unwrap();
    let mut registry = open(&files, approving(&[]));
    assert_rejected(registry.register_verified(grant("G1", 1)), "revoked");
    assert_eq!(registry.grant(&request()), Ok(None));
    assert_eq!(registry.register_verified(grant("G1", 2)), Ok(()));
    assert!(is_allowed(&registry));
}

/// The Owner revoked a version that is not registered yet, or that the registry lost before.
/// It cannot come into force any more, and a newer one can.
#[test]
fn s_p3_05_8_revoked_before_it_is_registered() {
    let files = granted("before");
    let running = open(&files, approving(&[]));
    revoke(&files, 2);
    let expected = vec![RevocationRecord::Revoked(revocation(2))];
    assert_eq!(running.revocations(), Ok(expected));
    // Version 1 is not meant.
    assert!(is_allowed(&running));
    for mut registry in [running, open(&files, approving(&[]))] {
        assert_rejected(registry.register_verified(grant("G1", 2)), "revoked");
    }
    let mut registry = open(&files, approving(&[]));
    assert_eq!(registry.register_verified(grant("G1", 3)), Ok(()));
    assert!(is_allowed(&registry));

    // The registry lost version 1 first, and then it is revoked.
    let files = granted("lost_before");
    fs::remove_file(&files.grants).unwrap();
    FileRegistry::create(&files.grants).unwrap();
    revoke(&files, 1);
    let mut registry = open(&files, approving(&[]));
    assert_rejected(registry.register_verified(grant("G1", 1)), "revoked");
    assert!(!is_allowed(&registry));
    // The registry is put back as it was.
    let with_it = granted("put_back");
    fs::copy(&with_it.grants, &files.grants).unwrap();
    assert!(!is_allowed(&open(&files, approving(&[]))));
}

/// While some processes decide over and over, another one revokes. No decision that begins
/// after that is an approval.
#[test]
fn s_p3_05_8_revoked_while_deciding() {
    for _ in 0..10 {
        let files = granted("while");
        let (start, is_revoked) = (Barrier::new(3), AtomicBool::new(false));
        std::thread::scope(|scope| {
            for _ in 0..2 {
                scope.spawn(|| {
                    let registry = open(&files, approving(&[]));
                    start.wait();
                    let mut decisions_afterwards = 0;
                    while decisions_afterwards < 5 {
                        let was_revoked = is_revoked.load(Ordering::SeqCst);
                        let is_allowed = is_allowed(&registry);
                        if was_revoked {
                            assert!(!is_allowed);
                            decisions_afterwards += 1;
                        }
                    }
                });
            }
            scope.spawn(|| {
                start.wait();
                let mut owner = open(&files, approving(&[revocation(1)]));
                let result = owner.revoke_approved(&revocation(1));
                // Whatever it is: the others wait for it.
                is_revoked.store(true, Ordering::SeqCst);
                assert_eq!(result, Ok(()));
            });
        });
    }
}

/// Many processes at once: no attempt is lost, whatever became of it.
#[test]
fn s_p3_05_8_every_attempt_is_recorded() {
    const PROCESSES: usize = 6;
    let files = granted("at_once");
    let start = Barrier::new(PROCESSES);
    let of = |n: usize| Revocation {
        reason: format!("reason {n}"),
        approval_ref: format!("proof-{n}"),
        ..revocation(1)
    };
    std::thread::scope(|scope| {
        for n in 0..PROCESSES {
            let (files, start) = (&files, &start);
            scope.spawn(move || {
                let approved = if n % 2 == 0 { vec![of(n)] } else { vec![] };
                let mut registry = open(files, approving(&approved));
                start.wait();
                // A line of another one may be half written at the moment.
                let mut tries = (0..1000).map(|_| registry.revoke_approved(&of(n)));
                let outcome = tries.find(|r| !matches!(r, Err(PortError::Unavailable(_))));
                let outcome = outcome.expect("never a clear answer");
                assert_eq!(outcome.is_ok(), n % 2 == 0);
            });
        }
    });
    let records = open(&files, approving(&[])).revocations().unwrap();
    for n in 0..PROCESSES {
        let expected = match n % 2 {
            0 => RevocationRecord::Revoked(of(n)),
            _ => refused(Some(1), RefusedBecause::NotApproved),
        };
        let count = records.iter().filter(|r| **r == expected).count();
        assert!(count >= if n % 2 == 0 { 1 } else { PROCESSES / 2 }, "{n}");
    }
}

/// It was sent, and then the grant was revoked: even though the platform shows it merged and
/// checked, nothing settles it, and nothing is sent again.
#[test]
fn s_p3_05_8_sent_operation_is_reconciled() {
    let sent = || {
        let mut records = InMemoryIdempotencyStore::default();
        let key = OperationKey::for_request(&request());
        let reserved = records.reserve(&key, 1, "2026-12-15T00:00:00Z");
        assert_eq!(reserved, Ok(None));
        records
    };
    let settle = |files: &Files| {
        let mut records = sent();
        let outcome = settled(&open(files, approving(&[])), &mut records);
        (outcome, records.in_flight().unwrap().len())
    };
    let files = granted("sent");
    // Without the revocation it is settled.
    let completed = (Ok(ExecutorOutcome::CompleteAndTrigger), 0);
    assert_eq!(settle(&files), completed);
    let allowed = decided(&open(&files, approving(&[])));
    revoke(&files, 1);
    let waiting = (Ok(ExecutorOutcome::Reconcile), 1);
    assert_eq!(settle(&files), waiting);
    // Asked to execute it, with the approval from before.
    let run = |mut records: InMemoryIdempotencyStore| {
        let registry = open(&files, approving(&[]));
        let mut merge = FakeMergeExecutor::new(request().head_sha.unwrap());
        let mut evidence = Evidence::with(RemoteState::NotApplied);
        let mut ports = ExecutePorts {
            evidence: evidence.ports(&registry),
            idempotency: &mut records,
            merge: &mut merge,
            publish: None,
        };
        let outcome = execute(&mut ports, &request(), &allowed);
        assert!(merge.calls().is_empty());
        outcome
    };
    assert_eq!(run(sent()), Ok(ExecutorOutcome::Reconcile));
    let outcome = run(InMemoryIdempotencyStore::default());
    assert!(matches!(outcome, Err(Refusal::Denied(_))), "{outcome:?}");

    // Nobody can tell whether it is revoked.
    let registry = open(&files, approving(&[]));
    fs::write(&files.revocations, "").unwrap();
    let outcome = settled(&registry, &mut sent());
    assert_eq!(outcome, Ok(ExecutorOutcome::Reconcile));
}

// --- The file ------------------------------------------------------------------------------

/// A refusal, the revocation of version 1 and another refusal; version 2 is in force.
fn filled(name: &str) -> (Files, String) {
    let files = granted(name);
    assert!(open(&files, approving(&[])).revoke("G1").is_err());
    revoke(&files, 1);
    let mut registry = open(&files, approving(&[]));
    assert!(registry.revoke_approved(&revocation(1)).is_err());
    registry.register_verified(grant("G1", 2)).unwrap();
    let text = fs::read_to_string(&files.revocations).unwrap();
    (files, text)
}

/// Whatever became of it, nobody has a grant, and nothing is written.
#[test]
fn s_p3_05_8_unreadable_revocations_grant_nothing() {
    let (files, good) = filled("damaged");
    let grants = fs::read(&files.grants).unwrap();
    let lines: Vec<&str> = good.split_inclusive('\n').collect();
    assert_eq!(lines.len(), 4);
    let edited = |from: &str, to: &str| {
        assert!(good.contains(from), "{from}");
        good.replacen(from, to, 1).into_bytes()
    };
    let without = |i: usize| {
        let mut rest = lines.clone();
        rest.remove(i);
        rest.concat().into_bytes()
    };
    let mut cases: Vec<(Vec<u8>, String)> = [
        (Vec::new(), "empty"),
        (b"\n".to_vec(), "blank line"),
        (
            edited("{\"revocations\":1}", "{\"revocations\":2}"),
            "a newer form",
        ),
        (
            edited("{\"revocations\":1}", "{\"grants\":1}"),
            "another file",
        ),
        (format!("{good}{{}}\n").into_bytes(), "no fields"),
        (format!("{good}null\n").into_bytes(), "no object"),
        ([good.as_bytes(), &[0xff, b'\n']].concat(), "not UTF-8"),
        ([good.as_bytes(), &[0; 40]].concat(), "zeros at the end"),
        (
            [b"\xef\xbb\xbf", good.as_bytes()].concat(),
            "byte order mark",
        ),
        (good.replace('\n', "\r\n").into_bytes(), "other line ends"),
        (edited("}\n{\"id", "}{\"id"), "two in one line"),
        (without(0), "first line is gone"),
        (without(1), "first attempt is gone"),
        (without(2), "revocation is gone"),
        (format!("{good}{}", lines[0]).into_bytes(), "header twice"),
        (format!("{good}{}", lines[2]).into_bytes(), "line twice"),
        (edited("\"revoked\"", "\"Revoked\""), "unknown kind"),
        (edited("no_proof", "approved"), "unknown reason"),
        (edited("\"no_proof\"", "null"), "no reason"),
        (edited("\"version\":1", "\"version\":0"), "version 0"),
        (edited("\"version\":1", "\"version\":1.0"), "fraction"),
        (edited("\"version\":1", "\"version\":-1"), "negative"),
        (edited("\"version\":1", "\"version\":\"1\""), "text"),
        (
            edited("\"version\":1", "\"version\":9223372036854775808"),
            "too large",
        ),
        (edited("2026-12-15T00:00:00Z", "never"), "no time"),
        (edited("proof-1", ""), "no proof"),
        (edited("proof-1", "proof-1 "), "space at the end"),
        (
            edited("\"revoked\":{", "\"revoked\":{\"x\":1,"),
            "a field more",
        ),
        (
            edited("\"revoked\":{", "\"revoked\":{\"version\":9,"),
            "a field twice",
        ),
        (
            edited("\"approval_ref\":\"proof-1\"", "\"x\":1"),
            "a field is missing",
        ),
        (edited(",\"revoked\"", ", \"revoked\""), "another form"),
    ]
    .map(|(content, why)| (content, why.to_owned()))
    .into();
    // Cut anywhere inside a line.
    let inside = |end: &usize| !good[..*end].ends_with('\n');
    for end in (0..good.len()).filter(|end| good.is_char_boundary(*end)) {
        if end % 11 == 0 && inside(&end) {
            cases.push((good.as_bytes()[..end].to_vec(), format!("cut at {end}")));
        }
    }
    for (content, why) in cases {
        fs::write(&files.revocations, &good).unwrap();
        let mut registry = open(&files, approving(&[revocation(2)]));
        assert!(is_allowed(&registry));
        fs::write(&files.revocations, &content).unwrap();
        assert!(!is_allowed(&registry), "{why}");
        assert_unavailable(registry.grant(&request()), &why);
        assert_unavailable(registry.revocations(), &why);
        assert_unavailable(registry.register_verified(grant("G1", 9)), &why);
        assert_unavailable(registry.revoke_approved(&revocation(2)), &why);
        assert_unavailable(registry.revoke("G1"), &why);
        assert_unavailable(opened(&files, approving(&[])).map(|_| ()), &why);
        assert_eq!(fs::read(&files.revocations).unwrap(), content, "{why}");
        // Not even a repository that is not listed gets another answer.
        let unlisted = AuthorityRequest {
            resource: "example/other".into(),
            ..request()
        };
        assert_unavailable(registry.grant(&unlisted), &why);
    }
    assert_eq!(fs::read(&files.grants).unwrap(), grants);

    // Whole lines are gone from the end: the one who has seen them notices.
    fs::write(&files.revocations, &good).unwrap();
    let registry = open(&files, approving(&[]));
    assert!(is_allowed(&registry));
    fs::write(&files.revocations, lines[..3].concat()).unwrap();
    assert!(!is_allowed(&registry));
    assert_unavailable(registry.grant(&request()), "shorter than before");
}

#[test]
fn s_p3_05_8_missing_file_is_not_made_anew() {
    let files = granted("missing");
    let mut registry = open(&files, approving(&[revocation(1)]));
    let before = fs::read(&files.revocations).unwrap();
    assert_rejected(Revocations::create(&files.revocations), "there is one");
    assert_eq!(fs::read(&files.revocations).unwrap(), before);
    fs::remove_file(&files.revocations).unwrap();
    assert!(!is_allowed(&registry));
    assert_unavailable(registry.revoke_approved(&revocation(1)), "gone");
    assert_unavailable(registry.revoke("G1"), "gone");
    assert_unavailable(registry.register_verified(grant("G1", 2)), "gone");
    assert_unavailable(opened(&files, approving(&[])).map(|_| ()), "gone");
    assert!(!files.revocations.exists());
    let directory = files.revocations.parent().unwrap();
    assert_unavailable(Revocations::create(directory.join("no/x")), "no directory");
}

/// It can be read but not written. Nobody is told that it is revoked or that the refusal is
/// on record, and the grant stays as it was.
#[test]
fn s_p3_05_8_unwritable_file_is_no_success() {
    let files = granted("read_only");
    let set_read_only = |is_read_only| {
        let mut permissions = fs::metadata(&files.revocations).unwrap().permissions();
        permissions.set_readonly(is_read_only);
        fs::set_permissions(&files.revocations, permissions).unwrap();
    };
    let mut owner = open(&files, approving(&[revocation(1)]));
    let mut nobody = open(&files, approving(&[]));
    set_read_only(true);
    let results = [
        owner.revoke_approved(&revocation(1)),
        nobody.revoke_approved(&revocation(1)),
        nobody.revoke("G1"),
    ];
    // Otherwise the next run could not remove it.
    set_read_only(false);
    for result in results {
        assert_unavailable(result, "read-only");
    }
    assert!(is_allowed(&owner));
    assert_eq!(owner.revocations(), Ok(vec![]));
}

/// The registry cannot be read: then it is not known what would be revoked.
#[test]
fn s_p3_05_8_unreadable_registry_revokes_nothing() {
    let files = granted("no_registry");
    let mut registry = open(&files, approving(&[revocation(1)]));
    let before = fs::read(&files.revocations).unwrap();
    fs::write(&files.grants, "").unwrap();
    assert_unavailable(registry.revoke_approved(&revocation(1)), "damaged");
    assert_eq!(fs::read(&files.revocations).unwrap(), before);
}
