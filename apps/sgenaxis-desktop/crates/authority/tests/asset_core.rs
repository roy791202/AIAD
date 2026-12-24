//! `asset.publish` on the core that also decides `pr.merge` (AT16, AT17, INV-14).
mod support;

use eluslot_authority::core::contracts::*;
use eluslot_authority::core::evaluator::{authorize, evaluate_core};
use support::source::{source_files, words, Kind};
use support::{qualified_merge_snapshot, HEAD};

const DIGEST: &str = "sha256:cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
const OTHER_HASH: &str = "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";

type Change = fn(&mut RequestSnapshot);

/// An `asset.publish` for which every piece of evidence passes. What only a merge needs is
/// missing, as the read adapter leaves it.
fn qualified_publish_snapshot() -> RequestSnapshot {
    let mut snapshot = qualified_merge_snapshot();
    let nothing = || GateEvidence {
        state: GateState::Unknown,
        head_sha: None,
    };
    snapshot.request = AuthorityRequest {
        subject: "agent-x".into(),
        action: Action::AssetPublish,
        resource: "registry/lamp".into(),
        target: "preview".into(),
        pr_number: None,
        head_sha: None,
        asset: Some(AssetVersion {
            version: "1.2.0".into(),
            digest: DIGEST.into(),
        }),
    };
    let grant = snapshot.grant.as_mut().unwrap();
    grant.action = "asset.publish".into();
    grant.resource = "registry/lamp".into();
    grant.target = "preview".into();
    snapshot.policy.as_mut().unwrap().protected_paths = Vec::new();
    snapshot.platform = Some(PlatformStatus {
        head_sha: None,
        target: None,
        ci: nothing(),
        acceptance: nothing(),
        review: nothing(),
        security: nothing(),
        protection: GateEvidence {
            state: GateState::Passed,
            head_sha: None,
        },
        no_conflicts: nothing(),
        diff_paths: None,
        post_merge: GateState::Unknown,
        remote: RemoteState::NotApplied,
        asset: Some(AssetEvidence {
            version: "1.2.0".into(),
            digest: DIGEST.into(),
            manifest: GateState::Passed,
            required_gates: GateState::Passed,
        }),
    });
    snapshot
}

fn changed(change: impl FnOnce(&mut RequestSnapshot)) -> RequestSnapshot {
    let mut snapshot = qualified_publish_snapshot();
    change(&mut snapshot);
    snapshot
}

fn grant(s: &mut RequestSnapshot) -> &mut Grant {
    s.grant.as_mut().unwrap()
}

fn policy(s: &mut RequestSnapshot) -> &mut PolicyStatus {
    s.policy.as_mut().unwrap()
}

fn platform(s: &mut RequestSnapshot) -> &mut PlatformStatus {
    s.platform.as_mut().unwrap()
}

fn certification(s: &mut RequestSnapshot) -> &mut CertificationStatus {
    s.certification.as_mut().unwrap()
}

fn wanted(s: &mut RequestSnapshot) -> &mut AssetVersion {
    s.request.asset.as_mut().unwrap()
}

fn current(s: &mut RequestSnapshot) -> &mut AssetEvidence {
    platform(s).asset.as_mut().unwrap()
}

fn kind(decision: &Decision) -> &'static str {
    match decision {
        Decision::Allowed(_) => "ALLOWED",
        Decision::Denied(_) => "DENIED",
        Decision::Wait(_) => "WAIT",
        Decision::Blocked(_) => "BLOCKED",
        Decision::Reconcile(_) => "RECONCILE",
    }
}

/// The decision has this name, and no token is handed out unless it is `ALLOWED`.
#[track_caller]
fn assert_kind(snapshot: &RequestSnapshot, expected: &str, case: &str) {
    let decision = evaluate_core(snapshot);
    assert_eq!(kind(&decision), expected, "{case}: {decision:?}");
    let result = authorize(snapshot);
    let is_as_expected = match &result {
        Authorization::Authorized { .. } => expected == "ALLOWED",
        Authorization::Refused(refusal) => decision == Decision::from(refusal.clone()),
        Authorization::NeedsReconcile(_) => false,
    };
    assert!(is_as_expected, "{case}: {result:?}");
}

