//! The registry, identity, certification and clock fakes.
//!
//! S-DA-02-6 also says that a matching request evaluates to DENIED. That half needs the
//! evaluator; here the registry only has to have no grant to offer.
mod support;

use eluslot_authority::adapters::certification_fake::FakeCertification;
use eluslot_authority::adapters::clock_fixed::FixedClock;
use eluslot_authority::adapters::identity_mock::MockIdentity;
use eluslot_authority::adapters::registry_mem::InMemoryRegistry;
use eluslot_authority::core::contracts::*;
use eluslot_authority::ports::*;
use std::sync::{Arc, Barrier, Mutex};
use std::thread;
use support::qualified_merge_snapshot;

const FORGED: &str = "ghp_forged_approval";

fn request() -> AuthorityRequest {
    qualified_merge_snapshot().request
}

/// A grant that matches [`request`], from an issuer and approval that [`identity`] knows.
fn grant(grant_id: &str, version: u64) -> Grant {
    Grant {
        grant_id: grant_id.into(),
        version,
        ..qualified_merge_snapshot().grant.unwrap()
    }
}

fn identity() -> Arc<MockIdentity> {
    let known = MockIdentity::default()
        .with_issuer("owner")
        .with_approval("owner", "approval-1");
    Arc::new(known)
}

fn registry() -> InMemoryRegistry {
    InMemoryRegistry::new(identity())
}

fn registry_with(grants: impl IntoIterator<Item = Grant>) -> InMemoryRegistry {
    let mut registry = registry();
    for grant in grants {
        registry.register_verified(grant).unwrap();
    }
    registry
}

fn is_rejected<T>(result: Result<T, PortError>) -> bool {
    matches!(result, Err(PortError::Rejected(_)))
}

fn is_unavailable<T>(result: Result<T, PortError>) -> bool {
    matches!(result, Err(PortError::Unavailable(_)))
}

fn revoked(grant: Grant) -> Grant {
    Grant {
        status: GrantStatus::Revoked,
        ..grant
    }
}

// --- Registry: who gets in -----------------------------------------------------------

#[test]
fn s_da_02_6_registry_starts_empty() {
    assert_eq!(registry().grant(&request()), Ok(None));
}

#[test]
fn s_da_02_6_verified_grant_is_registered_unchanged() {
    let registry = registry_with([grant("G1", 1)]);
    assert_eq!(registry.grant(&request()), Ok(Some(grant("G1", 1))));
}

#[test]
fn s_da_02_6_forged_approval_no_grant() {
    let forged_approval = Grant {
        approval_ref: FORGED.into(),
        ..grant("G1", 1)
    };
    let unknown_issuer = Grant {
        issuer: "mallory".into(),
        ..grant("G1", 1)
    };
    // One of the two verified is not enough, whichever it is.
    let identity = MockIdentity::default()
        .with_issuer("owner")
        .with_approval("mallory", "approval-1");
    let mut registry = InMemoryRegistry::new(Arc::new(identity));
    for grant in [forged_approval, unknown_issuer] {
        assert!(is_rejected(registry.register_verified(grant)));
        assert_eq!(registry.grant(&request()), Ok(None));
    }
}

#[test]
fn s_da_02_6_unavailable_identity_registers_nothing() {
    let identity = identity();
    let mut registry = InMemoryRegistry::new(identity.clone());
    identity.set_unavailable(true);
    assert!(is_rejected(registry.register_verified(grant("G1", 1))));
    assert_eq!(registry.grant(&request()), Ok(None));
    // The refusal used up no version.
    identity.set_unavailable(false);
    assert_eq!(registry.register_verified(grant("G1", 1)), Ok(()));
}

#[test]
fn s_da_02_6_issuer_cannot_be_the_subject() {
    for subject in ["owner", "Owner", "OWNER"] {
        let mut registry = registry();
        let own = Grant {
            subject: subject.into(),
            ..grant("G1", 1)
        };
        assert!(is_rejected(registry.register_verified(own)), "{subject}");
        let mut request = request();
        request.subject = subject.into();
        assert_eq!(registry.grant(&request), Ok(None), "{subject}");
    }
}

