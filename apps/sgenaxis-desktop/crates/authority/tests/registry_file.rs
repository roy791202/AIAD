//! The registry in a file, alone and behind the decision. A restart is a registry that is
//! opened anew; two processes are two of them that share nothing but the file.
mod support;

use eluslot_authority::adapters::certification_fake::FakeCertification;
use eluslot_authority::adapters::clock_fixed::FixedClock;
use eluslot_authority::adapters::identity_mock::MockIdentity;
use eluslot_authority::adapters::platform_fake::FakePlatformStatus;
use eluslot_authority::adapters::policy_fake::FakePolicy;
use eluslot_authority::adapters::registry::revocation::Revocations;
use eluslot_authority::adapters::registry::FileRegistry;
use eluslot_authority::adapters::registry_mem::InMemoryRegistry;
use eluslot_authority::app::evaluate::{evaluate, EvaluatePorts};
use eluslot_authority::core::contracts::*;
use eluslot_authority::ports::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Barrier};
use support::qualified_merge_snapshot;

const REPOSITORY: &str = "example/repo";
const OTHER_REPOSITORY: &str = "example/other";

/// A path of its own under the target directory, with nothing there.
fn no_file(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("registry_file");
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("{name}.jsonl"));
    for file in [&file, &file.with_extension("revoked")] {
        if file.exists() {
            fs::remove_file(file).unwrap();
        }
    }
    Revocations::create(file.with_extension("revoked")).unwrap();
    file
}

/// Those of this registry. Here the Owner approves none; see `registry_revocation.rs`.
fn revocations(file: &Path) -> Revocations {
    Revocations::open(file.with_extension("revoked"), Arc::new(|_, _| Ok(None))).unwrap()
}

/// A registry with nothing in it.
fn new_file(name: &str) -> PathBuf {
    let file = no_file(name);
    FileRegistry::create(&file).unwrap();
    file
}

fn identity() -> MockIdentity {
    MockIdentity::default()
        .with_issuer("owner")
        .with_approval("owner", "approval-1")
}

fn opened_with(file: &Path, repositories: &[&str]) -> Result<FileRegistry, PortError> {
    let names = repositories.iter().map(|name| (*name).to_owned());
    FileRegistry::open(file, Arc::new(identity()), names, revocations(file))
}

fn open(file: &Path) -> FileRegistry {
    opened_with(file, &[REPOSITORY, OTHER_REPOSITORY]).unwrap()
}

fn request() -> AuthorityRequest {
    qualified_merge_snapshot().request
}

/// Matches [`request`], from an issuer and approval that [`identity`] knows.
fn grant(grant_id: &str, version: u64) -> Grant {
    Grant {
        grant_id: grant_id.into(),
        version,
        ..qualified_merge_snapshot().grant.unwrap()
    }
}

fn revoked(grant_id: &str, version: u64) -> Grant {
    Grant {
        status: GrantStatus::Revoked,
        ..grant(grant_id, version)
    }
}

struct NoAudit;

impl AuditStorePort for NoAudit {
    fn next_decision_id(&mut self) -> Result<String, PortError> {
        Ok("decision-1".into())
    }
    fn append(&mut self, _: &AuditEvent) -> Result<(), PortError> {
        Ok(())
    }
}

/// Everything but the grant is in order.
fn decided(registry: &dyn RegistryPort, request: &AuthorityRequest) -> Decision {
    let sample = qualified_merge_snapshot();
    let policy = FakePolicy::new("", "");
    policy.set_answer(Ok(sample.policy.unwrap()));
    let (identity, mut audit) = (identity(), NoAudit);
    let certification = FakeCertification::new(sample.certification.unwrap());
    let clock = FixedClock::new(sample.now.unwrap());
    let platform = FakePlatformStatus::new(sample.platform.unwrap());
    let mut ports = EvaluatePorts {
        registry,
        identity: &identity,
        certification: &certification,
        clock: &clock,
        policy: &policy,
        platform: &platform,
        audit: &mut audit,
    };
    evaluate(&mut ports, request)
}