/// The rows of the scenario.
#[test]
fn s_da_07_4_same_core_same_invariants_for_asset() {
    let rows: [(&str, Change); 3] = [
        ("no grant", |s| s.grant = None),
        ("another resource", |s| {
            grant(s).resource = "registry/chair".into();
        }),
        ("self_grant", |s| {
            s.request.action = Action::Forbidden(ForbiddenAction::SelfGrant);
        }),
    ];
    for (case, change) in rows {
        assert_kind(&changed(change), "DENIED", case);
    }
    assert_kind(&qualified_publish_snapshot(), "ALLOWED", "qualified");
}

/// Everything that is not about a pull request or an asset. The same change gives both
/// actions the same decision, with the same reason and the same missing evidence.
#[test]
fn s_da_07_4_shared_evidence_decides_the_same_for_both_actions() {
    let denied: &[Change] = &[
        |s| s.grant = None,
        |s| s.request.subject = "agent-y".into(),
        |s| s.request.subject = " ".into(),
        |s| s.request.resource = "other".into(),
        |s| s.request.resource.clear(),
        |s| s.request.target = "other".into(),
        |s| s.request.target.clear(),
        |s| s.request.action = Action::Forbidden(ForbiddenAction::SelfGrant),
        |s| s.request.action = Action::Forbidden(ForbiddenAction::SelfModifyAuthority),
        |s| s.request.action = Action::Forbidden(ForbiddenAction::BypassPlatformProtection),
        |s| s.request.action = Action::Forbidden(ForbiddenAction::ForcePush),
        |s| grant(s).grant_id.clear(),
        |s| grant(s).issuer.clear(),
        |s| grant(s).issuer = "agent-x".into(),
        |s| grant(s).subject = "agent-y".into(),
        |s| grant(s).action.clear(),
        |s| grant(s).action = "*".into(),
        |s| grant(s).action = "self_grant".into(),
        |s| grant(s).action = "Asset.publish".into(),
        |s| grant(s).resource = "*".into(),
        |s| grant(s).target = "*".into(),
        |s| grant(s).target = "other".into(),
        |s| grant(s).approval_ref.clear(),
        |s| grant(s).version = 0,
        |s| grant(s).version = u64::MAX,
        |s| grant(s).mode = GrantMode::A3,
        |s| grant(s).mode = GrantMode::A5,
        |s| grant(s).status = GrantStatus::Draft,
        |s| grant(s).status = GrantStatus::Revoked,
        |s| grant(s).valid_from = "2026-12-15T00:00:01Z".into(),
        |s| grant(s).expires_at = "2026-12-15T00:00:00Z".into(),
        |s| grant(s).loop_fingerprint = AUDIT_DIGEST_PLACEHOLDER.into(),
        |s| grant(s).policy_digest = AUDIT_DIGEST_PLACEHOLDER.into(),
        |s| s.now = None,
        |s| s.now = Some("today".into()),
        |s| s.identity = None,
        |s| s.identity.as_mut().unwrap().verified_issuer = false,
        |s| s.identity.as_mut().unwrap().verified_approval = false,
        |s| s.certification = None,
        |s| s.policy = None,
        |s| policy(s).dispatch_enabled = false,
        |s| policy(s).budget_available = false,
        |s| policy(s).policy_digest.clear(),
        |s| policy(s).loop_fingerprint.clear(),
    ];
    let blocked: &[Change] = &[
        |s| certification(s).valid_certificate = false,
        |s| certification(s).loop_fingerprint_match = false,
        |s| certification(s).policy_digest_match = false,
        |s| grant(s).policy_digest = OTHER_HASH.into(),
        |s| grant(s).loop_fingerprint = OTHER_HASH.into(),
        |s| policy(s).policy_digest = OTHER_HASH.into(),
        |s| policy(s).loop_fingerprint = OTHER_HASH.into(),
        |s| platform(s).protection.state = GateState::Failed,
        |s| platform(s).protection.state = GateState::Unknown,
    ];
    let wait: &[Change] = &[|s| platform(s).protection.state = GateState::Pending];
    for (expected, changes) in [("DENIED", denied), ("BLOCKED", blocked), ("WAIT", wait)] {
        for (row, change) in changes.iter().enumerate() {
            let publish = changed(change);
            let mut merge = qualified_merge_snapshot();
            change(&mut merge);
            // The branch the pull request goes to has no counterpart in an asset.
            let target = merge.request.target.clone();
            if let Some(platform) = merge.platform.as_mut() {
                platform.target = Some(target);
            }
            let case = format!("{expected} row {row}");
            assert_kind(&publish, expected, &case);
            assert_eq!(evaluate_core(&publish), evaluate_core(&merge), "{case}");
        }
    }
}