/// An audit event cannot hold a larger one.
#[test]
fn s_da_02_6_version_has_to_fit_the_audit_format() {
    const LARGEST: u64 = i64::MAX as u64;
    let mut registry = registry_with([grant("G1", 1)]);
    for version in [LARGEST + 1, u64::MAX] {
        assert!(is_rejected(
            registry.register_verified(grant("G1", version))
        ));
        assert_eq!(registry.grant(&request()), Ok(Some(grant("G1", 1))));
    }
    for version in [LARGEST - 1, LARGEST] {
        assert_eq!(
            registry.register_verified(grant("G1", version)),
            Ok(()),
            "{version}"
        );
    }
}

#[test]
fn s_da_02_6_wildcard_in_any_field_is_rejected() {
    type Field = fn(&mut Grant) -> &mut String;
    let fields: [(&str, Field); 11] = [
        ("grant_id", |g| &mut g.grant_id),
        ("issuer", |g| &mut g.issuer),
        ("subject", |g| &mut g.subject),
        ("action", |g| &mut g.action),
        ("resource", |g| &mut g.resource),
        ("target", |g| &mut g.target),
        ("approval_ref", |g| &mut g.approval_ref),
        ("valid_from", |g| &mut g.valid_from),
        ("expires_at", |g| &mut g.expires_at),
        ("loop_fingerprint", |g| &mut g.loop_fingerprint),
        ("policy_digest", |g| &mut g.policy_digest),
    ];
    for (name, field) in fields {
        for text in ["*", "example/*", "*x", "a*b"] {
            let mut wild = grant("G1", 1);
            *field(&mut wild) = text.into();
            // Verified, so that only the wildcard can be the reason.
            let identity = MockIdentity::default()
                .with_issuer(&wild.issuer)
                .with_approval(&wild.issuer, &wild.approval_ref);
            let mut registry = InMemoryRegistry::new(Arc::new(identity));
            assert!(
                is_rejected(registry.register_verified(wild)),
                "{name}: {text}"
            );
        }
    }
}

/// A name that only looks right, field by field; the error says which field and why.
#[test]
fn s_da_02_6_unclear_name_in_any_field_is_rejected() {
    type Field = fn(&mut Grant) -> &mut String;
    let fields: [(&str, Field); 7] = [
        ("grant_id", |g| &mut g.grant_id),
        ("issuer", |g| &mut g.issuer),
        ("subject", |g| &mut g.subject),
        ("action", |g| &mut g.action),
        ("resource", |g| &mut g.resource),
        ("target", |g| &mut g.target),
        ("approval_ref", |g| &mut g.approval_ref),
    ];
    let (unseen, spaces) = (
        "character that cannot be seen",
        "starts or ends with a space",
    );
    for (name, field) in fields {
        let valid = field(&mut grant("G1", 2)).clone();
        let (first, rest) = valid.split_at(1);
        for (text, reason) in [
            (String::new(), unseen),
            (" ".into(), unseen),
            ("\u{200b}\u{feff}".into(), unseen),
            (format!("\u{feff}{valid}"), unseen),
            (format!("{first}\u{200b}{rest}"), unseen),
            (format!("{valid}\u{202e}"), unseen),
            (format!("{first}\0{rest}"), unseen),
            (format!("{valid}\n"), unseen),
            (format!("{first}\u{a0}{rest}"), unseen),
            // Emoji joined or styled by invisible characters are refused as well.
            (format!("{valid}\u{2764}\u{fe0f}"), unseen),
            (format!("{valid}\u{1f468}\u{200d}\u{1f467}"), unseen),
            (format!(" {valid}"), spaces),
            (format!("{valid} "), spaces),
        ] {
            let mut unclear = grant("G1", 2);
            *field(&mut unclear) = text.clone();
            // Verified, so that only the name can be the reason.
            let identity = MockIdentity::default()
                .with_issuer("owner")
                .with_approval("owner", "approval-1")
                .with_issuer(&unclear.issuer)
                .with_approval(&unclear.issuer, &unclear.approval_ref);
            let mut registry = InMemoryRegistry::new(Arc::new(identity));
            registry.register_verified(grant("G1", 1)).unwrap();
            let Err(PortError::Rejected(why)) = registry.register_verified(unclear) else {
                panic!("{name}: {text:?} was accepted");
            };
            assert!(why.starts_with(&format!("{name} ")), "{name}: {why}");
            assert!(why.contains(reason), "{name}, {text:?}: {why}");
            // Nothing was registered, and the version is still free.
            assert_eq!(registry.grant(&request()), Ok(Some(grant("G1", 1))));
            assert_eq!(registry.register_verified(grant("G1", 2)), Ok(()));
        }
    }
}