fn is_allowed(registry: &dyn RegistryPort) -> bool {
    match decided(registry, &request()) {
        Decision::Allowed(_) => true,
        Decision::Denied(_) => false,
        other => panic!("{other:?}"),
    }
}

fn assert_denied(registry: &dyn RegistryPort, request: &AuthorityRequest, why: &str) {
    let decision = decided(registry, request);
    assert!(
        matches!(decision, Decision::Denied(_)),
        "{why}: {decision:?}"
    );
}

/// The text says nothing of what was asked for, of what is in the file or where it is.
fn assert_says_nothing(error: &PortError, why: &str) {
    let text = format!("{error} {error:?}").to_lowercase();
    let foreign = ["example", "owner", "agent", "approval-", "g1", "jsonl"];
    for word in foreign {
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

// --- S-P3-05-4 -----------------------------------------------------------------------------

/// Another process registers that it is revoked: that counts from then on, also for a
/// registry that was opened before, and after a restart.
#[test]
fn s_p3_05_4_revoked_denied() {
    let file = new_file("revoked");
    let running = open(&file);
    assert!(!is_allowed(&running));
    assert_eq!(open(&file).register_verified(grant("G1", 1)), Ok(()));
    assert!(is_allowed(&running));
    assert_eq!(open(&file).register_verified(revoked("G1", 2)), Ok(()));
    for registry in [&running, &open(&file)] {
        assert_eq!(registry.grant(&request()), Ok(Some(revoked("G1", 2))));
        assert!(!is_allowed(registry));
    }
    // The version before it does not come back.
    assert_rejected(open(&file).register_verified(grant("G1", 1)), "older");
    assert_rejected(open(&file).register_verified(grant("G1", 2)), "same");
    assert!(!is_allowed(&running));
}

/// Nobody can tell from the call who revokes, so it is refused and changes nothing.
#[test]
fn s_p3_05_4_revoking_without_proof_is_refused() {
    let file = new_file("revoke");
    let mut registry = open(&file);
    registry.register_verified(grant("G1", 1)).unwrap();
    let before = fs::read(&file).unwrap();
    for grant_id in ["G1", "G2", "", "*"] {
        assert_rejected(registry.revoke(grant_id), grant_id);
    }
    assert_eq!(fs::read(&file).unwrap(), before);
    assert!(is_allowed(&registry));
}

/// While one process decides over and over, another one revokes. No decision that begins
/// after that is an approval.
#[test]
fn s_p3_05_4_revoked_while_deciding() {
    for round in 0..10 {
        let file = new_file(&format!("while_{}", round % 2));
        open(&file).register_verified(grant("G1", 1)).unwrap();
        let (start, is_revoked) = (Barrier::new(3), AtomicBool::new(false));
        std::thread::scope(|scope| {
            for _ in 0..2 {
                scope.spawn(|| {
                    let registry = open(&file);
                    assert!(is_allowed(&registry));
                    start.wait();
                    let mut decisions_afterwards = 0;
                    while decisions_afterwards < 5 {
                        let was_revoked = is_revoked.load(Ordering::SeqCst);
                        let is_allowed = is_allowed(&registry);
                        if was_revoked {
                            assert!(!is_allowed, "round {round}");
                            decisions_afterwards += 1;
                        }
                    }
                });
            }
            scope.spawn(|| {
                let mut registry = open(&file);
                start.wait();
                registry.register_verified(revoked("G1", 2)).unwrap();
                is_revoked.store(true, Ordering::SeqCst);
            });
        });
    }
}

// --- S-P3-05-5 -----------------------------------------------------------------------------

#[test]
fn s_p3_05_5_empty_default_deny() {
    let file = new_file("no_match");
    let mut registry = open(&file);
    assert_eq!(registry.grant(&request()), Ok(None));
    assert_denied(&registry, &request(), "empty");

    type Change = fn(&mut Grant);
    let others: [(&str, Change); 4] = [
        ("another subject", |g| g.subject = "agent-y".into()),
        ("subject in capitals", |g| g.subject = "Agent-X".into()),
        ("another repository", |g| {
            g.resource = OTHER_REPOSITORY.into()
        }),
        ("another target", |g| g.target = "main".into()),
    ];
    for (n, (why, change)) in others.into_iter().enumerate() {
        let mut other = grant(&format!("G{n}"), n as u64 + 1);
        change(&mut other);
        assert_eq!(registry.register_verified(other), Ok(()), "{why}");
        assert_eq!(registry.grant(&request()), Ok(None), "{why}");
        assert_denied(&registry, &request(), why);
    }
    // It matches, but it is not in force.
    let not_in_force: [(&str, Change); 5] = [
        ("expired", |g| g.expires_at = "2026-12-14T00:00:00Z".into()),
        // No longer at the very moment.
        ("just expired", |g| {
            g.expires_at = "2026-12-15T00:00:00Z".into();
        }),
        ("not yet", |g| g.valid_from = "2026-12-16T00:00:00Z".into()),
        ("draft", |g| g.status = GrantStatus::Draft),
        ("another mode", |g| g.mode = GrantMode::A3),
    ];
    for (n, (why, change)) in not_in_force.into_iter().enumerate() {
        let mut other = grant("G10", n as u64 + 10);
        change(&mut other);
        assert_eq!(registry.register_verified(other.clone()), Ok(()), "{why}");
        assert_eq!(registry.grant(&request()), Ok(Some(other)), "{why}");
        let decision = decided(&registry, &request());
        assert!(!matches!(decision, Decision::Allowed(_)), "{why}");
    }
    assert_eq!(registry.register_verified(grant("G10", 20)), Ok(()));
    assert!(is_allowed(&registry));
    // Publishing is not about a repository, whatever it is called.
    let publish = AuthorityRequest {
        action: Action::AssetPublish,
        ..request()
    };
    assert_eq!(registry.grant(&publish), Ok(None));
}

/// Two versions, and one for another target.
fn filled(name: &str) -> (PathBuf, String) {
    let file = new_file(name);
    let mut registry = open(&file);
    let elsewhere = Grant {
        target: "main".into(),
        ..grant("G2", 1)
    };
    for grant in [grant("G1", 1), grant("G1", 2), elsewhere] {
        registry.register_verified(grant).unwrap();
    }
    let text = fs::read_to_string(&file).unwrap();
    (file, text)
}

/// Whatever became of the file, it grants nothing, and nothing is registered in it.
#[test]
fn s_p3_05_5_unreadable_file_grants_nothing() {
    let (file, good) = filled("damaged");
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
        (b"[]\n".to_vec(), "something else"),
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
        (without(1), "first grant is gone"),
        (without(2), "second grant is gone"),
        (format!("{good}{}", lines[0]).into_bytes(), "header twice"),
        (format!("{good}{}", lines[1]).into_bytes(), "grant twice"),
        (edited("\"active\"", "\"Active\""), "unknown status"),
        (edited("\"active\"", "null"), "no status"),
        (edited("\"A4\"", "\"A9\""), "unknown mode"),
        (edited("\"version\":1", "\"version\":0"), "version 0"),
        (edited("\"version\":1", "\"version\":1.0"), "fraction"),
        (edited("\"version\":1", "\"version\":-1"), "negative"),
        (edited("pr.merge", "asset.publish"), "another action"),
        (edited("agent-x", "Owner"), "granted to the issuer"),
        (edited("agent-x", "*"), "wildcard"),
        (edited("agent-x", "agent-x "), "space at the end"),
        (edited("2026-12-31T00:00:00Z", "never"), "no time"),
        (
            edited("\"grant\":{", "\"grant\":{\"x\":1,"),
            "one more field",
        ),
        (
            edited("\"grant\":{", "\"grant\":{\"version\":9,"),
            "field twice",
        ),
        (edited("\"mode\":\"A4\",", ""), "field is missing"),
        (edited(",\"grant\"", ", \"grant\""), "another form"),
    ]
    .map(|(content, why)| (content, why.to_owned()))
    .into();
    // Cut anywhere inside a line.
    let inside = |end: &usize| !good[..*end].ends_with('\n');
    for end in (0..good.len()).step_by(11).filter(inside) {
        cases.push((good.as_bytes()[..end].to_vec(), format!("cut at {end}")));
    }
    for (content, why) in cases {
        fs::write(&file, &good).unwrap();
        let mut registry = open(&file);
        assert!(is_allowed(&registry));
        fs::write(&file, &content).unwrap();
        assert_denied(&registry, &request(), &why);
        assert_unavailable(registry.grant(&request()), &why);
        assert_unavailable(registry.register_verified(grant("G1", 9)), &why);
        assert_unavailable(opened_with(&file, &[REPOSITORY]).map(|_| ()), &why);
        assert_eq!(fs::read(&file).unwrap(), content, "{why}");
    }

    // Whole lines are gone from the end: the one who has seen them notices.
    fs::write(&file, &good).unwrap();
    let registry = open(&file);
    fs::write(&file, lines[..2].concat()).unwrap();
    assert_denied(&registry, &request(), "shorter than before");
    assert_unavailable(registry.grant(&request()), "shorter than before");
}

#[test]
fn s_p3_05_5_missing_file_is_not_made_anew() {
    let file = no_file("missing");
    assert_unavailable(opened_with(&file, &[REPOSITORY]).map(|_| ()), "missing");
    assert!(!file.exists());
    let mut registry = {
        FileRegistry::create(&file).unwrap();
        open(&file)
    };
    registry.register_verified(grant("G1", 1)).unwrap();
    let before = fs::read(&file).unwrap();
    assert_rejected(FileRegistry::create(&file), "there is one");
    assert_eq!(fs::read(&file).unwrap(), before);

    fs::remove_file(&file).unwrap();
    assert_denied(&registry, &request(), "gone");
    assert_unavailable(registry.register_verified(grant("G1", 2)), "gone");
    assert!(!file.exists());
    for bad in [file.join("x"), file.parent().unwrap().to_owned()] {
        assert!(FileRegistry::create(&bad).is_err());
        let names = [REPOSITORY.to_owned()];
        let opened = FileRegistry::open(&bad, Arc::new(identity()), names, revocations(&file));
        assert_unavailable(opened.map(|_| ()), "no file");
    }
}

/// Verifies everything, and the file is gone by then.
struct Remover(PathBuf);

impl IdentityPort for Remover {
    fn verify(&self, _: &Grant) -> Result<IdentityStatus, PortError> {
        fs::remove_file(&self.0).unwrap();
        Ok(IdentityStatus {
            verified_issuer: true,
            verified_approval: true,
        })
    }
}

#[test]
fn s_p3_05_5_file_removed_while_registering_stays_away() {
    let file = new_file("removed_meanwhile");
    let (identity, names) = (Arc::new(Remover(file.clone())), [REPOSITORY.to_owned()]);
    let mut registry = FileRegistry::open(&file, identity, names, revocations(&file)).unwrap();
    assert_unavailable(registry.register_verified(grant("G1", 1)), "removed");
    assert!(!file.exists());
}

/// It can be read but not written: the caller hears that, and the grant stays as it was.
#[test]
fn s_p3_05_5_unwritable_file_registers_nothing() {
    let file = no_file("read_only");
    let set_read_only = |is_read_only| {
        let mut permissions = fs::metadata(&file).unwrap().permissions();
        permissions.set_readonly(is_read_only);
        fs::set_permissions(&file, permissions).unwrap();
    };
    FileRegistry::create(&file).unwrap();
    let mut registry = open(&file);
    registry.register_verified(grant("G1", 1)).unwrap();
    set_read_only(true);
    let result = registry.register_verified(revoked("G1", 2));
    let found = registry.grant(&request());
    // Otherwise the next run could not remove it.
    set_read_only(false);
    assert_unavailable(result, "read-only");
    assert_eq!(found, Ok(Some(grant("G1", 1))));
}

// --- S-P3-05-6 -----------------------------------------------------------------------------

#[test]
fn s_p3_05_6_rejects_unverified_registration() {
    type Change = fn(&mut Grant);
    let refused: [(&str, Change); 13] = [
        ("unknown issuer", |g| g.issuer = "mallory".into()),
        ("unknown approval", |g| g.approval_ref = "approval-2".into()),
        ("no approval", |g| g.approval_ref = String::new()),
        ("no issuer", |g| g.issuer = " ".into()),
        ("issued to itself", |g| g.subject = "owner".into()),
        ("issued to Itself", |g| g.subject = "Owner".into()),
        ("wildcard", |g| g.target = "*".into()),
        ("invisible", |g| g.subject = "agent\u{200b}-x".into()),
        ("another action", |g| g.action = "asset.publish".into()),
        ("version 0", |g| g.version = 0),
        ("version too large", |g| g.version = u64::MAX),
        ("no real time", |g| g.expires_at = "never".into()),
        ("no digest", |g| g.policy_digest = "x".into()),
    ];
    let file = new_file("unverified");
    let mut registry = open(&file);
    let before = fs::read(&file).unwrap();
    for (why, change) in refused {
        let mut grant = grant("G1", 1);
        change(&mut grant);
        assert_rejected(registry.register_verified(grant), why);
        assert_denied(&registry, &request(), why);
    }
    // One of the two verified is not enough, and no answer is none.
    let of_another = MockIdentity::default()
        .with_issuer("owner")
        .with_approval("mallory", "approval-1");
    let only_approved = MockIdentity::default().with_approval("owner", "approval-1");
    let silent = identity();
    silent.set_unavailable(true);
    for identity in [MockIdentity::default(), of_another, only_approved, silent] {
        let names = [REPOSITORY.to_owned()];
        let mut registry =
            FileRegistry::open(&file, Arc::new(identity), names, revocations(&file)).unwrap();
        let result = registry.register_verified(grant("G1", 1));
        assert_rejected(result, "not verified");
    }
    assert_eq!(fs::read(&file).unwrap(), before);
    // None of it used up the version.
    assert_eq!(registry.register_verified(grant("G1", 1)), Ok(()));
    assert!(is_allowed(&registry));
}

/// Many processes at once: each version is given out once, to one of them.
#[test]
fn s_p3_05_6_one_process_gets_a_version() {
    const PROCESSES: usize = 6;
    let file = new_file("one_version");
    for version in 1..=15 {
        let start = Barrier::new(PROCESSES);
        let won: Vec<String> = std::thread::scope(|scope| {
            let threads: Vec<_> = (0..PROCESSES)
                .map(|n| {
                    let (file, start) = (&file, &start);
                    scope.spawn(move || {
                        let mut registry = open(file);
                        let name = format!("G{n}");
                        start.wait();
                        match registry.register_verified(grant(&name, version)) {
                            Ok(()) => Some(name),
                            Err(PortError::Rejected(_)) => None,
                            Err(error) => panic!("{error}"),
                        }
                    })
                })
                .collect();
            let won = threads.into_iter().map(|t| t.join().unwrap());
            won.flatten().collect()
        });
        assert_eq!(won.len(), 1, "{won:?}");
        let expected = grant(&won[0], version);
        assert_eq!(open(&file).grant(&request()), Ok(Some(expected)));
    }
}

/// The same calls get the same answers as from the registry in memory, with a restart
/// before each of them.
#[test]
fn s_p3_05_6_answers_as_the_registry_in_memory() {
    let file = new_file("as_in_memory");
    let mut memory = InMemoryRegistry::new(Arc::new(identity()));
    let mut seed: u32 = 7;
    let mut pick = |count: u32| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        ((seed >> 16) % count) as usize
    };
    let subjects = ["agent-x", "代理 \"甲\" \\"];
    let repositories = [REPOSITORY, OTHER_REPOSITORY];
    let targets = ["develop", "release/1"];
    let mut accepted = 0;
    for _ in 0..200 {
        let status = [GrantStatus::Active, GrantStatus::Revoked][pick(2)];
        let (subject, resource, target) = (pick(2), pick(2), pick(2));
        // Mostly the grant of this scope, now and then that of another one.
        let of_scope = subject * 4 + resource * 2 + target;
        let grant_id = [of_scope, of_scope, of_scope, pick(8)][pick(4)];
        let next = Grant {
            subject: subjects[subject].into(),
            resource: repositories[resource].into(),
            target: targets[target].into(),
            approval_ref: ["approval-1", "approval-1", "approval-2"][pick(3)].into(),
            status,
            ..grant(&format!("G{grant_id}"), accepted / 2 + pick(6) as u64)
        };
        // The one in memory leaves this to the contract.
        if next.version == 0 {
            continue;
        }
        let expected = memory.register_verified(next.clone());
        let answer = open(&file).register_verified(next);
        assert_eq!(answer, expected);
        accepted += u64::from(expected.is_ok());
        for subject in subjects {
            for resource in repositories {
                for target in targets {
                    let request = AuthorityRequest {
                        subject: subject.into(),
                        resource: resource.into(),
                        target: target.into(),
                        ..request()
                    };
                    assert_eq!(open(&file).grant(&request), memory.grant(&request));
                }
            }
        }
    }
    assert!(accepted > 30, "{accepted}");
}