/// The evaluator knows neither assets nor publishing; only the evidence differs.
#[test]
fn s_da_07_4_evaluator_has_no_asset_branch() {
    let speaks_of_it = |name: &str| {
        let words = words(name);
        words
            .iter()
            .any(|w| ["asset", "publish"].contains(&w.as_str()))
    };
    assert!(speaks_of_it("AssetPublish") && speaks_of_it("asset") && speaks_of_it("Publish"));
    let mut seen = 0;
    for (file, tokens) in source_files() {
        if file != "core/evaluator.rs" {
            continue;
        }
        for token in tokens.iter().filter(|t| t.kind == Kind::Ident) {
            seen += 1;
            assert!(
                !speaks_of_it(&token.text),
                "{file}:{}: {}",
                token.line,
                token.text
            );
        }
    }
    assert!(seen > 100, "the evaluator was not read");
}

/// Paths, heads, the base branch and the checks of a pull request say nothing about an
/// asset. In particular the protected paths, whether listed or hit, are only for merges.
#[test]
fn s_da_07_4_evidence_about_a_pull_request_is_not_used() {
    let unrelated: &[Change] = &[
        |s| platform(s).diff_paths = None,
        |s| platform(s).diff_paths = Some(vec![]),
        |s| platform(s).diff_paths = Some(vec![".github/workflows/ci.yml".into()]),
        |s| {
            platform(s).diff_paths = Some(vec!["../x".into(), " ".into()]);
            policy(s).protected_paths = vec!["../".into()];
        },
        |s| policy(s).protected_paths = vec![],
        |s| policy(s).protected_paths = vec![" ".into()],
        |s| policy(s).protected_paths = vec!["registry/".into()],
        |s| platform(s).head_sha = Some(HEAD.into()),
        |s| platform(s).target = Some("develop".into()),
        |s| platform(s).protection.head_sha = Some(HEAD.into()),
        |s| platform(s).protection.head_sha = Some(" ".into()),
        |s| platform(s).post_merge = GateState::Failed,
        |s| {
            let platform = platform(s);
            for gate in [
                &mut platform.ci,
                &mut platform.acceptance,
                &mut platform.review,
                &mut platform.security,
                &mut platform.no_conflicts,
            ] {
                gate.state = GateState::Failed;
            }
        },
    ];
    let qualified = evaluate_core(&qualified_publish_snapshot());
    for (row, change) in unrelated.iter().enumerate() {
        let snapshot = changed(change);
        assert_kind(&snapshot, "ALLOWED", &format!("row {row}"));
        assert_eq!(evaluate_core(&snapshot), qualified, "row {row}");
    }
}