#[test]
fn s_da_02_6_visible_names_in_any_script_are_accepted() {
    let named = Grant {
        subject: "代理 甲".into(),
        resource: "example/r\u{e9}po \u{1f680}".into(),
        ..grant("G 1", 1)
    };
    let mut registry = registry_with([named.clone()]);
    let mut request = request();
    request.subject = named.subject.clone();
    request.resource = named.resource.clone();
    assert_eq!(registry.grant(&request), Ok(Some(named)));
    assert_eq!(registry.revoke("G 1"), Ok(()));
}

#[test]
fn s_da_02_6_errors_never_carry_grant_content() {
    let sample = Grant {
        approval_ref: FORGED.into(),
        ..grant("secret-grant", 1)
    };
    let identity = Arc::new(
        MockIdentity::default()
            .with_issuer("owner")
            .with_approval("owner", FORGED),
    );
    let mut registry = InMemoryRegistry::new(identity.clone());
    registry.register_verified(sample.clone()).unwrap();
    let mut errors = vec![
        registry.register_verified(sample.clone()).unwrap_err(),
        registry.revoke("secret-other").unwrap_err(),
    ];
    let next = Grant {
        version: 2,
        ..sample.clone()
    };
    for broken in [
        Grant {
            subject: "owner".into(),
            ..next.clone()
        },
        Grant {
            resource: "secret/*".into(),
            ..next.clone()
        },
        Grant {
            approval_ref: "secret-approval".into(),
            ..next.clone()
        },
        Grant {
            approval_ref: "secret-\u{200b}approval".into(),
            ..next.clone()
        },
    ] {
        errors.push(registry.register_verified(broken).unwrap_err());
    }
    identity.set_unavailable(true);
    errors.push(identity.verify(&sample).unwrap_err());
    errors.push(registry.register_verified(next.clone()).unwrap_err());
    registry.set_unavailable(true);
    errors.push(registry.register_verified(next).unwrap_err());
    errors.push(registry.revoke("secret-grant").unwrap_err());
    errors.push(registry.grant(&request()).unwrap_err());
    for error in errors {
        let text = format!("{error} {error:?}");
        for content in [FORGED, "secret", "owner", "agent-x", "example/repo"] {
            assert!(!text.contains(content), "{text}");
        }
    }
}

// --- Registry: versions --------------------------------------------------------------

#[test]
fn s_da_02_6_version_must_exceed_every_registered_one() {
    let other_id = |version| grant("G2", version);
    let other_subject = |version| Grant {
        subject: "agent-y".into(),
        ..grant("G2", version)
    };
    let same = |version| grant("G1", version);
    let next: [(&str, &dyn Fn(u64) -> Grant); 3] = [
        ("same grant", &same),
        ("other grant_id, same target", &other_id),
        ("other grant_id and subject, same target", &other_subject),
    ];
    for (name, next) in next {
        for revoke in [false, true] {
            let mut registry = registry_with([grant("G1", 5)]);
            if revoke {
                registry.revoke("G1").unwrap();
            }
            for version in [0, 1, 4, 5] {
                assert!(
                    is_rejected(registry.register_verified(next(version))),
                    "{name}, revoked {revoke}: {version}"
                );
            }
            assert_eq!(
                registry.register_verified(next(6)),
                Ok(()),
                "{name}, revoked {revoke}"
            );
        }
    }
}