// --- S-P3-05-10 ----------------------------------------------------------------------------

#[test]
fn s_p3_05_10_canonical_repo_name() {
    let spellings = [
        "Example/repo",
        "example/Repo",
        "EXAMPLE/REPO",
        "example/repo/",
        "/example/repo",
        "example//repo",
        "example/./repo",
        "example/repo/.",
        "example\\repo",
        "example/repo.git",
        "github.com/example/repo",
        "https://github.com/example/repo",
        "example%2Frepo",
        " example/repo",
        "example/repo ",
        "example/repo\n",
        "example/re\u{200b}po",
        "example/repo\0",
        // Letters and a slash of another script, and wide ones.
        "ex\u{430}mple/repo",
        "example/rep\u{43e}",
        "example\u{2215}repo",
        "example\u{ff0f}repo",
        "\u{ff45}xample/repo",
        // An accent of its own, and as part of the letter.
        "example/re\u{301}po",
        "example/r\u{e9}po",
        // Not listed, though well-formed.
        "example/unknown",
        "repo",
        "",
    ];
    let file = new_file("spelling");
    let mut registry = open(&file);
    let before = fs::read(&file).unwrap();
    for name in spellings {
        let mut other = grant("G1", 1);
        other.resource = name.into();
        assert_rejected(registry.register_verified(other), &format!("{name:?}"));
    }
    assert_eq!(fs::read(&file).unwrap(), before);

    registry.register_verified(grant("G1", 1)).unwrap();
    assert!(is_allowed(&registry));
    for name in spellings {
        let request = AuthorityRequest {
            resource: name.into(),
            ..request()
        };
        assert_eq!(registry.grant(&request), Ok(None), "{name:?}");
        assert_denied(&registry, &request, name);
    }
}

/// The repository got another name, or is not listed any more: its grants do not count, and
/// they are still there when it is listed as before.
#[test]
fn s_p3_05_10_only_the_listed_name_counts() {
    let file = new_file("renamed");
    open(&file).register_verified(grant("G1", 1)).unwrap();
    for names in [&[][..], &[OTHER_REPOSITORY], &["Example/repo"]] {
        let mut registry = opened_with(&file, names).unwrap();
        assert_eq!(registry.grant(&request()), Ok(None), "{names:?}");
        assert_denied(&registry, &request(), "not listed");
        assert_rejected(registry.register_verified(grant("G1", 2)), "not listed");
    }
    assert!(is_allowed(&open(&file)));
    // Not even when both spellings are listed.
    let both = opened_with(&file, &[REPOSITORY, "Example/repo"]).unwrap();
    let request = AuthorityRequest {
        resource: "Example/repo".into(),
        ..request()
    };
    assert_eq!(both.grant(&request), Ok(None));
}