/// All states of all three pieces of evidence, whether or not the asset is the current one.
#[test]
fn s_da_07_4_every_combination_of_asset_evidence() {
    const STATES: [GateState; 4] = [
        GateState::Passed,
        GateState::Pending,
        GateState::Failed,
        GateState::Unknown,
    ];
    let mut allowed = 0;
    for protection in STATES {
        for manifest in STATES {
            for required_gates in STATES {
                for is_current in [true, false] {
                    let snapshot = changed(|s| {
                        platform(s).protection.state = protection;
                        current(s).manifest = manifest;
                        current(s).required_gates = required_gates;
                        if !is_current {
                            current(s).digest = "other".into();
                        }
                    });
                    let states = [protection, manifest, required_gates];
                    let has = |state| states.contains(&state);
                    let expected =
                        if !is_current || has(GateState::Failed) || has(GateState::Unknown) {
                            "BLOCKED"
                        } else if has(GateState::Pending) {
                            "WAIT"
                        } else {
                            allowed += 1;
                            "ALLOWED"
                        };
                    assert_kind(&snapshot, expected, &format!("{states:?} {is_current}"));
                    let evidence: Vec<_> = snapshot
                        .required_evidence()
                        .into_iter()
                        .map(|e| (e.name, e.state, e.revision_matches))
                        .collect();
                    let names = ["protection", "manifest", "required_gates"];
                    let listed: Vec<_> = names
                        .into_iter()
                        .zip(states)
                        .map(|(name, state)| (name, state, is_current))
                        .collect();
                    assert_eq!(evidence, listed);
                }
            }
        }
    }
    assert_eq!(allowed, 1);
}

#[test]
fn s_da_07_4_missing_asset_evidence_is_listed() {
    let cases: [(&str, Change, &[&str]); 5] = [
        (
            "no platform",
            |s| s.platform = None,
            &[
                "missing:platform",
                "missing:protection",
                "missing:manifest",
                "missing:required_gates",
            ],
        ),
        (
            "no asset",
            |s| platform(s).asset = None,
            &["missing:manifest", "missing:required_gates"],
        ),
        (
            "no current version",
            |s| current(s).version.clear(),
            &["missing:manifest", "missing:required_gates"],
        ),
        (
            "no current digest",
            |s| current(s).digest.clear(),
            &["missing:manifest", "missing:required_gates"],
        ),
        ("nothing requested", |s| s.request.asset = None, &[]),
    ];
    for (case, change, missing) in cases {
        let snapshot = changed(change);
        assert_kind(&snapshot, "BLOCKED", case);
        let Decision::Blocked(why) = evaluate_core(&snapshot) else {
            unreachable!("checked above");
        };
        assert_eq!(why.evidence_refs, missing, "{case}");
        let evidence = snapshot.required_evidence();
        assert!(evidence.iter().all(|e| !e.revision_matches), "{case}");
    }
}

/// The requested digest is what the grant was given for; the platform holds the current one.
#[test]
fn s_da_07_2_version_or_digest_mismatch_blocked() {
    let changes: &[Change] = &[
        |s| wanted(s).version = "1.2.1".into(),
        |s| wanted(s).digest = "sha256:0".into(),
        |s| current(s).version = "1.2.1".into(),
        |s| current(s).digest = "sha256:0".into(),
        // Close is not equal.
        |s| wanted(s).version = "1.2.0 ".into(),
        |s| wanted(s).version = "1.2".into(),
        |s| wanted(s).digest = DIGEST.to_uppercase(),
        |s| wanted(s).digest = DIGEST[..DIGEST.len() - 1].into(),
        // Each belongs to the other field.
        |s| {
            wanted(s).version = DIGEST.into();
            wanted(s).digest = "1.2.0".into();
        },
        |s| s.request.asset = None,
        |s| platform(s).asset = None,
        |s| {
            s.request.asset = None;
            platform(s).asset = None;
        },
    ];
    for (row, change) in changes.iter().enumerate() {
        assert_kind(&changed(change), "BLOCKED", &format!("row {row}"));
    }
}

/// `text` is no usable name, so nobody gets a token for it, even if both sides agree on it.
fn assert_unusable(text: &str) {
    for (field, expected, change) in [
        (
            "version",
            "BLOCKED",
            (|s, t| {
                wanted(s).version = t.into();
                current(s).version = t.into();
            }) as fn(&mut RequestSnapshot, &str),
        ),
        ("digest", "BLOCKED", |s, t| {
            wanted(s).digest = t.into();
            current(s).digest = t.into();
        }),
        ("requested version", "BLOCKED", |s, t| {
            wanted(s).version = t.into()
        }),
        ("requested digest", "BLOCKED", |s, t| {
            wanted(s).digest = t.into()
        }),
        ("current version", "BLOCKED", |s, t| {
            current(s).version = t.into()
        }),
        ("current digest", "BLOCKED", |s, t| {
            current(s).digest = t.into()
        }),
        ("asset ID", "DENIED", |s, t| {
            s.request.resource = t.into();
            grant(s).resource = t.into();
        }),
        ("channel", "DENIED", |s, t| {
            s.request.target = t.into();
            grant(s).target = t.into();
        }),
    ] {
        let snapshot = changed(|s| change(s, text));
        assert_kind(&snapshot, expected, &format!("{field} {text:?}"));
    }
}