#[test]
fn s_da_02_6_version_is_compared_with_the_largest_of_the_target() {
    // G1 only reached 3, but the target reached 7 through G2.
    let mut registry = registry_with([grant("G1", 3), grant("G2", 7)]);
    for version in [4, 6, 7] {
        assert!(is_rejected(
            registry.register_verified(grant("G1", version))
        ));
    }
    assert_eq!(registry.register_verified(grant("G1", 8)), Ok(()));
    // And now G2, last registered with 7, has to pass 8.
    assert!(is_rejected(registry.register_verified(grant("G2", 8))));
    assert_eq!(registry.register_verified(grant("G2", 9)), Ok(()));
}

/// The specification does not say this; it is the stricter reading that was decided on.
#[test]
fn s_da_02_6_grant_id_keeps_its_scope() {
    type Change = fn(&mut Grant, &mut AuthorityRequest);
    let changes: [(&str, Change); 4] = [
        ("subject", |g, r| {
            g.subject = "agent-y".into();
            r.subject = "agent-y".into();
        }),
        ("action", |g, r| {
            g.action = "force_push".into();
            r.action = Action::Forbidden(ForbiddenAction::ForcePush);
        }),
        ("resource", |g, r| {
            g.resource = "example/other".into();
            r.resource = "example/other".into();
        }),
        ("target", |g, r| {
            g.target = "release".into();
            r.target = "release".into();
        }),
    ];
    for (name, change) in changes {
        for revoke in [false, true] {
            let mut registry = registry_with([grant("G1", 1)]);
            let mut existing = grant("G1", 1);
            if revoke {
                registry.revoke("G1").unwrap();
                existing = revoked(existing);
            }
            let (mut moved, mut moved_request) = (grant("G1", 2), request());
            change(&mut moved, &mut moved_request);
            assert!(
                is_rejected(registry.register_verified(moved.clone())),
                "{name}, revoked {revoke}"
            );
            assert_eq!(registry.grant(&moved_request), Ok(None), "{name}");
            assert_eq!(registry.grant(&request()), Ok(Some(existing)), "{name}");

            // Another grant_id may have that scope, and G1 may be renewed in its own.
            moved.grant_id = "G2".into();
            assert_eq!(registry.register_verified(moved.clone()), Ok(()), "{name}");
            assert_eq!(registry.grant(&moved_request), Ok(Some(moved)), "{name}");
            assert_eq!(registry.register_verified(grant("G1", 3)), Ok(()), "{name}");
            assert_eq!(registry.grant(&request()), Ok(Some(grant("G1", 3))));
        }
    }
}

#[test]
fn s_da_02_6_grant_registered_as_revoked_stays_revoked() {
    let mut registry = registry_with([revoked(grant("G1", 1))]);
    assert_eq!(
        registry.grant(&request()),
        Ok(Some(revoked(grant("G1", 1))))
    );
    // Neither does the active version 2 hide the revoked version 3.
    registry.register_verified(grant("G1", 2)).unwrap();
    registry.register_verified(revoked(grant("G1", 3))).unwrap();
    assert_eq!(
        registry.grant(&request()),
        Ok(Some(revoked(grant("G1", 3))))
    );
}

#[test]
fn s_da_02_6_version_is_unique_per_target() {
    for revoke in [false, true] {
        let mut registry = registry_with([grant("G1", 1)]);
        if revoke {
            registry.revoke("G1").unwrap();
        }
        let other_subject = Grant {
            subject: "agent-y".into(),
            ..grant("G3", 1)
        };
        assert!(is_rejected(registry.register_verified(grant("G2", 1))));
        assert!(is_rejected(registry.register_verified(other_subject)));
        assert_eq!(registry.register_verified(grant("G2", 2)), Ok(()));
        // Any of the three makes it another target with its own versions.
        for (grant_id, field, text) in [
            ("G4", 0, "asset.publish"),
            ("G5", 1, "example/other"),
            ("G6", 2, "release"),
        ] {
            let mut elsewhere = grant(grant_id, 1);
            let fields = [
                &mut elsewhere.action,
                &mut elsewhere.resource,
                &mut elsewhere.target,
            ];
            *fields.into_iter().nth(field).unwrap() = text.into();
            assert_eq!(registry.register_verified(elsewhere), Ok(()), "{text}");
        }
    }
}

#[test]
fn s_da_02_6_concurrent_registrations_never_share_a_version() {
    const THREADS: u64 = 16;
    let registry = Arc::new(Mutex::new(registry()));
    let start = Arc::new(Barrier::new(THREADS as usize));
    let workers: Vec<_> = (0..THREADS)
        .map(|n| {
            let (registry, start) = (registry.clone(), start.clone());
            thread::spawn(move || {
                start.wait();
                let attempt = |version| {
                    let grant = grant(&format!("G{n}"), version);
                    let result = registry.lock().unwrap().register_verified(grant);
                    result.is_ok().then_some(version)
                };
                (1..=20).filter_map(attempt).collect::<Vec<u64>>()
            })
        })
        .collect();
    let mut accepted: Vec<u64> = workers
        .into_iter()
        .flat_map(|w| w.join().unwrap())
        .collect();
    accepted.sort_unstable();
    let registered = accepted.len();
    accepted.dedup();
    assert_eq!(accepted.len(), registered, "a version was accepted twice");
    assert_eq!(accepted.last(), Some(&20));
}

// --- Registry: lookup and revocation -------------------------------------------------

#[test]
fn s_da_02_6_lookup_needs_all_four_fields() {
    let registry = registry_with([grant("G1", 1)]);
    type Change = fn(&mut AuthorityRequest);
    let changes: [(&str, Change); 7] = [
        ("subject", |r| r.subject = "agent-y".into()),
        ("subject in other case", |r| r.subject = "Agent-X".into()),
        ("action", |r| {
            r.action = Action::Forbidden(ForbiddenAction::SelfGrant)
        }),
        ("resource", |r| r.resource = "example/repo2".into()),
        ("target", |r| r.target = "*".into()),
        ("target in blanks", |r| r.target = " develop ".into()),
        ("target and a blank", |r| r.target = "develop ".into()),
    ];
    for (name, change) in changes {
        let mut request = request();
        change(&mut request);
        assert_eq!(registry.grant(&request), Ok(None), "{name}");
    }
}

#[test]
fn s_da_02_6_revoking_changes_only_the_status() {
    let other = Grant {
        subject: "agent-y".into(),
        ..grant("G2", 2)
    };
    let mut registry = registry_with([grant("G1", 1), other.clone()]);
    assert_eq!(registry.revoke("G1"), Ok(()));
    let expected = revoked(grant("G1", 1));
    assert_eq!(registry.grant(&request()), Ok(Some(expected.clone())));
    // Once more changes nothing, and other grants are left alone.
    assert_eq!(registry.revoke("G1"), Ok(()));
    assert_eq!(registry.grant(&request()), Ok(Some(expected)));
    let mut others = request();
    others.subject = "agent-y".into();
    assert_eq!(registry.grant(&others), Ok(Some(other)));
}

#[test]
fn s_da_02_6_revoking_reaches_the_latest_version_of_that_grant() {
    let mut registry = registry_with([grant("G1", 1), grant("G2", 2), grant("G1", 3)]);
    registry.revoke("G2").unwrap();
    assert_eq!(registry.grant(&request()), Ok(Some(grant("G1", 3))));
    registry.revoke("G1").unwrap();
    assert_eq!(
        registry.grant(&request()),
        Ok(Some(revoked(grant("G1", 3))))
    );
}

#[test]
fn s_da_02_6_registry_never_revives_or_falls_back() {
    let identity = identity();
    let mut registry = InMemoryRegistry::new(identity.clone());
    registry.register_verified(grant("G1", 1)).unwrap();
    registry.register_verified(grant("G2", 2)).unwrap();
    assert_eq!(registry.grant(&request()), Ok(Some(grant("G2", 2))));
    registry.revoke("G2").unwrap();
    let latest = Ok(Some(revoked(grant("G2", 2))));
    // G1 is still active, but it is not the latest.
    assert_eq!(registry.grant(&request()), latest);

    let wildcard = Grant {
        resource: "example/*".into(),
        ..grant("G2", 3)
    };
    for refused in [grant("G2", 2), grant("G2", 1), grant("G3", 2), wildcard] {
        assert!(is_rejected(registry.register_verified(refused)));
        assert_eq!(registry.grant(&request()), latest);
    }
    identity.set_unavailable(true);
    assert!(is_rejected(registry.register_verified(grant("G2", 3))));
    assert_eq!(registry.grant(&request()), latest);

    // A newer verified version is a new grant, not a revival.
    identity.set_unavailable(false);
    registry.register_verified(grant("G2", 3)).unwrap();
    assert_eq!(registry.grant(&request()), Ok(Some(grant("G2", 3))));
}