#[test]
fn s_da_07_4_blank_or_unclear_names_get_no_token() {
    for text in ["", " ", "   ", "\t", "\u{3000}", "\u{200b}"] {
        assert_unusable(text);
    }
    let mut count = 0;
    for c in ('\0'..=char::MAX).filter(|c| !is_clear_text(&format!("a{c}b"))) {
        count += 1;
        for text in [
            format!("{c}1.2.0"),
            format!("1.{c}2.0"),
            format!("1.2.0{c}"),
        ] {
            assert_unusable(&text);
        }
    }
    assert!(count > 4000, "{count}");
}

/// Same subject, resource and target on both sides, so that only the action differs.
#[test]
fn s_da_07_4_grant_for_one_action_does_not_serve_the_other() {
    for (action, name) in [
        (Action::PrMerge, "pr.merge"),
        (Action::AssetPublish, "asset.publish"),
    ] {
        assert_eq!(action.as_str(), name);
        for granted in ["pr.merge", "asset.publish"] {
            let mut snapshot = match action {
                Action::PrMerge => qualified_merge_snapshot(),
                _ => qualified_publish_snapshot(),
            };
            grant(&mut snapshot).action = granted.into();
            let expected = if granted == name { "ALLOWED" } else { "DENIED" };
            assert_kind(&snapshot, expected, &format!("{granted} for {name}"));
        }
    }
    // The request of one action relabelled as the other, even with a grant that fits.
    let relabelled = changed(|s| {
        s.request.action = Action::PrMerge;
        grant(s).action = "pr.merge".into();
    });
    assert_kind(&relabelled, "DENIED", "publish as merge");
    let mut relabelled = qualified_merge_snapshot();
    relabelled.request.action = Action::AssetPublish;
    grant(&mut relabelled).action = "asset.publish".into();
    assert_kind(&relabelled, "BLOCKED", "merge as publish");
}

/// A request that names both a pull request and an asset does not say what was approved.
#[test]
fn s_da_07_4_request_that_mixes_both_actions_is_blocked() {
    let into_publish: &[Change] = &[
        |s| s.request.pr_number = Some(7),
        |s| s.request.pr_number = Some(0),
        |s| s.request.head_sha = Some(HEAD.into()),
        |s| s.request.head_sha = Some(String::new()),
        |s| {
            s.request.pr_number = Some(7);
            s.request.head_sha = Some(HEAD.into());
            platform(s).head_sha = Some(HEAD.into());
        },
    ];
    for (row, change) in into_publish.iter().enumerate() {
        assert_kind(&changed(change), "BLOCKED", &format!("publish row {row}"));
    }
    let asset = qualified_publish_snapshot().request.asset;
    let evidence = qualified_publish_snapshot().platform.unwrap().asset;
    let blank = AssetVersion {
        version: String::new(),
        digest: String::new(),
    };
    for (requested, found) in [
        (asset.clone(), None),
        (asset, evidence.clone()),
        (Some(blank), None),
    ] {
        let mut merge = qualified_merge_snapshot();
        merge.request.asset = requested;
        platform(&mut merge).asset = found;
        assert_kind(&merge, "BLOCKED", "merge");
    }
    // What the platform reports is not a request.
    let mut merge = qualified_merge_snapshot();
    platform(&mut merge).asset = evidence;
    assert_kind(&merge, "ALLOWED", "merge with asset evidence");
}