#[test]
fn s_da_02_6_unavailable_registry_answers_and_changes_nothing() {
    let mut registry = registry_with([grant("G1", 1)]);
    registry.set_unavailable(true);
    assert!(is_unavailable(registry.grant(&request())));
    assert!(is_unavailable(registry.register_verified(grant("G1", 2))));
    assert!(is_unavailable(registry.revoke("G1")));
    registry.set_unavailable(false);
    assert_eq!(registry.grant(&request()), Ok(Some(grant("G1", 1))));
}

// --- Identity, certification, clock --------------------------------------------------

#[test]
fn s_da_02_6_identity_verifies_only_its_fixtures() {
    let identity = MockIdentity::default()
        .with_issuer("owner")
        .with_issuer("deputy")
        .with_approval("owner", "approval-1")
        .with_approval("mallory", "approval-2");
    for (issuer, approval_ref, verified_issuer, verified_approval) in [
        ("owner", "approval-1", true, true),
        ("owner", FORGED, true, false),
        ("owner", "", true, false),
        ("deputy", "approval-1", true, false),
        ("mallory", "approval-2", false, true),
        ("mallory", "approval-1", false, false),
        ("Owner", "approval-1", false, false),
    ] {
        let grant = Grant {
            issuer: issuer.into(),
            approval_ref: approval_ref.into(),
            ..grant("G1", 1)
        };
        let expected = IdentityStatus {
            verified_issuer,
            verified_approval,
        };
        assert_eq!(
            identity.verify(&grant),
            Ok(expected),
            "{issuer} {approval_ref}"
        );
        let nothing = IdentityStatus {
            verified_issuer: false,
            verified_approval: false,
        };
        assert_eq!(MockIdentity::default().verify(&grant), Ok(nothing));
        identity.set_unavailable(true);
        assert!(is_unavailable(identity.verify(&grant)));
        identity.set_unavailable(false);
        assert_eq!(identity.verify(&grant), Ok(expected));
    }
}

#[test]
fn s_da_02_7_certification_reports_each_fact_separately() {
    for (valid, fingerprint, digest) in [
        (true, true, true),
        (false, true, true),
        (true, false, true),
        (true, true, false),
    ] {
        let status = CertificationStatus {
            valid_certificate: valid,
            loop_fingerprint_match: fingerprint,
            policy_digest_match: digest,
        };
        let certification = FakeCertification::new(status);
        assert_eq!(certification.certification(&grant("G1", 1)), Ok(status));
    }
}

#[test]
fn s_da_02_13_certification_and_clock_can_be_unavailable() {
    let status = qualified_merge_snapshot().certification.unwrap();
    let certification = FakeCertification::new(status);
    certification.set_unavailable(true);
    assert!(is_unavailable(certification.certification(&grant("G1", 1))));
    certification.set_unavailable(false);
    assert_eq!(certification.certification(&grant("G1", 1)), Ok(status));

    let clock = FixedClock::new("2026-12-15T00:00:00Z");
    clock.set_unavailable(true);
    assert!(is_unavailable(clock.now_utc()));
    clock.set_unavailable(false);
    assert_eq!(clock.now_utc(), Ok("2026-12-15T00:00:00Z".to_owned()));
}

#[test]
fn s_da_02_4_clock_returns_the_injected_time() {
    // An unreadable time has to reach the evaluator as it is.
    for now in ["2026-12-15T00:00:00Z", "2026-12-15T08:00:00+08:00", ""] {
        let clock = FixedClock::new(now);
        assert_eq!(clock.now_utc(), Ok(now.to_owned()));
        assert_eq!(clock.now_utc(), Ok(now.to_owned()));
    }
}