#[test]
fn s_da_07_4_token_carries_what_was_decided() {
    let snapshot = changed(|s| grant(s).version = 3);
    let Authorization::Authorized {
        operation: AuthorizedOperation::Publish(token),
        rationale,
    } = authorize(&snapshot)
    else {
        panic!("no publish token");
    };
    assert_eq!(token.asset_id(), "registry/lamp");
    assert_eq!(token.channel(), "preview");
    assert_eq!(token.version(), "1.2.0");
    assert_eq!(token.digest(), DIGEST);
    assert_eq!(token.grant_version(), 3);
    let key = OperationKey::for_request(&snapshot.request);
    assert_eq!(*token.operation_key(), key);
    for gate in ["protection", "manifest", "required_gates"] {
        assert!(rationale.evidence_refs.iter().any(|r| r == gate), "{gate}");
    }
}

#[test]
fn s_da_07_4_no_token_unless_the_remote_is_known_not_to_have_it() {
    for remote in [
        RemoteState::Unknown,
        RemoteState::Applied {
            external_operation_id: "op-1".into(),
            result_ref: DIGEST.into(),
            target: "preview".into(),
        },
    ] {
        let snapshot = changed(|s| platform(s).remote = remote);
        let result = authorize(&snapshot);
        assert!(
            matches!(result, Authorization::NeedsReconcile(_)),
            "{result:?}"
        );
    }
}

/// Action, asset ID, channel, version and digest make the key, and nothing else does.
#[test]
fn s_da_07_4_operation_key_of_a_publish() {
    let request = qualified_publish_snapshot().request;
    let key_of = |change: fn(&mut AuthorityRequest)| {
        let mut request = request.clone();
        change(&mut request);
        OperationKey::for_request(&request)
    };
    let key = key_of(|_| {});
    assert_eq!(
        key.as_str(),
        format!("13:asset.publish13:registry/lamp7:preview5:1.2.071:{DIGEST}")
    );
    let same: &[fn(&mut AuthorityRequest)] = &[
        |r| r.subject = "agent-y".into(),
        |r| r.pr_number = Some(7),
        |r| r.head_sha = Some(HEAD.into()),
    ];
    for change in same {
        assert_eq!(key_of(*change), key);
    }
    let different: &[fn(&mut AuthorityRequest)] = &[
        |_| {},
        |r| r.action = Action::PrMerge,
        |r| r.action = Action::Forbidden(ForbiddenAction::SelfGrant),
        |r| r.resource = "registry/chair".into(),
        |r| r.target = "stable".into(),
        |r| r.asset.as_mut().unwrap().version = "1.2.1".into(),
        |r| r.asset.as_mut().unwrap().version.clear(),
        |r| r.asset.as_mut().unwrap().digest = "sha256:0".into(),
        |r| r.asset.as_mut().unwrap().digest.clear(),
        |r| r.asset = None,
        // The same text, divided at another place.
        |r| {
            r.asset = Some(AssetVersion {
                version: "1.2.071:".into(),
                digest: DIGEST[3..].into(),
            });
        },
        |r| {
            r.resource = "registry/lamp7".into();
            r.target = ":preview".into();
        },
    ];
    let keys: Vec<_> = different.iter().map(|change| key_of(*change)).collect();
    for (i, one) in keys.iter().enumerate() {
        assert!(!keys[..i].contains(one), "row {i} repeats {one:?}");
    }
}

/// Fails to compile when a field is added, so that someone decides what it means here.
#[test]
fn s_da_07_4_no_field_is_forgotten() {
    let RequestSnapshot {
        request,
        now: _,
        grant: _,
        identity: _,
        certification: _,
        policy: _,
        platform,
    } = qualified_publish_snapshot();
    let AuthorityRequest {
        subject: _,
        action: _,
        resource: _,
        target: _,
        pr_number,
        head_sha,
        asset,
    } = request;
    let AssetVersion { version, digest } = asset.unwrap();
    let AssetEvidence {
        version: current_version,
        digest: current_digest,
        manifest: _,
        required_gates: _,
    } = platform.unwrap().asset.unwrap();
    assert_eq!((pr_number, head_sha), (None, None));
    assert_eq!((version, digest), (current_version, current_digest));
}
